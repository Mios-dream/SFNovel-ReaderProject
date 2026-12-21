//! 月票纪念册的数据读取用例。

use crate::application::ports::RemoteGateway;
use crate::domain::error::{AppError, AppResult};
use crate::domain::ticket::TicketLog;

/// 每页请求条数；上游拒绝超过 50 条的分页请求，返回不足一页即视为末页。
const PAGE_SIZE: i64 = 50;
/// 防止上游异常分页无限循环的最大页数。
const MAX_PAGES: i64 = 100;

/// 汇总当前账号全部月票投递记录。
pub(crate) struct TicketService<'a, R: RemoteGateway> {
    /// 远程 SF 月票接口。
    remote: &'a R,
}

impl<'a, R: RemoteGateway> TicketService<'a, R> {
    /// 创建月票纪念册服务。
    pub(crate) fn new(remote: &'a R) -> Self {
        Self { remote }
    }

    /// 拉取全部月票投递记录；上游按时间倒序返回。
    pub(crate) async fn logs(&self) -> AppResult<Vec<TicketLog>> {
        let mut logs = Vec::new();
        for page in 0..MAX_PAGES {
            let items = self.remote.ticket_logs(page, PAGE_SIZE).await?;
            let count = items.len();
            logs.extend(items);
            if count < PAGE_SIZE as usize {
                return Ok(logs);
            }
        }
        Err(AppError::upstream("月票记录分页数量异常"))
    }
}
