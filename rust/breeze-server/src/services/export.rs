//! 流式 ZIP / CBZ 导出。
//!
//! 直接从磁盘上的原始文件读、以 Store（不压缩）方式写进 ZIP 字节流，
//! **不落临时压缩包**：一边打包一边通过有界 channel 推给 HTTP 响应。
//! 图片格式自身已经压缩过，Store 是正确选择，也让导出速度接近磁盘带宽。

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use axum::body::Bytes;
use breeze_core::paths;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::db::downloads::{ChapterRecord, ComicRecord};
use crate::download_model::{Chapter, text};

/// 每次 flush 到响应体的目标大小。
const CHUNK_SIZE: usize = 256 * 1024;
/// 有界 channel 容量：慢客户端最多拖住这条管道，不会把整包读进内存。
const CHANNEL_CAPACITY: usize = 8;

/// 导出条目的数据来源。
#[derive(Clone, Debug)]
pub enum ExportSource {
    /// 磁盘上的文件（逐块读，不整读进内存）。
    File(PathBuf),
    /// 内存里的小文件（comic_info.json 之类）。
    Bytes(Vec<u8>),
}

/// ZIP 里的一个条目。
#[derive(Clone, Debug)]
pub struct ExportEntry {
    /// ZIP 内路径（用 `/` 分隔）。
    pub name: String,
    pub source: ExportSource,
}

/// 导出包的格式版本，与 Dart 侧 `mainVersion` 一致。
const FORMAT_VERSION: &str = "v2";

/// 整本漫画的导出内容，与 App 导出的 ZIP 同格式，App 和网页端都能再导入：
///
/// - `comic_info.json`：原始详情；
/// - `processed_comic_info.json`：章节名、图片名换成包内的目录名、文件名；
/// - `cover.<扩展名>` 与 `<序号>.<章节名>/<页序号>.<扩展名>`。
pub fn comic_entries(
    record: &ComicRecord,
    mut chapters: Vec<&ChapterRecord>,
    root: &Path,
) -> Vec<ExportEntry> {
    chapters.sort_by_key(|chapter| chapter.chapter.order);
    let asset = |chapter: &str, name: &str| {
        paths::download_asset_path(root, &record.source, &record.comic_id, chapter, name)
            .ok()
            .filter(|path| path.is_file())
    };

    let mut files = Vec::new();
    let cover = &record.detail["comicInfo"]["cover"];
    let cover_name = [&cover["extern"]["path"], &cover["path"]]
        .into_iter()
        .map(|value| text(Some(value)))
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| format!("{}.jpg", record.comic_id));
    if let Some(path) = asset("", &cover_name) {
        files.push(ExportEntry {
            name: format!("cover.{}", entry_extension(&cover_name, &path)),
            source: ExportSource::File(path),
        });
    }
    for (index, item) in chapters.iter().enumerate() {
        let folder = chapter_folder(&item.chapter, index, chapters.len());
        for page in &item.pages {
            if let Some(path) = asset(&item.chapter.storage_id, &page.path) {
                let extension = entry_extension(&page.path, &path);
                let name = page_name(page.index as usize, item.pages.len(), &extension);
                files.push(ExportEntry {
                    name: format!("{folder}/{name}"),
                    source: ExportSource::File(path),
                });
            }
        }
    }

    let extension =
        |chapter: &str, name: &str| asset(chapter, name).map(|path| entry_extension(name, &path));
    let mut entries = info_entries(&record.source, &record.detail, &chapters, extension);
    entries.append(&mut files);
    entries
}

/// 导出包里的两份 JSON。
///
/// `chapters` 要已按序号排好；`extension` 按章节目录 id 与图片路径给出扩展名，
/// 没有这张图时返回 `None`。
pub fn info_entries(
    source: &str,
    detail: &Value,
    chapters: &[&ChapterRecord],
    extension: impl Fn(&str, &str) -> Option<String>,
) -> Vec<ExportEntry> {
    let mut processed_eps = Vec::new();
    let mut processed_chapters = Vec::new();
    let mut original = detail.clone();
    if !original.is_object() {
        original = json!({});
    }
    let eps = original["eps"].as_array().cloned().unwrap_or_default();
    for (index, record) in chapters.iter().enumerate() {
        let chapter = &record.chapter;
        let folder = chapter_folder(chapter, index, chapters.len());

        // 缺文件的页也保留条目：导入时按位置对应原始图片。
        let mut images = record.stored["images"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for (page, image) in record.pages.iter().zip(&mut images) {
            let extension = extension(&chapter.storage_id, &page.path);
            let extension = extension.unwrap_or_else(|| "webp".to_string());
            let name = page_name(page.index as usize, record.pages.len(), &extension);
            if !image.is_object() {
                *image = json!({});
            }
            image["name"] = json!(name);
            image["path"] = json!(name);
        }

        let identity = |mut value: Value| {
            value["name"] = json!(folder);
            value["order"] = json!(index + 1);
            value["logicalKey"] = json!(chapter.id);
            value["requestId"] = json!(chapter.request_id);
            value
        };
        let ep = eps
            .iter()
            .find(|ep| {
                ["logicalKey", "requestId", "id"].iter().any(|key| {
                    let id = text(ep.get(*key));
                    !id.is_empty() && (id == chapter.id || id == chapter.request_id)
                })
            })
            .cloned()
            .unwrap_or_else(|| json!({}));
        processed_eps.push(identity(ep));
        let mut stored = identity(record.stored.clone());
        stored["images"] = json!(images);
        processed_chapters.push(stored);
    }

    if !original["extern"].is_object() {
        original["extern"] = json!({});
    }
    original["extern"]["version"] = json!(FORMAT_VERSION);
    original["extern"]["source"] = json!(source);
    original["extern"]["downloadChapters"] = chapters
        .iter()
        .map(|record| record.stored.clone())
        .collect();
    let mut processed = original.clone();
    processed["eps"] = json!(processed_eps);
    processed["extern"]["downloadChapters"] = json!(processed_chapters);

    [
        ("comic_info.json", &original),
        ("processed_comic_info.json", &processed),
    ]
    .into_iter()
    .map(|(name, value)| ExportEntry {
        name: name.to_string(),
        source: ExportSource::Bytes(value.to_string().into_bytes()),
    })
    .collect()
}

/// 章节在包内的目录名；`index` 从 0 开始，只有一章时不带序号。
pub fn chapter_folder(chapter: &Chapter, index: usize, count: usize) -> String {
    let title = safe_entry_name(
        &chapter.title,
        &safe_entry_name(&chapter.storage_id, "chapter"),
    );
    if count > 1 {
        format!("{}.{title}", index + 1)
    } else {
        title
    }
}

/// 图片在包内的文件名；`index` 从 0 开始，补零到同样的位数。
pub fn page_name(index: usize, count: usize, extension: &str) -> String {
    let width = count.to_string().len();
    format!("{:0width$}.{extension}", index + 1)
}

/// 章节图片是否都已不在磁盘上（例如下载目录被手动清空）。
pub fn has_no_pages(entries: &[ExportEntry]) -> bool {
    !entries
        .iter()
        .any(|entry| matches!(entry.source, ExportSource::File(_)) && entry.name.contains('/'))
}

/// 生成一个流式 ZIP 响应体。
///
/// 条目可以边打包边产生；其中一个是错误时中断响应，浏览器会把这次下载标为失败。
pub fn stream_zip<I>(entries: I) -> ReceiverStream<Result<Bytes, io::Error>>
where
    I: IntoIterator<Item = io::Result<ExportEntry>> + Send + 'static,
{
    stream_with(entries, write_archive)
}

/// 网页存进浏览器用的格式：每个文件依次是名字长度、名字、内容长度、内容，长度为大端 u32。
///
/// ZIP 要收完才能读；这种格式浏览器可以边收边存，大本漫画不会占满手机内存。
pub fn stream_frames<I>(entries: I) -> ReceiverStream<Result<Bytes, io::Error>>
where
    I: IntoIterator<Item = io::Result<ExportEntry>> + Send + 'static,
{
    stream_with(entries, write_frames)
}

fn stream_with<I, W>(entries: I, write: W) -> ReceiverStream<Result<Bytes, io::Error>>
where
    I: Send + 'static,
    W: FnOnce(I, mpsc::Sender<Result<Bytes, io::Error>>) -> io::Result<()> + Send + 'static,
{
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::task::spawn_blocking(move || {
        if let Err(error) = write(entries, tx.clone()) {
            // 客户端断开时 send 会失败，无需再报。
            let _ = tx.blocking_send(Err(error));
        }
    });
    ReceiverStream::new(rx)
}

fn write_archive(
    entries: impl IntoIterator<Item = io::Result<ExportEntry>>,
    tx: mpsc::Sender<Result<Bytes, io::Error>>,
) -> io::Result<()> {
    let writer = ChannelWriter::new(tx);
    // `new_stream` 只需要 Write：ZIP 尾部用 data descriptor，不需要回填偏移。
    let mut zip = zip::ZipWriter::new_stream(writer);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);

    for entry in entries {
        let entry = entry?;
        zip.start_file(entry.name.as_str(), options)
            .map_err(to_io_error)?;
        match entry.source {
            ExportSource::Bytes(bytes) => zip.write_all(&bytes)?,
            ExportSource::File(path) => {
                let mut file = std::fs::File::open(&path)?;
                io::copy(&mut file, &mut zip)?;
            }
        }
    }

    // `new_stream` 的 finish 返回 StreamWriter，取出内部的 channel writer 再收尾。
    let writer = zip.finish().map_err(to_io_error)?.into_inner();
    writer.finish()
}

fn write_frames(
    entries: impl IntoIterator<Item = io::Result<ExportEntry>>,
    tx: mpsc::Sender<Result<Bytes, io::Error>>,
) -> io::Result<()> {
    let mut writer = ChannelWriter::new(tx);
    for entry in entries {
        let entry = entry?;
        let content = match entry.source {
            ExportSource::Bytes(bytes) => bytes,
            ExportSource::File(path) => std::fs::read(path)?,
        };
        for part in [entry.name.as_bytes(), content.as_slice()] {
            let length = u32::try_from(part.len()).map_err(io::Error::other)?;
            writer.write_all(&length.to_be_bytes())?;
            writer.write_all(part)?;
        }
    }
    writer.finish()
}

fn to_io_error(error: zip::result::ZipError) -> io::Error {
    match error {
        zip::result::ZipError::Io(error) => error,
        other => io::Error::new(io::ErrorKind::InvalidData, other.to_string()),
    }
}

/// 把 `ZipWriter` 的写入切成块，逐个推进 channel。
struct ChannelWriter {
    tx: mpsc::Sender<Result<Bytes, io::Error>>,
    buffer: Vec<u8>,
}

impl ChannelWriter {
    fn new(tx: mpsc::Sender<Result<Bytes, io::Error>>) -> Self {
        Self {
            tx,
            buffer: Vec::with_capacity(CHUNK_SIZE),
        }
    }

    /// 推完剩余字节后关掉发送端，让响应流正常结束。
    fn finish(mut self) -> io::Result<()> {
        self.flush_chunk()
    }

    fn flush_chunk(&mut self) -> io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let chunk = std::mem::take(&mut self.buffer);
        self.tx
            .blocking_send(Ok(Bytes::from(chunk)))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "client disconnected"))
    }
}

impl Write for ChannelWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        // 大块直接推，小块先攒着，避免每个 ZIP 头都单独走一次 channel。
        if data.len() >= CHUNK_SIZE {
            self.flush_chunk()?;
            self.tx
                .blocking_send(Ok(Bytes::copy_from_slice(data)))
                .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "client disconnected"))?;
            return Ok(data.len());
        }
        self.buffer.extend_from_slice(data);
        if self.buffer.len() >= CHUNK_SIZE {
            self.flush_chunk()?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_chunk()
    }
}

/// 导出条目的扩展名。
///
/// 磁盘上的文件名是 hash（没有扩展名），所以优先用资产 key 里的扩展名；
/// key 里也没有时按文件头魔数判断，最后兜底 `webp`。
pub fn entry_extension(asset_key: &str, path: &std::path::Path) -> String {
    named_extension(asset_key).unwrap_or_else(|| sniff_extension(path).to_string())
}

/// 同 [`entry_extension`]，图片内容在内存里。
pub fn image_extension(asset_key: &str, bytes: &[u8]) -> String {
    named_extension(asset_key).unwrap_or_else(|| magic_extension(bytes).to_string())
}

fn named_extension(asset_key: &str) -> Option<String> {
    let extension = std::path::Path::new(asset_key).extension()?.to_str()?;
    let lower = extension.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" | "heic" | "bmp"
    )
    .then_some(lower)
}

fn sniff_extension(path: &std::path::Path) -> &'static str {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return "webp";
    };
    let mut head = [0u8; 16];
    let read = file.read(&mut head).unwrap_or(0);
    magic_extension(&head[..read])
}

fn magic_extension(bytes: &[u8]) -> &'static str {
    match super::image::detect_content_type(bytes) {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/avif" => "avif",
        "image/heic" => "heic",
        "image/bmp" => "bmp",
        _ => "webp",
    }
}

/// 文件名最多 255 字节，给序号和扩展名留出余量。
const MAX_NAME_BYTES: usize = 230;

/// 生成安全的 ZIP 内文件名（去掉路径分隔符等危险字符，过长时截断）。
pub fn safe_entry_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect();
    let cleaned = cleaned.trim_matches(['.', ' ']);
    if cleaned.is_empty() {
        return fallback.to_string();
    }
    cleaned[..cleaned.floor_char_boundary(MAX_NAME_BYTES)]
        .trim_end_matches(['.', ' '])
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_extensions_from_key_then_magic() {
        let dir = std::env::temp_dir().join("breeze_server_export_ext");
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("hash-without-extension");
        std::fs::write(&png, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).unwrap();
        assert_eq!(entry_extension("00001.png", &png), "png");
        assert_eq!(entry_extension("00001.JPEG", &png), "jpeg");
        assert_eq!(entry_extension("https://x/a.webp", &png), "webp");
        // key 无扩展名时按魔数
        assert_eq!(entry_extension("00001", &png), "png");
        assert_eq!(image_extension("00001", b"\xFF\xD8\xFF\xE0"), "jpg");
        assert_eq!(image_extension("00001.PNG", b""), "png");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitizes_entry_names() {
        assert_eq!(safe_entry_name("a/b:c*?", "x"), "a_b_c__");
        assert_eq!(safe_entry_name("   ", "fallback"), "fallback");
        assert_eq!(safe_entry_name("..", "fallback"), "fallback");
        assert_eq!(safe_entry_name("Chapter 1", "x"), "Chapter 1");
        assert_eq!(safe_entry_name(&"漫".repeat(200), "x"), "漫".repeat(76));
    }
}
