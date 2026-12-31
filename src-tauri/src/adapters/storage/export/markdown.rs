//! Markdown 导出（单文件 ZIP）。

use super::{
    create_archive, deflated, finish_archive, local_image_files, media_zip_options, write_entry,
    write_file_entry, ExportData,
};
use crate::domain::error::AppResult;
use crate::domain::library::StoredChapter;
use std::path::Path;

/// 将 Markdown 导出内容写入 ZIP 包；引用的本地插图采用流式直写。
///
/// # 参数
/// - `target`：ZIP 目标路径。
/// - `data`：已收集的书籍内容，包内文件名取自 `data.name`。
///
/// # 错误
/// 文件创建、条目写入或完成写入失败时返回存储类错误。
pub(super) fn write(target: &Path, data: &ExportData) -> AppResult<()> {
    let image_files = local_image_files(data);
    let mut archive = create_archive(target, "Markdown 导出")?;
    let document = document(&data.title, &data.author, &data.description, &data.chapters);
    write_entry(
        &mut archive,
        &format!("{}.md", data.name),
        deflated(),
        document.as_bytes(),
        "Markdown 导出",
    )?;
    for (relative, path) in &image_files {
        write_file_entry(
            &mut archive,
            relative,
            path,
            media_zip_options(path),
            "无法读取章节插图",
            "Markdown 导出",
        )?;
    }
    finish_archive(archive, "Markdown 导出")
}

/// 清理 YAML 单引号字段中的换行与控制字符，并转义单引号。
///
/// # 参数
/// - `value`：标题或作者原文。
fn yaml_single_quoted(value: &str) -> String {
    value
        .chars()
        .filter(|character| !matches!(character, '\r' | '\n') && !character.is_control())
        .collect::<String>()
        .replace('\'', "''")
}

/// 生成包含作品信息和全部章节的 Markdown 文本。
///
/// 简介先统一换行符，再使用带显式缩进声明的 `description: |2-`，
/// 避免首行含空格时触发 YAML 块标量缩进解析错误。
///
/// # 参数
/// - `title`：作品标题。
/// - `author`：作者名称。
/// - `description`：作品简介。
/// - `chapters`：按阅读顺序排列的章节。
fn document(title: &str, author: &str, description: &str, chapters: &[StoredChapter]) -> String {
    let normalized_description = description.replace("\r\n", "\n").replace('\r', "\n");
    let description = normalized_description
        .lines()
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut output = format!(
        "---\ntitle: '{}'\nauthor: '{}'\nlang: 'zh-Hans'\ndescription: |2-\n{}\n...\n",
        yaml_single_quoted(title),
        yaml_single_quoted(author),
        description,
    );
    let mut current_volume = None;
    for chapter in chapters {
        if current_volume != Some(chapter.volume.as_str()) {
            output.push_str(&format!("\n# {}\n", chapter.volume));
            current_volume = Some(&chapter.volume);
        }
        output.push('\n');
        output.push_str(&chapter.content);
        output.push('\n');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::super::testing::{archive_entry, archive_names, sample_data, TempDir};
    use super::*;

    #[test]
    fn markdown_export_packs_single_document_with_front_matter() {
        let dir = TempDir::new("markdown");
        let target = dir.join("book.zip");
        let data = sample_data(dir.join("audio"));

        write(&target, &data).expect("导出 Markdown");

        assert_eq!(archive_names(&target), vec!["示例作品.md".to_string()]);
        let document = archive_entry(&target, "示例作品.md");
        assert!(
            document.starts_with("---\ntitle: '示例作品'\nauthor: '示例作者'"),
            "应写入 YAML 元信息，实际开头：{}",
            &document[..document.len().min(60)]
        );
        assert!(document.contains("lang: 'zh-Hans'"), "应声明语言");
        assert!(
            document.contains("description: |2-\n  这是示例简介。"),
            "应写入显式缩进的块标量简介"
        );
        assert!(document.contains("\n# 第一卷\n"), "应按分卷生成标题");
        assert!(document.contains("\n# 第二卷\n"), "第二卷应单独成段");
        assert!(
            document.contains("## 第一章 开端"),
            "Markdown 导出应保留正文原有标记"
        );
    }

    #[test]
    fn markdown_front_matter_escapes_single_quotes_and_strips_newlines() {
        let dir = TempDir::new("markdown-quote");
        let target = dir.join("book.zip");
        let mut data = sample_data(dir.join("audio"));
        data.title = "作者's\r\n作品".to_string();
        data.description = "  第一行\r\n第二行".to_string();

        write(&target, &data).expect("导出 Markdown");

        let document = archive_entry(&target, "示例作品.md");
        assert!(
            document.contains("title: '作者''s作品'"),
            "YAML 单引号应双写并剥离换行，实际：{}",
            &document[..document.len().min(60)]
        );
        assert!(
            document.contains("description: |2-\n    第一行\n  第二行"),
            "简介应规范换行并以 2 格缩进写出"
        );
    }

    #[test]
    fn markdown_export_packs_referenced_local_images() {
        let dir = TempDir::new("markdown-images");
        let images = dir.join("imgs");
        std::fs::create_dir_all(&images).expect("创建插图目录");
        std::fs::write(images.join("chapter-731-1.png"), b"image-one").expect("写入插图");
        std::fs::write(images.join("chapter-731-2.png"), b"image-two").expect("写入插图");
        std::fs::write(images.join("unused.png"), b"unused").expect("写入无关图片");
        let mut data = sample_data(dir.join("audio"));
        data.chapters[0].content = "正文\n![插图一](imgs/chapter-731-1.png)\n![插图二](imgs/chapter-731-2.png)\n![缺失](imgs/absent.png)\n![越界](../secret.png)".to_string();
        let target = dir.join("book.zip");

        write(&target, &data).expect("导出 Markdown");

        let names = archive_names(&target);
        assert!(names.contains(&"示例作品.md".to_string()), "应包含正文");
        assert!(
            names.contains(&"imgs/chapter-731-1.png".to_string()),
            "应打包引用的第一张插图，实际：{names:?}"
        );
        assert!(
            names.contains(&"imgs/chapter-731-2.png".to_string()),
            "应打包引用的第二张插图"
        );
        assert!(
            !names.contains(&"imgs/unused.png".to_string()),
            "未引用的图片不应打包"
        );
        assert!(
            !names
                .iter()
                .any(|name| name.contains("absent") || name.contains("secret")),
            "缺失或越界的路径不应打包"
        );
        assert_eq!(
            archive_entry(&target, "imgs/chapter-731-1.png"),
            "image-one"
        );
    }
}
