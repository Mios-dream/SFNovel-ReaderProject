//! 桌面端常驻 Python OCR worker。
//!
//! 负责隐藏控制台启动子进程、带超时地收发单行 JSON 协议、收集 stderr 尾部用于诊断，
//! 并在超时、协议损坏或应用退出时先通过关闭 stdin 优雅退出，超时再强杀整棵进程树。

use crate::adapters::ocr::format_ocr_novel_text;
use crate::domain::error::{AppError, AppResult};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};
use tauri::path::BaseDirectory;
use tauri::Manager;

/// 随应用发布的 OCR 识别模型资源路径。
const RECOGNITION_MODEL_RESOURCE: &str = "resources/ocr-models/PP-OCRv6_rec_small.onnx";
/// 单次 OCR 请求的最大等待时间，防止子进程卡死导致全局锁永久阻塞。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// 关闭 stdin 后等待子进程优雅退出（以便 PyInstaller 清理临时目录）的宽限时长。
const GRACEFUL_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(1500);
/// 保留的 stderr 尾部最大字节数，用于错误诊断。
const STDERR_TAIL_LIMIT: usize = 4096;

/// Windows 平台隐藏子进程控制台窗口标志。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 解析后的 OCR worker 与模型资源位置。
struct DesktopOcrResources {
    /// worker 可执行文件或开发环境脚本路径。
    worker: PathBuf,
    /// 识别模型路径。
    model: PathBuf,
    /// 是否使用随应用安装的二进制 worker。
    bundled: bool,
}

/// 桌面端整个应用共享的常驻 OCR worker。
pub(crate) struct DesktopOcrState {
    /// 可复用的常驻 worker；空闲时为 `None`。
    worker: Arc<Mutex<Option<PersistentOcrWorker>>>,
    /// 当前存活 OCR 子进程 PID（0 表示无子进程），用于在执行期间退出时非阻塞强杀。
    active_pid: Arc<AtomicU32>,
}

impl Default for DesktopOcrState {
    fn default() -> Self {
        Self {
            worker: Arc::new(Mutex::new(None)),
            active_pid: Arc::new(AtomicU32::new(0)),
        }
    }
}

impl Drop for DesktopOcrState {
    /// 托管状态释放时的兜底清理：终止常驻 OCR 子进程，不阻塞等待在途任务。
    fn drop(&mut self) {
        stop_state(&self.worker, &self.active_pid);
    }
}

/// 显式终止常驻 OCR worker，供应用退出回调（`RunEvent::Exit`）调用。
///
/// 空闲时优雅关闭 stdin 退出；若此刻正持有锁执行识别，则直接按 PID 终止进程树，
/// 避免主线程卡死等待最多 60 秒的识别超时。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
pub(super) fn shutdown(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<DesktopOcrState>() {
        stop_state(&state.worker, &state.active_pid);
    }
}

/// 非阻塞优先地停止 OCR worker。
fn stop_state(worker_lock: &Mutex<Option<PersistentOcrWorker>>, active_pid: &AtomicU32) {
    match worker_lock.try_lock() {
        Ok(mut worker) => {
            active_pid.store(0, Ordering::Release);
            if let Some(worker) = worker.take() {
                worker.stop();
            }
        }
        Err(TryLockError::WouldBlock) => {
            let pid = active_pid.swap(0, Ordering::AcqRel);
            if pid != 0 {
                kill_pid_tree(pid);
            }
        }
        Err(TryLockError::Poisoned(poisoned)) => {
            active_pid.store(0, Ordering::Release);
            let mut worker = poisoned.into_inner();
            if let Some(worker) = worker.take() {
                worker.stop();
            }
        }
    }
}

/// 常驻 OCR 子进程及其异步读行通道与 stderr 诊断缓冲。
struct PersistentOcrWorker {
    /// worker 可执行文件或开发环境脚本路径。
    worker: PathBuf,
    /// 识别模型路径。
    model: PathBuf,
    /// 是否使用随应用安装的二进制 worker。
    bundled: bool,
    /// 子进程句柄。
    child: Child,
    /// 子进程标准输入；关闭时置 `None` 触发子进程 EOF 优雅退出。
    input: Option<BufWriter<ChildStdin>>,
    /// 后台 stdout 读线程送出的单行响应或 EOF/错误。
    responses: Receiver<Result<Option<String>, String>>,
    /// 后台 stderr 读线程维护的尾部字节窗口（最多 4KB）。
    stderr_tail: Arc<Mutex<VecDeque<u8>>>,
}

/// OCR worker 请求失败的类型，用于决定是否需要重启进程。
enum WorkerRequestError {
    /// 图片内容识别失败，worker 本身仍可继续使用。
    Ocr(String),
    /// 输入输出、超时或协议失效，必须销毁并重建 worker。
    Transport(String),
}

/// 为 Windows 命令附加 `CREATE_NO_WINDOW`，避免 Release 下弹出黑色控制台窗。
fn configure_no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

impl PersistentOcrWorker {
    /// 启动常驻 OCR worker 并建立 stdout/stderr 后台读取线程。
    ///
    /// # 参数
    /// - `worker`：worker 可执行文件或开发脚本路径。
    /// - `model`：识别模型路径。
    /// - `bundled`：为 `true` 时直接执行 worker，否则通过 `uv` 启动。
    ///
    /// # 错误
    /// 进程启动失败或标准通道缺失时返回错误消息。
    fn start(worker: PathBuf, model: PathBuf, bundled: bool) -> AppResult<Self> {
        let mut command = if bundled {
            Command::new(&worker)
        } else {
            let project_directory = worker
                .parent()
                .ok_or_else(|| AppError::internal("OCR worker 项目目录无效"))?;
            let mut command = Command::new("uv");
            command
                .arg("run")
                .arg("--project")
                .arg(project_directory)
                .arg("python")
                .arg(&worker);
            command
        };
        configure_no_window(&mut command);
        let mut child = command
            .arg("--model-path")
            .arg(&model)
            .arg("--server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                if bundled {
                    AppError::internal(format!("无法启动随包 OCR worker：{error}"))
                } else {
                    AppError::internal(format!(
                        "无法启动 uv OCR 环境：{error}。请先运行 uv sync --project src-tauri/ocr-worker"
                    ))
                }
            })?;
        let Some(input) = child.stdin.take() else {
            kill_process_tree(&mut child);
            return Err(AppError::internal("OCR worker 未提供输入通道"));
        };
        let Some(stdout) = child.stdout.take() else {
            kill_process_tree(&mut child);
            return Err(AppError::internal("OCR worker 未提供输出通道"));
        };
        let Some(stderr) = child.stderr.take() else {
            kill_process_tree(&mut child);
            return Err(AppError::internal("OCR worker 未提供错误输出通道"));
        };

        let (sender, responses) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        let _ = sender.send(Ok(None));
                        break;
                    }
                    Ok(_) => {
                        if sender.send(Ok(Some(line))).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error.to_string()));
                        break;
                    }
                }
            }
        });

        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL_LIMIT)));
        let stderr_sink = Arc::clone(&stderr_tail);
        std::thread::spawn(move || {
            let mut reader = stderr;
            let mut chunk = [0u8; 1024];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if let Ok(mut buffer) = stderr_sink.lock() {
                            for &byte in &chunk[..read] {
                                if buffer.len() == STDERR_TAIL_LIMIT {
                                    buffer.pop_front();
                                }
                                buffer.push_back(byte);
                            }
                        }
                    }
                }
            }
        });

        Ok(Self {
            worker,
            model,
            bundled,
            child,
            input: Some(BufWriter::new(input)),
            responses,
            stderr_tail,
        })
    }

    /// 读取最近捕获的 stderr 尾部诊断文本。
    fn stderr_snippet(&self) -> String {
        let Ok(buffer) = self.stderr_tail.lock() else {
            return String::new();
        };
        if buffer.is_empty() {
            return String::new();
        }
        let bytes: Vec<u8> = buffer.iter().copied().collect();
        String::from_utf8_lossy(&bytes).trim().to_string()
    }

    /// 为传输层错误附带 stderr 尾部摘要（若存在）。
    fn transport_error(&self, base: impl Into<String>) -> WorkerRequestError {
        let message = base.into();
        let detail = self.stderr_snippet();
        if detail.is_empty() {
            WorkerRequestError::Transport(message)
        } else {
            WorkerRequestError::Transport(format!("{message}（stderr：{detail}）"))
        }
    }

    /// 判断当前 worker 是否匹配指定资源并可直接复用。
    ///
    /// # 参数
    /// - `worker`：期望的 worker 路径。
    /// - `model`：期望的模型路径。
    /// - `bundled`：期望的运行模式。
    fn matches(&self, worker: &Path, model: &Path, bundled: bool) -> bool {
        self.bundled == bundled && self.worker == worker && self.model == model
    }

    /// 检查子进程是否仍在运行。
    fn is_running(&mut self) -> bool {
        self.child
            .try_wait()
            .map(|status| status.is_none())
            .unwrap_or(false)
    }

    /// 发送一次 OCR 请求并在 [`REQUEST_TIMEOUT`] 内等待单行 JSON 响应。
    ///
    /// # 参数
    /// - `source`：待识别图片路径。
    /// - `segments_dir`：可选的识别分片输出目录。
    ///
    /// # 错误
    /// 请求编码、进程通信、识别超时或 OCR 识别失败时返回对应错误类型。
    fn request(
        &mut self,
        source: &Path,
        segments_dir: Option<&Path>,
    ) -> Result<String, WorkerRequestError> {
        let request = serde_json::json!({
            "input": source.to_string_lossy(),
            "segments_dir": segments_dir.map(|path| path.to_string_lossy()),
        });
        let payload = serde_json::to_vec(&request)
            .map_err(|error| self.transport_error(format!("无法编码 OCR 请求：{error}")))?;
        let Some(input) = self.input.as_mut() else {
            return Err(self.transport_error("OCR worker 输入通道已关闭"));
        };
        if let Err(error) = input
            .write_all(&payload)
            .and_then(|()| input.write_all(b"\n"))
            .and_then(|()| input.flush())
        {
            return Err(self.transport_error(format!("无法写入 OCR worker：{error}")));
        }
        let line = match self.responses.recv_timeout(REQUEST_TIMEOUT) {
            Ok(Ok(Some(line))) => line,
            Ok(Ok(None)) => return Err(self.transport_error("OCR worker 意外退出")),
            Ok(Err(error)) => {
                return Err(self.transport_error(format!("无法读取 OCR worker：{error}")))
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err(self.transport_error("OCR worker 响应超时"))
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(self.transport_error("OCR worker 输出通道已断开"))
            }
        };
        let response: serde_json::Value = serde_json::from_str(&line)
            .map_err(|error| self.transport_error(format!("OCR worker 返回了无效响应：{error}")))?;
        if response.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
            let detail = response
                .get("error")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("worker 未返回有效错误信息");
            return Err(WorkerRequestError::Ocr(format!("本地 OCR 失败：{detail}")));
        }
        let text = response
            .get("text")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| self.transport_error("OCR worker 响应缺少文本"))?;
        if text.trim().is_empty() {
            return Err(WorkerRequestError::Ocr(
                "OCR 未识别到可用文字；原始图片已保留，可稍后重试".to_string(),
            ));
        }
        Ok(text.to_string())
    }

    /// 先关闭 stdin 等待子进程优雅退出，超时后再强制终止整棵进程树。
    fn stop(mut self) {
        // 先关闭标准输入通知 --server 循环正常退出，以便 PyInstaller 清理临时目录。
        drop(self.input.take());
        let deadline = Instant::now() + GRACEFUL_SHUTDOWN_TIMEOUT;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(_) => break,
            }
        }
        kill_process_tree(&mut self.child);
    }
}

/// 按 PID 强制终止整棵 OCR 子进程树（供退出时非阻塞终止正在识别的子进程）。
fn kill_pid_tree(pid: u32) {
    #[cfg(windows)]
    {
        let taskkill = std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join("System32").join("taskkill.exe"))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from("taskkill"));
        let mut killer = Command::new(taskkill);
        configure_no_window(&mut killer);
        let _ = killer
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// 强制终止 OCR 子进程及其派生进程树，避免孤儿 Python 进程常驻。
///
/// Windows 上优先通过 `System32\taskkill.exe /F /T /PID`（隐藏窗口）清理包装进程与子 Python 进程，
/// 再兜底执行 `kill` 与 `wait`。
fn kill_process_tree(child: &mut Child) {
    #[cfg(windows)]
    kill_pid_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// 定位开发环境或安装包中的 OCR worker 与模型。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 资源路径无法解析或资源文件缺失时返回错误消息。
fn desktop_ocr_resources(app: &tauri::AppHandle) -> AppResult<DesktopOcrResources> {
    #[cfg(debug_assertions)]
    {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("ocr-worker")
            .join("ocr_worker.py");
        let model = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(RECOGNITION_MODEL_RESOURCE);
        if script.is_file() && model.is_file() {
            return Ok(DesktopOcrResources {
                worker: script,
                model,
                bundled: false,
            });
        }
    }
    let executable = if cfg!(target_os = "windows") {
        "ocr-worker/ocr_worker.exe"
    } else {
        "ocr-worker/ocr_worker"
    };
    let worker = app
        .path()
        .resolve(executable, BaseDirectory::Resource)
        .map_err(|error| AppError::internal(format!("无法定位 OCR worker：{error}")))?;
    let model = app
        .path()
        .resolve(RECOGNITION_MODEL_RESOURCE, BaseDirectory::Resource)
        .map_err(|error| AppError::internal(format!("无法定位 OCR 识别模型：{error}")))?;
    if worker.is_file() && model.is_file() {
        return Ok(DesktopOcrResources {
            worker,
            model,
            bundled: true,
        });
    }
    Err(AppError::internal(
        "OCR worker 或共享识别模型未随应用安装。请重新安装桌面应用",
    ))
}

/// 识别图片并把结果格式化为小说正文。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `source`：待识别图片路径。
/// - `segments_dir`：可选的识别分片输出目录。
///
/// # 错误
/// 资源定位、worker 启动或 OCR 失败时返回错误消息。
pub(super) async fn recognize(
    app: &tauri::AppHandle,
    source: PathBuf,
    segments_dir: Option<PathBuf>,
) -> AppResult<String> {
    let resources = desktop_ocr_resources(app)?;
    let state = app.state::<DesktopOcrState>();
    let worker_state = state.worker.clone();
    let active_pid = state.active_pid.clone();
    let result = run_worker(
        worker_state,
        active_pid,
        resources.worker,
        resources.model,
        resources.bundled,
        source,
        segments_dir,
    )
    .await?;
    Ok(format_ocr_novel_text(&result))
}

/// 在阻塞线程中复用或重建 worker，并执行 OCR 请求。
///
/// # 参数
/// - `worker_state`：应用共享的常驻 worker 状态。
/// - `active_pid`：共享的子进程 PID 记录。
/// - `worker`：worker 路径。
/// - `model`：模型路径。
/// - `bundled`：是否为随包二进制。
/// - `source`：待识别图片路径。
/// - `segments_dir`：可选的识别分片输出目录。
///
/// # 错误
/// worker 状态不可用、启动失败、超时或请求失败时返回错误消息。
async fn run_worker(
    worker_state: Arc<Mutex<Option<PersistentOcrWorker>>>,
    active_pid: Arc<AtomicU32>,
    worker: PathBuf,
    model: PathBuf,
    bundled: bool,
    source: PathBuf,
    segments_dir: Option<PathBuf>,
) -> AppResult<String> {
    tokio::task::spawn_blocking(move || -> AppResult<String> {
        let mut current = worker_state
            .lock()
            .map_err(|_| AppError::internal("OCR worker 状态不可用"))?;
        let needs_restart = current
            .as_mut()
            .map(|worker_process| {
                !worker_process.matches(&worker, &model, bundled) || !worker_process.is_running()
            })
            .unwrap_or(true);
        if needs_restart {
            active_pid.store(0, Ordering::Release);
            if let Some(worker_process) = current.take() {
                worker_process.stop();
            }
            let started = PersistentOcrWorker::start(worker.clone(), model.clone(), bundled)?;
            active_pid.store(started.child.id(), Ordering::Release);
            *current = Some(started);
        }
        let request_result = current
            .as_mut()
            .ok_or_else(|| AppError::internal("OCR worker 未初始化"))?
            .request(&source, segments_dir.as_deref());
        match request_result {
            Ok(text) => Ok(text),
            Err(WorkerRequestError::Ocr(error)) => Err(AppError::internal(error)),
            Err(WorkerRequestError::Transport(error)) => {
                active_pid.store(0, Ordering::Release);
                if let Some(worker_process) = current.take() {
                    worker_process.stop();
                }
                Err(AppError::internal(error))
            }
        }
    })
    .await
    .map_err(|error| AppError::internal(format!("OCR worker 意外退出：{error}")))?
}
