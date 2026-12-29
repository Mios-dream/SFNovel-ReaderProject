use super::super::device::{device_profile, update_device_profile, DeviceProfile};
use super::cache;
use super::constants::{
    APP_ACCEPT, COMIC_ANONYMOUS_DEVICE_ID, SF_API_HOST, SF_API_PASSWORD, SF_API_USER,
};
use super::error::AppApiError;
use super::signing::security_header;
use crate::adapters::sfacg::cookie::{filter_cookie_header, has_cookie_name};
use crate::adapters::sfacg::http;
use crate::domain::error::AppResult;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

/// 自动设备登记在整个进程内最多尝试一次，避免多个下载客户端重复登记。
static AUTO_DEVICE_REGISTRATION_ATTEMPTED: AtomicBool = AtomicBool::new(false);

/// 仅发送已签名的 SF App API 请求，并持有经过过滤的 App 会话快照。
pub(crate) struct AppClient {
    /// 使用官方 App 请求画像的 HTTP 客户端。
    pub(super) client: reqwest::Client,
    /// 仅保留 SF App 会话所需 Cookie 的请求头值。
    pub(super) app_cookie: Option<String>,
}

impl AppClient {
    /// 使用全局设备身份和 App 会话快照创建 API 客户端。
    pub(crate) fn new(app_cookie: Option<String>) -> Result<Self, AppApiError> {
        let user_agent = device_profile().map_err(AppApiError::from)?.user_agent();
        let app_cookie = app_cookie
            .and_then(|cookie| filter_cookie_header(&cookie, &[".SFCommunity", "session_APP"]));
        let client = http::app_client(&user_agent);
        Ok(Self { client, app_cookie })
    }

    /// 判断此客户端是否持有包含 `session_APP` 的 App 会话。
    pub(crate) fn has_session(&self) -> bool {
        self.app_cookie
            .as_deref()
            .is_some_and(|cookie| has_cookie_name(cookie, "session_APP"))
    }

    /// 返回规范化后的 App 会话 Cookie，用于按会话区分本地签到记录。
    pub(crate) fn session_cookie(&self) -> Option<&str> {
        self.app_cookie.as_deref()
    }

    /// 读取当前设备身份快照。
    pub(super) fn device_snapshot(&self) -> AppResult<DeviceProfile> {
        device_profile()
    }

    /// 更新全局设备身份。
    pub(super) fn update_device(
        &self,
        update: impl FnOnce(&mut DeviceProfile),
    ) -> AppResult<()> {
        update_device_profile(update)
    }

    /// 创建需要 App 会话的资源请求。
    ///
    /// App API 返回的媒体地址与 App Cookie 绑定，不能复用网页静态资源请求。
    pub(crate) fn asset_request(
        &self,
        url: &str,
        referer: &str,
        accept: &str,
    ) -> reqwest::RequestBuilder {
        let mut request = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, accept)
            .header(reqwest::header::REFERER, referer);
        if let Some(cookie) = self.app_cookie.as_deref() {
            request = request.header(reqwest::header::COOKIE, cookie);
        }
        request
    }

    /// 按固定请求指纹构建一个已签名的 App API 请求。
    ///
    /// 每次请求都会生成新的 UUID nonce，并重新读取当前设备渠道。
    pub(super) fn signed_request(
        &self,
        method: reqwest::Method,
        path: &str,
        include_session: bool,
    ) -> Result<reqwest::RequestBuilder, AppApiError> {
        let device = self.device_snapshot().map_err(AppApiError::from)?;
        self.signed_request_with_device(method, path, include_session, &device)
    }

    /// 使用指定设备身份构建签名请求。
    fn signed_request_with_device(
        &self,
        method: reqwest::Method,
        path: &str,
        include_session: bool,
        device: &DeviceProfile,
    ) -> Result<reqwest::RequestBuilder, AppApiError> {
        let nonce = Uuid::new_v4().to_string().to_uppercase();
        // 官方移出书架接口 `DELETE /user/pockets/entities` 带 JSON 请求体，
        // 所以 DELETE 同样需要 application/json 头。
        let has_json_body = method == reqwest::Method::POST
            || method == reqwest::Method::PUT
            || method == reqwest::Method::DELETE;
        let mut request = self
            .client
            .request(method, format!("{SF_API_HOST}{path}"))
            .basic_auth(SF_API_USER, Some(SF_API_PASSWORD))
            .header("Accept-Charset", "UTF-8")
            .header("Accept", APP_ACCEPT)
            .header(reqwest::header::USER_AGENT, device.user_agent())
            .header(
                "SFSecurity",
                security_header(device, &nonce).map_err(AppApiError::from)?,
            );
        if has_json_body {
            request = request.header("Content-Type", "application/json; charset=UTF-8");
        }
        if include_session {
            if let Some(cookie) = self.app_cookie.as_deref() {
                request = request.header(reqwest::header::COOKIE, cookie);
            }
        }
        Ok(request)
    }

    /// 构建漫画兼容接口请求。
    ///
    /// 未登录时没有本机设备登记，使用已验证可匿名的设备身份。
    fn comic_signed_request(&self, path: &str) -> Result<reqwest::RequestBuilder, AppApiError> {
        let mut device = self.device_snapshot().map_err(AppApiError::from)?;
        if !self.has_session() {
            device.device_id = COMIC_ANONYMOUS_DEVICE_ID.to_string();
            device.manufacturer = "tencent".to_string();
            device.init_channel = "TENCENT".to_string();
        }
        self.signed_request_with_device(reqwest::Method::GET, path, true, &device)
    }

    /// 生成当前凭证和请求参数对应的缓存键。
    fn cache_key(&self, path: &str, query: &[(&str, String)], include_session: bool) -> String {
        let cookie = if include_session {
            self.app_cookie.as_deref()
        } else {
            None
        };
        cache::key(include_session, cookie, path, query)
    }

    /// 请求漫画兼容接口。`417/782` 可能由 nonce 触发，换新 nonce 最多重试一次。
    pub(crate) async fn get_comic_data(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, AppApiError> {
        let key = self.cache_key(path, query, true);
        if let Some(data) = cache::get(&key) {
            return Ok(data);
        }
        let mut last_error = None;
        for _ in 0..3 {
            let response = self
                .comic_signed_request(path)?
                .query(query)
                .send()
                .await
                .map_err(AppApiError::transport)?;
            match Self::parse_response(response, path).await {
                Ok(data) => {
                    cache::insert(key, data.clone());
                    return Ok(data);
                }
                Err(error) if error.is_client_version_gated() => last_error = Some(error),
                Err(error) => return Err(error),
            }
        }
        Err(last_error.unwrap_or_else(|| AppApiError::local("SF 漫画接口请求失败".to_string())))
    }

    /// 请求一个已签名的 SF App API 资源，并拆开其 `data` 数据包。
    ///
    /// 首次遇到 `401/507` 时会登记当前设备并重试一次。登记必须使用同一次安装的
    /// `deviceId`，否则会形成新的设备身份。
    ///
    /// # 错误
    /// 请求失败、上游拒绝请求、设备登记失败或响应不是有效 JSON 时返回错误。
    pub(crate) async fn get_data(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, AppApiError> {
        let key = self.cache_key(path, query, true);
        if let Some(data) = cache::get(&key) {
            return Ok(data);
        }
        let data = self.get_data_inner(path, query, true).await?;
        cache::insert(key, data.clone());
        Ok(data)
    }

    /// 忽略缓存请求 App API 资源，并刷新对应缓存。
    pub(crate) async fn get_data_uncached(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, AppApiError> {
        let key = self.cache_key(path, query, true);
        cache::remove(&key);
        let data = self.get_data_inner(path, query, true).await?;
        cache::insert(key, data.clone());
        Ok(data)
    }

    /// 只让指定 GET 请求的进程内缓存失效，不重新请求也不写回缓存。
    ///
    /// 收藏写操作之后调用：下一次读取会重新请求上游，不会继续用五分钟前的快照。
    pub(crate) fn invalidate_get(&self, path: &str, query: &[(&str, String)]) {
        cache::remove(&self.cache_key(path, query, true));
    }

    /// 按路径片段清理进程内 GET 缓存，供购买章节后刷新目录与正文缓存。
    pub(super) fn invalidate_matching(&self, predicate: impl Fn(&str) -> bool) {
        cache::remove_matching(predicate);
    }

    /// 请求 App API 资源，并保留可分类的上游失败信息。
    pub(crate) async fn get_data_typed(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, AppApiError> {
        self.get_data_inner(path, query, true).await
    }

    /// 发送 GET 请求，并按需处理一次设备登记重试。
    async fn get_data_inner(
        &self,
        path: &str,
        query: &[(&str, String)],
        allow_registration: bool,
    ) -> Result<Value, AppApiError> {
        match self.send_get(path, query).await {
            Ok(data) => Ok(data),
            Err(error)
                if allow_registration && error.is_device_unregistered() && self.has_session() =>
            {
                if AUTO_DEVICE_REGISTRATION_ATTEMPTED.swap(true, Ordering::AcqRel) {
                    return Err(error);
                }
                match self.register_device().await {
                    Ok(()) => self.send_get(path, query).await,
                    Err(registration_error) => Err(AppApiError::local(format!(
                        "{}；自动设备登记失败：{registration_error}",
                        error.describe(path)
                    ))),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// 执行一次签名 GET 请求，并保留可分类的上游失败信息。
    pub(super) async fn send_get(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, AppApiError> {
        let response = self
            .signed_request(reqwest::Method::GET, path, true)?
            .query(query)
            .send()
            .await
            .map_err(AppApiError::transport)?;
        Self::parse_response(response, path).await
    }

    /// 读取当前账号持有的月票数量。
    ///
    /// App 通过 `HEAD /user/tickets` 的 `X-Total-Count` 响应头返回数量。
    pub(super) async fn get_user_ticket_count(&self) -> Result<Option<i64>, AppApiError> {
        let response = self
            .signed_request(reqwest::Method::HEAD, "/user/tickets", true)?
            .send()
            .await
            .map_err(AppApiError::transport)?;
        let status = response.status();
        if !status.is_success() {
            let error = AppApiError::from_response(status.as_u16(), &Value::Null);
            log_debug!(
                "[sfacg] App request rejected: path=/user/tickets, http={}, api_code={:?}, error_code={:?}",
                status.as_u16(),
                error.api_http_code,
                error.api_error_code,
            );
            return Err(error);
        }
        Ok(response
            .headers()
            .get("X-Total-Count")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<i64>().ok()))
    }

    /// 判断上游响应是否真的成功。
    ///
    /// 除 HTTP 状态外还要检查 `status.httpCode` 与 `status.errorCode`：上游可能用
    /// HTTP 200 包装业务失败，只看 HTTP 状态会把「删除未生效」当成成功。
    fn is_successful_response(http_status: u16, body: &Value) -> bool {
        let status = body.get("status");
        let api_http_code = status
            .and_then(|value| value.get("httpCode"))
            .and_then(Value::as_i64);
        let api_error_code = status
            .and_then(|value| value.get("errorCode"))
            .and_then(Value::as_i64);
        (200..300).contains(&http_status)
            && api_http_code.is_none_or(|code| (200..300).contains(&code))
            && api_error_code.is_none_or(|code| code < 400)
    }

    /// 解析 App API 响应：成功时拆出 `data`，失败时保留可分类的上游状态。
    async fn parse_response(response: reqwest::Response, path: &str) -> Result<Value, AppApiError> {
        let http_status = response.status().as_u16();
        let bytes = response.bytes().await.map_err(|error| AppApiError {
            http_status,
            api_http_code: None,
            api_error_code: None,
            message: Some(format!("SF App 响应读取失败：{error}")),
        })?;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice::<Value>(&bytes).map_err(|error| AppApiError {
                http_status,
                api_http_code: None,
                api_error_code: None,
                message: Some(format!("SF App 响应格式无效：{error}")),
            })?
        };
        if !Self::is_successful_response(http_status, &body) {
            let error = AppApiError::from_response(http_status, &body);
            log_debug!(
                "[sfacg] App request rejected: path={path}, http={http_status}, api_code={:?}, error_code={:?}",
                error.api_http_code, error.api_error_code,
            );
            return Err(error);
        }
        Ok(body.get("data").cloned().unwrap_or(body))
    }

    /// 匿名请求 SF App API 资源，并拆开其 `data` 数据包。
    ///
    /// “匿名”仅指不附带 `.SFCommunity` 或 `session_APP`；协议 Basic Auth、
    /// 请求签名和安装设备标识仍是 App API 的必要请求字段。
    pub(crate) async fn get_public_data(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, AppApiError> {
        let key = self.cache_key(path, query, false);
        if let Some(data) = cache::get(&key) {
            return Ok(data);
        }
        let response = self
            .signed_request(reqwest::Method::GET, path, false)?
            .query(query)
            .send()
            .await
            .map_err(AppApiError::transport)?;
        let data = Self::parse_response(response, path).await?;
        cache::insert(key, data.clone());
        Ok(data)
    }

    /// 发送已签名 JSON POST 请求，并返回拆开的数据载荷。
    ///
    /// 此方法仅供请求体由 App 协议定义的原生层集成调用，任意渲染进程载荷不能到达此处。
    pub(crate) async fn post_data(&self, path: &str, body: &Value) -> Result<Value, AppApiError> {
        self.post_data_inner(path, body, true).await
    }

    /// 发送已签名 JSON PUT 请求，并返回拆开的数据载荷。
    pub(crate) async fn put_data(&self, path: &str, body: &Value) -> Result<Value, AppApiError> {
        let response = self
            .signed_request(reqwest::Method::PUT, path, true)?
            .json(body)
            .send()
            .await
            .map_err(AppApiError::transport)?;
        Self::parse_response(response, path).await
    }

    /// 发送已签名的 DELETE 请求；官方移出书架接口需要 JSON 请求体。
    ///
    /// 上游对不存在的实体或错误的 `tid` 也可能返回 200 成功信封，因此这里只按
    /// 统一规则校验 HTTP 状态与业务状态码，删除是否生效仍由调用方回读书架确认。
    pub(crate) async fn delete_data(&self, path: &str, body: &Value) -> Result<(), AppApiError> {
        let response = self
            .signed_request(reqwest::Method::DELETE, path, true)?
            .json(body)
            .send()
            .await
            .map_err(AppApiError::transport)?;
        Self::parse_response(response, path).await.map(|_| ())
    }

    /// 发送不带 App 会话的 JSON POST 请求，用于冷启动设备登记。
    pub(crate) async fn post_public_data(&self, path: &str, body: &Value) -> Result<Value, AppApiError> {
        self.post_data_inner(path, body, false).await
    }

    /// 发送 JSON POST 请求，并按需附带 App 会话。
    async fn post_data_inner(
        &self,
        path: &str,
        body: &Value,
        include_session: bool,
    ) -> Result<Value, AppApiError> {
        let response = self
            .signed_request(reqwest::Method::POST, path, include_session)?
            .json(body)
            .send()
            .await
            .map_err(AppApiError::transport)?;
        Self::parse_response(response, path).await
    }
}

#[cfg(test)]
mod tests {
    use super::AppClient;
    use serde_json::json;

    #[test]
    fn accepts_successful_app_envelope() {
        assert!(AppClient::is_successful_response(
            200,
            &json!({
                "status": { "httpCode": 200, "errorCode": 200, "msg": "cost0=1.0" },
                "data": []
            })
        ));
    }

    #[test]
    fn rejects_business_failure_wrapped_in_http_200() {
        assert!(!AppClient::is_successful_response(
            200,
            &json!({
                "status": { "httpCode": 200, "errorCode": 505, "msg": "删除失败" }
            })
        ));
    }

    #[test]
    fn rejects_http_failure_and_accepts_empty_response() {
        assert!(!AppClient::is_successful_response(404, &json!({})));
        assert!(!AppClient::is_successful_response(
            200,
            &json!({ "status": { "httpCode": 422, "errorCode": 505 } })
        ));
        assert!(AppClient::is_successful_response(204, &json!(null)));
    }
}
