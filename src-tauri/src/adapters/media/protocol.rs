//! `sfmedia` 本地媒体协议与 RFC 9110 Range 音频转发。

use super::{OnlineMediaResource, OnlineMediaState};
use crate::adapters::sfacg::source::SfSource;
use crate::domain::error::{AppError, AppResult};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::http::header::{
    ACCEPT_RANGES, ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS, CACHE_CONTROL,
    CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
};
use tauri::http::{HeaderMap, Method, Request, Response, StatusCode};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};
use tokio::sync::Semaphore;

/// 应用注册的本地媒体协议名称。
pub(crate) const ONLINE_MEDIA_SCHEME: &str = "sfmedia";
/// 单次音频 Range 响应的最大字节数。
const AUDIO_STREAM_CHUNK_BYTES: u64 = 1024 * 1024;
/// 在线媒体上游请求的超时时间。
const ONLINE_MEDIA_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// 允许同时回源抓取的在线漫画页面并发数上限。
const MAX_CONCURRENT_COMIC_FETCHES: usize = 6;

/// 限制并发漫画回源请求数的全局信号量。
static COMIC_FETCH_SLOTS: OnceLock<Semaphore> = OnceLock::new();

fn comic_fetch_slots() -> &'static Semaphore {
    COMIC_FETCH_SLOTS.get_or_init(|| Semaphore::new(MAX_CONCURRENT_COMIC_FETCHES))
}

/// 创建带有跨域、禁用缓存和暴露响应头配置的媒体响应构造器。
fn media_response_builder(status: StatusCode) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        .header(ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(
            ACCESS_CONTROL_EXPOSE_HEADERS,
            "Content-Range, Content-Length",
        )
        .header(CACHE_CONTROL, "no-store")
}

/// 创建纯文本媒体错误响应。
fn media_error_response(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    media_response_builder(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(message.as_bytes().to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// 创建 Range 无法满足时的标准 416 响应。
fn audio_range_not_satisfiable(total: Option<u64>) -> Response<Vec<u8>> {
    let mut builder =
        media_response_builder(StatusCode::RANGE_NOT_SATISFIABLE).header(ACCEPT_RANGES, "bytes");
    if let Some(total) = total {
        builder = builder.header(CONTENT_RANGE, format!("bytes */{total}"));
    }
    builder
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(b"Requested range is not available".to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// 解析后的客户端字节范围请求。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RequestedRange {
    /// 未携带 `Range` 头或范围单位非 `bytes=`，按完整资源响应。
    Full,
    /// 前向字节范围 `bytes=start-[end]`，保证存在 `end` 时满足 `end >= start`。
    Bounds { start: u64, end: Option<u64> },
    /// 后缀字节范围 `bytes=-suffix_length`（`suffix_length > 0`）。
    Suffix(u64),
    /// 范围语法非法、倒置（`end < start`）或 `bytes=-0`，必须返回 416。
    Invalid,
}

/// 解析客户端 `Range` 请求头中的第一个字节范围。
///
/// # 参数
/// - `value`：原始 `Range` 请求头。
///
/// # 返回
/// 结构化的 [`RequestedRange`]，区分完整请求、前向范围、后缀范围与非法范围。
fn parse_requested_range(value: Option<&str>) -> RequestedRange {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return RequestedRange::Full;
    };
    if !raw
        .as_bytes()
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"bytes="))
    {
        return RequestedRange::Full;
    }
    let spec = &raw[6..];
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((start_str, end_str)) = first.split_once('-') else {
        return RequestedRange::Invalid;
    };
    let start_str = start_str.trim();
    let end_str = end_str.trim();
    if start_str.is_empty() {
        return match end_str.parse::<u64>() {
            Ok(length) if length > 0 => RequestedRange::Suffix(length),
            _ => RequestedRange::Invalid,
        };
    }
    let Ok(start) = start_str.parse::<u64>() else {
        return RequestedRange::Invalid;
    };
    if end_str.is_empty() {
        return RequestedRange::Bounds { start, end: None };
    }
    match end_str.parse::<u64>() {
        Ok(end) if end >= start => RequestedRange::Bounds {
            start,
            end: Some(end),
        },
        _ => RequestedRange::Invalid,
    }
}

/// 解析上游 `Content-Range: bytes <start>-<end>/<total|*>` 响应头。
///
/// 返回 `(start, end, total)`；格式为 `bytes */total` 或无效时返回 `None`。
fn parse_content_range(headers: &HeaderMap) -> Option<(u64, u64, Option<u64>)> {
    let raw = headers.get(CONTENT_RANGE)?.to_str().ok()?.trim();
    if !raw
        .as_bytes()
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"bytes "))
    {
        return None;
    }
    let rest = &raw[6..];
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_str, end_str) = range_part.trim().split_once('-')?;
    let start = start_str.trim().parse::<u64>().ok()?;
    let end = end_str.trim().parse::<u64>().ok()?;
    let total = match total_part.trim() {
        "*" => None,
        digits => Some(digits.parse::<u64>().ok()?),
    };
    Some((start, end, total))
}

/// 从响应状态码与响应头提取资源总字节数。
///
/// 优先解析 `Content-Range` 的总长度；仅当状态码为 `200 OK` 时才回退读取
/// `Content-Length`，避免在 `206 Partial Content` 上把分片长度误当成总长度。
///
/// # 参数
/// - `status`：上游 HTTP 响应状态码。
/// - `headers`：上游 HTTP 响应头。
fn response_total_bytes(status: StatusCode, headers: &HeaderMap) -> Option<u64> {
    headers
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit_once('/'))
        .and_then(|(_, total)| total.trim().parse::<u64>().ok())
        .or_else(|| {
            if status != StatusCode::OK {
                return None;
            }
            headers
                .get(CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok())
        })
}

/// 构造 `206 Partial Content` 响应，始终携带符合规范的 `Content-Range`。
fn partial_audio_response(
    content_type: String,
    start: u64,
    total: Option<u64>,
    body: Vec<u8>,
) -> Response<Vec<u8>> {
    let actual_end = start.saturating_add(body.len() as u64 - 1);
    let content_range = match total {
        Some(total) => format!("bytes {start}-{actual_end}/{total}"),
        None => format!("bytes {start}-{actual_end}/*"),
    };
    media_response_builder(StatusCode::PARTIAL_CONTENT)
        .header(CONTENT_TYPE, content_type)
        .header(ACCEPT_RANGES, "bytes")
        .header(CONTENT_LENGTH, body.len() as u64)
        .header(CONTENT_RANGE, content_range)
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// 读取上游响应中指定偏移和长度的数据窗口。
///
/// # 参数
/// - `response`：仍可继续读取的流式响应。
/// - `skip`：需要跳过的字节数。
/// - `limit`：最多读取的字节数。
///
/// # 错误
/// 上游流读取失败时返回错误消息。
async fn read_response_window(
    mut response: reqwest::Response,
    skip: u64,
    limit: usize,
) -> AppResult<Vec<u8>> {
    let mut body = Vec::with_capacity(limit.min(256 * 1024));
    let mut remaining_skip = skip;
    while remaining_skip > 0 {
        let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| AppError::upstream(format!("无法读取在线音频数据：{error}")))?
        else {
            return Ok(body);
        };
        let chunk_len = chunk.len() as u64;
        if chunk_len <= remaining_skip {
            remaining_skip -= chunk_len;
            continue;
        }
        let offset = remaining_skip as usize;
        remaining_skip = 0;
        let take = (chunk.len() - offset).min(limit);
        body.extend_from_slice(&chunk[offset..offset + take]);
        if body.len() >= limit {
            return Ok(body);
        }
    }
    while body.len() < limit {
        let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| AppError::upstream(format!("无法读取在线音频数据：{error}")))?
        else {
            break;
        };
        let remaining = limit - body.len();
        let take = chunk.len().min(remaining);
        body.extend_from_slice(&chunk[..take]);
        if take < chunk.len() {
            break;
        }
    }
    Ok(body)
}

/// 将受保护的上游音频按分片（1 MiB）转发为本地音频流响应，避免 Tauri 自定义协议一次性将大文件读入内存。
async fn serve_audio_stream<R: Runtime>(
    app: &tauri::AppHandle<R>,
    source: &str,
    referer: &str,
    method: &Method,
    range_header: Option<&str>,
) -> Response<Vec<u8>> {
    let client = match SfSource::new(app) {
        Ok(client) => client,
        Err(error) => return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string()),
    };
    let is_head = *method == Method::HEAD;
    let range = parse_requested_range(range_header);
    if !is_head && range == RequestedRange::Invalid {
        return audio_range_not_satisfiable(None);
    }

    let mut request = match client.audio_asset_request(
        source,
        referer,
        "audio/mpeg,audio/*,*/*;q=0.8",
    ) {
        Ok(request) => request.timeout(ONLINE_MEDIA_REQUEST_TIMEOUT),
        Err(error) => return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string()),
    };

    let upstream_range = if is_head {
        Some("bytes=0-0".to_string())
    } else {
        match range {
            RequestedRange::Full => Some(format!("bytes=0-{}", AUDIO_STREAM_CHUNK_BYTES - 1)),
            RequestedRange::Invalid => None,
            RequestedRange::Bounds {
                start,
                end: requested_end,
            } => {
                let end = start
                    .saturating_add(AUDIO_STREAM_CHUNK_BYTES - 1)
                    .min(requested_end.unwrap_or(u64::MAX));
                Some(format!("bytes={start}-{end}"))
            }
            RequestedRange::Suffix(suffix_len) => Some(format!("bytes=-{suffix_len}")),
        }
    };
    if let Some(range_value) = upstream_range {
        request = request.header(RANGE, range_value);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            return media_error_response(
                StatusCode::BAD_GATEWAY,
                &format!("无法连接在线音频：{error}"),
            )
        }
    };
    let status = response.status();
    let total = response_total_bytes(status, response.headers());
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        return audio_range_not_satisfiable(total);
    }
    if !status.is_success() {
        return media_error_response(
            StatusCode::BAD_GATEWAY,
            &format!("在线音频请求被拒绝：{status}"),
        );
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("audio/mpeg")
        .to_string();

    if is_head {
        let mut builder = media_response_builder(StatusCode::OK)
            .header(CONTENT_TYPE, content_type)
            .header(ACCEPT_RANGES, "bytes");
        if let Some(total) = total {
            builder = builder.header(CONTENT_LENGTH, total);
        }
        return builder
            .body(Vec::new())
            .unwrap_or_else(|_| Response::new(Vec::new()));
    }

    match range {
        RequestedRange::Full => {
            let parsed_range = parse_content_range(response.headers());
            let body = match read_response_window(
                response,
                0,
                AUDIO_STREAM_CHUNK_BYTES as usize,
            )
            .await
            {
                Ok(bytes) => bytes,
                Err(error) => {
                    return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string())
                }
            };
            if body.is_empty() {
                return media_error_response(StatusCode::BAD_GATEWAY, "在线音频内容为空");
            }
            let start = if status == StatusCode::PARTIAL_CONTENT {
                parsed_range.map(|(start, _, _)| start).unwrap_or(0)
            } else {
                0
            };
            if start == 0 && total == Some(body.len() as u64) {
                return media_response_builder(StatusCode::OK)
                    .header(CONTENT_TYPE, content_type)
                    .header(ACCEPT_RANGES, "bytes")
                    .header(CONTENT_LENGTH, body.len() as u64)
                    .body(body)
                    .unwrap_or_else(|_| Response::new(Vec::new()));
            }
            partial_audio_response(content_type, start, total, body)
        }
        RequestedRange::Suffix(suffix_len) => {
            if status == StatusCode::PARTIAL_CONTENT {
                let Some((start, _, _)) = parse_content_range(response.headers()) else {
                    return media_error_response(StatusCode::BAD_GATEWAY, "上游音频返回了无效的字节范围");
                };
                let body = match read_response_window(
                    response,
                    0,
                    AUDIO_STREAM_CHUNK_BYTES as usize,
                )
                .await
                {
                    Ok(body) => body,
                    Err(error) => {
                        return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string())
                    }
                };
                if body.is_empty() {
                    return media_error_response(StatusCode::BAD_GATEWAY, "在线音频内容为空");
                }
                return partial_audio_response(content_type, start, total, body);
            }
            if let Some(total) = total {
                if total == 0 {
                    return audio_range_not_satisfiable(Some(0));
                }
                let start = total.saturating_sub(suffix_len);
                let limit = total
                    .saturating_sub(start)
                    .min(AUDIO_STREAM_CHUNK_BYTES) as usize;
                let body = match read_response_window(response, start, limit).await {
                    Ok(body) => body,
                    Err(error) => {
                        return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string())
                    }
                };
                if body.is_empty() {
                    return audio_range_not_satisfiable(Some(total));
                }
                return partial_audio_response(content_type, start, Some(total), body);
            }
            audio_range_not_satisfiable(None)
        }
        RequestedRange::Bounds {
            start,
            end: requested_end,
        } => {
            if total.is_some_and(|total| start >= total) {
                return audio_range_not_satisfiable(total);
            }
            let end = start
                .saturating_add(AUDIO_STREAM_CHUNK_BYTES - 1)
                .min(requested_end.unwrap_or(u64::MAX));
            let body_limit = (end.saturating_sub(start).saturating_add(1)) as usize;
            let skip = if status == StatusCode::OK { start } else { 0 };
            let body = match read_response_window(response, skip, body_limit).await {
                Ok(body) => body,
                Err(error) => {
                    return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string())
                }
            };
            if body.is_empty() {
                if status == StatusCode::OK {
                    return audio_range_not_satisfiable(total);
                }
                return media_error_response(StatusCode::BAD_GATEWAY, "在线音频内容为空");
            }
            partial_audio_response(content_type, start, total, body)
        }
        RequestedRange::Invalid => audio_range_not_satisfiable(total),
    }
}

/// 读取漫画页面缓存，缺失时在并发限额内从上游下载并在阻塞线程池写回缓存。
async fn serve_comic_page<R: Runtime>(
    app: &tauri::AppHandle<R>,
    source: &str,
    referer: &str,
    cache_path: PathBuf,
    method: &Method,
) -> Response<Vec<u8>> {
    let read_path = cache_path.clone();
    let cached = tokio::task::spawn_blocking(move || fs::read(&read_path))
        .await
        .ok()
        .and_then(Result::ok);
    let bytes = match cached {
        Some(bytes) => bytes,
        None => {
            let Ok(_permit) = comic_fetch_slots().acquire().await else {
                return media_error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "在线漫画拉取通道不可用",
                );
            };
            let client = match SfSource::new(app) {
                Ok(client) => client,
                Err(error) => {
                    return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string())
                }
            };
            match super::fetch::fetch_remote_image(
                &client,
                source,
                referer,
                Some(ONLINE_MEDIA_REQUEST_TIMEOUT),
            )
            .await
            {
                Ok(image) => {
                    let payload = image.bytes;
                    let write_path = cache_path;
                    match tokio::task::spawn_blocking(move || {
                        if let Err(error) = crate::adapters::storage::replace_file(
                            &write_path,
                            &payload,
                            "在线媒体缓存",
                        ) {
                            log_debug!("[sfacg] online comic page cache skipped: {error}");
                        }
                        payload
                    })
                    .await
                    {
                        Ok(payload) => payload,
                        Err(_) => {
                            return media_error_response(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "在线漫画缓存写入意外中断",
                            );
                        }
                    }
                }
                Err(error) => {
                    return media_error_response(StatusCode::BAD_GATEWAY, &error.to_string())
                }
            }
        }
    };
    let content_type = super::fetch::image_content_type(&bytes);
    let content_length = bytes.len();
    let body = if *method == Method::HEAD {
        Vec::new()
    } else {
        bytes
    };
    media_response_builder(StatusCode::OK)
        .header(CONTENT_TYPE, content_type)
        .header(CONTENT_LENGTH, content_length as u64)
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// 解析媒体协议路径并分派到音频或漫画处理逻辑。
async fn serve_online_media<R: Runtime>(
    app: &tauri::AppHandle<R>,
    path: &str,
    method: &Method,
    range_header: Option<&str>,
) -> Response<Vec<u8>> {
    let mut segments = path.trim_start_matches('/').split('/');
    let kind = segments.next().unwrap_or_default();
    let token = segments.next().unwrap_or_default();
    if token.is_empty() || segments.next().is_some() {
        return media_error_response(StatusCode::NOT_FOUND, "在线媒体地址无效");
    }
    let Some(resource) = app.state::<OnlineMediaState>().get(token) else {
        return media_error_response(StatusCode::NOT_FOUND, "在线媒体已失效，请重新加载");
    };
    match (kind, resource) {
        ("audio", OnlineMediaResource::Audio { source, referer }) => {
            serve_audio_stream(app, &source, &referer, method, range_header).await
        }
        (
            "comic",
            OnlineMediaResource::ComicPage {
                source,
                referer,
                cache_path,
            },
        ) => serve_comic_page(app, &source, &referer, cache_path, method).await,
        _ => media_error_response(StatusCode::NOT_FOUND, "在线媒体类型不匹配"),
    }
}

/// 处理 Tauri 注册的 `sfmedia` 异步协议请求。
///
/// 仅允许主窗口（`"main"`）发起 `GET`/`HEAD` 请求，拦截其他窗口与写方法。
pub(crate) fn handle_online_media_request<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    if context.webview_label() != "main" {
        responder.respond(media_error_response(
            StatusCode::FORBIDDEN,
            "禁止非主窗口访问在线媒体",
        ));
        return;
    }
    let method = request.method().clone();
    if method != Method::GET && method != Method::HEAD {
        responder.respond(media_error_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "仅支持 GET 或 HEAD 媒体请求",
        ));
        return;
    }
    let app = context.app_handle().clone();
    let path = request.uri().path().to_string();
    let range_header = request
        .headers()
        .get(RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    tauri::async_runtime::spawn(async move {
        let mut response = serve_online_media(&app, &path, &method, range_header.as_deref()).await;
        if method == Method::HEAD {
            response.body_mut().clear();
        }
        responder.respond(response);
    });
}

#[cfg(test)]
mod tests {
    use super::{parse_content_range, parse_requested_range, response_total_bytes, RequestedRange};
    use tauri::http::header::{CONTENT_LENGTH, CONTENT_RANGE};
    use tauri::http::{HeaderMap, HeaderValue, StatusCode};

    #[test]
    fn ranges_parse_bounds_suffix_full_and_reject_invalid() {
        assert_eq!(parse_requested_range(None), RequestedRange::Full);
        assert_eq!(
            parse_requested_range(Some("items=0-5")),
            RequestedRange::Full
        );
        assert_eq!(
            parse_requested_range(Some("bytes=10-19")),
            RequestedRange::Bounds {
                start: 10,
                end: Some(19),
            }
        );
        assert_eq!(
            parse_requested_range(Some("bytes=10-")),
            RequestedRange::Bounds {
                start: 10,
                end: None,
            }
        );
        assert_eq!(
            parse_requested_range(Some("bytes=-500")),
            RequestedRange::Suffix(500)
        );
        assert_eq!(
            parse_requested_range(Some("bytes=20-10")),
            RequestedRange::Invalid,
            "结束位置小于起始位置必须返回 416"
        );
        assert_eq!(
            parse_requested_range(Some("bytes=-0")),
            RequestedRange::Invalid,
            "长度为 0 的后缀范围必须返回 416"
        );
        assert_eq!(
            parse_requested_range(Some("bytes=abc-def")),
            RequestedRange::Invalid
        );
    }

    #[test]
    fn response_total_bytes_only_falls_back_to_content_length_on_200_ok() {
        let mut partial_headers = HeaderMap::new();
        partial_headers.insert(CONTENT_LENGTH, HeaderValue::from_static("1024"));
        assert_eq!(
            response_total_bytes(StatusCode::PARTIAL_CONTENT, &partial_headers),
            None,
            "206 缺少 Content-Range 时不得把分片 Content-Length 误作总字节数"
        );
        assert_eq!(
            response_total_bytes(StatusCode::OK, &partial_headers),
            Some(1024),
            "200 OK 可以安全回退到 Content-Length"
        );

        partial_headers.insert(
            CONTENT_RANGE,
            HeaderValue::from_static("bytes 0-1023/5242880"),
        );
        assert_eq!(
            response_total_bytes(StatusCode::PARTIAL_CONTENT, &partial_headers),
            Some(5_242_880)
        );
        assert_eq!(
            parse_content_range(&partial_headers),
            Some((0, 1023, Some(5_242_880)))
        );

        partial_headers.insert(CONTENT_RANGE, HeaderValue::from_static("Bytes 0-1023/*"));
        assert_eq!(
            response_total_bytes(StatusCode::PARTIAL_CONTENT, &partial_headers),
            None,
            "总长度未知的 206 不得回退到分片 Content-Length"
        );
        assert_eq!(parse_content_range(&partial_headers), Some((0, 1023, None)));
    }
}
