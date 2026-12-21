//! 月票投递记录接口。

use super::error::AppApiError;
use super::parsing::{json_i64_field, json_text_field};
use super::AppClient;
use crate::domain::ticket::TicketLog;
use serde_json::Value;

impl AppClient {
    /// 读取一页月票投递记录；上游按投递时间倒序返回。
    pub(crate) async fn ticket_logs(
        &self,
        page: i64,
        size: i64,
    ) -> Result<Vec<TicketLog>, AppApiError> {
        let query = [("page", page.to_string()), ("size", size.to_string())];
        let response = self.get_data_uncached("/user/ticketlogs", &query).await?;
        parse_ticket_logs(&response)
    }
}

/// 将 `data` 数组转换为投递记录；缺少必要字段或张数无效的条目直接跳过。
fn parse_ticket_logs(value: &Value) -> Result<Vec<TicketLog>, AppApiError> {
    let items = value
        .as_array()
        .ok_or_else(|| AppApiError::local("SF 月票记录返回格式无效".to_string()))?;
    Ok(items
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
        .collect())
}

#[cfg(test)]
mod tests {
    use super::parse_ticket_logs;
    use serde_json::json;

    #[test]
    fn parses_ticket_logs_and_skips_invalid_entries() {
        let value = json!([
            { "novelName": "轻小说-作品", "num": 10, "logDate": "2026-11-25T05:18:59" },
            { "novelName": "有声-专辑", "num": 1, "logDate": "2026-10-14T04:05:08" },
            { "novelName": "缺少张数", "logDate": "2026-10-14T04:05:08" },
            { "novelName": "张数为零", "num": 0, "logDate": "2026-10-14T04:05:08" },
            { "num": 5, "logDate": "2026-10-14T04:05:08" }
        ]);

        let logs = parse_ticket_logs(&value).expect("应解析成功");

        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].novel_name, "轻小说-作品");
        assert_eq!(logs[0].num, 10);
        assert_eq!(logs[0].log_date, "2026-11-25T05:18:59");
        assert_eq!(logs[1].novel_name, "有声-专辑");
    }

    #[test]
    fn rejects_non_array_payload() {
        assert!(parse_ticket_logs(&json!({ "items": [] })).is_err());
    }
}
