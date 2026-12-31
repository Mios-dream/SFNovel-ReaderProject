//! 有声章节下载流程。
//!
//! 与文字、漫画下载保持同一结构：准备目录与作品信息、拉取目录筛出章节、
//! 逐章流式落盘并原子刷新播放列表、汇总结果。

use super::assets::enrich_audio_metadata;
use super::prepare::{announce_started, format_skipped, prepare_book, BookSetup, DownloadedField};
use super::JobContext;
use crate::adapters::downloads::DownloadState;
use crate::adapters::sfacg::source::SfSource;
use crate::adapters::storage::{
    commit_file, ensure_parent_dir, replace_file, safe_library_name, temporary_path,
};
use crate::application::ports::RemoteGateway;
use crate::domain::catalog::AudioChapter;
use crate::domain::error::{AppError, AppResult};
use crate::domain::ids::{validate_album_id, NovelId};
use crate::domain::library::WorkMetadata;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::Manager;

/// 播放列表文件名。
const PLAYLIST_NAME: &str = "有声目录.m3u8";
/// 单章音频流式下载的总超时时间，避免大体积音频触发 15 秒默认超时。
const AUDIO_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// 清理章节标题并限制为可安全用于文件名的长度。
///
/// # 参数
/// - `value`：上游章节标题。
fn safe_audio_name(value: &str) -> String {
    safe_library_name(value).chars().take(100).collect()
}

/// 清理 M3U `#EXTINF` 中的换行和控制字符，防止注入伪造播放条目。
///
/// # 参数
/// - `value`：分卷名或章节标题。
fn sanitize_m3u_label(value: &str) -> String {
    value
        .chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .collect::<String>()
        .trim()
        .to_string()
}

/// 使用 App 凭证流式下载有声章节到同目录临时文件并原子替换目标。
///
/// 边接收分片边写盘，不把整首 MP3 双份缓冲在内存中；任一分片间隙检测到取消或错误均清理临时文件。
async fn stream_audio_to_file(
    source: &SfSource,
    url: &str,
    referer: &str,
    target: &Path,
    cancelled: &AtomicBool,
) -> AppResult<()> {
    let mut response = source
        .audio_asset_request(url, referer, "audio/mpeg,*/*;q=0.8")?
        .timeout(AUDIO_DOWNLOAD_TIMEOUT)
        .send()
        .await
        .map_err(|error| AppError::upstream(format!("无法下载有声章节：{error}")))?
        .error_for_status()
        .map_err(|error| AppError::upstream(format!("有声章节下载被拒绝：{error}")))?;

    ensure_parent_dir(target, "有声章节")?;
    let temporary = temporary_path(target);
    let write_result: AppResult<u64> = async {
        let file = File::create(&temporary)
            .map_err(|error| AppError::storage(format!("无法创建有声章节文件：{error}")))?;
        let mut writer = BufWriter::new(file);
        let mut written_bytes = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| AppError::upstream(format!("无法读取有声章节：{error}")))?
        {
            if cancelled.load(Ordering::Relaxed) {
                return Err(AppError::cancelled("下载已暂停"));
            }
            writer
                .write_all(&chunk)
                .map_err(|error| AppError::storage(format!("无法写入有声章节：{error}")))?;
            written_bytes += chunk.len() as u64;
        }
        writer
            .flush()
            .map_err(|error| AppError::storage(format!("无法刷新有声章节：{error}")))?;
        let file = writer
            .into_inner()
            .map_err(|error| AppError::storage(format!("无法刷新有声章节：{error}")))?;
        tokio::task::spawn_blocking(move || {
            file.sync_all()
                .map_err(|error| AppError::storage(format!("无法刷新有声章节：{error}")))
        })
        .await
        .map_err(|error| AppError::storage(format!("刷新有声章节意外中断：{error}")))??;
        Ok(written_bytes)
    }
    .await;

    let written_bytes = match write_result {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
    };
    if written_bytes == 0 {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::upstream("有声章节内容为空"));
    }
    let target_owned = target.to_path_buf();
    let temp_owned = temporary.clone();
    tokio::task::spawn_blocking(move || commit_file(&temp_owned, &target_owned, "有声章节"))
        .await
        .map_err(|error| {
            let _ = fs::remove_file(&temporary);
            AppError::storage(format!("提交有声章节意外中断：{error}"))
        })?
}

/// 根据已存在的音频文件原子生成 M3U 播放列表。
///
/// # 参数
/// - `audio_directory`：有声文件目录。
/// - `catalog`：有声目录，用于保持播放顺序。
///
/// # 错误
/// 播放列表写入失败时返回错误消息。
fn persist_audio_playlist(audio_directory: &Path, catalog: &[AudioChapter]) -> AppResult<()> {
    let mut playlist = vec!["#EXTM3U".to_string()];
    for (index, chapter) in catalog.iter().enumerate() {
        let file_name = format!("{:03} - {}.mp3", index + 1, safe_audio_name(&chapter.title));
        if audio_directory.join(&file_name).is_file() {
            let volume = sanitize_m3u_label(&chapter.volume);
            let title = sanitize_m3u_label(&chapter.title);
            playlist.push(format!("#EXTINF:-1,{volume} - {title}"));
            playlist.push(file_name);
        }
    }
    let content = format!("{}\n", playlist.join("\n"));
    replace_file(
        &audio_directory.join(PLAYLIST_NAME),
        content.as_bytes(),
        "有声播放列表",
    )
}

/// 挑出选中章节在完整目录中的下标，保持播放顺序。
///
/// # 参数
/// - `catalog`：上游返回的完整有声目录。
/// - `selected`：用户勾选的章节编号集合。
fn select_indices(catalog: &[AudioChapter], selected: &HashSet<i64>) -> Vec<usize> {
    catalog
        .iter()
        .enumerate()
        .filter(|(_, chapter)| selected.contains(&chapter.id))
        .map(|(index, _)| index)
        .collect()
}

/// 单章音频的处理结局。
enum AudioChapterOutcome {
    /// 目标文件已存在，无需重新请求与节流等待。
    AlreadyPresent,
    /// 本轮新下载完成。
    Downloaded,
    /// 章节不可下载，已记录并跳过。
    Skipped,
}

/// 一次有声下载任务的运行时状态。
struct AudioDownload<'a> {
    context: JobContext<'a>,
    book: BookSetup,
    album_id: i64,
    /// 本地目录与展示名称。
    title: String,
    /// 专辑完整目录，用于保持播放顺序与文件名编号。
    catalog: Vec<AudioChapter>,
    /// 被跳过的章节及原因，任务结束时汇总成提示。
    skipped: Vec<(String, String)>,
}

impl<'a> AudioDownload<'a> {
    /// 阶段一：准备目录、写入专辑信息并补全元数据。
    ///
    /// # 错误
    /// 任务已取消、客户端创建、专辑定位、清单写入失败时返回错误；风控直接中止。
    async fn prepare(
        context: JobContext<'a>,
        novel_id: i64,
        album_id: Option<i64>,
        title: &str,
    ) -> AppResult<Self> {
        context.ensure_active()?;
        let book = prepare_book(context, title).await?;
        let novel_id = NovelId::new(novel_id)?;
        let album_id = match album_id {
            Some(album_id) => {
                validate_album_id(album_id)?;
                album_id
            }
            None => book.source.audio_album_id(novel_id, Some(title)).await?,
        };
        let title_owned = title.to_string();
        let novel_raw = novel_id.get();
        let mut audio_meta: WorkMetadata = book
            .update_manifest(move |manifest| {
                let audio = manifest.audio.get_or_insert_with(Default::default);
                audio.id = Some(album_id);
                audio.catalog_id = Some(novel_raw);
                audio.title = Some(title_owned);
                audio.author.get_or_insert_with(|| "未知作者".to_string());
                audio
                    .description
                    .get_or_insert_with(|| "暂无简介".to_string());
                audio.clone()
            })
            .await?;

        let enriched = enrich_audio_metadata(
            &book.source,
            &book.directory,
            &mut audio_meta,
            novel_raw,
            album_id,
        )
        .await;
        book.absorb_enrich_failure(enriched)?;
        book.update_manifest(move |manifest| {
            manifest.audio = Some(audio_meta);
        })
        .await?;

        announce_started(&context);
        Ok(Self {
            context,
            book,
            album_id,
            title: title.to_string(),
            catalog: Vec::new(),
            skipped: Vec::new(),
        })
    }

    /// 阶段二：拉取目录，返回选中章节在完整目录中的下标。
    ///
    /// # 错误
    /// 任务已取消、目录请求失败或没有任何匹配章节时返回错误。
    async fn plan(&mut self, chapter_ids: &[i64]) -> AppResult<Vec<usize>> {
        self.context.ensure_active()?;
        let (_catalog_title, catalog) = self
            .book
            .source
            .audio_catalog(self.album_id, Some(self.title.as_str()))
            .await?;
        let selected = chapter_ids.iter().copied().collect::<HashSet<_>>();
        let indices = select_indices(&catalog, &selected);
        if indices.is_empty() {
            return Err(AppError::invalid_input("没有可下载的有声章节"));
        }
        self.catalog = catalog;
        Ok(indices)
    }

    /// 阶段三：逐章下载，成功后原子刷新播放列表；已存在章节跳过网络与节流等待。
    async fn download(&mut self, indices: Vec<usize>) -> AppResult<usize> {
        let audio_directory = self.book.media_directory("audio", "有声")?;
        let mut downloaded = self.book.read_downloaded_ids(DownloadedField::Audio).await?;
        let total = indices.len();
        let mut playlist_dirty = !audio_directory.join(PLAYLIST_NAME).is_file();
        for (selected_index, catalog_index) in indices.into_iter().enumerate() {
            self.context.ensure_active()?;
            let chapter = self.catalog[catalog_index].clone();
            let file_name = format!(
                "{:03} - {}.mp3",
                catalog_index + 1,
                safe_audio_name(&chapter.title)
            );
            let target = audio_directory.join(&file_name);
            let outcome = if target.is_file() {
                AudioChapterOutcome::AlreadyPresent
            } else {
                self.context
                    .announce_step(selected_index, total, "正在下载", &chapter.title);
                self.save_chapter(&chapter, &target).await?
            };
            match outcome {
                AudioChapterOutcome::Skipped => continue,
                AudioChapterOutcome::AlreadyPresent => {
                    let newly_recorded = downloaded.insert(chapter.id);
                    if newly_recorded {
                        self.book
                            .save_downloaded_ids(DownloadedField::Audio, &downloaded)
                            .await?;
                        playlist_dirty = true;
                    }
                    self.context.announce_finished(
                        selected_index,
                        total,
                        &chapter.title,
                        newly_recorded,
                    );
                }
                AudioChapterOutcome::Downloaded => {
                    downloaded.insert(chapter.id);
                    self.book
                        .save_downloaded_ids(DownloadedField::Audio, &downloaded)
                        .await?;
                    self.refresh_playlist(&audio_directory).await?;
                    playlist_dirty = false;
                    self.context
                        .announce_finished(selected_index, total, &chapter.title, true);
                    self.context
                        .wait_interval(self.book.settings.request_interval_ms)
                        .await;
                }
            }
        }
        if playlist_dirty {
            self.refresh_playlist(&audio_directory).await?;
        }
        Ok(total)
    }

    /// 在书籍目录级写锁下刷新播放列表，避免并发写冲突。
    async fn refresh_playlist(&self, audio_directory: &Path) -> AppResult<()> {
        let _guard = self.book.book_lock.lock().await;
        let dir = audio_directory.to_path_buf();
        let catalog = self.catalog.clone();
        tokio::task::spawn_blocking(move || persist_audio_playlist(&dir, &catalog))
            .await
            .map_err(|error| AppError::storage(format!("写入有声播放列表意外中断：{error}")))?
    }

    /// 下载单章音频。
    async fn save_chapter(
        &mut self,
        chapter: &AudioChapter,
        target: &Path,
    ) -> AppResult<AudioChapterOutcome> {
        let audio_url = match self.book.source.audio_source(chapter.id).await {
            Ok(url) => url,
            Err(error) if error.is_risk_control() => return Err(error),
            Err(error) => {
                self.skip(chapter, error, "章节不可下载，已跳过");
                return Ok(AudioChapterOutcome::Skipped);
            }
        };
        let referer = format!("https://m.sfacg.com/a/{}/", chapter.id);
        match stream_audio_to_file(
            &self.book.source,
            &audio_url,
            &referer,
            target,
            self.context.cancelled,
        )
        .await
        {
            Ok(()) => Ok(AudioChapterOutcome::Downloaded),
            Err(error)
                if error.is_risk_control() || error.is_cancelled() || error.is_storage() =>
            {
                Err(error)
            }
            Err(error) => {
                self.skip(chapter, error, "章节音频下载失败，已跳过");
                Ok(AudioChapterOutcome::Skipped)
            }
        }
    }

    /// 记录被跳过的章节并更新提示文案。
    fn skip(&mut self, chapter: &AudioChapter, error: AppError, notice: &str) {
        log_warn!(
            "[sfacg] audio chapter skipped: chapter_id={}, title={}, error={error}",
            chapter.id,
            chapter.title
        );
        self.skipped.push((chapter.title.clone(), error.to_string()));
        self.context.notify(&format!("{notice}：{}", chapter.title));
    }

    /// 阶段四：汇总结果。
    fn into_result(self, total: usize) -> AppResult<String> {
        if self.skipped.len() == total {
            let (chapter_title, error) = &self.skipped[0];
            return Err(AppError::upstream(format!(
                "所有有声章节都不可下载：{chapter_title}（{error}）"
            )));
        }
        if self.skipped.is_empty() {
            return Ok(format!("audio/{PLAYLIST_NAME}"));
        }
        Err(AppError::upstream(format_skipped(&self.skipped, "有声章节")))
    }
}

/// 执行有声下载任务并返回最终结果（由调度层统一收尾）。
#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    novel_id: i64,
    album_id: Option<i64>,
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
    let mut task = AudioDownload::prepare(context, novel_id, album_id, &title).await?;
    let indices = task.plan(&chapter_ids).await?;
    let total = task.download(indices).await?;
    task.into_result(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一条有声目录章节。
    fn chapter(id: i64, title: &str) -> AudioChapter {
        AudioChapter {
            id,
            title: title.to_string(),
            volume: "第一卷".to_string(),
            is_vip: false,
            is_unlocked: true,
            need_fire_money: 0,
            origin_need_fire_money: 0,
        }
    }

    #[test]
    fn select_indices_keeps_playlist_order() {
        let catalog = vec![chapter(11, "第一章"), chapter(12, "第二章"), chapter(13, "第三章")];

        let indices = select_indices(&catalog, &[13, 11].into_iter().collect::<HashSet<_>>());

        assert_eq!(indices, vec![0, 2], "下标应按目录顺序返回，供播放列表编号使用");
    }

    #[test]
    fn sanitize_m3u_label_strips_newlines_and_control_characters() {
        assert_eq!(
            sanitize_m3u_label("第一卷\r\n#EXTINF:-1,伪造\x00标题"),
            "第一卷  #EXTINF:-1,伪造 标题"
        );
    }
}
