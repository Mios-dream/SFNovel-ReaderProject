//! 应用自有目录的解析与名称约束。

#[cfg(target_os = "android")]
use super::settings::load_settings;
use crate::domain::error::{AppError, AppResult};
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use tauri::Manager;

/// 返回平台应用数据目录。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 平台无法解析应用数据目录时返回错误消息。
pub(crate) fn app_data_directory(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    app.path()
        .app_data_dir()
        .map_err(|error| AppError::storage(format!("无法解析应用数据目录：{error}")))
}

/// Android 外部共享存储中的默认书库目录。
#[cfg(target_os = "android")]
pub(crate) const ANDROID_EXTERNAL_LIBRARY_DIR: &str = "/storage/emulated/0/Download/SF Novel Flow";

/// 按存储设置返回书库目录并确保其存在。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 设置读取失败或目录无法创建时返回错误消息。
pub(crate) fn library_directory(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    #[cfg(target_os = "android")]
    let directory = if load_settings(app)?.storage.use_external_storage {
        PathBuf::from(ANDROID_EXTERNAL_LIBRARY_DIR)
    } else {
        app_data_directory(app)?.join("library")
    };
    #[cfg(not(target_os = "android"))]
    let directory = app_data_directory(app)?.join("library");
    fs::create_dir_all(&directory)
        .map_err(|error| AppError::storage(format!("无法创建本地书库目录：{error}")))?;
    Ok(directory)
}

/// 校验本地书籍目录名必须为单个普通路径段。
///
/// 允许书名内部包含连续点号（例如 `...`），同时拒绝空串、控制字符、
/// 路径分隔符、驱动器冒号以及 `.` / `..`。
///
/// # 参数
/// - `name`：待校验的本地书籍目录名。
///
/// # 错误
/// 名称不是合法的单个普通路径段时返回存储类错误。
fn validate_book_name(name: &str) -> AppResult<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains(['/', '\\', ':'])
        || trimmed.chars().any(char::is_control)
    {
        return Err(AppError::storage("本地书籍目录无效"));
    }
    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(segment)), None) if segment == OsStr::new(trimmed) => Ok(trimmed),
        _ => Err(AppError::storage("本地书籍目录无效")),
    }
}

/// 在指定书库根目录下解析并校验规范化的书籍目录。
///
/// # 参数
/// - `library_root`：书库根目录。
/// - `name`：本地书籍目录名。
///
/// # 错误
/// 名称非法、书籍不存在或解析后越出书库根目录时返回错误。
fn resolve_book_directory(library_root: &Path, name: &str) -> AppResult<PathBuf> {
    let trimmed = validate_book_name(name)?;
    let root = library_root
        .canonicalize()
        .map_err(|error| AppError::storage(format!("无法解析书库目录：{error}")))?;
    let canonical = root
        .join(trimmed)
        .canonicalize()
        .map_err(|_| AppError::not_found("本地书籍不存在"))?;
    if !canonical.starts_with(&root) || canonical == root || !canonical.is_dir() {
        return Err(AppError::storage("本地书籍目录无效"));
    }
    Ok(canonical)
}

/// 校验书名并解析书库内的真实书籍目录。
///
/// 该函数只接受单个普通路径段，允许包含内部 `...` 的书名，
/// 并确保规范化后的路径严格位于书库根目录内部。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `name`：本地书籍目录名。
///
/// # 错误
/// 名称非法、书籍不存在或解析后越出书库根目录时返回错误消息。
pub(crate) fn local_book_directory(app: &tauri::AppHandle, name: &str) -> AppResult<PathBuf> {
    let root = library_directory(app)?;
    resolve_book_directory(&root, name)
}

/// 校验并解析供删除使用的非规范化书籍目录路径，不跟随符号链接。
///
/// 删除操作必须作用于书库根目录下的直接子目录而非规范化后的链接目标，
/// 防止符号链接导致误删书库内外其他目录。
///
/// # 参数
/// - `library_root`：书库根目录。
/// - `name`：本地书籍目录名。
///
/// # 错误
/// 名称非法、目标不存在、目标为符号链接或越出根目录时返回错误。
pub(super) fn resolve_book_delete_target(library_root: &Path, name: &str) -> AppResult<PathBuf> {
    let trimmed = validate_book_name(name)?;
    let root = library_root
        .canonicalize()
        .map_err(|error| AppError::storage(format!("无法解析书库目录：{error}")))?;
    let candidate = root.join(trimmed);
    let metadata = match fs::symlink_metadata(&candidate) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::not_found("本地书籍不存在"));
        }
        Err(error) => {
            return Err(AppError::storage(format!("无法读取本地书籍目录：{error}")));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(AppError::storage("本地书籍目录无效"));
    }
    let canonical = candidate
        .canonicalize()
        .map_err(|_| AppError::not_found("本地书籍不存在"))?;
    if !canonical.starts_with(&root) || canonical == root {
        return Err(AppError::storage("本地书籍目录无效"));
    }
    Ok(candidate)
}

/// 返回应用设置文件路径。
///
/// # 错误
/// 应用数据目录无法解析时返回错误消息。
pub(crate) fn settings_path(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    Ok(app_data_directory(app)?.join("settings.json"))
}

/// 返回正文恢复字典文件路径。
///
/// # 错误
/// 应用数据目录无法解析时返回错误消息。
pub(crate) fn content_dictionary_path(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    Ok(app_data_directory(app)?.join("sfacg-content-dictionary.json"))
}

/// 返回下载任务快照文件路径。
///
/// # 错误
/// 应用数据目录无法解析时返回错误消息。
pub(crate) fn job_snapshot_path(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    Ok(app_data_directory(app)?.join("download-jobs.json"))
}

/// 返回在线浏览缓存目录。
///
/// # 错误
/// 应用数据目录无法解析时返回错误消息。
pub(crate) fn online_cache_directory(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    Ok(app_data_directory(app)?.join("online-cache"))
}

/// 判断名称的扩展名前主干是否命中 Windows 保留设备名（大小写不敏感）。
///
/// # 参数
/// - `name`：已清理控制字符和首尾空白的文件或目录名。
fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// 将任意书名转换为非空、跨平台安全的目录名。
///
/// 处理顺序：先剔除控制字符并替换非法路径字符，再截断至最多 120 个字符，
/// 随后裁剪首尾空白与末尾点号并复检空串，最后转义 Windows 保留设备名。
///
/// # 参数
/// - `value`：上游书名或用户输入的标题。
pub(crate) fn safe_library_name(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .filter(|character| !character.is_control())
        .map(|character| {
            if ['<', '>', ':', '"', '/', '\\', '|', '?', '*'].contains(&character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    let truncated: String = sanitized.trim_start().chars().take(120).collect();
    let mut result = truncated.trim().trim_end_matches(['.', ' ']).to_string();
    if result.is_empty() {
        return "未命名作品".to_string();
    }
    if is_windows_reserved_name(&result) {
        let prefixed = format!("_{result}");
        result = prefixed
            .chars()
            .take(120)
            .collect::<String>()
            .trim_end_matches(['.', ' '])
            .to_string();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{resolve_book_delete_target, resolve_book_directory, safe_library_name};
    use crate::adapters::storage::test_support::TempDir;
    use std::fs;

    #[test]
    fn library_names_are_filesystem_safe_and_non_empty() {
        assert_eq!(safe_library_name("a/b:c*?"), "a_b_c__");
        assert_eq!(safe_library_name("   "), "未命名作品");
        assert_eq!(safe_library_name("名字...  "), "名字");
        assert_eq!(safe_library_name("..."), "未命名作品");
    }

    #[test]
    fn library_names_strip_control_chars_and_escape_windows_reserved() {
        assert_eq!(safe_library_name("第\x00一\r\n章\t名"), "第一章名");
        assert_eq!(safe_library_name("CON"), "_CON");
        assert_eq!(safe_library_name("nul.txt"), "_nul.txt");
        assert_eq!(safe_library_name("Com9.extra"), "_Com9.extra");
        assert_eq!(safe_library_name("lpt1"), "_lpt1");
        assert_eq!(safe_library_name("COM0"), "COM0");
        assert_eq!(safe_library_name("CONSOLE"), "CONSOLE");
    }

    #[test]
    fn library_names_truncate_before_trimming_trailing_dots_and_spaces() {
        let input = format!("{}...续篇", "书".repeat(118));
        let name = safe_library_name(&input);
        assert_eq!(name, "书".repeat(118), "截断到 120 字符后残留的末尾点号必须被裁剪");
        assert!(name.chars().count() <= 120);

        let all_dots_after_prefix = format!("{}{}", " ".repeat(5), ".".repeat(130));
        assert_eq!(safe_library_name(&all_dots_after_prefix), "未命名作品");
    }

    #[test]
    fn resolve_book_directory_allows_ellipses_and_rejects_traversal() {
        let root = TempDir::new("paths-ellipsis");
        let ellipsis_book = root.join("故事...续篇");
        fs::create_dir_all(&ellipsis_book).expect("创建含省略号的书籍目录");

        let resolved = resolve_book_directory(&root.0, "故事...续篇").expect("应允许含 ... 的合法目录");
        assert_eq!(resolved, ellipsis_book.canonicalize().expect("规范化目录"));

        for invalid in ["", "  ", ".", "..", "../other", "a/b", "a\\b", "C:foo", "bad\0name"] {
            assert!(
                resolve_book_directory(&root.0, invalid).is_err(),
                "应拒绝非法书名 {invalid:?}"
            );
        }
    }

    #[test]
    fn resolve_book_delete_target_returns_direct_child_under_root() {
        let root = TempDir::new("paths-delete");
        let book = root.join("可删...书籍");
        fs::create_dir_all(&book).expect("创建书籍目录");

        let target = resolve_book_delete_target(&root.0, "可删...书籍").expect("应解析出删除目标");
        assert_eq!(target.file_name(), book.file_name());
        assert!(target.starts_with(root.0.canonicalize().expect("规范化根目录")));
    }
}
