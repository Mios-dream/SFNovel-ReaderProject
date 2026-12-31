//! App API 成功响应的进程内缓存。
//!
//! 仅用于高复用只读接口（目录、详情、发现、书架、搜索等）；
//! 单次读取的正文及签到/月票等只写不读接口不进入此缓存，避免污染容量。

use serde_json::Value;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// 缓存项默认有效期（5 分钟）。
const CACHE_TTL: Duration = Duration::from_secs(300);
/// 进程内最多保留的缓存项数量。
const CACHE_LIMIT: usize = 256;

/// 全局进程内缓存表。
static ENTRIES: LazyLock<Mutex<HashMap<String, Entry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 带过期时间的共享 JSON 缓存条目。
struct Entry {
    /// 共享引用，避免命中缓存时整棵 JSON 树深拷贝。
    value: Arc<Value>,
    /// 过期时间点。
    expires_at: Instant,
}

/// 生成区分凭证、路径和已转义查询参数的缓存键。
///
/// 查询参数名和值均经 URL 编码，避免值中含 `&` 或 `=` 时与其它参数组合碰撞。
///
/// # 参数
/// - `include_session`：请求是否携带 App 会话 Cookie。
/// - `cookie`：当前会话 Cookie；匿名请求为 `None`。
/// - `path`：API 路径。
/// - `query`：查询参数列表。
pub(super) fn key(
    include_session: bool,
    cookie: Option<&str>,
    path: &str,
    query: &[(&str, String)],
) -> String {
    let mut hasher = DefaultHasher::new();
    cookie.unwrap_or_default().hash(&mut hasher);
    let mut key = format!("{include_session}|{:x}|{path}", hasher.finish());
    for (name, value) in query {
        key.push('&');
        key.push_str(&urlencoding::encode(name));
        key.push('=');
        key.push_str(&urlencoding::encode(value));
    }
    key
}

/// 读取未过期的缓存响应；若已过期则立即移除并返回 `None`。
pub(super) fn get(key: &str) -> Option<Arc<Value>> {
    let mut entries = ENTRIES.lock().ok()?;
    let entry = entries.get(key)?;
    if entry.expires_at <= Instant::now() {
        entries.remove(key);
        return None;
    }
    Some(Arc::clone(&entry.value))
}

/// 写入成功响应；达到容量上限时先淘汰过期条目，仍超限时仅淘汰最早过期的条目。
pub(super) fn insert(key: String, value: Arc<Value>) {
    let now = Instant::now();
    let Ok(mut entries) = ENTRIES.lock() else {
        return;
    };
    if !entries.contains_key(&key) && entries.len() >= CACHE_LIMIT {
        entries.retain(|_, entry| entry.expires_at > now);
        while entries.len() >= CACHE_LIMIT {
            let Some(oldest_key) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.expires_at)
                .map(|(candidate, _)| candidate.clone())
            else {
                break;
            };
            entries.remove(&oldest_key);
        }
    }
    entries.insert(
        key,
        Entry {
            value,
            expires_at: now + CACHE_TTL,
        },
    );
}

/// 删除一个缓存项。
pub(super) fn remove(key: &str) {
    if let Ok(mut entries) = ENTRIES.lock() {
        entries.remove(key);
    }
}

/// 删除键满足条件的全部缓存项。
pub(super) fn remove_matching(predicate: impl Fn(&str) -> bool) {
    if let Ok(mut entries) = ENTRIES.lock() {
        entries.retain(|key, _| !predicate(key));
    }
}
