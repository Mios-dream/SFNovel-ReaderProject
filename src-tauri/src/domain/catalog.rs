//! 远程作品目录、章节和账户书架模型。

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 一个可选封面；不同字段的封面比例不同。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NovelCoverOption {
    /// 封面地址。
    pub(crate) url: String,
    /// 封面形态：`portrait` 竖版、`banner` 横版。
    pub(crate) kind: String,
}

/// 搜索命令返回给渲染进程的一条公开作品记录。
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchNovel {
    /// 小说编号。
    pub(crate) novel_id: i64,
    /// 可选的媒体或专辑编号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) media_id: Option<i64>,
    /// 小说名称。
    pub(crate) novel_name: String,
    /// 作者名称。
    pub(crate) author_name: String,
    /// 封面地址。
    pub(crate) novel_cover: String,
    /// 上游返回的全部封面，按竖版、横版、方形去重排列。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) covers: Vec<NovelCoverOption>,
    /// 上游给出的最近更新时间。
    pub(crate) last_update_time: String,
    /// 条目所在书架的名称。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bookshelf_name: Option<String>,
    /// 条目所在书架的原始分类标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bookshelf_type: Option<String>,
    /// 漫画来源目录标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source_path: Option<String>,
    /// 作品简介。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) description: Option<String>,
    /// 作品标签。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tags: Option<Vec<String>>,
    /// 作品分类编号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) type_id: Option<i64>,
    /// 作品是否已完结。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) is_finish: Option<bool>,
    /// 作品评分。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) score: Option<f64>,
    /// 浏览次数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) view_count: Option<i64>,
    /// 收藏或点赞次数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mark_count: Option<i64>,
    /// 正文字数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) character_count: Option<i64>,
    /// 最新章节标题。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) latest_chapter_title: Option<String>,
}

/// 首页分类筛选项。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiscoverCategory {
    /// 分类编号。
    pub(crate) type_id: i64,
    /// 分类名称。
    pub(crate) type_name: String,
}

/// 首页一次返回的推荐、排行、更新和分类数据。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiscoverFeed {
    /// 首页主推作品。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) featured: Option<SearchNovel>,
    /// 本周热门排行。
    pub(crate) ranking: Vec<SearchNovel>,
    /// 最近更新作品。
    pub(crate) recent: Vec<SearchNovel>,
    /// 可选分类。
    pub(crate) categories: Vec<DiscoverCategory>,
}

/// 小说、漫画或有声作品的一条公开评论。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BookComment {
    /// 评论编号。
    pub(crate) comment_id: i64,
    /// 书评标题；普通评论为空。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) title: String,
    /// 评论者显示名称。
    pub(crate) user_name: String,
    /// 评论者头像。
    pub(crate) avatar: String,
    /// 评论正文。
    pub(crate) content: String,
    /// 发表时间。
    pub(crate) created_at: String,
    /// 回复数量。
    pub(crate) reply_count: i64,
    /// 点赞数量。
    pub(crate) like_count: i64,
    /// 评论者头衔。
    pub(crate) role_name: String,
    /// 是否为置顶评论。
    pub(crate) is_stick: bool,
    /// 上游互动消息类型；普通评论为 0。
    pub(crate) ext_type: i64,
    /// 月票数量或打赏火券数量。
    pub(crate) ticket_num: i64,
}

/// 一页公开评论。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BookCommentPage {
    /// 当前页评论。
    pub(crate) comments: Vec<BookComment>,
    /// 打赏、月票等互动消息。
    pub(crate) highlights: Vec<BookComment>,
    /// 当前页码，从 0 开始。
    pub(crate) page: i64,
    /// 是否还有下一页。
    pub(crate) has_more: bool,
}

/// 一条评论回复。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BookCommentReply {
    /// 回复编号。
    pub(crate) reply_id: i64,
    /// 回复者显示名称。
    pub(crate) user_name: String,
    /// 回复者头像。
    pub(crate) avatar: String,
    /// 回复正文。
    pub(crate) content: String,
    /// 发表时间。
    pub(crate) created_at: String,
    /// 点赞数量。
    pub(crate) like_count: i64,
    /// 被回复者名称；直接回复评论时为空。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) replied_user_name: String,
}

/// 一页评论回复。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BookCommentReplyPage {
    /// 当前页回复。
    pub(crate) replies: Vec<BookCommentReply>,
    /// 当前页码，从 0 开始。
    pub(crate) page: i64,
    /// 是否还有下一页。
    pub(crate) has_more: bool,
}

/// 章节选择视图使用的公开作品详细元数据。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NovelDetail {
    /// 小说编号。
    pub(crate) novel_id: i64,
    /// 小说名称。
    pub(crate) novel_name: String,
    /// 作者名称。
    pub(crate) author_name: String,
    /// 封面地址。
    pub(crate) novel_cover: String,
    /// 最近更新时间。
    pub(crate) last_update_time: String,
    /// 作品简介。
    pub(crate) description: String,
    /// 作品是否已完结。
    pub(crate) is_finish: bool,
    /// 作品分类名称。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) type_name: Option<String>,
    /// 作品标签。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tags: Option<Vec<String>>,
    /// 作品评分。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) score: Option<f64>,
    /// 章节总数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) chapter_count: Option<i64>,
    /// 正文字数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) character_count: Option<i64>,
    /// 浏览次数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) view_count: Option<i64>,
    /// 收藏或标记次数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mark_count: Option<i64>,
    /// 推荐点数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) point_count: Option<i64>,
    /// 收藏数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) favorite_count: Option<i64>,
    /// 月票数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ticket_count: Option<i64>,
    /// 最新章节标题。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) latest_chapter_title: Option<String>,
    /// 最新章节更新时间。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) latest_chapter_time: Option<String>,
    /// 上游是否允许下载。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) allow_download: Option<bool>,
    /// 来源路径；用于作品识别和本地记录。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source_path: Option<String>,
}

/// SF 小说单个分卷的渲染进程安全章节集合。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChapterVolume {
    /// 分卷编号。
    pub(crate) volume_id: i64,
    /// 分卷标题。
    pub(crate) title: String,
    /// 分卷内的章节摘要，按上游顺序排列。
    pub(crate) chapters: Vec<ChapterSummary>,
}

/// 渲染进程安全的章节可用性记录。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChapterSummary {
    /// 章节编号。
    pub(crate) chap_id: i64,
    /// 章节标题。
    pub(crate) title: String,
    /// 章节是否为 VIP 内容。
    pub(crate) is_vip: bool,
    /// 当前会话购买该章节仍需支付的火券数量。
    pub(crate) need_fire_money: i64,
    /// 该章节折扣前的原始火券价格。
    #[serde(default)]
    pub(crate) origin_need_fire_money: i64,
    /// 当前会话可确认的访问状态。
    pub(crate) access_state: TextAccessState,
    /// 该章节是否已经存在于本地书库。
    pub(crate) downloaded: bool,
}

/// 当前会话对某章节的访问状态。
///
/// 只保留目录能确认的两种结果：上游不返回据以判断「会话过期」或「无法判断」的
/// 字段，因此不设对应变体，避免类型声明出实际上永远不会出现的状态。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TextAccessState {
    /// 当前会话可读取该章节。
    Available,
    /// 当前会话不可读取该章节。
    Unavailable,
}

/// 返回给渲染进程且不含会话数据的已登录 SF 书架。
#[derive(Clone, Debug, Serialize)]
pub(crate) struct BookshelfCollection {
    /// 书架分类名称列表。
    pub(crate) categories: Vec<String>,
    /// 已解析并去重后的书架条目。
    pub(crate) items: Vec<SearchNovel>,
}

/// 仅内部使用的有声章节记录。
#[derive(Clone)]
pub(crate) struct AudioChapter {
    /// 有声章节编号。
    pub(crate) id: i64,
    /// 章节标题。
    pub(crate) title: String,
    /// 所属分卷名称。
    pub(crate) volume: String,
    /// 章节是否为 VIP 内容。
    pub(crate) is_vip: bool,
    /// 当前账号是否已解锁该章节。
    pub(crate) is_unlocked: bool,
    /// 当前会话购买该章节仍需支付的火券数量。
    pub(crate) need_fire_money: i64,
    /// 该章节折扣前的原始火券价格。
    pub(crate) origin_need_fire_money: i64,
}

/// 单个 SF 作品的有声目录。
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct AudioCatalog {
    /// 有声作品标题。
    pub(crate) title: String,
    /// 渲染进程可见的章节列表。
    pub(crate) chapters: Vec<AudioChapterSummary>,
}

/// 不含受保护上游音频地址的有声章节行。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AudioChapterSummary {
    /// 有声章节编号。
    pub(crate) id: i64,
    /// 章节标题。
    pub(crate) title: String,
    /// 所属分卷名称。
    pub(crate) volume: String,
    /// 章节是否为 VIP 内容。
    pub(crate) is_vip: bool,
    /// 当前账号是否已解锁该章节。
    pub(crate) is_unlocked: bool,
    /// 当前会话购买该章节仍需支付的火券数量。
    #[serde(default)]
    pub(crate) need_fire_money: i64,
    /// 该章节折扣前的原始火券价格。
    #[serde(default)]
    pub(crate) origin_need_fire_money: i64,
    /// 该章节是否已经下载到本地。
    pub(crate) downloaded: bool,
}

/// 漫画章节的账户拥有权状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ComicUnlockState {
    /// 当前账号已解锁或章节公开可用。
    Unlocked,
    /// 当前账号无法读取该章节。
    Locked,
    /// 上游未提供足够信息判断解锁状态。
    Unknown,
}

impl ComicUnlockState {
    /// 判断章节是否允许进入阅读或下载流程。
    ///
    /// `Locked` 明确不可选；`Unlocked` 和 `Unknown` 允许继续请求。
    pub(crate) fn is_selectable(self) -> bool {
        self != Self::Locked
    }
}

impl Serialize for ComicUnlockState {
    /// 按前端契约序列化为 `true`、`false` 或字符串 `"unknown"`。
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Unlocked => serializer.serialize_bool(true),
            Self::Locked => serializer.serialize_bool(false),
            Self::Unknown => serializer.serialize_str("unknown"),
        }
    }
}

impl<'de> Deserialize<'de> for ComicUnlockState {
    /// 从目录缓存的 JSON 还原：布尔值对应解锁或未解锁，`"unknown"` 对应未知。
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::Bool(true) => Ok(Self::Unlocked),
            serde_json::Value::Bool(false) => Ok(Self::Locked),
            serde_json::Value::String(text) if text == "unknown" => Ok(Self::Unknown),
            _ => Err(D::Error::custom("漫画解锁状态无效")),
        }
    }
}

/// 仅内部使用的漫画章节记录。
pub(crate) struct ComicChapter {
    /// 漫画章节编号。
    pub(crate) id: i64,
    /// 章节标题。
    pub(crate) title: String,
    /// App 图片接口使用的章节路径。
    pub(crate) path_name: String,
    /// 章节是否为 VIP 内容。
    pub(crate) is_vip: bool,
    /// 当前账号的解锁状态。
    pub(crate) is_unlocked: ComicUnlockState,
    /// 当前会话购买该章节仍需支付的火券数量。
    pub(crate) need_fire_money: i64,
    /// 该章节折扣前的原始火券价格。
    pub(crate) origin_need_fire_money: i64,
    /// 章节预览图地址（上游 `expand.chapCover`），缺失时目录退回占位图。
    pub(crate) cover: Option<String>,
}

/// 章节选择器使用的漫画目录。
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ComicCatalog {
    /// 漫画作品标题。
    pub(crate) title: String,
    /// 渲染进程可见的章节列表。
    pub(crate) chapters: Vec<ComicChapterSummary>,
}

/// 不含页面地址和来源目录信息的一条漫画章节。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ComicChapterSummary {
    /// 漫画章节编号。
    pub(crate) id: i64,
    /// 章节标题。
    pub(crate) title: String,
    /// 章节是否为 VIP 内容。
    pub(crate) is_vip: bool,
    /// 当前账号的解锁状态。
    pub(crate) is_unlocked: ComicUnlockState,
    /// 当前会话购买该章节仍需支付的火券数量。
    #[serde(default)]
    pub(crate) need_fire_money: i64,
    /// 该章节折扣前的原始火券价格。
    #[serde(default)]
    pub(crate) origin_need_fire_money: i64,
    /// 该章节是否已经下载到本地。
    pub(crate) downloaded: bool,
    /// 章节预览图地址；上游没有 `chapCover` 时为 `None`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cover: Option<String>,
}

/// 书架中的一条小说、有声或漫画记录。
pub(crate) struct PublicShelfItem {
    /// 条目类型，取值为 `novel`、`audio` 或 `comic`。
    pub(crate) kind: &'static str,
    /// 条目对应的作品编号。
    pub(crate) id: i64,
    /// 有声条目的专辑编号；其他条目为 `None`。
    pub(crate) media_id: Option<i64>,
    /// 作品标题。
    pub(crate) title: String,
    /// 作者名称。
    pub(crate) author: String,
    /// 封面地址。
    pub(crate) cover: String,
    /// 漫画来源目录标识。
    pub(crate) source_path: Option<String>,
}

/// 公开书架分类及解析出的条目。
pub(crate) struct PublicShelf {
    /// 公开书架页面中的分类名称。
    pub(crate) categories: Vec<String>,
    /// 分类名称与对应条目的有序集合。
    pub(crate) items: Vec<(String, PublicShelfItem)>,
}

#[cfg(test)]
mod tests {
    use super::ComicUnlockState;

    #[test]
    fn comic_unlock_state_roundtrips_through_json() {
        for (state, encoded) in [
            (ComicUnlockState::Unlocked, "true"),
            (ComicUnlockState::Locked, "false"),
            (ComicUnlockState::Unknown, "\"unknown\""),
        ] {
            let text = serde_json::to_string(&state).expect("序列化");
            assert_eq!(text, encoded);
            let decoded: ComicUnlockState = serde_json::from_str(&text).expect("反序列化");
            assert_eq!(decoded, state);
        }
    }
}
