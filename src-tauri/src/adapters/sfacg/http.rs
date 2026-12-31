//! 进程级共享 HTTP 客户端与媒体地址校验。
//!
//! `SfSource` 会按命令、按媒体 Range 请求反复创建，若每次新建 `reqwest::Client`
//! 就会丢掉连接池和 TLS 会话。客户端在这里只以纯静态配置构建一次，其余位置克隆句柄：
//! API 与网页客户端仅允许在 SF 官方 HTTPS 域名间重定向，媒体资产客户端放行 HTTPS CDN 跳转。

use super::device::SF_WEB_USER_AGENT;
use crate::domain::error::{AppError, AppResult};
use std::sync::OnceLock;
use std::time::Duration;

/// App 接口请求超时。
const APP_TIMEOUT: Duration = Duration::from_secs(15);
/// 网页请求超时。
const WEB_TIMEOUT: Duration = Duration::from_secs(15);
/// 允许的最大重定向跳数。
const MAX_REDIRECTS: usize = 5;

/// 共享的 App HTTP 客户端（不绑定动态 `User-Agent`，由单次请求按设备快照附加）。
static APP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
/// 共享的网页 HTTP 客户端。
static WEB_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
/// 共享的媒体资产 HTTP 客户端（允许官方地址经 HTTPS 302 跳转至第三方 CDN，跨站重定向由 reqwest 自动剥离 Cookie）。
static ASSET_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// 校验并规范化外部媒体资源 URL（允许公网 HTTPS/HTTP CDN 域名，拒绝凭据、控制字符与本机/IP 地址）。
///
/// 会将不含非默认端口的 `http://` 升级为 `https://`。请求层应结合 [`is_sfacg_host`]
/// 仅在访问 `*.sfacg.com` 时附带 Cookie，避免向第三方 CDN 泄露会话凭证。
pub(crate) fn validate_asset_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(AppError::upstream("媒体资源地址无效"));
    }
    let mut url =
        reqwest::Url::parse(trimmed).map_err(|_| AppError::upstream("媒体资源地址无效"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::upstream("媒体资源地址无效"));
    }
    let Some(host) = url.host_str() else {
        return Err(AppError::upstream("媒体资源地址无效"));
    };
    if host.eq_ignore_ascii_case("localhost")
        || host.starts_with('[')
        || host.parse::<std::net::IpAddr>().is_ok()
    {
        return Err(AppError::upstream("媒体资源地址无效"));
    }
    match url.scheme() {
        "https" => {}
        "http" => {
            if url.port().is_some() {
                return Err(AppError::upstream("媒体资源地址无效"));
            }
            url.set_scheme("https")
                .map_err(|_| AppError::upstream("媒体资源地址无效"))?;
        }
        _ => return Err(AppError::upstream("媒体资源地址无效")),
    }
    Ok(url.to_string())
}

/// 校验并规范化 SF 官方域名媒体资源 URL（用于章节正文 HTML 中的内嵌 `<img>` 过滤）。
pub(crate) fn validate_sfacg_asset_url(raw: &str) -> AppResult<String> {
    let normalized = validate_asset_url(raw)?;
    let parsed = reqwest::Url::parse(&normalized)
        .map_err(|_| AppError::upstream("仅允许访问 SF 官方媒体地址"))?;
    if !is_sfacg_host(parsed.host_str()) {
        return Err(AppError::upstream("仅允许访问 SF 官方媒体地址"));
    }
    Ok(normalized)
}

/// 判断主机名是否为 `sfacg.com` 或其子域（不区分大小写）。
pub(crate) fn is_sfacg_host(host: Option<&str>) -> bool {
    let Some(host) = host else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "sfacg.com" || host.ends_with(".sfacg.com")
}

/// 返回用于 SF App API 的共享客户端。
///
/// 客户端本身不携带动态 `User-Agent`，避免远程设备渠道或厂商名导致初始化失败或冻结旧设备编号；
/// 调用方应在每次请求上附带当前设备快照生成的 `User-Agent`。
pub(crate) fn app_client() -> reqwest::Client {
    APP_CLIENT
        .get_or_init(|| {
            build(None, APP_TIMEOUT, false, sfacg_redirect_policy())
                .expect("构建 SF App 网络客户端失败：静态配置，不会失败")
        })
        .clone()
}

/// 返回使用桌面浏览器请求画像的共享客户端。
pub(crate) fn web_client() -> reqwest::Client {
    WEB_CLIENT
        .get_or_init(|| {
            build(
                Some(SF_WEB_USER_AGENT),
                WEB_TIMEOUT,
                true,
                sfacg_redirect_policy(),
            )
            .expect("构建 SF 网页网络客户端失败：静态配置，不会失败")
        })
        .clone()
}

/// 返回用于下载或流式播放媒体资产的共享客户端。
///
/// 放行指向外部 HTTPS CDN（如对象存储）的重定向，同时禁止降级为明文 HTTP 或携带用户凭据，
/// 跨站重定向时 `reqwest` 会自动剥离 `Cookie` 头。
pub(crate) fn asset_client() -> reqwest::Client {
    ASSET_CLIENT
        .get_or_init(|| {
            build(None, APP_TIMEOUT, false, asset_redirect_policy())
                .expect("构建 SF 媒体网络客户端失败：静态配置，不会失败")
        })
        .clone()
}

/// 构建仅允许跳转到 `https://sfacg.com` 或 `https://*.sfacg.com`（最多 5 跳）的重定向策略。
///
/// 防止带签名头和登录 Cookie 的 API/网页请求通过 301/302 重定向跳转到第三方域名或降级为明文 HTTP。
fn sfacg_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error("SF 请求重定向次数过多");
        }
        let url = attempt.url();
        let valid_scheme = url.scheme() == "https";
        let no_userinfo = url.username().is_empty() && url.password().is_none();
        if valid_scheme && no_userinfo && is_sfacg_host(url.host_str()) {
            attempt.follow()
        } else {
            attempt.error("已拦截非 SF 官方 HTTPS 重定向")
        }
    })
}

/// 构建允许媒体资产经 HTTPS 重定向到第三方 CDN 的策略（最多 5 跳，禁止 HTTP 降级与 userinfo）。
fn asset_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error("媒体请求重定向次数过多");
        }
        let url = attempt.url();
        let valid_scheme = url.scheme() == "https";
        let no_userinfo = url.username().is_empty() && url.password().is_none();
        if valid_scheme && no_userinfo && url.host_str().is_some() {
            attempt.follow()
        } else {
            attempt.error("已拦截不安全的媒体重定向")
        }
    })
}

/// 按静态网络配置构建共享 `reqwest::Client`。
fn build(
    user_agent: Option<&str>,
    timeout: Duration,
    browser_headers: bool,
    redirect_policy: reqwest::redirect::Policy,
) -> reqwest::Result<reqwest::Client> {
    let mut headers = reqwest::header::HeaderMap::new();
    if browser_headers {
        headers.insert(
            reqwest::header::ACCEPT_LANGUAGE,
            reqwest::header::HeaderValue::from_static("zh-CN,zh;q=0.9,en;q=0.8"),
        );
    }
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(redirect_policy)
        .default_headers(headers);
    if let Some(user_agent) = user_agent {
        builder = builder.user_agent(user_agent);
    }
    builder.build()
}
