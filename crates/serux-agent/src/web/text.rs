//! Fixed results of the web tools (DESIGN.md 4.9.14, "错误类别与本地化"). Each is
//! compiled into the program and holds no target, query or response body, so it
//! can go to the model, the record and the card as it is.

use serux_web::WebError;

use super::gate::DenyReason;
use crate::redact::web::WebRedactError;

pub const DISABLED: &str = "没有已启用的联网搜索服务，联网工具不可用。请 FAE 在设置里添加并启用。";
pub const NOT_ALLOWED: &str = "网络策略不允许访问这个目标，没有发出请求。";
pub const PRIVATE: &str = "目标是本机或内网地址，不能读取。";
pub const INVALID: &str = "地址无效：只能读取不含用户名和口令的 http 或 https 地址。";
pub const USER_DENIED: &str = "用户拒绝了这次联网，本回合不再询问。请基于已有信息回答。";
pub const QUOTA: &str = "本回合的联网次数已用完。请基于已读到的内容给出结论。";
pub const REDACTED: &str =
    "查询或地址脱敏后没有剩下足够的内容，没有发出请求。请换一种不含本地信息的说法。";
pub const REDACTOR_FAILED: &str = "脱敏失败，没有发出请求。";
pub const AUTH: &str = "搜索服务拒绝了密钥，没有结果。请 FAE 检查设置里的密钥。";
pub const RATE_LIMITED: &str = "搜索服务繁忙或限流，重试后仍失败。";
pub const TIMEOUT: &str = "联网请求超时，没有结果。";
pub const UNREACHABLE: &str = "联网请求没有成功：连接失败或对方没有给出可用的回答。";
pub const UNSUPPORTED: &str = "这个页面的内容类型或编码不支持读取（只读文本和 UTF-8）。";
pub const HTTP_STATUS: &str = "网站返回了错误状态，没有可返回的内容。";
pub const STOPPED: &str = "已停止，没有发出请求。";
/// Until the person can be asked (T89d) a call that needs an answer does not run.
pub const NEEDS_ANSWER: &str = "这次联网需要用户确认，当前还不能询问，没有执行。";

pub fn deny(reason: DenyReason) -> &'static str {
    match reason {
        DenyReason::Disabled => DISABLED,
        DenyReason::Invalid => INVALID,
        DenyReason::Private => PRIVATE,
        DenyReason::UserDenied => USER_DENIED,
        DenyReason::Quota => QUOTA,
    }
}

pub fn redact_error(error: WebRedactError) -> &'static str {
    match error {
        WebRedactError::Redacted | WebRedactError::UrlChanged => REDACTED,
        WebRedactError::Failed => REDACTOR_FAILED,
    }
}

pub fn web_error(error: WebError) -> &'static str {
    match error {
        WebError::EgressDenied => NOT_ALLOWED,
        WebError::Auth => AUTH,
        WebError::RateLimited { .. } => RATE_LIMITED,
        WebError::Timeout => TIMEOUT,
        WebError::Unreachable | WebError::BadResponse(_) | WebError::BadConfig(_) => UNREACHABLE,
        WebError::InvalidUrl => INVALID,
        WebError::PrivateAddress => PRIVATE,
        WebError::Unsupported(_) => UNSUPPORTED,
        WebError::HttpStatus(_) => HTTP_STATUS,
    }
}
