//! 认证状态与面向渲染进程的账户模型。

use serde::{Deserialize, Serialize};

/// 当前活动会话的安全快照。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthStatus {
    /// App 或 Web 任一会话存在时为 `true`。
    pub(crate) authenticated: bool,
    /// App Cookie 会话是否已建立。
    pub(crate) app_authenticated: bool,
    /// Web Cookie 会话是否已建立。
    pub(crate) web_authenticated: bool,
    /// 当前会话对应的账号名称；匿名会话不返回该字段。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) user_name: Option<String>,
}

/// 把可选会话转换为不泄露 Cookie 的认证状态。
pub(crate) fn status_from_session(session: Option<&AuthSession>) -> AuthStatus {
    AuthStatus {
        authenticated: session
            .is_some_and(|value| value.app_cookie.is_some() || value.web_cookie.is_some()),
        app_authenticated: session.is_some_and(|value| value.app_cookie.is_some()),
        web_authenticated: session.is_some_and(|value| value.web_cookie.is_some()),
        user_name: session.map(|value| value.user_name.clone()),
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CredentialKind {
    /// App 签名接口使用的会话。
    App,
    /// 网页、AJAX 与静态资源使用的会话。
    Web,
}

/// 可复制到其他设备复用的登录凭据。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoginCredentials {
    /// 仅含对应会话键的 Cookie。
    pub(crate) cookie: String,
    /// 与 Cookie 配套的设备编号；网页会话不需要，为空串。
    #[serde(default)]
    pub(crate) device_id: String,
}

/// 已登录 SF 账户资料的安全快照。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UserProfile {
    /// SF 账号编号。
    pub(crate) account_id: i64,
    /// 账号昵称。
    pub(crate) nick_name: String,
    /// 头像地址。
    pub(crate) avatar: String,
    /// 是否成功取得 VIP 相关字段。
    pub(crate) vip_details_available: bool,
    /// VIP 体系标识。
    pub(crate) vip_system: String,
    /// 火币余额；上游未返回时为 `None`。
    pub(crate) fire_money_remain: Option<i64>,
    /// 可用优惠券数量；上游未返回时为 `None`。
    pub(crate) coupons_remain: Option<i64>,
    /// 月票数量；上游未返回时为 `None`。
    pub(crate) monthly_ticket: Option<i64>,
    /// VIP 等级。
    pub(crate) vip_level: i64,
    /// VIP 等级名称。
    pub(crate) vip_name: String,
}

/// 未获取昵称时的默认展示名称。
pub(crate) const DEFAULT_USER_NAME: &str = "已登录 SF 账号";

/// 平台会话同步结果：区分桌面端不支持同步与 Android 同步后的会话状态。
pub(crate) enum AuthSync {
    /// 当前平台无外部原生会话源，保留内存会话。
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Unsupported,
    /// 平台已完成同步；`None` 表示原生侧已登出。
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Synced(Option<AuthSession>),
}

/// App 与 Web Cookie 刻意分离，不能相互转换。
#[derive(Clone, Default)]
pub(crate) struct AuthSession {
    /// 仅供 App 签名接口使用的 Cookie。
    pub(crate) app_cookie: Option<String>,
    /// 仅供网页、AJAX 和静态资源请求使用的 Cookie。
    pub(crate) web_cookie: Option<String>,
    /// 登录后展示的账号名称。
    pub(crate) user_name: String,
}
