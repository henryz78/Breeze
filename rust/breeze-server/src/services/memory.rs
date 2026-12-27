//! 控制常驻内存：约束 glibc 的内存分配器，定期释放空闲的插件。

use std::time::Duration;

use crate::state::AppState;

/// 插件多久没用就释放。够长，连续浏览时不会反复加载。
const PLUGIN_IDLE: Duration = Duration::from_secs(10 * 60);

const CHECK_INTERVAL: Duration = Duration::from_secs(60);

/// 限制 glibc 的内存池数量，并固定归还阈值；要在创建线程前调用。
///
/// 每个插件有自己的线程，而 glibc 默认按线程分池（最多核数 × 8 个），用完的内存
/// 散落在各个池里还不回去：30 个插件各搜索一次后，常驻内存约为限制后的两倍。
pub fn configure_allocator() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        const THRESHOLD: libc::c_int = 128 * 1024;
        // SAFETY: `mallopt` 只修改分配器参数，可以随时调用。
        unsafe {
            libc::mallopt(libc::M_ARENA_MAX, 2);
            libc::mallopt(libc::M_MMAP_THRESHOLD, THRESHOLD);
            libc::mallopt(libc::M_TRIM_THRESHOLD, THRESHOLD);
        }
    }
}

/// 本进程占用的内存与机器的总内存（字节）；只有 Linux 上有。
pub fn usage() -> Option<(u64, u64)> {
    let used = read_kilobytes("/proc/self/status", "VmRSS:")?;
    let total = read_kilobytes("/proc/meminfo", "MemTotal:")?;
    Some((used * 1024, total * 1024))
}

fn read_kilobytes(path: &str, field: &str) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().find_map(|line| line.strip_prefix(field))?;
    line.split_whitespace().next()?.parse().ok()
}

/// 定期释放空闲的插件，并把腾出的内存还给系统。
pub async fn release_idle_plugins(state: AppState) {
    let mut interval = tokio::time::interval(CHECK_INTERVAL);
    loop {
        interval.tick().await;
        let released = state.plugins.release_idle(PLUGIN_IDLE).await;
        if released > 0 {
            // 插件的线程收到通知后才退出，稍等它们清理完。
            tokio::time::sleep(Duration::from_secs(2)).await;
            trim();
            tracing::debug!("released {released} idle plugins");
        }
    }
}

fn trim() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `malloc_trim` 线程安全，只归还空闲页。
    unsafe {
        libc::malloc_trim(0);
    }
}
