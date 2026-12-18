//! `session_list`: the connections that are open now (T35e, DESIGN.md 4.14.3).
//!
//! The window learns of a connection from the command that opened it and of
//! its changes from `connection-state` events. A window that reloads has
//! neither, but the backend's connections are still up: a serial port stays
//! held, and F-SER-10 would keep saying the device is busy with no way to
//! disconnect it. This is what the window asks on start, so it finds them
//! again.
//!
//! Only what the window needs to draw a tab and a status dot, and to say which
//! port or host a tab is on when it asks before closing it (`target`). No host
//! key, no credential, no key text.

use serde::Serialize;
use serux_types::status::ConnectionStatus;

use crate::serial_commands::LiveConnections;
use crate::serial_monitor::StatusChange;
use crate::ssh_commands::SshConnections;

/// What kind of connection, for the tab's colored badge (COM blue, SSH green).
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Serial,
    Ssh,
    /// A local terminal (ADR-0049). It belongs to no device.
    Local,
}

/// One open connection, camelCase as in `ui/src/shell/api.ts`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub connection_id: String,
    /// `None` for a local terminal, which belongs to no device (ADR-0049 D4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub kind: Kind,
    /// The name the person gave the connection, as typed in the dialog.
    pub name: String,
    pub status: &'static str,
    pub reason: Option<String>,
    /// The shell a local terminal was started from, so the window can start it
    /// again. Only a local terminal has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_item: Option<String>,
    /// The exit code of a local terminal whose shell ended by itself. Absent while
    /// it runs and when the system gave none: never read as 0 (RL-09).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<u32>,
    /// Where the connection goes, for the close confirmation: the port name of
    /// a serial connection, `user@host:port` of an SSH one.
    pub target: String,
}

impl SessionView {
    pub fn new(
        connection_id: &str,
        device_id: &str,
        kind: Kind,
        name: &str,
        target: &str,
        current: &StatusChange,
    ) -> Self {
        Self {
            connection_id: connection_id.to_owned(),
            device_id: Some(device_id.to_owned()),
            kind,
            name: name.to_owned(),
            status: status_name(current.status),
            reason: current.reason.clone(),
            launch_item: None,
            exit_code: None,
            target: target.to_owned(),
        }
    }

    /// A local terminal: no device. `target` is the program name.
    pub fn local(
        connection_id: &str,
        name: &str,
        target: &str,
        status: ConnectionStatus,
        reason: Option<String>,
        launch_item: &str,
        exit_code: Option<u32>,
    ) -> Self {
        Self {
            connection_id: connection_id.to_owned(),
            device_id: None,
            kind: Kind::Local,
            name: name.to_owned(),
            status: status_name(status),
            reason,
            launch_item: Some(launch_item.to_owned()),
            exit_code,
            target: target.to_owned(),
        }
    }
}

fn status_name(status: ConnectionStatus) -> &'static str {
    status.as_str()
}

/// Every open connection, serial and SSH, in a stable order (by connection id),
/// so the tabs do not shuffle between two calls.
pub fn list(serial: &LiveConnections, ssh: &SshConnections) -> Vec<SessionView> {
    let mut all = serial.views();
    all.extend(ssh.views());
    all.sort_by(|a, b| a.connection_id.cmp(&b.connection_id));
    all
}

/// `list` plus the local terminals, in one order.
pub fn list_all(
    serial: &LiveConnections,
    ssh: &SshConnections,
    local: &crate::local_shell::LocalShells,
) -> Vec<SessionView> {
    let mut all = list(serial, ssh);
    all.extend(local.views());
    all.sort_by(|a, b| a.connection_id.cmp(&b.connection_id));
    all
}

// Tauri requires async commands with borrowed State arguments to return a Result; these
// never fail.
#[allow(clippy::result_unit_err)]
#[tauri::command]
pub async fn session_list(
    serial: tauri::State<'_, LiveConnections>,
    ssh: tauri::State<'_, SshConnections>,
    local: tauri::State<'_, crate::local_shell::LocalShells>,
) -> Result<Vec<SessionView>, ()> {
    Ok(list_all(&serial, &ssh, &local))
}

/// The settings an open connection was opened with, for the settings window
/// (F-SER-12). `None` for an id that is not open, and for a local terminal.
#[allow(clippy::result_unit_err)]
#[tauri::command]
pub async fn session_settings(
    connection_id: String,
    serial: tauri::State<'_, LiveConnections>,
    ssh: tauri::State<'_, SshConnections>,
) -> Result<Option<crate::session_settings::ConnectionSettings>, ()> {
    Ok(serial
        .settings_of(&connection_id)
        .or_else(|| ssh.settings_of(&connection_id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(status: ConnectionStatus, reason: Option<&str>) -> StatusChange {
        StatusChange {
            status,
            reason: reason.map(str::to_owned),
        }
    }

    #[test]
    fn a_view_carries_what_a_tab_and_a_dot_need_and_nothing_else() {
        let v = SessionView::new(
            "ssh:thor-ssh",
            "thor",
            Kind::Ssh,
            "thor-ssh",
            "root@10.0.0.5:22",
            &change(
                ConnectionStatus::Disconnected,
                Some("the connection was closed"),
            ),
        );

        let json = serde_json::to_value(&v).unwrap();

        assert_eq!(json["connectionId"], "ssh:thor-ssh");
        assert_eq!(json["deviceId"], "thor");
        assert_eq!(json["kind"], "ssh");
        assert_eq!(json["status"], "disconnected");
        assert_eq!(json["reason"], "the connection was closed");
        assert_eq!(json["target"], "root@10.0.0.5:22");
        let keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys.len(),
            7,
            "no field beyond the seven the window uses: {keys:?}"
        );
    }

    #[test]
    fn the_five_statuses_keep_the_names_the_window_colors_by() {
        for (status, name) in [
            (ConnectionStatus::Connected, "connected"),
            (ConnectionStatus::Connecting, "connecting"),
            (ConnectionStatus::Reconnecting, "reconnecting"),
            (ConnectionStatus::Disconnected, "disconnected"),
            (ConnectionStatus::Error, "error"),
        ] {
            let v = SessionView::new(
                "com:a",
                "d",
                Kind::Serial,
                "a",
                "COM1",
                &change(status, None),
            );

            assert_eq!(v.status, name);
        }
    }

    use crate::serial_monitor::SwitchLink;
    use crate::ssh_commands::SshLive;
    use crate::ssh_monitor::{Observed, Redial, RedialFuture, SshMonitor};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// A link whose state the test flips.
    struct Wire(AtomicBool);

    impl Observed for Wire {
        fn status(&self) -> ConnectionStatus {
            if self.0.load(Ordering::SeqCst) {
                ConnectionStatus::Disconnected
            } else {
                ConnectionStatus::Connected
            }
        }
        fn reason(&self) -> Option<String> {
            self.0
                .load(Ordering::SeqCst)
                .then(|| "the connection was closed".to_owned())
        }
        fn close(&self) {}
        fn resize(&self, _cols: u16, _rows: u16) -> Result<(), String> {
            Ok(())
        }
    }

    struct NeverRedial;

    impl Redial for NeverRedial {
        fn redial(&self) -> RedialFuture {
            Box::pin(async { Err(crate::ssh_session::ConnectError::Cancelled) })
        }
    }

    fn ssh_live(id: &str, device: &str, name: &str, wire: Arc<Wire>) -> Arc<SshLive> {
        Arc::new(SshLive {
            device: device.to_owned(),
            id: id.parse().unwrap(),
            name: name.to_owned(),
            target: "root@10.0.0.5:22".to_owned(),
            monitor: Arc::new(SshMonitor::new(
                SwitchLink::new(),
                wire,
                Box::new(NeverRedial),
            )),
            stop: Arc::new(AtomicBool::new(false)),
            settings: crate::session_settings::ConnectionSettings::Ssh {
                host: "10.0.0.5".to_owned(),
                port: 22,
                user: "root".to_owned(),
                auth: "password",
                has_passphrase: false,
            },
        })
    }

    /// A serial connection with a fixed status, standing in for a held port.
    struct FixedMonitor(StatusChange);

    impl crate::serial_monitor::Supervised for FixedMonitor {
        fn tick(&self) -> Option<StatusChange> {
            None
        }
        fn current(&self) -> StatusChange {
            self.0.clone()
        }
        fn send_break(&self) -> Result<(), String> {
            Ok(())
        }
        fn user_close(&self) {}
    }

    fn serial_live(
        id: &str,
        device: &str,
        name: &str,
        now: StatusChange,
    ) -> Arc<crate::serial_commands::Live> {
        Arc::new(crate::serial_commands::Live {
            device: device.to_owned(),
            id: id.parse().unwrap(),
            name: name.to_owned(),
            port: format!("COM{}", name.len()),
            close: std::sync::Mutex::new(None),
            stop: Arc::new(AtomicBool::new(false)),
            link: SwitchLink::new(),
            monitor: Arc::new(FixedMonitor(now)),
            send: serux_transport::serial::SendOptions::default(),
            settings: crate::session_settings::ConnectionSettings::Serial {
                port: "COM1".to_owned(),
                baud_rate: 115_200,
                data_bits: 8,
                parity: "none",
                stop_bits: 1,
                flow_control: "none",
                dtr_on_open: false,
                rts_on_open: false,
                newline: "crlf",
                local_echo: false,
                char_delay_ms: 0,
                line_delay_ms: 0,
            },
        })
    }

    #[test]
    fn the_settings_of_an_open_connection_are_found_by_its_id_and_an_unknown_id_has_none() {
        let serial = LiveConnections::default();
        let ssh = SshConnections::default();
        serial.insert_for_test(serial_live(
            "com:n60-com",
            "n60",
            "n60-com",
            change(ConnectionStatus::Connected, None),
        ));

        let found = serial.settings_of("com:n60-com");

        assert!(matches!(
            found,
            Some(crate::session_settings::ConnectionSettings::Serial {
                baud_rate: 115_200,
                ..
            })
        ));
        assert!(serial.settings_of("com:other").is_none());
        assert!(ssh.settings_of("ssh:other").is_none());
    }

    #[test]
    fn an_ssh_connection_reports_its_own_settings_and_not_a_serial_one() {
        let ssh = SshConnections::default();
        let wire = Arc::new(Wire(AtomicBool::new(false)));
        ssh.insert_for_test(ssh_live("ssh:n60-ssh", "n60", "n60-ssh", wire));

        let found = ssh.settings_of("ssh:n60-ssh");

        assert!(matches!(
            found,
            Some(crate::session_settings::ConnectionSettings::Ssh { port: 22, .. })
        ));
    }

    #[test]
    fn a_serial_port_still_held_after_a_reload_is_found_again() {
        // The reason this command exists: the port stays open in the backend, so
        // F-SER-10 keeps saying the device is busy. The window must be able to
        // see the connection to disconnect it.
        let serial = LiveConnections::default();
        let ssh = SshConnections::default();
        serial.insert_for_test(serial_live(
            "com:n60-com",
            "n60",
            "n60-com",
            change(ConnectionStatus::Connected, None),
        ));

        let got = list(&serial, &ssh);

        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, Kind::Serial);
        assert_eq!(got[0].connection_id, "com:n60-com");
        assert_eq!(got[0].name, "n60-com");
        assert_eq!(got[0].status, "connected");
        // `serial_live` names the port after the length of the name.
        assert_eq!(got[0].target, "COM7");
    }

    #[test]
    fn the_connection_that_holds_a_port_is_found_by_the_port_name_in_any_case() {
        let serial = LiveConnections::default();
        // `serial_live` names the port after the length of the name: "n100-com" is COM8.
        serial.insert_for_test(serial_live(
            "com:n100-com",
            "n100",
            "n100-com",
            change(ConnectionStatus::Connected, None),
        ));

        assert_eq!(serial.holder_of("COM8").as_deref(), Some("n100-com"));
        assert_eq!(serial.holder_of("com8").as_deref(), Some("n100-com"));
        assert_eq!(serial.holder_of("COM9"), None);
        assert_eq!(serial.holder_of("COM80"), None);
    }

    #[test]
    fn serial_and_ssh_connections_share_one_ordered_list() {
        let serial = LiveConnections::default();
        let ssh = SshConnections::default();
        serial.insert_for_test(serial_live(
            "com:b-com",
            "d",
            "b-com",
            change(
                ConnectionStatus::Reconnecting,
                Some("the port was unplugged"),
            ),
        ));
        ssh.insert_for_test(ssh_live(
            "ssh:a-ssh",
            "d",
            "a-ssh",
            Arc::new(Wire(AtomicBool::new(false))),
        ));

        let got = list(&serial, &ssh);

        let ids: Vec<_> = got.iter().map(|v| v.connection_id.as_str()).collect();
        assert_eq!(ids, ["com:b-com", "ssh:a-ssh"]);
        assert_eq!(got[0].status, "reconnecting");
        assert_eq!(got[0].reason.as_deref(), Some("the port was unplugged"));
    }

    #[test]
    fn an_open_ssh_connection_is_listed_with_its_name_device_and_status() {
        let serial = LiveConnections::default();
        let ssh = SshConnections::default();
        ssh.insert_for_test(ssh_live(
            "ssh:thor-ssh",
            "thor",
            "thor-ssh",
            Arc::new(Wire(AtomicBool::new(false))),
        ));

        let got = list(&serial, &ssh);

        assert_eq!(got.len(), 1);
        assert_eq!(got[0].connection_id, "ssh:thor-ssh");
        assert_eq!(got[0].device_id.as_deref(), Some("thor"));
        assert_eq!(got[0].kind, Kind::Ssh);
        assert_eq!(got[0].name, "thor-ssh");
        assert_eq!(got[0].status, "connected");
    }

    #[test]
    fn a_reloaded_window_sees_a_dropped_connection_as_disconnected_with_the_reason() {
        let serial = LiveConnections::default();
        let ssh = SshConnections::default();
        let wire = Arc::new(Wire(AtomicBool::new(false)));
        ssh.insert_for_test(ssh_live("ssh:a-ssh", "a", "a-ssh", Arc::clone(&wire)));

        // The link drops while no window is listening for the event.
        wire.0.store(true, Ordering::SeqCst);
        let got = list(&serial, &ssh);

        assert_eq!(got[0].status, "disconnected");
        assert_eq!(got[0].reason.as_deref(), Some("the connection was closed"));
    }

    #[test]
    fn the_order_is_by_connection_id_so_tabs_do_not_shuffle() {
        let serial = LiveConnections::default();
        let ssh = SshConnections::default();
        for id in ["ssh:c-ssh", "ssh:a-ssh", "ssh:b-ssh"] {
            let name = id.trim_start_matches("ssh:");
            ssh.insert_for_test(ssh_live(
                id,
                "d",
                name,
                Arc::new(Wire(AtomicBool::new(false))),
            ));
        }

        let ids: Vec<_> = list(&serial, &ssh)
            .into_iter()
            .map(|v| v.connection_id)
            .collect();

        assert_eq!(ids, ["ssh:a-ssh", "ssh:b-ssh", "ssh:c-ssh"]);
    }

    #[test]
    fn nothing_open_is_an_empty_list_not_an_error() {
        assert!(list(&LiveConnections::default(), &SshConnections::default()).is_empty());
    }
}
