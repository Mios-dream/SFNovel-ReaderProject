//! App 登录、账户资料查询与设备登记流程。

use super::error::AppApiError;
use crate::adapters::sfacg::cookie::{filter_cookie_header, has_cookie_name};
use crate::adapters::sfacg::device::{DeviceProfile, SF_APP_VERSION, SF_PACKAGE};
use crate::domain::auth::UserProfile;
use crate::domain::error::AppError;
use serde_json::Value;

/// 登录后读取账号资料时请求的扩展字段。
const SF_USER_EXPAND: &str = "vipInfo,welfareCoin,isRealNameAuth,realnameinfo,changeNickNameInfo,welfareMoney,redpacketCode,useWelfaresys,usedRedpacketCode,hasOrderChapWithFireMoney,hasUnlockChapWithAd,hasActiveUnlockChapWithAd,hasOrderedVipChaps,hasPaidFirstTime,growup,newVip,sex,member,dianyamember,birthday,teenager,accountException,optionCard";

/// 构建冷启动设备登记体。
fn startup_device_body(device: &DeviceProfile) -> Value {
    let mut body = serde_json::json!({
        "originUa": device.origin_ua(),
        "accountId": 0,
        "package": SF_PACKAGE,
        "webViewUA": device.web_view_ua(),
        "abi": device.abi(),
        "deviceId": device.device_id,
        "version": SF_APP_VERSION,
        "pushInfo": [{ "channelName": "umeng" }],
    });
    if !device.oa_id.is_empty() {
        body["oaID"] = Value::String(device.oa_id.clone());
    }
    body
}

/// 构建登录后的基础设备登记体。
fn basic_device_body(device: &DeviceProfile, account_id: i64) -> Value {
    let mut body = serde_json::json!({
        "originUa": device.origin_ua(),
        "accountId": account_id,
        "package": SF_PACKAGE,
        "webViewUA": device.web_view_ua(),
        "abi": device.abi(),
        "deviceId": device.device_id,
        "version": SF_APP_VERSION,
    });
    if !device.oa_id.is_empty() {
        body["oaID"] = Value::String(device.oa_id.clone());
    }
    body
}

/// 构建包含厂商与推送信息的完整设备登记体。
fn full_device_body(device: &DeviceProfile, account_id: i64) -> Value {
    let mut body = serde_json::json!({
        "originUa": device.origin_ua(),
        "accountId": account_id,
        "package": SF_PACKAGE,
        "webViewUA": device.web_view_ua(),
        "abi": device.abi(),
        "deviceId": device.device_id,
        "version": SF_APP_VERSION,
        "pushInfo": device.push_info(),
    });
    if !device.manufacturer_token.is_empty() {
        body["manufacturerToken"] = Value::String(device.manufacturer_token.clone());
    }
    if !device.oa_id.is_empty() {
        body["oaID"] = Value::String(device.oa_id.clone());
    }
    if !device.manufacturer.is_empty() {
        body["manufacturer"] = Value::String(device.manufacturer.clone());
    }
    body
}

/// 构建设备激活体。注意字段名是大写 `originUA`。
fn conversion_body(device: &DeviceProfile) -> Value {
    let mut body = serde_json::json!({
        "originUA": device.origin_ua(),
        "webViewUA": device.web_view_ua(),
        "action": "active",
    });
    if !device.oa_id.is_empty() {
        body["oaID"] = Value::String(device.oa_id.clone());
    }
    body
}

impl super::AppClient {
    /// 使用刚取得的 App 会话登记当前安装。
    ///
    /// 登录命令创建 `SfSource` 时，进程内会话仍不包含本次登录的 Cookie。
    /// 因此显式构建一个仅使用该 Cookie 的客户端，避免拿登录前快照或旧会话上报。
    pub(crate) async fn register_device_for_session(&self, app_cookie: &str) -> Result<(), AppApiError> {
        let client = Self::new(Some(app_cookie.to_string()))?;
        client.register_device().await
    }

    /// 冷启动设备登记、读取渠道、完整登记并激活。
    ///
    /// 首步冷启动登记使用本地克隆的空渠道设备画像发送，避免在登录尚未成功前清空
    /// 全局持久化 `init_channel`。
    async fn startup_device_flow(&self) -> Result<(), AppApiError> {
        let mut startup_device = self.device_snapshot()?;
        startup_device.init_channel.clear();
        self.post_public_data_with_device(
            "/user/androiddeviceinfos",
            &startup_device_body(&startup_device),
            &startup_device,
        )
        .await?;
        self.refresh_device_info().await?;
        let device = self.device_snapshot()?;
        self.post_public_data("/user/androiddeviceinfos", &full_device_body(&device, 0))
            .await?;
        self.post_public_data(
            "/user/androiddeviceinfos/conversions",
            &conversion_body(&device),
        )
        .await?;
        Ok(())
    }

    /// 绕过进程内缓存读取服务端登记的 OAID 和 `initChannel`，并更新设备状态。
    async fn refresh_device_info(&self) -> Result<(), AppApiError> {
        let device = self.device_snapshot()?;
        let query = [
            ("deviceId", device.device_id.clone()),
            ("package", SF_PACKAGE.to_string()),
        ];
        let data = self
            .get_public_data_uncached("/user/androiddeviceinfos", &query)
            .await?;
        let oa_id = data
            .get("oaID")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        let init_channel = data
            .get("initChannel")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        if oa_id.is_none() && init_channel.is_none() {
            return Ok(());
        }
        self.update_device(|device| {
            if let Some(value) = oa_id {
                device.oa_id = value;
            }
            if let Some(value) = init_channel {
                device.init_channel = value;
            }
        })
        .map_err(AppApiError::from)
    }

    /// 将当前安装登记到已登录账号。
    ///
    /// 官方 App 在登录后读取账号编号，再提交基础设备登记并上报激活。
    /// 部分内容接口在设备未登记时返回 `401/507`，因此这里必须使用与请求签名
    /// 相同的 `deviceId`。
    pub(crate) async fn register_device(&self) -> Result<(), AppApiError> {
        let user = self
            .send_get("/user", &[("expand", SF_USER_EXPAND.to_string())])
            .await?;
        let account_id = user
            .get("accountId")
            .and_then(Value::as_i64)
            .ok_or_else(|| AppApiError::local("SF App 未返回账户编号".to_string()))?;
        if account_id <= 0 {
            return Err(AppApiError::local("SF 账号编号无效".to_string()));
        }
        if self.device_snapshot()?.init_channel.is_empty() {
            self.refresh_device_info().await?;
        }
        let device = self.device_snapshot()?;
        self.post_data(
            "/user/androiddeviceinfos",
            &basic_device_body(&device, account_id),
        )
        .await?;
        self.post_data(
            "/user/androiddeviceinfos/conversions",
            &conversion_body(&device),
        )
        .await?;
        Ok(())
    }

    /// 通过 App 端点登录，并仅返回包含有效 `session_APP` 的 App Cookie。
    ///
    /// 登录前按官方 App 顺序完成设备登记、渠道读取、完整登记和激活；上游拒绝时
    /// 保留结构化 `AppApiError`（含 `RiskControl` 等分类），不再降级包装为本地错误。
    ///
    /// # 错误
    /// 登录失败、触发风控、上游未返回 `session_APP` 会话或响应无效时返回错误。
    pub(crate) async fn login_with_password(
        &self,
        username: &str,
        password: &str,
    ) -> Result<String, AppApiError> {
        self.startup_device_flow().await?;
        let response = self
            .signed_request(reqwest::Method::POST, "/sessions", false)?
            .json(&serde_json::json!({
                "username": username,
                "password": password,
                "shuMeiId": "",
            }))
            .send()
            .await
            .map_err(|error| AppError::upstream(format!("SF App 登录请求失败：{error}")))?;
        let status = response.status();
        let set_cookies = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|header| header.to_str().ok())
            .filter_map(|header| header.split(';').next())
            .collect::<Vec<_>>()
            .join("; ");
        let cookie = filter_cookie_header(&set_cookies, &[".SFCommunity", "session_APP"]);
        let body = response.json::<Value>().await.unwrap_or(Value::Null);
        if !Self::is_successful_response(status.as_u16(), &body) {
            let error = AppApiError::from_response(status.as_u16(), &body);
            log_warn!(
                "[sfacg] App login rejected: http={}, api_code={:?}, error_code={:?}",
                status.as_u16(),
                error.api_http_code,
                error.api_error_code,
            );
            return Err(error);
        }
        cookie
            .filter(|value| has_cookie_name(value, "session_APP"))
            .ok_or_else(|| {
                AppApiError::local("SF App 登录成功但未返回有效 App 会话 Cookie".to_string())
            })
    }

    /// 读取当前账号资料。
    ///
    /// # 错误
    /// 会话失效、设备未登记或上游返回异常时返回错误。
    pub(crate) async fn get_user_profile(&self) -> Result<UserProfile, AppApiError> {
        if self
            .device_snapshot()
            .map_err(AppApiError::from)?
            .init_channel
            .is_empty()
        {
            if let Err(error) = self.refresh_device_info().await {
                log_warn!("[sfacg] App device channel refresh failed: {error}");
            }
        }
        let user = self
            .get_data_typed("/user", &[("expand", "welfareCoin".to_string())])
            .await?;
        let money = self.get_data_typed("/user/money", &[]).await?;
        let monthly_ticket = match self.get_user_ticket_count().await {
            Ok(count) => count,
            Err(error) if error.is_session_expired() => return Err(error),
            Err(error) if error.is_account_risk_controlled() => return Err(error),
            Err(error) => {
                log_debug!(
                    "[sfacg] App ticket count unavailable: {}",
                    error.to_string()
                );
                None
            }
        };
        let account_id = user
            .get("accountId")
            .and_then(Value::as_i64)
            .ok_or_else(|| AppApiError::local("SF 登录会话可能已失效".to_string()))?;
        Ok(UserProfile {
            account_id,
            nick_name: user
                .get("nickName")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("SF 用户")
                .to_string(),
            avatar: user
                .get("avatar")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            vip_details_available: true,
            vip_system: "legacy".to_string(),
            fire_money_remain: money.get("fireMoneyRemain").and_then(Value::as_i64),
            coupons_remain: money.get("couponsRemain").and_then(Value::as_i64),
            monthly_ticket,
            vip_level: money.get("vipLevel").and_then(Value::as_i64).unwrap_or(0),
            vip_name: String::new(),
        })
    }
}
