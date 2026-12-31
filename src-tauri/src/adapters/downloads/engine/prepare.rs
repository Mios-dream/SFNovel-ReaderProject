//! 三类下载共用的前期准备、书籍目录级清单合并与收尾提示。
//!
//! 文字、有声、漫画的下载循环各不相同，但进入循环之前的动作完全一致：
//! 连接内容源、定位书籍目录、获取按目录共享的写锁、在锁内读取并合并清单、通报开始。

use super::JobContext;
use crate::adapters::downloads::registry;
use crate::adapters::sfacg::source::SfSource;
use crate::adapters::storage::{read_book_manifest, write_book_manifest, NativeStorage};
use crate::domain::error::{AppError, AppResult};
use crate::domain::library::BookManifest;
use crate::domain::settings::DownloadSettings;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

/// 汇总提示里最多列出的失败章节数。
pub(super) const SKIPPED_SUMMARY_LIMIT: usize = 3;

/// 清单里记录已下载章节编号的媒体字段。
#[derive(Clone, Copy)]
pub(super) enum DownloadedField {
    Audio,
    Comic,
}

/// 一次下载任务在进入章节循环前的公共状态。
pub(super) struct BookSetup {
    /// 已认证的内容源。
    pub(super) source: SfSource,
    /// 本地存储入口，部分流程需要它的解码能力。
    pub(super) storage: NativeStorage,
    /// 下载节流与 OCR 等设置。
    pub(super) settings: DownloadSettings,
    /// 书籍目录。
    pub(super) directory: PathBuf,
    /// 按规范化书籍目录共享的异步写锁，串行化同书 `.novel-flow.json` 及索引写入。
    pub(super) book_lock: Arc<tokio::sync::Mutex<()>>,
}

/// 连接内容源、准备书籍目录并获取目录级写锁。
///
/// # 参数
/// - `context`：后台任务共享句柄。
/// - `title`：书籍展示名称，同时决定目录名。
///
/// # 错误
/// 客户端创建、目录创建或写锁状态不可用时返回错误消息。
pub(super) async fn prepare_book(context: JobContext<'_>, title: &str) -> AppResult<BookSetup> {
    context.ensure_active()?;
    let source = SfSource::connect(context.app).await?;
    let storage = NativeStorage::new(context.app.clone());
    let settings = storage
        .settings()
        .map(|settings| settings.download)
        .unwrap_or_default();
    let directory = storage.new_book_directory(title)?;
    let book_lock = registry::book_lock(context.state, &directory)?;
    Ok(BookSetup {
        source,
        storage,
        settings,
        directory,
        book_lock,
    })
}

impl BookSetup {
    /// 在书籍目录级写锁内读取最新 `.novel-flow.json`、仅合并指定字段并原子落盘。
    ///
    /// 读写操作在阻塞线程池执行，避免同一本书的文字、有声、漫画并发下载互相覆盖清单。
    ///
    /// # 参数
    /// - `mutate`：只修改当前媒体对应字段的闭包。
    ///
    /// # 错误
    /// 清单读取、修改或写入失败时返回存储类错误。
    pub(super) async fn update_manifest<F, R>(&self, mutate: F) -> AppResult<R>
    where
        F: FnOnce(&mut BookManifest) -> R + Send + 'static,
        R: Send + 'static,
    {
        let _guard = self.book_lock.lock().await;
        let directory = self.directory.clone();
        tokio::task::spawn_blocking(move || -> AppResult<R> {
            let mut manifest = read_book_manifest(&directory)?;
            let output = mutate(&mut manifest);
            write_book_manifest(&directory, &manifest)?;
            Ok(output)
        })
        .await
        .map_err(|error| AppError::storage(format!("书籍清单更新意外中断：{error}")))?
    }

    /// 在书籍目录级写锁内读取最新清单并提取指定数据。
    pub(super) async fn read_manifest<F, R>(&self, extract: F) -> AppResult<R>
    where
        F: FnOnce(&BookManifest) -> R + Send + 'static,
        R: Send + 'static,
    {
        let _guard = self.book_lock.lock().await;
        let directory = self.directory.clone();
        tokio::task::spawn_blocking(move || -> AppResult<R> {
            let manifest = read_book_manifest(&directory)?;
            Ok(extract(&manifest))
        })
        .await
        .map_err(|error| AppError::storage(format!("书籍清单读取意外中断：{error}")))?
    }

    /// 处理元数据补全结果：风控中止任务，其余失败只记日志。
    ///
    /// # 错误
    /// 仅当错误被识别为风控时返回该错误。
    pub(super) fn absorb_enrich_failure(&self, result: AppResult<()>) -> AppResult<()> {
        match result {
            Ok(()) => Ok(()),
            Err(error) if error.is_risk_control() => Err(error),
            Err(error) => {
                log_warn!("[download] 元数据补全失败，已跳过：{error}");
                Ok(())
            }
        }
    }

    /// 创建并返回书籍目录下的媒体子目录。
    ///
    /// # 错误
    /// 目录创建失败时返回带 `label` 的错误消息。
    pub(super) fn media_directory(&self, name: &str, label: &str) -> AppResult<PathBuf> {
        let path = self.directory.join(name);
        fs::create_dir_all(&path)
            .map_err(|error| AppError::storage(format!("无法创建{label}目录：{error}")))?;
        Ok(path)
    }

    /// 读取清单里当前媒体已下载的章节编号集合。
    pub(super) async fn read_downloaded_ids(
        &self,
        field: DownloadedField,
    ) -> AppResult<HashSet<i64>> {
        self.read_manifest(move |manifest| {
            let list = match field {
                DownloadedField::Audio => manifest.downloaded_audio_chapter_ids.as_deref(),
                DownloadedField::Comic => manifest.downloaded_comic_chapter_ids.as_deref(),
            };
            list.unwrap_or_default().iter().copied().collect()
        })
        .await
    }

    /// 将当前媒体已下载的章节编号并集写入清单并原子落盘。
    ///
    /// 在目录锁内重新读取磁盘清单后合并，确保并发任务不会丢失彼此记录。
    pub(super) async fn save_downloaded_ids(
        &self,
        field: DownloadedField,
        ids: &HashSet<i64>,
    ) -> AppResult<()> {
        let incoming: Vec<i64> = ids.iter().copied().collect();
        self.update_manifest(move |manifest| {
            let slot = match field {
                DownloadedField::Audio => &mut manifest.downloaded_audio_chapter_ids,
                DownloadedField::Comic => &mut manifest.downloaded_comic_chapter_ids,
            };
            let mut merged: HashSet<i64> = slot.iter().flatten().copied().collect();
            merged.extend(incoming);
            let mut sorted: Vec<i64> = merged.into_iter().collect();
            sorted.sort_unstable();
            *slot = Some(sorted);
        })
        .await
    }
}

/// 通知前端作品信息已保存、准备进入章节下载。
pub(super) fn announce_started(context: &JobContext<'_>) {
    context.announce(1, "作品信息已保存，准备下载", true);
}

/// 生成跳过章节的汇总提示。
///
/// # 参数
/// - `skipped`：被跳过的章节标题与失败原因。
/// - `label`：章节类型，用于提示里的「N 个 {label}未保存」。
pub(super) fn format_skipped(skipped: &[(String, String)], label: &str) -> String {
    let detail = skipped
        .iter()
        .take(SKIPPED_SUMMARY_LIMIT)
        .map(|(title, error)| format!("{title}（{error}）"))
        .collect::<Vec<_>>()
        .join("；");
    let remaining = skipped.len().saturating_sub(SKIPPED_SUMMARY_LIMIT);
    let suffix = (remaining > 0).then(|| format!("；其余 {remaining} 章"));
    format!(
        "{} 个 {label}未保存：{detail}{}。已成功章节已保存，可继续下载失败章节",
        skipped.len(),
        suffix.unwrap_or_default()
    )
}
