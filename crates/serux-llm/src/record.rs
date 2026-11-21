//! Sanitising a recorded SSE response before it is committed as a fixture
//! (todo T49d). The repository must not hold ids that identify a real request.

/// Replaces the message id with `msg_FIXED` and every thinking signature with
/// `SIG_FIXED`. Everything else, including bytes and layout, is kept so the
/// fixture still exercises the real framing.
pub fn sanitize_recording(raw: &str) -> String {
    let with_id = replace_string_value(raw, "\"id\":\"msg_", "\"id\":\"", "msg_FIXED");
    replace_string_value(
        &with_id,
        "\"signature\":\"",
        "\"signature\":\"",
        "SIG_FIXED",
    )
}

/// For each occurrence of `needle`, replaces the JSON string value that starts
/// right after `keep` with `replacement`. A JSON string ends at the first `"`
/// not preceded by a backslash.
fn replace_string_value(text: &str, needle: &str, keep: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(needle) {
        out.push_str(&rest[..at]);
        out.push_str(keep);
        out.push_str(replacement);
        let value_start = at + keep.len();
        rest = &rest[value_start..];
        rest = skip_string_value(rest);
    }
    out.push_str(rest);
    out
}

/// Returns the text from the closing quote of the string that `text` is inside.
fn skip_string_value(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return &text[i..],
            _ => i += 1,
        }
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_id_is_replaced_and_nothing_else_changes() {
        let raw = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_01AbCdEf\",\"model\":\"m\"}}\n\n";
        let want = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_FIXED\",\"model\":\"m\"}}\n\n";
        assert_eq!(sanitize_recording(raw), want);
    }

    #[test]
    fn a_tool_use_id_is_left_alone() {
        let raw = "data: {\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_01Xyz\"}}\n\n";
        assert_eq!(sanitize_recording(raw), raw);
    }

    #[test]
    fn every_signature_is_replaced() {
        let raw =
            "data: {\"delta\":{\"type\":\"signature_delta\",\"signature\":\"EqQBCkYI+/=abc\"}}\n\n\
                   data: {\"delta\":{\"type\":\"signature_delta\",\"signature\":\"Zm9v\"}}\n\n";
        let got = sanitize_recording(raw);
        assert_eq!(got.matches("\"signature\":\"SIG_FIXED\"").count(), 2);
        assert!(!got.contains("EqQBCkYI") && !got.contains("Zm9v"));
    }

    #[test]
    fn an_escaped_quote_inside_the_value_does_not_end_it_early() {
        let raw = "{\"id\":\"msg_a\\\"b\",\"x\":1}";
        assert_eq!(sanitize_recording(raw), "{\"id\":\"msg_FIXED\",\"x\":1}");
    }

    #[test]
    fn text_without_ids_is_unchanged() {
        let raw = "event: ping\ndata: {\"type\":\"ping\"}\n\n";
        assert_eq!(sanitize_recording(raw), raw);
    }
}
