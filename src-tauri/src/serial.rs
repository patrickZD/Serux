//! Serial port commands (T25). Wiring only: listing and matching live in
//! `serux-transport`. The UI reads the camelCase shapes below.

use serde::Serialize;
use serux_transport::serial::permission::{hint_for, PermissionHint};
use serux_transport::serial::{list_ports, PortInfo, PortKind};

/// One row of the port table in the new-session dialog (mockup figure 4).
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PortView {
    pub name: String,
    /// What the adapter says it is. Empty when the system says nothing.
    pub description: String,
    /// `1A86:7523`, or `None` for a port without USB information.
    pub vid_pid: Option<String>,
    pub serial_number: Option<String>,
}

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SerialCommandError {
    pub message: String,
}

pub fn to_view(port: &PortInfo) -> PortView {
    match &port.kind {
        PortKind::Usb(d) => PortView {
            name: port.name.clone(),
            description: [d.manufacturer.as_deref(), d.product.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            vid_pid: Some(format!("{:04X}:{:04X}", d.identity.vid, d.identity.pid)),
            serial_number: d
                .identity
                .serial_number
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        },
        PortKind::Bluetooth => plain(port, "Bluetooth"),
        PortKind::Pci => plain(port, "PCI"),
        PortKind::Unknown => plain(port, ""),
    }
}

fn plain(port: &PortInfo, description: &str) -> PortView {
    PortView {
        name: port.name.clone(),
        description: description.to_owned(),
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
    fn manufacturer_and_product_are_joined_and_blank_parts_dropped() {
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
            kind: PortKind::Bluetooth,
        };

        let u = to_view(&unknown);
        assert_eq!(
            (u.vid_pid, u.serial_number, u.description.as_str()),
            (None, None, "")
        );
        let b = to_view(&bluetooth);
        assert_eq!((b.vid_pid, b.description.as_str()), (None, "Bluetooth"));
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
