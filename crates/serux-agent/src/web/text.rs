//! Fixed results of the web tools (DESIGN.md 4.9.14, "错误类别与本地化"). Each is
//! compiled into the program and holds no target, query or response body, so it
//! can go to the model, the record and the card as it is.

use serux_web::WebError;

use super::gate::DenyReason;
use crate::redact::web::WebRedactError;

pub const DISABLED: &str = "没有已启用的联网搜索服务，联网工具不可用。请 FAE 在设置里添加并启用。";
pub const NOT_ALLOWED: &str = "网络策略不允许访问这个目标，没有发出请求。";
pub const PRIVATE: &str = "目标是本机或内网地址，不能读取。";
/// AC-175: only when no proxy is set and a name was looked up here and came back
/// non-public. Written to be acted on: it names the one thing for the FAE to check.
pub const PRIVATE_RESOLVED: &str =
    "域名解析到了本机或内网地址，不能读取。请 FAE 检查是否开着代理。";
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
pub const AUDIT_FAILED: &str = "审计记录写不进去，没有发出请求。";
pub const STOPPED: &str = "已停止，没有发出请求。";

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
        WebError::PrivateResolved => PRIVATE_RESOLVED,
        WebError::Unsupported(_) => UNSUPPORTED,
        WebError::HttpStatus(_) => HTTP_STATUS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window turns a failed card into its own words by matching these texts
    /// (`ui/src/ai/webTool.ts`). A text that changes here and not there would
    /// show as a plain "failed", so the two files are checked against each other.
    #[test]
    fn every_fixed_text_is_in_the_windows_table() {
        let table = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ui/src/ai/webTool.ts"
        ))
        .expect("the window's table");
        let texts = [
            DISABLED,
            NOT_ALLOWED,
            PRIVATE,
            PRIVATE_RESOLVED,
            INVALID,
            USER_DENIED,
            QUOTA,
            REDACTED,
            REDACTOR_FAILED,
            AUTH,
            RATE_LIMITED,
            TIMEOUT,
            UNREACHABLE,
            UNSUPPORTED,
            HTTP_STATUS,
            AUDIT_FAILED,
            STOPPED,
            crate::reduce::STOPPED_TOOL_TEXT,
            crate::budget::BUDGET_EXHAUSTED,
            crate::tools::REDACTION_FAILED,
        ];
        for text in texts {
            assert!(table.contains(text), "{text} is missing from webTool.ts");
        }
    }
}
