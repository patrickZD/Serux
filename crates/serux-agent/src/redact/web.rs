//! The web tier of redaction (DESIGN.md 4.11, ADR-0044, AC-114): what may go into
//! a search query or a fetched address. It runs after every ordinary category,
//! and it never touches what goes to a model endpoint (ADR-0014, AC-18).
//!
//! Nothing is put back: restoring a name happens only on the path of a device
//! action, and the web has no such path.

use std::fmt;

use super::rules::{Kind, Span, WebKind};
use super::web_rules::{find_macs, find_names, find_private_ips, Hit};
use super::TextRedactor;

/// What the device is called. A conversation without a device has none, and the
/// tier then uses only the default categories (DESIGN.md 4.9.13).
#[derive(Clone, Default)]
pub struct DeviceIdentity {
    pub hostname: Option<String>,
    pub serial: Option<String>,
}

impl fmt::Debug for DeviceIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A serial number is an identifier a customer may not want in a log.
        f.write_str("DeviceIdentity { .. }")
    }
}

/// Why nothing is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebRedactError {
    /// After the replacements too little is left, or more than half was replaced.
    Redacted,
    /// An address would be changed by the tier: it is not sent altered.
    UrlChanged,
    /// The redactor failed (RL-08).
    Failed,
}

/// Fewer valid characters than this left, and the query says nothing.
const MIN_LEFT: usize = 3;

pub struct WebRedactor {
    inner: TextRedactor,
    device: Option<DeviceIdentity>,
}

fn web_span(hit: Hit, kind: WebKind) -> Span {
    Span {
        start: hit.start,
        end: hit.end,
        kind: Kind::Web(kind),
    }
}

impl WebRedactor {
    pub fn new(inner: TextRedactor, device: Option<DeviceIdentity>) -> Self {
        Self { inner, device }
    }

    /// The spans only this tier finds.
    fn tier_spans(&self, raw: &str) -> Vec<Span> {
        let mut spans: Vec<Span> = find_private_ips(raw)
            .into_iter()
            .map(|h| web_span(h, WebKind::PrivateIp))
            .collect();
        spans.extend(
            find_macs(raw)
                .into_iter()
                .map(|h| web_span(h, WebKind::Mac)),
        );
        if let Some(device) = &self.device {
            for name in [&device.hostname, &device.serial].into_iter().flatten() {
                let name = name.trim();
                spans.extend(
                    find_names(raw, name)
                        .into_iter()
                        .map(|h| web_span(h, WebKind::DeviceId)),
                );
            }
        }
        spans
    }

    /// The text with everything replaced, and the original ranges that were.
    fn apply(&self, raw: &str) -> Result<(String, Vec<(usize, usize)>), WebRedactError> {
        let done = self
            .inner
            .redact_spans(raw, self.tier_spans(raw))
            .map_err(|_| WebRedactError::Failed)?;
        Ok((done.text, done.ranges))
    }

    /// A search query. Replaces what the tier knows and refuses a result that says
    /// nothing or is mostly placeholders.
    pub fn redact_query(&self, raw: &str) -> Result<String, WebRedactError> {
        let (text, ranges) = self.apply(raw)?;
        if ranges.is_empty() {
            return Ok(text);
        }
        let in_range = |i: usize| ranges.iter().any(|&(s, e)| i >= s && i < e);
        let (mut replaced, mut left) = (0, 0);
        for (i, _) in raw.char_indices().filter(|(_, c)| !c.is_whitespace()) {
            if in_range(i) {
                replaced += 1;
            } else {
                left += 1;
            }
        }
        if left < MIN_LEFT || replaced * 2 > replaced + left {
            return Err(WebRedactError::Redacted);
        }
        Ok(text)
    }

    /// An address to fetch. It goes out as given, or not at all: an address the
    /// tier would change is not the address the model asked for.
    pub fn redact_url(&self, raw: &str) -> Result<String, WebRedactError> {
        let (text, ranges) = self.apply(raw)?;
        if ranges.is_empty() && text == raw {
            Ok(text)
        } else {
            Err(WebRedactError::UrlChanged)
        }
    }
}
