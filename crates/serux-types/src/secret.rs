//! Bytes handed to a link for writing (DESIGN.md 4.4, 4.12, RL-03).
//!
//! `Secret` holds a credential. It is cleared from memory when dropped, never
//! appears in `Debug` output, and the session log records it only as a
//! `secret_redacted` frame with no data and no length.

use std::fmt;

use zeroize::Zeroizing;

pub enum WriteBytes {
    Plain(Vec<u8>),
    Secret(Zeroizing<Vec<u8>>),
}

impl WriteBytes {
    /// Wrap a credential. The buffer is zeroed when this value is dropped.
    pub fn secret(bytes: Vec<u8>) -> Self {
        WriteBytes::Secret(Zeroizing::new(bytes))
    }

    /// The bytes to put on the wire.
    pub fn as_slice(&self) -> &[u8] {
        match self {
            WriteBytes::Plain(bytes) => bytes,
            WriteBytes::Secret(bytes) => bytes,
        }
    }

    pub fn is_secret(&self) -> bool {
        matches!(self, WriteBytes::Secret(_))
    }
}

/// `Debug` never prints content. A plain write shows only its length, because
/// the bytes can still hold something the user typed. A secret shows neither
/// content nor length.
impl fmt::Debug for WriteBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteBytes::Plain(bytes) => f
                .debug_struct("Plain")
                .field("len", &bytes.len())
                .finish_non_exhaustive(),
            // A fixed string: not even the length is shown (RL-03).
            WriteBytes::Secret(_) => f.write_str("Secret(<redacted>)"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANARY: &[u8] = b"CANARY-p4ssw0rd-9f3a";

    #[test]
    fn secret_debug_shows_no_content_and_no_length() {
        let s = WriteBytes::secret(CANARY.to_vec());

        for text in [format!("{s:?}"), format!("{s:#?}")] {
            assert!(!text.contains("CANARY"), "{text}");
            assert!(!text.contains("p4ssw0rd"), "{text}");
            assert!(
                !text.chars().any(|c| c.is_ascii_digit()),
                "no digits, so no length: {text}"
            );
            assert!(text.contains("redacted"), "{text}");
        }
    }

    #[test]
    fn secrets_of_different_length_have_identical_debug_output() {
        let short = WriteBytes::secret(b"a".to_vec());
        let long = WriteBytes::secret(CANARY.to_vec());

        assert_eq!(format!("{short:?}"), format!("{long:?}"));
    }

    #[test]
    fn plain_debug_shows_only_the_length() {
        let p = WriteBytes::Plain(b"login: hunter2".to_vec());
        let text = format!("{p:?}");

        assert!(!text.contains("hunter2"), "{text}");
        assert!(text.contains("14"), "{text}");
    }

    #[test]
    fn accessors_expose_the_bytes_for_writing_and_the_kind() {
        let secret = WriteBytes::secret(CANARY.to_vec());
        let plain = WriteBytes::Plain(b"ls\n".to_vec());

        assert_eq!(secret.as_slice(), CANARY);
        assert_eq!(plain.as_slice(), b"ls\n");
        assert!(secret.is_secret());
        assert!(!plain.is_secret());
    }

    #[test]
    fn the_secret_variant_holds_a_zeroizing_buffer() {
        // Compile-time check that the credential sits in a type that clears on drop.
        fn needs_zeroizing(_: &Zeroizing<Vec<u8>>) {}
        match WriteBytes::secret(vec![1, 2, 3]) {
            WriteBytes::Secret(z) => needs_zeroizing(&z),
            WriteBytes::Plain(_) => panic!("secret() must build the Secret variant"),
        }
    }

    #[test]
    fn an_empty_secret_is_allowed() {
        let s = WriteBytes::secret(Vec::new());

        assert!(s.is_secret());
        assert_eq!(s.as_slice(), b"");
    }
}
