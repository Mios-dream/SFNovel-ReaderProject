//! SF App API 结构化错误分类与领域错误转换。

use crate::domain::error::{AppError, ErrorKind};
use serde_json::Value;

/// SF App 请求失败的结构化分类。
///
/// 同时保留 HTTP 状态、上游 JSON 业务状态以及透传的本地 `AppError`，
/// 用于区分会话失效、设备未登记、客户端版本限制、参数错误和账号风控。
#[derive(Debug)]
pub(crate) struct AppApiError {
    /// 传输层 HTTP 状态码；本地错误为 `0`。
    pub(super) http_status: u16,
    /// 上游 `status.httpCode` 业务状态码。
    pub(super) api_http_code: Option<i64>,
    /// 上游 `status.errorCode` 错误码。
    pub(super) api_error_code: Option<i64>,
    /// 上游返回并去除首尾空白后的错误说明。
    pub(super) message: Option<String>,
    /// 由 `AppError` 转入的原始本地错误；存在时转回 `AppError` 将原样保留其 `ErrorKind`。
    local_error: Option<AppError>,
}

impl AppApiError {
    /// 创建尚未获得 HTTP 响应的本地错误。
    ///
    /// # 参数
    /// - `message`：面向调用方的错误说明。
    pub(super) fn local(message: String) -> Self {
        Self {
            http_status: 0,
            api_http_code: None,
            api_error_code: None,
            message: Some(message),
            local_error: None,
        }
    }

    /// 创建带有 HTTP 状态码和说明文本的响应解析错误。
    ///
    /// # 参数
    /// - `http_status`：响应 HTTP 状态码。
    /// - `message`：失败原因说明。
    pub(super) fn http_message(http_status: u16, message: String) -> Self {
        Self {
            http_status,
            api_http_code: None,
            api_error_code: None,
            message: Some(message),
            local_error: None,
        }
    }

    /// 将网络传输失败转换为本地错误。
    ///
    /// # 参数
    /// - `error`：`reqwest` 返回的传输错误。
    pub(super) fn transport(error: reqwest::Error) -> Self {
        Self::local(format!("SF App 请求失败：{error}"))
    }

    /// 从上游响应状态和 JSON 数据体构造分类错误。
    ///
    /// # 参数
    /// - `http_status`：响应 HTTP 状态码。
    /// - `body`：上游返回的 JSON 错误数据体。
    pub(super) fn from_response(http_status: u16, body: &Value) -> Self {
        let status = body.get("status");
        Self {
            http_status,
            api_http_code: status
                .and_then(|value| value.get("httpCode"))
                .and_then(Value::as_i64),
            api_error_code: status
                .and_then(|value| value.get("errorCode"))
                .and_then(Value::as_i64),
            message: status
                .and_then(|value| value.get("msg"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToString::to_string),
            local_error: None,
        }
    }

    /// 判断失败是否表示当前设备尚未登记到该账号。
    pub(super) fn is_device_unregistered(&self) -> bool {
        self.api_error_code == Some(507)
            && (self.http_status == 401 || self.api_http_code == Some(401))
    }

    /// 判断失败是否表示登录 Cookie 已失效。
    pub(crate) fn is_session_expired(&self) -> bool {
        if self
            .local_error
            .as_ref()
            .is_some_and(AppError::is_unauthenticated)
        {
            return true;
        }
        let code = self
            .api_http_code
            .or_else(|| (self.http_status > 0).then_some(i64::from(self.http_status)));
        code == Some(401) && self.api_error_code != Some(507)
    }

    /// 判断失败是否表示作品已经在书架（口袋）中。
    ///
    /// 上游对重复加入返回 422/505「当前分类已经有该作品，不能添加」。对收藏而言
    /// 这与成功等价：目标状态已经达成，不该把「已收藏」显示为失败。
    pub(crate) fn is_already_in_pocket(&self) -> bool {
        self.api_error_code == Some(505)
            || self
                .message
                .as_deref()
                .is_some_and(|message| message.contains("已经有该作品"))
    }

    /// 判断失败是否表示接口只对官方客户端开放。
    ///
    /// 实测该拦截只取决于请求头里的 App 版本串，接口地址和参数都与官方客户端一致，
    /// 换 UA 只会把拒绝码从 417 变成 422，无法绕过。
    pub(super) fn is_client_version_gated(&self) -> bool {
        self.api_http_code == Some(417) || self.http_status == 417
    }

    /// 判断失败是否表示账号触发了风控，需要人工完成验证码。
    pub(crate) fn is_account_risk_controlled(&self) -> bool {
        if self
            .local_error
            .as_ref()
            .is_some_and(AppError::is_risk_control)
        {
            return true;
        }
        if self.api_error_code == Some(1146) {
            return true;
        }
        let code = self
            .api_http_code
            .or_else(|| (self.http_status > 0).then_some(i64::from(self.http_status)));
        code == Some(422)
            && self
                .message
                .as_deref()
                .is_some_and(|message| message.contains("风险"))
    }

    /// 将结构化错误转换为适合展示给用户的说明。
    ///
    /// # 返回
    /// 返回包含可操作提示的错误文本。
    pub(crate) fn describe(&self) -> String {
        let message = self
            .message
            .clone()
            .unwrap_or_else(|| "上游未返回说明".to_string());
        let code = self
            .api_http_code
            .or_else(|| (self.http_status > 0).then_some(i64::from(self.http_status)));
        if self.is_client_version_gated() {
            return format!("上游以客户端版本过低拒绝（417/782）：{message}");
        }
        if self.is_account_risk_controlled() {
            return format!(
                "账号触发了 SF 风控，需要人工验证（422）：{message}。请在官方 App 完成验证码验证后再试。"
            );
        }
        match (code, self.api_error_code) {
            (_, Some(507)) => {
                format!("SF App 要求先登记当前设备（401/507）：{message}")
            }
            (_, Some(614)) => format!("账号或密码错误（{}/614）：{message}", code.unwrap_or(0)),
            (Some(401), _) => {
                format!("SF App 会话失效或账号未授权（401）：{message}。请重新登录 App。")
            }
            (Some(403), _) => format!("SF App 没有访问权限（403）：{message}"),
            (Some(code), Some(error_code)) => {
                format!("SF App 请求返回 {code}（错误码 {error_code}）：{message}")
            }
            (Some(code), None) => format!("SF App 请求返回 {code}：{message}"),
            _ => message,
        }
    }
}

/// 输出与 `describe` 一致的纯文本，供日志与 `format!` 直接使用。
impl std::fmt::Display for AppApiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.describe())
    }
}

/// 把模块内的纯文本错误（响应字段缺失等）收进同一个错误类型。
impl From<String> for AppApiError {
    fn from(message: String) -> Self {
        Self::local(message)
    }
}

/// 将应用层错误透传进 API 错误通道，同时完整保留其原始 `ErrorKind`。
impl From<AppError> for AppApiError {
    fn from(error: AppError) -> Self {
        Self {
            http_status: 0,
            api_http_code: None,
            api_error_code: None,
            message: Some(error.to_string()),
            local_error: Some(error),
        }
    }
}

/// 把结构化上游错误转换为带分类的应用层错误。
///
/// 若内部携带原始本地 `AppError`，直接原样返回以保留 `ErrorKind`。
impl From<AppApiError> for AppError {
    fn from(error: AppApiError) -> Self {
        if let Some(local) = error.local_error {
            return local;
        }
        let kind = if error.is_session_expired() {
            ErrorKind::Unauthenticated
        } else if error.is_account_risk_controlled() {
            ErrorKind::RiskControl
        } else {
            ErrorKind::Upstream
        };
        AppError::new(kind, error.describe())
    }
}

#[cfg(test)]
mod tests {
    use super::AppApiError;
    use crate::domain::error::{AppError, ErrorKind};
    use serde_json::json;

    #[test]
    fn recognizes_duplicate_pocket_entry_as_idempotent_success() {
        let error = AppApiError::from_response(
            422,
            &json!({
                "status": {
                    "httpCode": 422,
                    "errorCode": 505,
                    "msg": "当前分类已经有该作品,不能添加"
                }
            }),
        );
        assert!(error.is_already_in_pocket());
    }

    #[test]
    fn does_not_swallow_other_upstream_failures() {
        let error = AppApiError::from_response(
            404,
            &json!({ "status": { "httpCode": 404, "errorCode": 404, "msg": "资源不存在" } }),
        );
        assert!(!error.is_already_in_pocket());
    }

    #[test]
    fn classifies_unregistered_device_session_expiry_and_risk_control() {
        let unregistered = AppApiError::from_response(
            401,
            &json!({ "status": { "httpCode": 401, "errorCode": 507, "msg": "设备未登记" } }),
        );
        assert!(unregistered.is_device_unregistered());
        assert!(!unregistered.is_session_expired());
        assert_eq!(AppError::from(unregistered).kind(), ErrorKind::Upstream);

        let expired = AppApiError::from_response(
            401,
            &json!({ "status": { "httpCode": 401, "errorCode": 401, "msg": "未登录" } }),
        );
        assert!(expired.is_session_expired());
        assert_eq!(AppError::from(expired).kind(), ErrorKind::Unauthenticated);

        let risk_by_code = AppApiError::from_response(
            422,
            &json!({ "status": { "httpCode": 422, "errorCode": 1146, "msg": "需验证" } }),
        );
        assert!(risk_by_code.is_account_risk_controlled());
        assert_eq!(AppError::from(risk_by_code).kind(), ErrorKind::RiskControl);

        let risk_by_msg = AppApiError::from_response(
            422,
            &json!({ "status": { "httpCode": 422, "errorCode": 999, "msg": "账号存在风险" } }),
        );
        assert!(risk_by_msg.is_account_risk_controlled());
        assert_eq!(AppError::from(risk_by_msg).kind(), ErrorKind::RiskControl);

        let gated = AppApiError::from_response(
            417,
            &json!({ "status": { "httpCode": 417, "errorCode": 782, "msg": "版本过低" } }),
        );
        assert!(gated.is_client_version_gated());
        assert!(gated.describe().contains("417/782"));
        assert_eq!(AppError::from(gated).kind(), ErrorKind::Upstream);
    }

    #[test]
    fn round_trip_from_app_error_preserves_error_kind() {
        for (original, expected) in [
            (AppError::invalid_input("编号无效"), ErrorKind::InvalidInput),
            (AppError::unauthenticated("未登录"), ErrorKind::Unauthenticated),
            (AppError::new(ErrorKind::RiskControl, "风控"), ErrorKind::RiskControl),
            (AppError::internal("内部错误"), ErrorKind::Internal),
        ] {
            let api_error = AppApiError::from(original);
            let restored = AppError::from(api_error);
            assert_eq!(restored.kind(), expected);
        }
    }
}
