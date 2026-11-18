//! Serial port links (DESIGN.md 4.4, T23). The only module that names the
//! `serialport` crate, so the rest of the workspace sees `SerialLink`.

pub mod enumerate;
pub mod error;
pub mod identity;
pub mod link;

use std::sync::Arc;

pub use enumerate::{display_names, find, list_ports, Match, PortInfo, PortKind, UsbDetails};
pub use error::SerialError;
pub use identity::{Fingerprint, UsbIdentity};
pub use link::{PortLink, READ_POLL};

use error::{from_open, OpenFailure};

/// What `SerialLink::open` needs. Line parameters other than the speed (data
/// bits, parity, stop bits, flow control, DTR and RTS) arrive with T25. Until
/// then a port is opened as 8N1 with no flow control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialSettings {
    /// The port name: `COM5` on Windows, `/dev/ttyUSB0` on Linux.
    pub port: String,
    pub baud_rate: u32,
}

/// A link over a real serial port. It is a `PortLink` whose reader and writer
/// are two handles to the same port.
pub struct SerialLink {
    inner: PortLink<Box<dyn serialport::SerialPort>>,
}

impl SerialLink {
    /// Open the port and start reading. Fails with a `SerialError` that says
    /// what the user can do about it.
    pub fn open(settings: &SerialSettings) -> Result<Arc<Self>, SerialError> {
        // DTR is not raised on open: many boards reset when it goes high, and
        // F-SER-03 asks that opening a port never reboots the target by itself.
        let port = serialport::new(settings.port.as_str(), settings.baud_rate)
            .timeout(READ_POLL)
            .dtr_on_open(false)
            .open()
            .map_err(|e| open_error(&e))?;
        let reader = port.try_clone().map_err(|e| open_error(&e))?;
        Ok(Arc::new(Self {
            inner: PortLink::new(reader, port),
        }))
    }

    pub fn close(&self) {
        self.inner.close();
    }

    /// Why the port closed on its own, if it did.
    pub fn failure(&self) -> Option<SerialError> {
        self.inner.failure()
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
