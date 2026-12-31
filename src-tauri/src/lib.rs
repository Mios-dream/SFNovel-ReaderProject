//! 原生应用装配入口。
//!
//! 本模块只负责运行时、共享状态、平台插件、媒体协议和 IPC 命令的注册；
//! 业务规则位于 `application`，外部系统访问位于 `adapters`。

#[macro_use]
mod logging;
mod adapters;
mod application;
mod commands;
mod domain;

use adapters::downloads::{DownloadState, NativeDownloadGateway};
use adapters::media::OnlineMediaState;
use adapters::platform::initialize_device_identity;
use application::ports::DownloadGateway;
use application::state::AuthSessionState;
#[cfg(not(target_os = "android"))]
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager,
};

#[cfg(target_os = "android")]
use adapters::platform::{android_auth_plugin, android_ocr_plugin};

#[cfg(target_os = "windows")]
use adapters::platform::{restore_app_session, restore_web_session};

#[cfg(not(target_os = "android"))]
/// 显示并聚焦主窗口。
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(not(target_os = "android"))]
/// 创建桌面系统托盘及菜单。
fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("SF Novel Flow")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// 构建并运行 Tauri 应用。
///
/// 该函数注册共享状态、平台插件、媒体协议和 IPC 命令，并在启动时恢复
/// 设备身份、下载任务及桌面端会话。函数返回时应用已经退出或启动失败。
///
/// # Panics
/// Tauri 上下文创建失败或事件循环无法启动时会 panic。
pub fn run() {
    logging::init_from_env();
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default()
        .manage(AuthSessionState::default())
        .manage(DownloadState::default())
        .manage(OnlineMediaState::default())
        .setup(|app| {
            let handle = app.handle().clone();
            #[cfg(target_os = "android")]
            tauri::async_runtime::block_on(initialize_device_identity(&handle))?;
            #[cfg(not(target_os = "android"))]
            initialize_device_identity(&handle)?;
            #[cfg(not(target_os = "android"))]
            setup_tray(&handle)?;

            match adapters::storage::paths::app_data_directory(&handle) {
                Ok(directory) => {
                    application::state::install_profile_cache_path(
                        directory.join("profile-cache.json"),
                    );
                }
                Err(error) => {
                    log_warn!("[startup] 无法解析应用数据目录，跳过账户资料缓存：{error}");
                }
            }

            let storage = adapters::storage::NativeStorage::new(handle.clone());
            storage.purge_expired_catalogs();
            let settings = match storage.settings() {
                Ok(settings) => settings,
                Err(error) => {
                    log_warn!("[startup] 读取应用设置失败，使用默认设置：{error}");
                    domain::settings::AppSettings::default()
                }
            };
            adapters::downloads::configure_concurrency(settings.download.max_concurrent_downloads);
            #[cfg(target_os = "windows")]
            if let Err(error) = adapters::platform::set_autostart(settings.desktop.autostart) {
                log_warn!("[startup] 同步开机自启动状态失败：{error}");
            }
            #[cfg(target_os = "android")]
            {
                // 启动时把真实开关推给 Java 侧，修复升级、清数据或强制停止后丢失的定时任务。
                let handle = handle.clone();
                let enabled = settings.signin.auto_signin_enabled;
                tauri::async_runtime::spawn(async move {
                    if let Err(error) =
                        adapters::platform::android::configure_auto_signin(&handle, enabled).await
                    {
                        log_warn!("[startup] 同步 Android 自动签到配置失败：{error}");
                    }
                });
            }

            if let Err(error) = NativeDownloadGateway::new(handle.clone()).restore() {
                log_warn!("[startup] 恢复下载队列快照失败：{error}");
            }

            #[cfg(target_os = "windows")]
            match restore_app_session(&handle) {
                Ok(Some(session)) => {
                    if let Err(error) = app.state::<AuthSessionState>().replace(Some(session)) {
                        log_warn!("[startup] 写入恢复的 App 会话失败：{error}");
                    }
                }
                Ok(None) => {}
                Err(error) => log_warn!("[startup] 恢复 App 会话失败：{error}"),
            }
            #[cfg(target_os = "windows")]
            match restore_web_session(&handle) {
                Ok(Some(web_session)) => {
                    if let Err(error) = app.state::<AuthSessionState>().merge_web(web_session) {
                        log_warn!("[startup] 写入恢复的 Web 会话失败：{error}");
                    }
                }
                Ok(None) => {}
                Err(error) => log_warn!("[startup] 恢复 Web 会话失败：{error}"),
            }
            #[cfg(not(target_os = "android"))]
            adapters::auto_signin::spawn(handle.clone());
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_opener::Builder::default()
                .open_js_links_on_click(false)
                .build(),
        )
        .register_asynchronous_uri_scheme_protocol(
            adapters::media::ONLINE_MEDIA_SCHEME,
            adapters::media::handle_online_media_request,
        );

    #[cfg(not(target_os = "android"))]
    {
        builder = builder.manage(adapters::ocr::DesktopOcrState::default());
        builder = builder.on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let close_to_tray = adapters::storage::NativeStorage::new(app.clone())
                    .settings()
                    .map(|settings| settings.desktop.close_to_tray)
                    .unwrap_or(true);
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        });
    }
    #[cfg(target_os = "android")]
    {
        builder = builder.plugin(android_auth_plugin());
        builder = builder.plugin(android_ocr_plugin());
    }

    builder
        .invoke_handler(tauri::generate_handler![
            commands::diagnostics::app_runtime_version,
            commands::library::list_local_library,
            commands::library::open_download_directory,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::library::get_content_dictionary,
            commands::library::update_content_dictionary,
            commands::catalog::search_novels,
            commands::catalog::get_discover_feed,
            commands::catalog::get_book_comments,
            commands::catalog::get_comment_replies,
            commands::catalog::get_novel_details,
            commands::catalog::get_audio_details,
            commands::catalog::get_chapter_volumes,
            commands::catalog::get_audio_chapters,
            commands::catalog::get_comic_chapters,
            commands::catalog::get_comic_details,
            commands::catalog::get_bookshelf,
            commands::catalog::add_remote_favorite,
            commands::catalog::remove_remote_favorite,
            commands::catalog::order_chapters,
            commands::reading::load_online_text_chapter,
            commands::reading::load_online_comic_chapter,
            commands::reading::load_online_audio_track,
            commands::library::get_local_book,
            commands::library::get_local_chapter,
            commands::library::get_local_comic_chapter,
            commands::library::delete_local_book,
            commands::library::ensure_external_storage_access,
            commands::library::export_local_book,
            commands::downloads::create_text_download,
            commands::downloads::create_audio_download,
            commands::downloads::create_comic_download,
            commands::downloads::list_download_jobs,
            commands::downloads::pause_download_job,
            commands::downloads::resume_download_job,
            commands::downloads::delete_download_job,
            commands::auth::auth_status,
            commands::auth::login_with_password,
            commands::auth::login_with_cookie,
            commands::auth::consume_delivered_login,
            commands::auth::get_login_credentials,
            commands::auth::copy_to_clipboard,
            commands::auth::start_official_login,
            commands::auth::logout,
            commands::auth::logout_app_session,
            commands::auth::logout_web_session,
            commands::auth::get_account_profile,
            commands::signin::get_signin_overview,
            commands::signin::submit_signin,
            commands::signin::claim_signin_reward,
            commands::signin::signin_notice,
            commands::tickets::get_ticket_logs,
            commands::tickets::write_ticket_image,
            commands::tickets::save_ticket_to_gallery,
            commands::platform::open_app_settings,
            commands::platform::read_background_permissions,
            commands::platform::request_notification_permission,
            commands::platform::request_ignore_battery_optimizations,
            commands::updates::check_update
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                crate::adapters::ocr::shutdown_worker(app);
            }
        });
}
