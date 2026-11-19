//! Opening a real serial port from the UI form (T35a, part 3, F-SER-02, F-SER-10).
//!
//! The form the dialog submits is turned into `SerialSettings` here and nowhere
//! else, so the wire names the UI uses (`rtsCts`, `xonXoff`, booleans for DTR and
//! RTS) are mapped in one place. Wiring only: the port, the link and the session
//! files are the library crates' work.

use serde::Deserialize;
use serux_transport::serial::params::{DataBits, FlowControl, Level, LineParams, Parity, StopBits};
use serux_transport::serial::SerialSettings;

/// What `NewSerialDialog` submits for the line, camelCase as in `ui/src/serial/api.ts`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LineForm {
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: ParityForm,
    pub stop_bits: u8,
    pub flow_control: FlowForm,
    pub dtr_on_open: bool,
    pub rts_on_open: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ParityForm {
    None,
    Even,
    Odd,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FlowForm {
    None,
    RtsCts,
    XonXoff,
}

/// Why a form was refused. The message is for the dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormError(pub String);

impl std::fmt::Display for FormError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn level(on: bool) -> Level {
    if on {
        Level::High
    } else {
        Level::Low
    }
}

impl LineForm {
    pub fn to_params(&self) -> Result<LineParams, FormError> {
        let data_bits = match self.data_bits {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            8 => DataBits::Eight,
            other => return Err(FormError(format!("{other} data bits is not supported"))),
        };
        let stop_bits = match self.stop_bits {
            1 => StopBits::One,
            2 => StopBits::Two,
            other => return Err(FormError(format!("{other} stop bits is not supported"))),
        };
        let params = LineParams {
            baud_rate: self.baud_rate,
            data_bits,
            parity: match self.parity {
                ParityForm::None => Parity::None,
                ParityForm::Even => Parity::Even,
                ParityForm::Odd => Parity::Odd,
            },
            stop_bits,
            flow_control: match self.flow_control {
                FlowForm::None => FlowControl::None,
                FlowForm::RtsCts => FlowControl::RtsCts,
                FlowForm::XonXoff => FlowControl::XonXoff,
            },
            dtr_on_open: level(self.dtr_on_open),
            rts_on_open: level(self.rts_on_open),
        };
        params.validate().map_err(|e| FormError(e.to_string()))?;
        Ok(params)
    }
}

pub fn settings_from(port: &str, line: &LineForm) -> Result<SerialSettings, FormError> {
    if port.trim().is_empty() {
        return Err(FormError("choose a serial port".to_owned()));
    }
    Ok(SerialSettings {
        port: port.to_owned(),
        line: line.to_params()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> serde_json::Value {
        serde_json::json!({
            "baudRate": 115200, "dataBits": 8, "parity": "none", "stopBits": 1,
            "flowControl": "none", "dtrOnOpen": false, "rtsOnOpen": false
        })
    }

    fn parse(v: serde_json::Value) -> LineForm {
        serde_json::from_value(v).expect("a valid form")
    }

    #[test]
    fn the_default_form_is_115200_8n1_with_dtr_and_rts_low() {
        let p = parse(form()).to_params().unwrap();

        assert_eq!(p, LineParams::default());
        assert_eq!(p.dtr_on_open, Level::Low, "opening must not reset a board");
    }

    #[test]
    fn the_ui_names_for_flow_control_and_parity_are_understood() {
        let mut v = form();
        v["flowControl"] = "rtsCts".into();
        v["parity"] = "even".into();
        v["dataBits"] = 7.into();
        v["stopBits"] = 2.into();

        let p = parse(v).to_params().unwrap();

        assert_eq!(p.flow_control, FlowControl::RtsCts);
        assert_eq!(p.parity, Parity::Even);
        assert_eq!(p.data_bits, DataBits::Seven);
        assert_eq!(p.stop_bits, StopBits::Two);
        let mut x = form();
        x["flowControl"] = "xonXoff".into();
        assert_eq!(
            parse(x).to_params().unwrap().flow_control,
            FlowControl::XonXoff
        );
    }

    #[test]
    fn a_checked_dtr_box_means_high() {
        let mut v = form();
        v["dtrOnOpen"] = true.into();
        v["rtsOnOpen"] = true.into();

        let p = parse(v).to_params().unwrap();

        assert_eq!((p.dtr_on_open, p.rts_on_open), (Level::High, Level::High));
    }

    #[test]
    fn an_unknown_name_or_a_wrong_type_is_refused_at_parse_time() {
        let mut v = form();
        v["flowControl"] = "rts-cts".into();
        assert!(serde_json::from_value::<LineForm>(v).is_err());
        let mut v = form();
        v["parity"] = "mark".into();
        assert!(serde_json::from_value::<LineForm>(v).is_err());
        let mut v = form();
        v.as_object_mut().unwrap().remove("baudRate");
        assert!(serde_json::from_value::<LineForm>(v).is_err());
    }

    #[test]
    fn unsupported_bit_counts_are_refused_with_a_message() {
        let mut v = form();
        v["dataBits"] = 9.into();
        assert!(parse(v).to_params().unwrap_err().0.contains("data bits"));
        let mut v = form();
        v["stopBits"] = 3.into();
        assert!(parse(v).to_params().unwrap_err().0.contains("stop bits"));
    }

    #[test]
    fn the_library_checks_still_apply_baud_range_and_rts_with_hardware_flow() {
        let mut v = form();
        v["baudRate"] = 10.into();
        assert!(parse(v).to_params().is_err());
        let mut v = form();
        v["flowControl"] = "rtsCts".into();
        v["rtsOnOpen"] = true.into();
        assert!(parse(v).to_params().is_err());
    }

    #[test]
    fn a_blank_port_is_refused_before_anything_is_opened() {
        let line = parse(form());

        assert!(settings_from("", &line).is_err());
        assert!(settings_from("   ", &line).is_err());
        assert_eq!(settings_from("COM5", &line).unwrap().port, "COM5");
    }
}
