//! 原生 JSON 与二进制文件的原子替换。

use crate::domain::error::{AppError, AppResult};
use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// 读取 JSON 文件；文件不存在时返回默认值。
///
/// # 参数
/// - `path`：目标 JSON 文件路径。
/// - `label`：错误消息中使用的文件说明。
///
/// # 错误
/// 除文件不存在外的 I/O 错误（例如权限不足）或 JSON 格式无效时返回存储类错误。
pub(crate) fn read_or_default<T>(path: &Path, label: &str) -> AppResult<T>
where
    T: DeserializeOwned + Default,
{
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(T::default()),
        Err(error) => return Err(AppError::storage(format!("无法读取{label}：{error}"))),
    };
    serde_json::from_str(&contents)
        .map_err(|error| AppError::storage(format!("{label}格式无效：{error}")))
}

/// 序列化并通过临时文件替换写入 JSON。
///
/// # 参数
/// - `path`：目标 JSON 文件路径。
/// - `value`：待序列化的数据。
/// - `label`：错误消息中使用的文件说明。
///
/// # 错误
/// 序列化、临时文件写入或原子替换失败时返回存储类错误。
pub(crate) fn write_atomically<T>(path: &Path, value: &T, label: &str) -> AppResult<()>
where
    T: Serialize,
{
    let payload = serde_json::to_vec_pretty(value)
        .map_err(|error| AppError::storage(format!("无法序列化{label}：{error}")))?;
    replace_file(path, &payload, label)
}

/// 通过临时文件替换写入二进制内容。
///
/// 先写入并刷盘唯一临时文件，再整体替换目标文件：任何时刻目标文件要么是旧内容，
/// 要么是新内容，不会出现缺失窗口。写入或刷盘失败时会立即清理临时文件。
///
/// # 参数
/// - `target`：最终写入的目标文件路径。
/// - `payload`：完整的二进制载荷。
/// - `label`：错误消息中使用的文件说明。
///
/// # 错误
/// 父目录创建、临时文件写入、刷盘或原子替换失败时返回存储类错误。
pub(crate) fn replace_file(target: &Path, payload: &[u8], label: &str) -> AppResult<()> {
    ensure_parent_dir(target, label)?;
    let temporary = temporary_path(target);
    write_and_sync(&temporary, payload, label)?;
    commit(&temporary, target, label)
}

/// 确保目标文件的父目录存在；相对文件名的空父目录直接跳过。
///
/// # 参数
/// - `target`：目标文件路径。
/// - `label`：错误消息中使用的文件说明。
///
/// # 错误
/// 目标缺少有效父路径或父目录创建失败时返回存储类错误。
pub(crate) fn ensure_parent_dir(target: &Path, label: &str) -> AppResult<()> {
    let parent = target
        .parent()
        .ok_or_else(|| AppError::storage(format!("{label}目录无效")))?;
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent)
            .map_err(|error| AppError::storage(format!("无法创建{label}目录：{error}")))?;
    }
    Ok(())
}

/// 生成与目标同目录的唯一临时文件路径，避免并发写入互相覆盖。
///
/// # 参数
/// - `target`：最终替换的目标文件路径。
pub(crate) fn temporary_path(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    target.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()))
}

/// 写入内容并确保落盘，避免重命名后内容仍在页缓存；任一步骤失败均删除临时文件。
///
/// # 参数
/// - `path`：临时文件路径。
/// - `payload`：写入内容。
/// - `label`：错误消息中使用的文件说明。
fn write_and_sync(path: &Path, payload: &[u8], label: &str) -> AppResult<()> {
    let result = (|| -> AppResult<()> {
        let mut file = fs::File::create(path)
            .map_err(|error| AppError::storage(format!("无法写入{label}：{error}")))?;
        file.write_all(payload)
            .map_err(|error| AppError::storage(format!("无法写入{label}：{error}")))?;
        file.sync_all()
            .map_err(|error| AppError::storage(format!("无法刷新{label}：{error}")))
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

/// 将已写完的同目录临时文件原子替换为目标文件；失败时自动删除临时文件。
///
/// # 参数
/// - `temporary`：已完成写入并关闭句柄的临时文件。
/// - `target`：目标文件路径。
/// - `label`：错误消息中使用的文件说明。
#[cfg(windows)]
pub(crate) fn commit(temporary: &Path, target: &Path, label: &str) -> AppResult<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let from: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    let replaced = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        let error = std::io::Error::last_os_error();
        let _ = fs::remove_file(temporary);
        return Err(AppError::storage(format!("无法完成{label}写入：{error}")));
    }
    Ok(())
}

/// 将已写完的同目录临时文件原子重命名为目标文件，并在 Unix 上尽力同步父目录。
///
/// # 参数
/// - `temporary`：已完成写入并关闭句柄的临时文件。
/// - `target`：目标文件路径。
/// - `label`：错误消息中使用的文件说明。
#[cfg(not(windows))]
pub(crate) fn commit(temporary: &Path, target: &Path, label: &str) -> AppResult<()> {
    fs::rename(temporary, target).map_err(|error| {
        let _ = fs::remove_file(temporary);
        AppError::storage(format!("无法完成{label}写入：{error}"))
    })?;
    if let Some(parent) = target.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        if let Ok(directory) = fs::File::open(parent) {
            let _ = directory.sync_all();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::storage::test_support::TempDir;
    use crate::domain::error::ErrorKind;

    #[test]
    fn replace_file_overwrites_existing_content() {
        let dir = TempDir::new("replace");
        let target = dir.join("book.json");

        replace_file(&target, b"first", "测试文件").expect("首次写入");
        replace_file(&target, b"second", "测试文件").expect("覆盖写入");

        assert_eq!(fs::read(&target).expect("读取结果"), b"second");
    }

    #[test]
    fn replace_file_leaves_no_temporary_file() {
        let dir = TempDir::new("cleanup");
        let target = dir.join("payload.bin");

        replace_file(&target, b"payload", "测试文件").expect("写入");

        let leftovers = fs::read_dir(&dir.0)
            .expect("列出目录")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0, "替换完成后不应残留临时文件");
    }

    #[test]
    fn replace_file_creates_missing_parent_directories() {
        let dir = TempDir::new("parents");
        let target = dir.join("nested/deeper/book.json");

        replace_file(&target, b"{}", "测试文件").expect("写入嵌套路径");

        assert!(target.is_file());
    }

    #[test]
    fn read_or_default_reports_malformed_json_as_storage_error() {
        let dir = TempDir::new("malformed");
        let target = dir.join("broken.json");
        fs::write(&target, b"{not json").expect("写入坏数据");

        let error = read_or_default::<serde_json::Value>(&target, "测试文件").expect_err("应失败");

        assert_eq!(error.kind(), ErrorKind::Storage);
        assert!(
            error.to_string().contains("格式无效"),
            "错误消息应说明格式问题"
        );
    }

    #[test]
    fn write_failure_is_classified_as_storage_not_internal() {
        let dir = TempDir::new("write-failure");
        let blocker = dir.join("blocker");
        fs::write(&blocker, b"file").expect("创建占位文件");
        // 父路径已是普通文件，创建目录必然失败。
        let target = dir.join("blocker").join("settings.json");

        let error =
            write_atomically(&target, &serde_json::json!({}), "测试设置").expect_err("应失败");

        assert_eq!(
            error.kind(),
            ErrorKind::Storage,
            "文件系统失败应归为存储错误，而不是内部错误"
        );
    }
}
