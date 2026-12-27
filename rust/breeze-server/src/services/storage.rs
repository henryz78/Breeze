//! 服务端存储统计与缓存清理。
//!
//! C/S 模式下用户看不到服务端磁盘：概览与实际占用都由这里给出。
//! 统计与删除都在阻塞线程池里跑（`tokio::task::spawn_blocking`），
//! 不会卡住 HTTP 事件循环。
//!
//! 清理范围严格限定为缓存类目录（`<data-dir>/cache`、`<data-dir>/temp`）：
//! 下载资产（`<data-dir>/downloads`）与 SQLite 数据库文件一律不动。

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};

use crate::config::Config;
use crate::services::files::FILES_DIR_NAME;
use crate::services::sync_service::load_global_setting;
use crate::state::AppState;

/// 与 App 的 `cacheSizeLimit` 默认值一致。
const DEFAULT_CACHE_LIMIT: u64 = 1024 * 1024 * 1024;

/// 磁盘剩余空间低于它时提前清理缓存，给数据库留出写入空间。
const MIN_FREE_SPACE: u64 = 128 * 1024 * 1024;

/// 服务端存储占用。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorageStats {
    /// 缓存 / 临时文件占用。
    pub cache_bytes: u64,
    /// 下载资产占用。
    pub downloads_bytes: u64,
    /// SQLite 数据库（含 `-wal` / `-shm`）占用。
    pub database_bytes: u64,
    /// 上述三项之和。
    pub total_bytes: u64,
}

/// 缓存清理结果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheClearResult {
    /// 本次删掉的字节数。
    pub cleared_bytes: u64,
    /// 清理后缓存目录的剩余占用（被占用的文件删不掉时会大于 0）。
    pub remaining_cache_bytes: u64,
}

/// 统计服务端存储占用。
pub async fn stats(config: Config) -> Result<StorageStats> {
    tokio::task::spawn_blocking(move || stats_blocking(&config))
        .await
        .context("存储统计任务失败")?
}

/// 清理服务端缓存目录（不动下载资产与数据库）。
pub async fn clear_cache(config: Config) -> Result<CacheClearResult> {
    tokio::task::spawn_blocking(move || clear_cache_blocking(&config))
        .await
        .context("缓存清理任务失败")?
}

/// 删掉数据库以外的所有文件：下载、缓存与导入的字体。
pub async fn clear_files(config: Config) -> Result<()> {
    tokio::task::spawn_blocking(move || {
        clear_cache_blocking(&config)?;
        clear_dir_entries(&config.downloads_root())?;
        clear_dir_entries(&config.data_dir.join(FILES_DIR_NAME))
    })
    .await
    .context("清空文件任务失败")?
}

/// 缓存超过上限（网页设置与部署配置取较小的）时，从最旧的文件开始删到上限的八成；
/// 磁盘快满时不看上限与开关，直接腾出空间，否则收藏和进度会写不进数据库。
pub async fn enforce_cache_limit(state: &AppState) -> Result<()> {
    let settings = load_global_setting(&state.db)?;
    let cache = &settings["cacheSetting"];
    let limit = if cache["autoCleanCache"] == serde_json::json!(false) {
        u64::MAX
    } else {
        cache["cacheSizeLimit"]
            .as_u64()
            .unwrap_or(DEFAULT_CACHE_LIMIT)
    };
    let limit = limit.min(state.settings.current().cache_limit.unwrap_or(u64::MAX));
    let root = state.config.cache_root();
    let needed = space_to_free(&root);
    let cleared = tokio::task::spawn_blocking(move || trim_dir(&root, limit, needed))
        .await
        .context("缓存清理任务失败")??;
    if cleared > 0 {
        tracing::info!("cleaned {cleared} bytes of cache");
    }
    Ok(())
}

/// `path` 所在磁盘快满时需要腾出多少字节，空间充足时为 0。
pub fn space_to_free(path: &Path) -> u64 {
    disk_space(path).map_or(0, |(free, total)| shortfall(free, total))
}

/// 腾到保留空间的两倍，避免刚清完又触发；小磁盘按总容量的八分之一保留。
fn shortfall(free: u64, total: u64) -> u64 {
    let reserve = MIN_FREE_SPACE.min(total / 8);
    if free < reserve {
        reserve * 2 - free
    } else {
        0
    }
}

/// `path` 所在磁盘的（可用，总）字节数；取不到时为 `None`。
#[cfg(target_os = "linux")]
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` 以 NUL 结尾；返回 0 时 `stats` 已被完整写入。
    let stats = unsafe {
        if libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    let block = stats.f_frsize as u64;
    let bytes = |blocks: u64| blocks * block;
    Some((bytes(stats.f_bavail as u64), bytes(stats.f_blocks as u64)))
}

// shortcut: 只在 Linux（镜像）上检查剩余空间，其它系统要长期部署时再补。
#[cfg(not(target_os = "linux"))]
pub fn disk_space(_path: &Path) -> Option<(u64, u64)> {
    None
}

/// 目录占用达到 `limit`，或磁盘还需要腾出 `needed` 字节时，
/// 按修改时间从旧到新删除，返回释放的字节数。
fn trim_dir(root: &Path, limit: u64, needed: u64) -> Result<u64> {
    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total < limit && needed == 0 {
        return Ok(0);
    }
    let target = (limit / 10 * 8).min(total.saturating_sub(needed));
    files.sort_by_key(|(modified, _, _)| *modified);
    let mut cleared = 0;
    for (_, size, path) in files {
        if total <= target {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= size;
            cleared += size;
        }
    }
    Ok(cleared)
}

fn collect_files(root: &Path, files: &mut Vec<(SystemTime, u64, PathBuf)>) -> Result<()> {
    let entries =
        std::fs::read_dir(root).with_context(|| format!("读取目录失败: {}", root.display()))?;
    for entry in entries.flatten() {
        // 不跟随符号链接；读取期间被删掉的文件直接跳过。
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            collect_files(&entry.path(), files)?;
        } else if metadata.is_file() {
            let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((modified, metadata.len(), entry.path()));
        }
    }
    Ok(())
}

fn stats_blocking(config: &Config) -> Result<StorageStats> {
    let cache_bytes = dir_size(&config.cache_root())? + dir_size(&config.temp_root())?;
    let downloads_bytes = dir_size(&config.downloads_root())?;
    let database_bytes = database_size(config);
    Ok(StorageStats {
        cache_bytes,
        downloads_bytes,
        database_bytes,
        total_bytes: cache_bytes + downloads_bytes + database_bytes,
    })
}

fn clear_cache_blocking(config: &Config) -> Result<CacheClearResult> {
    let roots = [config.cache_root(), config.temp_root()];
    let before = roots
        .iter()
        .map(|root| dir_size(root))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .sum::<u64>();

    for root in &roots {
        clear_dir_entries(root)?;
    }

    let remaining = roots
        .iter()
        .map(|root| dir_size(root))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .sum::<u64>();

    Ok(CacheClearResult {
        cleared_bytes: before.saturating_sub(remaining),
        remaining_cache_bytes: remaining,
    })
}

/// 递归统计目录占用；目录不存在算 0。
fn dir_size(root: &Path) -> Result<u64> {
    let metadata = match std::fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(error).with_context(|| format!("读取目录信息失败: {}", root.display()));
        }
    };
    if !metadata.is_dir() {
        return Ok(metadata.len());
    }

    let mut total = 0u64;
    let entries =
        std::fs::read_dir(root).with_context(|| format!("读取目录失败: {}", root.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        // 符号链接不追进去：避免环形链接与统计到数据目录之外。
        match entry.file_type() {
            Ok(file_type) if file_type.is_symlink() => continue,
            Ok(file_type) if file_type.is_dir() => total += dir_size(&path)?,
            Ok(file_type) if file_type.is_file() => {
                total += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            }
            _ => {}
        }
    }
    Ok(total)
}

/// 删掉目录里的所有条目，但保留目录本身（后续写入无需重新建目录）。
fn clear_dir_entries(root: &Path) -> Result<()> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("读取目录失败: {}", root.display()));
        }
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let result = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => std::fs::remove_dir_all(&path),
            Ok(file_type) if file_type.is_symlink() => remove_symlink(&path),
            _ => std::fs::remove_file(&path),
        };
        if let Err(error) = result {
            // 单个文件删不掉（被占用）不应该让整次清理失败。
            tracing::warn!("清理缓存条目失败 {}: {error}", path.display());
        }
    }
    Ok(())
}

fn remove_symlink(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(path)
    }
}

/// 数据库主文件 + WAL / SHM 的大小。
fn database_size(config: &Config) -> u64 {
    let base = config.database_path();
    let mut total = file_size(&base);
    for suffix in ["-wal", "-shm"] {
        let mut path = base.clone().into_os_string();
        path.push(suffix);
        total += file_size(&PathBuf::from(path));
    }
    total
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(name: &str) -> Config {
        let dir = std::env::temp_dir().join(format!(
            "breeze_server_storage_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Config::new("127.0.0.1", 0, dir)
    }

    #[test]
    fn trimming_removes_the_oldest_files_first() {
        let config = temp_config("trim");
        config.ensure_data_dirs().unwrap();
        let root = config.cache_root();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        for (index, name) in ["old", "sub/mid", "new"].iter().enumerate() {
            let file = std::fs::File::create(root.join(name)).unwrap();
            file.set_len(100).unwrap();
            file.set_modified(
                SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(index as u64),
            )
            .unwrap();
        }
        assert_eq!(trim_dir(&root, 301, 0).unwrap(), 0);
        assert_eq!(trim_dir(&root, 260, 0).unwrap(), 100);
        assert!(!root.join("old").exists());
        assert!(root.join("sub/mid").exists() && root.join("new").exists());
        // 没到上限，但磁盘还差空间。
        assert_eq!(trim_dir(&root, u64::MAX, 50).unwrap(), 100);
        assert!(!root.join("sub/mid").exists() && root.join("new").exists());
    }

    #[test]
    fn low_disk_space_asks_for_room() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(shortfall(128 * MB, 1024 * MB), 0);
        assert_eq!(shortfall(100 * MB, 1024 * MB), 156 * MB);
        // 小磁盘按比例保留，不会一直清空缓存。
        assert_eq!(shortfall(20 * MB, 80 * MB), 0);
        assert_eq!(shortfall(0, 0), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn disk_space_is_readable() {
        let (free, total) = disk_space(&std::env::temp_dir()).unwrap();
        assert!(total > 0 && free <= total);
    }

    #[tokio::test]
    async fn stats_split_cache_downloads_and_database() {
        let config = temp_config("stats");
        config.ensure_data_dirs().unwrap();
        std::fs::write(config.cache_root().join("a.bin"), vec![0u8; 100]).unwrap();
        std::fs::write(config.temp_root().join("b.bin"), vec![0u8; 50]).unwrap();
        std::fs::write(config.downloads_root().join("c.bin"), vec![0u8; 10]).unwrap();
        std::fs::write(config.database_path(), vec![0u8; 20]).unwrap();

        let stats = stats(config.clone()).await.unwrap();
        assert_eq!(stats.cache_bytes, 150);
        assert_eq!(stats.downloads_bytes, 10);
        assert_eq!(stats.database_bytes, 20);
        assert_eq!(stats.total_bytes, 180);
    }

    #[tokio::test]
    async fn clear_cache_keeps_downloads_and_database() {
        let config = temp_config("clear");
        config.ensure_data_dirs().unwrap();
        std::fs::create_dir_all(config.cache_root().join("images")).unwrap();
        std::fs::write(config.cache_root().join("images/x.bin"), vec![0u8; 80]).unwrap();
        std::fs::write(config.temp_root().join("y.bin"), vec![0u8; 20]).unwrap();
        std::fs::write(config.downloads_root().join("keep.bin"), vec![0u8; 30]).unwrap();
        std::fs::write(config.database_path(), vec![0u8; 40]).unwrap();

        let result = clear_cache(config.clone()).await.unwrap();
        assert_eq!(result.cleared_bytes, 100);
        assert_eq!(result.remaining_cache_bytes, 0);
        assert!(config.cache_root().is_dir());
        assert!(config.temp_root().is_dir());
        assert!(config.downloads_root().join("keep.bin").exists());
        assert!(config.database_path().exists());
    }

    #[tokio::test]
    async fn clear_cache_on_missing_dirs_is_a_noop() {
        let config = temp_config("empty");
        let result = clear_cache(config).await.unwrap();
        assert_eq!(result, CacheClearResult::default());
    }
}
