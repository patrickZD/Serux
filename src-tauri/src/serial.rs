//! Serial port commands (T25). Wiring only: listing and matching live in
//! `serux-transport`. The UI reads the camelCase shapes below.

use serde::Serialize;
use serux_transport::serial::permission::{hint_for, PermissionHint};
use serux_transport::serial::{list_ports, PortInfo, PortKind};

/// One row of the port table in the new-session dialog (mockup figure 7).
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PortView {
    pub name: String,
    /// What the adapter says it is; for a Bluetooth port, the paired device's
    /// name. Empty when the system says nothing.
    pub description: String,
    /// `usb`, `bluetooth`, `pci` or `other`. The window words it, so the text is translated.
    pub kind: &'static str,
    /// `1A86:7523`, or `None` for a port without USB information.
    pub vid_pid: Option<String>,
    pub serial_number: Option<String>,
}

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SerialCommandError {
    pub message: String,
}

/// The name an adapter gives itself, without what the table already shows.
/// Windows hands over its friendly name, which ends in the port name
/// ("USB-SERIAL CH340 (COM9)"); that is repeated in the first column. The
/// maker ("wch.cn") says who made the chip, not what the port is, so it is only
/// used when there is no product name at all.
fn usb_description(maker: Option<&str>, product: Option<&str>) -> String {
    match non_blank(product) {
        Some(name) => strip_port_suffix(name).to_owned(),
        None => non_blank(maker).unwrap_or_default().to_owned(),
    }
}

fn non_blank(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|s| !s.is_empty())
}

/// `"USB-SERIAL CH340 (COM9)"` becomes `"USB-SERIAL CH340"`. Only a trailing
/// `(COMn)` or `(/dev/...)` group goes; other brackets are part of the name.
fn strip_port_suffix(name: &str) -> &str {
    let Some(open) = name.rfind(" (") else {
        return name;
    };
    let inner = name[open + 2..].strip_suffix(')');
    match inner {
        Some(p) if is_port_name(p) => name[..open].trim_end(),
        _ => name,
    }
}

fn is_port_name(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    let digits = upper.strip_prefix("COM");
    digits.is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
        || text.starts_with("/dev/")
}

pub fn to_view(port: &PortInfo) -> PortView {
    match &port.kind {
        PortKind::Usb(d) => PortView {
            name: port.name.clone(),
            kind: "usb",
            description: usb_description(d.manufacturer.as_deref(), d.product.as_deref()),
            vid_pid: Some(format!("{:04X}:{:04X}", d.identity.vid, d.identity.pid)),
            serial_number: d
                .identity
                .serial_number
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        },
        PortKind::Bluetooth(d) => PortView {
            description: d.device_name.clone().unwrap_or_default(),
            ..plain(port, "bluetooth")
        },
        PortKind::Pci => plain(port, "pci"),
        PortKind::Unknown => plain(port, "other"),
    }
}

fn plain(port: &PortInfo, kind: &'static str) -> PortView {
    PortView {
        name: port.name.clone(),
        kind,
        description: String::new(),
        vid_pid: None,
        serial_number: None,
    }
}

/// The hint for a refused serial port, or `None` where it does not apply.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PermissionHintView {
    pub command: String,
    pub needs_relogin: bool,
}

impl From<PermissionHint> for PermissionHintView {
    fn from(h: PermissionHint) -> Self {
        Self {
            command: h.command,
            needs_relogin: h.needs_relogin,
        }
    }
}

/// The account name the app runs as. Read here, not sent by the UI, so the
/// command in the hint cannot be steered by the page.
fn current_user_name() -> Option<String> {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
}

/// What to show when Linux refuses to open a serial port (F-SER-09).
#[tauri::command]
pub fn serial_permission_hint() -> Option<PermissionHintView> {
    hint_for(cfg!(target_os = "linux"), current_user_name().as_deref()).map(Into::into)
}

/// The serial ports the system lists now, in natural order (`COM3` before `COM16`).
#[tauri::command]
pub async fn serial_list_ports() -> Result<Vec<PortView>, SerialCommandError> {
    // Enumeration can block on a slow driver, so it stays off the async runtime.
    let ports = tauri::async_runtime::spawn_blocking(list_ports)
        .await
        .map_err(|_| SerialCommandError {
            message: "listing serial ports was interrupted".to_owned(),
        })?
        .map_err(|e| SerialCommandError {
            message: e.to_string(),
        })?;
    Ok(ports.iter().map(to_view).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_transport::serial::bluetooth::BluetoothDetails;
    use serux_transport::serial::{UsbDetails, UsbIdentity};

    fn usb(
        name: &str,
        vid: u16,
        pid: u16,
        serial: Option<&str>,
        maker: Option<&str>,
        product: Option<&str>,
    ) -> PortInfo {
        PortInfo {
            name: name.to_owned(),
            kind: PortKind::Usb(UsbDetails {
                identity: UsbIdentity {
                    vid,
                    pid,
                    serial_number: serial.map(str::to_owned),
                    interface: None,
                },
                manufacturer: maker.map(str::to_owned),
                product: product.map(str::to_owned),
            }),
        }
    }

    #[test]
    fn a_usb_port_shows_its_ids_serial_number_and_description() {
        let view = to_view(&usb(
            "COM5",
            0x1A86,
            0x7523,
            Some("A50285BI"),
            None,
            Some("USB-SERIAL CH340"),
        ));

        assert_eq!(view.name, "COM5");
        assert_eq!(view.description, "USB-SERIAL CH340");
        assert_eq!(view.vid_pid.as_deref(), Some("1A86:7523"));
        assert_eq!(view.serial_number.as_deref(), Some("A50285BI"));
    }

    #[test]
    fn the_maker_is_left_out_when_the_product_has_a_name() {
        // "wch.cn USB-SERIAL CH340": the maker of the chip is not what the port is.
        let view = to_view(&usb(
            "COM9",
            0x1A86,
            0x7523,
            None,
            Some("wch.cn"),
            Some("USB-SERIAL CH340"),
        ));

        assert_eq!(view.description, "USB-SERIAL CH340");
    }

    #[test]
    fn the_maker_is_used_when_there_is_no_product_name() {
        let view = to_view(&usb(
            "COM7",
            0x10C4,
            0xEA60,
            None,
            Some("Silicon Labs"),
            Some("  "),
        ));

        assert_eq!(view.description, "Silicon Labs");
        assert_eq!(view.serial_number, None);
    }

    #[test]
    fn the_port_name_the_system_adds_to_the_product_is_removed() {
        for (given, shown) in [
            ("USB-SERIAL CH340 (COM9)", "USB-SERIAL CH340"),
            (
                "Silicon Labs CP210x USB to UART Bridge (COM12)",
                "Silicon Labs CP210x USB to UART Bridge",
            ),
            ("USB Serial Port (com3)", "USB Serial Port"),
            ("FT232R (/dev/ttyUSB0)", "FT232R"),
            // Brackets that are part of the name stay.
            ("Dual UART (Channel A)", "Dual UART (Channel A)"),
            ("Adapter (COM)", "Adapter (COM)"),
            ("Adapter (COM9x)", "Adapter (COM9x)"),
            ("(COM9)", "(COM9)"),
        ] {
            let view = to_view(&usb("COM9", 1, 2, None, Some("m"), Some(given)));
            assert_eq!(view.description, shown, "{given}");
        }
    }

    #[test]
    fn a_blank_serial_number_is_shown_as_missing() {
        let view = to_view(&usb("COM8", 0x0403, 0x6001, Some("  "), None, None));

        assert_eq!(view.serial_number, None);
        assert_eq!(view.description, "");
    }

    #[test]
    fn ports_without_usb_information_have_no_ids() {
        let unknown = PortInfo {
            name: "COM3".to_owned(),
            kind: PortKind::Unknown,
        };
        let bluetooth = PortInfo {
            name: "COM9".to_owned(),
            kind: PortKind::Bluetooth(BluetoothDetails::default()),
        };

        let u = to_view(&unknown);
        assert_eq!(
            (u.vid_pid, u.serial_number, u.description.as_str(), u.kind),
            (None, None, "", "other")
        );
        let b = to_view(&bluetooth);
        assert_eq!(
            (b.vid_pid, b.description.as_str(), b.kind),
            (None, "", "bluetooth")
        );
    }

    #[test]
    fn a_bluetooth_port_is_described_by_the_paired_device_name() {
        let port = PortInfo {
            name: "COM16".to_owned(),
            kind: PortKind::Bluetooth(BluetoothDetails {
                device_name: Some("HC-05".to_owned()),
            }),
        };

        let json = serde_json::to_value(to_view(&port)).expect("json");

        assert_eq!(json["kind"], "bluetooth");
        assert_eq!(json["description"], "HC-05");
        assert_eq!(json["vidPid"], serde_json::Value::Null);
        // Which way the port goes is not sent: the window has no use for it.
        assert_eq!(json.get("bluetooth"), None);
    }

    #[test]
    fn the_hint_serializes_with_camel_case_keys() {
        let view =
            PermissionHintView::from(hint_for(true, Some("patrick")).expect("linux gets a hint"));
        let json = serde_json::to_value(view).expect("plain data");

        assert_eq!(json["command"], "sudo usermod -aG dialout patrick");
        assert_eq!(json["needsRelogin"], true);
    }

    #[test]
    fn the_hint_exists_only_where_the_group_does() {
        assert_eq!(
            serial_permission_hint().is_some(),
            cfg!(target_os = "linux")
        );
    }

    #[test]
    fn the_view_serializes_with_camel_case_keys() {
        let json = serde_json::to_value(to_view(&usb("COM5", 1, 2, Some("AB"), None, None)))
            .expect("a view is plain data");

        assert_eq!(json["vidPid"], "0001:0002");
        assert_eq!(json["serialNumber"], "AB");
    }
}
