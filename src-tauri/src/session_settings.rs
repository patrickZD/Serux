//! What the settings window of an open connection shows (DESIGN.md 3.1.6,
//! F-SER-12, AC-233). The backend keeps one `ConnectionSettings` per open
//! connection, in memory only: it is read to fill the window and is never
//! written to disk, to an event or to a log.
//!
//! RL-03: a password, a private key's text and a key passphrase are not in this
//! type. SSH keeps only the *name* of the authentication method.

use serde::Serialize;

use crate::serial_session::{FlowForm, LineForm, NewlineForm, ParityForm, SendForm};
use crate::ssh_commands::{AuthForm, SshForm};

/// The settings of one open connection, camelCase as in `ui/src/shell/api.ts`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionSettings {
    #[serde(rename_all = "camelCase")]
    Serial {
        port: String,
        baud_rate: u32,
        data_bits: u8,
        parity: &'static str,
        stop_bits: u8,
        flow_control: &'static str,
        dtr_on_open: bool,
        rts_on_open: bool,
        newline: &'static str,
        local_echo: bool,
        char_delay_ms: u64,
        line_delay_ms: u64,
    },
    #[serde(rename_all = "camelCase")]
    Ssh {
        host: String,
        port: u16,
        user: String,
        /// `password`, `keyboardInteractive` or `publicKey`: the name only.
        auth: &'static str,
        /// For a key: whether it has a passphrase. The passphrase is never kept.
        has_passphrase: bool,
    },
}

impl ConnectionSettings {
    /// From the form a serial connection was opened with.
    pub fn of_serial(port: &str, line: &LineForm, send: &SendForm) -> Self {
        Self::Serial {
            port: port.to_owned(),
            baud_rate: line.baud_rate,
            data_bits: line.data_bits,
            parity: match line.parity {
                ParityForm::None => "none",
                ParityForm::Even => "even",
                ParityForm::Odd => "odd",
            },
            stop_bits: line.stop_bits,
            flow_control: match line.flow_control {
                FlowForm::None => "none",
                FlowForm::RtsCts => "rtsCts",
                FlowForm::XonXoff => "xonXoff",
            },
            dtr_on_open: line.dtr_on_open,
            rts_on_open: line.rts_on_open,
            newline: match send.newline {
                NewlineForm::Cr => "cr",
                NewlineForm::Lf => "lf",
                NewlineForm::Crlf => "crlf",
            },
            local_echo: send.local_echo,
            char_delay_ms: send.char_delay_ms,
            line_delay_ms: send.line_delay_ms,
        }
    }

    /// From the form an SSH connection was opened with. The key text is dropped here.
    pub fn of_ssh(form: &SshForm) -> Self {
        let (auth, has_passphrase) = match &form.auth {
            AuthForm::Password => ("password", false),
            AuthForm::KeyboardInteractive => ("keyboardInteractive", false),
            AuthForm::PublicKey { has_passphrase, .. } => ("publicKey", *has_passphrase),
        };
        Self::Ssh {
            host: form.host.clone(),
            port: form.port,
            user: form.user.clone(),
            auth,
            has_passphrase,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> LineForm {
        serde_json::from_value(serde_json::json!({
            "baudRate": 921600, "dataBits": 7, "parity": "even", "stopBits": 2,
            "flowControl": "rtsCts", "dtrOnOpen": true, "rtsOnOpen": false
        }))
        .unwrap()
    }

    fn send() -> SendForm {
        serde_json::from_value(serde_json::json!({
            "newline": "lf", "localEcho": true, "charDelayMs": 5, "lineDelayMs": 50
        }))
        .unwrap()
    }

    fn ssh_form(auth: serde_json::Value) -> SshForm {
        serde_json::from_value(serde_json::json!({
            "deviceId": "n60", "connectionName": "n60-ssh", "host": "lab-host.test",
            "port": 2222, "user": "fae", "auth": auth, "cols": 80, "rows": 24
        }))
        .unwrap()
    }

    #[test]
    fn a_serial_connection_reports_the_port_line_and_send_settings_it_was_opened_with() {
        let got =
            serde_json::to_value(ConnectionSettings::of_serial("COM5", &line(), &send())).unwrap();

        assert_eq!(got["kind"], "serial");
        assert_eq!(got["port"], "COM5");
        assert_eq!(got["baudRate"], 921_600);
        assert_eq!(got["dataBits"], 7);
        assert_eq!(got["parity"], "even");
        assert_eq!(got["stopBits"], 2);
        assert_eq!(got["flowControl"], "rtsCts");
        assert_eq!(got["dtrOnOpen"], true);
        assert_eq!(got["rtsOnOpen"], false);
        assert_eq!(got["newline"], "lf");
        assert_eq!(got["localEcho"], true);
        assert_eq!(got["charDelayMs"], 5);
        assert_eq!(got["lineDelayMs"], 50);
    }

    #[test]
    fn an_ssh_connection_reports_host_port_user_and_the_name_of_the_method() {
        let form = ssh_form(serde_json::json!({ "kind": "password" }));

        let got = serde_json::to_value(ConnectionSettings::of_ssh(&form)).unwrap();

        assert_eq!(got["kind"], "ssh");
        assert_eq!(got["host"], "lab-host.test");
        assert_eq!(got["port"], 2222);
        assert_eq!(got["user"], "fae");
        assert_eq!(got["auth"], "password");
        assert_eq!(got["hasPassphrase"], false);
    }

    #[test]
    fn a_private_key_text_never_reaches_the_settings() {
        // RL-03: the canary is the key body; it must not appear anywhere in the output.
        let canary = "KEY-BODY-CANARY-7731";
        let form = ssh_form(serde_json::json!({
            "kind": "publicKey", "keyText": canary, "hasPassphrase": true
        }));

        let text = serde_json::to_string(&ConnectionSettings::of_ssh(&form)).unwrap();

        assert!(!text.contains(canary), "{text}");
        assert!(text.contains("\"auth\":\"publicKey\""), "{text}");
        assert!(text.contains("\"hasPassphrase\":true"), "{text}");
    }

    #[test]
    fn keyboard_interactive_is_named_as_the_window_names_it() {
        let form = ssh_form(serde_json::json!({ "kind": "keyboardInteractive" }));

        let got = serde_json::to_value(ConnectionSettings::of_ssh(&form)).unwrap();

        assert_eq!(got["auth"], "keyboardInteractive");
    }
}
