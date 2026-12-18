//! Serial port links (DESIGN.md 4.4, T23). The only module that names the
//! `serialport` crate, so the rest of the workspace sees `SerialLink`.

pub mod bluetooth;
pub mod enumerate;
pub mod error;
pub mod hotplug;
pub mod identity;
pub mod link;
pub mod params;
pub mod permission;
pub mod send;
pub mod supervisor;

use std::sync::Arc;

pub use enumerate::{display_names, find, list_ports, Match, PortInfo, PortKind, UsbDetails};
pub use error::SerialError;
pub use identity::{Fingerprint, UsbIdentity};
pub use link::{PortLink, READ_POLL};
pub use params::{
    DataBits, FlowControl, Level, LineLevels, LineParams, ParamsError, Parity, StopBits,
};
pub use send::{send_break, send_paced, BreakLine, Newline, SendOptions, SendOptionsError, Step};

use error::{from_open, OpenFailure};

/// What `SerialLink::open` needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialSettings {
    /// The port name: `COM5` on Windows, `/dev/ttyUSB0` on Linux.
    pub port: String,
    pub line: LineParams,
}

impl SerialSettings {
    /// A port at the given speed with every other parameter at its default.
    pub fn with_baud(port: impl Into<String>, baud_rate: u32) -> Self {
        Self {
            port: port.into(),
            line: LineParams {
                baud_rate,
                ..LineParams::default()
            },
        }
    }
}

/// A link over a real serial port. It is a `PortLink` whose reader and writer
/// are two handles to the same port.
pub struct SerialLink {
    inner: PortLink<Box<dyn serialport::SerialPort>>,
    /// A third handle to the same port, used only to drive the break line.
    control: std::sync::Mutex<Box<dyn serialport::SerialPort>>,
}

impl SerialLink {
    /// Open the port and start reading. Fails with a `SerialError` that says
    /// what the user can do about it.
    pub fn open(settings: &SerialSettings) -> Result<Arc<Self>, SerialError> {
        let line = &settings.line;
        line.validate()
            .map_err(|e| SerialError::InvalidSetting(e.to_string()))?;
        // DTR defaults to low: many boards reset when it goes high, and F-SER-03
        // asks that opening a port never reboots the target by itself.
        let mut port = serialport::new(settings.port.as_str(), line.baud_rate)
            .timeout(READ_POLL)
            .data_bits(line.data_bits.into())
            .parity(line.parity.into())
            .stop_bits(line.stop_bits.into())
            .flow_control(line.flow_control.into())
            .dtr_on_open(line.dtr_on_open == Level::High)
            .open()
            .map_err(|e| open_error(&e))?;
        if line.applies_rts_by_hand() {
            let want_high = line.rts_on_open == Level::High;
            // Not every port has modem control lines: a pty, some Bluetooth and
            // CDC devices refuse the call with ENOTTY. Asking for RTS high on
            // such a port is an error the user must see. Asking for low is the
            // default and only a best effort, so a refusal must not stop the open.
            if let Err(e) = port.write_request_to_send(want_high) {
                if want_high {
                    return Err(SerialError::InvalidSetting(format!(
                        "RTS cannot be set on this port: {}",
                        e.description
                    )));
                }
            }
        }
        let reader = port.try_clone().map_err(|e| open_error(&e))?;
        // EXPERIMENT (typing latency): see `PollingReader`. Windows only.
        #[cfg(windows)]
        let reader = link::PollingReader::new(reader);
        let control = port.try_clone().map_err(|e| open_error(&e))?;
        Ok(Arc::new(Self {
            inner: PortLink::new(reader, port),
            control: std::sync::Mutex::new(control),
        }))
    }

    /// Hold the line in break for `BREAK_HOLD` (F-SER-08). Blocks for that long,
    /// so callers run it off the UI thread.
    pub fn send_break(&self) -> Result<(), SerialError> {
        let mut port = self
            .control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        send::send_break(
            &mut PortBreak(&mut **port),
            send::BREAK_HOLD,
            &mut std::thread::sleep,
        )
    }

    pub fn close(&self) {
        self.inner.close();
    }

    /// Why the port closed on its own, if it did.
    pub fn failure(&self) -> Option<SerialError> {
        self.inner.failure()
    }
}

/// Drives break on an open port.
struct PortBreak<'a>(&'a mut dyn serialport::SerialPort);

impl send::BreakLine for PortBreak<'_> {
    fn set_break(&mut self) -> Result<(), SerialError> {
        self.0.set_break().map_err(|e| open_error(&e))
    }
    fn clear_break(&mut self) -> Result<(), SerialError> {
        self.0.clear_break().map_err(|e| open_error(&e))
    }
}

fn open_error(e: &serialport::Error) -> SerialError {
    let kind = match e.kind() {
        serialport::ErrorKind::NoDevice => OpenFailure::NoDevice,
        serialport::ErrorKind::InvalidInput => OpenFailure::InvalidInput,
        serialport::ErrorKind::Io(k) => OpenFailure::Io(k),
        serialport::ErrorKind::Unknown => OpenFailure::Unknown,
    };
    from_open(kind, &e.description)
}

impl crate::link::ByteLink for SerialLink {
    fn write(&self, bytes: serux_types::secret::WriteBytes) -> Result<(), crate::link::LinkError> {
        self.inner.write(bytes)
    }

    fn subscribe(&self) -> tokio::sync::broadcast::Receiver<crate::link::RxChunk> {
        self.inner.subscribe()
    }

    fn state(&self) -> crate::link::LinkState {
        self.inner.state()
    }
}
