//! 远程目录查询与本地完成状态合并。

use crate::application::ports::{CatalogCacheStore, LibraryStore, RemoteGateway};
use crate::domain::catalog::{
    AudioCatalog, AudioChapterSummary, BookCommentPage, BookCommentReplyPage, BookshelfCollection,
    ChapterVolume, ComicCatalog, ComicChapterSummary, DiscoverFeed, NovelDetail, SearchNovel,
};
use crate::domain::download::MediaKind;
use crate::domain::error::{AppError, AppResult};
use crate::domain::ids::{
    validate_album_id, validate_comic_id, validate_comment_id, validate_novel_id,
    validate_positive_id, NovelId,
};
use crate::domain::library::BookScope;
use serde::{de::DeserializeOwned, Serialize};

/// 组合远程目录与本地完成状态的查询服务。
pub(crate) struct CatalogService<'a, R: RemoteGateway, S: LibraryStore, C: CatalogCacheStore> {
    /// 远程 SF 目录接口。
    remote: &'a R,
    /// 本地书库接口，用于标记已下载章节。
    store: &'a S,
    /// 目录落盘缓存，联网失败时回退读取。
    cache: &'a C,
}

impl<'a, R: RemoteGateway, S: LibraryStore, C: CatalogCacheStore> CatalogService<'a, R, S, C> {
    /// 创建目录查询服务。
    ///
    /// # 参数
    /// - `remote`：远程目录来源。
    /// - `store`：本地书库来源。
    /// - `cache`：目录缓存来源。
    pub(crate) fn new(remote: &'a R, store: &'a S, cache: &'a C) -> Self {
        Self {
            remote,
            store,
            cache,
        }
    }

    /// 读取目录缓存；缺失或内容损坏时按未命中处理。
    fn cached<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let payload = self.cache.read_catalog(key)?;
        serde_json::from_str(&payload).ok()
    }

    /// 覆盖写入目录缓存；写入失败不影响在线结果。
    fn cache_catalog<T: Serialize>(&self, key: &str, value: &T) {
        if let Ok(payload) = serde_json::to_string(value) {
            let _ = self.cache.write_catalog(key, &payload);
        }
    }

    /// 搜索公开作品。
    ///
    /// # 参数
    /// - `query`：搜索关键词；去除空白后为空时返回空列表。
    ///
    /// # 错误
    /// 关键词超过 100 个字符或上游搜索失败时返回错误。
    pub(crate) async fn search(&self, query: &str) -> AppResult<Vec<SearchNovel>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        if query.chars().count() > 100 {
            return Err(AppError::invalid_input("搜索关键词不能超过 100 个字符"));
        }
        self.remote.search(query).await
    }

    /// 读取首页发现数据。
    pub(crate) async fn discover(&self, type_id: Option<i64>) -> AppResult<DiscoverFeed> {
        if let Some(type_id) = type_id {
            // `type_id` 是小说分类编号，不是作品编号，校验消息要说明分类。
            validate_positive_id(type_id, "分类")?;
        }
        self.remote.discover(type_id).await
    }

    /// 读取指定作品类型的公开评论。
    pub(crate) async fn book_comments(
        &self,
        kind: &str,
        novel_id: i64,
        media_id: Option<i64>,
        page: i64,
        size: i64,
        reviews: bool,
    ) -> AppResult<BookCommentPage> {
        match kind {
            "novel" | "comic" => validate_work_id(kind, novel_id)?,
            "audio" => {
                validate_work_id(kind, novel_id)?;
                validate_album_id(
                    media_id.ok_or_else(|| AppError::invalid_input("有声作品缺少专辑编号"))?,
                )?;
            }
            _ => return Err(AppError::invalid_input("不支持的评论类型")),
        }
        if !(0..=100).contains(&page) {
            return Err(AppError::invalid_input("评论页码无效"));
        }
        if !(1..=50).contains(&size) {
            return Err(AppError::invalid_input("评论数量无效"));
        }
        self.remote
            .book_comments(kind, novel_id, media_id, page, size, reviews)
            .await
    }

    /// 读取评论回复。
    pub(crate) async fn comment_replies(
        &self,
        kind: &str,
        comment_id: i64,
        reviews: bool,
        page: i64,
        size: i64,
    ) -> AppResult<BookCommentReplyPage> {
        validate_comment_id(comment_id)?;
        if !(0..=100).contains(&page) {
            return Err(AppError::invalid_input("回复页码无效"));
        }
        if !(1..=50).contains(&size) {
            return Err(AppError::invalid_input("回复数量无效"));
        }
        if !matches!(kind, "novel" | "comic" | "audio") {
            return Err(AppError::invalid_input("不支持的评论类型"));
        }
        self.remote
            .comment_replies(kind, comment_id, reviews, page, size)
            .await
    }

    /// 读取小说详情。
    ///
    /// # 参数
    /// - `novel_id`：正整数小说编号。
    ///
    /// # 错误
    /// 编号非法或上游请求失败时返回错误。
    pub(crate) async fn novel_detail(&self, novel_id: NovelId) -> AppResult<NovelDetail> {
        self.remote.novel_detail(novel_id).await
    }

    /// 读取有声专辑对应的作品详情。
    ///
    /// # 参数
    /// - `album_id`：有声专辑编号。
    /// - `novel_id`：所属小说编号。
    ///
    /// # 错误
    /// 任一编号非法或上游请求失败时返回错误。
    pub(crate) async fn audio_detail(
        &self,
        album_id: i64,
        novel_id: NovelId,
    ) -> AppResult<NovelDetail> {
        validate_album_id(album_id)?;
        self.remote.audio_detail(album_id, novel_id).await
    }

    /// 读取漫画作品详情。
    ///
    /// # 参数
    /// - `comic_id`：正整数漫画编号。
    ///
    /// # 错误
    /// 编号非法或上游请求失败时返回错误。
    pub(crate) async fn comic_detail(&self, comic_id: i64) -> AppResult<NovelDetail> {
        validate_comic_id(comic_id)?;
        self.remote.comic_detail(comic_id).await
    }

    /// 读取文字分卷目录并标记本地已有章节。
    ///
    /// 联网成功时以最新目录覆盖缓存；遇到鉴权失效或风控时直接返回错误，
    /// 其他请求失败或空目录时才回退缓存。
    ///
    /// # 参数
    /// - `novel_id`：正整数小说编号。
    ///
    /// # 错误
    /// 编号非法、鉴权或风控失败、无可用目录且无缓存或本地书库读取失败时返回错误。
    pub(crate) async fn chapter_volumes(&self, novel_id: NovelId) -> AppResult<Vec<ChapterVolume>> {
        let key = format!("novel-{}", novel_id.get());
        let mut volumes = match self.remote.text_volumes(novel_id).await {
            Ok(volumes) if !volumes.is_empty() => {
                self.cache_catalog(&key, &volumes);
                volumes
            }
            Ok(_) => self
                .cached::<Vec<ChapterVolume>>(&key)
                .filter(|volumes| !volumes.is_empty())
                .ok_or_else(|| AppError::not_found("该作品没有可用的小说章节"))?,
            Err(error) if should_block_cache_fallback(&error) => return Err(error),
            Err(error) => self
                .cached::<Vec<ChapterVolume>>(&key)
                .filter(|volumes| !volumes.is_empty())
                .ok_or(error)?,
        };
        let downloaded = self.store.downloaded_ids(
            MediaKind::Text,
            BookScope {
                title: None,
                novel_id: Some(novel_id.get()),
            },
        )?;
        for volume in &mut volumes {
            for chapter in &mut volume.chapters {
                chapter.downloaded = downloaded.contains(&chapter.chap_id);
            }
        }
        Ok(volumes)
    }

    /// 读取有声目录；未提供专辑编号时先按标题解析。
    ///
    /// 联网成功时统一以解析后的专辑编号写入缓存（未指定编号时同时写入
    /// `auto` 键供离线回退）；遇到鉴权失效或风控时直接返回错误，不回退缓存。
    ///
    /// # 参数
    /// - `novel_id`：小说编号。
    /// - `album_id`：可选的有声专辑编号。
    /// - `title_hint`：用于消歧或查找专辑的标题提示。
    ///
    /// # 错误
    /// 编号非法、鉴权或风控失败、专辑无法确定、无可用缓存或本地书库读取失败时返回错误。
    pub(crate) async fn audio_catalog(
        &self,
        novel_id: NovelId,
        album_id: Option<i64>,
        title_hint: Option<String>,
    ) -> AppResult<AudioCatalog> {
        let explicit_album_id = match album_id {
            Some(album_id) => {
                validate_album_id(album_id)?;
                Some(album_id)
            }
            None => None,
        };
        let auto_key = format!("audio-{}-auto", novel_id.get());
        let catalog = match explicit_album_id {
            Some(album_id) => {
                let key = format!("audio-{}-{album_id}", novel_id.get());
                match self
                    .fetch_audio_catalog(album_id, title_hint.as_deref())
                    .await
                {
                    Ok(catalog) => {
                        self.cache_catalog(&key, &catalog);
                        catalog
                    }
                    Err(error) if should_block_cache_fallback(&error) => return Err(error),
                    Err(error) => self.cached::<AudioCatalog>(&key).ok_or(error)?,
                }
            }
            None => match self
                .remote
                .audio_album_id(novel_id, title_hint.as_deref())
                .await
            {
                Ok(resolved_id) => {
                    let resolved_key = format!("audio-{}-{resolved_id}", novel_id.get());
                    match self
                        .fetch_audio_catalog(resolved_id, title_hint.as_deref())
                        .await
                    {
                        Ok(catalog) => {
                            self.cache_catalog(&resolved_key, &catalog);
                            self.cache_catalog(&auto_key, &catalog);
                            catalog
                        }
                        Err(error) if should_block_cache_fallback(&error) => return Err(error),
                        Err(error) => self
                            .cached::<AudioCatalog>(&resolved_key)
                            .or_else(|| self.cached::<AudioCatalog>(&auto_key))
                            .ok_or(error)?,
                    }
                }
                Err(error) if should_block_cache_fallback(&error) => return Err(error),
                Err(error) => self.cached::<AudioCatalog>(&auto_key).ok_or(error)?,
            },
        };
        let downloaded = self.store.downloaded_ids(
            MediaKind::Audio,
            BookScope {
                title: Some(&catalog.title),
                novel_id: Some(novel_id.get()),
            },
        )?;
        Ok(AudioCatalog {
            title: catalog.title,
            chapters: catalog
                .chapters
                .into_iter()
                .map(|mut chapter| {
                    chapter.downloaded = downloaded.contains(&chapter.id);
                    chapter
                })
                .collect(),
        })
    }

    /// 请求远端有声目录；下载状态由调用方合并。
    async fn fetch_audio_catalog(
        &self,
        album_id: i64,
        title_hint: Option<&str>,
    ) -> AppResult<AudioCatalog> {
        let (title, chapters) = self.remote.audio_catalog(album_id, title_hint).await?;
        Ok(AudioCatalog {
            title,
            chapters: chapters
                .into_iter()
                .map(|chapter| AudioChapterSummary {
                    id: chapter.id,
                    title: chapter.title,
                    volume: chapter.volume,
                    is_vip: chapter.is_vip,
                    is_unlocked: chapter.is_unlocked,
                    need_fire_money: chapter.need_fire_money,
                    origin_need_fire_money: chapter.origin_need_fire_money,
                    downloaded: false,
                })
                .collect(),
        })
    }

    /// 读取漫画目录并标记本地已有章节。
    ///
    /// 联网成功时以最新目录覆盖缓存；遇到鉴权失效或风控时直接返回错误，
    /// 其他请求失败时回退缓存并重新合并下载状态。
    ///
    /// # 参数
    /// - `comic_id`：漫画编号。
    /// - `source_path`：可选的来源路径，用于读取作品标题。
    /// - `title_hint`：用于生成标题回退值的提示。
    ///
    /// # 错误
    /// 编号非法、鉴权或风控失败、无可用缓存或本地书库读取失败时返回错误。
    pub(crate) async fn comic_catalog(
        &self,
        comic_id: i64,
        source_path: Option<String>,
        title_hint: Option<String>,
    ) -> AppResult<ComicCatalog> {
        validate_comic_id(comic_id)?;
        let key = format!("comic-{comic_id}");
        let catalog = match self
            .fetch_comic_catalog(comic_id, source_path.as_deref(), title_hint.as_deref())
            .await
        {
            Ok(catalog) => {
                self.cache_catalog(&key, &catalog);
                catalog
            }
            Err(error) if should_block_cache_fallback(&error) => return Err(error),
            Err(error) => self.cached::<ComicCatalog>(&key).ok_or(error)?,
        };
        let downloaded = self.store.downloaded_ids(
            MediaKind::Comic,
            BookScope {
                title: Some(&catalog.title),
                novel_id: Some(comic_id),
            },
        )?;
        Ok(ComicCatalog {
            title: catalog.title,
            chapters: catalog
                .chapters
                .into_iter()
                .map(|mut chapter| {
                    chapter.downloaded = downloaded.contains(&chapter.id);
                    chapter
                })
                .collect(),
        })
    }

    /// 请求远端漫画目录；下载状态由调用方合并。
    async fn fetch_comic_catalog(
        &self,
        comic_id: i64,
        source_path: Option<&str>,
        title_hint: Option<&str>,
    ) -> AppResult<ComicCatalog> {
        let (title, _) = self
            .remote
            .comic_source(comic_id, source_path, title_hint)
            .await?;
        let chapters = self.remote.comic_catalog(comic_id).await?;
        Ok(ComicCatalog {
            title,
            chapters: chapters
                .into_iter()
                .map(|chapter| ComicChapterSummary {
                    id: chapter.id,
                    title: chapter.title,
                    is_vip: chapter.is_vip,
                    is_unlocked: chapter.is_unlocked,
                    need_fire_money: chapter.need_fire_money,
                    origin_need_fire_money: chapter.origin_need_fire_money,
                    downloaded: false,
                    cover: chapter.cover,
                })
                .collect(),
        })
    }

    /// 读取当前账号的公开书架并去重。
    ///
    /// # 参数
    /// - `force_refresh`：为 true 时跳过缓存重新请求书架。
    ///
    /// # 错误
    /// 未登录或上游书架请求失败时返回错误。
    pub(crate) async fn bookshelf(
        &self,
        force_refresh: Option<bool>,
    ) -> AppResult<BookshelfCollection> {
        let public_shelf = self
            .remote
            .bookshelf(force_refresh.unwrap_or(false))
            .await?;
        let categories = public_shelf.categories;
        let mut items = Vec::new();
        for (category, record) in public_shelf.items {
            if items.iter().any(|item: &SearchNovel| {
                item.novel_id == record.id
                    && item.media_id == record.media_id
                    && item.bookshelf_type.as_deref() == Some(record.kind)
            }) {
                continue;
            }
            items.push(SearchNovel {
                novel_id: record.id,
                media_id: record.media_id,
                novel_name: record.title,
                author_name: record.author,
                novel_cover: record.cover,
                last_update_time: String::new(),
                bookshelf_name: Some(category),
                bookshelf_type: Some(record.kind.to_string()),
                source_path: record.source_path,
                ..SearchNovel::default()
            });
        }
        items.sort_by_key(|item| match item.bookshelf_type.as_deref() {
            Some("novel") => 0,
            Some("audio") => 1,
            Some("comic") => 2,
            _ => 3,
        });
        Ok(BookshelfCollection { categories, items })
    }

    /// 收藏小说、有声专辑或漫画。
    ///
    /// # 参数
    /// - `kind`：`novel`、`audio` 或 `comic`。
    /// - `novel_id`：小说编号；漫画使用漫画编号。
    /// - `media_id`：有声专辑编号。
    ///
    /// # 错误
    /// 类型不支持、编号非法或上游请求失败时返回错误。
    pub(crate) async fn add_favorite(
        &self,
        kind: &str,
        novel_id: i64,
        media_id: Option<i64>,
    ) -> AppResult<()> {
        match kind {
            "novel" | "comic" => validate_work_id(kind, novel_id)?,
            "audio" => {
                validate_work_id(kind, novel_id)?;
                validate_album_id(
                    media_id.ok_or_else(|| AppError::invalid_input("有声作品缺少专辑编号"))?,
                )?;
            }
            _ => return Err(AppError::invalid_input("不支持的收藏类型")),
        }
        self.remote.add_favorite(kind, novel_id, media_id).await
    }

    /// 取消小说、有声专辑或漫画收藏。
    ///
    /// # 参数
    /// - `kind`：`novel`、`audio` 或 `comic`。
    /// - `novel_id`：小说编号；漫画使用漫画编号。
    /// - `media_id`：有声专辑编号。
    ///
    /// # 错误
    /// 类型不支持、编号非法或上游请求失败时返回错误。
    pub(crate) async fn remove_favorite(
        &self,
        kind: &str,
        novel_id: i64,
        media_id: Option<i64>,
    ) -> AppResult<()> {
        match kind {
            "novel" | "comic" => validate_work_id(kind, novel_id)?,
            "audio" => {
                validate_work_id(kind, novel_id)?;
                validate_album_id(
                    media_id.ok_or_else(|| AppError::invalid_input("有声作品缺少专辑编号"))?,
                )?;
            }
            _ => return Err(AppError::invalid_input("不支持的收藏类型")),
        }
        self.remote.remove_favorite(kind, novel_id, media_id).await
    }

    /// 购买小说、有声专辑或漫画章节。
    pub(crate) async fn order_chapters(
        &self,
        kind: &str,
        novel_id: i64,
        media_id: Option<i64>,
        title_hint: Option<String>,
        chapter_ids: Vec<i64>,
    ) -> AppResult<()> {
        match kind {
            "novel" | "comic" => validate_work_id(kind, novel_id)?,
            "audio" => {
                validate_work_id(kind, novel_id)?;
                if let Some(album_id) = media_id {
                    validate_album_id(album_id)?;
                }
            }
            _ => return Err(AppError::invalid_input("不支持的购买类型")),
        }
        let mut unique_ids = Vec::with_capacity(chapter_ids.len());
        let mut seen = std::collections::HashSet::with_capacity(chapter_ids.len());
        for chapter_id in chapter_ids {
            if chapter_id <= 0 {
                return Err(AppError::invalid_input("章节编号无效"));
            }
            if seen.insert(chapter_id) {
                unique_ids.push(chapter_id);
            }
        }
        if unique_ids.is_empty() {
            return Err(AppError::invalid_input("请至少选择一个待购买章节"));
        }
        self.remote
            .order_chapters(kind, novel_id, media_id, title_hint.as_deref(), &unique_ids)
            .await
    }
}

/// 按作品类型校验主编号：漫画校验漫画编号，小说与有声校验小说编号。
fn validate_work_id(kind: &str, id: i64) -> AppResult<()> {
    match kind {
        "comic" => validate_comic_id(id),
        _ => validate_novel_id(id),
    }
}

/// 判断错误是否禁止回退到磁盘目录缓存。
///
/// 鉴权失效或账号触发风控时必须把错误直接呈现给调用方，避免旧缓存掩盖账号异常。
fn should_block_cache_fallback(error: &AppError) -> bool {
    error.is_unauthenticated() || error.is_risk_control()
}
