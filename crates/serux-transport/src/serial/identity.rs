//! Hardware fingerprint of a USB serial port (ADR-0038, F-DEV-04).
//!
//! The port name (`COM5`) changes when an adapter is unplugged and plugged in
//! again. The fingerprint is what stays: `VID:PID:serial:interface`. It is used
//! to find "the same port" again, so it must never claim two ports are the same
//! when it cannot tell them apart.

use std::fmt;

/// Shortest text accepted as a serial number. Real serials are longer.
const MIN_SERIAL_CHARS: usize = 2;

/// The USB identity of a port, as read from the system.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsbIdentity {
    pub vid: u16,
    pub pid: u16,
    pub serial_number: Option<String>,
    /// The interface number of a composite adapter, such as the second channel
    /// of a dual-port FTDI chip.
    pub interface: Option<u8>,
}

/// A fingerprint that can be compared. Built only from an identity that carries
/// a serial number: without one, two identical adapters look the same.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    text: String,
}

impl Fingerprint {
    /// `None` when the identity has no usable serial number.
    pub fn from_identity(id: &UsbIdentity) -> Option<Self> {
        let serial = id.serial_number.as_deref()?.trim();
        // No serial, or a placeholder that every unit of a model shares, tells
        // nothing about which adapter this is.
        if serial.is_empty() || serial.chars().all(|c| c == '0') {
            return None;
        }
        // A single character is not a serial number. For a device that has none,
        // Windows builds its instance id from the USB port position, like
        // `7&2259BAD1&0&4`, and the serial parser keeps the text before the first
        // `&`: one hex digit. Treating that as a serial would give every
        // serial-less adapter of a model the same fingerprint, and the same
        // adapter a new one each time it moves to another port. Found on a CH340.
        if serial.chars().count() < MIN_SERIAL_CHARS {
            return None;
        }
        let interface = id
            .interface
            .map_or_else(|| "--".to_owned(), |i| format!("{i:02X}"));
        // `:` separates the fields, so one inside the serial number is escaped.
        // Without that, serial "A:00" with no interface would read as serial "A"
        // on interface 0.
        let serial = serial.replace('%', "%25").replace(':', "%3A");
        Some(Self {
            text: format!("{:04X}:{:04X}:{serial}:{interface}", id.vid, id.pid),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(vid: u16, pid: u16, serial: Option<&str>, interface: Option<u8>) -> UsbIdentity {
        UsbIdentity {
            vid,
            pid,
            serial_number: serial.map(str::to_owned),
            interface,
        }
    }

    #[test]
    fn the_fingerprint_follows_the_documented_format() {
        // ADR-0038: VID:PID:serial:interface, hex for the numbers.
        let f = Fingerprint::from_identity(&id(0x1A86, 0x7523, Some("A50285BI"), Some(0))).unwrap();

        assert_eq!(f.as_str(), "1A86:7523:A50285BI:00");
        assert_eq!(f.to_string(), "1A86:7523:A50285BI:00");
    }

    #[test]
    fn hex_is_padded_to_four_digits_for_ids_and_two_for_the_interface() {
        let f = Fingerprint::from_identity(&id(0x0403, 0x6001, Some("S1"), Some(2))).unwrap();

        assert_eq!(f.as_str(), "0403:6001:S1:02");
        let low = Fingerprint::from_identity(&id(0x1, 0x2, Some("S1"), Some(0xA))).unwrap();
        assert_eq!(low.as_str(), "0001:0002:S1:0A");
    }

    #[test]
    fn a_missing_interface_is_written_as_dashes_not_as_zero() {
        // "No interface" and "interface 0" are different facts. Treating them as
        // equal would match a single-channel adapter with channel 0 of another.
        let none = Fingerprint::from_identity(&id(0x1, 0x2, Some("SER01"), None)).unwrap();
        let zero = Fingerprint::from_identity(&id(0x1, 0x2, Some("SER01"), Some(0))).unwrap();

        assert_eq!(none.as_str(), "0001:0002:SER01:--");
        assert_ne!(none, zero);
    }

    #[test]
    fn two_channels_of_one_adapter_have_different_fingerprints() {
        let a = Fingerprint::from_identity(&id(0x0403, 0x6010, Some("FT1"), Some(0))).unwrap();
        let b = Fingerprint::from_identity(&id(0x0403, 0x6010, Some("FT1"), Some(1))).unwrap();

        assert_ne!(a, b);
    }

    #[test]
    fn a_different_serial_gives_a_different_fingerprint() {
        let a = Fingerprint::from_identity(&id(0x1A86, 0x7523, Some("AAA"), Some(0))).unwrap();
        let b = Fingerprint::from_identity(&id(0x1A86, 0x7523, Some("BBB"), Some(0))).unwrap();

        assert_ne!(a, b);
    }

    #[test]
    fn an_identity_without_a_serial_number_has_no_fingerprint() {
        // Cheap CH340 adapters have none. Two of them are indistinguishable, so
        // there is nothing to match on and none may be invented.
        assert_eq!(
            Fingerprint::from_identity(&id(0x1A86, 0x7523, None, Some(0))),
            None
        );
    }

    #[test]
    fn a_blank_serial_number_counts_as_none() {
        for blank in ["", "   ", "\t"] {
            assert_eq!(
                Fingerprint::from_identity(&id(0x1, 0x2, Some(blank), None)),
                None,
                "{blank:?}"
            );
        }
    }

    #[test]
    fn a_serial_number_made_only_of_zeros_is_not_a_serial_number() {
        // Some drivers report "0000000" or "0" for every unit.
        for fake in ["0", "00000000", "000000000000"] {
            assert_eq!(
                Fingerprint::from_identity(&id(0x1, 0x2, Some(fake), None)),
                None,
                "{fake}"
            );
        }
        assert!(Fingerprint::from_identity(&id(0x1, 0x2, Some("0A"), None)).is_some());
    }

    #[test]
    fn the_serial_number_is_trimmed_and_its_case_is_kept() {
        let a = Fingerprint::from_identity(&id(0x1, 0x2, Some("  ab12 "), None)).unwrap();

        assert_eq!(a.as_str(), "0001:0002:ab12:--");
    }

    /// Split a fingerprint at its separators, the way a reader of a log would.
    fn fields(f: &Fingerprint) -> Vec<&str> {
        f.as_str().split(':').collect()
    }

    #[test]
    fn a_fingerprint_always_splits_into_exactly_four_fields() {
        // A colon inside the serial number must not add a field, or a log line
        // could not be read back into VID, PID, serial and interface.
        for serial in ["AB", "A:B", "A:B:C", "::", ":::", "1:2:3:4:5"] {
            let f = Fingerprint::from_identity(&id(0x1, 0x2, Some(serial), Some(3))).unwrap();

            assert_eq!(fields(&f).len(), 4, "{serial:?} gave {f}");
        }
    }

    #[test]
    fn the_serial_number_survives_a_round_trip_through_the_text() {
        let f = Fingerprint::from_identity(&id(0x1, 0x2, Some("A:B%C"), Some(3))).unwrap();
        let serial = fields(&f)[2].replace("%3A", ":").replace("%25", "%");

        assert_eq!(serial, "A:B%C");
    }

    #[test]
    fn a_serial_number_generated_from_the_usb_port_position_is_not_a_serial_number() {
        // Real case, found on a CH340 adapter that has no serial number. Windows
        // names such a device `USB\VID_1A86&PID_7523&2259BAD1&0&4`, built from
        // where it is plugged in, and the serial parser keeps only the text
        // before the first `&`: "7". That is not the adapter's serial. Using it
        // would give every serial-less CH340 the same fingerprint.
        assert_eq!(
            Fingerprint::from_identity(&id(0x1A86, 0x7523, Some("7"), None)),
            None
        );
    }

    #[test]
    fn short_numbers_from_the_port_position_are_all_rejected() {
        // The first segment of those generated ids is a single hex digit.
        for fake in ["1", "2", "5", "7", "9", "A", "F"] {
            assert_eq!(
                Fingerprint::from_identity(&id(0x1A86, 0x7523, Some(fake), None)),
                None,
                "{fake}"
            );
        }
    }

    #[test]
    fn a_real_looking_serial_that_happens_to_be_short_is_kept_once_it_has_enough_digits() {
        // Real serials are longer. Two characters is the shortest kept.
        assert!(Fingerprint::from_identity(&id(0x1, 0x2, Some("A5"), None)).is_some());
        assert!(Fingerprint::from_identity(&id(0x1, 0x2, Some("0A"), None)).is_some());
    }

    #[test]
    fn identical_identities_have_equal_fingerprints() {
        let a = Fingerprint::from_identity(&id(0x1A86, 0x7523, Some("XYZ789"), Some(0))).unwrap();
        let b = Fingerprint::from_identity(&id(0x1A86, 0x7523, Some("XYZ789"), Some(0))).unwrap();

        assert_eq!(a, b);
    }
}
