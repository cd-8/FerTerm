//! A serial port as a profile has it: how it is opened, and how what is
//! typed and what arrives are treated on the way.
//!
//! The settings of the port are those of the `serial` module, which are used
//! here as plain values: nothing in this file opens a port. What Tabby has
//! for each serial profile besides the settings of the line is here too:
//!
//! - what Enter and a paste send as a new line, which a device may want
//!   other than the `CR` that a terminal sends;
//! - what is done with the new lines of what arrives, for a device that ends
//!   its lines with a lone `LF` or a lone `CR`;
//! - whether what is typed is shown at once, as a device that does not echo
//!   it back needs;
//! - whether what arrives is shown as a hexadecimal dump, for a device that
//!   sends bytes and not text.
//!
//! What `app` makes of the last four is its own: the conversions are in
//! `app::pane`, which applies them on the right sides of the port.

use crate::serial::{FlowControl, ReceivedNewline, Settings, TypedNewline};

/// A serial port, and how a pane treats what goes through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Serial {
    /// The port, the speed, the frame and the flow control.
    pub settings: Settings,
    /// What every new line that is typed or pasted is sent as. `None` sends
    /// what the terminal makes of the key and of the text, as it is.
    pub input_newline: Option<TypedNewline>,
    /// What is done to the new lines of what arrives.
    pub output_newline: ReceivedNewline,
    /// Whether what is typed is also shown in the pane, as the device does
    /// not send it back.
    pub local_echo: bool,
    /// Whether what arrives is shown as a hexadecimal dump and not as text.
    pub hex_output: bool,
}

impl Serial {
    /// The port `port` as most devices have it: 115200 baud, `8N1`, no flow
    /// control, and nothing done to the new lines or to what is shown.
    pub fn on(port: impl Into<String>) -> Serial {
        Serial {
            settings: Settings::new(port),
            input_newline: None,
            output_newline: ReceivedNewline::default(),
            local_echo: false,
            hex_output: false,
        }
    }

    /// The port as a person calls it: `COM3`.
    pub fn target(&self) -> &str {
        &self.settings.port
    }

    /// How the line is set, in a few words: `COM3 115200 8N1`, with the flow
    /// control after it where there is some.
    pub fn line(&self) -> String {
        let settings = &self.settings;
        let mut line = format!(
            "{} {} {}",
            settings.port,
            settings.baud,
            settings.frame()
        );
        if settings.flow_control != FlowControl::None {
            line.push(' ');
            line.push_str(&settings.flow_control.to_string());
        }
        line
    }

    /// Whether the port can be asked to be opened, and if it cannot, why
    /// not, for a person to read.
    ///
    /// # Errors
    ///
    /// Returns what is wrong: no port is named, or the settings cannot go
    /// together (see [`Settings::validate`]).
    pub fn check(&self) -> Result<(), String> {
        if self.settings.port.trim().is_empty() {
            return Err("the port is empty".to_owned());
        }
        self.settings.validate().map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial::{DataBits, Parity, StopBits};

    #[test]
    fn a_port_is_opened_as_most_devices_have_it_and_nothing_is_done_to_what_goes_through() {
        let serial = Serial::on("COM3");
        assert_eq!(serial.settings, Settings::new("COM3"));
        assert_eq!(serial.target(), "COM3");
        assert_eq!(serial.input_newline, None);
        assert_eq!(serial.output_newline, ReceivedNewline::Keep);
        assert!(!serial.local_echo && !serial.hex_output);
        assert_eq!(serial.check(), Ok(()));
    }

    #[test]
    fn the_line_is_told_in_a_few_words() {
        assert_eq!(Serial::on("COM3").line(), "COM3 115200 8N1");
        let odd = Serial {
            settings: Settings {
                baud: 9600,
                data_bits: DataBits::Seven,
                parity: Parity::Even,
                stop_bits: StopBits::Two,
                flow_control: FlowControl::RtsCts,
                ..Settings::new("COM12")
            },
            ..Serial::on("COM12")
        };
        assert_eq!(odd.line(), "COM12 9600 7E2 rtscts");
    }

    #[test]
    fn a_port_that_is_not_named_or_whose_settings_do_not_go_together_is_refused() {
        assert!(Serial::on("").check().unwrap_err().contains("port"));
        assert!(Serial::on("  ").check().is_err());
        let zero = Serial {
            settings: Settings {
                baud: 0,
                ..Settings::new("COM3")
            },
            ..Serial::on("COM3")
        };
        assert!(zero.check().unwrap_err().contains("baud"));
        let squeezed = Serial {
            settings: Settings {
                data_bits: DataBits::Eight,
                stop_bits: StopBits::OneAndAHalf,
                ..Settings::new("COM3")
            },
            ..Serial::on("COM3")
        };
        assert!(squeezed.check().unwrap_err().contains("stop bits"));
    }
}
