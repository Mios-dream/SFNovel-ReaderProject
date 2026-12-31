//! 签到与奖励领取命令。

use crate::adapters::storage::SigninLog;
use crate::application::signin::SigninService;
use crate::domain::error::AppResult;
use crate::domain::signin::{business_day, SigninNotice, SigninOverview};
use std::time::SystemTime;

#[tauri::command]
/// 读取签到页的全部只读数据。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
///
/// # 错误
/// 未登录 App 或上游接口失败时返回错误消息。
pub(crate) async fn get_signin_overview(app: tauri::AppHandle) -> AppResult<SigninOverview> {
    let remote = super::remote(&app).await?;
    SigninService::new(&remote).overview().await
}

#[tauri::command]
/// 提交一次签到；仅当签到日期等于当前东八区业务日时写入自动签到记录。
///
/// 补签历史日期不覆写当天自动签到记录；手动签到当天时用户已看到结果，因此标记为
/// 已提示，启动时不再重复弹窗。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `date`：`YYYY-MM-DD` 格式的签到日期。
///
/// # 错误
/// 日期格式非法、未登录 App 或上游拒绝签到时返回错误消息。
pub(crate) async fn submit_signin(app: tauri::AppHandle, date: String) -> AppResult<()> {
    let remote = super::remote(&app).await?;
    SigninService::new(&remote).sign_in(&date).await?;
    if date != business_day(SystemTime::now()) {
        return Ok(());
    }
    let Some(cookie) = remote.app_cookie() else {
        return Ok(());
    };
    let Ok(log) = SigninLog::for_app(&app) else {
        return Ok(());
    };
    let notice = SigninNotice {
        day: date,
        success: true,
        message: "签到成功".to_string(),
        pending: false,
    };
    if let Err(error) = log.save(cookie, &notice) {
        log_warn!("手动签到记录写入失败：{error}");
    }
    Ok(())
}

#[tauri::command]
/// 领取一条签到奖励。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `config_id`：奖励配置编号。
///
/// # 错误
/// 编号非法、未登录 App 或上游接口失败时返回错误消息。
pub(crate) async fn claim_signin_reward(app: tauri::AppHandle, config_id: i64) -> AppResult<()> {
    let remote = super::remote(&app).await?;
    SigninService::new(&remote).claim_reward(config_id).await
}

#[tauri::command]
/// 读取自动签到最近一次结果；`consume` 为真时同时标记为已提示。
///
/// # 参数
/// - `app`：Tauri 应用句柄。
/// - `consume`：为 `true` 时只返回尚未提示的记录并清除待提示状态。
///
/// # 错误
/// 自动签到记录文件无法读取或写入时返回错误消息。
pub(crate) async fn signin_notice(
    app: tauri::AppHandle,
    consume: bool,
) -> AppResult<Option<SigninNotice>> {
    let remote = super::remote(&app).await?;
    let Some(cookie) = remote.app_cookie() else {
        return Ok(None);
    };
    let log = SigninLog::for_app(&app)?;
    if consume {
        log.take_pending(cookie)
    } else {
        log.read(cookie)
    }
}
