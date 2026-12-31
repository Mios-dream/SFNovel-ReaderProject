//! 首页发现（主推、分类、本周排行与最近更新）接口。

use super::error::AppApiError;
use super::parsing::{json_i64_field, json_text_field};
use super::search::search_novel;
use super::AppClient;
use crate::domain::catalog::{DiscoverCategory, DiscoverFeed};
use std::future::{poll_fn, Future};
use std::pin::pin;
use std::task::Poll;

/// 并发执行三个独立的异步请求，任一失败时立即返回首个错误。
///
/// 仓库未启用 `tokio/macros`，直接使用标准库 `pin!` 与 `poll_fn` 避免引入额外特性依赖。
async fn try_join3<A, B, C, E>(
    fut_a: impl Future<Output = Result<A, E>>,
    fut_b: impl Future<Output = Result<B, E>>,
    fut_c: impl Future<Output = Result<C, E>>,
) -> Result<(A, B, C), E> {
    let mut fut_a = pin!(fut_a);
    let mut fut_b = pin!(fut_b);
    let mut fut_c = pin!(fut_c);
    let mut out_a = None;
    let mut out_b = None;
    let mut out_c = None;
    poll_fn(|cx| {
        if out_a.is_none() {
            if let Poll::Ready(result) = fut_a.as_mut().poll(cx) {
                match result {
                    Ok(value) => out_a = Some(value),
                    Err(error) => return Poll::Ready(Err(error)),
                }
            }
        }
        if out_b.is_none() {
            if let Poll::Ready(result) = fut_b.as_mut().poll(cx) {
                match result {
                    Ok(value) => out_b = Some(value),
                    Err(error) => return Poll::Ready(Err(error)),
                }
            }
        }
        if out_c.is_none() {
            if let Poll::Ready(result) = fut_c.as_mut().poll(cx) {
                match result {
                    Ok(value) => out_c = Some(value),
                    Err(error) => return Poll::Ready(Err(error)),
                }
            }
        }
        if out_a.is_some() && out_b.is_some() && out_c.is_some() {
            if let (Some(a), Some(b), Some(c)) = (out_a.take(), out_b.take(), out_c.take()) {
                return Poll::Ready(Ok((a, b, c)));
            }
        }
        Poll::Pending
    })
    .await
}

impl AppClient {
    /// 并发读取首页主推、分类、本周排行和最近更新。
    ///
    /// # 参数
    /// - `type_id`：可选的小说分类编号；为 `None` 时拉取全部分类汇总。
    pub(crate) async fn get_discover_feed(
        &self,
        type_id: Option<i64>,
    ) -> Result<DiscoverFeed, AppApiError> {
        let mut ranking_query = vec![
            ("page", "0".to_string()),
            ("size", "7".to_string()),
            ("expand", "intro,sysTags".to_string()),
        ];
        if let Some(type_id) = type_id {
            ranking_query.push(("typeId", type_id.to_string()));
        }
        let mut recent_query = vec![
            ("page", "0".to_string()),
            ("size", "9".to_string()),
            ("expand", "intro,sysTags".to_string()),
        ];
        if let Some(type_id) = type_id {
            recent_query.push(("tid", type_id.to_string()));
        }

        let (categories, ranking_payload, recent_payload) = try_join3(
            self.get_novel_categories(),
            self.get_public_data("/ranks/week/novels", &ranking_query),
            self.get_public_data("/novels", &recent_query),
        )
        .await?;

        let ranking = ranking_payload
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| search_novel(item, "novel"))
            .collect::<Vec<_>>();
        let recent = recent_payload
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| search_novel(item, "novel"))
            .collect::<Vec<_>>();

        let featured = ranking.first().cloned().or_else(|| recent.first().cloned());
        let ranking = ranking.into_iter().skip(1).take(5).collect();
        Ok(DiscoverFeed {
            featured,
            ranking,
            recent,
            categories,
        })
    }

    /// 读取小说首页使用的分类列表。
    async fn get_novel_categories(&self) -> Result<Vec<DiscoverCategory>, AppApiError> {
        let response = self.get_public_data("/noveltypes", &[]).await?;
        Ok(response
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                Some(DiscoverCategory {
                    type_id: json_i64_field(item, &["typeId"]).filter(|id| *id > 0)?,
                    type_name: json_text_field(item, &["typeName"])?,
                })
            })
            .collect())
    }
}
