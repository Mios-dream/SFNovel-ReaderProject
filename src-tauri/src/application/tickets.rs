//! 月票纪念册的数据读取用例。

use crate::application::ports::RemoteGateway;
use crate::domain::error::{AppError, AppResult};
use crate::domain::ticket::TicketLog;

/// 每页请求条数；上游拒绝超过 50 条的分页请求。
const PAGE_SIZE: i64 = 50;
/// 防止上游异常分页无限循环的最大页号上限（允许第 100 页作为空尾页正常收口）。
const MAX_PAGES: i64 = 100;

/// 汇总当前账号全部月票投递记录。
pub(crate) struct TicketService<'a, R: RemoteGateway> {
    /// 远程 SF 月票接口。
    remote: &'a R,
}

impl<'a, R: RemoteGateway> TicketService<'a, R> {
    /// 创建月票纪念册服务。
    ///
    /// # 参数
    /// - `remote`：远程 SF 月票接口实现。
    pub(crate) fn new(remote: &'a R) -> Self {
        Self { remote }
    }

    /// 拉取全部月票投递记录；上游按时间倒序返回。
    ///
    /// 依据上游原始记录条数返回的 `has_more` 决定是否翻页，避免脏记录被过滤后提前截断，
    /// 同时允许恰好满 100 页（5,000 条）时在第 100 页收到 `!has_more` 正常结束。
    ///
    /// # 错误
    /// 上游请求失败或分页超出上限仍声明存在更多页时返回上游错误。
    pub(crate) async fn logs(&self) -> AppResult<Vec<TicketLog>> {
        let mut logs = Vec::new();
        for page in 0..=MAX_PAGES {
            let (items, has_more) = self.remote.ticket_logs(page, PAGE_SIZE).await?;
            logs.extend(items);
            if !has_more {
                return Ok(logs);
            }
        }
        Err(AppError::upstream("月票记录分页数量异常"))
    }
}
