//! 操作系统会话、登录窗口与原生插件适配。

use crate::application::ports::AuthGateway;
use crate::domain::auth::{AuthSession, AuthSync};
use crate::domain::error::AppResult;
use async_trait::async_trait;
#[cfg(target_os = "android")]
pub(crate) mod android;
#[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
mod desktop;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "android")]
pub(crate) use android::{android_auth_plugin, android_ocr_plugin};

/// 后台运行相关权限的当前状态。
///
/// 只有 Android 有这类管控；桌面端各字段恒为 `true`，前端也只在 Android 上展示。
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackgroundPermissions {
    /// 是否已授予通知权限。
    pub(crate) notifications: bool,
    /// 是否已加入电池优化白名单。
    pub(crate) battery_optimizations: bool,
}

#[cfg(target_os = "windows")]
pub(crate) use windows::{restore_app_session, restore_web_session, set_autostart};

/// 初始化当前进程的设备身份。
#[cfg(target_os = "windows")]
pub(crate) fn initialize_device_identity(app: &tauri::AppHandle) -> AppResult<()> {
    windows::initialize_device_identity(app)
}

/// Android 插件只有异步接口，因此在启动阶段单独等待初始化完成。
#[cfg(target_os = "android")]
pub(crate) async fn initialize_device_identity(app: &tauri::AppHandle) -> AppResult<()> {
    android::initialize_device_identity(app).await
}

/// 其他桌面平台生成临时设备身份，并保存设备登记结果。
#[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
pub(crate) use desktop::initialize_device_identity;

/// 平台会话适配器。
pub(crate) struct NativeAuthGateway {
    /// 平台会话存储与登录 UI 所需的应用句柄。
    app: tauri::AppHandle,
}

impl NativeAuthGateway {
    /// 创建平台认证网关。
    ///
    /// # 参数
    /// - `app`：Tauri 应用句柄。
    pub(crate) fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }
}

#[async_trait]
impl AuthGateway for NativeAuthGateway {
    /// 从平台持久化层同步会话。
    ///
    /// Android 返回平台侧实时会话（已登出时为 `Synced(None)`）；其余平台不支持按需同步，
    /// 返回 `AuthSync::Unsupported`。
    async fn synchronize(&self) -> AppResult<AuthSync> {
        #[cfg(target_os = "android")]
        {
            return Ok(AuthSync::Synced(
                android::synchronize_session(&self.app).await?,
            ));
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(AuthSync::Unsupported)
        }
    }

    /// 将 App Cookie 保存到当前平台的安全存储。
    async fn persist_app_session(&self, cookie: &str, user_name: &str) -> AppResult<()> {
        #[cfg(target_os = "windows")]
        {
            windows::persist_app_session(&self.app, cookie, user_name)?;
        }
        #[cfg(target_os = "android")]
        {
            let _ = user_name;
            android::persist_app_session(&self.app, cookie).await?;
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
        let _ = (cookie, user_name);
        Ok(())
    }

    /// 将 Web Cookie 保存到当前平台的安全存储。
    async fn persist_web_session(&self, cookie: &str) -> AppResult<()> {
        #[cfg(target_os = "windows")]
        windows::persist_web_session(&self.app, cookie)?;
        #[cfg(target_os = "android")]
        android::persist_web_session(&self.app, cookie).await?;
        #[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
        let _ = cookie;
        Ok(())
    }

    /// 打开当前平台的官方登录流程并返回 Web 会话；用户取消时返回 `Ok(None)`。
    async fn start_official_login(&self) -> AppResult<Option<AuthSession>> {
        #[cfg(target_os = "windows")]
        {
            return windows::start_official_login(&self.app).await;
        }
        #[cfg(target_os = "android")]
        {
            if !android::start_official_login(&self.app).await? {
                return Ok(None);
            }
            return android::synchronize_session(&self.app).await;
        }
        #[cfg(all(not(target_os = "android"), not(target_os = "windows")))]
        Err(crate::domain::error::AppError::internal(
            "官方网页登录目前仅支持 Windows 和 Android",
        ))
    }

    /// 清除所有平台会话。
    async fn clear_all(&self) -> AppResult<()> {
        #[cfg(target_os = "android")]
        android::clear_session(&self.app).await?;
        #[cfg(target_os = "windows")]
        {
            windows::clear_app_session(&self.app)?;
            windows::clear_web_session(&self.app)?;
        }
        Ok(())
    }

    /// 仅清除 App 会话。
    async fn clear_app(&self) -> AppResult<()> {
        #[cfg(target_os = "android")]
        android::clear_app_session(&self.app).await?;
        #[cfg(target_os = "windows")]
        windows::clear_app_session(&self.app)?;
        Ok(())
    }

    /// 仅清除 Web 会话。
    async fn clear_web(&self) -> AppResult<()> {
        #[cfg(target_os = "android")]
        android::clear_web_session(&self.app).await?;
        #[cfg(target_os = "windows")]
        windows::clear_web_session(&self.app)?;
        Ok(())
    }
}
