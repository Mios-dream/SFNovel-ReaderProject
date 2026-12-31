//! 应用设置、正文恢复字典与平台存储权限。

use super::atomic::{read_or_default, write_atomically};
use super::paths::{content_dictionary_path, settings_path};
use crate::domain::content::normalize_chapter_text;
use crate::domain::error::{AppError, AppResult};
use crate::domain::settings::{AppSettings, ContentDictionaryResult};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// 应用首次运行时使用的内置正文恢复字典。
const DEFAULT_CONTENT_DICTIONARY: &str = include_str!("../../../../sfacg-content-dictionary.json");

/// 已解析的正文恢复字典内存缓存，按文件路径隔离并在写入时立即失效。
type DictionaryCacheEntry = (PathBuf, Arc<HashMap<String, String>>);
static DICTIONARY_CACHE: OnceLock<Mutex<Option<DictionaryCacheEntry>>> = OnceLock::new();

fn dictionary_cache() -> &'static Mutex<Option<DictionaryCacheEntry>> {
    DICTIONARY_CACHE.get_or_init(|| Mutex::new(None))
}

/// 读取应用设置；文件缺失时使用默认值。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 设置文件读取或解析失败时返回错误消息。
pub(crate) fn load_settings(app: &tauri::AppHandle) -> AppResult<AppSettings> {
    let mut settings: AppSettings = read_or_default(&settings_path(app)?, "应用设置")?;
    settings.download.request_interval_ms = settings.download.request_interval_ms.clamp(100, 60_000);
    settings.download.max_concurrent_downloads =
        settings.download.max_concurrent_downloads.clamp(1, 4);
    Ok(settings)
}

/// 原子保存应用设置。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `settings`：待保存的应用设置。
///
/// # 错误
/// 路径解析、序列化或写入失败时返回错误消息。
pub(crate) fn save_settings(app: &tauri::AppHandle, settings: &AppSettings) -> AppResult<()> {
    write_atomically(&settings_path(app)?, settings, "应用设置")
}

/// 过滤恢复字典，只保留单字到单字的汉字映射。
///
/// # 参数
/// - `value`：从 JSON 文件读取的任意值。
fn valid_content_dictionary(value: Value) -> HashMap<String, String> {
    let Some(entries) = value.as_object() else {
        return HashMap::new();
    };
    entries
        .iter()
        .filter_map(|(key, value)| {
            let replacement = value.as_str()?;
            if key.chars().count() != 1
                || replacement.chars().count() != 1
                || !key.chars().all(crate::domain::settings::is_han_character)
                || !replacement
                    .chars()
                    .all(crate::domain::settings::is_han_character)
            {
                return None;
            }
            Some((key.clone(), replacement.to_string()))
        })
        .collect()
}

/// 读取并缓存正文恢复字典；文件缺失时初始化写入内置字典。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 字典读取、JSON 解析或默认字典初始化写入失败时返回错误消息。
fn load_cached_dictionary(app: &tauri::AppHandle) -> AppResult<Arc<HashMap<String, String>>> {
    let path = content_dictionary_path(app)?;
    let mut cache = dictionary_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((cached_path, dictionary)) = cache.as_ref() {
        if *cached_path == path {
            return Ok(Arc::clone(dictionary));
        }
    }
    let loaded = match fs::read_to_string(&path) {
        Ok(contents) => {
            let value = serde_json::from_str::<Value>(&contents)
                .map_err(|error| AppError::storage(format!("正文恢复字典格式无效：{error}")))?;
            valid_content_dictionary(value)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let defaults = valid_content_dictionary(
                serde_json::from_str(DEFAULT_CONTENT_DICTIONARY).map_err(|error| {
                    AppError::storage(format!("内置正文恢复字典格式无效：{error}"))
                })?,
            );
            write_atomically(&path, &defaults, "正文恢复字典")?;
            defaults
        }
        Err(error) => {
            return Err(AppError::storage(format!("无法读取正文恢复字典：{error}")));
        }
    };
    let shared = Arc::new(loaded);
    *cache = Some((path, Arc::clone(&shared)));
    Ok(shared)
}

/// 读取用户字典副本；文件缺失时写入并返回内置字典。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 字典读取、JSON 解析或默认字典初始化写入失败时返回错误消息。
pub(crate) fn load_content_dictionary(
    app: &tauri::AppHandle,
) -> AppResult<HashMap<String, String>> {
    Ok((*load_cached_dictionary(app)?).clone())
}

/// 原子写入正文恢复字典，并使内存缓存失效。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `dictionary`：新的字符映射字典。
///
/// # 错误
/// 路径解析或文件写入失败时返回错误消息。
pub(crate) fn write_content_dictionary(
    app: &tauri::AppHandle,
    dictionary: &HashMap<String, String>,
) -> AppResult<()> {
    let path = content_dictionary_path(app)?;
    let mut cache = dictionary_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    write_atomically(&path, dictionary, "正文恢复字典")?;
    *cache = None;
    Ok(())
}

/// 统计正文恢复字典条目数。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 字典无法读取时返回错误消息。
pub(crate) fn dictionary_size(app: &tauri::AppHandle) -> AppResult<ContentDictionaryResult> {
    let dictionary = load_cached_dictionary(app)?;
    Ok(ContentDictionaryResult {
        size: dictionary.len(),
        added: None,
    })
}

/// 使用恢复字典替换 App 正文中的单字混淆，并统一正文格式。
///
/// 查找阶段使用栈上 4 字节 UTF-8 缓冲，避免逐字符堆分配；字典复用进程内缓存。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `content`：待解码的正文。
/// - `is_content_encrypted`：上游是否仍将正文标记为密文。
///
/// # 错误
/// 恢复字典无法读取时返回错误消息。
pub(crate) fn decode_api_content(
    app: &tauri::AppHandle,
    content: &str,
    is_content_encrypted: bool,
) -> AppResult<String> {
    if !is_content_encrypted {
        return Ok(normalize_chapter_text(content));
    }
    let dictionary = load_cached_dictionary(app)?;
    let mut utf8_buf = [0u8; 4];
    let decoded = content
        .chars()
        .map(|character| {
            let key: &str = character.encode_utf8(&mut utf8_buf);
            dictionary
                .get(key)
                .and_then(|value| value.chars().next())
                .unwrap_or(character)
        })
        .collect::<String>();
    Ok(normalize_chapter_text(&decoded))
}

/// 在策略启用外部存储时请求平台权限。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 策略读取失败或平台权限请求失败时返回错误消息。
pub(crate) async fn ensure_external_storage_access(app: &tauri::AppHandle) -> AppResult<bool> {
    #[cfg(target_os = "android")]
    {
        if !load_settings(app)?.storage.use_external_storage {
            return Ok(true);
        }
        return crate::adapters::platform::android::ensure_external_storage_access(app).await;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::valid_content_dictionary;
    use serde_json::json;

    #[test]
    fn content_dictionary_requires_single_han_characters() {
        let dictionary = valid_content_dictionary(json!({
            "哪": "那",
            "字": "词",
            "ab": "缺",
            "A": "中",
            "好": "好呀",
            "𠀀": "一"
        }));

        assert_eq!(dictionary.len(), 2);
        assert_eq!(dictionary.get("哪").map(String::as_str), Some("那"));
        assert_eq!(dictionary.get("字").map(String::as_str), Some("词"));
    }
}
