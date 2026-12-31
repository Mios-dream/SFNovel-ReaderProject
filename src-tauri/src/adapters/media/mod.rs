//! 在线正文、漫画页面与音频流适配。

mod fetch;
mod inline_image;
mod protocol;
mod reader;
mod vip;

use crate::domain::error::{AppError, AppResult};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

pub(crate) use fetch::{fetch_remote_image, image_extension};
pub(crate) use inline_image::{split as split_inline_images, InlineSegment};
pub(crate) use protocol::{handle_online_media_request, ONLINE_MEDIA_SCHEME};
pub(crate) use reader::OnlineReaderAdapter;
pub(crate) use vip::recognize_vip_chapter;

/// 进程内保留的在线音频令牌上限，与漫画页面分桶淘汰，避免翻漫画挤掉正在播放的音频。
const MAX_AUDIO_RESOURCES: usize = 64;
/// 进程内保留的在线漫画页面令牌上限。
const MAX_COMIC_RESOURCES: usize = 512;

#[derive(Clone)]
/// 由渲染进程持有令牌、但实际只保存在原生进程中的媒体资源。
enum OnlineMediaResource {
    /// 需要 Range 转发的上游音频。
    Audio {
        /// 已校验的上游媒体地址。
        source: String,
        /// 请求上游资源时使用的 Referer。
        referer: String,
    },
    /// 按需缓存并返回的漫画页面。
    ComicPage {
        /// 已校验的上游图片地址。
        source: String,
        /// 请求上游图片时使用的 Referer。
        referer: String,
        /// 页面首次成功读取后使用的本地缓存文件。
        cache_path: PathBuf,
    },
}

impl OnlineMediaResource {
    /// 生成用于重复注册去重的稳定内容键。
    fn dedup_key(&self) -> String {
        match self {
            Self::Audio { source, referer } => format!("audio\0{source}\0{referer}"),
            Self::ComicPage {
                source,
                referer,
                cache_path,
            } => format!("comic\0{source}\0{referer}\0{}", cache_path.to_string_lossy()),
        }
    }

    fn is_audio(&self) -> bool {
        matches!(self, Self::Audio { .. })
    }
}

/// 单个媒体类型的有限容量令牌桶（支持去重与 LRU 续期）。
#[derive(Default)]
struct TokenBucket {
    resources: HashMap<String, OnlineMediaResource>,
    by_key: HashMap<String, String>,
    order: VecDeque<String>,
}

impl TokenBucket {
    fn register(&mut self, resource: OnlineMediaResource, limit: usize) -> String {
        let key = resource.dedup_key();
        if let Some(existing) = self.by_key.get(&key).cloned() {
            if self.resources.contains_key(&existing) {
                self.touch(&existing);
                return existing;
            }
        }
        while self.resources.len() >= limit.max(1) {
            let Some(oldest_token) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.resources.remove(&oldest_token) {
                let removed_key = removed.dedup_key();
                if self.by_key.get(&removed_key) == Some(&oldest_token) {
                    self.by_key.remove(&removed_key);
                }
            }
        }
        let token = uuid::Uuid::new_v4().simple().to_string();
        self.resources.insert(token.clone(), resource);
        self.by_key.insert(key, token.clone());
        self.order.push_back(token.clone());
        token
    }

    fn get(&mut self, token: &str) -> Option<OnlineMediaResource> {
        let resource = self.resources.get(token)?.clone();
        self.touch(token);
        Some(resource)
    }

    fn touch(&mut self, token: &str) {
        if self.order.back().is_some_and(|last| last == token) {
            return;
        }
        if let Some(pos) = self.order.iter().position(|item| item == token) {
            self.order.remove(pos);
            self.order.push_back(token.to_string());
        }
    }
}

/// 在线媒体令牌映射的内部状态：音频与漫画页面分桶管理，互不淘汰。
#[derive(Default)]
struct OnlineMediaInner {
    audio: TokenBucket,
    comic: TokenBucket,
}

/// 保存在应用进程中的媒体令牌，避免受保护的上游地址进入渲染进程。
#[derive(Default)]
pub(crate) struct OnlineMediaState {
    /// 受互斥锁保护的有限容量令牌表。
    inner: Mutex<OnlineMediaInner>,
}

impl OnlineMediaState {
    /// 为媒体资源生成不可预测的令牌并登记到进程状态。
    fn register(&self, resource: OnlineMediaResource) -> AppResult<String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| AppError::internal("在线媒体状态不可用"))?;
        let token = if resource.is_audio() {
            inner.audio.register(resource, MAX_AUDIO_RESOURCES)
        } else {
            inner.comic.register(resource, MAX_COMIC_RESOURCES)
        };
        Ok(token)
    }

    /// 按令牌读取媒体资源并刷新最近使用顺序。
    fn get(&self, token: &str) -> Option<OnlineMediaResource> {
        let mut inner = self.inner.lock().ok()?;
        inner.audio.get(token).or_else(|| inner.comic.get(token))
    }
}

/// 生成渲染进程可访问的媒体协议地址。
///
/// # 参数
/// - `kind`：资源类型路径，例如 `audio` 或 `comic`。
/// - `token`：已登记的媒体令牌。
fn online_media_url(kind: &str, token: &str) -> String {
    #[cfg(any(target_os = "windows", target_os = "android"))]
    {
        format!("http://{ONLINE_MEDIA_SCHEME}.localhost/{kind}/{token}")
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        format!("{ONLINE_MEDIA_SCHEME}://localhost/{kind}/{token}")
    }
}
