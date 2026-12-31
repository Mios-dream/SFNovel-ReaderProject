//! App API JSON 字段提取工具。
//!
//! 所有提取函数均按候选键顺序先查根对象再查 `expand` 子对象，并对每个候选值
//! 尝试解析：遇到 `null`、空串或类型不匹配时不会短路，确保回退字段能够生效。

use serde_json::Value;

/// 从有声章节对象读取正数编号。
///
/// 依次兼容专辑章节、来源章节、音频和通用编号字段。
///
/// # 参数
/// - `value`：待解析的 JSON 对象。
///
/// # 返回
/// 找到正整数编号时返回该编号。
pub(super) fn audio_chapter_id(value: &Value) -> Option<i64> {
    json_i64_field(
        value,
        &["albumChapId", "chapterId", "audioId", "chapId", "id"],
    )
    .filter(|id| *id > 0)
}

/// 按候选字段名读取整数，兼容数字和数字字符串。
///
/// 先按顺序尝试根对象中的候选键，再尝试 `expand` 子对象；遇到 `null` 或非数字值时
/// 会继续尝试后续候选键。
///
/// # 参数
/// - `value`：待解析的 JSON 对象。
/// - `keys`：按优先级排列的字段名。
///
/// # 返回
/// 返回首个可转换且有符号表示安全的 `i64`。
pub(super) fn json_i64_field(value: &Value, keys: &[&str]) -> Option<i64> {
    find_parsed_field(value, keys, |candidate| {
        candidate
            .as_i64()
            .or_else(|| {
                candidate
                    .as_u64()
                    .and_then(|number| i64::try_from(number).ok())
            })
            .or_else(|| {
                candidate
                    .as_str()
                    .and_then(|text| text.trim().parse::<i64>().ok())
            })
    })
}

/// 按候选字段名读取布尔值，兼容布尔、整数和大小写无关的 `"true"`/`"false"`/`"1"`/`"0"`。
///
/// 无法识别的字符串或 `null` 视为解析失败（`None`），继续尝试后续候选键与 `expand`。
///
/// # 参数
/// - `value`：待解析的 JSON 对象。
/// - `keys`：按优先级排列的字段名。
///
/// # 返回
/// 返回首个可识别的布尔值。
pub(super) fn json_bool_field(value: &Value, keys: &[&str]) -> Option<bool> {
    find_parsed_field(value, keys, |candidate| {
        candidate
            .as_bool()
            .or_else(|| candidate.as_i64().map(|number| number != 0))
            .or_else(|| {
                let text = candidate.as_str()?.trim();
                if text.eq_ignore_ascii_case("true") || text == "1" {
                    Some(true)
                } else if text.eq_ignore_ascii_case("false") || text == "0" {
                    Some(false)
                } else {
                    None
                }
            })
    })
}

/// 按候选字段名读取非空文本并去除首尾空白。
///
/// 根对象中的 `null` 或纯空白字符串不会短路，会继续尝试后续候选键与 `expand`。
///
/// # 参数
/// - `value`：待解析的 JSON 对象。
/// - `keys`：按优先级排列的字段名。
///
/// # 返回
/// 返回首个非空文本字段。
pub(super) fn json_text_field(value: &Value, keys: &[&str]) -> Option<String> {
    find_parsed_field(value, keys, |candidate| {
        candidate
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(ToString::to_string)
    })
}

/// 按候选键顺序依次在根对象与 `expand` 子对象中执行解析，返回首个成功结果。
fn find_parsed_field<T>(
    value: &Value,
    keys: &[&str],
    mut parse: impl FnMut(&Value) -> Option<T>,
) -> Option<T> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(&mut parse))
        .or_else(|| {
            let expand = value.get("expand")?;
            keys.iter()
                .find_map(|key| expand.get(*key).and_then(&mut parse))
        })
}

/// 解析标签数组，兼容字符串标签和带 `tagName` 的对象标签。
///
/// # 参数
/// - `value`：可选的标签数组 JSON。
///
/// # 返回
/// 数组存在时返回最多 8 个去空白后的非空标签；字段不存在时返回 `None`。
pub(super) fn parse_tags(value: Option<&Value>) -> Option<Vec<String>> {
    value.and_then(Value::as_array).map(|values| {
        values
            .iter()
            .filter_map(|tag| {
                tag.as_str()
                    .or_else(|| tag.get("tagName").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(ToString::to_string)
            })
            .take(8)
            .collect()
    })
}
