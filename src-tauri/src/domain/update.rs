//! GitHub Release 更新信息。

use serde::Serialize;

/// 更新清单中供界面展示的字段。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateInfo {
    /// 当前运行的应用版本号。
    pub(crate) current_version: String,
    /// 远端最新发布的版本号。
    pub(crate) version: String,
    /// 可选的更新说明；上游为空时不输出该字段。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) notes: Option<String>,
    /// GitHub Release 页面链接。
    pub(crate) release_url: String,
}
