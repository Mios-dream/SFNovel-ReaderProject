//! GitHub Release 版本检测与 SemVer 比较。

use crate::domain::error::{AppError, AppResult};
use crate::domain::update::UpdateInfo;
use serde::Deserialize;
use std::cmp::Ordering;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::AppHandle;

/// GitHub 最新 Release 接口地址。
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Mios-dream/SFNovel-ReaderProject/releases/latest";

/// 进程级共享更新检测 HTTP 客户端。
static UPDATER_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// 返回用于 GitHub 更新检测的共享 HTTP 客户端。
fn updater_client() -> &'static reqwest::Client {
    UPDATER_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .expect("构建更新检测客户端失败：静态配置，不会失败")
    })
}

/// GitHub Releases API 返回的必要字段。
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    html_url: String,
    draft: bool,
    prerelease: bool,
}

/// 读取 GitHub 最新 Release，并按 SemVer 判断是否高于当前版本。
pub(crate) async fn check(app: &AppHandle) -> AppResult<Option<UpdateInfo>> {
    let release = updater_client()
        .get(LATEST_RELEASE_API)
        .header(reqwest::header::USER_AGENT, "sf-novel-flow")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| AppError::upstream(format!("检查更新失败：{error}")))?
        .error_for_status()
        .map_err(|error| AppError::upstream(format!("检查更新失败：{error}")))?
        .json::<Release>()
        .await
        .map_err(|error| AppError::upstream(format!("更新信息格式无效：{error}")))?;

    if release.draft || release.prerelease {
        return Ok(None);
    }

    let current_version = app.package_info().version.to_string();
    let tag = release.tag_name.trim();
    let version = tag
        .strip_prefix('v')
        .or_else(|| tag.strip_prefix('V'))
        .unwrap_or(tag)
        .to_string();
    if !is_newer(&version, &current_version) {
        return Ok(None);
    }

    Ok(Some(UpdateInfo {
        current_version,
        version,
        notes: release.body,
        release_url: release.html_url.trim().to_string(),
    }))
}

/// 按 SemVer 2.0.0 规则解析出的版本核心段与可选预发布标识。
struct SemVer<'a> {
    core: Vec<u64>,
    prerelease: Option<Vec<&'a str>>,
}

/// 将纯 ASCII 数字段解析为非负整数；空串或含非数字字符时返回 `None`。
fn parse_numeric_segment(segment: &str) -> Option<u64> {
    if !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit()) {
        segment.parse::<u64>().ok()
    } else {
        None
    }
}

/// 解析版本字符串：去除前导 `v`/`V`，剥离 `+build` 元数据，拆分 `-prerelease`。
///
/// 核心段为空或包含非数字字符、预发布段含空标识时返回 `None`。
fn parse_semver(raw: &str) -> Option<SemVer<'_>> {
    let trimmed = raw.trim();
    let without_prefix = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let without_build = without_prefix
        .split_once('+')
        .map_or(without_prefix, |(left, _)| left);
    let (core_str, prerelease_str) = match without_build.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (without_build, None),
    };
    if core_str.is_empty() {
        return None;
    }
    let core = core_str
        .split('.')
        .map(parse_numeric_segment)
        .collect::<Option<Vec<_>>>()?;
    let prerelease = match prerelease_str {
        Some(pre) => {
            let parts = pre.split('.').collect::<Vec<_>>();
            if parts.iter().any(|part| part.is_empty()) {
                return None;
            }
            Some(parts)
        }
        None => None,
    };
    Some(SemVer { core, prerelease })
}

/// 按 SemVer 2.0.0 比较单个预发布标识符。
fn cmp_prerelease_ident(left: &str, right: &str) -> Ordering {
    match (parse_numeric_segment(left), parse_numeric_segment(right)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => left.cmp(right),
    }
}

/// 按 SemVer 2.0.0 规则比较两个已解析版本；核心段相同时正式版高于预发布版。
fn cmp_semver(left: &SemVer<'_>, right: &SemVer<'_>) -> Ordering {
    let len = left.core.len().max(right.core.len());
    for index in 0..len {
        let a = left.core.get(index).copied().unwrap_or(0);
        let b = right.core.get(index).copied().unwrap_or(0);
        let ord = a.cmp(&b);
        if ord != Ordering::Equal {
            return ord;
        }
    }
    match (&left.prerelease, &right.prerelease) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            for (ia, ib) in a.iter().zip(b.iter()) {
                let ord = cmp_prerelease_ident(ia, ib);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            a.len().cmp(&b.len())
        }
    }
}

/// 判断 `latest` 是否严格高于 `current`；任一版本号非法时返回 `false`。
fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(latest), Some(current)) => cmp_semver(&latest, &current) == Ordering::Greater,
        _ => false,
    }
}
