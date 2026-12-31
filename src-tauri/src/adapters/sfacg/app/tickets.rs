//! 月票投递记录接口。

use super::error::AppApiError;
use super::parsing::{json_i64_field, json_text_field};
use super::AppClient;
use crate::domain::ticket::TicketLog;
use serde_json::Value;

impl AppClient {
    /// 读取一页月票投递记录（不写入进程内缓存）；上游按投递时间倒序返回。
    ///
    /// # 参数
    /// - `page`：页码（从 0 开始）。
    /// - `size`：每页条数。
    ///
    /// # 返回
    /// 返回 `(过滤后的有效记录, has_more)`，其中 `has_more` 基于过滤前上游原始数组长度
    /// 是否达到 `size`，防止脏数据被过滤后提前截断分页。
    pub(crate) async fn ticket_logs(
        &self,
        page: i64,
        size: i64,
    ) -> Result<(Vec<TicketLog>, bool), AppApiError> {
        let query = [("page", page.to_string()), ("size", size.to_string())];
        let response = self.get_data_typed("/user/ticketlogs", &query).await?;
        parse_ticket_logs(&response, size)
    }
}

/// 将 `data` 数组转换为投递记录并计算是否仍有下一页；缺少必要字段或张数无效的条目直接跳过。
fn parse_ticket_logs(value: &Value, size: i64) -> Result<(Vec<TicketLog>, bool), AppApiError> {
    let items = value
        .as_array()
        .ok_or_else(|| AppApiError::local("SF 月票记录返回格式无效".to_string()))?;
    let has_more = size > 0 && items.len() >= size as usize;
    let logs = items
        .iter()
        .filter_map(|item| {
            let novel_name = json_text_field(item, &["novelName"])?;
            let log_date = json_text_field(item, &["logDate"])?;
            let num = json_i64_field(item, &["num"]).filter(|num| *num > 0)?;
            Some(TicketLog {
                novel_name,
                num,
                log_date,
            })
        })
        .collect();
    Ok((logs, has_more))
}

#[cfg(test)]
mod tests {
    use super::parse_ticket_logs;
    use serde_json::json;

    #[test]
    fn parses_ticket_logs_and_computes_has_more_from_raw_length() {
        let value = json!([
            { "novelName": "轻小说-作品", "num": 10, "logDate": "2026-11-25T05:18:59" },
            { "novelName": "有声-专辑", "num": 1, "logDate": "2026-10-14T04:05:08" },
            { "novelName": "缺少张数", "logDate": "2026-10-14T04:05:08" },
            { "novelName": "张数为零", "num": 0, "logDate": "2026-10-14T04:05:08" },
            { "num": 5, "logDate": "2026-10-14T04:05:08" }
        ]);

        let (logs, has_more) = parse_ticket_logs(&value, 5).expect("应解析成功");

        assert_eq!(logs.len(), 2);
        assert!(has_more, "原始长度达到 size 时应继续翻页，即使部分条目被过滤");
        assert_eq!(logs[0].novel_name, "轻小说-作品");
        assert_eq!(logs[0].num, 10);
        assert_eq!(logs[0].log_date, "2026-11-25T05:18:59");
        assert_eq!(logs[1].novel_name, "有声-专辑");

        let (_, no_more) = parse_ticket_logs(&value, 6).expect("应解析成功");
        assert!(!no_more);
    }

    #[test]
    fn rejects_non_array_payload() {
        assert!(parse_ticket_logs(&json!({ "items": [] }), 20).is_err());
    }
}
