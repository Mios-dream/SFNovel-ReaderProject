//! 应用设置命令。

use crate::adapters::storage::NativeStorage;
use crate::application::settings::{validate_settings, SettingsService};
use crate::domain::error::AppResult;
use crate::domain::settings::AppSettings;

#[tauri::command]
/// 读取当前应用设置。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 设置文件不存在、损坏或无法读取时返回错误消息。
pub(crate) fn get_settings(app: tauri::AppHandle) -> AppResult<AppSettings> {
    let storage = NativeStorage::new(app);
    SettingsService::new(&storage).settings()
}

#[tauri::command]
/// 校验并保存应用设置。
///
/// 先校验配置范围，再执行 Windows 自启动或 Android 定时签到/刷新率等平台同步，
/// 平台侧成功后才持久化 `settings.json` 并更新下载并发上限，避免平台同步失败导致
/// 配置与系统状态分裂或跳过下次重试。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `settings`：按功能分类的应用设置。
///
/// # 错误
/// 配置越界、平台同步失败或写入失败时返回错误消息。
pub(crate) async fn save_settings(
    app: tauri::AppHandle,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    validate_settings(&settings)?;
    let storage = NativeStorage::new(app.clone());
    let previous = storage.settings().ok();
    let previous_auto_signin = previous
        .as_ref()
        .map(|settings| settings.signin.auto_signin_enabled);
    #[cfg(target_os = "windows")]
    let previous_autostart = previous
        .as_ref()
        .map(|settings| settings.desktop.autostart);
    #[cfg(target_os = "android")]
    let previous_peak_refresh_rate = previous
        .as_ref()
        .map(|settings| settings.display.peak_refresh_rate);

    #[cfg(target_os = "windows")]
    if previous_autostart != Some(settings.desktop.autostart) {
        crate::adapters::platform::set_autostart(settings.desktop.autostart)?;
    }
    #[cfg(target_os = "android")]
    if previous_auto_signin != Some(settings.signin.auto_signin_enabled) {
        crate::adapters::platform::android::configure_auto_signin(
            &app,
            settings.signin.auto_signin_enabled,
        )
        .await?;
    }
    // 刷新率由窗口决定，改完立刻生效，不需要重启。
    #[cfg(target_os = "android")]
    if previous_peak_refresh_rate != Some(settings.display.peak_refresh_rate) {
        crate::adapters::platform::android::configure_peak_refresh_rate(
            &app,
            settings.display.peak_refresh_rate,
        )
        .await?;
    }

    let saved = SettingsService::new(&storage).save_settings(settings)?;
    crate::adapters::downloads::configure_concurrency(saved.download.max_concurrent_downloads);
    // 打开开关时立刻试签一次，失败也由后台循环按周期重试，不阻塞设置保存。
    #[cfg(not(target_os = "android"))]
    if previous_auto_signin != Some(true) && saved.signin.auto_signin_enabled {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            crate::adapters::auto_signin::check_now(&app).await;
        });
    }
    Ok(saved)
}
