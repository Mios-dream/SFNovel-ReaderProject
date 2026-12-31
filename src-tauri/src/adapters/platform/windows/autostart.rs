//! 开机启动项（当前用户注册表 Run 键）。

use crate::domain::error::{AppError, AppResult};
use std::os::windows::ffi::OsStrExt;

/// 当前用户登录后自动启动应用的注册表位置。
const AUTOSTART_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// 开机启动项名称。
const AUTOSTART_VALUE: &str = "SF Novel Flow";

/// 将 Rust 字符串编码为以 NUL 结尾的 UTF-16 宽字符串。
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 设置或移除当前用户的开机启动项。
///
/// 可执行文件路径直接通过 `OsStrExt::encode_wide()` 编码，完整保留非 UTF-8 的 Windows 路径。
///
/// # 参数
/// - `enabled`：为 `true` 时写入注册表启动项，为 `false` 时移除。
///
/// # 错误
/// 无法获取可执行文件路径、路径长度超限或注册表更新失败时返回存储类错误。
pub(crate) fn set_autostart(enabled: bool) -> AppResult<()> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
    };

    let key = wide(AUTOSTART_KEY);
    let name = wide(AUTOSTART_VALUE);
    let status = if enabled {
        let executable = std::env::current_exe()
            .map_err(|error| AppError::storage(format!("无法读取应用启动路径：{error}")))?;
        let mut command = Vec::new();
        command.push(u16::from(b'"'));
        command.extend(executable.as_os_str().encode_wide());
        command.push(u16::from(b'"'));
        command.push(0);
        let byte_len = u32::try_from(command.len() * std::mem::size_of::<u16>())
            .map_err(|_| AppError::storage("应用启动路径过长，无法写入注册表"))?;
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                byte_len,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    };
    if status != ERROR_SUCCESS && !(status == ERROR_FILE_NOT_FOUND && !enabled) {
        return Err(AppError::storage(format!(
            "无法更新开机启动设置（错误码 {status}）"
        )));
    }
    Ok(())
}
