//! 纯文本（TXT）导出。

use super::{split_markdown_images, storage_error, ExportData, MarkdownSegment};
use crate::domain::error::AppResult;
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// 写出纯文本导出，章节标题保留分卷信息。
///
/// # 参数
/// - `target`：TXT 目标路径。
/// - `data`：已收集的书籍内容。
///
/// # 错误
/// 文件写入或刷盘失败时返回存储类错误。
pub(super) fn write(target: &Path, data: &ExportData) -> AppResult<()> {
    let mut text = format!(
        "{}\n{}\n\n{}\n\n",
        data.title, data.author, data.description
    );
    for chapter in &data.chapters {
        text.push_str(&format!(
            "{} - {}\n\n{}\n\n",
            chapter.volume,
            chapter.title,
            text_without_markdown(&chapter.content)
        ));
    }
    let mut file =
        File::create(target).map_err(|error| storage_error("无法写入 TXT 导出", error))?;
    // 前置 BOM，避免 Windows 记事本把 UTF-8 中文识别为乱码。
    file.write_all("\u{feff}".as_bytes())
        .and_then(|()| file.write_all(text.as_bytes()))
        .and_then(|()| file.sync_all())
        .map_err(|error| storage_error("无法写入 TXT 导出", error))
}

/// 去除正文中的 Markdown 标题，并将内嵌图片语法替换为说明文字。
///
/// 使用共享图片解析器逐段替换，既支持行内图片，也避免未闭合的 `![` 整行丢失。
///
/// # 参数
/// - `value`：持久化章节正文。
fn text_without_markdown(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for line in value.lines() {
        if line.trim_start().starts_with("## ") {
            continue;
        }
        for segment in split_markdown_images(line) {
            match segment {
                MarkdownSegment::Text(text) => output.push_str(text),
                MarkdownSegment::Image { alt, .. } => output.push_str(alt),
            }
        }
        output.push('\n');
    }
    output.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::super::testing::{sample_data, TempDir};
    use super::*;
    use std::fs;

    #[test]
    fn txt_export_writes_metadata_and_every_chapter() {
        let dir = TempDir::new("txt");
        let target = dir.join("book.txt");
        let data = sample_data(dir.join("audio"));

        write(&target, &data).expect("导出 TXT");

        let content = fs::read_to_string(&target).expect("读取导出文件");
        assert!(content.starts_with('\u{feff}'), "TXT 应以 BOM 开头");
        assert!(content.contains("示例作品"), "应包含标题");
        assert!(content.contains("示例作者"), "应包含作者");
        assert!(content.contains("这是示例简介。"), "应包含简介");
        assert!(content.contains("第一卷 - 第一章 开端"), "章节标题应带分卷");
        assert!(content.contains("第二卷 - 第三章 终局"), "应包含第二卷章节");
        assert!(content.contains("这是第一章的正文。"), "应包含正文");
    }

    #[test]
    fn txt_export_drops_markdown_headings_and_preserves_inline_and_malformed_text() {
        let dir = TempDir::new("txt-markdown");
        let target = dir.join("book.txt");
        let mut data = sample_data(dir.join("audio"));
        data.chapters[0].content =
            "## 第一章 开端\n前文![插图说明](/media/1.jpg)后文\n![未闭合括号不丢字\n收尾段落。"
                .to_string();

        write(&target, &data).expect("导出 TXT");

        let content = fs::read_to_string(&target).expect("读取导出文件");
        assert!(
            !content.contains("## 第一章 开端"),
            "正文内的 Markdown 标题应被移除"
        );
        assert!(content.contains("前文插图说明后文"), "行内图片前后正文应保留");
        assert!(
            content.contains("![未闭合括号不丢字"),
            "非合法图片语法不应静默删除整行"
        );
        assert!(content.contains("收尾段落。"), "图片后的正文应保留");
    }
}
