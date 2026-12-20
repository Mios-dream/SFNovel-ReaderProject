//! 在线目录的落盘缓存。
//!
//! 联网获取成功时覆盖写入，请求失败时由应用层回退读取，避免离线打开详情页
//! 或下载弹窗时没有目录可用。缓存条目保留 3 天，过期后读取视作未命中并删除，
//! 写入缓存和应用启动时也会清理过期文件。

use super::atomic::replace_file;
use super::paths::online_cache_directory;
use crate::domain::error::AppResult;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tauri::AppHandle;

/// 缓存条目最长保留时间。
const CACHE_TTL: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// 目录缓存文件路径。
fn catalog_path(directory: &Path, key: &str) -> PathBuf {
    directory.join(format!("{key}.json"))
}

/// 写入指定键的目录 JSON 文本。
///
/// 写入前顺带清理同目录下的过期缓存。
///
/// # 错误
/// 缓存目录无法解析或文件写入失败时返回错误消息。
pub(crate) fn write(app: &AppHandle, key: &str, payload: &str) -> AppResult<()> {
    let directory = online_cache_directory(app)?.join("catalogs");
    write_catalog(&directory, key, payload)
}

/// 读取指定键的目录 JSON 文本；文件不存在、已过期或读取失败时返回 `None`。
pub(crate) fn read(app: &AppHandle, key: &str) -> Option<String> {
    let directory = online_cache_directory(app).ok()?.join("catalogs");
    read_catalog(&directory, key)
}

/// 删除全部过期的目录缓存文件。
pub(crate) fn purge_expired(app: &AppHandle) {
    if let Ok(directory) = online_cache_directory(app) {
        purge_expired_in(&directory.join("catalogs"), SystemTime::now());
    }
}

fn write_catalog(directory: &Path, key: &str, payload: &str) -> AppResult<()> {
    purge_expired_in(directory, SystemTime::now());
    replace_file(
        &catalog_path(directory, key),
        payload.as_bytes(),
        "在线目录缓存",
    )
}

fn read_catalog(directory: &Path, key: &str) -> Option<String> {
    let path = catalog_path(directory, key);
    if is_expired(&path, SystemTime::now()) {
        let _ = fs::remove_file(&path);
        return None;
    }
    fs::read_to_string(path).ok()
}

/// 判断缓存文件是否超过保留时间；文件不存在或无法读取时间时按未过期处理。
fn is_expired(path: &Path, now: SystemTime) -> bool {
    let Ok(modified) = fs::metadata(path).and_then(|metadata| metadata.modified()) else {
        return false;
    };
    now.duration_since(modified)
        .is_ok_and(|age| age > CACHE_TTL)
}

/// 删除指定目录中超过保留时间的 JSON 缓存文件。
fn purge_expired_in(directory: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) == Some("json")
            && is_expired(&path, now)
        {
            let _ = fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::storage::test_support::TempDir;

    fn set_age(path: &Path, age: Duration) {
        fs::File::options()
            .write(true)
            .open(path)
            .expect("打开缓存文件")
            .set_modified(SystemTime::now() - age)
            .expect("回拨修改时间");
    }

    #[test]
    fn catalog_cache_roundtrip() {
        let dir = TempDir::new("catalog-cache");
        let root = dir.join("catalogs");

        write_catalog(&root, "novel-1", r#"{"chapters":[]}"#).expect("写入缓存");

        assert_eq!(
            read_catalog(&root, "novel-1").as_deref(),
            Some(r#"{"chapters":[]}"#)
        );
        assert_eq!(read_catalog(&root, "novel-2"), None);
    }

    #[test]
    fn expired_catalog_is_ignored_and_removed() {
        let dir = TempDir::new("catalog-expired");
        let root = dir.join("catalogs");
        write_catalog(&root, "novel-1", r#"{"chapters":[]}"#).expect("写入缓存");
        let path = catalog_path(&root, "novel-1");
        set_age(&path, Duration::from_secs(4 * 24 * 60 * 60));

        assert_eq!(read_catalog(&root, "novel-1"), None);
        assert!(!path.exists());
    }

    #[test]
    fn purge_expired_removes_only_old_catalogs() {
        let dir = TempDir::new("catalog-purge");
        let root = dir.join("catalogs");
        fs::create_dir_all(&root).expect("创建缓存目录");
        let old = catalog_path(&root, "old");
        let fresh = catalog_path(&root, "fresh");
        fs::write(&old, b"{}").expect("写入旧缓存");
        fs::write(&fresh, b"{}").expect("写入新缓存");
        set_age(&old, Duration::from_secs(4 * 24 * 60 * 60));

        purge_expired_in(&root, SystemTime::now());

        assert!(!old.exists());
        assert!(fresh.is_file());
    }
}
