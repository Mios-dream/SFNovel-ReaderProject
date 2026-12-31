//! 下载任务的后台执行器与动态并发槽位池。
//!
//! 本模块负责并发限流、取消检查、统一进度发布与收尾落盘，并将具体任务分派给
//! 文字、有声或漫画执行器。

mod assets;
mod audio;
mod comic;
mod prepare;
mod text;

use crate::adapters::downloads::registry;
use crate::adapters::downloads::DownloadState;
use crate::domain::download::{DownloadSpec, JobStatus, MediaKind};
use crate::domain::error::{AppError, AppResult};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::Manager;
use tokio::sync::Notify;

/// 并发上限的硬上限。
const MAX_SLOTS: usize = 4;

/// 并发槽位计数状态。
struct SlotState {
    /// 当前已占用的执行槽位数。
    active: usize,
    /// 当前允许的最大并发数（范围 `1..=MAX_SLOTS`）。
    limit: usize,
}

/// 动态可调的下载并发槽位池。
///
/// 显式维护 `active` 与 `limit`，避免动态调低再调高并发上限时出现信号量许可泄漏或
/// 超发。调低上限后正在执行的任务会正常释放，但新任务在 `active < limit` 前不会放行。
struct SlotPool {
    state: Mutex<SlotState>,
    notify: Notify,
}

/// 占用一个下载执行槽位的守卫；离开作用域时归还槽位并唤醒等待者。
struct SlotPermit {
    pool: Arc<SlotPool>,
}

impl SlotPool {
    /// 创建指定初始并发上限的槽位池。
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(SlotState {
                active: 0,
                limit: limit.clamp(1, MAX_SLOTS),
            }),
            notify: Notify::new(),
        })
    }

    /// 调整并发上限；上限增大时唤醒等待中的任务。
    fn set_limit(&self, max_concurrent: u8) {
        let desired = usize::from(max_concurrent.clamp(1, MAX_SLOTS as u8));
        let increased = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let previous = state.limit;
            state.limit = desired;
            desired > previous
        };
        if increased {
            self.notify.notify_waiters();
        }
    }

    /// 唤醒正在等待槽位的任务（例如任务在排队期间被暂停或删除）。
    fn wake_waiters(&self) {
        self.notify.notify_waiters();
    }

    /// 等待并获取一个并发槽位；若等待前后任务已被取消，则不占用槽位并返回 `None`。
    async fn acquire(self: &Arc<Self>, cancelled: &AtomicBool) -> Option<SlotPermit> {
        loop {
            // 先 pin 并显式 enable 注册到等待队列，再检查取消与计数，避免丢唤醒竞态。
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if cancelled.load(Ordering::Acquire) {
                return None;
            }
            {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if state.active < state.limit {
                    state.active += 1;
                    return Some(SlotPermit {
                        pool: Arc::clone(self),
                    });
                }
            }
            notified.await;
        }
    }

    /// 等待指定时长，期间若任务被取消并触发唤醒则立即提前返回。
    async fn wait_or_cancelled(&self, duration: std::time::Duration, cancelled: &AtomicBool) {
        let deadline = tokio::time::Instant::now() + duration;
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if cancelled.load(Ordering::Acquire) {
                return;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return;
            }
        }
    }

    #[cfg(test)]
    fn active_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .active
    }
}

impl Drop for SlotPermit {
    fn drop(&mut self) {
        {
            let mut state = self
                .pool
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.active = state.active.saturating_sub(1);
        }
        self.pool.notify.notify_waiters();
    }
}

/// 全进程共享的下载并发槽位池。
static DOWNLOAD_SLOTS: OnceLock<Arc<SlotPool>> = OnceLock::new();

fn slots() -> &'static Arc<SlotPool> {
    DOWNLOAD_SLOTS.get_or_init(|| SlotPool::new(MAX_SLOTS))
}

/// 更新下载任务并发上限。
///
/// # 参数
/// - `max_concurrent`：用户设置的最大并发下载任务数（将被钳位至 `1..=4`）。
pub(crate) fn configure_concurrency(max_concurrent: u8) {
    slots().set_limit(max_concurrent);
}

/// 唤醒排队等待槽位的任务，使其尽快响应暂停或删除。
pub(super) fn wake_waiters() {
    slots().wake_waiters();
}

/// 单个后台下载任务共享的运行时句柄与进度发布入口。
#[derive(Clone, Copy)]
pub(super) struct JobContext<'a> {
    /// 用于访问共享状态、事件和文件系统。
    pub(super) app: &'a tauri::AppHandle,
    /// 下载任务注册表。
    pub(super) state: &'a DownloadState,
    /// 当前后台任务的唯一标识。
    pub(super) job_id: &'a str,
    /// 当前运行的单调代数，防止旧任务覆写恢复后的状态。
    pub(super) run_id: u64,
    /// 任务取消标记。
    pub(super) cancelled: &'a AtomicBool,
}

impl JobContext<'_> {
    /// 判断当前运行是否已被请求暂停或删除。
    pub(super) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// 校验当前运行仍处于活跃态；已取消时返回 `AppError::cancelled`。
    pub(super) fn ensure_active(&self) -> AppResult<()> {
        if self.is_cancelled() {
            Err(AppError::cancelled("下载已暂停"))
        } else {
            Ok(())
        }
    }

    /// 更新任务为下载中状态、进度和文案，并向渲染进程广播。
    ///
    /// # 参数
    /// - `progress`：当前百分比进度（0–100）。
    /// - `message`：展示给用户的进度说明。
    /// - `with_library`：是否同时通知刷新本地书库。
    pub(super) fn announce(&self, progress: u8, message: &str, with_library: bool) {
        if let Some(job) = registry::update_for_run(self.state, self.job_id, self.run_id, |job| {
            job.status = JobStatus::Downloading;
            job.progress = progress;
            job.message = message.to_string();
        }) {
            registry::emit_progress(self.app, job, with_library);
        }
    }

    /// 推送单章开始处理进度（统一单调区间 `2..=96`）。
    ///
    /// # 参数
    /// - `index`：当前章节在计划中的 0 基下标。
    /// - `total`：计划总章节数（必须大于 0）。
    /// - `verb`：动作前缀，例如 `"正在读取"` 或 `"正在下载"`。
    /// - `chapter_title`：章节标题。
    pub(super) fn announce_step(
        &self,
        index: usize,
        total: usize,
        verb: &str,
        chapter_title: &str,
    ) {
        let progress = 2 + ((index * 94) / total.max(1)) as u8;
        self.announce(progress, &format!("{verb}：{chapter_title}"), false);
    }

    /// 推送单章完成进度（统一单调区间 `2..=96`）。
    ///
    /// # 参数
    /// - `index`：当前章节在计划中的 0 基下标。
    /// - `total`：计划总章节数（必须大于 0）。
    /// - `chapter_title`：章节标题。
    /// - `with_library`：本地书库内容是否产生变更。
    pub(super) fn announce_finished(
        &self,
        index: usize,
        total: usize,
        chapter_title: &str,
        with_library: bool,
    ) {
        let progress = 2 + (((index + 1) * 94) / total.max(1)) as u8;
        self.announce(progress, &format!("已完成：{chapter_title}"), with_library);
    }

    /// 只更新提示文案，不改变任务状态与进度。
    pub(super) fn notify(&self, message: &str) {
        if let Some(job) = registry::update_for_run(self.state, self.job_id, self.run_id, |job| {
            job.message = message.to_string();
        }) {
            registry::emit_progress(self.app, job, false);
        }
    }

    /// 广播书库已更新事件（用于暂停或异常中止前刚刷盘的缓冲章节）。
    pub(super) fn emit_library_update(&self) {
        if let Some(job) = registry::job_snapshot(self.state, self.job_id) {
            registry::emit_library_update(self.app, job);
        }
    }

    /// 按设置的请求间隔等待；间隔为 0 或任务已取消时立即返回，暂停时可被提前唤醒。
    pub(super) async fn wait_interval(&self, interval_ms: u64) {
        if interval_ms == 0 || self.is_cancelled() {
            return;
        }
        slots()
            .wait_or_cancelled(std::time::Duration::from_millis(interval_ms), self.cancelled)
            .await;
    }
}

/// 写入任务最终状态并持久化，三类下载共用同一套状态机与运行代数校验。
fn finish(
    context: &JobContext<'_>,
    result: AppResult<String>,
    done_message: &str,
    expose_file: bool,
) {
    let JobContext {
        app,
        state,
        job_id,
        run_id,
        cancelled,
    } = *context;
    registry::finish_run(app, state, job_id, run_id, |job| match result {
        Ok(file) => {
            job.status = JobStatus::Done;
            job.progress = 100;
            job.message = done_message.to_string();
            if expose_file {
                job.file = Some(file);
            }
        }
        Err(error) if error.is_cancelled() || cancelled.load(Ordering::Relaxed) => {
            job.status = JobStatus::Paused;
            job.message = "已暂停，可继续下载".to_string();
        }
        Err(error) => {
            job.status = JobStatus::Error;
            job.message = error.to_string();
        }
    });
}

/// 在取得并发槽位后执行单个下载任务，并在取槽前后统一检查取消状态与收尾落盘。
fn spawn_with_slot<F, Fut>(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    cancelled: Arc<AtomicBool>,
    done_message: &'static str,
    expose_file: bool,
    task: F,
) where
    F: FnOnce(tauri::AppHandle, String, u64, Arc<AtomicBool>) -> Fut + Send + 'static,
    Fut: Future<Output = AppResult<String>> + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        let state = app.state::<DownloadState>();
        let context = JobContext {
            app: &app,
            state: state.inner(),
            job_id: &job_id,
            run_id,
            cancelled: cancelled.as_ref(),
        };
        let Some(_slot) = slots().acquire(&cancelled).await else {
            finish(
                &context,
                Err(AppError::cancelled("下载已暂停")),
                done_message,
                expose_file,
            );
            return;
        };
        if context.is_cancelled() {
            finish(
                &context,
                Err(AppError::cancelled("下载已暂停")),
                done_message,
                expose_file,
            );
            return;
        }
        let result = task(app.clone(), job_id.clone(), run_id, Arc::clone(&cancelled)).await;
        finish(&context, result, done_message, expose_file);
    });
}

/// 启动文字章节下载任务。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `job_id`：任务唯一标识。
/// - `run_id`：当前运行代数。
/// - `novel_id`：小说编号。
/// - `title`：本地目录与展示名称。
/// - `chapter_ids`：待下载章节编号。
/// - `cancelled`：任务取消标记。
pub(super) fn spawn_text(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    novel_id: i64,
    title: String,
    chapter_ids: Vec<i64>,
    cancelled: Arc<AtomicBool>,
) {
    spawn_with_slot(
        app,
        job_id,
        run_id,
        cancelled,
        "文本章节下载完成",
        false,
        move |app, job_id, run_id, cancelled| async move {
            text::run(app, job_id, run_id, novel_id, title, chapter_ids, cancelled).await
        },
    );
}

/// 启动有声章节下载任务。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `job_id`：任务唯一标识。
/// - `run_id`：当前运行代数。
/// - `novel_id`：小说编号。
/// - `album_id`：可选的有声专辑编号。
/// - `title`：本地目录与展示名称。
/// - `chapter_ids`：待下载章节编号。
/// - `cancelled`：任务取消标记。
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_audio(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    novel_id: i64,
    album_id: Option<i64>,
    title: String,
    chapter_ids: Vec<i64>,
    cancelled: Arc<AtomicBool>,
) {
    spawn_with_slot(
        app,
        job_id,
        run_id,
        cancelled,
        "有声章节下载完成",
        true,
        move |app, job_id, run_id, cancelled| async move {
            audio::run(
                app,
                job_id,
                run_id,
                novel_id,
                album_id,
                title,
                chapter_ids,
                cancelled,
            )
            .await
        },
    );
}

/// 启动漫画章节下载任务。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `job_id`：任务唯一标识。
/// - `run_id`：当前运行代数。
/// - `comic_id`：漫画编号。
/// - `source_path`：可选的网页来源路径。
/// - `title`：本地目录与展示名称。
/// - `chapter_ids`：待下载章节编号。
/// - `cancelled`：任务取消标记。
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_comic(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    comic_id: i64,
    source_path: Option<String>,
    title: String,
    chapter_ids: Vec<i64>,
    cancelled: Arc<AtomicBool>,
) {
    spawn_with_slot(
        app,
        job_id,
        run_id,
        cancelled,
        "漫画章节下载完成",
        true,
        move |app, job_id, run_id, cancelled| async move {
            comic::run(
                app,
                job_id,
                run_id,
                comic_id,
                source_path,
                title,
                chapter_ids,
                cancelled,
            )
            .await
        },
    );
}

/// 根据持久化参数重新分派下载任务。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `job_id`：任务唯一标识。
/// - `run_id`：新恢复的运行代数。
/// - `spec`：任务类型、来源和章节参数。
/// - `cancelled`：新的任务取消标记。
pub(super) fn spawn_from_spec(
    app: tauri::AppHandle,
    job_id: String,
    run_id: u64,
    spec: DownloadSpec,
    cancelled: Arc<AtomicBool>,
) {
    match spec.kind {
        MediaKind::Audio => spawn_audio(
            app,
            job_id,
            run_id,
            spec.novel_id,
            spec.source_id,
            spec.title,
            spec.chapter_ids,
            cancelled,
        ),
        MediaKind::Comic => spawn_comic(
            app,
            job_id,
            run_id,
            spec.source_id.unwrap_or(spec.novel_id),
            spec.source_path,
            spec.title,
            spec.chapter_ids,
            cancelled,
        ),
        MediaKind::Text => spawn_text(
            app,
            job_id,
            run_id,
            spec.novel_id,
            spec.title,
            spec.chapter_ids,
            cancelled,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::SlotPool;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn slot_pool_limit_down_and_up_never_leaks_or_exceeds_limit() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("构建单线程异步运行时");
        runtime.block_on(async {
            let pool = SlotPool::new(4);
            let cancelled = AtomicBool::new(false);

            let p1 = pool.acquire(&cancelled).await.expect("槽位 1");
            let p2 = pool.acquire(&cancelled).await.expect("槽位 2");
            let p3 = pool.acquire(&cancelled).await.expect("槽位 3");
            let p4 = pool.acquire(&cancelled).await.expect("槽位 4");
            assert_eq!(pool.active_count(), 4);

            // 运行中将上限调低至 1，再立即调高回 4：不得泄漏或超发槽位。
            pool.set_limit(1);
            drop(p1);
            assert_eq!(pool.active_count(), 3);
            let blocked = tokio::time::timeout(
                Duration::from_millis(20),
                pool.acquire(&cancelled),
            )
            .await;
            assert!(blocked.is_err(), "活跃数仍高于新上限 1 时不得放行");

            pool.set_limit(4);
            let p5 = pool.acquire(&cancelled).await.expect("上限恢复为 4 后可再取 1 个槽位");
            assert_eq!(pool.active_count(), 4);
            let overflow = tokio::time::timeout(
                Duration::from_millis(20),
                pool.acquire(&cancelled),
            )
            .await;
            assert!(overflow.is_err(), "达到上限 4 后不得超发第 5 个槽位");

            drop((p2, p3, p4, p5));
            assert_eq!(pool.active_count(), 0, "全部守卫释放后活跃数应归零");
        });
    }

    #[test]
    fn slot_pool_wakes_cancelled_waiter_without_acquiring() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("构建单线程异步运行时");
        runtime.block_on(async {
            let pool = SlotPool::new(1);
            let holder_cancelled = AtomicBool::new(false);
            let _held = pool.acquire(&holder_cancelled).await.expect("占用唯一槽位");

            let waiter_cancelled = Arc::new(AtomicBool::new(false));
            let pool_clone = Arc::clone(&pool);
            let cancelled_clone = Arc::clone(&waiter_cancelled);
            let handle = tokio::spawn(async move { pool_clone.acquire(&cancelled_clone).await });

            tokio::task::yield_now().await;
            waiter_cancelled.store(true, Ordering::Release);
            pool.wake_waiters();

            let acquired = tokio::time::timeout(Duration::from_millis(100), handle)
                .await
                .expect("等待任务不得因丢唤醒卡死")
                .expect("等待任务完成");
            assert!(acquired.is_none(), "排队中被取消的任务不得占用槽位");
            assert_eq!(pool.active_count(), 1);
        });
    }

    #[test]
    fn slot_pool_enable_prevents_lost_wakeup_before_await() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("构建单线程异步运行时");
        runtime.block_on(async {
            let pool = SlotPool::new(1);
            let cancelled = AtomicBool::new(false);
            let held = pool.acquire(&cancelled).await.expect("占用唯一槽位");

            // 模拟“enable 注册后、尚未 await 前释放槽位”的顺序，验证通知不丢失。
            let mut acquire_fut = Box::pin(pool.acquire(&cancelled));
            assert!(
                tokio::time::timeout(Duration::from_millis(5), &mut acquire_fut)
                    .await
                    .is_err()
            );
            drop(held);
            let permit = tokio::time::timeout(Duration::from_millis(100), acquire_fut)
                .await
                .expect("释放槽位后应立即唤醒")
                .expect("应成功取得槽位");
            assert_eq!(pool.active_count(), 1);
            drop(permit);
            assert_eq!(pool.active_count(), 0);
        });
    }
}
