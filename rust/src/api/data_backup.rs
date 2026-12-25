use anyhow::{Context, Result};
use breeze_core::data_backup;
use flutter_rust_bridge::frb;

/// 流式创建应用数据备份 zip。
///
/// - `data_dir` 下的所有文件/目录会放到 zip 根目录；Dart 侧应在这里准备好
///   `config.json` 与 `objectbox.json`。
/// - 若 `download_dir` 不为空，则其下所有内容会以 `downloads/` 为前缀打包。
/// - 全部使用 Stored（不压缩）方式写入，避免对图片等已压缩数据做无效压缩。
#[frb]
pub async fn create_data_backup_zip(
    zip_path: String,
    data_dir: String,
    download_dir: Option<String>,
) -> Result<()> {
    rquickjs_playground::global_handle()
        .spawn_blocking(move || {
            data_backup::create_data_backup_zip_blocking(
                &zip_path,
                &data_dir,
                download_dir.as_deref(),
            )
        })
        .await
        .context(rquickjs_playground::tr!("zip-backup-task-execution-failed"))?
}

/// 从数据备份 zip 中直接读取 config.json 内容。
#[frb]
pub async fn read_data_backup_config(zip_path: String) -> Result<String> {
    rquickjs_playground::global_handle()
        .spawn_blocking(move || data_backup::read_data_backup_config_blocking(&zip_path))
        .await
        .context(rquickjs_playground::tr!(
            "failed-to-execute-backup-config-read-task"
        ))?
}

/// 将数据备份 zip 解压到目标目录。
#[frb]
pub async fn extract_data_backup_zip(zip_path: String, extract_dir: String) -> Result<()> {
    rquickjs_playground::global_handle()
        .spawn_blocking(move || {
            data_backup::extract_data_backup_zip_blocking(&zip_path, &extract_dir)
        })
        .await
        .context(rquickjs_playground::tr!(
            "zip-extraction-task-execution-failed"
        ))?
}
