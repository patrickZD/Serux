//! Bluetooth serial ports on Windows (F-SER-01, DESIGN.md 4.4.1).
//!
//! Windows makes a COM port for every paired device that offers the serial port
//! profile, often two. serialport lists them with no information at all. The
//! registry says which COM port belongs to which paired device, so the dialog
//! can name the device.
//!
//! Only reads. Anything that cannot be read leaves the port as "unknown"; it is
//! never an error, since the port can still be opened.

use std::collections::HashMap;

/// What is known about one Bluetooth serial port.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BluetoothDetails {
    /// The name the paired device gave itself, such as `HC-05`, when Windows has it.
    pub device_name: Option<String>,
}

/// The address of the paired device in a Bluetooth instance id, lower case.
///
/// An instance id looks like `7&2a8b1a9c&0&98D331FB5A2E_C00000000`: the part after
/// the last `&`, up to `_`, is the address. A port that waits to be called has
/// no device behind it, so its address is all zeros and there is none.
pub fn paired_address(instance: &str) -> Option<String> {
    let tail = instance.rsplit('&').next()?;
    let address = tail.split('_').next()?;
    let shaped = address.len() == 12 && address.bytes().all(|b| b.is_ascii_hexdigit());
    if !shaped || address.bytes().all(|b| b == b'0') {
        return None;
    }
    Some(address.to_ascii_lowercase())
}

/// The device name as Windows keeps it: UTF-8, ended by a NUL. Blank is none.
pub fn decode_name(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[..end]);
    // A name is shown as text in the dialog; control characters have no place in it.
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    let trimmed = clean.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// The Bluetooth serial ports Windows knows of, by upper-case port name
/// (`COM3`). Empty on other systems and whenever the registry cannot be read.
#[cfg(windows)]
pub fn bluetooth_ports() -> HashMap<String, BluetoothDetails> {
    use windows_registry::LOCAL_MACHINE;

    let mut out = HashMap::new();
    let Ok(root) = LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Enum\BTHENUM") else {
        return out;
    };
    let Ok(services) = root.keys() else {
        return out;
    };
    for service in services {
        let Ok(device) = root.open(&service) else {
            continue;
        };
        let Ok(instances) = device.keys() else {
            continue;
        };
        for instance in instances {
            let Ok(params) = device.open(format!(r"{instance}\Device Parameters")) else {
                continue;
            };
            let Ok(port) = params.get_string("PortName") else {
                continue;
            };
            let device_name = paired_address(&instance).and_then(|a| paired_name(&a));
            out.insert(
                port.trim().to_ascii_uppercase(),
                BluetoothDetails { device_name },
            );
        }
    }
    out
}

#[cfg(windows)]
fn paired_name(address: &str) -> Option<String> {
    let key = windows_registry::LOCAL_MACHINE
        .open(format!(
            r"SYSTEM\CurrentControlSet\Services\BTHPORT\Parameters\Devices\{address}"
        ))
        .ok()?;
    let value = key.get_value("Name").ok()?;
    decode_name(&value)
}

#[cfg(not(windows))]
pub fn bluetooth_ports() -> HashMap<String, BluetoothDetails> {
    // Linux names Bluetooth ports /dev/rfcomm*, and serialport says what they are.
    HashMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_to_a_paired_device_carries_its_address() {
        assert_eq!(
            paired_address("7&2a8b1a9c&0&98D331FB5A2E_C00000000"),
            Some("98d331fb5a2e".to_owned())
        );
    }

    #[test]
    fn a_port_that_waits_to_be_called_has_no_device_address() {
        assert_eq!(paired_address("7&2a8b1a9c&0&000000000000_00000002"), None);
    }

    #[test]
    fn an_instance_id_that_does_not_have_the_shape_says_nothing() {
        for odd in [
            "",
            "abc",
            "7&x&0&12345_C0",
            "7&x&0&98D331FB5A2G_C0",
            "7&x&0&98D331FB5A2E5_C0",
        ] {
            assert_eq!(paired_address(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_name_ends_at_the_first_nul_and_is_trimmed() {
        assert_eq!(decode_name(b"HC-05\0\0garbage"), Some("HC-05".to_owned()));
        assert_eq!(decode_name(b"  Thor BT  "), Some("Thor BT".to_owned()));
        assert_eq!(
            decode_name("蓝牙模块\0".as_bytes()),
            Some("蓝牙模块".to_owned())
        );
    }

    #[test]
    fn a_blank_or_missing_name_is_none_and_control_characters_are_dropped() {
        assert_eq!(decode_name(b""), None);
        assert_eq!(decode_name(b"\0abc"), None);
        assert_eq!(decode_name(b"   "), None);
        assert_eq!(decode_name(b"a\x1b[31mb"), Some("a[31mb".to_owned()));
    }

    /// Lists what this machine has. Run by hand: it reads the real registry.
    #[test]
    #[ignore]
    fn list_the_bluetooth_ports_of_this_machine() {
        let ports = bluetooth_ports();
        for (name, details) in &ports {
            println!("{name}: {details:?}");
        }
    }
}
