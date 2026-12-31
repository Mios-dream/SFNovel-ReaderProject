//! SFACG 协议适配器。

pub(crate) mod app;
pub(crate) mod cookie;
pub(crate) mod device;
pub(crate) mod http;
pub(crate) mod source;
pub(crate) mod web;

/// 判断字符串是否可作为安全的 SF 漫画目录标识。
///
/// # 参数
/// - `value`：待校验的漫画目录标识（如接口返回的 `folderName`）。
///
/// # 返回
/// 仅当长度在 1 至 100 个字节且全部为 ASCII 字母或数字时返回 `true`，
/// 防止路径分隔符或异常字符进入下游路径和 URL。
pub(crate) fn is_comic_folder(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}
