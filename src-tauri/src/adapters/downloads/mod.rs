//! 下载任务的 Tauri 适配器。

mod engine;
mod registry;

use crate::adapters::sfacg::source::SfSource;
use crate::adapters::storage::NativeStorage;
use crate::application::ports::{DownloadGateway, LibraryStore, RemoteGateway};
use crate::domain::download::{DownloadJob, MediaKind};
use crate::domain::error::{AppError, AppResult};
use crate::domain::ids::NovelId;
use async_trait::async_trait;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::Manager;

pub(crate) use registry::DownloadState;

/// 同步下载最多同时运行的任务数。
pub(crate) fn configure_concurrency(max_concurrent: u8) {
    engine::configure_concurrency(max_concurrent);
}

/// 无状态网关；实际任务保存在 Tauri 管理的 `DownloadState` 中。
pub(crate) struct NativeDownloadGateway {
    /// 访问下载状态、存储目录和事件系统的应用句柄。
    app: tauri::AppHandle,
}

impl NativeDownloadGateway {
    /// 创建原生下载网关。
    ///
    /// # 参数
    /// - `app`：Tauri 应用句柄。
    pub(crate) fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }

    /// 取得 Tauri 管理的下载共享状态。
    fn state(&self) -> tauri::State<'_, DownloadState> {
        self.app.state::<DownloadState>()
    }

    /// 确保下载目标存储当前可写。
    ///
    /// # 错误
    /// 外部存储权限不可用或平台查询失败时返回错误。
    async fn ensure_storage(&self) -> AppResult<()> {
        let storage = NativeStorage::new(self.app.clone());
        if storage.ensure_external_storage_access().await? {
            Ok(())
        } else {
            Err(AppError::permission_denied(
                "外部存储不可用，请授权或在设置中切换为内部存储",
            ))
        }
    }

    /// 创建任务、取消标记、运行代数和恢复参数，并持久化初始状态。
    ///
    /// # 参数
    /// - `kind`：媒体类型。
    /// - `novel_id`：作品编号。
    /// - `source_id`：可选的专辑或漫画来源编号。
    /// - `source_path`：可选的网页来源路径。
    /// - `title`：任务展示名称。
    /// - `chapter_ids`：待下载章节编号。
    ///
    /// # 错误
    /// 任务注册或快照持久化失败时返回错误。
    fn enqueue(
        &self,
        kind: MediaKind,
        novel_id: i64,
        source_id: Option<i64>,
        source_path: Option<String>,
        title: String,
        chapter_ids: Vec<i64>,
    ) -> AppResult<(DownloadJob, Arc<AtomicBool>, u64)> {
        let state = self.state();
        let created = registry::create(
            &state,
            kind,
            novel_id,
            source_id,
            source_path,
            title,
            chapter_ids,
        )?;
        if let Err(error) = registry::persist(&self.app, &state) {
            registry::rollback_created(&state, &created.0.id);
            return Err(error);
        }
        Ok(created)
    }
}

#[async_trait]
impl DownloadGateway for NativeDownloadGateway {
    /// 创建文字下载任务并启动后台执行器。
    async fn create_text(
        &self,
        novel_id: NovelId,
        title: String,
        chapter_ids: Vec<i64>,
    ) -> AppResult<DownloadJob> {
        self.ensure_storage().await?;
        let novel_id = novel_id.get();
        let (job, cancelled, run_id) = self.enqueue(
            MediaKind::Text,
            novel_id,
            None,
            None,
            title,
            chapter_ids.clone(),
        )?;
        engine::spawn_text(
            self.app.clone(),
            job.id.clone(),
            run_id,
            novel_id,
            job.title.clone(),
            chapter_ids,
            cancelled,
        );
        Ok(job)
    }

    /// 创建有声下载任务并解析专辑编号。
    ///
    /// # 错误
    /// 有声会话不可用、专辑无法解析或任务创建失败时返回错误。
    async fn create_audio(
        &self,
        novel_id: NovelId,
        album_id: Option<i64>,
        title: String,
        chapter_ids: Vec<i64>,
    ) -> AppResult<DownloadJob> {
        self.ensure_storage().await?;
        let source = SfSource::connect(&self.app).await?;
        source.ensure_audio_access()?;
        let album_id = match album_id {
            Some(album_id) => album_id,
            None => source.audio_album_id(novel_id, Some(&title)).await?,
        };
        let novel_id = novel_id.get();
        let (job, cancelled, run_id) = self.enqueue(
            MediaKind::Audio,
            novel_id,
            Some(album_id),
            None,
            title,
            chapter_ids.clone(),
        )?;
        engine::spawn_audio(
            self.app.clone(),
            job.id.clone(),
            run_id,
            novel_id,
            Some(album_id),
            job.title.clone(),
            chapter_ids,
            cancelled,
        );
        Ok(job)
    }

    /// 创建漫画下载任务并启动后台执行器。
    async fn create_comic(
        &self,
        comic_id: i64,
        source_path: Option<String>,
        title: String,
        chapter_ids: Vec<i64>,
    ) -> AppResult<DownloadJob> {
        self.ensure_storage().await?;
        let (job, cancelled, run_id) = self.enqueue(
            MediaKind::Comic,
            comic_id,
            Some(comic_id),
            source_path.clone(),
            title,
            chapter_ids.clone(),
        )?;
        engine::spawn_comic(
            self.app.clone(),
            job.id.clone(),
            run_id,
            comic_id,
            source_path,
            job.title.clone(),
            chapter_ids,
            cancelled,
        );
        Ok(job)
    }

    /// 列出全部下载任务。
    fn list(&self) -> AppResult<Vec<DownloadJob>> {
        registry::list(&self.state())
    }

    /// 请求暂停任务、唤醒排队等待者并持久化状态。
    fn pause(&self, job_id: &str) -> AppResult<DownloadJob> {
        let state = self.state();
        let job = registry::pause(&self.app, &state, job_id)?;
        engine::wake_waiters();
        Ok(job)
    }

    /// 恢复已暂停任务并重新启动对应媒体执行器。
    fn resume(&self, job_id: &str) -> AppResult<DownloadJob> {
        let state = self.state();
        let (job, spec, cancelled, run_id) = registry::prepare_resume(&self.app, &state, job_id)?;
        engine::spawn_from_spec(self.app.clone(), job.id.clone(), run_id, spec, cancelled);
        Ok(job)
    }

    /// 删除任务及恢复参数，并唤醒排队等待者。
    fn delete(&self, job_id: &str) -> AppResult<()> {
        registry::delete(&self.app, &self.state(), job_id)?;
        engine::wake_waiters();
        Ok(())
    }

    /// 从磁盘快照恢复任务列表。
    fn restore(&self) -> AppResult<()> {
        registry::restore(&self.app)
    }
}
