//! Hot-plug handling for a serial connection (F-DEV-04, F-SER-09, AC-53, T28).
//!
//! `Reopener` is a state machine with no I/O. The caller lists the ports every
//! `HOTPLUG_POLL_MS`, feeds the list in, and does what the returned `Action`
//! says. Keeping the decision apart from the polling and the opening means the
//! whole plug, unplug and replug sequence is tested with made-up port lists.
//!
//! A port is found again by its USB fingerprint, never by its name: after a
//! replug `COM5` may be a different adapter (AC-45). When the fingerprint cannot
//! single out one port, nothing is reopened, because opening the wrong adapter
//! would send a user's keystrokes to another device.

use std::time::Duration;

use super::enumerate::{find, Match, PortInfo};
use super::identity::Fingerprint;

/// How often the ports are listed (`<HOTPLUG_POLL_MS>`).
pub const HOTPLUG_POLL: Duration = Duration::from_millis(1000);

/// What a connection is doing, as the UI shows it (F-DEV-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnState {
    /// Open and working.
    Connected,
    /// The port went away and is being waited for.
    Reconnecting,
    /// The adapter is back but cannot be told apart from another one, or the
    /// reopen failed. The user must act.
    Error(String),
    /// The user turned automatic reopening off, or closed the connection.
    Disconnected,
}

/// What the caller should do after a poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// Open the port with this name now.
    Open(String),
}

pub struct Reopener {
    fingerprint: Option<Fingerprint>,
    auto_reopen: bool,
    state: ConnState,
    /// True after the user chose to disconnect. A replug or turning automatic
    /// reopening on does not undo it; only `user_opened` does.
    closed_by_user: bool,
}

impl Reopener {
    /// A connection that is open now. `fingerprint` is `None` for a port that
    /// has none (Bluetooth, PCI, a USB adapter without a serial number): such a
    /// port cannot be found again by identity.
    pub fn new(fingerprint: Option<Fingerprint>, auto_reopen: bool) -> Self {
        Self {
            fingerprint,
            auto_reopen,
            state: ConnState::Connected,
            closed_by_user: false,
        }
    }

    pub fn state(&self) -> &ConnState {
        &self.state
    }

    /// The open port failed or vanished (a read error, EIO, the handle was
    /// invalidated). Moves to `Reconnecting`, or `Disconnected` when automatic
    /// reopening is off or there is no fingerprint to look for.
    pub fn port_lost(&mut self) {
        if self.state != ConnState::Connected {
            return;
        }
        self.state = self.waiting_state();
    }

    /// One poll. `ports` is what the system lists now.
    pub fn poll(&mut self, ports: &[PortInfo]) -> Action {
        let Some(fingerprint) = self.fingerprint.as_ref() else {
            return Action::Nothing;
        };
        match (&self.state, find(ports, fingerprint)) {
            // Still in the list, perhaps under a new name: nothing to do.
            (ConnState::Connected, Match::Found(_) | Match::Ambiguous(_)) => Action::Nothing,
            // The list is the second source of truth: a port that is no longer
            // listed is lost even if the read loop has not failed yet.
            (ConnState::Connected, Match::Absent) => {
                self.port_lost();
                Action::Nothing
            }
            (ConnState::Reconnecting, Match::Found(port)) => Action::Open(port.name.clone()),
            (ConnState::Reconnecting, Match::Ambiguous(candidates)) => {
                let names: Vec<&str> = candidates.iter().map(|p| p.name.as_str()).collect();
                self.state = ConnState::Error(format!(
                    "more than one port matches this adapter ({}); choose one by hand",
                    names.join(", ")
                ));
                Action::Nothing
            }
            // Waiting for the adapter, or in a state that only the user leaves.
            _ => Action::Nothing,
        }
    }

    /// The caller tried `Action::Open` and it worked.
    pub fn opened(&mut self) {
        self.state = ConnState::Connected;
    }

    /// The caller tried `Action::Open` and it failed. The text is for the user.
    /// Polling does not retry: a port that refuses needs a decision, not a loop.
    pub fn open_failed(&mut self, why: impl Into<String>) {
        self.state = ConnState::Error(why.into());
    }

    /// The user turned automatic reopening on or off.
    pub fn set_auto_reopen(&mut self, on: bool) {
        self.auto_reopen = on;
        match (&self.state, on) {
            (ConnState::Reconnecting, false) => self.state = ConnState::Disconnected,
            // Turned on after a loss that was not being waited for. Not after the
            // user closed the connection: that was their decision.
            (ConnState::Disconnected, true)
                if self.fingerprint.is_some() && !self.closed_by_user =>
            {
                self.state = ConnState::Reconnecting;
            }
            _ => {}
        }
    }

    /// The user chose to disconnect. Unlike a lost port, this is never undone
    /// by a replug or by turning automatic reopening on.
    pub fn user_closed(&mut self) {
        self.closed_by_user = true;
        self.state = ConnState::Disconnected;
    }

    /// The user connected by hand. Starts a normal open connection again.
    pub fn user_opened(&mut self) {
        self.closed_by_user = false;
        self.state = ConnState::Connected;
    }

    fn waiting_state(&self) -> ConnState {
        if self.auto_reopen && self.fingerprint.is_some() {
            ConnState::Reconnecting
        } else {
            ConnState::Disconnected
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial::enumerate::{PortKind, UsbDetails};
    use crate::serial::identity::UsbIdentity;

    fn usb(name: &str, serial: Option<&str>, interface: Option<u8>) -> PortInfo {
        PortInfo {
            name: name.into(),
            kind: PortKind::Usb(UsbDetails {
                identity: UsbIdentity {
                    vid: 0x1A86,
                    pid: 0x7523,
                    serial_number: serial.map(str::to_owned),
                    interface,
                },
                manufacturer: None,
                product: None,
            }),
        }
    }

    fn fp(serial: &str, interface: Option<u8>) -> Fingerprint {
        usb("x", Some(serial), interface)
            .fingerprint()
            .expect("a usable serial number")
    }

    fn lost_reopener(serial: &str) -> Reopener {
        let mut r = Reopener::new(Some(fp(serial, None)), true);
        r.port_lost();
        r
    }

    #[test]
    fn a_new_connection_is_connected_and_asks_for_nothing() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), true);

        assert_eq!(r.state(), &ConnState::Connected);
        assert_eq!(
            r.poll(&[usb("COM5", Some("A50285BI"), None)]),
            Action::Nothing
        );
        assert_eq!(r.state(), &ConnState::Connected);
    }

    #[test]
    fn losing_the_port_moves_to_reconnecting() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), true);

        r.port_lost();

        assert_eq!(r.state(), &ConnState::Reconnecting);
    }

    #[test]
    fn while_the_adapter_is_unplugged_it_keeps_waiting_without_acting() {
        let mut r = lost_reopener("A50285BI");

        for _ in 0..5 {
            assert_eq!(
                r.poll(&[usb("COM3", Some("OTHER123"), None)]),
                Action::Nothing
            );
        }
        assert_eq!(r.state(), &ConnState::Reconnecting);
    }

    #[test]
    fn replugging_the_same_adapter_asks_to_open_its_new_name() {
        // The AC-53 case: COM5 went away, the same adapter came back as COM7.
        let mut r = lost_reopener("A50285BI");

        let action = r.poll(&[usb("COM7", Some("A50285BI"), None)]);

        assert_eq!(action, Action::Open("COM7".into()));
    }

    #[test]
    fn a_different_adapter_on_the_old_name_is_not_opened() {
        let mut r = lost_reopener("A50285BI");

        // COM5 is back, but it is another adapter.
        let action = r.poll(&[usb("COM5", Some("ZZ999999"), None)]);

        assert_eq!(action, Action::Nothing);
        assert_eq!(r.state(), &ConnState::Reconnecting);
    }

    #[test]
    fn a_successful_open_returns_to_connected() {
        let mut r = lost_reopener("A50285BI");
        let _ = r.poll(&[usb("COM7", Some("A50285BI"), None)]);

        r.opened();

        assert_eq!(r.state(), &ConnState::Connected);
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Nothing
        );
    }

    #[test]
    fn a_failed_open_is_an_error_the_user_sees_and_polling_stops_retrying() {
        let mut r = lost_reopener("A50285BI");
        let _ = r.poll(&[usb("COM7", Some("A50285BI"), None)]);

        r.open_failed("the port is in use by another program");

        assert_eq!(
            r.state(),
            &ConnState::Error("the port is in use by another program".into())
        );
        // No retry loop against a port that refuses: the user decides.
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Nothing
        );
    }

    #[test]
    fn two_ports_with_the_fingerprint_are_never_guessed() {
        // Two channels of one adapter, and the fingerprint carries no interface.
        let mut r = lost_reopener("A50285BI");

        let action = r.poll(&[
            usb("COM7", Some("A50285BI"), None),
            usb("COM8", Some("A50285BI"), None),
        ]);

        assert_eq!(action, Action::Nothing);
        assert!(
            matches!(r.state(), ConnState::Error(why) if why.contains("COM7") && why.contains("COM8"))
        );
    }

    #[test]
    fn the_interface_number_tells_two_channels_of_one_adapter_apart() {
        let mut r = Reopener::new(Some(fp("A50285BI", Some(1))), true);
        r.port_lost();

        let action = r.poll(&[
            usb("COM7", Some("A50285BI"), Some(0)),
            usb("COM8", Some("A50285BI"), Some(1)),
        ]);

        assert_eq!(action, Action::Open("COM8".into()));
    }

    #[test]
    fn a_port_without_a_fingerprint_cannot_be_found_again() {
        let mut r = Reopener::new(None, true);

        r.port_lost();

        assert_eq!(r.state(), &ConnState::Disconnected);
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Nothing
        );
    }

    #[test]
    fn with_auto_reopen_off_a_lost_port_stays_disconnected_and_nothing_opens() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), false);

        r.port_lost();

        assert_eq!(r.state(), &ConnState::Disconnected);
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Nothing
        );
    }

    #[test]
    fn turning_auto_reopen_off_while_waiting_stops_the_wait() {
        let mut r = lost_reopener("A50285BI");

        r.set_auto_reopen(false);

        assert_eq!(r.state(), &ConnState::Disconnected);
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Nothing
        );
    }

    #[test]
    fn turning_auto_reopen_on_again_resumes_waiting_after_a_loss() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), false);
        r.port_lost();

        r.set_auto_reopen(true);

        assert_eq!(r.state(), &ConnState::Reconnecting);
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Open("COM7".into())
        );
    }

    #[test]
    fn turning_it_on_while_connected_changes_nothing_visible() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), false);

        r.set_auto_reopen(true);

        assert_eq!(r.state(), &ConnState::Connected);
    }

    #[test]
    fn a_second_loss_while_already_waiting_changes_nothing() {
        let mut r = lost_reopener("A50285BI");

        r.port_lost();

        assert_eq!(r.state(), &ConnState::Reconnecting);
    }

    #[test]
    fn a_connected_port_that_disappears_from_the_list_is_noticed_by_polling() {
        // The read loop may not fail at once on every platform. The list is the
        // second source: the port is not in it any more.
        let mut r = Reopener::new(Some(fp("A50285BI", None)), true);

        let action = r.poll(&[usb("COM3", Some("OTHER123"), None)]);

        assert_eq!(action, Action::Nothing);
        assert_eq!(r.state(), &ConnState::Reconnecting);
    }

    #[test]
    fn a_connected_port_that_stays_in_the_list_under_a_new_name_is_still_connected() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), true);

        r.poll(&[usb("COM9", Some("A50285BI"), None)]);

        assert_eq!(r.state(), &ConnState::Connected);
    }

    #[test]
    fn the_poll_interval_is_one_second() {
        assert_eq!(HOTPLUG_POLL, Duration::from_millis(1000));
    }

    #[test]
    fn a_connection_the_user_closed_stays_closed_when_auto_reopen_is_turned_on() {
        // The user pressed disconnect. Switching the option on afterwards must
        // not bring the connection back by itself.
        let mut r = Reopener::new(Some(fp("A50285BI", None)), false);
        r.user_closed();

        r.set_auto_reopen(true);

        assert_eq!(r.state(), &ConnState::Disconnected);
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Nothing
        );
    }

    #[test]
    fn a_connection_the_user_closed_is_not_reopened_by_a_replug() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), true);
        r.user_closed();

        let action = r.poll(&[usb("COM7", Some("A50285BI"), None)]);

        assert_eq!(action, Action::Nothing);
        assert_eq!(r.state(), &ConnState::Disconnected);
    }

    #[test]
    fn closing_while_waiting_for_the_adapter_stops_the_wait() {
        let mut r = lost_reopener("A50285BI");

        r.user_closed();

        assert_eq!(r.state(), &ConnState::Disconnected);
        assert_eq!(
            r.poll(&[usb("COM7", Some("A50285BI"), None)]),
            Action::Nothing
        );
    }

    #[test]
    fn the_user_can_connect_again_after_closing() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), true);
        r.user_closed();

        r.user_opened();

        assert_eq!(r.state(), &ConnState::Connected);
    }

    #[test]
    fn a_loss_after_the_user_connected_again_is_waited_for_as_usual() {
        let mut r = Reopener::new(Some(fp("A50285BI", None)), true);
        r.user_closed();
        r.user_opened();

        r.port_lost();

        assert_eq!(r.state(), &ConnState::Reconnecting);
    }

    #[test]
    fn a_loss_without_auto_reopen_can_still_be_resumed_by_turning_it_on() {
        // The case set_auto_reopen(true) was written for: lost, not user-closed.
        let mut r = Reopener::new(Some(fp("A50285BI", None)), false);
        r.port_lost();
        assert_eq!(r.state(), &ConnState::Disconnected);

        r.set_auto_reopen(true);

        assert_eq!(r.state(), &ConnState::Reconnecting);
    }
}
