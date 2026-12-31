//! 应用进程级会话状态。
//!
//! 统一维护 App 与 Web 会话、单调会话代数以及账户资料缓存，确保会话切换或登出时
//! 在途请求不会污染新账号状态，且磁盘读写均在互斥锁外以原子替换执行。

use crate::domain::auth::{AuthSession, AuthStatus, AuthSync, UserProfile, DEFAULT_USER_NAME};
use crate::domain::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 账户资料复用时间，避免重复读取 `/user`、`/user/money` 等账号接口。
const PROFILE_CACHE_TTL: Duration = Duration::from_secs(5 * 60);
/// 账户资料落盘缓存格式版本。
const PROFILE_CACHE_VERSION: u8 = 2;

/// 账户资料落盘缓存路径；未安装时只使用进程内缓存。
static PROFILE_CACHE_PATH: OnceLock<PathBuf> = OnceLock::new();

/// 受单个互斥锁保护的会话快照与单调代数。
#[derive(Default)]
struct SessionSlot {
    /// 当前生效的会话；若双端 Cookie 均不存在则归一化为 `None`。
    session: Option<AuthSession>,
    /// 每次 Cookie 发生变化或清除时递增的代数。
    generation: u64,
}

/// 带过期时间与会话代数的内存账户资料快照。
struct CachedProfile {
    /// 已缓存的账户资料。
    profile: UserProfile,
    /// 写入内存缓存的单调时刻。
    cached_at: Instant,
    /// 写入时的会话指纹。
    session_hash: u64,
    /// 写入时的会话代数。
    generation: u64,
}

/// 跨进程复用的账户资料磁盘快照。
#[derive(Deserialize, Serialize)]
struct PersistedProfile {
    /// 缓存文件格式版本。
    version: u8,
    /// 对应的会话指纹。
    session_hash: u64,
    /// 写入时的 Unix 毫秒时间戳。
    cached_at_ms: u64,
    /// 已缓存的账户资料。
    profile: UserProfile,
}

/// 安装账户资料落盘缓存路径；仅首次调用生效。
pub(crate) fn install_profile_cache_path(path: PathBuf) {
    let _ = PROFILE_CACHE_PATH.set(path);
}

/// 返回当前 Unix 毫秒时间戳。
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// 计算会话 Cookie 的稳定 FNV-1a 64 位指纹；匿名会话返回 `None`。
fn session_hash(session: Option<&AuthSession>) -> Option<u64> {
    let session = session?;
    if session.app_cookie.is_none() && session.web_cookie.is_none() {
        return None;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (prefix, value) in [
        (b"app:" as &[u8], session.app_cookie.as_deref().unwrap_or("")),
        (b"\0web:", session.web_cookie.as_deref().unwrap_or("")),
    ] {
        for byte in prefix.iter().chain(value.as_bytes()) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
    }
    Some(hash)
}

/// 过滤掉不含任何有效 Cookie 的空会话。
fn normalize_session(session: Option<AuthSession>) -> Option<AuthSession> {
    session.filter(|value| value.app_cookie.is_some() || value.web_cookie.is_some())
}

/// 在持锁状态下清除 App 会话，保留仍存在的 Web 会话并递增代数。
fn clear_app_in_slot(slot: &mut SessionSlot) {
    if let Some(session) = slot.session.as_mut() {
        session.app_cookie = None;
        if session.web_cookie.is_some() {
            session.user_name = DEFAULT_USER_NAME.to_string();
        }
    }
    if slot
        .session
        .as_ref()
        .is_some_and(|session| session.web_cookie.is_none())
    {
        slot.session = None;
    }
    slot.generation = slot.generation.wrapping_add(1);
}

/// 在原生内存中保存相互隔离的 App 与 Web 会话。
#[derive(Default)]
pub(crate) struct AuthSessionState {
    /// 受互斥锁保护的当前会话与单调代数。
    session: Mutex<SessionSlot>,
    /// 登录会话内复用的账户资料。
    profile: Mutex<Option<CachedProfile>>,
    /// 串行化异步会话持久化与内存状态变更，防止并发登录/登出/401 清理乱序覆写。
    mutation: tokio::sync::Mutex<()>,
}

impl AuthSessionState {
    /// 取得会话槽互斥锁；锁中毒时返回内部错误。
    fn slot(&self) -> AppResult<MutexGuard<'_, SessionSlot>> {
        self.session
            .lock()
            .map_err(|_| AppError::internal("登录会话状态不可用"))
    }

    /// 返回当前会话的代数与 Cookie 指纹；匿名会话返回 `None`。
    fn current_session_meta(&self) -> Option<(u64, u64)> {
        let slot = self.session.lock().ok()?;
        let hash = session_hash(slot.session.as_ref())?;
        Some((slot.generation, hash))
    }

    /// 校验代数仍等于 `expected` 时返回当前会话指纹；不一致或匿名时返回 `Ok(None)`。
    fn session_hash_for_generation(&self, expected: u64) -> AppResult<Option<u64>> {
        let slot = self.slot()?;
        if slot.generation != expected {
            return Ok(None);
        }
        Ok(session_hash(slot.session.as_ref()))
    }

    /// 仅清除进程内内存中的账户资料缓存，保留磁盘文件。
    fn clear_memory_profile_cache(&self) {
        if let Ok(mut cache) = self.profile.lock() {
            *cache = None;
        }
    }

    /// 获取异步会话变更锁，确保持久化读写与进程内状态更新按顺序原子提交。
    pub(crate) async fn lock_mutation(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.mutation.lock().await
    }

    /// 检查会话代数仍等于 `expected` 且当前仍持有 App 会话。
    pub(crate) fn has_app_for_generation(&self, expected: u64) -> AppResult<bool> {
        let slot = self.slot()?;
        Ok(slot.generation == expected
            && slot
                .session
                .as_ref()
                .is_some_and(|session| session.app_cookie.is_some()))
    }

    /// 返回当前会话代数，用于识别并发异步请求返回前会话是否发生变化。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn session_generation(&self) -> AppResult<u64> {
        Ok(self.slot()?.generation)
    }

    /// 应用平台侧同步得到的会话结果。
    ///
    /// - [`AuthSync::Unsupported`]：保持内存会话不变。
    /// - [`AuthSync::Synced(None)`]：清空内存会话与资料缓存。
    /// - [`AuthSync::Synced(Some(incoming))`]：Cookie 未变化时保留已有非默认昵称且不清理缓存；
    ///   Cookie 变化时递增代数并清理失效资料缓存。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn apply_sync(&self, sync: AuthSync) -> AppResult<()> {
        let (clear_memory, clear_disk) = match sync {
            AuthSync::Unsupported => return Ok(()),
            AuthSync::Synced(incoming) => match normalize_session(incoming) {
                None => {
                    let mut slot = self.slot()?;
                    if slot.session.take().is_some() {
                        slot.generation = slot.generation.wrapping_add(1);
                    }
                    (true, true)
                }
                Some(mut incoming) => {
                    let mut slot = self.slot()?;
                    let had_session = slot.session.is_some();
                    let cookies_changed = match slot.session.as_ref() {
                        Some(existing)
                            if existing.app_cookie == incoming.app_cookie
                                && existing.web_cookie == incoming.web_cookie =>
                        {
                            if !existing.user_name.trim().is_empty()
                                && existing.user_name != DEFAULT_USER_NAME
                            {
                                incoming.user_name = existing.user_name.clone();
                            }
                            false
                        }
                        _ => true,
                    };
                    slot.session = Some(incoming);
                    if cookies_changed {
                        slot.generation = slot.generation.wrapping_add(1);
                    }
                    (cookies_changed, cookies_changed && had_session)
                }
            },
        };
        if clear_disk {
            self.clear_profile_cache();
        } else if clear_memory {
            self.clear_memory_profile_cache();
        }
        Ok(())
    }

    /// 读取仍在有效期内的账户资料；磁盘读取与过期文件清理均在锁外执行。
    pub(crate) fn cached_profile(&self) -> Option<UserProfile> {
        let (generation, hash) = self.current_session_meta()?;
        {
            let mut cache = self.profile.lock().ok()?;
            if cache.as_ref().is_some_and(|entry| {
                entry.cached_at.elapsed() >= PROFILE_CACHE_TTL
                    || entry.session_hash != hash
                    || entry.generation != generation
            }) {
                *cache = None;
            }
            if let Some(entry) = cache.as_ref() {
                return Some(entry.profile.clone());
            }
        }
        let path = PROFILE_CACHE_PATH.get()?;
        let persisted = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<PersistedProfile>(&text).ok())?;
        let age_ms = now_ms().saturating_sub(persisted.cached_at_ms);
        if persisted.version != PROFILE_CACHE_VERSION
            || persisted.session_hash != hash
            || age_ms >= PROFILE_CACHE_TTL.as_millis() as u64
        {
            let _ = fs::remove_file(path);
            return None;
        }
        let (latest_generation, latest_hash) = self.current_session_meta()?;
        if latest_generation != generation || latest_hash != hash {
            return None;
        }
        let cached_at = Instant::now()
            .checked_sub(Duration::from_millis(age_ms))
            .unwrap_or_else(Instant::now);
        let profile = persisted.profile;
        if let Ok(mut cache) = self.profile.lock() {
            *cache = Some(CachedProfile {
                profile: profile.clone(),
                cached_at,
                session_hash: hash,
                generation,
            });
        }
        Some(profile)
    }

    /// 在会话代数未变化时写入账户资料缓存，并以原子替换落盘。
    ///
    /// # 参数
    /// - `expected`：发起上游请求前记录的会话代数。
    /// - `profile`：刚从上游取得的账户资料。
    ///
    /// # 返回
    /// 代数一致且写入成功时返回 `true`；会话已切换或已登出时返回 `false`。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn store_profile_if_generation(
        &self,
        expected: u64,
        profile: &UserProfile,
    ) -> AppResult<bool> {
        let Some(hash) = self.session_hash_for_generation(expected)? else {
            return Ok(false);
        };
        if let Ok(mut cache) = self.profile.lock() {
            *cache = Some(CachedProfile {
                profile: profile.clone(),
                cached_at: Instant::now(),
                session_hash: hash,
                generation: expected,
            });
        }
        let Some(path) = PROFILE_CACHE_PATH.get() else {
            return Ok(true);
        };
        if self.session_generation()? != expected {
            return Ok(false);
        }
        let persisted = PersistedProfile {
            version: PROFILE_CACHE_VERSION,
            session_hash: hash,
            cached_at_ms: now_ms(),
            profile: profile.clone(),
        };
        if let Ok(payload) = serde_json::to_vec(&persisted) {
            if let Err(error) =
                crate::adapters::storage::replace_file(path, &payload, "账户资料缓存")
            {
                log_warn!("[auth] 写入账户资料缓存失败：{error}");
            }
        }
        Ok(true)
    }

    /// 在会话代数未变化时，用账户昵称刷新进程内展示名称。
    ///
    /// # 参数
    /// - `expected`：发起资料读取前记录的会话代数。
    /// - `profile`：包含最新昵称的账户资料。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn remember_profile_name_if_generation(
        &self,
        expected: u64,
        profile: &UserProfile,
    ) -> AppResult<()> {
        let mut slot = self.slot()?;
        if slot.generation != expected {
            return Ok(());
        }
        if let Some(session) = slot.session.as_mut() {
            if !profile.nick_name.trim().is_empty() {
                session.user_name = profile.nick_name.clone();
            }
        }
        Ok(())
    }

    /// 清除内存和磁盘中的账户资料缓存，避免账号切换后返回旧数据。
    pub(crate) fn clear_profile_cache(&self) {
        self.clear_memory_profile_cache();
        if let Some(path) = PROFILE_CACHE_PATH.get() {
            let _ = fs::remove_file(path);
        }
    }

    /// 返回当前认证状态快照。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn status(&self) -> AppResult<AuthStatus> {
        let slot = self.slot()?;
        Ok(crate::domain::auth::status_from_session(
            slot.session.as_ref(),
        ))
    }

    /// 克隆当前完整会话，避免调用方长期持有互斥锁。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn snapshot(&self) -> AppResult<Option<AuthSession>> {
        Ok(self.slot()?.session.clone())
    }

    /// 整体替换当前会话并递增代数。
    ///
    /// 启动阶段从空白状态恢复会话时保留磁盘资料缓存，由 [`Self::cached_profile`] 按指纹复用；
    /// 清空会话或覆盖已有会话时会同步删除磁盘缓存。
    ///
    /// # 参数
    /// - `session`：新的会话；`None` 表示清除。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn replace(&self, session: Option<AuthSession>) -> AppResult<()> {
        let incoming = normalize_session(session);
        let clear_disk = {
            let mut slot = self.slot()?;
            let had_session = slot.session.is_some();
            let is_clear = incoming.is_none();
            slot.session = incoming;
            slot.generation = slot.generation.wrapping_add(1);
            had_session || is_clear
        };
        if clear_disk {
            self.clear_profile_cache();
        } else {
            self.clear_memory_profile_cache();
        }
        Ok(())
    }

    /// 用新的 App Cookie 建立进程内会话，保留已有 Web 会话并清理资料缓存。
    ///
    /// # 参数
    /// - `cookie`：新的 App 会话 Cookie。
    /// - `user_name`：登录后展示的名称。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn replace_app(&self, cookie: &str, user_name: &str) -> AppResult<()> {
        {
            let mut slot = self.slot()?;
            let web_cookie = slot
                .session
                .as_ref()
                .and_then(|value| value.web_cookie.clone());
            slot.session = Some(AuthSession {
                app_cookie: Some(cookie.to_string()),
                web_cookie,
                user_name: user_name.to_string(),
            });
            slot.generation = slot.generation.wrapping_add(1);
        }
        self.clear_profile_cache();
        Ok(())
    }

    /// 将 Web 会话合并到现有状态，并递增代数。
    ///
    /// 仅清理内存资料缓存，保留启动恢复阶段可跨进程复用的磁盘缓存；登录用例需额外调用
    /// [`Self::clear_profile_cache`] 使磁盘缓存失效。
    ///
    /// # 参数
    /// - `incoming`：包含 Web Cookie 的会话片段。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn merge_web(&self, incoming: AuthSession) -> AppResult<()> {
        {
            let mut slot = self.slot()?;
            match slot.session.as_mut() {
                Some(existing) => {
                    existing.web_cookie = incoming.web_cookie;
                    if existing.app_cookie.is_none() && existing.web_cookie.is_none() {
                        slot.session = None;
                    }
                }
                None => slot.session = normalize_session(Some(incoming)),
            }
            slot.generation = slot.generation.wrapping_add(1);
        }
        self.clear_memory_profile_cache();
        Ok(())
    }

    /// 清除全部进程内会话与账户资料缓存。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn clear(&self) -> AppResult<()> {
        self.replace(None)
    }

    /// 仅清除 App 会话；若 Web 会话仍存在则保留登录状态并重置默认名称。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn clear_app(&self) -> AppResult<()> {
        {
            let mut slot = self.slot()?;
            clear_app_in_slot(&mut slot);
        }
        self.clear_profile_cache();
        Ok(())
    }

    /// 仅在会话代数仍等于 `expected` 且存在 App 会话时清除 App 会话。
    ///
    /// 用于避免旧账号的 401 响应误清刚切换的新账号会话。
    ///
    /// # 参数
    /// - `expected`：发起上游请求前记录的会话代数。
    ///
    /// # 返回
    /// 实际清除了 App 会话时返回 `true`；代数已变或当前无 App 会话时返回 `false`。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn clear_app_if_generation(&self, expected: u64) -> AppResult<bool> {
        let cleared = {
            let mut slot = self.slot()?;
            if slot.generation != expected
                || !slot
                    .session
                    .as_ref()
                    .is_some_and(|session| session.app_cookie.is_some())
            {
                false
            } else {
                clear_app_in_slot(&mut slot);
                true
            }
        };
        if cleared {
            self.clear_profile_cache();
        }
        Ok(cleared)
    }

    /// 仅清除 Web 会话；若 App 会话仍存在则保留登录状态。
    ///
    /// # 错误
    /// 会话互斥锁不可用时返回内部错误。
    pub(crate) fn clear_web(&self) -> AppResult<()> {
        {
            let mut slot = self.slot()?;
            if let Some(session) = slot.session.as_mut() {
                session.web_cookie = None;
            }
            if slot
                .session
                .as_ref()
                .is_some_and(|session| session.app_cookie.is_none())
            {
                slot.session = None;
            }
            slot.generation = slot.generation.wrapping_add(1);
        }
        self.clear_profile_cache();
        Ok(())
    }
}
