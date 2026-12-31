//! 网页文字章节正文与 VIP 图片正文读取。

use super::html::{decode_entities, html_tag_attribute};
use super::WebClient;
use crate::adapters::sfacg::http::validate_sfacg_asset_url;
use crate::domain::content::normalize_chapter_text;
use crate::domain::error::{AppError, AppResult};
use crate::domain::ids::{validate_chapter_id, validate_novel_id};
use md5::{Digest, Md5};

/// 网页在未授权 VIP 章节时返回的订阅提示图 MD5。
const VIP_SUBSCRIPTION_PLACEHOLDER_MD5: [u8; 16] = [
    0x41, 0x2c, 0xee, 0x87, 0x2b, 0x67, 0xea, 0x5d, 0x63, 0x70, 0xe8, 0x59, 0x68, 0x65, 0x89, 0xc4,
];

/// VIP 章节返回的已校验图片。
pub(crate) struct VipChapterImage {
    /// 已校验格式的图片二进制内容。
    pub(crate) bytes: Vec<u8>,
    /// 根据文件签名识别出的图片扩展名。
    pub(crate) extension: &'static str,
}

impl WebClient {
    /// 读取普通网页文字章节并转换为可持久化的文本格式。
    ///
    /// 保留章节正文中通过 SF 官方域名校验的远程图片标记，供后续下载器解析。
    ///
    /// # 参数
    /// - `novel_id`：作品编号（必须为正数），用于构造章节地址和 Referer。
    /// - `volume_id`：分卷编号（必须为正数），用于构造章节地址。
    /// - `chapter_id`：章节编号（必须为正数）。
    ///
    /// # 返回
    /// 返回规范化换行并去除首尾空白的章节正文。
    ///
    /// # 错误
    /// 参数非法、页面请求失败、缺少 `#ChapterBody` 容器或正文为空时返回错误。
    pub(crate) async fn chapter_content(
        &self,
        novel_id: i64,
        volume_id: i64,
        chapter_id: i64,
    ) -> AppResult<String> {
        validate_novel_id(novel_id)?;
        if volume_id <= 0 {
            return Err(AppError::invalid_input("分卷编号无效"));
        }
        validate_chapter_id(chapter_id)?;
        let html = self
            .page_request(
                format!("https://book.sfacg.com/Novel/{novel_id}/{volume_id}/{chapter_id}/"),
                Some(&format!(
                    "https://book.sfacg.com/Novel/{novel_id}/MainIndex/"
                )),
            )
            .send()
            .await
            .map_err(|error| AppError::upstream(format!("无法读取 SF 网页章节：{error}")))?
            .error_for_status()
            .map_err(|error| AppError::upstream(format!("SF 网页章节请求被拒绝：{error}")))?
            .text()
            .await
            .map_err(|error| AppError::upstream(format!("SF 网页章节格式无效：{error}")))?;
        let body = extract_chapter_body(&html)?;
        let plain = normalize_chapter_text(&chapter_html_to_markdown(body));
        if plain.trim().is_empty() {
            return Err(AppError::upstream("SF 网页章节正文为空"));
        }
        Ok(plain.trim().to_string())
    }

    /// 请求已授权 VIP 文字章节的图片内容。
    ///
    /// 请求刻意限制为原生 Web 会话。仅有成功 HTTP 状态或图片 MIME 类型不足以证明可用，
    /// 因为上游会以 `200 image/png` 返回订阅提示图。
    pub(crate) async fn vip_chapter_image(
        &self,
        novel_id: i64,
        chapter_id: i64,
    ) -> AppResult<VipChapterImage> {
        validate_novel_id(novel_id)?;
        validate_chapter_id(chapter_id)?;
        self.require_session()?;
        let referer = format!("https://book.sfacg.com/vip/c/{chapter_id}/");
        let response = self
            .ajax_request("https://book.sfacg.com/ajax/ashx/common.ashx", &referer)
            .query(&[
                ("op", "getChapPic"),
                ("tp", "true"),
                ("quick", "true"),
                ("cid", &chapter_id.to_string()),
                ("nid", &novel_id.to_string()),
                ("font", "18"),
                ("lang", ""),
                ("w", "728"),
            ])
            .header(
                reqwest::header::ACCEPT,
                "image/avif,image/webp,image/apng,image/*,*/*;q=0.8",
            )
            .send()
            .await
            .map_err(|error| AppError::upstream(format!("无法读取 VIP 章节图片：{error}")))?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED
            || response.status() == reqwest::StatusCode::FORBIDDEN
        {
            return Err(AppError::unauthenticated("网页登录会话已失效"));
        }
        let response = response
            .error_for_status()
            .map_err(|error| AppError::upstream(format!("VIP 章节图片请求被拒绝：{error}")))?;
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let bytes = response
            .bytes()
            .await
            .map_err(|error| AppError::upstream(format!("无法读取 VIP 章节图片数据：{error}")))?
            .to_vec();
        let extension = if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            "gif"
        } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            "png"
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            "jpg"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "webp"
        } else {
            return Err(AppError::upstream(if content_type.contains("text/html") {
                "VIP 章节未返回图片内容，请确认网页登录会话和购买状态"
            } else {
                "VIP 章节资源格式无效"
            }));
        };
        if bytes.len() < 512 {
            return Err(AppError::upstream("VIP 章节图片数据无效或为空"));
        }
        if is_vip_subscription_placeholder(&bytes) {
            return Err(AppError::upstream(
                "VIP 章节未授权访问：网页返回了订阅提示图，请确认本章已订阅",
            ));
        }
        Ok(VipChapterImage { bytes, extension })
    }
}

/// 判断图片内容是否为 SF 的 VIP 订阅提示图。
fn is_vip_subscription_placeholder(bytes: &[u8]) -> bool {
    Md5::digest(bytes).as_slice() == VIP_SUBSCRIPTION_PLACEHOLDER_MD5
}

/// 提取 `#ChapterBody` 容器内的完整 HTML 片段，按嵌套 `<div>...</div>` 深度定位闭合标签。
///
/// 避免正文内嵌 `<div>` 区块时在首个 `</div>` 处提前截断章节内容。
fn extract_chapter_body(html: &str) -> AppResult<&str> {
    let start = html
        .find("id=\"ChapterBody\"")
        .or_else(|| html.find("id='ChapterBody'"))
        .ok_or_else(|| AppError::upstream("SF 网页响应中没有找到 #ChapterBody"))?;
    let body_start = html[start..]
        .find('>')
        .map(|offset| start + offset + 1)
        .ok_or_else(|| AppError::upstream("SF 章节正文结构无效"))?;
    let mut cursor = body_start;
    let mut depth = 1usize;
    while let Some(offset) = html[cursor..].find('<') {
        let tag_start = cursor + offset;
        let Some(tag_len) = html[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + tag_len;
        let inner = html[tag_start + 1..tag_end].trim();
        if let Some(after_slash) = inner.strip_prefix('/') {
            let tag_name = after_slash.trim_start();
            if is_div_tag_name(tag_name) {
                depth -= 1;
                if depth == 0 {
                    return Ok(&html[body_start..tag_start]);
                }
            }
        } else if is_div_tag_name(inner) && !inner.ends_with('/') {
            depth += 1;
        }
        cursor = tag_end + 1;
    }
    Err(AppError::upstream("SF 章节正文结构无效"))
}

/// 判断标签内部文本是否以独立的 `div` 标签名开头（不区分大小写）。
fn is_div_tag_name(inner: &str) -> bool {
    inner
        .as_bytes()
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"div"))
        && inner
            .as_bytes()
            .get(3)
            .is_none_or(|byte| byte.is_ascii_whitespace() || *byte == b'/')
}

/// 将章节 HTML 还原为可持久化的正文：换行标签转成换行符，仅保留 SF 官方域名图片标记。
///
/// 实体解码只作用于标签之外的文本，因此 `&lt;br&gt;` 这类写法会保留为字面文本，
/// 不会被当成标签吃掉；非 `sfacg.com` 域名的 `<img>` 标签直接丢弃以防 Cookie 外泄。
fn chapter_html_to_markdown(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(tag_start) = remaining.find('<') {
        output.push_str(&decode_entities(&remaining[..tag_start]));
        let after_start = &remaining[tag_start..];
        let Some(tag_end) = after_start.find('>') else {
            output.push_str(&decode_entities(after_start));
            return output;
        };
        let tag = &after_start[..=tag_end];
        let normalized = tag.to_ascii_lowercase();
        if normalized.starts_with("<br") || normalized.starts_with("</p") {
            output.push('\n');
        } else if normalized.starts_with("<img") {
            if let Some(source) = html_tag_attribute(tag, "src") {
                let source = source
                    .strip_prefix("//")
                    .map_or_else(|| source.to_string(), |value| format!("https://{value}"));
                if let Ok(validated) = validate_sfacg_asset_url(&source) {
                    output.push_str(&format!("\n[img=]{validated}[/img]\n"));
                }
            }
        }
        remaining = &after_start[tag_end + 1..];
    }
    output.push_str(&decode_entities(remaining));
    output
}

#[cfg(test)]
mod tests {
    use super::{chapter_html_to_markdown, extract_chapter_body};

    #[test]
    fn chapter_html_keeps_sfacg_images_and_drops_untrusted_hosts() {
        let html = concat!(
            "第一段&nbsp;&nbsp;缩进。<BR class=\"x\">第二段</p>",
            "字面 &lt;br&gt; 保留。",
            "<img src=\"//img.sfacg.com/a.jpg\">",
            "<img src=\"http://pic.sfacg.com/b.png\">",
            "<img src=\"https://evil.example/steal.png\">",
            "<img src=\"http://127.0.0.1/local.png\">"
        );

        assert_eq!(
            chapter_html_to_markdown(html),
            concat!(
                "第一段  缩进。\n第二段\n字面 <br> 保留。\n",
                "[img=]https://img.sfacg.com/a.jpg[/img]\n\n",
                "[img=]https://pic.sfacg.com/b.png[/img]\n"
            )
        );
    }

    #[test]
    fn extract_chapter_body_tracks_nested_div_depth() {
        let html = r#"<html><div id="ChapterBody"><p>开头<S级><1话></p><div class="note"><p>中间</p><div class="inner">深层</div></div><p>结尾</p></div><div>外部</div></html>"#;
        let body = extract_chapter_body(html).expect("应正确匹配外层 #ChapterBody 闭合标签");

        assert!(body.contains("开头<S级><1话>"));
        assert!(body.contains("深层"));
        assert!(body.contains("结尾"));
        assert!(!body.contains("外部"));
    }
}
