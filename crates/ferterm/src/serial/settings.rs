//! What a serial port is opened with, and how each setting is written in text.
//!
//! Every setting has a name for each of its values, which the config file will
//! use: [`FromStr`] reads it, ignoring case and the spaces around it, and
//! [`fmt::Display`] writes it back the way the config file spells it, so that
//! parsing what was written gives the setting again. Nothing here touches a
//! port.

use std::fmt;
use std::str::FromStr;

/// The speed a port is opened at unless the user says another.
pub const DEFAULT_BAUD: u32 = 115_200;

/// The speeds that are worth offering in a list: those that devices commonly
/// use. Any other speed the hardware supports can be asked for as well.
pub const COMMON_BAUD_RATES: [u32; 12] = [
    300, 1200, 2400, 4800, 9600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
];

/// A setting that is not valid: a text that is none of a setting's values, or
/// values that cannot be used together. Holds what to tell the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidSetting(pub String);

impl fmt::Display for InvalidSetting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InvalidSetting {}

/// Everything a serial port is opened with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The port's name, as Windows has it: `COM3`. Names above `COM9` need no
    /// special care from the caller.
    pub port: String,
    /// The speed, in bits per second.
    pub baud: u32,
    pub data_bits: DataBits,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub flow_control: FlowControl,
}

impl Settings {
    /// The settings for `port` that most devices use: [`DEFAULT_BAUD`], eight
    /// data bits, no parity, one stop bit (`8N1`) and no flow control.
    pub fn new(port: impl Into<String>) -> Self {
        Settings {
            port: port.into(),
            baud: DEFAULT_BAUD,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: FlowControl::None,
        }
    }

    /// These settings with the data bits, parity and stop bits of `frame`.
    pub fn with_frame(mut self, frame: Frame) -> Self {
        self.data_bits = frame.data_bits;
        self.parity = frame.parity;
        self.stop_bits = frame.stop_bits;
        self
    }

    /// The data bits, parity and stop bits, which are what `8N1` is short for.
    pub fn frame(&self) -> Frame {
        Frame {
            data_bits: self.data_bits,
            parity: self.parity,
            stop_bits: self.stop_bits,
        }
    }

    /// Checks that the settings can be used together, which is more than each
    /// of them being valid. The hardware has no 1.5 stop bits with more than
    /// five data bits and no two with five: a character of five bits ends with
    /// 1 or 1.5, one of more bits with 1 or 2.
    pub fn validate(&self) -> Result<(), InvalidSetting> {
        if self.baud == 0 {
            return Err(InvalidSetting("the baud rate cannot be zero".into()));
        }
        match (self.data_bits, self.stop_bits) {
            (DataBits::Five, StopBits::Two) => Err(InvalidSetting(
                "two stop bits need six to eight data bits; with five, use 1 or 1.5".into(),
            )),
            (DataBits::Five, _) | (_, StopBits::One | StopBits::Two) => Ok(()),
            (_, StopBits::OneAndAHalf) => Err(InvalidSetting(
                "one and a half stop bits need five data bits".into(),
            )),
        }
    }
}

/// Parses a speed: a whole number of bits per second, more than zero.
pub fn parse_baud(text: &str) -> Result<u32, InvalidSetting> {
    match text.trim().parse::<u32>() {
        Ok(baud @ 1..) => Ok(baud),
        _ => Err(InvalidSetting(format!(
            "`{}` is not a baud rate: use a whole number, such as 9600",
            text.trim()
        ))),
    }
}

/// How many bits make up a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataBits {
    Five,
    Six,
    Seven,
    Eight,
}

impl DataBits {
    /// The number of bits.
    pub fn count(self) -> u8 {
        match self {
            DataBits::Five => 5,
            DataBits::Six => 6,
            DataBits::Seven => 7,
            DataBits::Eight => 8,
        }
    }
}

impl FromStr for DataBits {
    type Err = InvalidSetting;

    /// Reads `5`, `6`, `7` or `8`.
    fn from_str(text: &str) -> Result<Self, InvalidSetting> {
        match text.trim() {
            "5" => Ok(DataBits::Five),
            "6" => Ok(DataBits::Six),
            "7" => Ok(DataBits::Seven),
            "8" => Ok(DataBits::Eight),
            other => Err(InvalidSetting(format!(
                "`{other}` is not a number of data bits: use 5, 6, 7 or 8"
            ))),
        }
    }
}

impl fmt::Display for DataBits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.count())
    }
}

/// What the extra bit after each character checks, if there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    /// No parity bit.
    None,
    /// The bit makes the number of ones odd.
    Odd,
    /// The bit makes the number of ones even.
    Even,
    /// The bit is always one.
    Mark,
    /// The bit is always zero.
    Space,
}

impl Parity {
    /// The letter that `8N1` has for it.
    fn letter(self) -> char {
        match self {
            Parity::None => 'N',
            Parity::Odd => 'O',
            Parity::Even => 'E',
            Parity::Mark => 'M',
            Parity::Space => 'S',
        }
    }
}

impl FromStr for Parity {
    type Err = InvalidSetting;

    /// Reads `none`, `odd`, `even`, `mark` or `space`, or the first letter of
    /// one of them.
    fn from_str(text: &str) -> Result<Self, InvalidSetting> {
        match text.trim().to_ascii_lowercase().as_str() {
            "none" | "n" => Ok(Parity::None),
            "odd" | "o" => Ok(Parity::Odd),
            "even" | "e" => Ok(Parity::Even),
            "mark" | "m" => Ok(Parity::Mark),
            "space" | "s" => Ok(Parity::Space),
            _ => Err(InvalidSetting(format!(
                "`{}` is not a parity: use none, odd, even, mark or space",
                text.trim()
            ))),
        }
    }
}

impl fmt::Display for Parity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Parity::None => "none",
            Parity::Odd => "odd",
            Parity::Even => "even",
            Parity::Mark => "mark",
            Parity::Space => "space",
        })
    }
}

/// How long the bit that ends each character is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopBits {
    One,
    OneAndAHalf,
    Two,
}

impl FromStr for StopBits {
    type Err = InvalidSetting;

    /// Reads `1`, `1.5` or `2`.
    fn from_str(text: &str) -> Result<Self, InvalidSetting> {
        match text.trim() {
            "1" => Ok(StopBits::One),
            "1.5" => Ok(StopBits::OneAndAHalf),
            "2" => Ok(StopBits::Two),
            other => Err(InvalidSetting(format!(
                "`{other}` is not a number of stop bits: use 1, 1.5 or 2"
            ))),
        }
    }
}

impl fmt::Display for StopBits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            StopBits::One => "1",
            StopBits::OneAndAHalf => "1.5",
            StopBits::Two => "2",
        })
    }
}

/// How the two ends keep from sending faster than the other can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowControl {
    /// Each end sends whenever it likes.
    None,
    /// Software flow control: the receiver sends the byte XOFF (Ctrl+S) to say
    /// stop and XON (Ctrl+Q) to say go on. It takes those two bytes out of what
    /// can be sent.
    XonXoff,
    /// Hardware flow control: the receiver says stop and go on the RTS and CTS
    /// lines.
    RtsCts,
}

impl FromStr for FlowControl {
    type Err = InvalidSetting;

    /// Reads `none`, `xonxoff` or `rtscts`; also `xon/xoff`, `software`,
    /// `rts/cts` and `hardware`.
    fn from_str(text: &str) -> Result<Self, InvalidSetting> {
        let name: String = text
            .chars()
            .filter(|c| !matches!(c, '/' | '-' | '_' | '+' | ' '))
            .collect::<String>()
            .to_ascii_lowercase();
        match name.as_str() {
            "none" | "off" => Ok(FlowControl::None),
            "xonxoff" | "software" => Ok(FlowControl::XonXoff),
            "rtscts" | "hardware" => Ok(FlowControl::RtsCts),
            _ => Err(InvalidSetting(format!(
                "`{}` is not a flow control: use none, xonxoff or rtscts",
                text.trim()
            ))),
        }
    }
}

impl fmt::Display for FlowControl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FlowControl::None => "none",
            FlowControl::XonXoff => "xonxoff",
            FlowControl::RtsCts => "rtscts",
        })
    }
}

/// The data bits, parity and stop bits together, which is how they are usually
/// written: `8N1` is eight data bits, no parity and one stop bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub data_bits: DataBits,
    pub parity: Parity,
    pub stop_bits: StopBits,
}

impl FromStr for Frame {
    type Err = InvalidSetting;

    /// Reads the data bits as a digit, the parity as one of the letters
    /// `N`, `O`, `E`, `M` and `S` (in either case), and the stop bits: `8N1`,
    /// `7e2`, `5N1.5`.
    fn from_str(text: &str) -> Result<Self, InvalidSetting> {
        let invalid = || {
            InvalidSetting(format!(
                "`{}` is not a frame: write the data bits, the parity and the stop bits, as in 8N1",
                text.trim()
            ))
        };
        let text = text.trim();
        let mut chars = text.chars();
        let (Some(data), Some(parity)) = (chars.next(), chars.next()) else {
            return Err(invalid());
        };
        let data_bits = data.to_string().parse().map_err(|_| invalid())?;
        let parity = parity.to_string().parse().map_err(|_| invalid())?;
        let stop_bits = chars.as_str().parse().map_err(|_| invalid())?;
        Ok(Frame {
            data_bits,
            parity,
            stop_bits,
        })
    }
}

impl fmt::Display for Frame {
    /// Writes the frame as `8N1`. Parsing the result gives the frame back.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}{}",
            self.data_bits,
            self.parity.letter(),
            self.stop_bits
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA_BITS: [DataBits; 4] = [
        DataBits::Five,
        DataBits::Six,
        DataBits::Seven,
        DataBits::Eight,
    ];
    const PARITIES: [Parity; 5] = [
        Parity::None,
        Parity::Odd,
        Parity::Even,
        Parity::Mark,
        Parity::Space,
    ];
    const STOP_BITS: [StopBits; 3] = [StopBits::One, StopBits::OneAndAHalf, StopBits::Two];
    const FLOW_CONTROLS: [FlowControl; 3] =
        [FlowControl::None, FlowControl::XonXoff, FlowControl::RtsCts];

    #[test]
    fn the_default_settings_are_the_usual_ones() {
        let settings = Settings::new("COM3");
        assert_eq!(settings.port, "COM3");
        assert_eq!(settings.baud, 115_200);
        assert_eq!(settings.frame().to_string(), "8N1");
        assert_eq!(settings.flow_control, FlowControl::None);
        assert_eq!(settings.validate(), Ok(()));
    }

    #[test]
    fn a_baud_rate_is_a_whole_number_above_zero() {
        assert_eq!(parse_baud("9600"), Ok(9600));
        assert_eq!(parse_baud(" 115200 "), Ok(115_200));
        assert_eq!(parse_baud("3000000"), Ok(3_000_000));
        for text in ["", "0", "-9600", "9600.5", "fast", "9 600", "4294967296"] {
            assert!(parse_baud(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn the_common_baud_rates_are_valid_and_in_order() {
        assert!(COMMON_BAUD_RATES.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(COMMON_BAUD_RATES.contains(&DEFAULT_BAUD));
    }

    #[test]
    fn data_bits_are_five_to_eight() {
        for (text, bits) in [("5", 5), ("6", 6), ("7", 7), (" 8 ", 8)] {
            assert_eq!(text.parse::<DataBits>().unwrap().count(), bits);
        }
        for text in ["", "4", "9", "08", "eight", "8.0"] {
            assert!(text.parse::<DataBits>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn parities_are_read_by_name_and_by_letter_in_any_case() {
        for (text, parity) in [
            ("none", Parity::None),
            ("None", Parity::None),
            ("n", Parity::None),
            ("ODD", Parity::Odd),
            ("o", Parity::Odd),
            ("even", Parity::Even),
            ("E", Parity::Even),
            ("mark", Parity::Mark),
            ("M", Parity::Mark),
            (" space ", Parity::Space),
            ("s", Parity::Space),
        ] {
            assert_eq!(text.parse::<Parity>(), Ok(parity), "{text:?}");
        }
        for text in ["", "no", "x", "evenly", "1"] {
            assert!(text.parse::<Parity>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn stop_bits_are_one_one_and_a_half_or_two() {
        assert_eq!("1".parse(), Ok(StopBits::One));
        assert_eq!("1.5".parse(), Ok(StopBits::OneAndAHalf));
        assert_eq!(" 2 ".parse(), Ok(StopBits::Two));
        for text in ["", "0", "3", "1,5", "1.50", "one"] {
            assert!(text.parse::<StopBits>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn flow_controls_are_read_by_their_names_and_spellings_of_them() {
        for (text, flow) in [
            ("none", FlowControl::None),
            ("off", FlowControl::None),
            ("xonxoff", FlowControl::XonXoff),
            ("XON/XOFF", FlowControl::XonXoff),
            ("xon-xoff", FlowControl::XonXoff),
            ("software", FlowControl::XonXoff),
            ("rtscts", FlowControl::RtsCts),
            ("RTS/CTS", FlowControl::RtsCts),
            (" rts_cts ", FlowControl::RtsCts),
            ("hardware", FlowControl::RtsCts),
        ] {
            assert_eq!(text.parse::<FlowControl>(), Ok(flow), "{text:?}");
        }
        for text in ["", "xon", "dtrdsr", "rts"] {
            assert!(text.parse::<FlowControl>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn every_setting_reads_back_what_it_wrote() {
        for bits in DATA_BITS {
            assert_eq!(bits.to_string().parse(), Ok(bits));
        }
        for parity in PARITIES {
            assert_eq!(parity.to_string().parse(), Ok(parity));
        }
        for stop in STOP_BITS {
            assert_eq!(stop.to_string().parse(), Ok(stop));
        }
        for flow in FLOW_CONTROLS {
            assert_eq!(flow.to_string().parse(), Ok(flow));
        }
    }

    #[test]
    fn a_frame_is_read_from_its_short_form() {
        for (text, data_bits, parity, stop_bits) in [
            ("8N1", DataBits::Eight, Parity::None, StopBits::One),
            ("8n1", DataBits::Eight, Parity::None, StopBits::One),
            (" 7E2 ", DataBits::Seven, Parity::Even, StopBits::Two),
            ("7o1", DataBits::Seven, Parity::Odd, StopBits::One),
            ("8M1", DataBits::Eight, Parity::Mark, StopBits::One),
            ("6s2", DataBits::Six, Parity::Space, StopBits::Two),
            ("5N1.5", DataBits::Five, Parity::None, StopBits::OneAndAHalf),
        ] {
            let frame = Frame {
                data_bits,
                parity,
                stop_bits,
            };
            assert_eq!(text.parse(), Ok(frame), "{text:?}");
        }
        for text in [
            "",
            "8",
            "8N",
            "N81",
            "8X1",
            "9N1",
            "8N3",
            "8N1.",
            "8 N 1",
            "8N1 extra",
        ] {
            assert!(text.parse::<Frame>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_frame_reads_back_what_it_wrote() {
        for data_bits in DATA_BITS {
            for parity in PARITIES {
                for stop_bits in STOP_BITS {
                    let frame = Frame {
                        data_bits,
                        parity,
                        stop_bits,
                    };
                    assert_eq!(frame.to_string().parse(), Ok(frame));
                }
            }
        }
    }

    #[test]
    fn a_frame_is_set_in_and_read_from_the_settings() {
        let settings = Settings::new("COM1").with_frame("7E2".parse().unwrap());
        assert_eq!(settings.data_bits, DataBits::Seven);
        assert_eq!(settings.parity, Parity::Even);
        assert_eq!(settings.stop_bits, StopBits::Two);
        assert_eq!(settings.frame().to_string(), "7E2");
    }

    #[test]
    fn stop_bits_that_the_hardware_has_not_are_invalid() {
        for data_bits in DATA_BITS {
            for stop_bits in STOP_BITS {
                let settings = Settings {
                    data_bits,
                    stop_bits,
                    ..Settings::new("COM1")
                };
                let wanted = match (data_bits, stop_bits) {
                    (_, StopBits::One) => true,
                    (DataBits::Five, StopBits::OneAndAHalf) => true,
                    (DataBits::Five, StopBits::Two) => false,
                    (_, StopBits::OneAndAHalf) => false,
                    (_, StopBits::Two) => true,
                };
                assert_eq!(settings.validate().is_ok(), wanted, "{}", settings.frame());
            }
        }
    }

    #[test]
    fn a_baud_rate_of_zero_is_invalid() {
        let settings = Settings {
            baud: 0,
            ..Settings::new("COM1")
        };
        assert!(settings.validate().is_err());
    }

    #[test]
    fn the_message_for_a_bad_setting_names_the_text_and_what_to_use() {
        let message = "sometimes".parse::<Parity>().unwrap_err().to_string();
        assert!(
            message.contains("sometimes") && message.contains("odd"),
            "{message}"
        );
    }
}
