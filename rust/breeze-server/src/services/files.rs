//! 网页端的文件操作。
//!
//! App 里的本地导入、漫画编辑、备份都直接读写本地文件；网页端沿用同一份代码，
//! 把文件操作转发到这里。能访问的只有三个目录：
//! - `/downloads`：下载资产；
//! - `/files`：用户导入的字体等长期保留的文件；
//! - `/cache`：临时工作区（`<data-dir>/temp/files`），服务启动时清空。

use std::ffi::OsStr;
use std::fs::Metadata;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::config::Config;

pub(super) const FILES_DIR_NAME: &str = "files";
const WORKSPACE_DIR_NAME: &str = "files";

#[derive(Debug, Serialize)]
pub struct FileInfo {
    /// 客户端看到的路径。
    pub path: String,
    /// `file` / `directory`。
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub size: u64,
    /// 毫秒时间戳。
    pub modified: u64,
}

#[derive(Clone, Debug)]
pub struct FileSpace {
    downloads: PathBuf,
    files: PathBuf,
    workspace: PathBuf,
}

impl FileSpace {
    pub fn new(config: &Config) -> Self {
        Self {
            downloads: config.downloads_root(),
            files: config.data_dir.join(FILES_DIR_NAME),
            workspace: config.temp_root().join(WORKSPACE_DIR_NAME),
        }
    }

    /// 清空上次运行留下的临时文件。
    pub fn reset_workspace(&self) -> std::io::Result<()> {
        match std::fs::remove_dir_all(&self.workspace) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => std::fs::create_dir_all(&self.workspace),
        }
    }

    /// 把客户端路径换成磁盘路径，越界时报 `PermissionDenied`。
    ///
    /// 解压出来的内容可能带符号链接，所以除了检查路径本身，还要确认实际指向的
    /// 位置没有离开目录。
    pub fn resolve(&self, path: &str) -> std::io::Result<PathBuf> {
        let mut segments = path.strip_prefix('/').ok_or_else(denied)?.splitn(2, '/');
        let root = match segments.next() {
            Some("downloads") => &self.downloads,
            Some("files") => &self.files,
            Some("cache") => &self.workspace,
            _ => return Err(denied()),
        };
        let relative = Path::new(segments.next().unwrap_or_default());
        if !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return Err(denied());
        }
        // 工作区可能被「清理缓存」删掉，用到时补上。
        std::fs::create_dir_all(root)?;
        let target = root.join(relative);
        let existing = target
            .ancestors()
            .find(|candidate| candidate.symlink_metadata().is_ok())
            .unwrap_or(root);
        if !existing.canonicalize()?.starts_with(root.canonicalize()?) {
            return Err(denied());
        }
        Ok(target)
    }

    fn is_root(&self, path: &Path) -> bool {
        [&self.downloads, &self.files, &self.workspace]
            .into_iter()
            .any(|root| path == root)
    }

    /// 把错误信息里的真实路径换成客户端看到的路径。
    pub fn hide_real_paths(&self, message: &str) -> String {
        [
            (&self.workspace, "/cache"),
            (&self.files, "/files"),
            (&self.downloads, "/downloads"),
        ]
        .into_iter()
        .fold(message.to_string(), |message, (real, shown)| {
            message.replace(&*real.to_string_lossy(), shown)
        })
    }

    pub fn stat(&self, path: &str) -> std::io::Result<Option<FileInfo>> {
        match std::fs::metadata(self.resolve(path)?) {
            Ok(metadata) => Ok(Some(describe(path.to_string(), &metadata))),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn list(&self, path: &str, recursive: bool) -> std::io::Result<Vec<FileInfo>> {
        let mut found = Vec::new();
        let mut pending = vec![(self.resolve(path)?, path.trim_end_matches('/').to_string())];
        while let Some((directory, prefix)) = pending.pop() {
            for entry in std::fs::read_dir(directory)? {
                let entry = entry?;
                // 不跟随符号链接，也不返回它们。
                let metadata = entry.metadata()?;
                if metadata.is_symlink() {
                    continue;
                }
                let child = format!("{prefix}/{}", name_of(&entry.file_name())?);
                if recursive && metadata.is_dir() {
                    pending.push((entry.path(), child.clone()));
                }
                found.push(describe(child, &metadata));
            }
        }
        Ok(found)
    }

    pub fn create_dir(&self, path: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(self.resolve(path)?)
    }

    pub fn delete(&self, path: &str, recursive: bool) -> std::io::Result<()> {
        let target = self.resolve(path)?;
        if !target.symlink_metadata()?.is_dir() {
            return std::fs::remove_file(target);
        }
        if !recursive {
            return std::fs::remove_dir(target);
        }
        std::fs::remove_dir_all(&target)?;
        if self.is_root(&target) {
            std::fs::create_dir_all(&target)?;
        }
        Ok(())
    }

    pub fn copy(&self, from: &str, to: &str) -> std::io::Result<()> {
        std::fs::copy(self.resolve(from)?, self.resolve(to)?).map(drop)
    }

    pub fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        let source = self.resolve(from)?;
        if self.is_root(&source) {
            return Err(denied());
        }
        std::fs::rename(source, self.resolve(to)?)
    }
}

fn denied() -> Error {
    Error::new(ErrorKind::PermissionDenied, "path is not accessible")
}

fn name_of(name: &OsStr) -> std::io::Result<&str> {
    name.to_str()
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "file name is not valid UTF-8"))
}

fn describe(path: String, metadata: &Metadata) -> FileInfo {
    FileInfo {
        path,
        kind: if metadata.is_dir() {
            "directory"
        } else {
            "file"
        },
        size: metadata.len(),
        modified: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |elapsed| elapsed.as_millis() as u64),
    }
}
