//! Dev-only throughput benchmark for the xterm.js pipeline (T9, AC-56).
//! Not compiled into release builds. See ADR-0001 for the recorded results.

/// Bytes to push per flush so that `bytes_per_sec` is reached at `flush_ms`.
pub fn chunk_len(bytes_per_sec: u64, flush_ms: u64) -> usize {
    let len = bytes_per_sec.saturating_mul(flush_ms) / 1000;
    usize::try_from(len).unwrap_or(usize::MAX).max(1)
}

/// Fill `out` with exactly `len` bytes of terminal-like text for chunk `seq`.
/// The text is printable ASCII in 79-column lines ending in CRLF, so xterm.js
/// does real parsing and scrolling work instead of one giant line.
pub fn fill_chunk(out: &mut Vec<u8>, seq: u64, len: usize) {
    const COLS: usize = 79;
    out.clear();
    out.reserve(len);
    let mut state = seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut col = 0;
    while out.len() < len {
        if col == COLS {
            out.extend_from_slice(b"\r\n");
            col = 0;
            continue;
        }
        // xorshift64: cheap, deterministic, no extra dependency.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.push(0x20 + (state % 95) as u8);
        col += 1;
    }
    out.truncate(len);
}

/// Push synthetic terminal bytes through a Tauri channel at `bytes_per_sec`
/// for `seconds`, one batch every `flush_ms`. Returns the bytes sent.
/// Raw bodies skip JSON, matching how real terminal bytes will travel (DESIGN.md 4.14).
#[tauri::command]
pub async fn bench_stream(
    bytes_per_sec: u64,
    flush_ms: u64,
    seconds: u64,
    on_data: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>,
) -> Result<u64, String> {
    use std::time::{Duration, Instant};

    let flush_ms = flush_ms.clamp(1, 1000);
    let seconds = seconds.min(600);
    tauri::async_runtime::spawn_blocking(move || {
        let len = chunk_len(bytes_per_sec, flush_ms);
        let period = Duration::from_millis(flush_ms);
        let start = Instant::now();
        let mut sent: u64 = 0;
        let mut seq: u64 = 0;
        let mut buf = Vec::new();
        // Schedule against the start time so sleep jitter does not accumulate.
        while start.elapsed() < Duration::from_secs(seconds) {
            fill_chunk(&mut buf, seq, len);
            on_data
                .send(tauri::ipc::InvokeResponseBody::Raw(buf.clone()))
                .map_err(|e| e.to_string())?;
            sent += len as u64;
            seq += 1;
            let next = period * u32::try_from(seq).unwrap_or(u32::MAX);
            if let Some(wait) = next.checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
        }
        Ok(sent)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Print the page's benchmark result to the `tauri dev` log so it can be read
/// without opening WebView DevTools. Development builds only.
#[tauri::command]
pub fn bench_report(json: String) {
    eprintln!("BENCH_RESULT {json}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_len_matches_rate_and_interval() {
        assert_eq!(chunk_len(2_000_000, 16), 32_000);
        assert_eq!(chunk_len(2_000_000, 50), 100_000);
    }

    #[test]
    fn chunk_len_is_never_zero() {
        assert_eq!(chunk_len(0, 16), 1);
        assert_eq!(chunk_len(10, 1), 1);
    }

    #[test]
    fn fill_chunk_has_exact_length() {
        let mut buf = Vec::new();
        for len in [1, 7, 80, 4096, 32_000] {
            fill_chunk(&mut buf, 3, len);
            assert_eq!(buf.len(), len, "len {len}");
        }
    }

    #[test]
    fn fill_chunk_is_deterministic_and_varies_by_seq() {
        let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
        fill_chunk(&mut a, 1, 500);
        fill_chunk(&mut b, 1, 500);
        fill_chunk(&mut c, 2, 500);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn fill_chunk_is_printable_lines_with_crlf() {
        let mut buf = Vec::new();
        fill_chunk(&mut buf, 5, 2000);
        assert!(buf.windows(2).any(|w| w == b"\r\n"));
        assert!(buf
            .iter()
            .all(|&b| b == b'\r' || b == b'\n' || (0x20..0x7f).contains(&b)));
    }
}
