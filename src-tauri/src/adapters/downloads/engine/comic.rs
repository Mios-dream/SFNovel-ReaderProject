//! 漫画章节下载流程。
//!
//! 与文字、有声下载保持同一形状：准备目录与作品信息、拉取目录筛出章节、
//! 逐章逐页下载并以原子方式写入完成标记、汇总结果。

use super::assets::{enrich_comic_metadata, fetch_asset};
use super::prepare::{announce_started, format_skipped, prepare_book, BookSetup, DownloadedField};
use super::JobContext;
use crate::adapters::downloads::DownloadState;
use crate::adapters::storage::replace_file;
use crate::application::ports::RemoteGateway;
use crate::domain::catalog::ComicChapter;
use crate::domain::error::{AppError, AppResult};
use crate::domain::library::WorkMetadata;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::Manager;

/// 从目录中筛出已选中且可下载的章节，保持目录顺序。
///
/// # 参数
/// - `catalog`：上游返回的完整漫画目录。
/// - `requested`：用户勾选的章节编号集合。
fn select_chapters(catalog: Vec<ComicChapter>, requested: &HashSet<i64>) -> Vec<ComicChapter> {
    catalog
        .into_iter()
        .filter(|chapter| requested.contains(&chapter.id) && chapter.is_unlocked.is_selectable())
        .collect()
}

/// 章节下载完成的标记文件名；存在即代表整章页面齐全。
const COMPLETE_MARKER: &str = ".complete";

/// 根据漫画页面 URL 选择保存扩展名。
///
/// # 参数
/// - `url`：上游页面地址。
fn comic_image_extension(url: &str) -> &'static str {
    let path = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    if path.ends_with(".png") {
        "png"
    } else if path.ends_with(".webp") {
        "webp"
    } else if path.ends_with(".jpeg") {
        "jpeg"
    } else {
        "jpg"
    }
}

/// 单章漫画的处理结局。
enum ComicChapterOutcome {
    /// 章节已完成，无需重新拉取与节流等待。
    AlreadyPresent,
    /// 本轮新下载完成。
    Downloaded,
    /// VIP 章节不可下载，已记录并跳过。
    Skipped,
}

/// 一次漫画下载任务的运行时状态。
struct ComicDownload<'a> {
    context: JobContext<'a>,
    book: BookSetup,
    comic_id: i64,
    /// 被跳过的章节及原因，任务结束时汇总成提示。
    skipped: Vec<(String, String)>,
}

impl<'a> ComicDownload<'a> {
    /// 阶段一：准备目录、写入作品信息并补全元数据。
    ///
    /// # 错误
    /// 任务已取消、来源解析、清单写入失败时返回错误；风控直接中止。
    async fn prepare(
        context: JobContext<'a>,
        comic_id: i64,
        source_path: Option<&str>,
        title: &str,
    ) -> AppResult<Self> {
        context.ensure_active()?;
        let book = prepare_book(context, title).await?;
        let (_, folder) = book
            .source
            .comic_source(comic_id, source_path, Some(title))
            .await?;
        let title_owned = title.to_string();
        let mut comic_meta: WorkMetadata = book
            .update_manifest(move |manifest| {
                let comic = manifest.comic.get_or_insert_with(Default::default);
                comic.id = Some(comic_id);
                comic.title = Some(title_owned);
                comic.author.get_or_insert_with(|| "未知作者".to_string());
                comic
                    .description
                    .get_or_insert_with(|| "暂无简介".to_string());
                comic.online_path.get_or_insert(folder);
                comic.clone()
            })
            .await?;

        let enriched =
            enrich_comic_metadata(&book.source, &book.directory, &mut comic_meta, comic_id).await;
        book.absorb_enrich_failure(enriched)?;
        book.update_manifest(move |manifest| {
            manifest.comic = Some(comic_meta);
        })
        .await?;

        announce_started(&context);
        Ok(Self {
            context,
            book,
            comic_id,
            skipped: Vec::new(),
        })
    }

    /// 阶段二：拉取目录，筛出可下载的选中章节。
    ///
    /// # 错误
    /// 任务已取消、目录请求失败或没有任何匹配章节时返回错误。
    async fn plan(&mut self, chapter_ids: &[i64]) -> AppResult<Vec<ComicChapter>> {
        self.context.ensure_active()?;
        let catalog = self.book.source.comic_catalog(self.comic_id).await?;
        let requested = chapter_ids.iter().copied().collect::<HashSet<_>>();
        let chapters = select_chapters(catalog, &requested);
        if chapters.is_empty() {
            return Err(AppError::invalid_input("所选漫画章节不在当前目录中"));
        }
        Ok(chapters)
    }

    /// 阶段三：逐章逐页下载；已完成章节跳过网络请求与节流等待。
    async fn download(&mut self, chapters: Vec<ComicChapter>) -> AppResult<usize> {
        let comic_directory = self.book.media_directory("comic", "漫画")?;
        let mut downloaded = self.book.read_downloaded_ids(DownloadedField::Comic).await?;
        let total = chapters.len();
        for (chapter_index, chapter) in chapters.into_iter().enumerate() {
            self.context.ensure_active()?;
            let chapter_directory = comic_directory.join(format!("{:06}", chapter.id));
            let marker = chapter_directory.join(COMPLETE_MARKER);
            let outcome = if marker.is_file() {
                ComicChapterOutcome::AlreadyPresent
            } else {
                self.context
                    .announce_step(chapter_index, total, "正在读取", &chapter.title);
                self.save_chapter(&chapter_directory, &marker, &chapter)
                    .await?
            };
            match outcome {
                ComicChapterOutcome::Skipped => continue,
                ComicChapterOutcome::AlreadyPresent => {
                    let newly_recorded = downloaded.insert(chapter.id);
                    if newly_recorded {
                        self.book
                            .save_downloaded_ids(DownloadedField::Comic, &downloaded)
                            .await?;
                    }
                    self.context.announce_finished(
                        chapter_index,
                        total,
                        &chapter.title,
                        newly_recorded,
                    );
                }
                ComicChapterOutcome::Downloaded => {
                    downloaded.insert(chapter.id);
                    self.book
                        .save_downloaded_ids(DownloadedField::Comic, &downloaded)
                        .await?;
                    self.context
                        .announce_finished(chapter_index, total, &chapter.title, true);
                    self.context
                        .wait_interval(self.book.settings.request_interval_ms)
                        .await;
                }
            }
        }
        Ok(total)
    }

    /// 下载单章的全部页面，并在全部页面写入成功后原子写入 `.complete` 标记。
    async fn save_chapter(
        &mut self,
        chapter_directory: &Path,
        marker: &Path,
        chapter: &ComicChapter,
    ) -> AppResult<ComicChapterOutcome> {
        let images = match self
            .book
            .source
            .comic_images(self.comic_id, &chapter.path_name)
            .await
        {
            Ok(images) => images,
            Err(error) if error.is_risk_control() => return Err(error),
            Err(error) => {
                if !chapter.is_vip {
                    return Err(error);
                }
                self.skip(chapter, error, "漫画章节不可下载，已跳过");
                return Ok(ComicChapterOutcome::Skipped);
            }
        };
        fs::create_dir_all(chapter_directory)
            .map_err(|error| AppError::storage(format!("无法创建漫画章节目录：{error}")))?;
        let page_count = images.len();
        for (page_index, image) in images.iter().enumerate() {
            self.context.ensure_active()?;
            self.context.notify(&format!(
                "正在下载：{}（{}/{page_count}）",
                chapter.title,
                page_index + 1
            ));
            let extension = comic_image_extension(image);
            let target = chapter_directory.join(format!("{:03}.{extension}", page_index + 1));
            if target.is_file() {
                continue;
            }
            let payload = match fetch_asset(
                &self.book.source,
                image,
                "https://m.sfacg.com/",
                "image/avif,image/webp,image/apng,image/*,*/*;q=0.8",
                "漫画图片",
            )
            .await
            {
                Ok(payload) => payload,
                Err(error) if error.is_risk_control() => return Err(error),
                Err(error) => {
                    if !chapter.is_vip {
                        return Err(error);
                    }
                    self.skip(chapter, error, "VIP 漫画章节不可下载，已跳过");
                    return Ok(ComicChapterOutcome::Skipped);
                }
            };
            let target_owned = target.clone();
            tokio::task::spawn_blocking(move || replace_file(&target_owned, &payload, "漫画图片"))
                .await
                .map_err(|error| AppError::storage(format!("写入漫画图片意外中断：{error}")))??;
        }
        let marker_owned = marker.to_path_buf();
        let marker_bytes = chapter.title.as_bytes().to_vec();
        tokio::task::spawn_blocking(move || {
            replace_file(&marker_owned, &marker_bytes, "漫画章节完成标记")
        })
        .await
        .map_err(|error| AppError::storage(format!("写入漫画完成标记意外中断：{error}")))??;
        Ok(ComicChapterOutcome::Downloaded)
    }

    /// 记录被跳过的章节并更新提示文案。
    fn skip(&mut self, chapter: &ComicChapter, error: AppError, notice: &str) {
        log_warn!(
            "[sfacg] comic chapter skipped: chapter_id={}, title={}, error={error}",
            chapter.id,
            chapter.title
        );
        self.skipped.push((chapter.title.clone(), error.to_string()));
        self.context.notify(&format!("{notice}：{}", chapter.title));
    }

    /// 阶段四：汇总结果。
    fn into_result(self) -> AppResult<String> {
        if self.skipped.is_empty() {
            return Ok("comic".to_string());
        }
        Err(AppError::upstream(format_skipped(&self.skipped, "VIP 漫画章节")))
    }
}

/// 执行漫画下载任务并返回最终结果（由调度层统一收尾）。
#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    comic_id: i64,
    source_path: Option<String>,
    title: String,
    chapter_ids: Vec<i64>,
    cancelled: Arc<AtomicBool>,
) -> AppResult<String> {
    let state = app.state::<DownloadState>();
    let context = JobContext {
        app: &app,
        state: state.inner(),
        job_id: &job_id,
        run_id,
        cancelled: cancelled.as_ref(),
    };
    let mut task =
        ComicDownload::prepare(context, comic_id, source_path.as_deref(), &title).await?;
    let chapters = task.plan(&chapter_ids).await?;
    task.download(chapters).await?;
    task.into_result()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::ComicUnlockState;

    /// 构造一条漫画目录章节。
    fn chapter(id: i64, unlock: ComicUnlockState) -> ComicChapter {
        ComicChapter {
            id,
            title: format!("第 {id} 话"),
            path_name: format!("c{id}"),
            is_vip: true,
            is_unlocked: unlock,
            need_fire_money: 0,
            origin_need_fire_money: 0,
            cover: None,
        }
    }

    #[test]
    fn select_chapters_drops_locked_and_unselected() {
        let catalog = vec![
            chapter(1, ComicUnlockState::Unlocked),
            chapter(2, ComicUnlockState::Locked),
            chapter(3, ComicUnlockState::Unknown),
        ];
        let requested = [1, 2, 3].into_iter().collect::<HashSet<_>>();

        let selected = select_chapters(catalog, &requested);

        assert_eq!(
            selected.iter().map(|chapter| chapter.id).collect::<Vec<_>>(),
            vec![1, 3],
            "已锁定章节应被排除，状态未知的章节允许尝试"
        );
    }

    #[test]
    fn select_chapters_keeps_only_requested() {
        let catalog = vec![
            chapter(1, ComicUnlockState::Unlocked),
            chapter(2, ComicUnlockState::Unlocked),
        ];

        let selected = select_chapters(catalog, &[2].into_iter().collect::<HashSet<_>>());

        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, 2);
    }
}
