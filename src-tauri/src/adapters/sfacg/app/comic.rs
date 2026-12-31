//! 漫画详情、目录、标识与章节图片地址接口。

use super::constants::COMIC_CHAPTER_EXPAND;
use super::error::AppApiError;
use super::parse_detail::detail_from_comic_payload;
use super::AppClient;
use crate::adapters::sfacg::http::validate_asset_url;
use crate::adapters::sfacg::is_comic_folder;
use crate::domain::catalog::{ComicChapter, ComicUnlockState, NovelDetail};
use crate::domain::ids::validate_comic_id;
use serde_json::Value;

impl AppClient {
    /// 读取漫画标题和经过白名单校验的来源目录标识。
    ///
    /// # 参数
    /// - `comic_id`：漫画编号。
    ///
    /// # 返回
    /// 返回 `(漫画标题, 来源目录标识)`。
    ///
    /// # 错误
    /// 编号无效、上游请求失败，或响应缺少标题、合法目录标识时返回错误。
    pub(crate) async fn comic_identity(
        &self,
        comic_id: i64,
    ) -> Result<(String, String), AppApiError> {
        validate_comic_id(comic_id)?;
        let detail = self
            .get_public_data(&format!("/comics/{comic_id}"), &[])
            .await?;
        // 漫画名称与来源目录标识用于作品识别和本地记录。
        let title = detail
            .get("comicName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| AppApiError::local("SF 漫画接口未返回作品名称".to_string()))?
            .to_string();
        let folder = detail
            .get("folderName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| is_comic_folder(value))
            .ok_or_else(|| AppApiError::local("SF 漫画接口未返回有效目录标识".to_string()))?
            .to_string();
        Ok((title, folder))
    }

    /// 获取公开漫画详情，并保留来源目录标识供本地记录使用。
    ///
    /// # 错误
    /// 漫画编号无效、上游请求失败或响应缺少有效作品信息时返回错误。
    pub(crate) async fn get_comic_details(
        &self,
        comic_id: i64,
    ) -> Result<NovelDetail, AppApiError> {
        validate_comic_id(comic_id)?;
        let detail = self
            .get_public_data(
                &format!("/comics/{comic_id}"),
                &[(
                    "expand",
                    "intro,typeName,sysTags,chapterCount,latestchapter,fav,ticket,pointCount"
                        .to_string(),
                )],
            )
            .await?;
        Ok(detail_from_comic_payload(&detail, comic_id))
    }

    /// 读取漫画 App 目录，并按阅读顺序恢复章节。
    pub(crate) async fn get_comic_catalog(
        &self,
        comic_id: i64,
    ) -> Result<Vec<ComicChapter>, AppApiError> {
        validate_comic_id(comic_id)?;
        let payload = self
            .get_comic_data(
                &format!("/comics/{comic_id}/chaps"),
                &[("expand", COMIC_CHAPTER_EXPAND.to_string())],
            )
            .await?;
        let items = payload
            .as_array()
            .ok_or_else(|| AppApiError::local("SF 漫画目录格式无效".to_string()))?;
        let mut chapters = Vec::with_capacity(items.len());
        let mut seen = std::collections::HashSet::new();
        for item in items {
            let Some(id) = item
                .get("chapterId")
                .and_then(Value::as_i64)
                .filter(|id| *id > 0)
            else {
                continue;
            };
            let Some(path_name) = item
                .get("pathName")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            if !seen.insert(id) {
                continue;
            }
            let need_fire_money = item
                .get("expand")
                .and_then(|value| value.get("needFireMoney"))
                .and_then(Value::as_i64)
                .or_else(|| item.get("needFireMoney").and_then(Value::as_i64))
                .unwrap_or(0)
                .max(0);
            let origin_need_fire_money = item
                .get("expand")
                .and_then(|value| value.get("originNeedFireMoney"))
                .and_then(Value::as_i64)
                .or_else(|| item.get("originNeedFireMoney").and_then(Value::as_i64))
                .unwrap_or(need_fire_money)
                .max(need_fire_money);
            let cover = comic_chapter_cover(item);
            let is_vip =
                item.get("isVip").and_then(Value::as_bool).unwrap_or(false) || need_fire_money > 0;
            let is_unlocked = if !is_vip {
                ComicUnlockState::Unlocked
            } else if need_fire_money > 0 {
                ComicUnlockState::Locked
            } else if self.has_session() {
                ComicUnlockState::Unlocked
            } else {
                ComicUnlockState::Unknown
            };
            chapters.push(ComicChapter {
                id,
                title: item
                    .get("chapterTitle")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("未命名章节")
                    .to_string(),
                path_name: path_name.to_string(),
                is_vip,
                is_unlocked,
                need_fire_money: if is_unlocked == ComicUnlockState::Unlocked {
                    0
                } else {
                    need_fire_money
                },
                origin_need_fire_money: if is_unlocked == ComicUnlockState::Unlocked {
                    0
                } else {
                    origin_need_fire_money
                },
                cover,
            });
        }
        if chapters.is_empty() {
            return Err(AppApiError::local("SF 漫画目录没有返回章节".to_string()));
        }
        chapters.reverse();
        Ok(chapters)
    }
    /// 通过 App 接口读取并校验漫画章节图片地址，仅保留合法的公网 HTTPS 地址。
    pub(crate) async fn get_comic_chapter_images(
        &self,
        comic_id: i64,
        path_name: &str,
    ) -> Result<Vec<String>, AppApiError> {
        validate_comic_id(comic_id)?;
        if path_name.trim().is_empty() {
            return Err(AppApiError::local("漫画章节缺少图片路径".to_string()));
        }
        let payload = self
            .get_comic_data(
                &format!(
                    "/comics/{comic_id}/chappics/{}",
                    urlencoding::encode(path_name)
                ),
                &[("autoOrder", "false".to_string())],
            )
            .await?;
        let images = payload
            .as_array()
            .ok_or_else(|| AppApiError::local("SF 漫画图片接口未返回图片".to_string()))?
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|url| validate_asset_url(url).ok())
            .collect::<Vec<_>>();
        if images.is_empty() {
            return Err(AppApiError::local("该漫画章节没有可读取的图片".to_string()));
        }
        Ok(images)
    }
}

/// 从目录章节条目提取预览图地址。
///
/// 新发布的章节回 `expand.cover`（与官方 App 一致），旧章节只有
/// `expand.chapCover`，按此顺序取第一个非空值；顶层 `chapCover` 仅作最后
/// 兜底。三个字段都没有时由前端渲染占位图。
fn comic_chapter_cover(item: &Value) -> Option<String> {
    let expand = item.get("expand");
    [
        expand.and_then(|value| value.get("cover")),
        expand.and_then(|value| value.get("chapCover")),
        item.get("chapCover"),
    ]
    .into_iter()
    .flatten()
    .find_map(|value| value.as_str().filter(|value| !value.is_empty()))
    .map(ToString::to_string)
}
