//! 非敏感运行时诊断命令。

#[tauri::command]
/// 返回应用包版本。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
pub(crate) fn app_runtime_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}
