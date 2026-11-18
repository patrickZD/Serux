//! Line parameters of a serial port (F-SER-02, F-SER-03, T25).
//!
//! Plain types the UI and the files can use, checked on construction, and then
//! turned into the `serialport` types in one place. DTR and RTS are explicit:
//! each has a level to apply on open, and a default that leaves DTR low so that
//! opening a port never resets a board wired to it.

use std::fmt;

/// Lowest and highest custom baud rate accepted. Below 50 no real device works;
/// above 4 Mbaud no common USB adapter does, and a typo like an extra digit is
/// far more likely than a real 40 Mbaud line.
pub const BAUD_MIN: u32 = 50;
pub const BAUD_MAX: u32 = 4_000_000;

/// Speeds offered as one click in the dialog.
pub const COMMON_BAUDS: [u32; 6] = [9_600, 19_200, 38_400, 57_600, 115_200, 921_600];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataBits {
    Five,
    Six,
    Seven,
    Eight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parity {
    None,
    Even,
    Odd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopBits {
    One,
    Two,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowControl {
    None,
    /// Hardware flow control with the RTS and CTS lines.
    RtsCts,
    /// Software flow control with the XON and XOFF characters.
    XonXoff,
}

/// The level of a control line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Low,
    High,
}

/// Why a value was refused. The message names the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamsError {
    BaudOutOfRange {
        got: u32,
    },
    /// Hardware flow control owns the RTS line, so it cannot also be set by hand.
    RtsFixedByFlowControl,
}

impl fmt::Display for ParamsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParamsError::BaudOutOfRange { got } => {
                write!(f, "baud rate {got} is outside {BAUD_MIN} to {BAUD_MAX}")
            }
            ParamsError::RtsFixedByFlowControl => {
                write!(
                    f,
                    "RTS is controlled by RTS/CTS flow control and cannot be set by hand"
                )
            }
        }
    }
}

impl std::error::Error for ParamsError {}

/// Everything about the line, as the dialog collects it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineParams {
    pub baud_rate: u32,
    pub data_bits: DataBits,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub flow_control: FlowControl,
    /// Level to apply to DTR right after the port opens.
    pub dtr_on_open: Level,
    /// Level to apply to RTS right after the port opens.
    pub rts_on_open: Level,
}

impl Default for LineParams {
    /// 115200 8N1, no flow control, DTR and RTS low.
    fn default() -> Self {
        Self {
            baud_rate: 115_200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: FlowControl::None,
            dtr_on_open: Level::Low,
            rts_on_open: Level::Low,
        }
    }
}

impl LineParams {
    /// Check the combination. Run before opening, so a mistake is reported in
    /// the dialog and not as a driver error afterwards.
    pub fn validate(&self) -> Result<(), ParamsError> {
        if !(BAUD_MIN..=BAUD_MAX).contains(&self.baud_rate) {
            return Err(ParamsError::BaudOutOfRange {
                got: self.baud_rate,
            });
        }
        // With RTS/CTS the driver drives RTS itself. Asking for High as well
        // would be ignored or fight the driver, so it is refused up front.
        if self.flow_control == FlowControl::RtsCts && self.rts_on_open == Level::High {
            return Err(ParamsError::RtsFixedByFlowControl);
        }
        Ok(())
    }

    /// A short summary such as `115200 8N1`.
    pub fn summary(&self) -> String {
        let bits = match self.data_bits {
            DataBits::Five => '5',
            DataBits::Six => '6',
            DataBits::Seven => '7',
            DataBits::Eight => '8',
        };
        let parity = match self.parity {
            Parity::None => 'N',
            Parity::Even => 'E',
            Parity::Odd => 'O',
        };
        let stop = match self.stop_bits {
            StopBits::One => '1',
            StopBits::Two => '2',
        };
        let flow = match self.flow_control {
            FlowControl::None => "",
            FlowControl::RtsCts => " RTS/CTS",
            FlowControl::XonXoff => " XON/XOFF",
        };
        format!("{} {bits}{parity}{stop}{flow}", self.baud_rate)
    }
}

impl LineParams {
    /// False when RTS/CTS flow control owns the RTS line. The driver then sets
    /// it, and writing it by hand would fight the driver.
    pub fn applies_rts_by_hand(&self) -> bool {
        self.flow_control != FlowControl::RtsCts
    }

    /// The levels the dialog shows after the port is open. `serialport` cannot
    /// read an output line back, so these are the levels that were applied, not
    /// a measurement. Under RTS/CTS the RTS level is the driver's and reads Low.
    pub fn levels_after_open(&self) -> LineLevels {
        let rts = if self.applies_rts_by_hand() {
            self.rts_on_open
        } else {
            Level::Low
        };
        LineLevels {
            dtr: self.dtr_on_open,
            rts,
        }
    }
}

impl From<DataBits> for serialport::DataBits {
    fn from(v: DataBits) -> Self {
        match v {
            DataBits::Five => Self::Five,
            DataBits::Six => Self::Six,
            DataBits::Seven => Self::Seven,
            DataBits::Eight => Self::Eight,
        }
    }
}

impl From<Parity> for serialport::Parity {
    fn from(v: Parity) -> Self {
        match v {
            Parity::None => Self::None,
            Parity::Even => Self::Even,
            Parity::Odd => Self::Odd,
        }
    }
}

impl From<StopBits> for serialport::StopBits {
    fn from(v: StopBits) -> Self {
        match v {
            StopBits::One => Self::One,
            StopBits::Two => Self::Two,
        }
    }
}

impl From<FlowControl> for serialport::FlowControl {
    fn from(v: FlowControl) -> Self {
        match v {
            FlowControl::None => Self::None,
            FlowControl::RtsCts => Self::Hardware,
            FlowControl::XonXoff => Self::Software,
        }
    }
}

/// The levels of the control lines that the dialog shows. See
/// `LineParams::levels_after_open` for where they come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineLevels {
    pub dtr: Level,
    pub rts: Level,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_baud(baud_rate: u32) -> LineParams {
        LineParams {
            baud_rate,
            ..LineParams::default()
        }
    }

    #[test]
    fn the_default_is_115200_8n1_with_both_control_lines_low() {
        let p = LineParams::default();

        assert_eq!(p.baud_rate, 115_200);
        assert_eq!(
            (p.data_bits, p.parity, p.stop_bits),
            (DataBits::Eight, Parity::None, StopBits::One)
        );
        assert_eq!(p.flow_control, FlowControl::None);
        assert_eq!((p.dtr_on_open, p.rts_on_open), (Level::Low, Level::Low));
        assert_eq!(p.validate(), Ok(()));
    }

    #[test]
    fn dtr_is_low_by_default_because_raising_it_can_reset_a_board() {
        // F-SER-03: opening a port must not reboot the target on its own.
        assert_eq!(LineParams::default().dtr_on_open, Level::Low);
    }

    #[test]
    fn every_common_speed_is_accepted() {
        for baud in COMMON_BAUDS {
            assert_eq!(with_baud(baud).validate(), Ok(()), "{baud}");
        }
    }

    #[test]
    fn custom_speeds_inside_the_range_are_accepted_including_both_ends() {
        for baud in [BAUD_MIN, 74_880, 250_000, 1_500_000, 3_000_000, BAUD_MAX] {
            assert_eq!(with_baud(baud).validate(), Ok(()), "{baud}");
        }
    }

    #[test]
    fn speeds_outside_the_range_are_refused_with_the_value() {
        for baud in [0, 1, BAUD_MIN - 1, BAUD_MAX + 1, 40_000_000, u32::MAX] {
            assert_eq!(
                with_baud(baud).validate(),
                Err(ParamsError::BaudOutOfRange { got: baud }),
                "{baud}"
            );
        }
    }

    #[test]
    fn the_refusal_names_the_field_and_the_limits() {
        let text = ParamsError::BaudOutOfRange { got: 7 }.to_string();

        assert!(text.contains("baud") && text.contains('7'), "{text}");
        assert!(text.contains(&BAUD_MIN.to_string()) && text.contains(&BAUD_MAX.to_string()));
    }

    #[test]
    fn rts_cannot_be_forced_high_while_hardware_flow_control_owns_it() {
        let p = LineParams {
            flow_control: FlowControl::RtsCts,
            rts_on_open: Level::High,
            ..LineParams::default()
        };

        assert_eq!(p.validate(), Err(ParamsError::RtsFixedByFlowControl));
    }

    #[test]
    fn rts_low_with_hardware_flow_control_is_the_untouched_default_and_allowed() {
        let p = LineParams {
            flow_control: FlowControl::RtsCts,
            ..LineParams::default()
        };

        assert_eq!(p.validate(), Ok(()));
    }

    #[test]
    fn rts_may_be_high_with_no_flow_control_or_with_xon_xoff() {
        for flow in [FlowControl::None, FlowControl::XonXoff] {
            let p = LineParams {
                flow_control: flow,
                rts_on_open: Level::High,
                ..LineParams::default()
            };

            assert_eq!(p.validate(), Ok(()), "{flow:?}");
        }
    }

    #[test]
    fn dtr_high_is_always_allowed_because_the_user_chose_it() {
        for flow in [FlowControl::None, FlowControl::RtsCts, FlowControl::XonXoff] {
            let p = LineParams {
                flow_control: flow,
                dtr_on_open: Level::High,
                ..LineParams::default()
            };

            assert_eq!(p.validate(), Ok(()), "{flow:?}");
        }
    }

    #[test]
    fn the_summary_reads_like_a_terminal_program_would_show_it() {
        assert_eq!(LineParams::default().summary(), "115200 8N1");
        let p = LineParams {
            baud_rate: 9_600,
            data_bits: DataBits::Seven,
            parity: Parity::Even,
            stop_bits: StopBits::Two,
            ..LineParams::default()
        };
        assert_eq!(p.summary(), "9600 7E2");
        assert_eq!(
            LineParams {
                parity: Parity::Odd,
                data_bits: DataBits::Five,
                ..LineParams::default()
            }
            .summary(),
            "115200 5O1"
        );
    }

    #[test]
    fn the_summary_mentions_flow_control_only_when_there_is_some() {
        let rts = LineParams {
            flow_control: FlowControl::RtsCts,
            ..LineParams::default()
        };
        let xon = LineParams {
            flow_control: FlowControl::XonXoff,
            ..LineParams::default()
        };

        assert_eq!(rts.summary(), "115200 8N1 RTS/CTS");
        assert_eq!(xon.summary(), "115200 8N1 XON/XOFF");
    }

    #[test]
    fn each_value_maps_to_the_matching_serialport_value() {
        assert_eq!(
            serialport::DataBits::from(DataBits::Five),
            serialport::DataBits::Five
        );
        assert_eq!(
            serialport::DataBits::from(DataBits::Eight),
            serialport::DataBits::Eight
        );
        assert_eq!(
            serialport::Parity::from(Parity::None),
            serialport::Parity::None
        );
        assert_eq!(
            serialport::Parity::from(Parity::Even),
            serialport::Parity::Even
        );
        assert_eq!(
            serialport::Parity::from(Parity::Odd),
            serialport::Parity::Odd
        );
        assert_eq!(
            serialport::StopBits::from(StopBits::One),
            serialport::StopBits::One
        );
        assert_eq!(
            serialport::StopBits::from(StopBits::Two),
            serialport::StopBits::Two
        );
        assert_eq!(
            serialport::FlowControl::from(FlowControl::None),
            serialport::FlowControl::None
        );
        assert_eq!(
            serialport::FlowControl::from(FlowControl::RtsCts),
            serialport::FlowControl::Hardware
        );
        assert_eq!(
            serialport::FlowControl::from(FlowControl::XonXoff),
            serialport::FlowControl::Software
        );
    }

    #[test]
    fn rts_is_applied_by_hand_only_when_flow_control_does_not_own_it() {
        let hand = LineParams {
            rts_on_open: Level::High,
            ..LineParams::default()
        };
        let owned = LineParams {
            flow_control: FlowControl::RtsCts,
            ..LineParams::default()
        };

        assert!(hand.applies_rts_by_hand());
        assert!(!owned.applies_rts_by_hand());
    }

    #[test]
    fn the_levels_after_open_are_what_was_applied() {
        let p = LineParams {
            dtr_on_open: Level::High,
            ..LineParams::default()
        };

        assert_eq!(
            p.levels_after_open(),
            LineLevels {
                dtr: Level::High,
                rts: Level::Low
            }
        );
    }

    #[test]
    fn under_hardware_flow_control_the_rts_level_shown_is_low() {
        let p = LineParams {
            flow_control: FlowControl::RtsCts,
            ..LineParams::default()
        };

        assert_eq!(p.levels_after_open().rts, Level::Low);
    }
}
