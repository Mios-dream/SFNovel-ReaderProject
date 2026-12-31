//! 已下载书籍的 EPUB、Markdown、TXT、有声和漫画导出。
//!
//! 入口 [`export`] 只负责解析格式、将读取与打包卸载到阻塞线程池，并保证桌面端
//! 导出通过同目录临时文件原子替换目标；每种格式的写出由同目录下的子模块独立实现。

mod audio;
mod comic;
mod epub;
mod markdown;
mod txt;

use super::atomic::{commit, ensure_parent_dir, temporary_path};
use super::book::{read_book_manifest, read_chapter_store, read_comic_chapters};
use super::paths::local_book_directory;
use crate::domain::content::normalize_chapter_text;
use crate::domain::error::{AppError, AppResult};
use crate::domain::library::{ExportFile, LibraryComicChapter, StoredChapter};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

/// 支持的导出格式。
#[derive(Clone, Copy)]
enum ExportFormat {
    Epub,
    Markdown,
    Txt,
    Audio,
    Comic,
}

impl ExportFormat {
    /// 解析前端传入的格式标识。
    ///
    /// # 参数
    /// - `value`：格式名称，例如 `epub`、`markdown`、`txt`、`audio`、`comic`。
    fn parse(value: &str) -> Option<Self> {
        match value {
            "epub" => Some(Self::Epub),
            "markdown" => Some(Self::Markdown),
            "txt" => Some(Self::Txt),
            "audio" => Some(Self::Audio),
            "comic" => Some(Self::Comic),
            _ => None,
        }
    }

    /// 导出文件的扩展名。
    fn extension(self) -> &'static str {
        match self {
            Self::Epub => "epub",
            Self::Markdown | Self::Audio | Self::Comic => "zip",
            Self::Txt => "txt",
        }
    }

    /// 建议的导出文件名。
    ///
    /// # 参数
    /// - `name`：本地书籍名称。
    fn file_name(self, name: &str) -> String {
        match self {
            Self::Epub => format!("{name}.epub"),
            Self::Audio => format!("{name}-有声.zip"),
            Self::Comic => format!("{name}-漫画.zip"),
            Self::Markdown | Self::Txt => format!("{name}.{}", self.extension()),
        }
    }

    /// 按格式写出文件。
    ///
    /// # 参数
    /// - `target`：写出目标路径（通常为同目录或缓存临时文件）。
    /// - `data`：已收集的书籍导出数据。
    fn write(self, target: &Path, data: &ExportData) -> AppResult<()> {
        match self {
            Self::Epub => epub::write(target, data),
            Self::Markdown => markdown::write(target, data),
            Self::Txt => txt::write(target, data),
            Self::Audio => audio::write(target, &data.audio_directory),
            Self::Comic => comic::write(target, data),
        }
    }
}

/// 一次导出所需的全部内容。
struct ExportData {
    name: String,
    title: String,
    author: String,
    description: String,
    chapters: Vec<StoredChapter>,
    audio_directory: PathBuf,
    image_directory: PathBuf,
    comic_chapters: Vec<LibraryComicChapter>,
}

impl ExportData {
    /// 确认所选格式确实有可导出的内容。
    fn ensure_not_empty(&self, format: ExportFormat) -> AppResult<()> {
        match format {
            ExportFormat::Audio => audio::ensure_available(&self.audio_directory)?,
            ExportFormat::Comic => comic::ensure_available(&self.comic_chapters)?,
            _ => {
                if self.chapters.is_empty() {
                    return Err(AppError::storage("这本书没有可导出的已下载文字章节"));
                }
            }
        }
        Ok(())
    }
}

/// 正文按 Markdown 图片语法 `![alt](reference)` 切分后的片段。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MarkdownSegment<'a> {
    /// 普通文本（含未闭合或格式无效的标记，绝不静默丢弃）。
    Text(&'a str),
    /// 合法的单行 Markdown 图片标记。
    Image { alt: &'a str, reference: &'a str },
}

/// 解析正文中所有的单行 Markdown 图片标记 `![alt](reference)`。
///
/// 约束：`alt` 中不允许出现 `]` 或换行符，`reference` 中不允许出现 `)` 或换行符；
/// 任何格式不完整的片段均保留为 [`MarkdownSegment::Text`]，避免误吞后续正文。
///
/// # 参数
/// - `input`：待解析的章节正文或单行文本。
pub(super) fn split_markdown_images(input: &str) -> Vec<MarkdownSegment<'_>> {
    let mut segments = Vec::new();
    let mut cursor = 0;

    while let Some(offset) = input[cursor..].find("![") {
        let start = cursor + offset;
        if start > cursor {
            segments.push(MarkdownSegment::Text(&input[cursor..start]));
        }
        if let Some((alt, reference, next)) = parse_markdown_image_at(input, start) {
            segments.push(MarkdownSegment::Image { alt, reference });
            cursor = next;
        } else {
            segments.push(MarkdownSegment::Text(&input[start..start + 2]));
            cursor = start + 2;
        }
    }

    if cursor < input.len() {
        segments.push(MarkdownSegment::Text(&input[cursor..]));
    }
    segments
}

/// 尝试解析从 `start`（指向 `![`）开始的单个 Markdown 图片标记。
fn parse_markdown_image_at(input: &str, start: usize) -> Option<(&str, &str, usize)> {
    let after = &input[start + 2..];
    let alt_stop = after.find([']', '\n', '\r'])?;
    if !after[alt_stop..].starts_with("](") {
        return None;
    }
    let alt = &after[..alt_stop];
    let ref_start = alt_stop + 2;
    let ref_tail = &after[ref_start..];
    let ref_stop = ref_tail.find([')', '\n', '\r'])?;
    if !ref_tail[ref_stop..].starts_with(')') {
        return None;
    }
    let reference = &ref_tail[..ref_stop];
    let next = start + 2 + ref_start + ref_stop + 1;
    Some((alt, reference, next))
}

/// 将本地书籍导出为 EPUB、Markdown、TXT、音频包或漫画包。
///
/// `output_path` 可以是桌面绝对路径，也可以是 Android 的 `content://` URI。
/// 读取与打包全部在阻塞线程池执行；桌面导出先写入同目录临时文件，完成后再原子替换。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `name`：本地书籍目录名。
/// - `format`：目标格式标识。
/// - `output_path`：目标文件路径或 `content://` URI。
///
/// # 错误
/// 格式不支持、书籍内容缺失、路径无效或写入失败时返回存储类错误。
pub(crate) async fn export(
    app: &tauri::AppHandle,
    name: &str,
    format: &str,
    output_path: &str,
) -> AppResult<ExportFile> {
    let format =
        ExportFormat::parse(format).ok_or_else(|| AppError::storage("不支持的导出格式"))?;
    let trimmed_name = name.trim().to_string();
    let requested_path = output_path.trim().to_string();
    let is_document_uri = requested_path.starts_with("content://");

    if is_document_uri {
        let temp_target = export_temp_path(app, format.extension())?;
        let app_clone = app.clone();
        let name_clone = trimmed_name.clone();
        let temp_for_write = temp_target.clone();
        let written = tokio::task::spawn_blocking(move || -> AppResult<()> {
            let data = load_export_data(&app_clone, &name_clone, format)?;
            format.write(&temp_for_write, &data)
        })
        .await
        .map_err(|error| storage_error("导出任务意外中断", error))
        .and_then(|inner| inner);

        let result = match written {
            Ok(()) => android_write_export(app, &temp_target, &requested_path).await,
            Err(error) => Err(error),
        };
        let _ = fs::remove_file(&temp_target);
        result?;
    } else {
        let target = PathBuf::from(&requested_path);
        if !has_expected_extension(&target, format.extension()) {
            return Err(AppError::storage(format!(
                "导出文件必须使用 .{} 扩展名",
                format.extension()
            )));
        }
        let app_clone = app.clone();
        let name_clone = trimmed_name.clone();
        tokio::task::spawn_blocking(move || -> AppResult<()> {
            let data = load_export_data(&app_clone, &name_clone, format)?;
            ensure_parent_dir(&target, "导出文件")?;
            let temp = temporary_path(&target);
            if let Err(error) = format.write(&temp, &data) {
                let _ = fs::remove_file(&temp);
                return Err(error);
            }
            commit(&temp, &target, "导出文件")
        })
        .await
        .map_err(|error| storage_error("导出任务意外中断", error))??;
    }

    Ok(ExportFile {
        href: requested_path,
        file_name: format.file_name(&trimmed_name),
    })
}

/// 创建唯一导出临时文件路径（供 Android `content://` 导出中转）。
///
/// 临时文件必须落在应用缓存目录：Android 13 以下的 `std::env::temp_dir` 返回
/// `/data/local/tmp`，应用进程无写权限，会直接以 `Permission denied` 失败。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `extension`：临时文件扩展名。
fn export_temp_path(app: &tauri::AppHandle, extension: &str) -> AppResult<PathBuf> {
    use tauri::Manager;
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| AppError::storage(format!("无法解析导出临时目录：{error}")))?;
    fs::create_dir_all(&directory)
        .map_err(|error| AppError::storage(format!("无法创建导出临时目录：{error}")))?;
    Ok(directory.join(format!(
        ".sf-export-{}.{}",
        uuid::Uuid::new_v4(),
        extension
    )))
}

/// 把临时导出文件写入 Android `content://` 目标。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `source`：已完成写入的本地临时文件。
/// - `uri`：Android 文档提供器返回的目标 URI。
async fn android_write_export(
    _app: &tauri::AppHandle,
    _source: &Path,
    _uri: &str,
) -> AppResult<()> {
    #[cfg(target_os = "android")]
    return crate::adapters::platform::android::write_export_to_uri(_app, _source, _uri).await;
    #[cfg(not(target_os = "android"))]
    Err(AppError::storage("当前平台不支持 content:// 导出位置"))
}

/// 读取书籍清单与章节内容，按格式补齐所需的元数据。
fn load_export_data(
    app: &tauri::AppHandle,
    name: &str,
    format: ExportFormat,
) -> AppResult<ExportData> {
    let directory = local_book_directory(app, name)?;
    let metadata = read_book_manifest(&directory)?;
    let store = read_chapter_store(&directory)?;
    let mut chapters: Vec<_> = store.chapters.into_values().collect();
    chapters.sort_by_key(|chapter| (chapter.volume_index, chapter.chapter_index, chapter.id));
    normalize_chapters(&mut chapters);
    let comic_chapters = match format {
        ExportFormat::Comic => read_comic_chapters(&directory)?,
        _ => Vec::new(),
    };
    let work = match format {
        ExportFormat::Audio => metadata.audio.as_ref(),
        ExportFormat::Comic => metadata.comic.as_ref(),
        _ => metadata.novel.as_ref(),
    };
    let data = ExportData {
        name: name.to_string(),
        title: work
            .and_then(|work| work.title.clone())
            .unwrap_or_else(|| name.to_string()),
        author: work
            .and_then(|work| work.author.clone())
            .unwrap_or_else(|| "未知作者".to_string()),
        description: work
            .and_then(|work| work.description.clone())
            .unwrap_or_default(),
        chapters,
        audio_directory: directory.join("audio"),
        image_directory: directory.join("imgs"),
        comic_chapters,
    };
    data.ensure_not_empty(format)?;
    Ok(data)
}

/// 判断路径是否为绝对路径且扩展名符合要求。
fn has_expected_extension(path: &Path, expected: &str) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case(expected))
}

/// 按阅读顺序导出前统一章节正文格式。
///
/// 存量书可能仍是带 CRLF 与 U+00A0 的旧格式，不统一会在纯文本里露出不可见字符。
fn normalize_chapters(chapters: &mut [StoredChapter]) {
    for chapter in chapters {
        chapter.content = normalize_chapter_text(&chapter.content);
    }
}

/// 提取章节正文引用的本地插图相对路径，去重并保持出现顺序。
fn local_image_references(chapters: &[StoredChapter]) -> Vec<String> {
    let mut references = Vec::new();
    let mut seen = HashSet::new();
    for chapter in chapters {
        for segment in split_markdown_images(&chapter.content) {
            let MarkdownSegment::Image { reference, .. } = segment else {
                continue;
            };
            let Some(relative) = normalize_local_image(reference) else {
                continue;
            };
            if seen.insert(relative.clone()) {
                references.push(relative);
            }
        }
    }
    references
}

/// 校验图片地址只指向书籍 `imgs/` 目录内的普通相对路径。
///
/// # 参数
/// - `reference`：Markdown 语法里的图片引用路径。
pub(super) fn normalize_local_image(reference: &str) -> Option<String> {
    let normalized = reference.trim().replace('\\', "/");
    let rest = normalized.strip_prefix("imgs/")?;
    if rest.is_empty()
        || Path::new(rest)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(normalized)
}

/// 收集正文实际引用且在磁盘上存在的本地插图路径，供后续流式打包。
///
/// # 参数
/// - `data`：导出书籍内容。
fn local_image_files(data: &ExportData) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    for relative in local_image_references(&data.chapters) {
        let Some(file_name) = relative.strip_prefix("imgs/") else {
            continue;
        };
        let path = data.image_directory.join(file_name);
        if path.is_file() {
            files.push((relative, path));
        }
    }
    files
}

/// 把文件系统与打包错误统一归类为存储类错误。
fn storage_error(action: impl std::fmt::Display, error: impl std::fmt::Display) -> AppError {
    AppError::storage(format!("{action}：{error}"))
}

/// ZIP 条目默认使用的 DEFLATE 压缩选项。
fn deflated() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)
}

/// 为已压缩的常见音图媒体选择 `Stored` 模式，避免徒耗 CPU 重复压缩。
///
/// # 参数
/// - `path`：待写入 ZIP 的文件路径。
fn media_zip_options(path: &Path) -> SimpleFileOptions {
    let already_compressed = matches!(
        path.extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("mp3" | "jpg" | "jpeg" | "png" | "webp" | "avif" | "gif")
    );
    if already_compressed {
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)
    } else {
        deflated()
    }
}

/// 创建导出 ZIP 并返回写入器。
///
/// # 参数
/// - `target`：ZIP 目标路径。
/// - `label`：错误消息中使用的导出名称。
fn create_archive(target: &Path, label: &str) -> AppResult<ZipWriter<File>> {
    let file =
        File::create(target).map_err(|error| storage_error(format!("无法创建{label}"), error))?;
    Ok(ZipWriter::new(file))
}

/// 写入一个内存字节切片作为 ZIP 条目。
///
/// # 参数
/// - `archive`：目标 ZIP 写入器。
/// - `name`：包内路径。
/// - `options`：压缩方式。
/// - `payload`：条目内容。
/// - `label`：错误消息中使用的条目名称。
fn write_entry(
    archive: &mut ZipWriter<File>,
    name: &str,
    options: SimpleFileOptions,
    payload: &[u8],
    label: &str,
) -> AppResult<()> {
    archive
        .start_file(name, options)
        .map_err(|error| storage_error(format!("无法创建{label}条目"), error))?;
    archive
        .write_all(payload)
        .map_err(|error| storage_error(format!("无法写入{label}"), error))
}

/// 以流式复制方式把本地文件直接写入 ZIP 条目，避免大文件整份载入内存。
///
/// # 参数
/// - `archive`：目标 ZIP 写入器。
/// - `name`：包内路径。
/// - `source`：本地源文件路径。
/// - `options`：压缩方式。
/// - `read_action`：打开源文件失败时的错误动作描述。
/// - `label`：写入 ZIP 失败时的条目描述。
fn write_file_entry(
    archive: &mut ZipWriter<File>,
    name: &str,
    source: &Path,
    options: SimpleFileOptions,
    read_action: &str,
    label: &str,
) -> AppResult<()> {
    let mut input = File::open(source).map_err(|error| storage_error(read_action, error))?;
    archive
        .start_file(name, options)
        .map_err(|error| storage_error(format!("无法创建{label}条目"), error))?;
    std::io::copy(&mut input, archive)
        .map_err(|error| storage_error(format!("无法写入{label}"), error))?;
    Ok(())
}

/// 结束打包并落盘全部条目。
fn finish_archive(archive: ZipWriter<File>, label: &str) -> AppResult<()> {
    let file = archive
        .finish()
        .map_err(|error| storage_error(format!("无法完成{label}"), error))?;
    file.sync_all()
        .map_err(|error| storage_error(format!("无法刷新{label}"), error))
}

#[cfg(test)]
pub(super) mod testing {
    //! 各格式测试共用的临时目录、示例内容与 ZIP 读取工具。

    use super::*;

    pub(super) use crate::adapters::storage::test_support::TempDir;

    /// 构造两卷三章的示例书籍，正文带 Markdown 标题与图片语法。
    pub(super) fn sample_chapters() -> Vec<StoredChapter> {
        vec![
            StoredChapter {
                id: 1,
                title: "第一章 开端".to_string(),
                volume: "第一卷".to_string(),
                content:
                    "## 第一章 开端\n这是第一章的正文。\n![插图说明](/media/1.jpg)\n收尾段落。"
                        .to_string(),
                volume_index: 0,
                chapter_index: 0,
                content_source: None,
                ocr_source_path: None,
            },
            StoredChapter {
                id: 2,
                title: "第二章 转折".to_string(),
                volume: "第一卷".to_string(),
                content: "## 第二章 转折\n这是第二章的正文。".to_string(),
                volume_index: 0,
                chapter_index: 1,
                content_source: None,
                ocr_source_path: None,
            },
            StoredChapter {
                id: 3,
                title: "第三章 终局".to_string(),
                volume: "第二卷".to_string(),
                content: "## 第三章 终局\n这是第三章的正文。".to_string(),
                volume_index: 1,
                chapter_index: 0,
                content_source: None,
                ocr_source_path: None,
            },
        ]
    }

    /// 以给定有声目录构造示例导出内容；漫画章节默认为空。
    pub(super) fn sample_data(audio_directory: PathBuf) -> ExportData {
        let image_directory = audio_directory
            .parent()
            .map(|directory| directory.join("imgs"))
            .unwrap_or_else(|| audio_directory.join("imgs"));
        ExportData {
            name: "示例作品".to_string(),
            title: "示例作品".to_string(),
            author: "示例作者".to_string(),
            description: "这是示例简介。".to_string(),
            chapters: sample_chapters(),
            audio_directory,
            image_directory,
            comic_chapters: Vec::new(),
        }
    }

    /// 在目录内生成两页示例图片，并返回对应的漫画章节结构。
    pub(super) fn sample_comic_chapters(directory: &Path) -> Vec<LibraryComicChapter> {
        fs::create_dir_all(directory).expect("创建漫画目录");
        let mut pages = Vec::new();
        for index in 1..=2 {
            let page = directory.join(format!("{index:03}.jpg"));
            fs::write(&page, format!("page-{index}")).expect("写入示例页面");
            pages.push(page.to_string_lossy().into_owned());
        }
        vec![LibraryComicChapter {
            id: 1,
            title: "第一章 登场".to_string(),
            cover: None,
            pages,
        }]
    }

    /// 列出 ZIP 包内的条目名，按包内顺序返回。
    pub(super) fn archive_names(path: &Path) -> Vec<String> {
        let file = fs::File::open(path).expect("打开 ZIP");
        let archive = zip::ZipArchive::new(file).expect("解析 ZIP");
        archive
            .file_names()
            .map(|name| name.expect("读取条目名").into_owned())
            .collect()
    }

    /// 读取 ZIP 包内单个条目的文本内容。
    pub(super) fn archive_entry(path: &Path, name: &str) -> String {
        use std::io::Read;

        let file = fs::File::open(path).expect("打开 ZIP");
        let mut archive = zip::ZipArchive::new(file).expect("解析 ZIP");
        let mut entry = archive.by_name(name).expect("查找 ZIP 条目");
        let mut text = String::new();
        entry.read_to_string(&mut text).expect("读取 ZIP 条目");
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_known_formats_and_rejects_unknown() {
        for (value, expected) in [
            ("epub", "epub"),
            ("markdown", "zip"),
            ("txt", "txt"),
            ("audio", "zip"),
            ("comic", "zip"),
        ] {
            let format = ExportFormat::parse(value).expect("应识别已知格式");
            assert_eq!(format.extension(), expected, "{value} 的扩展名");
        }
        assert!(ExportFormat::parse("pdf").is_none(), "未知格式应被拒绝");
    }

    #[test]
    fn file_name_marks_audio_and_comic_archives() {
        let name = "示例作品";
        assert_eq!(ExportFormat::Epub.file_name(name), "示例作品.epub");
        assert_eq!(ExportFormat::Markdown.file_name(name), "示例作品.zip");
        assert_eq!(ExportFormat::Txt.file_name(name), "示例作品.txt");
        assert_eq!(ExportFormat::Audio.file_name(name), "示例作品-有声.zip");
        assert_eq!(ExportFormat::Comic.file_name(name), "示例作品-漫画.zip");
    }

    #[test]
    fn has_expected_extension_requires_absolute_matching_path() {
        let absolute = std::env::temp_dir().join("book.ZIP");
        assert!(
            has_expected_extension(&absolute, "zip"),
            "扩展名比较应忽略大小写"
        );
        assert!(
            !has_expected_extension(&absolute, "txt"),
            "扩展名不符应拒绝"
        );
        assert!(
            !has_expected_extension(Path::new("book.zip"), "zip"),
            "相对路径不应通过校验"
        );
    }

    #[test]
    fn split_markdown_images_handles_valid_and_malformed_syntax() {
        let valid = split_markdown_images("前文![插图](imgs/1.png)后文");
        assert_eq!(
            valid,
            vec![
                MarkdownSegment::Text("前文"),
                MarkdownSegment::Image {
                    alt: "插图",
                    reference: "imgs/1.png",
                },
                MarkdownSegment::Text("后文"),
            ]
        );

        // alt 内含 ] 或换行，或 ref 内含换行/缺少 )，都应保留原文且不吞并后文。
        for malformed in [
            "![未闭合正文",
            "![a] 正文 (b)",
            "![跨行\n说明](imgs/1.png)",
            "![说明](imgs/1.png\n后文)",
        ] {
            let segments = split_markdown_images(malformed);
            assert!(
                !segments
                    .iter()
                    .any(|segment| matches!(segment, MarkdownSegment::Image { .. })),
                "畸形标记 {malformed:?} 不应解析为图片"
            );
            let rebuilt: String = segments
                .iter()
                .map(|segment| match segment {
                    MarkdownSegment::Text(text) => *text,
                    MarkdownSegment::Image { alt, .. } => *alt,
                })
                .collect();
            assert_eq!(rebuilt, malformed, "畸形标记不得丢失任何正文");
        }
    }

    #[test]
    fn ensure_not_empty_reports_missing_media() {
        let directory = std::env::temp_dir().join("sf-export-empty-audio");
        let data = testing::sample_data(directory);

        let error = data
            .ensure_not_empty(ExportFormat::Audio)
            .expect_err("缺少播放清单应失败");
        assert_eq!(error.kind(), crate::domain::error::ErrorKind::Storage);
        assert!(
            error.to_string().contains("有声"),
            "错误消息应说明有声内容缺失"
        );

        let error = data
            .ensure_not_empty(ExportFormat::Comic)
            .expect_err("缺少漫画章节应失败");
        assert!(
            error.to_string().contains("漫画"),
            "错误消息应说明漫画内容缺失"
        );

        assert!(
            data.ensure_not_empty(ExportFormat::Txt).is_ok(),
            "文字章节齐备"
        );
    }
}
