//! Keeps one serial connection alive across unplug and replug (AC-53, T28).
//!
//! `Supervisor` joins the `Reopener` decisions to real work: it lists ports and
//! opens a port through two small traits, so the whole plug, unplug and replug
//! sequence runs in tests with fake ports and no clock. The caller owns the
//! timer and calls `tick` every `HOTPLUG_POLL`.
//!
//! The supervisor never changes what a connection id means. The reopened link
//! is the same connection with the same settings, only on whatever port name
//! the adapter has now.

use std::sync::Arc;

use super::enumerate::PortInfo;
use super::hotplug::{Action, ConnState, Reopener};
use super::{SerialError, SerialSettings};

/// Lists the ports the system has now.
pub trait PortLister {
    fn list(&self) -> Result<Vec<PortInfo>, SerialError>;
}

/// Opens a port and tells whether a link that was open is still alive.
pub trait Opener {
    type Link: LinkProbe;
    fn open(&self, settings: &SerialSettings) -> Result<Arc<Self::Link>, SerialError>;
}

/// What the supervisor needs to know about a link.
pub trait LinkProbe {
    /// False once the link closed, whatever the reason.
    fn is_open(&self) -> bool;
}

pub struct Supervisor<L: PortLister, O: Opener> {
    lister: L,
    opener: O,
    settings: SerialSettings,
    reopener: Reopener,
    link: Option<Arc<O::Link>>,
}

impl<L: PortLister, O: Opener> Supervisor<L, O> {
    /// A connection that is open now as `link`.
    pub fn new(
        lister: L,
        opener: O,
        settings: SerialSettings,
        reopener: Reopener,
        link: Arc<O::Link>,
    ) -> Self {
        Self {
            lister,
            opener,
            settings,
            reopener,
            link: Some(link),
        }
    }

    pub fn state(&self) -> &ConnState {
        self.reopener.state()
    }

    /// The link to use now, or `None` while the port is away.
    pub fn link(&self) -> Option<Arc<O::Link>> {
        self.link.clone()
    }

    /// The port name in use now, which changes after a replug.
    pub fn port_name(&self) -> &str {
        &self.settings.port
    }

    /// One poll: list ports, decide, and open if told to.
    pub fn tick(&mut self) {
        // A link that closed on its own (read error, cable pulled) is lost even
        // if the port is still listed. That tick only records the loss: a port
        // that just failed is not hammered with an open in the same breath.
        if self.link.as_ref().is_some_and(|l| !l.is_open()) {
            self.link = None;
            self.reopener.port_lost();
            return;
        }
        // A failed listing says nothing about the ports, so nothing changes.
        let Ok(ports) = self.lister.list() else {
            return;
        };
        let action = self.reopener.poll(&ports);
        if *self.reopener.state() != ConnState::Connected {
            // The port dropped out of the list. Letting go of the old link closes it.
            self.link = None;
        }
        if let Action::Open(name) = action {
            self.reopen(name);
        }
    }

    pub fn set_auto_reopen(&mut self, on: bool) {
        self.reopener.set_auto_reopen(on);
    }

    /// The user chose to disconnect. The link is dropped, and neither a replug
    /// nor turning automatic reopening on brings it back.
    pub fn user_close(&mut self) {
        self.link = None;
        self.reopener.user_closed();
    }

    /// The user connects by hand on `port`. Works from any state, including
    /// after an error, and replaces the saved port name when it succeeds.
    pub fn user_open(&mut self, port: &str) -> Result<(), SerialError> {
        let mut attempt = self.settings.clone();
        attempt.port = port.to_owned();
        let link = self.opener.open(&attempt)?;
        self.settings = attempt;
        self.link = Some(link);
        self.reopener.user_opened();
        Ok(())
    }

    fn reopen(&mut self, name: String) {
        // Same line parameters and send settings, only the port name is new. The
        // stored name changes only if the open works.
        let mut attempt = self.settings.clone();
        attempt.port = name;
        match self.opener.open(&attempt) {
            Ok(link) => {
                self.settings = attempt;
                self.link = Some(link);
                self.reopener.opened();
            }
            Err(e) => self.reopener.open_failed(e.to_string()),
        }
    }
}

/// The real system: lists ports with the operating system and opens them with
/// `SerialLink`.
pub struct SystemPorts;

impl PortLister for SystemPorts {
    fn list(&self) -> Result<Vec<PortInfo>, SerialError> {
        super::list_ports()
    }
}

impl Opener for SystemPorts {
    type Link = super::SerialLink;
    fn open(&self, settings: &SerialSettings) -> Result<Arc<Self::Link>, SerialError> {
        super::SerialLink::open(settings)
    }
}

impl LinkProbe for super::SerialLink {
    fn is_open(&self) -> bool {
        crate::link::ByteLink::state(self) == crate::link::LinkState::Open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial::enumerate::{PortKind, UsbDetails};
    use crate::serial::identity::UsbIdentity;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn usb(name: &str, serial: &str) -> PortInfo {
        PortInfo {
            name: name.into(),
            kind: PortKind::Usb(UsbDetails {
                identity: UsbIdentity {
                    vid: 0x1A86,
                    pid: 0x7523,
                    serial_number: Some(serial.into()),
                    interface: None,
                },
                manufacturer: None,
                product: None,
            }),
        }
    }

    struct FakeLink {
        open: AtomicBool,
        port: String,
    }

    impl LinkProbe for FakeLink {
        fn is_open(&self) -> bool {
            self.open.load(Ordering::SeqCst)
        }
    }

    /// The world the supervisor sees: which ports exist, and what opens.
    #[derive(Default)]
    struct World {
        ports: Vec<PortInfo>,
        list_fails: bool,
        open_error: Option<SerialError>,
        opened: Vec<String>,
        links: Vec<Arc<FakeLink>>,
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<World>>);

    impl PortLister for Fake {
        fn list(&self) -> Result<Vec<PortInfo>, SerialError> {
            let w = self.0.borrow();
            if w.list_fails {
                Err(SerialError::Other("enumeration failed".into()))
            } else {
                Ok(w.ports.clone())
            }
        }
    }

    impl Opener for Fake {
        type Link = FakeLink;
        fn open(&self, settings: &SerialSettings) -> Result<Arc<FakeLink>, SerialError> {
            let mut w = self.0.borrow_mut();
            if let Some(e) = w.open_error.clone() {
                return Err(e);
            }
            w.opened.push(settings.port.clone());
            let link = Arc::new(FakeLink {
                open: AtomicBool::new(true),
                port: settings.port.clone(),
            });
            w.links.push(link.clone());
            Ok(link)
        }
    }

    fn fingerprint(serial: &str) -> crate::serial::identity::Fingerprint {
        usb("x", serial)
            .fingerprint()
            .expect("usable serial number")
    }

    /// A connected supervisor on COM5, and the world to unplug things from.
    fn connected(auto_reopen: bool) -> (Supervisor<Fake, Fake>, Fake) {
        let world = Fake::default();
        world.0.borrow_mut().ports = vec![usb("COM5", "A50285BI")];
        let settings = SerialSettings::with_baud("COM5", 115_200);
        let link = world.open(&settings).expect("fake opens");
        let sup = Supervisor::new(
            world.clone(),
            world.clone(),
            settings,
            Reopener::new(Some(fingerprint("A50285BI")), auto_reopen),
            link,
        );
        (sup, world)
    }

    fn unplug(world: &Fake) {
        let mut w = world.0.borrow_mut();
        w.ports.clear();
        for l in &w.links {
            l.open.store(false, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_healthy_connection_is_left_alone() {
        let (mut sup, world) = connected(true);

        for _ in 0..3 {
            sup.tick();
        }

        assert_eq!(sup.state(), &ConnState::Connected);
        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
        assert!(sup.link().is_some());
    }

    #[test]
    fn unplugging_moves_to_reconnecting_and_there_is_no_link_to_use() {
        let (mut sup, world) = connected(true);

        unplug(&world);
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Reconnecting);
        assert!(sup.link().is_none());
    }

    #[test]
    fn replugging_reopens_on_the_new_port_name_with_the_same_settings() {
        // AC-53: COM5 went away and the same adapter came back as COM7.
        let (mut sup, world) = connected(true);
        unplug(&world);
        sup.tick();

        world.0.borrow_mut().ports = vec![usb("COM7", "A50285BI")];
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Connected);
        assert_eq!(sup.port_name(), "COM7");
        assert_eq!(world.0.borrow().opened, vec!["COM5", "COM7"]);
        let link = sup.link().expect("reopened");
        assert_eq!(link.port, "COM7");
        assert!(link.is_open());
    }

    #[test]
    fn waiting_does_not_open_anything() {
        let (mut sup, world) = connected(true);
        unplug(&world);

        for _ in 0..5 {
            sup.tick();
        }

        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
    }

    #[test]
    fn a_different_adapter_in_the_old_slot_is_not_opened() {
        let (mut sup, world) = connected(true);
        unplug(&world);
        sup.tick();

        world.0.borrow_mut().ports = vec![usb("COM5", "ZZ999999")];
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Reconnecting);
        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
    }

    #[test]
    fn with_auto_reopen_off_a_replug_does_not_reopen() {
        let (mut sup, world) = connected(false);
        unplug(&world);
        sup.tick();
        assert_eq!(sup.state(), &ConnState::Disconnected);

        world.0.borrow_mut().ports = vec![usb("COM7", "A50285BI")];
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Disconnected);
        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
    }

    #[test]
    fn a_refused_reopen_is_shown_as_an_error_and_not_retried() {
        let (mut sup, world) = connected(true);
        unplug(&world);
        sup.tick();

        {
            let mut w = world.0.borrow_mut();
            w.ports = vec![usb("COM7", "A50285BI")];
            w.open_error = Some(SerialError::InUse);
        }
        sup.tick();
        assert!(matches!(sup.state(), ConnState::Error(why) if why.contains("in use")));

        world.0.borrow_mut().open_error = None;
        sup.tick();
        sup.tick();

        assert!(matches!(sup.state(), ConnState::Error(_)));
        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
    }

    #[test]
    fn an_enumeration_failure_changes_nothing() {
        let (mut sup, world) = connected(true);

        world.0.borrow_mut().list_fails = true;
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Connected);
        assert!(sup.link().is_some());
    }

    #[test]
    fn a_link_that_closed_on_its_own_is_noticed_even_when_the_port_is_still_listed() {
        // The read loop failed (EIO) but the list still shows the port.
        let (mut sup, world) = connected(true);
        world.0.borrow().links[0]
            .open
            .store(false, Ordering::SeqCst);

        sup.tick();

        assert_eq!(sup.state(), &ConnState::Reconnecting);
    }

    #[test]
    fn after_a_lost_link_and_a_listed_port_the_next_tick_reopens() {
        let (mut sup, world) = connected(true);
        world.0.borrow().links[0]
            .open
            .store(false, Ordering::SeqCst);
        sup.tick();

        sup.tick();

        assert_eq!(sup.state(), &ConnState::Connected);
        assert_eq!(world.0.borrow().opened.len(), 2);
    }

    #[test]
    fn two_unplug_and_replug_rounds_work_one_after_the_other() {
        let (mut sup, world) = connected(true);

        for name in ["COM7", "COM9"] {
            unplug(&world);
            sup.tick();
            world.0.borrow_mut().ports = vec![usb(name, "A50285BI")];
            sup.tick();
            assert_eq!(sup.port_name(), name);
            assert_eq!(sup.state(), &ConnState::Connected);
        }
        assert_eq!(world.0.borrow().opened, vec!["COM5", "COM7", "COM9"]);
    }

    #[test]
    fn turning_auto_reopen_off_while_waiting_stops_the_wait() {
        let (mut sup, world) = connected(true);
        unplug(&world);
        sup.tick();

        sup.set_auto_reopen(false);
        world.0.borrow_mut().ports = vec![usb("COM7", "A50285BI")];
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Disconnected);
        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
    }

    #[test]
    fn closing_by_hand_drops_the_link_and_a_replug_does_not_bring_it_back() {
        let (mut sup, world) = connected(true);

        sup.user_close();
        world.0.borrow_mut().ports = vec![usb("COM7", "A50285BI")];
        sup.tick();
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Disconnected);
        assert!(sup.link().is_none());
        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
    }

    #[test]
    fn closing_by_hand_then_turning_auto_reopen_on_still_does_not_reopen() {
        let (mut sup, world) = connected(false);
        sup.user_close();

        sup.set_auto_reopen(true);
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Disconnected);
        assert_eq!(world.0.borrow().opened, vec!["COM5"]);
    }

    #[test]
    fn opening_by_hand_after_closing_connects_on_the_port_the_user_chose() {
        let (mut sup, world) = connected(true);
        sup.user_close();
        world.0.borrow_mut().ports = vec![usb("COM9", "A50285BI")];

        let result = sup.user_open("COM9");

        assert_eq!(result, Ok(()));
        assert_eq!(sup.state(), &ConnState::Connected);
        assert_eq!(sup.port_name(), "COM9");
        assert_eq!(world.0.borrow().opened, vec!["COM5", "COM9"]);
        assert!(sup.link().is_some());
    }

    #[test]
    fn a_failed_manual_open_stays_closed_and_reports_why() {
        let (mut sup, world) = connected(true);
        sup.user_close();
        world.0.borrow_mut().open_error = Some(SerialError::InUse);

        let result = sup.user_open("COM9");

        assert_eq!(result, Err(SerialError::InUse));
        assert_eq!(sup.state(), &ConnState::Disconnected);
        assert!(sup.link().is_none());
        assert_eq!(sup.port_name(), "COM5");
    }

    #[test]
    fn after_a_manual_open_a_later_unplug_is_waited_for_again() {
        let (mut sup, world) = connected(true);
        sup.user_close();
        sup.user_open("COM5").expect("fake opens");

        unplug(&world);
        sup.tick();

        assert_eq!(sup.state(), &ConnState::Reconnecting);
    }
}
