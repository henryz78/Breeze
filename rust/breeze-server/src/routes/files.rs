//! 网页端的文件操作接口，范围见 [`FileSpace`]。

use std::path::PathBuf;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use breeze_core::{comic_archive, data_backup};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom};

use crate::error::{ApiError, ApiResult};
use crate::services::files::FileSpace;
use crate::state::AppState;

const CHUNK_BYTES: usize = 256 * 1024;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Operation {
    path: String,
    to: String,
    recursive: bool,
    data_dir: String,
    download_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ContentQuery {
    path: String,
    /// 指定后作为附件下载。
    name: Option<String>,
    /// 读完即删，用于一次性的导出文件。
    #[serde(default)]
    once: bool,
    /// 只读一段：起始位置与长度。写入时表示从这里接着写，用于分块上传。
    #[serde(default)]
    offset: u64,
    length: Option<u64>,
}

/// `POST /api/v1/files/{operation}`
pub async fn operate(
    State(state): State<AppState>,
    Path(operation): Path<String>,
    Json(request): Json<Operation>,
) -> ApiResult<Json<Value>> {
    let space = FileSpace::new(&state.config);
    tokio::task::spawn_blocking(move || run(&space, &operation, &request))
        .await
        .map_err(ApiError::internal)?
        .map(Json)
}

fn run(space: &FileSpace, operation: &str, request: &Operation) -> ApiResult<Value> {
    let path = request.path.as_str();
    match operation {
        "stat" => return Ok(json!({ "entry": space.stat(path).map_err(io_error)? })),
        "list" => {
            let entries = space.list(path, request.recursive).map_err(io_error)?;
            return Ok(json!({ "entries": entries }));
        }
        "create-dir" => space.create_dir(path).map_err(io_error)?,
        "delete" => space.delete(path, request.recursive).map_err(io_error)?,
        "copy" => space.copy(path, &request.to).map_err(io_error)?,
        "rename" => space.rename(path, &request.to).map_err(io_error)?,
        "extract-comic" => comic_archive::extract_comic_archive_blocking(
            &resolve(space, path)?,
            &resolve(space, &request.to)?,
        )
        .map_err(|error| archive_error(space, error))?,
        "extract-backup" => data_backup::extract_data_backup_zip_blocking(
            &resolve(space, path)?,
            &resolve(space, &request.to)?,
        )
        .map_err(|error| archive_error(space, error))?,
        "backup-config" => {
            let config = data_backup::read_data_backup_config_blocking(&resolve(space, path)?)
                .map_err(|error| archive_error(space, error))?;
            return Ok(json!({ "config": config }));
        }
        "create-backup" => {
            let downloads = request
                .download_dir
                .as_deref()
                .map(|dir| resolve(space, dir))
                .transpose()?;
            data_backup::create_data_backup_zip_blocking(
                &resolve(space, path)?,
                &resolve(space, &request.data_dir)?,
                downloads.as_deref(),
            )
            .map_err(ApiError::internal)?;
        }
        _ => return Err(ApiError::not_found("unknown file operation")),
    }
    Ok(json!({}))
}

fn resolve(space: &FileSpace, path: &str) -> ApiResult<String> {
    let resolved = space.resolve(path).map_err(io_error)?;
    Ok(resolved.to_string_lossy().into_owned())
}

/// `GET /api/v1/files/content`
pub async fn read(
    State(state): State<AppState>,
    Query(query): Query<ContentQuery>,
) -> ApiResult<Response> {
    let path = FileSpace::new(&state.config)
        .resolve(&query.path)
        .map_err(io_error)?;
    let mut file = tokio::fs::File::open(&path).await.map_err(io_error)?;
    let metadata = file.metadata().await?;
    if !metadata.is_file() {
        return Err(ApiError::bad_request("not a file"));
    }
    let available = metadata.len().saturating_sub(query.offset);
    let length = query
        .length
        .map_or(available, |length| length.min(available));
    file.seek(SeekFrom::Start(query.offset)).await?;
    let file = file.take(length);
    let discard = Discard(query.once.then_some(path));
    let body = stream::unfold(Some((file, discard)), |current| async move {
        let (mut file, discard) = current?;
        let mut buffer = vec![0; CHUNK_BYTES];
        match file.read(&mut buffer).await {
            Ok(0) => None,
            Ok(count) => {
                buffer.truncate(count);
                Some((Ok(Bytes::from(buffer)), Some((file, discard))))
            }
            Err(error) => Some((Err(error), None)),
        }
    });
    let mut response = Response::new(Body::from_stream(body));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_LENGTH, length.into());
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(name) = &query.name {
        let name: String = name
            .chars()
            .map(|char| match char {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' => char,
                _ => '_',
            })
            .collect();
        let value = HeaderValue::from_str(&format!("attachment; filename=\"{name}\""))
            .map_err(ApiError::internal)?;
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

/// 响应结束（包括中途断开）时删除文件。
struct Discard(Option<PathBuf>);

impl Drop for Discard {
    fn drop(&mut self) {
        if let Some(path) = &self.0
            && let Err(error) = std::fs::remove_file(path)
        {
            tracing::warn!("failed to remove {}: {error}", path.display());
        }
    }
}

/// `PUT /api/v1/files/content`：边收边写，传完才替换目标文件。
///
/// `offset` 大于 0 时直接写进已有文件：反向代理常限制单次请求的大小，大文件要分块传。
pub async fn write(
    State(state): State<AppState>,
    Query(query): Query<ContentQuery>,
    body: Body,
) -> ApiResult<StatusCode> {
    let path = FileSpace::new(&state.config)
        .resolve(&query.path)
        .map_err(io_error)?;
    if query.offset > 0 {
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .await
            .map_err(io_error)?;
        if file.metadata().await?.len() < query.offset {
            return Err(ApiError::conflict("the previous part is incomplete"));
        }
        file.set_len(query.offset).await?;
        file.seek(SeekFrom::Start(query.offset)).await?;
        save_body(file, body).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    let temporary = breeze_core::paths::temporary_path_for(&path);
    let discard = Discard(Some(temporary.clone()));
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(io_error)?;
    }
    let file = tokio::fs::File::create(&temporary)
        .await
        .map_err(io_error)?;
    save_body(file, body).await?;
    tokio::fs::rename(&temporary, &path)
        .await
        .map_err(io_error)?;
    let mut discard = discard;
    discard.0 = None;
    Ok(StatusCode::NO_CONTENT)
}

async fn save_body(mut file: tokio::fs::File, body: Body) -> ApiResult<()> {
    let mut body = body.into_data_stream();
    while let Some(chunk) = body.next().await {
        let chunk =
            chunk.map_err(|error| ApiError::bad_request(format!("upload interrupted: {error}")))?;
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(())
}

fn io_error(error: std::io::Error) -> ApiError {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => ApiError::not_found(error.to_string()),
        ErrorKind::PermissionDenied | ErrorKind::InvalidInput | ErrorKind::InvalidData => {
            ApiError::bad_request(error.to_string())
        }
        ErrorKind::AlreadyExists
        | ErrorKind::DirectoryNotEmpty
        | ErrorKind::NotADirectory
        | ErrorKind::IsADirectory
        | ErrorKind::CrossesDevices
        | ErrorKind::ResourceBusy => ApiError::conflict(error.to_string()),
        _ => ApiError::internal(error),
    }
}

/// 压缩包损坏、缺少内容等都是用户选错了文件，把原因告诉用户。
fn archive_error(space: &FileSpace, error: anyhow::Error) -> ApiError {
    ApiError::bad_request(space.hide_real_paths(&format!("{error:#}")))
}
