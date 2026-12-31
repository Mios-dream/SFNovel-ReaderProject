//! Android 官方登录窗口。

use super::call_auth;
use crate::domain::error::AppResult;
use serde::Deserialize;

/// Android 原生登录窗口返回的结果载荷。
#[derive(Deserialize)]
struct OfficialLoginResponse {
    /// 用户是否实际完成登录；手动关闭或返回取消时为 `false`。
    #[serde(default)]
    completed: bool,
}

/// 打开平台官方登录页，返回用户是否完成了登录流程。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 返回
/// `Ok(true)` 表示登录完成并可同步会话，`Ok(false)` 表示用户取消。
///
/// # 错误
/// 插件无法打开登录页时返回存储类错误。
pub(crate) async fn start_official_login(app: &tauri::AppHandle) -> AppResult<bool> {
    let response = call_auth::<OfficialLoginResponse, _>(
        app,
        "startOfficialLogin",
        (),
        "无法打开 Android 官方登录页",
    )
    .await?;
    Ok(response.completed)
}
