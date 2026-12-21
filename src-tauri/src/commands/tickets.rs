//! 月票纪念册记录读取与纪念票保存命令。

use crate::application::tickets::TicketService;
use crate::domain::error::{AppError, AppResult};
use crate::domain::ticket::TicketLog;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::path::Path;

#[tauri::command]
/// 读取当前账号的全部月票投递记录。
pub(crate) async fn get_ticket_logs(app: tauri::AppHandle) -> AppResult<Vec<TicketLog>> {
    let remote = super::remote(&app).await?;
    TicketService::new(&remote).logs().await
}

#[tauri::command]
/// 将 PNG 图片字节写入桌面端系统保存对话框选定的路径。
pub(crate) fn write_ticket_image(path: String, data: String) -> AppResult<()> {
    let bytes = STANDARD
        .decode(data.as_bytes())
        .map_err(|error| AppError::invalid_input(format!("纪念票图片数据无效：{error}")))?;
    let target = Path::new(&path);
    if !target
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        return Err(AppError::invalid_input("纪念票只能保存为 PNG 图片"));
    }
    crate::adapters::storage::replace_file(target, &bytes, "纪念票图片")
}

#[tauri::command]
/// 将纪念票保存到 Android 系统相册。
pub(crate) async fn save_ticket_to_gallery(
    app: tauri::AppHandle,
    file_name: String,
    data: String,
) -> AppResult<()> {
    #[cfg(target_os = "android")]
    {
        crate::adapters::platform::android::save_image_to_gallery(&app, &file_name, &data).await
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, file_name, data);
        Err(AppError::invalid_input("当前平台不支持直接保存到相册"))
    }
}
