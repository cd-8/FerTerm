//! The colour schemes that come with the program: data, and nothing else.
//!
//! A scheme is a name and the colours of a terminal: its text, what lies
//! behind it, its cursor, what is selected, and the sixteen colours that
//! programs ask for by number. [`ALL`] lists them with Tabby's own, the
//! program's default, first, and [`find`] looks one up by the name that
//! the config file gives it.
//!
//! The colours of the window around the terminal are worked out from those
//! of the scheme, in `chrome`, for every scheme that is published for other
//! terminals: they have none for a window. A scheme that has some of its own
//! gives them all, in [`Scheme::window`]. A scheme may also paint a sky
//! behind its text, in [`Scheme::sun`].
//!
//! # Where the colours come from
//!
//! Every colour of a published scheme here is the published one, copied and
//! not made up:
//!
//! - Tabby's two are those of `tabby-terminal/src/colorSchemes.ts` in
//!   <https://github.com/Eugeny/tabby>, as of its commit `4f0654d`.
//! - The others are the definitions of Windows Terminal's schemes: those it
//!   comes with, from `src/cascadia/TerminalSettingsModel/defaults.json` of
//!   <https://github.com/microsoft/terminal> (commit `5f3c142`), or else
//!   those of the `windowsterminal` folder of
//!   <https://github.com/mbadolato/iTerm2-Color-Schemes> (commit
//!   `fc1d21a`), which has the well-known schemes of editors and terminals
//!   in that format. Each says which of the two it is from.
//!
//! Solar is not published for terminals. It is the look of the same name
//! of the author's project tracker (`frontend/src/index.css` of
//! `proj-management/tracker-next`, with its diagram colours in
//! `MermaidDiagram.tsx`), which has a page and its panels but no sixteen
//! colours. Its entry says which colour is which of the look's, and which
//! are made to go with them where the look has none. Its sun is that of
//! the look's sky, whose colours are all the look's own.
//!
//! A scheme has no more than Windows Terminal's definition has, so the
//! selection is the one thing some of them do without. Where the file says
//! nothing, Tabby's terminal shows `#888888` at an alpha of `0x88`; see
//! `chrome::selection_tint`.

use super::chrome::{self, Chrome};
use super::settings::Rgb;

/// A set of colours for a terminal, under a name.
///
/// Two schemes are equal when every colour of them is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheme {
    /// What the scheme is called, in the config file and in the list that
    /// it is chosen from. No two have names that differ only in case.
    pub name: &'static str,
    /// Text that asks for no colour of its own.
    pub foreground: Rgb,
    /// What lies behind text that asks for no background of its own.
    pub background: Rgb,
    /// The cursor.
    pub cursor: Rgb,
    /// The colour that lies behind selected text, as the scheme publishes
    /// it, or `None` where it publishes none. [`Scheme::selection_tint`]
    /// is what the program does with it.
    pub selection: Option<Rgb>,
    /// The colours that programs ask for by number: black, red, green,
    /// yellow, blue, magenta, cyan and white, then the bright variant of
    /// each in the same order.
    pub ansi: [Rgb; 16],
    /// The colours of the window around the terminal, for a scheme that is
    /// made for a window as well, or `None` for one whose window is worked
    /// out from the colours above, as every published scheme's is.
    pub window: Option<Chrome>,
    /// The sun of a scheme that paints a sky behind its text, or `None` for
    /// one whose background is its colour and nothing else, as every
    /// published scheme's is.
    pub sun: Option<Sun>,
}

/// The sun of a scheme that paints a sky behind its text, as the sun looks
/// of the author's tracker do: a low sun in the bottom-right corner,
/// breaking through haze over a sky with a glow of its own, and grain over
/// all of it. The sky is the scheme's background, and these are the other
/// colours it is painted in, under the tracker's names for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sun {
    /// The sky's own glow, in the top-left corner, and the same deeper.
    pub tint: Rgb,
    pub tint_deep: Rgb,
    /// The sun, to its centre.
    pub light: Rgb,
    /// Pale rays and haze.
    pub light_soft: Rgb,
    /// The palest haze.
    pub light_pale: Rgb,
    /// The sun's outer ring.
    pub light_deep: Rgb,
    /// Where the sun's glow fades into the sky.
    pub light_ember: Rgb,
}

impl Scheme {
    /// The colours of the window that go with this scheme: its own, or what
    /// its terminal's colours make of them.
    pub fn chrome(&self) -> Chrome {
        self.window
            .unwrap_or_else(|| chrome::derive(self.foreground, self.background, &self.ansi))
    }

    /// Whether the scheme is a dark one, which is to say that its
    /// background is less bright than its text.
    pub fn is_dark(&self) -> bool {
        chrome::is_dark(self.foreground, self.background)
    }

    /// What selected text is tinted with in this scheme: the program's
    /// own colour for it, which the selection of the scheme comes to when
    /// the background is brought halfway to it, as `chrome::selection_tint`
    /// works out.
    pub fn selection_tint(&self) -> Rgb {
        chrome::selection_tint(self.selection, self.foreground, self.background)
    }
}

/// The scheme that is used where the config file names none, or names one
/// that there is not: Tabby's own.
pub static DEFAULT: &Scheme = &ALL[0];

/// The scheme with this name, in whichever case it is written, or `None`
/// where there is none.
pub fn find(name: &str) -> Option<&'static Scheme> {
    ALL.iter()
        .find(|scheme| scheme.name.eq_ignore_ascii_case(name))
}

/// A colour from its red, green and blue as one number, `0xRRGGBB`.
const fn rgb(hex: u32) -> Rgb {
    let [_, red, green, blue] = hex.to_be_bytes();
    [red, green, blue]
}

/// Sixteen colours from numbers as `rgb` takes them.
const fn rgbs(hexes: [u32; 16]) -> [Rgb; 16] {
    let mut colors = [[0; 3]; 16];
    let mut index = 0;
    while index < 16 {
        colors[index] = rgb(hexes[index]);
        index += 1;
    }
    colors
}

/// Every scheme there is, Tabby's own first, then Windows Terminal's
/// Campbell, which the program had before Tabby's, and then the others by
/// their names.
pub static ALL: &[Scheme] = &[
    // Tabby: `DefaultColorSchemes.defaultColorScheme`. It has no selection
    // colour.
    Scheme {
        name: "Tabby Default",
        foreground: rgb(0xCACACA),
        background: rgb(0x171717),
        cursor: rgb(0xBBBBBB),
        selection: None,
        ansi: rgbs([
            0x000000, 0xFF615A, 0xB1E969, 0xEBD99C, 0x5DA9F6, 0xE86AFF, 0x82FFF7, 0xDEDACF,
            0x313131, 0xF58C80, 0xDDF88F, 0xEEE5B2, 0xA5C7FF, 0xDDAAFF, 0xB7FFF9, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // Tabby: `DefaultColorSchemes.defaultLightColorScheme`. It has none
    // either.
    Scheme {
        name: "Tabby Default Light",
        foreground: rgb(0x4D4D4C),
        background: rgb(0xF8F9FA),
        cursor: rgb(0x4D4D4C),
        selection: None,
        ansi: rgbs([
            0x000000, 0xC82829, 0x718C00, 0xEAB700, 0x4271AE, 0x8959A8, 0x3E999F, 0xFFFFFF,
            0x000000, 0xC82829, 0x718C00, 0xEAB700, 0x4271AE, 0x8959A8, 0x3E999F, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // Windows Terminal. Its definition has no selection; this one is what
    // the program showed before it had schemes: its selection tint
    // `#2C54A4`, as the colour that it brings the background of the
    // scheme to.
    Scheme {
        name: "Campbell",
        foreground: rgb(0xCCCCCC),
        background: rgb(0x0C0C0C),
        cursor: rgb(0xFFFFFF),
        selection: Some(rgb(0x1C3058)),
        ansi: rgbs([
            0x0C0C0C, 0xC50F1F, 0x13A10E, 0xC19C00, 0x0037DA, 0x881798, 0x3A96DD, 0xCCCCCC,
            0x767676, 0xE74856, 0x16C60C, 0xF9F1A5, 0x3B78FF, 0xB4009E, 0x61D6D6, 0xF2F2F2,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Atom One Dark",
        foreground: rgb(0xABB2BF),
        background: rgb(0x21252B),
        cursor: rgb(0x528BFF),
        selection: Some(rgb(0x323844)),
        ansi: rgbs([
            0x21252B, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xABB2BF,
            0x767676, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xABB2BF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Atom One Light",
        foreground: rgb(0x383A42),
        background: rgb(0xFAFAFA),
        cursor: rgb(0x526FFF),
        selection: Some(rgb(0xD0DFFC)),
        ansi: rgbs([
            0x000000, 0xDE3E35, 0x3F953A, 0xD2B67C, 0x2F5AF3, 0x950095, 0x0184BC, 0xBBBBBB,
            0x000000, 0xDE3E35, 0x3F953A, 0xD2B67C, 0x2F5AF3, 0xA00095, 0x0184BC, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Ayu",
        foreground: rgb(0xBFBDB6),
        background: rgb(0x0B0E14),
        cursor: rgb(0xE6B450),
        selection: Some(rgb(0x409FFF)),
        ansi: rgbs([
            0x11151C, 0xEA6C73, 0x7FD962, 0xF9AF4F, 0x53BDFA, 0xCDA1FA, 0x90E1C6, 0xC7C7C7,
            0x686868, 0xF07178, 0xAAD94C, 0xFFB454, 0x59C2FF, 0xD2A6FF, 0x95E6CB, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Ayu Light",
        foreground: rgb(0x5C6166),
        background: rgb(0xF8F9FA),
        cursor: rgb(0xFFAA33),
        selection: Some(rgb(0x035BD6)),
        ansi: rgbs([
            0x000000, 0xEA6C6D, 0x6CBF43, 0xECA944, 0x3199E1, 0x9E75C7, 0x46BA94, 0xBABABA,
            0x686868, 0xF07171, 0x86B300, 0xF2AE49, 0x399EE6, 0xA37ACC, 0x4CBF99, 0xD1D1D1,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Ayu Mirage",
        foreground: rgb(0xCCCAC2),
        background: rgb(0x1F2430),
        cursor: rgb(0xFFCC66),
        selection: Some(rgb(0x409FFF)),
        ansi: rgbs([
            0x171B24, 0xED8274, 0x87D96C, 0xFACC6E, 0x6DCBFA, 0xDABAFA, 0x90E1C6, 0xC7C7C7,
            0x686868, 0xF28779, 0xD5FF80, 0xFFD173, 0x73D0FF, 0xDFBFFF, 0x95E6CB, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Catppuccin Latte",
        foreground: rgb(0x4C4F69),
        background: rgb(0xEFF1F5),
        cursor: rgb(0xDC8A78),
        selection: Some(rgb(0xDC8A78)),
        ansi: rgbs([
            0xBCC0CC, 0xD20F39, 0x40A02B, 0xDF8E1D, 0x1E66F5, 0xEA76CB, 0x179299, 0x5C5F77,
            0xACB0BE, 0xE7103F, 0x46B02F, 0xE49931, 0x3878F6, 0xEF95D7, 0x19A1A8, 0x6C6F85,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Catppuccin Mocha",
        foreground: rgb(0xCDD6F4),
        background: rgb(0x1E1E2E),
        cursor: rgb(0xF5E0DC),
        selection: Some(rgb(0xF5E0DC)),
        ansi: rgbs([
            0x45475A, 0xF38BA8, 0xA6E3A1, 0xF9E2AF, 0x89B4FA, 0xF5C2E7, 0x94E2D5, 0xBAC2DE,
            0x585B70, 0xF7AEC2, 0xC2ECBF, 0xFCD682, 0xAECCFC, 0xF398DA, 0xB1EAE1, 0xA6ADC8,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Cobalt2",
        foreground: rgb(0xFFFFFF),
        background: rgb(0x132738),
        cursor: rgb(0xF0CC09),
        selection: Some(rgb(0x18354F)),
        ansi: rgbs([
            0x000000, 0xFF0000, 0x38DE21, 0xFFE50A, 0x1460D2, 0xFF005D, 0x00BBBB, 0xBBBBBB,
            0x555555, 0xF40E17, 0x3BD01D, 0xEDC809, 0x5555FF, 0xFF55FF, 0x6AE3FA, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Dracula",
        foreground: rgb(0xF8F8F2),
        background: rgb(0x282A36),
        cursor: rgb(0xF8F8F2),
        selection: Some(rgb(0x44475A)),
        ansi: rgbs([
            0x21222C, 0xFF5555, 0x50FA7B, 0xF1FA8C, 0xBD93F9, 0xFF79C6, 0x8BE9FD, 0xF8F8F2,
            0x6272A4, 0xFF6E6E, 0x69FF94, 0xFFFFA5, 0xD6ACFF, 0xFF92DF, 0xA4FFFF, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Everforest Dark Hard",
        foreground: rgb(0xD3C6AA),
        background: rgb(0x1E2326),
        cursor: rgb(0xE69875),
        selection: Some(rgb(0x4C3743)),
        ansi: rgbs([
            0x7A8478, 0xE67E80, 0xA7C080, 0xDBBC7F, 0x7FBBB3, 0xD699B6, 0x83C092, 0xF2EFDF,
            0xA6B0A0, 0xF85552, 0x8DA101, 0xDFA000, 0x3A94C5, 0xDF69BA, 0x35A77C, 0xFFFBEF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "GitHub Dark Default",
        foreground: rgb(0xF0F6FC),
        background: rgb(0x0D1117),
        cursor: rgb(0x2F81F7),
        selection: Some(rgb(0xF0F6FC)),
        ansi: rgbs([
            0x2F3742, 0xFF7B72, 0x3FB950, 0xD29922, 0x58A6FF, 0xBE8FFF, 0x39C5CF, 0xF0F6FC,
            0x656C76, 0xFFA198, 0x56D364, 0xE3B341, 0x79C0FF, 0xD2A8FF, 0x56D4DD, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "GitHub Light Default",
        foreground: rgb(0x1F2328),
        background: rgb(0xFFFFFF),
        cursor: rgb(0x0969DA),
        selection: Some(rgb(0x1F2328)),
        ansi: rgbs([
            0x1F2328, 0xCF222E, 0x116329, 0x4D2D00, 0x0969DA, 0x8250DF, 0x1B7C83, 0x59636E,
            0x393F46, 0xA40E26, 0x1A7F37, 0x633C01, 0x218BFF, 0xA475F9, 0x3192AA, 0x818B98,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Gruvbox Dark",
        foreground: rgb(0xEBDBB2),
        background: rgb(0x282828),
        cursor: rgb(0xEBDBB2),
        selection: Some(rgb(0x665C54)),
        ansi: rgbs([
            0x282828, 0xCC241D, 0x98971A, 0xD79921, 0x458588, 0xB16286, 0x689D6A, 0xA89984,
            0x928374, 0xFB4934, 0xB8BB26, 0xFABD2F, 0x83A598, 0xD3869B, 0x8EC07C, 0xEBDBB2,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Gruvbox Light",
        foreground: rgb(0x3C3836),
        background: rgb(0xFBF1C7),
        cursor: rgb(0x3C3836),
        selection: Some(rgb(0x3C3836)),
        ansi: rgbs([
            0xFBF1C7, 0xCC241D, 0x98971A, 0xD79921, 0x458588, 0xB16286, 0x689D6A, 0x7C6F64,
            0x928374, 0x9D0006, 0x79740E, 0xB57614, 0x076678, 0x8F3F71, 0x427B58, 0x3C3836,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Kanagawa Wave",
        foreground: rgb(0xDCD7BA),
        background: rgb(0x1F1F28),
        cursor: rgb(0xDCD7BA),
        selection: Some(rgb(0xDCD7BA)),
        ansi: rgbs([
            0x090618, 0xC34043, 0x76946A, 0xC0A36E, 0x7E9CD8, 0x957FB8, 0x6A9589, 0xC8C093,
            0x727169, 0xE82424, 0x98BB6C, 0xE6C384, 0x7FB4CA, 0x938AA9, 0x7AA89F, 0xDCD7BA,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Light Owl",
        foreground: rgb(0x403F53),
        background: rgb(0xFBFBFB),
        cursor: rgb(0x403F53),
        selection: Some(rgb(0xE0E0E0)),
        ansi: rgbs([
            0x403F53, 0xDE3D3B, 0x08916A, 0xE0AF02, 0x288ED7, 0xD6438A, 0x2AA298, 0xBDBDBD,
            0x989FB1, 0xDE3D3B, 0x08916A, 0xDAAA01, 0x288ED7, 0xD6438A, 0x2AA298, 0xF0F0F0,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Material",
        foreground: rgb(0x232322),
        background: rgb(0xEAEAEA),
        cursor: rgb(0x16AFCA),
        selection: Some(rgb(0xC2C2C2)),
        ansi: rgbs([
            0x212121, 0xB7141F, 0x457B24, 0xF6981E, 0x134EB2, 0x560088, 0x0E717C, 0xAFAFAF,
            0x424242, 0xE83B3F, 0x7ABA3A, 0xBFAA00, 0x54A4F3, 0xAA4DBC, 0x26BBD1, 0xD9D9D9,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Monokai Classic",
        foreground: rgb(0xFDFFF1),
        background: rgb(0x272822),
        cursor: rgb(0xC0C1B5),
        selection: Some(rgb(0x57584F)),
        ansi: rgbs([
            0x272822, 0xF92672, 0xA6E22E, 0xE6DB74, 0xFD971F, 0xAE81FF, 0x66D9EF, 0xFDFFF1,
            0x6E7066, 0xF92672, 0xA6E22E, 0xE6DB74, 0xFD971F, 0xAE81FF, 0x66D9EF, 0xFDFFF1,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Monokai Remastered",
        foreground: rgb(0xD9D9D9),
        background: rgb(0x0C0C0C),
        cursor: rgb(0xFC971F),
        selection: Some(rgb(0x343434)),
        ansi: rgbs([
            0x1A1A1A, 0xF4005F, 0x98E024, 0xFD971F, 0x9D65FF, 0xF4005F, 0x58D1EB, 0xC4C5B5,
            0x625E4C, 0xF4005F, 0x98E024, 0xE0D561, 0x9D65FF, 0xF4005F, 0x58D1EB, 0xF6F6EF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Night Owl",
        foreground: rgb(0xD6DEEB),
        background: rgb(0x011627),
        cursor: rgb(0x7E57C2),
        selection: Some(rgb(0x5F7E97)),
        ansi: rgbs([
            0x011627, 0xEF5350, 0x22DA6E, 0xADDB67, 0x82AAFF, 0xC792EA, 0x21C7A8, 0xFFFFFF,
            0x575656, 0xEF5350, 0x22DA6E, 0xFFEB95, 0x82AAFF, 0xC792EA, 0x7FDBCA, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Nightfox",
        foreground: rgb(0xCDCECF),
        background: rgb(0x192330),
        cursor: rgb(0xCDCECF),
        selection: Some(rgb(0x2B3B51)),
        ansi: rgbs([
            0x393B44, 0xC94F6D, 0x81B29A, 0xDBC074, 0x719CD6, 0x9D79D6, 0x63CDCF, 0xDFDFE0,
            0x575860, 0xD16983, 0x8EBAA4, 0xE0C989, 0x86ABDC, 0xBAA1E2, 0x7AD5D6, 0xE4E4E5,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Nord",
        foreground: rgb(0xD8DEE9),
        background: rgb(0x2E3440),
        cursor: rgb(0xECEFF4),
        selection: Some(rgb(0xECEFF4)),
        ansi: rgbs([
            0x3B4252, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x88C0D0, 0xE5E9F0,
            0x596377, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x8FBCBB, 0xECEFF4,
        ]),
        window: None,
        sun: None,
    },
    // Windows Terminal
    Scheme {
        name: "One Half Dark",
        foreground: rgb(0xDCDFE4),
        background: rgb(0x282C34),
        cursor: rgb(0xFFFFFF),
        selection: None,
        ansi: rgbs([
            0x282C34, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xDCDFE4,
            0x5A6374, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xDCDFE4,
        ]),
        window: None,
        sun: None,
    },
    // Windows Terminal
    Scheme {
        name: "One Half Light",
        foreground: rgb(0x383A42),
        background: rgb(0xFAFAFA),
        cursor: rgb(0x4F525D),
        selection: Some(rgb(0x383A42)),
        ansi: rgbs([
            0x383A42, 0xE45649, 0x50A14F, 0xC18301, 0x0184BC, 0xA626A4, 0x0997B3, 0xFAFAFA,
            0x4F525D, 0xDF6C75, 0x98C379, 0xE4C07A, 0x61AFEF, 0xC577DD, 0x56B5C1, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Rose Pine",
        foreground: rgb(0xE0DEF4),
        background: rgb(0x191724),
        cursor: rgb(0xE0DEF4),
        selection: Some(rgb(0x403D52)),
        ansi: rgbs([
            0x26233A, 0xEB6F92, 0x31748F, 0xF6C177, 0x9CCFD8, 0xC4A7E7, 0xEBBCBA, 0xE0DEF4,
            0x6E6A86, 0xEB6F92, 0x31748F, 0xF6C177, 0x9CCFD8, 0xC4A7E7, 0xEBBCBA, 0xE0DEF4,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Snazzy",
        foreground: rgb(0xEBECE6),
        background: rgb(0x1E1F29),
        cursor: rgb(0xE4E4E4),
        selection: Some(rgb(0x81AEC6)),
        ansi: rgbs([
            0x000000, 0xFC4346, 0x50FB7C, 0xF0FB8C, 0x49BAFF, 0xFC4CB4, 0x8BE9FE, 0xEDEDEC,
            0x555555, 0xFC4346, 0x50FB7C, 0xF0FB8C, 0x49BAFF, 0xFC4CB4, 0x8BE9FE, 0xEDEDEC,
        ]),
        window: None,
        sun: None,
    },
    // The tracker's Solar look: sun orange on copper patina. Its names for
    // the colours are those of the look's CSS (`--sky`, `--light`, ...).
    Scheme {
        name: "Solar",
        // `--fg` on `--sky`.
        foreground: rgb(0xF3E9DC),
        background: rgb(0x0E1716),
        // `--light`, the sun, which is the look's brand colour.
        cursor: rgb(0xFF882A),
        // What the look puts behind what is chosen (`--pressed-bg`): the
        // sun at 17% and then the patina, `--tint`, at 10%, over the sky.
        selection: Some(rgb(0x3D3725)),
        ansi: rgbs([
            // Black is a card (`--card-hi`), and white the look's muted
            // text (`--muted`). Red is the tracker's colour for what is
            // late (`--color-late`) made deeper, green its lime brand
            // (`--color-brand`), yellow its warning (`--color-warn`), and
            // cyan the patina. Blue and magenta it has none of: they are
            // made to sit with the patina, as quiet as it is.
            0x283934, 0xE46C58, 0x8DB51C, 0xF2C46D, 0x6E9BC5, 0xC98AB4, 0x6FA894, 0xB3BDB6,
            // Bright black is the diagrams' lifelines; bright red, green and
            // white are what is late as it is, `--color-brand-hi` and `--fg`.
            // The rest are the colours above made lighter.
            0x7F9089, 0xFF9F8F, 0xA0C72E, 0xF7D9A1, 0xA2C2E0, 0xE3B4D3, 0xB0CFC4, 0xF3E9DC,
        ]),
        window: Some(Chrome {
            // The look's panels, as raised over the sky: the middle of their
            // gradient from `--panel-hi` to `--panel-lo`.
            strip: rgb(0x182320),
            // `--faint`.
            strip_text: rgb(0x8E9A94),
            // The edge of a slot: the patina at 20% over the sky.
            separator: rgb(0x21342F),
            // The sun marks what is chosen, as in the look.
            tab_line: rgb(0xFF882A),
            accent: rgb(0xFF882A),
            // `--light-deep`, the sun's outer ring.
            close_hover: rgb(0xD25824),
            // The patina, apart from the warm colours of the search.
            hint: rgb(0x6FA894),
            search_match: rgb(0xF2C46D),
            current_match: rgb(0xFF882A),
        }),
        // The look's sky, in its own colours: `--tint`, `--tint-deep` and
        // the `--light` ones.
        sun: Some(Sun {
            tint: rgb(0x6FA894),
            tint_deep: rgb(0x3E6B5E),
            light: rgb(0xFF882A),
            light_soft: rgb(0xFFBA70),
            light_pale: rgb(0xFFDAA8),
            light_deep: rgb(0xD25824),
            light_ember: rgb(0x964228),
        }),
    },
    // Windows Terminal
    Scheme {
        name: "Solarized Dark",
        foreground: rgb(0x839496),
        background: rgb(0x002B36),
        cursor: rgb(0xFFFFFF),
        selection: None,
        ansi: rgbs([
            0x002B36, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5,
            0x073642, 0xCB4B16, 0x586E75, 0x657B83, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3,
        ]),
        window: None,
        sun: None,
    },
    // Windows Terminal
    Scheme {
        name: "Solarized Light",
        foreground: rgb(0x657B83),
        background: rgb(0xFDF6E3),
        cursor: rgb(0x002B36),
        selection: Some(rgb(0x2C4D57)),
        ansi: rgbs([
            0x002B36, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5,
            0x073642, 0xCB4B16, 0x586E75, 0x657B83, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "TokyoNight",
        foreground: rgb(0xC0CAF5),
        background: rgb(0x1A1B26),
        cursor: rgb(0xC0CAF5),
        selection: Some(rgb(0x33467C)),
        ansi: rgbs([
            0x15161E, 0xF7768E, 0x9ECE6A, 0xE0AF68, 0x7AA2F7, 0xBB9AF7, 0x7DCFFF, 0xA9B1D6,
            0x414868, 0xFF899D, 0x9FE044, 0xFABA4A, 0x8DB0FF, 0xC7A9FF, 0xA4DAFF, 0xC0CAF5,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "TokyoNight Day",
        foreground: rgb(0x3760BF),
        background: rgb(0xE1E2E7),
        cursor: rgb(0x3760BF),
        selection: Some(rgb(0x99A7DF)),
        ansi: rgbs([
            0xE9E9ED, 0xF52A65, 0x587539, 0x8C6C3E, 0x2E7DE9, 0x9854F1, 0x007197, 0x6172B0,
            0xA1A6C5, 0xFF4774, 0x5C8524, 0xA27629, 0x358AFF, 0xA463FF, 0x007EA8, 0x3760BF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "TokyoNight Storm",
        foreground: rgb(0xC0CAF5),
        background: rgb(0x24283B),
        cursor: rgb(0xC0CAF5),
        selection: Some(rgb(0x364A82)),
        ansi: rgbs([
            0x1D202F, 0xF7768E, 0x9ECE6A, 0xE0AF68, 0x7AA2F7, 0xBB9AF7, 0x7DCFFF, 0xA9B1D6,
            0x4E5575, 0xFF899D, 0x9FE044, 0xFABA4A, 0x8DB0FF, 0xC7A9FF, 0xA4DAFF, 0xC0CAF5,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Tomorrow",
        foreground: rgb(0x4D4D4C),
        background: rgb(0xFFFFFF),
        cursor: rgb(0x4D4D4C),
        selection: Some(rgb(0xD6D6D6)),
        ansi: rgbs([
            0x000000, 0xC82829, 0x718C00, 0xEAB700, 0x4271AE, 0x8959A8, 0x3E999F, 0xBFBFBF,
            0x000000, 0xC82829, 0x718C00, 0xEAB700, 0x4271AE, 0x8959A8, 0x3E999F, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Tomorrow Night",
        foreground: rgb(0xC5C8C6),
        background: rgb(0x1D1F21),
        cursor: rgb(0xC5C8C6),
        selection: Some(rgb(0x373B41)),
        ansi: rgbs([
            0x000000, 0xCC6666, 0xB5BD68, 0xF0C674, 0x81A2BE, 0xB294BB, 0x8ABEB7, 0xFFFFFF,
            0x4C4C4C, 0xCC6666, 0xB5BD68, 0xF0C674, 0x81A2BE, 0xB294BB, 0x8ABEB7, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Ubuntu",
        foreground: rgb(0xEEEEEC),
        background: rgb(0x300A24),
        cursor: rgb(0xBBBBBB),
        selection: Some(rgb(0xB5D5FF)),
        ansi: rgbs([
            0x2E3436, 0xCC0000, 0x4E9A06, 0xC4A000, 0x3465A4, 0x75507B, 0x06989A, 0xD3D7CF,
            0x555753, 0xEF2929, 0x8AE234, 0xFCE94F, 0x729FCF, 0xAD7FA8, 0x34E2E2, 0xEEEEEC,
        ]),
        window: None,
        sun: None,
    },
    // iTerm2-Color-Schemes
    Scheme {
        name: "Zenburn",
        foreground: rgb(0xDCDCCC),
        background: rgb(0x3F3F3F),
        cursor: rgb(0x73635A),
        selection: Some(rgb(0x21322F)),
        ansi: rgbs([
            0x4D4D4D, 0x7D5D5D, 0x60B48A, 0xF0DFAF, 0x5D6D7D, 0xDC8CC3, 0x8CD0D3, 0xDCDCCC,
            0x709080, 0xDCA3A3, 0xC3BF9F, 0xE0CF9F, 0x94BFF3, 0xEC93D3, 0x93E0E3, 0xFFFFFF,
        ]),
        window: None,
        sun: None,
    },
];

#[cfg(test)]
mod tests;
