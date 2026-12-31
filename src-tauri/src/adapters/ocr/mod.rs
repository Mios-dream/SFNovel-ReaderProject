//! 本地图片文字识别适配。

#[cfg(not(target_os = "android"))]
mod worker;

use crate::domain::error::{AppError, AppResult};
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "android"))]
pub(crate) use worker::DesktopOcrState;

/// 停止桌面端常驻 OCR 子进程；Android 端无常驻进程，直接为空操作。
///
/// 供应用退出回调调用，避免 `app.exit(0)` 跳过托管状态 `Drop` 导致遗留子进程。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
pub(crate) fn shutdown_worker(app: &tauri::AppHandle) {
    #[cfg(not(target_os = "android"))]
    worker::shutdown(app);
    #[cfg(target_os = "android")]
    let _ = app;
}

/// 对已持久化的来源图片执行文字识别。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `source`：本地图片路径。
/// - `segments_dir`：可选的 OCR 分片输出目录。
///
/// # 错误
/// 平台插件或桌面 OCR worker 启动、通信、识别失败时返回错误。
pub(crate) async fn recognize_image(
    app: &tauri::AppHandle,
    source: PathBuf,
    segments_dir: Option<PathBuf>,
) -> AppResult<String> {
    #[cfg(target_os = "android")]
    {
        let text =
            crate::adapters::platform::android::recognize_image(app, source, segments_dir).await?;
        Ok(format_ocr_novel_text(&text))
    }
    #[cfg(not(target_os = "android"))]
    {
        worker::recognize(app, source, segments_dir).await
    }
}

/// 将逐行 OCR 结果整理为按句号分段的小说正文。
///
/// # 参数
/// - `text`：原始逐行识别文本。
pub(crate) fn format_ocr_novel_text(text: &str) -> String {
    text.split(['\r', '\n'])
        .map(str::trim)
        .collect::<String>()
        .replace('。', "。\n")
        .trim_end()
        .to_string()
}

/// 将书籍内路径转换为 Markdown 使用的相对路径。
///
/// # 参数
/// - `path`：目标文件绝对路径。
/// - `directory`：书籍根目录。
///
/// # 错误
/// `path` 不位于 `directory` 内部时返回内部错误。
pub(crate) fn relative_book_path(path: &Path, directory: &Path) -> AppResult<String> {
    path.strip_prefix(directory)
        .map_err(|_| AppError::internal("路径不属于当前书籍目录"))
        .map(|value| value.to_string_lossy().replace('\\', "/"))
}
