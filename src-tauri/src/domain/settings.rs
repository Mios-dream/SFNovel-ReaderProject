//! 持久化用户设置与字典结果。

use serde::{Deserialize, Serialize};

/// 判断字符是否属于正文恢复字典允许的汉字区间。
///
/// 覆盖扩展 A 区、基本区与兼容区；恢复字典的键和值都只允许这些字符。
pub(crate) fn is_han_character(character: char) -> bool {
    matches!(
        character,
        '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
    )
}

/// 应用设置根结构，按功能分类持久化。
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppSettings {
    /// 下载请求与过程文件选项。
    #[serde(default)]
    pub(crate) download: DownloadSettings,
    /// 本地书库存储选项。
    #[serde(default)]
    pub(crate) storage: StorageSettings,
    /// 桌面端窗口行为。
    #[serde(default)]
    pub(crate) desktop: DesktopSettings,
    /// 签到自动化选项。
    #[serde(default)]
    pub(crate) signin: SigninSettings,
    /// 应用更新选项。
    #[serde(default)]
    pub(crate) updates: UpdateSettings,
    /// 显示与动画选项。
    #[serde(default)]
    pub(crate) display: DisplaySettings,
}

/// 下载请求限流与过程文件选项。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadSettings {
    /// 相邻网络请求之间的最小间隔，单位毫秒。
    #[serde(default = "default_request_interval_ms")]
    pub(crate) request_interval_ms: u64,
    /// 同时运行的下载任务上限。
    #[serde(default = "default_max_concurrent_downloads")]
    pub(crate) max_concurrent_downloads: u8,
    /// 是否对下载的图片执行 OCR 恢复并保存过程文件。
    #[serde(default)]
    pub(crate) ocr_process_files_enabled: bool,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            request_interval_ms: default_request_interval_ms(),
            max_concurrent_downloads: default_max_concurrent_downloads(),
            ocr_process_files_enabled: false,
        }
    }
}

/// 返回下载请求默认最小间隔（毫秒）。
fn default_request_interval_ms() -> u64 {
    500
}

/// 返回默认最大并发下载任务数。
fn default_max_concurrent_downloads() -> u8 {
    1
}

/// 本地书库存储选项。
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StorageSettings {
    /// 是否把书库写入外部存储目录。
    #[serde(default)]
    pub(crate) use_external_storage: bool,
}

/// 桌面端窗口行为。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DesktopSettings {
    /// 关闭主窗口时是否保留托盘后台运行。
    #[serde(default = "default_close_to_tray")]
    pub(crate) close_to_tray: bool,
    /// 是否在登录系统后自动启动应用。
    #[serde(default)]
    pub(crate) autostart: bool,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            autostart: false,
        }
    }
}

/// 保持托盘后台运行是关闭窗口的默认行为。
fn default_close_to_tray() -> bool {
    true
}

/// 签到自动化选项。
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SigninSettings {
    /// 是否在后台自动完成每日签到。
    #[serde(default)]
    pub(crate) auto_signin_enabled: bool,
}

/// 应用更新选项。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateSettings {
    /// 是否在启动后自动检查新版本。
    #[serde(default = "default_auto_check")]
    pub(crate) auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self { auto_check: true }
    }
}

fn default_auto_check() -> bool {
    true
}

/// 显示与动画选项。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DisplaySettings {
    /// 是否让窗口跟随屏幕的最高刷新率。
    ///
    /// 默认开启：Android 给普通窗口的默认节奏是 60Hz，在高刷屏上每个画面要显示
    /// 两次，滚动与转场因此在视觉上被拖慢；关闭后固定 60Hz，换回一点续航。
    #[serde(default = "default_peak_refresh_rate")]
    pub(crate) peak_refresh_rate: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            peak_refresh_rate: default_peak_refresh_rate(),
        }
    }
}

fn default_peak_refresh_rate() -> bool {
    true
}

/// 读取或更新正文恢复字典后返回的结果。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ContentDictionaryResult {
    /// 当前字典条目总数。
    pub(crate) size: usize,
    /// 本次更新新增的条目数；读取操作不返回该字段。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) added: Option<usize>,
}
