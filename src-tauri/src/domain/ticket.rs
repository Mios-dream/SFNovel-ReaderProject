//! 月票投递记录模型。

use serde::Serialize;

/// 一条 App 返回的月票投递记录。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TicketLog {
    /// 带媒体前缀的作品名称，例如 `轻小说-标题`。
    pub(crate) novel_name: String,
    /// 本次投递的月票张数。
    pub(crate) num: i64,
    /// 投递时间，上游格式为 `YYYY-MM-DDTHH:MM:SS`。
    pub(crate) log_date: String,
}
