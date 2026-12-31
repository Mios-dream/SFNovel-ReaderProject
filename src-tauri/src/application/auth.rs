//! 登录、登出与会话刷新用例。

use crate::application::ports::{AuthGateway, RemoteGateway};
use crate::application::state::AuthSessionState;
use crate::domain::auth::{AuthSession, AuthStatus, UserProfile, DEFAULT_USER_NAME};
use crate::domain::error::{AppError, AppResult};

/// 协调平台会话持久化、进程内会话状态与远程认证接口的认证用例。
pub(crate) struct AuthService<'a, G: AuthGateway> {
    /// 平台会话同步及持久化接口。
    gateway: &'a G,
    /// 当前进程共享的登录状态。
    state: &'a AuthSessionState,
}

impl<'a, G: AuthGateway> AuthService<'a, G> {
    /// 创建认证服务。
    ///
    /// # 参数
    /// - `gateway`：平台会话存储与官方登录实现。
    /// - `state`：应用共享会话状态。
    pub(crate) fn new(gateway: &'a G, state: &'a AuthSessionState) -> Self {
        Self { gateway, state }
    }

    /// 从平台持久化层同步会话，并返回当前认证快照。
    ///
    /// # 错误
    /// 平台同步失败或会话锁不可用时返回错误。
    pub(crate) async fn status(&self) -> AppResult<AuthStatus> {
        let _guard = self.state.lock_mutation().await;
        let synced = self.gateway.synchronize().await?;
        self.state.apply_sync(synced)?;
        self.state.status()
    }

    /// 使用 SF 账号密码登录 App 会话。
    ///
    /// 登录成功后保留已有 Web 会话；异步设备注册失败只记录日志。
    ///
    /// # 参数
    /// - `remote`：远程 SF 账号与设备接口实现。
    /// - `username`：去除首尾空白后不超过 128 个字符的账号。
    /// - `password`：不超过 512 个字符的密码。
    ///
    /// # 错误
    /// 凭据为空、长度非法、上游拒绝登录或会话持久化失败时返回错误。
    pub(crate) async fn login_with_password<R: RemoteGateway>(
        &self,
        remote: &R,
        username: &str,
        password: &str,
    ) -> AppResult<AuthStatus> {
        let username = username.trim();
        if username.is_empty() || password.is_empty() {
            return Err(AppError::invalid_input("请输入 SF 账号和密码"));
        }
        if username.chars().count() > 128 || password.chars().count() > 512 {
            return Err(AppError::invalid_input("账号或密码长度无效"));
        }
        let cookie = remote.login_app(username, password).await?;
        let status = {
            let _guard = self.state.lock_mutation().await;
            self.gateway.persist_app_session(&cookie, username).await?;
            self.state.replace_app(&cookie, username)?;
            self.state.status()?
        };
        if let Err(error) = remote.register_device(&cookie).await {
            log_warn!("[sfacg] device registration after login failed: {error}");
        }
        Ok(status)
    }

    /// 使用其他设备导出的 App Cookie 建立会话。
    ///
    /// # 参数
    /// - `cookie`：已过滤到 App 会话键的 Cookie。
    ///
    /// # 错误
    /// Cookie 为空或会话持久化失败时返回错误。
    pub(crate) async fn login_with_cookie(&self, cookie: &str) -> AppResult<AuthStatus> {
        if cookie.trim().is_empty() {
            return Err(AppError::invalid_input("请粘贴 App 登录 Cookie"));
        }
        let _guard = self.state.lock_mutation().await;
        self.gateway
            .persist_app_session(cookie, DEFAULT_USER_NAME)
            .await?;
        self.state.replace_app(cookie, DEFAULT_USER_NAME)?;
        self.state.status()
    }

    /// 使用其他设备导出的 Web Cookie 建立会话。
    ///
    /// 与 App 会话互不影响：已有 App 会话时只替换 Web 一侧。
    ///
    /// # 参数
    /// - `cookie`：已过滤到网页会话键的 Cookie。
    ///
    /// # 错误
    /// Cookie 为空或会话持久化失败时返回错误。
    pub(crate) async fn login_with_web_cookie(&self, cookie: &str) -> AppResult<AuthStatus> {
        if cookie.trim().is_empty() {
            return Err(AppError::invalid_input("请粘贴网页登录 Cookie"));
        }
        let _guard = self.state.lock_mutation().await;
        self.gateway.persist_web_session(cookie).await?;
        self.state.merge_web(AuthSession {
            app_cookie: None,
            web_cookie: Some(cookie.to_string()),
            user_name: DEFAULT_USER_NAME.to_string(),
        })?;
        self.state.clear_profile_cache();
        self.state.status()
    }

    /// 启动官方网页登录流程并合并返回的 Web 会话。
    ///
    /// # 错误
    /// 官方流程失败、未返回 Web Cookie 或会话持久化失败时返回错误。
    pub(crate) async fn start_official_login(&self) -> AppResult<()> {
        let Some(incoming) = self.gateway.start_official_login().await? else {
            return Ok(());
        };
        let Some(web_cookie) = incoming.web_cookie.as_deref() else {
            return Err(AppError::unauthenticated("官方登录未返回网页会话"));
        };
        let _guard = self.state.lock_mutation().await;
        self.gateway.persist_web_session(web_cookie).await?;
        self.state.merge_web(incoming)?;
        self.state.clear_profile_cache();
        Ok(())
    }

    /// 同时清除 App、Web 会话和平台持久化数据。
    ///
    /// # 错误
    /// 平台清理失败或进程内会话状态不可用时返回错误。
    pub(crate) async fn logout(&self) -> AppResult<()> {
        let _guard = self.state.lock_mutation().await;
        self.gateway.clear_all().await?;
        self.state.clear()
    }

    /// 仅清除 App 会话；若 Web 会话仍存在则保留登录状态。
    ///
    /// # 错误
    /// App 会话清理失败或状态同步失败时返回错误。
    pub(crate) async fn logout_app(&self) -> AppResult<AuthStatus> {
        let _guard = self.state.lock_mutation().await;
        self.gateway.clear_app().await?;
        self.state.clear_app()?;
        self.state.status()
    }

    /// 仅清除 Web 会话；若 App 会话仍存在则保留登录状态。
    ///
    /// # 错误
    /// Web 会话清理失败或状态同步失败时返回错误。
    pub(crate) async fn logout_web(&self) -> AppResult<AuthStatus> {
        let _guard = self.state.lock_mutation().await;
        self.gateway.clear_web().await?;
        self.state.clear_web()?;
        self.state.status()
    }

    /// 读取账户资料，并用昵称刷新进程内会话名称。
    ///
    /// 发起网络请求前会记录会话代数；若期间发生切号或登出，过期响应既不会误清
    /// 新账号会话，也不会把旧账号资料写入新账号缓存。
    ///
    /// # 参数
    /// - `remote`：远程 SF 账号接口实现。
    /// - `force`：为 `true` 时跳过本地缓存直接请求上游。
    ///
    /// # 错误
    /// 未登录或上游资料接口失败时返回错误。
    pub(crate) async fn profile<R: RemoteGateway>(
        &self,
        remote: &R,
        force: bool,
    ) -> AppResult<UserProfile> {
        let generation = self.state.session_generation()?;
        if !force {
            if let Some(profile) = self.state.cached_profile() {
                self.state
                    .remember_profile_name_if_generation(generation, &profile)?;
                return Ok(profile);
            }
        }
        let profile = match remote.account_profile().await {
            Ok(profile) => profile,
            Err(error) => {
                if error.is_unauthenticated() {
                    let _guard = self.state.lock_mutation().await;
                    if self.state.has_app_for_generation(generation)? {
                        self.gateway.clear_app().await?;
                        self.state.clear_app_if_generation(generation)?;
                    }
                }
                return Err(error);
            }
        };
        if self
            .state
            .store_profile_if_generation(generation, &profile)?
        {
            self.state
                .remember_profile_name_if_generation(generation, &profile)?;
        }
        Ok(profile)
    }
}
