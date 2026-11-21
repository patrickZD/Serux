//! Server-sent events parser (DESIGN.md section 4.10.1, plan D4).
//!
//! Incremental: feed it whatever byte chunks the socket yields. The output must
//! not depend on where the chunks were cut, including inside a UTF-8 sequence or
//! between the `\r` and `\n` of a line break.

use crate::LlmError;

/// One event may carry at most this many bytes, so a peer cannot grow memory
/// without bound (DESIGN.md section 4.10.3).
pub(crate) const MAX_EVENT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Debug, Default)]
pub(crate) struct SseParser {
    line: Vec<u8>,
    /// The previous byte was `\r`; a directly following `\n` is part of it.
    after_cr: bool,
    event: Option<String>,
    data: Option<String>,
    /// Number of `data:` lines seen in the current event. A first line that is
    /// empty must still make the second line start after a `\n`.
    data_lines: usize,
    /// Bytes of the event being assembled, lines included.
    event_bytes: usize,
    failed: Option<LlmError>,
}

impl SseParser {
    /// Feeds a chunk and returns the events it completed. After the first error
    /// every later call returns that same error: the stream cannot be trusted.
    pub(crate) fn push(&mut self, chunk: &[u8]) -> Result<Vec<SseEvent>, LlmError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        let mut events = Vec::new();
        for &byte in chunk {
            if let Err(err) = self.push_byte(byte, &mut events) {
                self.failed = Some(err.clone());
                return Err(err);
            }
        }
        Ok(events)
    }

    /// True when the stream ended inside an event, which means it was cut off.
    pub(crate) fn has_pending(&self) -> bool {
        !self.line.is_empty() || self.event.is_some() || self.data.is_some()
    }

    fn push_byte(&mut self, byte: u8, events: &mut Vec<SseEvent>) -> Result<(), LlmError> {
        if self.after_cr && byte == b'\n' {
            self.after_cr = false;
            return Ok(());
        }
        self.after_cr = byte == b'\r';
        if byte == b'\r' || byte == b'\n' {
            return self.end_line(events);
        }
        self.line.push(byte);
        if self.event_bytes + self.line.len() > MAX_EVENT_BYTES {
            return Err(LlmError::Protocol("sse event too large"));
        }
        Ok(())
    }

    fn end_line(&mut self, events: &mut Vec<SseEvent>) -> Result<(), LlmError> {
        let raw = std::mem::take(&mut self.line);
        if raw.is_empty() {
            self.dispatch(events);
            return Ok(());
        }
        self.event_bytes += raw.len() + 1;
        let line = String::from_utf8(raw).map_err(|_| LlmError::Protocol("sse is not utf-8"))?;
        if line.starts_with(':') {
            return Ok(());
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line.as_str(), ""),
        };
        match field {
            "event" => self.event = Some(value.to_owned()),
            "data" => {
                let data = self.data.get_or_insert_with(String::new);
                if self.data_lines > 0 {
                    data.push('\n');
                }
                data.push_str(value);
                self.data_lines += 1;
            }
            // `id`, `retry` and unknown fields carry nothing Serux uses.
            _ => {}
        }
        Ok(())
    }

    fn dispatch(&mut self, events: &mut Vec<SseEvent>) {
        let event = self.event.take();
        let data = self.data.take();
        self.event_bytes = 0;
        self.data_lines = 0;
        if let Some(data) = data {
            events.push(SseEvent { event, data });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn parse_all(chunks: &[&[u8]]) -> Result<Vec<SseEvent>, LlmError> {
        let mut parser = SseParser::default();
        let mut out = Vec::new();
        for chunk in chunks {
            out.extend(parser.push(chunk)?);
        }
        Ok(out)
    }

    fn ev(event: Option<&str>, data: &str) -> SseEvent {
        SseEvent {
            event: event.map(str::to_owned),
            data: data.to_owned(),
        }
    }

    #[test]
    fn a_named_event_with_data_is_dispatched_on_the_blank_line() {
        let got = parse_all(&[b"event: ping\ndata: {}\n\n"]).expect("parses");
        assert_eq!(got, vec![ev(Some("ping"), "{}")]);
    }

    #[test]
    fn several_data_lines_join_with_a_newline() {
        let got = parse_all(&[b"data: a\ndata: b\n\n"]).expect("parses");
        assert_eq!(got, vec![ev(None, "a\nb")]);
    }

    #[test]
    fn only_one_leading_space_after_the_colon_is_removed() {
        let got = parse_all(&[b"data:  x\n\ndata:y\n\n"]).expect("parses");
        assert_eq!(got, vec![ev(None, " x"), ev(None, "y")]);
    }

    #[test]
    fn comments_and_unknown_fields_are_ignored() {
        let got = parse_all(&[b": keep-alive\nid: 7\nretry: 5\ndata: x\n\n"]).expect("parses");
        assert_eq!(got, vec![ev(None, "x")]);
    }

    #[test]
    fn an_event_without_data_is_dropped() {
        let got = parse_all(&[b"event: ping\n\ndata: x\n\n"]).expect("parses");
        assert_eq!(got, vec![ev(None, "x")]);
    }

    #[test]
    fn crlf_and_bare_cr_both_end_a_line() {
        let got = parse_all(&[b"data: a\r\n\r\ndata: b\r\rdata: c\n\n"]).expect("parses");
        assert_eq!(got, vec![ev(None, "a"), ev(None, "b"), ev(None, "c")]);
    }

    #[test]
    fn a_crlf_cut_between_the_two_bytes_is_one_line_break() {
        let got = parse_all(&[b"data: a\r", b"\n\r", b"\n"]).expect("parses");
        assert_eq!(got, vec![ev(None, "a")]);
    }

    #[test]
    fn a_utf8_character_cut_across_chunks_is_kept_whole() {
        let bytes = "data: é\n\n".as_bytes();
        let got = parse_all(&[&bytes[..7], &bytes[7..]]).expect("parses");
        assert_eq!(got, vec![ev(None, "é")]);
    }

    #[test]
    fn invalid_utf8_is_a_protocol_error_not_a_guess() {
        let err = parse_all(&[b"data: \xff\n\n"]).expect_err("must fail");
        assert!(matches!(err, LlmError::Protocol(_)));
    }

    #[test]
    fn an_event_over_the_limit_is_a_protocol_error() {
        let mut parser = SseParser::default();
        let line = format!("data: {}\n", "x".repeat(64 * 1024));
        let mut result = Ok(Vec::new());
        for _ in 0..20 {
            result = parser.push(line.as_bytes());
            if result.is_err() {
                break;
            }
        }
        assert!(matches!(result, Err(LlmError::Protocol(_))));
    }

    #[test]
    fn one_unterminated_line_over_the_limit_is_a_protocol_error() {
        let mut parser = SseParser::default();
        let big = vec![b'x'; MAX_EVENT_BYTES + 1];
        assert!(matches!(parser.push(&big), Err(LlmError::Protocol(_))));
    }

    #[test]
    fn after_an_error_the_parser_keeps_failing() {
        let mut parser = SseParser::default();
        assert!(parser.push(b"data: \xff\n").is_err());
        assert!(parser.push(b"data: ok\n\n").is_err());
    }

    #[test]
    fn a_stream_cut_mid_event_reports_pending_data() {
        let mut parser = SseParser::default();
        assert!(parser.push(b"data: partial").expect("push").is_empty());
        assert!(parser.has_pending());
        let mut done = SseParser::default();
        done.push(b"data: x\n\n").expect("push");
        assert!(!done.has_pending());
    }

    fn piece() -> impl Strategy<Value = &'static str> {
        prop::sample::select(vec![
            "event", "data", "id", "x", "{}", ":", ": ", " ", "\r", "\n", "\r\n", "é", "中",
        ])
    }

    proptest! {
        /// The same bytes cut at any points give the same events (or the same failure).
        #[test]
        fn chunking_never_changes_the_result(
            pieces in prop::collection::vec(piece(), 0..60),
            cuts in prop::collection::vec(any::<usize>(), 0..8),
        ) {
            let text: String = pieces.concat();
            let bytes = text.as_bytes();
            let mut points: Vec<usize> =
                cuts.iter().map(|c| c % (bytes.len() + 1)).collect();
            points.sort_unstable();
            let mut chunks: Vec<&[u8]> = Vec::new();
            let mut start = 0;
            for p in points {
                chunks.push(&bytes[start..p]);
                start = p;
            }
            chunks.push(&bytes[start..]);

            let whole = parse_all(&[bytes]);
            let split = parse_all(&chunks);
            prop_assert_eq!(whole, split);
        }
    }
}
