//! 官方网页登录窗口与第三方 OAuth 子窗口。
//!
//! 登录窗口与 OAuth 子窗口均使用独立的 InPrivate 隐私会话（`incognito(true)`），
//! 既不残留历史 Cookie，也不会破坏主窗口的 `localStorage` 与缓存数据。

use crate::adapters::sfacg::{cookie, http};
use crate::domain::auth::AuthSession;
use crate::domain::error::{AppError, AppResult};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tauri::{webview::NewWindowResponse, Manager, WebviewUrl, WebviewWindowBuilder};

/// SF 官方网页登录入口。
const OFFICIAL_LOGIN_URL: &str = "https://passport.sfacg.com/";
/// 官方登录 WebView 窗口的唯一标签。
const OFFICIAL_LOGIN_WINDOW_LABEL: &str = "sfacg-official-login";
/// 第三方 OAuth 子窗口标签前缀。
const OAUTH_LOGIN_WINDOW_PREFIX: &str = "sfacg-oauth-login-";
/// 第三方 OAuth 子窗口编号。
static OAUTH_LOGIN_WINDOW_SEQUENCE: AtomicUsize = AtomicUsize::new(0);
/// 防止并发重复打开登录窗口并叠加监听与轮询的互斥标记。
static LOGIN_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// 离开作用域时复位 [`LOGIN_IN_PROGRESS`] 的守卫。
struct LoginSessionGuard;

impl Drop for LoginSessionGuard {
    fn drop(&mut self) {
        LOGIN_IN_PROGRESS.store(false, Ordering::Release);
    }
}

/// 校验登录窗口与 OAuth 弹窗允许导航的目标地址。
///
/// 放行所有 `https://`、`about:blank` 以及 SF 官方域名下的 `http://` 回跳，
/// 拦截其他明文 HTTP 或自定义协议导航。
fn is_allowed_login_navigation(url: &tauri::Url) -> bool {
    match url.scheme() {
        "https" => true,
        "about" => url.as_str() == "about:blank",
        "http" => http::is_sfacg_host(url.host_str()),
        _ => false,
    }
}

/// 打开独立隐私模式的官方登录窗口，轮询 SF 域有效 Cookie 并返回 Web 会话；
/// 用户主动关闭窗口时返回 `Ok(None)`。
pub(crate) async fn start_official_login(app: &tauri::AppHandle) -> AppResult<Option<AuthSession>> {
    if LOGIN_IN_PROGRESS
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        if let Some(window) = app.get_webview_window(OFFICIAL_LOGIN_WINDOW_LABEL) {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        return Err(AppError::invalid_input(
            "官方登录窗口已打开，请在窗口中完成登录",
        ));
    }
    let _active_guard = LoginSessionGuard;

    // 防御性清理可能残留的旧登录窗口并等待异步销毁完成，避免同 label 重建失败。
    if let Some(existing) = app.get_webview_window(OFFICIAL_LOGIN_WINDOW_LABEL) {
        let _ = existing.close();
        for _ in 0..20 {
            if app.get_webview_window(OFFICIAL_LOGIN_WINDOW_LABEL).is_none() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }
    close_oauth_windows(app);

    let login_url: tauri::Url = OFFICIAL_LOGIN_URL
        .parse()
        .map_err(|error| AppError::upstream(format!("官方登录地址无效：{error}")))?;
    let oauth_app = app.clone();
    let close_app = app.clone();
    let login_window = WebviewWindowBuilder::new(
        app,
        OFFICIAL_LOGIN_WINDOW_LABEL,
        WebviewUrl::External(login_url),
    )
    .title("SF 官方登录")
    .inner_size(1020.0, 760.0)
    .min_inner_size(820.0, 600.0)
    .resizable(true)
    .incognito(true)
    .on_navigation(is_allowed_login_navigation)
    .on_new_window(move |url, features| {
        if url.scheme() != "https" {
            return NewWindowResponse::Deny;
        }
        let Ok(blank) = "about:blank".parse::<tauri::Url>() else {
            return NewWindowResponse::Deny;
        };
        let label = format!(
            "{OAUTH_LOGIN_WINDOW_PREFIX}{}",
            OAUTH_LOGIN_WINDOW_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        );
        match WebviewWindowBuilder::new(&oauth_app, label, WebviewUrl::External(blank))
            .window_features(features)
            .title("QQ / 微信登录")
            .inner_size(520.0, 760.0)
            .resizable(true)
            .incognito(true)
            .on_navigation(is_allowed_login_navigation)
            .center()
            .build()
        {
            Ok(window) => NewWindowResponse::Create { window },
            Err(_) => NewWindowResponse::Deny,
        }
    })
    .center()
    .build()
    .map_err(|error| AppError::internal(format!("无法创建官方登录窗口：{error}")))?;

    login_window.on_window_event(move |event| {
        if matches!(
            event,
            tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
        ) {
            close_oauth_windows(&close_app);
        }
    });

    let cookie_urls = [
        "https://book.sfacg.com/",
        "https://api.sfacg.com/",
        OFFICIAL_LOGIN_URL,
    ];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15 * 60);
    loop {
        if std::time::Instant::now() >= deadline {
            let _ = login_window.close();
            close_oauth_windows(app);
            return Err(AppError::upstream("官方登录等待超时，请重新打开登录窗口"));
        }
        let mut session_cookie = None;
        for cookie_url in cookie_urls {
            let Some(window) = app.get_webview_window(OFFICIAL_LOGIN_WINDOW_LABEL) else {
                close_oauth_windows(app);
                return Ok(None);
            };
            let url = cookie_url
                .parse()
                .map_err(|error| AppError::internal(format!("官方 Cookie 地址无效：{error}")))?;
            let cookies = tokio::task::spawn_blocking(move || window.cookies_for_url(url))
                .await
                .map_err(|error| AppError::internal(format!("读取官方登录 Cookie 失败：{error}")))?
                .map_err(|error| AppError::internal(format!("读取官方登录 Cookie 失败：{error}")))?;
            session_cookie = merge_sfacg_session_cookie(session_cookie, cookies);
        }
        if let Some(cookie) =
            session_cookie.filter(|value| cookie::has_cookie_name(value, ".SFCommunity"))
        {
            let _ = login_window.close();
            close_oauth_windows(app);
            return Ok(Some(AuthSession {
                app_cookie: None,
                web_cookie: Some(cookie),
                user_name: "已登录 SF 账号".to_string(),
            }));
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

/// 关闭本次登录产生的第三方 OAuth 子窗口。
fn close_oauth_windows(app: &tauri::AppHandle) {
    for (label, window) in app.webview_windows() {
        if label.starts_with(OAUTH_LOGIN_WINDOW_PREFIX) {
            let _ = window.close();
        }
    }
}

/// 合并已采集的 Cookie，只保留 SF 会话所需且值非空的字段。
///
/// # 参数
/// - `current`：此前从其他 SF 域取得的 Cookie 请求头。
/// - `cookies`：当前 WebView 域返回的 Cookie。
fn merge_sfacg_session_cookie(
    current: Option<String>,
    cookies: Vec<tauri::webview::Cookie<'static>>,
) -> Option<String> {
    let mut cookie_pairs = std::collections::BTreeMap::new();
    if let Some(header) = current {
        for part in header.split(';') {
            let Some((name, value)) = part.trim().split_once('=') else {
                continue;
            };
            let name = name.trim();
            let value = value.trim();
            if !name.is_empty() && !value.is_empty() {
                cookie_pairs.insert(name.to_string(), value.to_string());
            }
        }
    }
    for cookie in cookies {
        let name = cookie.name();
        let value = cookie.value().trim();
        if (name == ".SFCommunity" || name == "session_PC") && !value.is_empty() {
            cookie_pairs.insert(name.to_string(), value.to_string());
        }
    }
    if cookie_pairs.is_empty() {
        return None;
    }
    Some(
        cookie_pairs
            .into_iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; "),
    )
}
