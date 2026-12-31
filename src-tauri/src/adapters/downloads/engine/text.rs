//! 文字小说下载流程。
//!
//! 一次任务分成四步：准备目录与作品信息、拉取目录筛出章节、逐章读取并批量落盘、汇总结果。
//! 所有 `.novel-flow.json` 与 `.novel-flow-chapters.json` 写入都在书籍目录级写锁下于阻塞线程池
//! 内读取合并，避免并发下载同书的不同格式时互相覆盖。

use super::assets::enrich_novel_metadata;
use super::prepare::{announce_started, format_skipped, prepare_book, BookSetup};
use super::JobContext;
use crate::adapters::downloads::DownloadState;
use crate::adapters::media::{
    fetch_remote_image, image_extension, recognize_vip_chapter, split_inline_images, InlineSegment,
};
use crate::adapters::ocr::relative_book_path;
use crate::adapters::sfacg::source::SfSource;
use crate::adapters::storage::{
    downloaded_text_chapter_ids, read_book_manifest, read_chapter_store, replace_file,
    write_book_manifest, write_chapter_store,
};
use crate::application::ports::RemoteGateway;
use crate::domain::catalog::ChapterVolume;
use crate::domain::content::TextOrigin;
use crate::domain::error::{AppError, AppResult};
use crate::domain::ids::NovelId;
use crate::domain::library::{ChapterIndex, StoredChapter, WorkMetadata};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::Manager;

/// 批量落盘章节索引的阈值：首章立即落盘，之后每累计若干章统一合并落盘，降低 $O(N^2)$ 写放大。
const CHAPTER_FLUSH_BATCH: usize = 5;

/// 下载正文中的内嵌图片并改写为本地图片相对路径。
///
/// 复用 `media::fetch_remote_image` 与 `media::image_extension` 下载插图：
/// 遇到风控、会话失效、任务暂停或本地存储故障时立即中止，其余单图不可用错误记录日志并降级为占位文本。
async fn materialize_chapter_images(
    source: &SfSource,
    directory: &Path,
    novel_id: i64,
    chapter_id: i64,
    content: &str,
    cancelled: &AtomicBool,
) -> AppResult<String> {
    if !content.contains("[img=") {
        return Ok(content.to_string());
    }

    let image_directory = directory.join("imgs");
    fs::create_dir_all(&image_directory)
        .map_err(|error| AppError::storage(format!("无法创建章节图片目录：{error}")))?;
    let referer = format!("https://book.sfacg.com/Novel/{novel_id}/");
    let mut output = String::with_capacity(content.len());
    let mut image_index = 0;

    for segment in split_inline_images(content) {
        if cancelled.load(Ordering::Acquire) {
            return Err(AppError::cancelled("下载已暂停"));
        }
        let url = match segment {
            InlineSegment::Text(text) => {
                output.push_str(text);
                continue;
            }
            InlineSegment::Image(url) => url,
        };

        image_index += 1;
        let image = match fetch_remote_image(source, url, &referer, None).await {
            Ok(image) => image,
            Err(error)
                if error.is_risk_control()
                    || error.is_unauthenticated()
                    || error.is_cancelled()
                    || error.is_storage() =>
            {
                return Err(error);
            }
            Err(error) => {
                log_warn!(
                    "[download] chapter image skipped: chapter_id={chapter_id}, index={image_index}, error={error}"
                );
                output.push_str("\n[插图暂时无法加载]\n");
                continue;
            }
        };
        let extension = image_extension(&image.content_type, &image.bytes);
        let file_name = format!("chapter-{chapter_id}-{image_index}.{extension}");
        let target = image_directory.join(&file_name);
        let payload = image.bytes;
        tokio::task::spawn_blocking(move || replace_file(&target, &payload, "章节图片"))
            .await
            .map_err(|error| AppError::storage(format!("章节图片写入意外中断：{error}")))??;
        output.push_str(&format!("![章节插图](imgs/{file_name})"));
    }

    Ok(output)
}

/// 下载 VIP 图片正文并执行 OCR，返回正文和 OCR 源图相对路径。
async fn resolve_vip_image_content(
    app: &tauri::AppHandle,
    source: &SfSource,
    directory: &Path,
    novel_id: i64,
    chapter_id: i64,
    save_ocr_process_files: bool,
) -> AppResult<(String, String)> {
    let recognized = recognize_vip_chapter(
        app,
        source,
        &directory.join("ocr"),
        novel_id,
        chapter_id,
        save_ocr_process_files,
    )
    .await?;
    let source_relative = relative_book_path(&recognized.image_path, directory)?;
    Ok((recognized.content, source_relative))
}

/// 待下载章节的目录信息。
struct ChapterPlan {
    chapter_id: i64,
    volume_id: i64,
    volume_title: String,
    volume_index: i64,
    chapter_index: usize,
    chapter_title: String,
    is_vip: bool,
}

/// 按请求的章节编号从目录中挑出下载计划，保持目录原有顺序。
///
/// # 参数
/// - `catalog`：上游目录，按分卷与章节顺序排列。
/// - `requested`：用户勾选的章节编号集合。
fn select_chapters(catalog: &[ChapterVolume], requested: &HashSet<i64>) -> Vec<ChapterPlan> {
    let mut plans = Vec::new();
    for (volume_index, volume) in catalog.iter().enumerate() {
        for (chapter_index, chapter) in volume.chapters.iter().enumerate() {
            if !requested.contains(&chapter.chap_id) {
                continue;
            }
            plans.push(ChapterPlan {
                chapter_id: chapter.chap_id,
                volume_id: volume.volume_id,
                volume_title: volume.title.clone(),
                volume_index: volume_index as i64,
                chapter_index,
                chapter_title: chapter.title.clone(),
                is_vip: chapter.is_vip,
            });
        }
    }
    plans
}

/// 判断该章是否需要重新拉取。
///
/// 从未下载过的章节一律拉取；VIP 章节只有已存有 App 正文或 OCR 正文时才跳过，
/// 其余情况需要重新尝试，以便补齐之前失败的内容。
///
/// # 参数
/// - `plan`：待下载的章节计划。
/// - `existing`：本地已存的同编号章节。
fn needs_fetch(plan: &ChapterPlan, existing: Option<&StoredChapter>) -> bool {
    let Some(existing) = existing else {
        return true;
    };
    if !plan.is_vip {
        return false;
    }
    let stored_origin = existing
        .content_source
        .as_deref()
        .and_then(TextOrigin::parse);
    !(matches!(
        stored_origin,
        Some(TextOrigin::App) | Some(TextOrigin::WebVipOcr)
    ) && !existing.content.trim().is_empty())
}

/// 单章正文及其来源标识。
struct ChapterContent {
    content: String,
    content_source: Option<String>,
    ocr_source_path: Option<String>,
}

/// 单章读取的两种结局：拿到正文，或因 VIP 不可读而跳过。
enum ChapterRead {
    Ready(ChapterContent),
    Skipped { reason: String, notice: String },
}

/// 一次文字下载任务的运行时状态。
struct TextDownload<'a> {
    context: JobContext<'a>,
    book: BookSetup,
    novel_id: i64,
    /// 启动时读取的已存章节索引，用于判定章节是否已存在。
    store: ChapterIndex,
    /// 本轮已下载但尚未批量刷盘的章节缓存。
    pending: Vec<(String, StoredChapter)>,
    /// 被跳过的章节及原因，任务结束时汇总成提示。
    skipped: Vec<(String, String)>,
}

impl<'a> TextDownload<'a> {
    /// 阶段一：连接内容源、准备书籍目录并写入作品基本信息。
    ///
    /// # 错误
    /// 任务已取消、客户端创建、目录创建或清单写入失败时返回错误；风控直接中止。
    async fn prepare(context: JobContext<'a>, novel_id: i64, title: &str) -> AppResult<Self> {
        context.ensure_active()?;
        let book = prepare_book(context, title).await?;
        let title_owned = title.to_string();
        let mut novel_meta: WorkMetadata = book
            .update_manifest(move |manifest| {
                let metadata = manifest.novel.get_or_insert_with(Default::default);
                metadata.id = Some(novel_id);
                metadata.title = Some(title_owned);
                metadata
                    .author
                    .get_or_insert_with(|| "未知作者".to_string());
                metadata
                    .description
                    .get_or_insert_with(|| "暂无简介".to_string());
                metadata.clone()
            })
            .await?;

        let enriched =
            enrich_novel_metadata(&book.source, &book.directory, &mut novel_meta, novel_id).await;
        book.absorb_enrich_failure(enriched)?;
        book.update_manifest(move |manifest| {
            manifest.novel = Some(novel_meta);
        })
        .await?;

        let store = {
            let _guard = book.book_lock.lock().await;
            let directory = book.directory.clone();
            tokio::task::spawn_blocking(move || read_chapter_store(&directory))
                .await
                .map_err(|error| AppError::storage(format!("读取章节索引意外中断：{error}")))??
        };

        announce_started(&context);
        Ok(Self {
            context,
            book,
            novel_id,
            store,
            pending: Vec::new(),
            skipped: Vec::new(),
        })
    }

    /// 阶段二：拉取目录，按请求的章节编号生成下载计划。
    ///
    /// # 错误
    /// 任务已取消、目录请求失败或目录里没有任何匹配章节时返回错误。
    async fn plan(&mut self, chapter_ids: &[i64]) -> AppResult<Vec<ChapterPlan>> {
        self.context.ensure_active()?;
        let catalog = self
            .book
            .source
            .text_volumes(NovelId::new(self.novel_id)?)
            .await?;
        let requested = chapter_ids.iter().copied().collect::<HashSet<_>>();
        let plans = select_chapters(&catalog, &requested);
        if plans.is_empty() {
            return Err(AppError::invalid_input("没有可下载的章节"));
        }
        Ok(plans)
    }

    /// 阶段三：逐章读取并批量落盘，已存在章节跳过网络与节流等待。
    ///
    /// 在暂停、错误或结束前均会刷盘已缓冲的章节，保证断点续传不丢进度。
    async fn download(&mut self, plans: Vec<ChapterPlan>) -> AppResult<()> {
        let total = plans.len();
        let mut flushed_once = false;
        for (index, plan) in plans.into_iter().enumerate() {
            if let Err(error) = self.context.ensure_active() {
                if self.flush_pending().await.unwrap_or(false) {
                    self.context.emit_library_update();
                }
                return Err(error);
            }
            if !self.needs_fetch(&plan) {
                self.context
                    .announce_finished(index, total, &plan.chapter_title, false);
                continue;
            }
            self.context
                .announce_step(index, total, "正在读取", &plan.chapter_title);
            let read = match self.read_chapter(&plan).await {
                Ok(read) => read,
                Err(error) => {
                    if self.flush_pending().await.unwrap_or(false) {
                        self.context.emit_library_update();
                    }
                    return Err(error);
                }
            };
            let content = match read {
                ChapterRead::Ready(content) => content,
                ChapterRead::Skipped { reason, notice } => {
                    self.skipped.push((plan.chapter_title.clone(), reason));
                    self.context.notify(&notice);
                    continue;
                }
            };
            self.stage_chapter(&plan, content);
            let should_flush = !flushed_once || self.pending.len() >= CHAPTER_FLUSH_BATCH;
            if should_flush {
                self.flush_pending().await?;
                flushed_once = true;
            }
            self.context
                .announce_finished(index, total, &plan.chapter_title, should_flush);
            self.context
                .wait_interval(self.book.settings.request_interval_ms)
                .await;
        }
        if self.flush_pending().await? {
            self.context.announce(96, "章节索引已保存", true);
        }
        Ok(())
    }

    /// 判断该章是否必须重新读取。
    fn needs_fetch(&self, plan: &ChapterPlan) -> bool {
        needs_fetch(plan, self.store.chapters.get(&plan.chapter_id.to_string()))
    }

    /// 读取单章正文，必要时回退到图片 OCR。
    async fn read_chapter(&mut self, plan: &ChapterPlan) -> AppResult<ChapterRead> {
        if plan.is_vip {
            return self.read_vip_chapter(plan).await;
        }
        let storage = &self.book.storage;
        let result = self
            .book
            .source
            .read_chapter_text(
                self.novel_id,
                plan.volume_id,
                plan.chapter_id,
                |raw, encrypted| storage.decode_api_content(raw, encrypted),
            )
            .await?;
        let content = materialize_chapter_images(
            &self.book.source,
            &self.book.directory,
            self.novel_id,
            plan.chapter_id,
            &result.content,
            self.context.cancelled,
        )
        .await?;
        Ok(ChapterRead::Ready(ChapterContent {
            content,
            content_source: Some(result.origin.as_str().to_string()),
            ocr_source_path: None,
        }))
    }

    /// 读取 VIP 章节：优先 App 直连正文（并本地化内嵌图片），否则回退图片 OCR。
    async fn read_vip_chapter(&mut self, plan: &ChapterPlan) -> AppResult<ChapterRead> {
        let storage = &self.book.storage;
        let direct = self
            .book
            .source
            .try_direct_text_chapter(plan.chapter_id, |raw, encrypted| {
                storage.decode_api_content(raw, encrypted)
            })
            .await;
        match direct {
            Some(Ok(content)) => {
                let content = materialize_chapter_images(
                    &self.book.source,
                    &self.book.directory,
                    self.novel_id,
                    plan.chapter_id,
                    &content,
                    self.context.cancelled,
                )
                .await?;
                Ok(ChapterRead::Ready(ChapterContent {
                    content,
                    content_source: Some(TextOrigin::App.as_str().to_string()),
                    ocr_source_path: None,
                }))
            }
            Some(Err(error)) if error.is_risk_control() => Err(error),
            Some(Err(error)) => Ok(ChapterRead::Skipped {
                notice: format!("App 正文不可用，已跳过：{}（{error}）", plan.chapter_title),
                reason: error.to_string(),
            }),
            None => {
                self.context
                    .notify(&format!("正在保存并识别图片正文：{}", plan.chapter_title));
                let recognized = resolve_vip_image_content(
                    self.context.app,
                    &self.book.source,
                    &self.book.directory,
                    self.novel_id,
                    plan.chapter_id,
                    self.book.settings.ocr_process_files_enabled,
                )
                .await;
                match recognized {
                    Ok((content, source_path)) => Ok(ChapterRead::Ready(ChapterContent {
                        content,
                        content_source: Some(TextOrigin::WebVipOcr.as_str().to_string()),
                        ocr_source_path: Some(source_path),
                    })),
                    Err(error) if error.is_risk_control() => Err(error),
                    Err(error) => Ok(ChapterRead::Skipped {
                        notice: format!(
                            "VIP 章节处理失败，已跳过：{}（{error}）",
                            plan.chapter_title
                        ),
                        reason: error.to_string(),
                    }),
                }
            }
        }
    }

    /// 将新下载的单章暂存到内存索引与待刷盘队列。
    fn stage_chapter(&mut self, plan: &ChapterPlan, content: ChapterContent) {
        let key = plan.chapter_id.to_string();
        let stored = StoredChapter {
            id: plan.chapter_id,
            title: plan.chapter_title.clone(),
            volume: plan.volume_title.clone(),
            content: content.content,
            volume_index: plan.volume_index,
            chapter_index: plan.chapter_index as i64,
            content_source: content.content_source,
            ocr_source_path: content.ocr_source_path,
        };
        // 仅用非空占位标记内存已存在，避免双份持有整章正文。
        let marker = if stored.content.trim().is_empty() {
            String::new()
        } else {
            "1".to_string()
        };
        self.store.chapters.insert(
            key.clone(),
            StoredChapter {
                id: stored.id,
                title: String::new(),
                volume: String::new(),
                content: marker,
                volume_index: stored.volume_index,
                chapter_index: stored.chapter_index,
                content_source: stored.content_source.clone(),
                ocr_source_path: None,
            },
        );
        self.pending.push((key, stored));
    }

    /// 在书籍目录级写锁下把待刷盘章节合并写入 `.novel-flow-chapters.json` 与 `.novel-flow.json`。
    ///
    /// 返回本次是否实际执行了落盘。
    async fn flush_pending(&mut self) -> AppResult<bool> {
        if self.pending.is_empty() {
            return Ok(false);
        }
        let batch = std::mem::take(&mut self.pending);
        let _guard = self.book.book_lock.lock().await;
        let directory = self.book.directory.clone();
        let novel_id = self.novel_id;
        tokio::task::spawn_blocking(move || -> AppResult<()> {
            let mut disk_store = read_chapter_store(&directory)?;
            disk_store.novel_id = novel_id;
            for (key, chapter) in batch {
                disk_store.chapters.insert(key, chapter);
            }
            write_chapter_store(&directory, &disk_store)?;
            let mut manifest = read_book_manifest(&directory)?;
            manifest.downloaded_text_chapter_ids = Some(downloaded_text_chapter_ids(&disk_store));
            write_book_manifest(&directory, &manifest)
        })
        .await
        .map_err(|error| AppError::storage(format!("写入章节索引意外中断：{error}")))??;
        Ok(true)
    }

    /// 阶段四：收尾，把跳过的 VIP 章节汇总成一条可读的错误。
    fn into_result(self) -> AppResult<String> {
        if self.skipped.is_empty() {
            return Ok(self.book.directory.to_string_lossy().into_owned());
        }
        Err(AppError::upstream(format_skipped(&self.skipped, "VIP 章节")))
    }
}

/// 执行文字下载任务并返回最终结果（由调度层统一收尾）。
pub(super) async fn run(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    novel_id: i64,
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
    let mut task = TextDownload::prepare(context, novel_id, &title).await?;
    let plans = task.plan(&chapter_ids).await?;
    task.download(plans).await?;
    task.into_result()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::{ChapterSummary, TextAccessState};

    /// 构造一条目录章节。
    fn summary(id: i64, title: &str, is_vip: bool) -> ChapterSummary {
        ChapterSummary {
            chap_id: id,
            title: title.to_string(),
            is_vip,
            need_fire_money: 0,
            origin_need_fire_money: 0,
            access_state: TextAccessState::Available,
            downloaded: false,
        }
    }

    /// 构造一个分卷。
    fn volume(id: i64, title: &str, chapters: Vec<ChapterSummary>) -> ChapterVolume {
        ChapterVolume {
            volume_id: id,
            title: title.to_string(),
            chapters,
        }
    }

    /// 构造一份下载计划。
    fn plan(id: i64, is_vip: bool) -> ChapterPlan {
        ChapterPlan {
            chapter_id: id,
            volume_id: 1,
            volume_title: "第一卷".to_string(),
            volume_index: 0,
            chapter_index: 0,
            chapter_title: "章节".to_string(),
            is_vip,
        }
    }

    /// 构造一条本地已存章节。
    fn stored(source: Option<&str>, content: &str) -> StoredChapter {
        StoredChapter {
            id: 1,
            title: "章节".to_string(),
            volume: "第一卷".to_string(),
            content: content.to_string(),
            volume_index: 0,
            chapter_index: 0,
            content_source: source.map(str::to_string),
            ocr_source_path: None,
        }
    }

    #[test]
    fn select_chapters_keeps_catalog_order_and_skips_unselected() {
        let catalog = vec![
            volume(
                10,
                "第一卷",
                vec![
                    summary(1, "第一章", false),
                    summary(2, "第二章", false),
                ],
            ),
            volume(
                20,
                "第二卷",
                vec![summary(3, "第三章", true)],
            ),
        ];
        let requested = [3, 1].into_iter().collect::<HashSet<_>>();

        let plans = select_chapters(&catalog, &requested);

        assert_eq!(
            plans.iter().map(|plan| plan.chapter_id).collect::<Vec<_>>(),
            vec![1, 3],
            "应按目录顺序而非勾选顺序排列，并跳过未勾选章节"
        );
        assert_eq!(plans[0].volume_title, "第一卷");
        assert_eq!(plans[1].volume_index, 1, "第二卷的序号应记录为 1");
        assert_eq!(plans[1].volume_id, 20);
    }

    #[test]
    fn select_chapters_records_position_within_volume() {
        let catalog = vec![volume(
            10,
            "第一卷",
            vec![
                summary(1, "第一章", false),
                summary(2, "第二章", false),
            ],
        )];
        let requested = [2].into_iter().collect::<HashSet<_>>();

        let plans = select_chapters(&catalog, &requested);

        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].chapter_index, 1, "章节序号应为卷内下标");
        assert_eq!(plans[0].chapter_title, "第二章");
    }

    #[test]
    fn needs_fetch_always_true_for_new_chapter() {
        let plan = plan(1, false);

        assert!(needs_fetch(&plan, None), "从未下载过的章节必须拉取");
    }

    #[test]
    fn needs_fetch_skips_vip_chapter_with_app_content() {
        let plan = plan(1, true);
        let existing = stored(Some(TextOrigin::App.as_str()), "已下载正文");

        assert!(!needs_fetch(&plan, Some(&existing)), "已有 App 正文的 VIP 章节应跳过");
    }

    #[test]
    fn needs_fetch_skips_vip_chapter_with_ocr_content() {
        let plan = plan(1, true);
        let existing = stored(Some(TextOrigin::WebVipOcr.as_str()), "OCR 正文");

        assert!(!needs_fetch(&plan, Some(&existing)), "已有 OCR 正文的 VIP 章节应跳过");
    }

    #[test]
    fn needs_fetch_refetches_vip_chapter_with_empty_content() {
        let plan = plan(1, true);

        assert!(
            needs_fetch(&plan, Some(&stored(Some(TextOrigin::App.as_str()), "   "))),
            "正文为空时应重新拉取"
        );
        assert!(
            needs_fetch(&plan, Some(&stored(Some(TextOrigin::Web.as_str()), "网页正文"))),
            "非 App 来源的正文不足以跳过 VIP 章节"
        );
    }

    #[test]
    fn needs_fetch_refetches_vip_chapter_with_unknown_origin() {
        let plan = plan(1, true);

        assert!(
            needs_fetch(&plan, Some(&stored(Some("legacy"), "正文"))),
            "来源标识无法识别时必须重取，不能当成已完成章节"
        );
        assert!(
            needs_fetch(&plan, Some(&stored(None, "正文"))),
            "缺少来源标识时同样不能跳过"
        );
    }

    #[test]
    fn needs_fetch_skips_non_vip_chapter_already_stored() {
        let plan = plan(1, false);

        assert!(
            !needs_fetch(&plan, Some(&stored(Some(TextOrigin::App.as_str()), "正文"))),
            "非 VIP 章节已存在时不必重复拉取"
        );
    }
}
