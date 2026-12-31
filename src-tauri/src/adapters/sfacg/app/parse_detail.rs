//! 小说、有声与漫画详情 JSON 载荷解析。

use super::parsing::{json_bool_field, json_i64_field, json_text_field, parse_tags};
use crate::adapters::sfacg::is_comic_folder;
use crate::domain::catalog::NovelDetail;
use serde_json::Value;

/// 从详情载荷的 `expand` 或根对象读取最新章节标题与时间。
fn latest_chapter_fields(detail: &Value) -> (Option<String>, Option<String>) {
    let expand = detail.get("expand");
    let latest = expand
        .and_then(|value| {
            value
                .get("latestChapter")
                .or_else(|| value.get("latestchapter"))
        })
        .or_else(|| {
            detail
                .get("latestChapter")
                .or_else(|| detail.get("latestchapter"))
        });
    let title = latest.and_then(|value| json_text_field(value, &["title"]));
    let time = latest.and_then(|value| json_text_field(value, &["addTime"]));
    (title, time)
}

/// 统一读取详情载荷中的标签数组，依次检查根对象与 `expand` 的 `sysTags`/`tags`。
fn detail_tags(detail: &Value) -> Option<Vec<String>> {
    let expand = detail.get("expand");
    parse_tags(
        detail
            .get("sysTags")
            .or_else(|| detail.get("tags"))
            .or_else(|| expand.and_then(|value| value.get("sysTags")))
            .or_else(|| expand.and_then(|value| value.get("tags"))),
    )
}

/// 统一读取作品评分，优先根对象 `point`，回退至 `expand.point`。
fn detail_score(detail: &Value) -> Option<f64> {
    detail.get("point").and_then(Value::as_f64).or_else(|| {
        detail
            .get("expand")
            .and_then(|value| value.get("point"))
            .and_then(Value::as_f64)
    })
}

/// 将 App 小说详情载荷转换为领域详情 DTO。
///
/// 字段缺失时使用稳定的展示回退值；所有统计与扩展字段统一兼容根对象和 `expand`。
///
/// # 参数
/// - `detail`：App 小说详情 JSON。
/// - `novel_id`：调用方请求的小说编号。
///
/// # 返回
/// 返回带默认文案和可选扩展元数据的作品详情。
pub(super) fn detail_from_novel_payload(detail: &Value, novel_id: i64) -> NovelDetail {
    let (latest_chapter_title, latest_chapter_time) = latest_chapter_fields(detail);
    NovelDetail {
        novel_id,
        novel_name: json_text_field(detail, &["novelName"])
            .unwrap_or_else(|| "未命名作品".to_string()),
        author_name: json_text_field(detail, &["authorName"])
            .unwrap_or_else(|| "未知作者".to_string()),
        novel_cover: json_text_field(detail, &["novelCover", "bigNovelCover"]).unwrap_or_default(),
        last_update_time: json_text_field(detail, &["lastUpdateTime"]).unwrap_or_default(),
        description: json_text_field(detail, &["intro"]).unwrap_or_else(|| "暂无简介".to_string()),
        is_finish: json_bool_field(detail, &["isFinish", "isFinished"]).unwrap_or(false),
        type_name: json_text_field(detail, &["typeName"]),
        tags: detail_tags(detail),
        score: detail_score(detail),
        chapter_count: json_i64_field(detail, &["chapterCount"]),
        character_count: json_i64_field(detail, &["charCount"]),
        view_count: json_i64_field(detail, &["viewTimes", "visitTimes"]),
        mark_count: json_i64_field(detail, &["markCount"]),
        point_count: json_i64_field(detail, &["pointCount"]),
        favorite_count: json_i64_field(detail, &["favoriteCount", "fav"]),
        ticket_count: json_i64_field(detail, &["ticket"]),
        latest_chapter_title,
        latest_chapter_time,
        allow_download: json_bool_field(detail, &["allowDown"]),
        source_path: None,
    }
}

/// 将 App 有声详情载荷转换为兼容小说详情 DTO。
///
/// 统一通过 `json_*_field` 兼容根对象与 `expand` 中的统计和描述字段。
///
/// # 参数
/// - `detail`：`/albums/{id}` 响应体。
/// - `novel_id`：来源小说编号。
pub(super) fn detail_from_audio_payload(detail: &Value, novel_id: i64) -> NovelDetail {
    let (latest_chapter_title, latest_chapter_time) = latest_chapter_fields(detail);
    NovelDetail {
        novel_id,
        novel_name: json_text_field(detail, &["name", "albumName", "novelName"])
            .unwrap_or_else(|| "未命名有声作品".to_string()),
        author_name: json_text_field(detail, &["authorName", "author", "anchorName"])
            .unwrap_or_else(|| "未知作者".to_string()),
        novel_cover: json_text_field(
            detail,
            &[
                "coverBig",
                "coverMedium",
                "coverSmall",
                "albumCover",
                "cover",
            ],
        )
        .unwrap_or_default(),
        last_update_time: json_text_field(detail, &["lastUpdateTime", "updateTime"])
            .unwrap_or_default(),
        description: json_text_field(detail, &["intro", "description", "content"])
            .unwrap_or_else(|| "暂无简介".to_string()),
        is_finish: json_bool_field(detail, &["isFinished", "isFinish"]).unwrap_or(false),
        type_name: json_text_field(detail, &["typeName", "categoryName"]),
        tags: detail_tags(detail),
        score: detail_score(detail),
        chapter_count: json_i64_field(detail, &["chapterCount"]),
        character_count: json_i64_field(detail, &["charCount"]),
        view_count: json_i64_field(detail, &["visitTimes", "viewTimes"]),
        mark_count: json_i64_field(detail, &["markCount"]),
        point_count: json_i64_field(detail, &["pointCount"]),
        favorite_count: json_i64_field(detail, &["favoriteCount", "fav"]),
        ticket_count: json_i64_field(detail, &["ticket"]),
        latest_chapter_title,
        latest_chapter_time,
        allow_download: None,
        source_path: None,
    }
}

/// 将漫画详情响应转换为统一的详情结构。
///
/// 漫画的字段名与小说、有声不同（`comicName`、`comicCover`、`folderName`），
/// 统一复用根对象/`expand` 回退逻辑和共享 `is_comic_folder` 校验。
///
/// # 参数
/// - `detail`：`/comics/{id}` 响应体。
/// - `comic_id`：漫画编号，作为详情的主编号返回。
pub(super) fn detail_from_comic_payload(detail: &Value, comic_id: i64) -> NovelDetail {
    let (latest_chapter_title, latest_chapter_time) = latest_chapter_fields(detail);
    NovelDetail {
        novel_id: comic_id,
        novel_name: json_text_field(detail, &["comicName", "novelName", "name"])
            .unwrap_or_else(|| "未命名漫画".to_string()),
        author_name: json_text_field(detail, &["authorName", "author"])
            .unwrap_or_else(|| "未知作者".to_string()),
        novel_cover: json_text_field(
            detail,
            &[
                "coverBig",
                "comicCover",
                "coverMedium",
                "coverSmall",
                "novelCover",
                "cover",
            ],
        )
        .unwrap_or_default(),
        last_update_time: json_text_field(detail, &["lastUpdateTime", "updateTime"])
            .unwrap_or_default(),
        description: json_text_field(detail, &["intro", "description", "content"])
            .unwrap_or_else(|| "暂无简介".to_string()),
        is_finish: json_bool_field(detail, &["isFinished", "isFinish"]).unwrap_or(false),
        type_name: Some(
            json_text_field(detail, &["typeName", "categoryName"])
                .unwrap_or_else(|| "漫画".to_string()),
        ),
        tags: detail_tags(detail),
        score: detail_score(detail),
        chapter_count: json_i64_field(detail, &["chapterCount"]),
        character_count: json_i64_field(detail, &["charCount"]),
        view_count: json_i64_field(detail, &["visitTimes", "viewTimes"]),
        mark_count: json_i64_field(detail, &["markCount"]),
        point_count: json_i64_field(detail, &["pointCount"]),
        favorite_count: json_i64_field(detail, &["favoriteCount", "fav"]),
        ticket_count: json_i64_field(detail, &["ticket"]),
        latest_chapter_title,
        latest_chapter_time,
        allow_download: None,
        source_path: json_text_field(detail, &["folderName"])
            .filter(|value| is_comic_folder(value)),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        detail_from_audio_payload, detail_from_comic_payload, detail_from_novel_payload,
    };
    use serde_json::{json, Map, Value};

    fn novel_payload() -> Value {
        let mut payload: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../TESTDATA/novelInfo.json"
        )))
        .expect("novel fixture should be valid JSON");
        let object = payload.as_object_mut().unwrap();
        let mut expand = Map::new();
        for (source, target) in [("intro", "intro"), ("tags", "sysTags")] {
            if let Some(value) = object.remove(source) {
                expand.insert(target.to_string(), value);
            }
        }
        expand.insert("chapterCount".to_string(), json!(88));
        object.insert("expand".to_string(), Value::Object(expand));
        payload
    }

    #[test]
    fn parses_real_novel_fixture_with_expanded_metadata() {
        let detail = detail_from_novel_payload(&novel_payload(), 216187);

        assert_eq!(detail.novel_id, 216187);
        assert_eq!(detail.novel_name, "异界医生的我娶了个龙傲天美少女");
        assert_eq!(detail.author_name, "Nova酱");
        assert_eq!(detail.character_count, Some(2_368_638));
        assert_eq!(detail.chapter_count, Some(88));
        assert_eq!(
            detail.tags,
            Some(vec![
                "异世界".to_string(),
                "无敌".to_string(),
                "倒追".to_string()
            ])
        );
        assert!(detail.description.starts_with("这个大陆，医者为尊"));
        assert!(!detail.is_finish);
    }

    #[test]
    fn comic_payload_prefers_comic_fields() {
        let detail = detail_from_comic_payload(
            &json!({
                "comicName": "漫画名",
                "authorName": "作者",
                "comicCover": "https://img/cover.jpg",
                "folderName": "comic2024",
                "sysTags": ["热血", { "tagName": "校园" }]
            }),
            77,
        );

        assert_eq!(detail.novel_id, 77);
        assert_eq!(detail.novel_name, "漫画名");
        assert_eq!(detail.novel_cover, "https://img/cover.jpg");
        assert_eq!(detail.source_path.as_deref(), Some("comic2024"));
        assert_eq!(
            detail.type_name.as_deref(),
            Some("漫画"),
            "缺少分类时回退到漫画"
        );
        assert_eq!(
            detail.tags,
            Some(vec!["热血".to_string(), "校园".to_string()]),
            "字符串标签与对象标签都应解析"
        );
    }

    #[test]
    fn comic_payload_drops_unsafe_folder_name() {
        let detail = detail_from_comic_payload(&json!({ "folderName": "../escape" }), 1);

        assert!(
            detail.source_path.is_none(),
            "含路径分隔符的来源标识不能透传给下游"
        );
        assert_eq!(detail.novel_name, "未命名漫画");
        assert_eq!(detail.description, "暂无简介");
        assert_eq!(detail.author_name, "未知作者");
    }

    #[test]
    fn comic_payload_reads_counters_from_expand() {
        let detail = detail_from_comic_payload(
            &json!({
                "comicName": "漫画",
                "isFinished": true,
                "expand": {
                    "chapterCount": 120,
                    "fav": 9,
                    "ticket": 4,
                    "pointCount": 3,
                    "latestChapter": { "title": "最新话", "addTime": "2026-01-01" }
                }
            }),
            5,
        );

        assert!(detail.is_finish);
        assert_eq!(detail.chapter_count, Some(120));
        assert_eq!(detail.favorite_count, Some(9));
        assert_eq!(detail.ticket_count, Some(4));
        assert_eq!(detail.point_count, Some(3));
        assert_eq!(detail.latest_chapter_title.as_deref(), Some("最新话"));
        assert_eq!(detail.latest_chapter_time.as_deref(), Some("2026-01-01"));
    }

    #[test]
    fn audio_payload_reads_counters_from_expand() {
        let detail = detail_from_audio_payload(
            &json!({
                "name": "有声甲",
                "expand": {
                    "chapterCount": 42,
                    "fav": 11,
                    "ticket": 6,
                    "pointCount": 8
                }
            }),
            9,
        );

        assert_eq!(detail.novel_id, 9);
        assert_eq!(detail.novel_name, "有声甲");
        assert_eq!(detail.chapter_count, Some(42));
        assert_eq!(detail.favorite_count, Some(11));
        assert_eq!(detail.ticket_count, Some(6));
        assert_eq!(detail.point_count, Some(8));
    }
}
