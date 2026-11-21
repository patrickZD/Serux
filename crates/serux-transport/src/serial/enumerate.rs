//! Listing serial ports and finding a port again by its fingerprint
//! (F-SER-01, F-DEV-04, AC-45).
//!
//! The matching works on `PortInfo`, which has no dependency on the operating
//! system, so it is tested with made-up lists. `list_ports` is the thin part that
//! asks the system.

use super::bluetooth::{bluetooth_ports, BluetoothDetails};
use super::identity::{Fingerprint, UsbIdentity};

/// What kind of port this is, as far as the system tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortKind {
    /// A USB serial adapter or a device with a USB serial interface.
    Usb(UsbDetails),
    /// A Bluetooth serial profile (Windows lists these as COM ports).
    Bluetooth(BluetoothDetails),
    /// A built-in or PCI port.
    Pci,
    /// The system gave no further information.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDetails {
    pub identity: UsbIdentity,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
}

/// One port as the user sees it in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfo {
    /// `COM5` or `/dev/ttyUSB0`. It can change when the adapter is replugged.
    pub name: String,
    pub kind: PortKind,
}

impl PortInfo {
    /// The fingerprint, when this port has one: only a USB port with a usable
    /// serial number does. A Bluetooth port, a PCI port and a USB adapter without
    /// a serial number have an empty identity (AC-45).
    pub fn fingerprint(&self) -> Option<Fingerprint> {
        match &self.kind {
            PortKind::Usb(details) => Fingerprint::from_identity(&details.identity),
            _ => None,
        }
    }

    /// A line for a list: the name, then what the adapter says it is.
    pub fn description(&self) -> String {
        match &self.kind {
            PortKind::Usb(d) => {
                let text: Vec<&str> = [d.manufacturer.as_deref(), d.product.as_deref()]
                    .into_iter()
                    .flatten()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                let ids = format!("{:04X}:{:04X}", d.identity.vid, d.identity.pid);
                if text.is_empty() {
                    format!("{} ({ids})", self.name)
                } else {
                    format!("{} - {} ({ids})", self.name, text.join(" "))
                }
            }
            PortKind::Bluetooth(_) => format!("{} - Bluetooth", self.name),
            PortKind::Pci => format!("{} - PCI", self.name),
            PortKind::Unknown => self.name.clone(),
        }
    }
}

/// Ask the system for its serial ports. Sorted by name for a stable list.
pub fn list_ports() -> Result<Vec<PortInfo>, super::SerialError> {
    let found =
        serialport::available_ports().map_err(|e| super::SerialError::Other(e.description))?;
    // Read once per listing: Windows reports Bluetooth ports as unknown.
    let bluetooth = bluetooth_ports();
    let mut ports: Vec<PortInfo> = found
        .into_iter()
        .map(|info| convert(info, &bluetooth))
        .collect();
    ports.sort_by(|a, b| natural_order(&a.name, &b.name));
    Ok(ports)
}

fn convert(
    info: serialport::SerialPortInfo,
    bluetooth: &std::collections::HashMap<String, BluetoothDetails>,
) -> PortInfo {
    let kind = match info.port_type {
        serialport::SerialPortType::UsbPort(u) => PortKind::Usb(UsbDetails {
            identity: UsbIdentity {
                vid: u.vid,
                pid: u.pid,
                serial_number: u.serial_number,
                interface: u.interface,
            },
            manufacturer: u.manufacturer,
            product: u.product,
        }),
        serialport::SerialPortType::BluetoothPort => PortKind::Bluetooth(
            bluetooth
                .get(&info.port_name.to_ascii_uppercase())
                .cloned()
                .unwrap_or_default(),
        ),
        serialport::SerialPortType::PciPort => PortKind::Pci,
        serialport::SerialPortType::Unknown => {
            match bluetooth.get(&info.port_name.to_ascii_uppercase()) {
                Some(details) => PortKind::Bluetooth(details.clone()),
                None => PortKind::Unknown,
            }
        }
    };
    PortInfo {
        name: info.port_name,
        kind,
    }
}

/// `COM3` before `COM16`, which plain text order gets wrong.
fn natural_order(a: &str, b: &str) -> std::cmp::Ordering {
    fn split(s: &str) -> (&str, u64) {
        let at = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
        (&s[..at], s[at..].parse().unwrap_or(0))
    }
    split(a).cmp(&split(b)).then_with(|| a.cmp(b))
}

/// Where a remembered port is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Match<'a> {
    /// Exactly one present port has the fingerprint.
    Found(&'a PortInfo),
    /// Nothing present has it: the adapter is unplugged.
    Absent,
    /// More than one present port has it. The adapter's channels cannot be told
    /// apart, so reopening either would be a guess.
    Ambiguous(Vec<&'a PortInfo>),
}

/// Find the port that has `remembered`. Never falls back to the old name: the
/// whole point is that `COM5` may now be a different adapter.
pub fn find<'a>(ports: &'a [PortInfo], remembered: &Fingerprint) -> Match<'a> {
    let mut hits: Vec<&PortInfo> = ports
        .iter()
        .filter(|p| p.fingerprint().as_ref() == Some(remembered))
        .collect();
    match hits.len() {
        0 => Match::Absent,
        1 => Match::Found(hits.remove(0)),
        _ => Match::Ambiguous(hits),
    }
}

/// Names to show when two present ports have the same name (AC-45), each paired
/// with a label from the caller. A name that is unique is returned unchanged.
pub fn display_names(
    ports: &[PortInfo],
    label_of: impl Fn(&PortInfo) -> Option<String>,
) -> Vec<String> {
    ports
        .iter()
        .map(|p| {
            let clashes = ports.iter().filter(|q| q.name == p.name).count() > 1;
            match (clashes, label_of(p)) {
                // The separator ADR-0038 shows between the name and the label.
                (true, Some(label)) => format!("{} \u{b7} {label}", p.name),
                _ => p.name.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(
        name: &str,
        vid: u16,
        pid: u16,
        serial: Option<&str>,
        interface: Option<u8>,
    ) -> PortInfo {
        PortInfo {
            name: name.into(),
            kind: PortKind::Usb(UsbDetails {
                identity: UsbIdentity {
                    vid,
                    pid,
                    serial_number: serial.map(str::to_owned),
                    interface,
                },
                manufacturer: Some("QinHeng".into()),
                product: Some("USB Serial".into()),
            }),
        }
    }

    fn plain(name: &str, kind: PortKind) -> PortInfo {
        PortInfo {
            name: name.into(),
            kind,
        }
    }

    fn fp(vid: u16, pid: u16, serial: &str, interface: Option<u8>) -> Fingerprint {
        Fingerprint::from_identity(&UsbIdentity {
            vid,
            pid,
            serial_number: Some(serial.into()),
            interface,
        })
        .unwrap()
    }

    #[test]
    fn a_usb_port_with_a_serial_number_has_a_fingerprint() {
        let p = usb("COM5", 0x1A86, 0x7523, Some("A50285BI"), Some(0));

        assert_eq!(p.fingerprint().unwrap().as_str(), "1A86:7523:A50285BI:00");
    }

    #[test]
    fn bluetooth_pci_unknown_and_serial_less_usb_ports_have_an_empty_identity() {
        // The two Bluetooth ports on this machine (COM3, COM16) are the real case.
        for p in [
            plain("COM3", PortKind::Bluetooth(BluetoothDetails::default())),
            plain("COM16", PortKind::Bluetooth(BluetoothDetails::default())),
            plain("/dev/ttyS0", PortKind::Pci),
            plain("COM9", PortKind::Unknown),
            usb("COM7", 0x1A86, 0x7523, None, Some(0)),
        ] {
            assert_eq!(p.fingerprint(), None, "{}", p.name);
        }
    }

    #[test]
    fn the_same_adapter_is_found_after_its_port_number_changes() {
        // AC-45: COM5 becomes COM7 after a replug.
        let remembered = usb("COM5", 0x1A86, 0x7523, Some("A50285BI"), Some(0))
            .fingerprint()
            .unwrap();
        let now = [
            plain("COM3", PortKind::Bluetooth(BluetoothDetails::default())),
            usb("COM7", 0x1A86, 0x7523, Some("A50285BI"), Some(0)),
        ];

        match find(&now, &remembered) {
            Match::Found(p) => assert_eq!(p.name, "COM7"),
            other => panic!("expected Found, got {other:?}"),
        }
    }

    #[test]
    fn a_different_adapter_now_on_the_old_port_name_is_not_a_match() {
        let remembered = fp(0x1A86, 0x7523, "A50285BI", Some(0));
        let now = [usb("COM5", 0x1A86, 0x7523, Some("SOMEONE-ELSE"), Some(0))];

        assert_eq!(find(&now, &remembered), Match::Absent);
    }

    #[test]
    fn an_unplugged_adapter_is_absent() {
        let remembered = fp(0x1A86, 0x7523, "A50285BI", Some(0));

        assert_eq!(find(&[], &remembered), Match::Absent);
        assert_eq!(
            find(
                &[plain(
                    "COM3",
                    PortKind::Bluetooth(BluetoothDetails::default())
                )],
                &remembered
            ),
            Match::Absent
        );
    }

    #[test]
    fn the_right_channel_of_a_dual_port_adapter_is_picked() {
        let second = fp(0x0403, 0x6010, "FT1", Some(1));
        let now = [
            usb("COM8", 0x0403, 0x6010, Some("FT1"), Some(0)),
            usb("COM9", 0x0403, 0x6010, Some("FT1"), Some(1)),
        ];

        match find(&now, &second) {
            Match::Found(p) => assert_eq!(p.name, "COM9"),
            other => panic!("expected Found, got {other:?}"),
        }
    }

    #[test]
    fn two_ports_with_one_fingerprint_are_reported_as_ambiguous_not_guessed() {
        let f = fp(0x1, 0x2, "DUP", Some(0));
        let now = [
            usb("COM4", 0x1, 0x2, Some("DUP"), Some(0)),
            usb("COM6", 0x1, 0x2, Some("DUP"), Some(0)),
        ];

        match find(&now, &f) {
            Match::Ambiguous(ports) => {
                assert_eq!(
                    ports.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
                    ["COM4", "COM6"]
                );
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }

    #[test]
    fn description_names_the_port_and_what_it_says_it_is() {
        let p = usb("COM5", 0x1A86, 0x7523, Some("A50285BI"), Some(0));

        let text = p.description();

        assert!(text.starts_with("COM5"), "{text}");
        assert!(
            text.contains("QinHeng") && text.contains("USB Serial"),
            "{text}"
        );
        assert!(text.contains("1A86:7523"), "{text}");
    }

    #[test]
    fn a_bluetooth_port_is_described_without_usb_details() {
        let text = plain("COM3", PortKind::Bluetooth(BluetoothDetails::default())).description();

        assert!(
            text.starts_with("COM3") && text.contains("Bluetooth"),
            "{text}"
        );
        assert!(!text.contains(':'), "no VID or PID to show: {text}");
    }

    #[test]
    fn a_usb_port_missing_its_product_text_is_still_described() {
        let mut p = usb("COM5", 0x1, 0x2, None, None);
        if let PortKind::Usb(d) = &mut p.kind {
            d.manufacturer = None;
            d.product = None;
        }

        assert!(p.description().starts_with("COM5"));
    }

    #[test]
    fn two_ports_with_the_same_name_get_their_labels_appended() {
        // AC-45: both boards report COM5.
        let ports = [
            usb("COM5", 0x1, 0x2, Some("SN-A1"), Some(0)),
            usb("COM5", 0x1, 0x2, Some("SN-B2"), Some(0)),
        ];
        let labels = ["N60-A1D1", "T80-A3D1"];
        let names = display_names(&ports, |p| match &p.kind {
            PortKind::Usb(d) => match d.identity.serial_number.as_deref() {
                Some("SN-A1") => Some(labels[0].to_owned()),
                Some("SN-B2") => Some(labels[1].to_owned()),
                _ => None,
            },
            _ => None,
        });

        assert_eq!(names, ["COM5 \u{b7} N60-A1D1", "COM5 \u{b7} T80-A3D1"]);
    }

    #[test]
    fn a_unique_name_is_left_alone_even_when_a_label_exists() {
        let ports = [
            usb("COM5", 0x1, 0x2, Some("SN-A1"), Some(0)),
            usb("COM6", 0x1, 0x2, Some("SN-B2"), Some(0)),
        ];

        assert_eq!(
            display_names(&ports, |_| Some("X".into())),
            ["COM5", "COM6"]
        );
    }

    #[test]
    fn a_clashing_port_without_a_label_keeps_the_bare_name() {
        let ports = [
            usb("COM5", 0x1, 0x2, Some("SN-A1"), Some(0)),
            usb("COM5", 0x1, 0x2, Some("SN-B2"), Some(0)),
        ];

        assert_eq!(display_names(&ports, |_| None), ["COM5", "COM5"]);
    }

    #[test]
    fn listing_the_real_system_does_not_fail() {
        // Whatever this machine has. On the author's PC that is Bluetooth ports;
        // on a CI runner it may be none. Only the shape is checked.
        let ports = list_ports().expect("the system should answer");

        for p in &ports {
            assert!(!p.name.is_empty());
        }
    }

    #[test]
    fn ports_are_ordered_by_number_not_by_text() {
        // Text order puts COM16 before COM3. People read COM3 first.
        let mut names = ["COM16", "COM3", "COM21", "COM4", "COM10", "COM9"];

        names.sort_by(|a, b| natural_order(a, b));

        assert_eq!(names, ["COM3", "COM4", "COM9", "COM10", "COM16", "COM21"]);
    }

    #[test]
    fn linux_names_are_ordered_by_kind_then_number() {
        let mut names = [
            "/dev/ttyUSB10",
            "/dev/ttyUSB2",
            "/dev/ttyACM1",
            "/dev/ttyUSB0",
            "/dev/ttyS0",
        ];

        names.sort_by(|a, b| natural_order(a, b));

        assert_eq!(
            names,
            [
                "/dev/ttyACM1",
                "/dev/ttyS0",
                "/dev/ttyUSB0",
                "/dev/ttyUSB2",
                "/dev/ttyUSB10"
            ]
        );
    }

    #[test]
    fn a_name_without_a_number_sorts_without_panicking() {
        let mut names = ["tty", "COM1", "", "COM"];

        names.sort_by(|a, b| natural_order(a, b));

        assert_eq!(names.len(), 4);
    }
}
