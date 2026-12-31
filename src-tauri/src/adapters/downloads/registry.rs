//! 下载任务的内存注册表、取消标记、运行代数与持久化快照。
//!
//! 任务表、恢复参数、取消标记和运行代数统一由单把互斥锁保护，保证创建、暂停、恢复、
//! 结束与快照生成严格原子；旧运行代数退出时不得覆盖已恢复的新运行状态。

use crate::adapters::storage::{read_job_snapshot, write_job_snapshot};
use crate::domain::download::{DownloadJob, DownloadSpec, JobSnapshot, JobStatus, MediaKind};
use crate::domain::error::{AppError, AppResult};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager};

/// 进程内任务编号单调序号，避免同毫秒创建同书任务时发生编号碰撞。
static JOB_SEQUENCE: AtomicU64 = AtomicU64::new(1);
/// 全局单调运行代数，用于区分同一任务的历次启动与恢复。
static RUN_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// 由单把互斥锁保护的全部任务状态。
#[derive(Default)]
struct RegistryInner {
    /// 以任务编号为键的公开任务状态。
    jobs: HashMap<String, DownloadJob>,
    /// 以任务编号为键的私有恢复参数。
    specs: HashMap<String, DownloadSpec>,
    /// 以任务编号为键的当前活跃运行取消标记。
    cancellations: HashMap<String, Arc<AtomicBool>>,
    /// 每个任务当前活跃执行的单调代数。
    run_ids: HashMap<String, u64>,
}

/// 进程内下载任务状态与按书籍目录隔离的异步写锁。
#[derive(Default)]
pub(crate) struct DownloadState {
    /// 任务、恢复参数、取消标记与运行代数的统一锁。
    inner: Mutex<RegistryInner>,
    /// 按规范化书籍目录路径索引的写锁，串行化同书文字/有声/漫画对清单与索引的更新。
    book_locks: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

impl DownloadState {
    fn lock(&self) -> AppResult<MutexGuard<'_, RegistryInner>> {
        self.inner
            .lock()
            .map_err(|_| AppError::internal("下载任务状态不可用"))
    }

    fn book_locks(&self) -> AppResult<MutexGuard<'_, HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> {
        self.book_locks
            .lock()
            .map_err(|_| AppError::internal("下载任务状态不可用"))
    }
}

/// 任务快照中的公开状态与私有恢复参数。
type SnapshotParts = (HashMap<String, DownloadJob>, HashMap<String, DownloadSpec>);

/// 创建下载任务并原子登记取消标记、恢复参数和运行代数。
///
/// # 参数
/// - `state`：进程内下载状态。
/// - `kind`：媒体类型。
/// - `novel_id`：作品编号。
/// - `source_id`：可选专辑或漫画来源编号。
/// - `source_path`：可选网页来源路径。
/// - `title`：任务展示名称。
/// - `chapter_ids`：待下载章节编号列表。
///
/// # 返回
/// 新建的任务快照、取消标记以及本次运行的唯一代数。
pub(super) fn create(
    state: &DownloadState,
    kind: MediaKind,
    novel_id: i64,
    source_id: Option<i64>,
    source_path: Option<String>,
    title: String,
    chapter_ids: Vec<i64>,
) -> AppResult<(DownloadJob, Arc<AtomicBool>, u64)> {
    let milliseconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| AppError::internal("系统时间无效"))?
        .as_millis();
    let seq = JOB_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let id = format!("{milliseconds}-{seq:06}-{novel_id}");
    let run_id = RUN_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let job = DownloadJob {
        id: id.clone(),
        title: title.clone(),
        kind,
        status: JobStatus::Queued,
        progress: 0,
        message: "等待开始".to_string(),
        file: None,
        novel_id: Some(novel_id),
    };
    let cancelled = Arc::new(AtomicBool::new(false));
    let spec = DownloadSpec {
        kind,
        novel_id,
        source_id,
        source_path,
        title,
        chapter_ids,
    };
    let mut inner = state.lock()?;
    inner.jobs.insert(id.clone(), job.clone());
    inner.cancellations.insert(id.clone(), cancelled.clone());
    inner.run_ids.insert(id.clone(), run_id);
    inner.specs.insert(id, spec);
    Ok((job, cancelled, run_id))
}

/// 仅当 `run_id` 仍为该任务当前活跃代数且未请求取消时更新状态，并返回更新后的任务副本。
///
/// 旧运行或在暂停收尾阶段的回调会被静默忽略，防止把已暂停状态覆写回 `Downloading`。
pub(super) fn update_for_run<F>(
    state: &DownloadState,
    job_id: &str,
    run_id: u64,
    update: F,
) -> Option<DownloadJob>
where
    F: FnOnce(&mut DownloadJob),
{
    let mut inner = state.lock().ok()?;
    if inner.run_ids.get(job_id) != Some(&run_id) {
        return None;
    }
    if inner
        .cancellations
        .get(job_id)
        .is_some_and(|flag| flag.load(Ordering::Acquire))
    {
        return None;
    }
    let job = inner.jobs.get_mut(job_id)?;
    update(job);
    Some(job.clone())
}

/// 读取指定任务的当前状态副本（不校验运行代数）。
pub(super) fn job_snapshot(state: &DownloadState, job_id: &str) -> Option<DownloadJob> {
    state.lock().ok()?.jobs.get(job_id).cloned()
}

/// 结束指定运行代数：校验代数仍为当前活跃项，清理取消标记与运行代数、更新任务状态并持久化。
///
/// 若任务已被重新恢复或删除，则忽略本次过期的结束回调。
pub(super) fn finish_run<F>(
    app: &tauri::AppHandle,
    state: &DownloadState,
    job_id: &str,
    run_id: u64,
    update: F,
) where
    F: FnOnce(&mut DownloadJob),
{
    let finalized = {
        let Ok(mut inner) = state.lock() else {
            return;
        };
        if inner.run_ids.get(job_id) != Some(&run_id) {
            return;
        }
        inner.cancellations.remove(job_id);
        inner.run_ids.remove(job_id);
        let updated_job = inner.jobs.get_mut(job_id).map(|job| {
            update(job);
            job.clone()
        });
        let snapshot = (inner.jobs.clone(), inner.specs.clone());
        (updated_job, snapshot)
    };
    let (updated_job, (jobs, specs)) = finalized;
    if let Some(job) = updated_job {
        let _ = app.emit("download-progress", job);
    }
    if let Err(error) = write_job_snapshot(app, &JobSnapshot { jobs, specs }) {
        log_error!("下载任务状态保存失败：{error}");
    }
}

/// 向渲染进程推送单个任务的进度事件，并按需广播书库刷新。
pub(super) fn emit_progress(app: &tauri::AppHandle, job: DownloadJob, with_library: bool) {
    if with_library {
        let _ = app.emit("download-progress", job.clone());
        let _ = app.emit("download-library-update", job);
    } else {
        let _ = app.emit("download-progress", job);
    }
}

/// 仅广播本地书库刷新事件。
pub(super) fn emit_library_update(app: &tauri::AppHandle, job: DownloadJob) {
    let _ = app.emit("download-library-update", job);
}

/// 回滚尚未启动的新建任务（用于初始快照落盘失败时避免残留僵尸任务）。
pub(super) fn rollback_created(state: &DownloadState, job_id: &str) {
    if let Ok(mut inner) = state.lock() {
        inner.jobs.remove(job_id);
        inner.specs.remove(job_id);
        inner.cancellations.remove(job_id);
        inner.run_ids.remove(job_id);
    }
}

/// 列出全部任务，并按编号从新到旧排序。
pub(super) fn list(state: &DownloadState) -> AppResult<Vec<DownloadJob>> {
    let inner = state.lock()?;
    let mut jobs = inner.jobs.values().cloned().collect::<Vec<_>>();
    jobs.sort_by(|left, right| right.id.cmp(&left.id));
    Ok(jobs)
}

/// 将当前任务和恢复参数写入磁盘快照。
pub(super) fn persist(app: &tauri::AppHandle, state: &DownloadState) -> AppResult<()> {
    let (jobs, specs) = snapshot(state)?;
    write_job_snapshot(app, &JobSnapshot { jobs, specs })
}

/// 在单把锁内克隆当前任务与恢复参数，保证快照一致性。
fn snapshot(state: &DownloadState) -> AppResult<SnapshotParts> {
    let inner = state.lock()?;
    Ok((inner.jobs.clone(), inner.specs.clone()))
}

/// 从磁盘恢复任务，并把中断中的任务标记为可继续的暂停状态。
pub(super) fn restore(app: &tauri::AppHandle) -> AppResult<()> {
    let mut persisted = read_job_snapshot(app)?;
    persisted
        .jobs
        .retain(|id, _| persisted.specs.contains_key(id));
    persisted
        .specs
        .retain(|id, _| persisted.jobs.contains_key(id));
    for job in persisted.jobs.values_mut() {
        if job.status.is_active() {
            job.status = JobStatus::Paused;
            job.message = "应用重启后已暂停，可继续下载".to_string();
        }
    }
    let state = app.state::<DownloadState>();
    let (jobs, specs) = {
        let mut inner = state.lock()?;
        inner.jobs = persisted.jobs;
        inner.specs = persisted.specs;
        inner.cancellations.clear();
        inner.run_ids.clear();
        (inner.jobs.clone(), inner.specs.clone())
    };
    write_job_snapshot(app, &JobSnapshot { jobs, specs })
}

/// 请求暂停任务并更新可展示状态。
///
/// 先在任务表中查找目标，确保重启恢复后尚未登记取消标记的任务也能正常响应。
pub(super) fn pause(
    app: &tauri::AppHandle,
    state: &DownloadState,
    job_id: &str,
) -> AppResult<DownloadJob> {
    let (result, jobs, specs) = {
        let mut inner = state.lock()?;
        if !inner.jobs.contains_key(job_id) {
            return Err(AppError::not_found("下载任务不存在"));
        }
        if let Some(cancellation) = inner.cancellations.get(job_id) {
            cancellation.store(true, Ordering::Release);
        }
        let job = inner
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| AppError::not_found("下载任务不存在"))?;
        if job.status.is_active() {
            job.status = JobStatus::Paused;
            job.message = "正在暂停下载".to_string();
        }
        let result = job.clone();
        (result, inner.jobs.clone(), inner.specs.clone())
    };
    write_job_snapshot(app, &JobSnapshot { jobs, specs })?;
    Ok(result)
}

/// 在单锁内原子校验任务可恢复性、推进运行代数并生成新的取消标记。
///
/// 状态检查与置为 `Queued` 发生在同一临界区，彻底阻止并发双击触发双 Worker。
pub(super) fn prepare_resume(
    app: &tauri::AppHandle,
    state: &DownloadState,
    job_id: &str,
) -> AppResult<(DownloadJob, DownloadSpec, Arc<AtomicBool>, u64)> {
    let (previous_job, updated_job, spec, cancelled, run_id, jobs, specs) = {
        let mut inner = state.lock()?;
        let status = inner
            .jobs
            .get(job_id)
            .map(|job| job.status)
            .ok_or_else(|| AppError::not_found("下载任务不存在"))?;
        if status != JobStatus::Paused {
            return Err(AppError::invalid_input("只有已暂停的任务可以继续"));
        }
        if inner.cancellations.contains_key(job_id) {
            return Err(AppError::invalid_input("任务正在暂停中，请稍后再继续"));
        }
        let spec = inner
            .specs
            .get(job_id)
            .cloned()
            .ok_or_else(|| AppError::not_found("任务参数已过期，无法继续下载"))?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let run_id = RUN_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        inner
            .cancellations
            .insert(job_id.to_string(), cancelled.clone());
        inner.run_ids.insert(job_id.to_string(), run_id);
        let job = inner
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| AppError::not_found("下载任务不存在"))?;
        let previous_job = job.clone();
        job.status = JobStatus::Queued;
        job.message = "等待继续".to_string();
        let updated_job = job.clone();
        (
            previous_job,
            updated_job,
            spec,
            cancelled,
            run_id,
            inner.jobs.clone(),
            inner.specs.clone(),
        )
    };
    if let Err(error) = write_job_snapshot(app, &JobSnapshot { jobs, specs }) {
        if let Ok(mut inner) = state.lock() {
            if inner.run_ids.get(job_id) == Some(&run_id) {
                inner.cancellations.remove(job_id);
                inner.run_ids.remove(job_id);
                inner.jobs.insert(job_id.to_string(), previous_job);
            }
        }
        return Err(error);
    }
    Ok((updated_job, spec, cancelled, run_id))
}

/// 删除任务、恢复参数、运行代数和取消标记。
pub(super) fn delete(app: &tauri::AppHandle, state: &DownloadState, job_id: &str) -> AppResult<()> {
    let (jobs, specs) = {
        let mut inner = state.lock()?;
        if let Some(cancellation) = inner.cancellations.remove(job_id) {
            cancellation.store(true, Ordering::Release);
        }
        inner.run_ids.remove(job_id);
        if inner.jobs.remove(job_id).is_none() {
            return Err(AppError::not_found("下载任务不存在"));
        }
        inner.specs.remove(job_id);
        (inner.jobs.clone(), inner.specs.clone())
    };
    write_job_snapshot(app, &JobSnapshot { jobs, specs })
}

/// 按规范化书籍目录路径获取共享的异步写锁。
///
/// 文字、有声和漫画下载共用同一套目录级写锁，避免并发下载同一本书时互相覆盖
/// `.novel-flow.json` 或章节索引。
///
/// # 参数
/// - `state`：进程内下载状态。
/// - `directory`：书籍根目录路径。
pub(super) fn book_lock(
    state: &DownloadState,
    directory: &Path,
) -> AppResult<Arc<tokio::sync::Mutex<()>>> {
    let key = directory
        .canonicalize()
        .unwrap_or_else(|_| directory.to_path_buf());
    Ok(state
        .book_locks()?
        .entry(key)
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone())
}
