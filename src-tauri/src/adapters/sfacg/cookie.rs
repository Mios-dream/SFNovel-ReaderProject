//! Cookie 请求头的最小化校验与过滤处理。

/// 判断 Cookie 键或值是否仅包含可见 ASCII 且不含分隔符与控制字符。
///
/// 拒绝空串、空白、`\r`、`\n`、`;` 以及非 ASCII 字符，防止 HTTP 请求头注入。
fn is_valid_cookie_part(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b';')
}

/// 从 Cookie 请求头中保留白名单内且格式合法的键值对。
///
/// 会去除键与值两侧空白，丢弃空值以及含控制字符、空白或非可见 ASCII 的条目；
/// 同名键出现多次时保留最后一次合法取值，避免旧值覆盖新会话。
///
/// # 参数
/// - `cookie`：原始 `Cookie` 请求头字符串。
/// - `allowed_names`：允许透传的 Cookie 名称白名单。
///
/// # 返回
/// 至少保留一个有效键值对时返回重新拼接后的请求头值，否则返回 `None`。
pub(crate) fn filter_cookie_header(cookie: &str, allowed_names: &[&str]) -> Option<String> {
    let mut entries: Vec<(&str, &str)> = Vec::new();
    for part in cookie.split(';') {
        let Some((raw_name, raw_value)) = part.split_once('=') else {
            continue;
        };
        let name = raw_name.trim();
        let value = raw_value.trim();
        if !allowed_names.contains(&name)
            || !is_valid_cookie_part(name)
            || !is_valid_cookie_part(value)
        {
            continue;
        }
        if let Some((_, existing)) = entries
            .iter_mut()
            .find(|(existing_name, _)| *existing_name == name)
        {
            *existing = value;
        } else {
            entries.push((name, value));
        }
    }
    (!entries.is_empty()).then(|| {
        entries
            .into_iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ")
    })
}

/// 判断 Cookie 请求头中是否包含指定名称且取值非空、合法的会话键。
///
/// # 参数
/// - `cookie`：待检查的 `Cookie` 请求头字符串。
/// - `name`：要精确匹配的 Cookie 名称。
///
/// # 返回
/// 存在精确同名且取值合法的条目时返回 `true`。
pub(crate) fn has_cookie_name(cookie: &str, name: &str) -> bool {
    cookie.split(';').any(|part| {
        part.split_once('=').is_some_and(|(candidate, value)| {
            candidate.trim() == name && is_valid_cookie_part(value.trim())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{filter_cookie_header, has_cookie_name};

    #[test]
    fn only_allowed_cookie_names_are_forwarded() {
        let filtered = filter_cookie_header(
            "SFSession=abc; analytics=1; AuthKey=def; empty=",
            &["SFSession", "AuthKey"],
        );

        assert_eq!(filtered.as_deref(), Some("SFSession=abc; AuthKey=def"));
        assert_eq!(filter_cookie_header("analytics=1", &["SFSession"]), None);
    }

    #[test]
    fn trims_and_deduplicates_keeping_last_value() {
        let filtered = filter_cookie_header(
            " session_APP = old ; .SFCommunity = v1 ; session_APP = new== ",
            &[".SFCommunity", "session_APP"],
        );

        assert_eq!(
            filtered.as_deref(),
            Some("session_APP=new==; .SFCommunity=v1")
        );
    }

    #[test]
    fn rejects_empty_control_whitespace_and_non_ascii_values() {
        assert_eq!(
            filter_cookie_header("session_APP=; .SFCommunity=   ", &[".SFCommunity", "session_APP"]),
            None
        );
        assert_eq!(
            filter_cookie_header("session_APP=abc\r\nX-Inject: 1", &["session_APP"]),
            None
        );
        assert_eq!(
            filter_cookie_header("session_APP=abc\ndef", &["session_APP"]),
            None
        );
        assert_eq!(
            filter_cookie_header("session_APP=abc def", &["session_APP"]),
            None
        );
        assert_eq!(
            filter_cookie_header("session_APP=中文", &["session_APP"]),
            None
        );
    }

    #[test]
    fn cookie_name_matching_is_exact_and_requires_non_empty_valid_value() {
        assert!(has_cookie_name("SFSession=abc; other=1", "SFSession"));
        assert!(has_cookie_name(" SFSession = abc ", "SFSession"));
        assert!(!has_cookie_name("SFSession=abc; other=1", "Session"));
        assert!(!has_cookie_name("SFSession=; other=1", "SFSession"));
        assert!(!has_cookie_name("SFSession=   ; other=1", "SFSession"));
        assert!(!has_cookie_name("SFSession=bad\r\nval", "SFSession"));
    }
}
