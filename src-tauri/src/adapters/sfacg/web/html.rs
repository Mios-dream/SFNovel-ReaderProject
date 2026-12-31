//! SF 网页片段的轻量 HTML 与 JavaScript 字段解析。

/// 在 HTML 片段中查找前导空白限定的 `name=` 属性位置，返回等号后的字节偏移。
///
/// 大小写不敏感匹配属性名，并要求属性名前必须是 ASCII 空白，避免 `data-eid=` 误匹配 `eid=`。
fn find_attribute_value_start(fragment: &str, name: &str) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    let lower_fragment = fragment.to_ascii_lowercase();
    let marker = format!("{}=", name.to_ascii_lowercase());
    let mut search_from = 0;
    while let Some(offset) = lower_fragment[search_from..].find(&marker) {
        let start = search_from + offset;
        let preceded_by_whitespace =
            start > 0 && fragment.as_bytes()[start - 1].is_ascii_whitespace();
        if preceded_by_whitespace {
            return Some(start + marker.len());
        }
        let step = fragment[start..]
            .chars()
            .next()
            .map_or(1, char::len_utf8);
        search_from = start + step;
    }
    None
}

/// 从 HTML 片段读取首个指定属性的非负整数。
///
/// 要求属性名前存在空白边界，同时支持双引号、单引号以及无引号数值属性。
///
/// # 参数
/// - `value`：待搜索的 HTML 片段。
/// - `attribute`：属性名，不带等号。
///
/// # 返回
/// 返回属性值中的前导整数；属性缺失或无有效数字时返回 `None`。
pub(super) fn extract_numeric_attribute(value: &str, attribute: &str) -> Option<i64> {
    let start = find_attribute_value_start(value, attribute)?;
    let tail = value[start..].trim_start();
    let content = tail
        .strip_prefix('"')
        .or_else(|| tail.strip_prefix('\''))
        .unwrap_or(tail);
    let digits = content
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>();
    digits.parse::<i64>().ok()
}

/// 解码正文中出现的常见 HTML 实体。
///
/// 必须最后解码 `&amp;`，否则 `&amp;lt;`、`&amp;nbsp;` 会被双重解码为 `<` 或空格。
pub(super) fn decode_entities(value: &str) -> String {
    value
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// 判断起始标签是否为非自闭合的 `<script>` 或 `<style>`，返回对应闭合标签前缀。
fn skipped_block_close_tag(tag: &str) -> Option<&'static str> {
    let inner = tag.strip_prefix('<')?.strip_suffix('>')?.trim_start();
    if inner.trim_end().ends_with('/') {
        return None;
    }
    for (open, close) in [(b"script" as &[u8], "</script"), (b"style", "</style")] {
        if inner
            .as_bytes()
            .get(..open.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(open))
        {
            let next = inner.as_bytes().get(open.len()).copied();
            if next.is_none() || next.is_some_and(|byte| byte.is_ascii_whitespace()) {
                return Some(close);
            }
        }
    }
    None
}

/// 移除 HTML 标签、`<script>` 与 `<style>` 内容并解码常见实体，将连续空白折叠为单个空格。
pub(super) fn strip_html_text(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(tag_start) = remaining.find('<') {
        text.push_str(&remaining[..tag_start]);
        let after_start = &remaining[tag_start..];
        let Some(tag_end) = after_start.find('>') else {
            remaining = "";
            break;
        };
        let tag = &after_start[..=tag_end];
        let after_tag = &after_start[tag_end + 1..];
        if let Some(close_tag) = skipped_block_close_tag(tag) {
            let lower = after_tag.to_ascii_lowercase();
            if let Some(close_start) = lower.find(close_tag) {
                let tail = &after_tag[close_start + close_tag.len()..];
                remaining = tail.find('>').map_or("", |offset| &tail[offset + 1..]);
            } else {
                remaining = "";
            }
        } else {
            remaining = after_tag;
        }
    }
    text.push_str(remaining);
    decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// 从单个已限定范围的 HTML 标签读取带引号或不带引号的属性。
///
/// 要求属性名前有空白边界，无引号属性值在空白或 `>` 处截断，并剥离自闭合标签的尾部 `/`。
pub(super) fn html_tag_attribute(tag: &str, name: &str) -> Option<String> {
    let position = find_attribute_value_start(tag, name)?;
    let value = tag[position..].trim_start();
    if let Some(quote) = value
        .chars()
        .next()
        .filter(|character| *character == '\'' || *character == '"')
    {
        let end = value[1..].find(quote)? + 1;
        return Some(value[1..end].to_string());
    }
    let end = value
        .find(|character: char| character.is_whitespace() || character == '>')
        .unwrap_or(value.len());
    let mut slice = &value[..end];
    if value.as_bytes().get(end) == Some(&b'>') {
        slice = slice.trim_end_matches('/');
    }
    (!slice.is_empty()).then(|| slice.to_string())
}

/// 判断字节是否属于 JavaScript 标识符字符（字母、数字、`_`、`$`）。
fn is_js_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// 从官方登录信息端点返回的短 JavaScript 响应中提取字段。
///
/// 要求 `field:` 前是非标识符边界（或位于文本开头），避免 `autologin:` 误匹配 `login:`。
pub(super) fn extract_js_field(value: &str, field: &str) -> Option<String> {
    if field.is_empty() {
        return None;
    }
    let marker = format!("{field}:");
    let mut search_from = 0;
    while let Some(offset) = value[search_from..].find(&marker) {
        let marker_start = search_from + offset;
        let valid_boundary =
            marker_start == 0 || !is_js_ident_byte(value.as_bytes()[marker_start - 1]);
        if valid_boundary {
            let rest = value[marker_start + marker.len()..].trim_start();
            if let Some(quote) = rest.chars().next().filter(|c| *c == '\'' || *c == '"') {
                let start = quote.len_utf8();
                let end = rest[start..].find(quote)? + start;
                let trimmed = rest[start..end].trim();
                return (!trimmed.is_empty()).then(|| trimmed.to_string());
            }
            let token = rest
                .split(|character: char| {
                    character == ','
                        || character == '}'
                        || character == ']'
                        || character.is_whitespace()
                })
                .next()
                .unwrap_or("")
                .trim();
            return (!token.is_empty()).then(|| token.to_string());
        }
        let step = value[marker_start..]
            .chars()
            .next()
            .map_or(1, char::len_utf8);
        search_from = marker_start + step;
    }
    None
}
