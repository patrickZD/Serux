//! Hash chain over `events.jsonl` (ADR-0012).
//!
//! Each event carries `prev_hash`, the SHA-256 of the previous line's exact
//! bytes without the trailing newline. The first event is anchored to
//! `GENESIS_HASH`, so an event can always say what it is chained to.

use serux_types::event::AuditEvent;
use sha2::{Digest, Sha256};

/// Lowercase hex SHA-256 of a line's bytes, excluding the trailing newline.
pub fn line_hash(line: &str) -> String {
    let mut h = Sha256::new();
    h.update(line.as_bytes());
    let out = h.finalize();
    let mut hex = String::with_capacity(64);
    for b in out {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// Anchor for the first event: 64 zero hex characters, so `prev_hash` is a
/// well-formed hash even on the first line.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Where a chain first breaks and why.
#[derive(Debug, PartialEq)]
pub struct ChainBreak {
    /// 1-based line number where the break was found.
    pub line: usize,
    pub reason: BreakReason,
}

#[derive(Debug, PartialEq)]
pub enum BreakReason {
    /// Line is not a valid audit event.
    MalformedLine(String),
    /// `prev_hash` does not match the previous line's hash.
    PrevHashMismatch { expected: String, got: String },
    /// `seq` did not increase by one since the previous event.
    SeqNotMonotonic { expected: u64, got: u64 },
}

/// Walk a whole `events.jsonl` text. Returns `Ok(())` when the chain is sound,
/// or the first break. Each line in `text` must end with `\n`; a trailing
/// empty line (the one after the final newline) is ignored.
pub fn verify(text: &str) -> Result<(), ChainBreak> {
    let mut prev_hash = GENESIS_HASH.to_owned();
    let mut expected_seq: Option<u64> = None;
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len().saturating_sub(1);
    for (index, line) in lines.iter().enumerate() {
        // `split` leaves one empty piece after the final newline; skip it.
        if line.is_empty() && index == last {
            continue;
        }
        let event: AuditEvent = serde_json::from_str(line).map_err(|e| ChainBreak {
            line: index + 1,
            reason: BreakReason::MalformedLine(e.to_string()),
        })?;
        if event.prev_hash != prev_hash {
            return Err(ChainBreak {
                line: index + 1,
                reason: BreakReason::PrevHashMismatch {
                    expected: prev_hash,
                    got: event.prev_hash,
                },
            });
        }
        if let Some(want) = expected_seq {
            if event.seq != want {
                return Err(ChainBreak {
                    line: index + 1,
                    reason: BreakReason::SeqNotMonotonic {
                        expected: want,
                        got: event.seq,
                    },
                });
            }
        }
        expected_seq = Some(event.seq + 1);
        prev_hash = line_hash(line);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genesis_is_sixty_four_zero_hex_characters() {
        assert_eq!(GENESIS_HASH.len(), 64);
        assert!(GENESIS_HASH.chars().all(|c| c == '0'));
    }

    #[test]
    fn hashes_well_known_vectors() {
        // RFC 6234 sample.
        assert_eq!(
            line_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            line_hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn verify_accepts_an_empty_log() {
        assert_eq!(verify(""), Ok(()));
    }

    use serux_types::event::{Actor, EventType};
    use serux_types::ids::SessionId;
    use time::macros::datetime;

    /// Build `seqs.len()` chained lines whose `seq` values are `seqs`.
    fn chain(seqs: &[u64]) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut prev = GENESIS_HASH.to_owned();
        for &seq in seqs {
            let event = AuditEvent {
                seq,
                ts: datetime!(2026-11-17 13:04:05 UTC),
                session_id: SessionId::new("a1b2c3").unwrap(),
                event_type: EventType::ConnectionState,
                actor: Actor::System,
                connection_id: None,
                action_id: None,
                payload: serde_json::json!({ "n": seq }),
                prev_hash: prev.clone(),
            };
            let line = serde_json::to_string(&event).unwrap();
            prev = line_hash(&line);
            lines.push(line);
        }
        lines
    }

    fn text(lines: &[String]) -> String {
        lines.iter().map(|l| format!("{l}\n")).collect()
    }

    #[test]
    fn an_intact_chain_verifies() {
        assert_eq!(verify(&text(&chain(&[0, 1, 2, 3]))), Ok(()));
    }

    #[test]
    fn editing_a_line_is_reported_at_the_next_line() {
        let mut lines = chain(&[0, 1, 2, 3]);
        lines[1] = lines[1].replace("\"n\":1", "\"n\":99");

        let broken = verify(&text(&lines)).unwrap_err();

        assert_eq!(broken.line, 3);
        assert!(matches!(
            broken.reason,
            BreakReason::PrevHashMismatch { .. }
        ));
    }

    #[test]
    fn deleting_a_middle_line_is_reported_where_the_gap_is() {
        let mut lines = chain(&[0, 1, 2, 3]);
        lines.remove(1);

        let broken = verify(&text(&lines)).unwrap_err();

        assert_eq!(broken.line, 2);
        assert!(matches!(
            broken.reason,
            BreakReason::PrevHashMismatch { .. }
        ));
    }

    #[test]
    fn swapping_two_lines_is_detected() {
        let mut lines = chain(&[0, 1, 2, 3]);
        lines.swap(1, 2);

        assert!(verify(&text(&lines)).is_err());
    }

    #[test]
    fn a_first_line_not_anchored_to_genesis_is_rejected() {
        let lines = chain(&[0, 1]);
        let tail_only = text(&lines[1..]);

        let broken = verify(&tail_only).unwrap_err();

        assert_eq!(broken.line, 1);
        match broken.reason {
            BreakReason::PrevHashMismatch { expected, .. } => assert_eq!(expected, GENESIS_HASH),
            other => panic!("expected PrevHashMismatch, got {other:?}"),
        }
    }

    #[test]
    fn a_seq_gap_with_valid_hashes_is_detected() {
        let broken = verify(&text(&chain(&[0, 1, 3]))).unwrap_err();

        assert_eq!(broken.line, 3);
        assert_eq!(
            broken.reason,
            BreakReason::SeqNotMonotonic {
                expected: 2,
                got: 3
            }
        );
    }

    #[test]
    fn a_line_that_is_not_an_event_is_reported_by_number() {
        let mut lines = chain(&[0, 1, 2]);
        lines.insert(1, "not json".to_owned());

        let broken = verify(&text(&lines)).unwrap_err();

        assert_eq!(broken.line, 2);
        assert!(matches!(broken.reason, BreakReason::MalformedLine(_)));
    }

    /// Known limit (ADR-0012): the last line has no successor to vouch for it,
    /// so editing only the last line cannot be seen from the file alone.
    #[test]
    fn editing_only_the_last_line_is_not_detectable_from_the_file() {
        let mut lines = chain(&[0, 1, 2]);
        lines[2] = lines[2].replace("\"n\":2", "\"n\":99");

        assert_eq!(verify(&text(&lines)), Ok(()));
    }
}
