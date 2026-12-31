//! 应用设置与正文恢复字典用例。

use crate::application::ports::{RemoteGateway, SettingsStore};
use crate::domain::error::{AppError, AppResult};
use crate::domain::ids::{validate_chapter_id, validate_positive_id, NovelId};
use crate::domain::settings::{is_han_character, AppSettings, ContentDictionaryResult};
use std::collections::HashMap;

/// 按加密正文与明文正文对齐汉字映射并合并入字典，返回新增条目数。
fn merge_han_dictionary(
    dictionary: &mut HashMap<String, String>,
    encrypted: &str,
    plain: &str,
) -> AppResult<usize> {
    let source: Vec<char> = encrypted
        .chars()
        .filter(|character| is_han_character(*character))
        .collect();
    let target: Vec<char> = plain
        .chars()
        .filter(|character| is_han_character(*character))
        .collect();
    if source.is_empty() || source.len() != target.len() {
        return Err(AppError::upstream(format!(
            "API 与网页正文无法对齐（API {} 字，网页 {} 字）",
            source.len(),
            target.len()
        )));
    }
    let previous_size = dictionary.len();
    for (from, to) in source.into_iter().zip(target) {
        let key = from.to_string();
        let replacement = to.to_string();
        if let Some(existing) = dictionary.get(&key) {
            if existing != &replacement {
                return Err(AppError::upstream(format!(
                    "映射冲突：{from} 已映射为 {existing}，网页对应 {to}"
                )));
            }
        } else {
            dictionary.insert(key, replacement);
        }
    }
    Ok(dictionary.len().saturating_sub(previous_size))
}

/// 校验应用设置的字段范围。
///
/// # 参数
/// - `settings`：待校验的应用设置。
///
/// # 错误
/// 下载请求间隔或最大并发下载数超出允许区间时返回参数错误。
pub(crate) fn validate_settings(settings: &AppSettings) -> AppResult<()> {
    if !(100..=60_000).contains(&settings.download.request_interval_ms) {
        return Err(AppError::invalid_input(
            "请求间隔必须在 100 到 60000 毫秒之间",
        ));
    }
    if !(1..=4).contains(&settings.download.max_concurrent_downloads) {
        return Err(AppError::invalid_input("最大并发下载数必须在 1 到 4 之间"));
    }
    Ok(())
}

/// 负责应用设置校验和正文恢复字典更新的应用服务。
pub(crate) struct SettingsService<'a, S: SettingsStore> {
    /// 设置与字典持久化实现。
    store: &'a S,
}

impl<'a, S: SettingsStore> SettingsService<'a, S> {
    /// 创建设置服务。
    ///
    /// # 参数
    /// - `store`：设置与字典存储实现。
    pub(crate) fn new(store: &'a S) -> Self {
        Self { store }
    }

    /// 读取当前应用设置。
    ///
    /// # 错误
    /// 设置文件不存在、损坏或无法读取时返回错误。
    pub(crate) fn settings(&self) -> AppResult<AppSettings> {
        self.store.load_settings()
    }

    /// 校验并保存应用设置。
    ///
    /// # 参数
    /// - `settings`：下载请求间隔和并发下载数都必须位于允许区间。
    ///
    /// # 错误
    /// 任一字段越界或写入失败时返回错误。
    pub(crate) fn save_settings(&self, settings: AppSettings) -> AppResult<AppSettings> {
        validate_settings(&settings)?;
        self.store.save_settings(&settings)?;
        Ok(settings)
    }

    /// 返回正文恢复字典的当前规模。
    ///
    /// # 错误
    /// 字典文件无法读取时返回错误。
    pub(crate) fn content_dictionary(&self) -> AppResult<ContentDictionaryResult> {
        self.store.dictionary_size()
    }

    /// 使用 App 与网页正文对齐结果扩展恢复字典。
    ///
    /// 仅接受已加密的 App 正文，防止未加密章节写入 `X -> X` 恒等映射污染字典。
    ///
    /// # 参数
    /// - `remote`：提供 App 与网页正文的上游接口。
    /// - `chapter_id`：用于比对的正整数文字章节编号。
    ///
    /// # 错误
    /// 章节/小说/分卷编号非法、正文未加密、上游读取失败、正文汉字数量不一致、
    /// 映射冲突或字典写入失败时返回错误。
    pub(crate) async fn update_content_dictionary<R: RemoteGateway>(
        &self,
        remote: &R,
        chapter_id: i64,
    ) -> AppResult<ContentDictionaryResult> {
        validate_chapter_id(chapter_id)?;
        let api = remote.app_chapter_content(chapter_id).await?;
        if !api.is_content_encrypted {
            return Err(AppError::invalid_input(
                "该章节正文未加密，无法用于更新恢复字典",
            ));
        }
        let novel_id = NovelId::new(api.novel_id)?;
        validate_positive_id(api.volume_id, "分卷")?;
        let web = remote
            .web_chapter_content(novel_id, api.volume_id, chapter_id)
            .await?;
        let mut dictionary = self.store.load_dictionary()?;
        let added = merge_han_dictionary(&mut dictionary, &api.content, &web)?;
        self.store.write_dictionary(&dictionary)?;
        Ok(ContentDictionaryResult {
            size: dictionary.len(),
            added: Some(added),
        })
    }
}
