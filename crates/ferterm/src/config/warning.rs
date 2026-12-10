//! What the user is told about a config file that was not applied in full.

use std::borrow::Cow;
use std::fmt;

use super::layout;
use super::profile::Profile;
use super::settings::Binding;

/// Something in the config file that was not applied, in words for the
/// user: where it is, what is wrong, and what was done about it.
///
/// Displays as one line, the place first: `line 3: font.size: expected a
/// number from 6 to 72, found -3; the default is used`. It does not name
/// the file, which its reader does not need told on every line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The line of the file it is about, counted from one. `None` when it
    /// is about the file as a whole, or the line is not known.
    pub line: Option<usize>,
    /// The table or key it is about, as the path to it from the top of the
    /// file: `font.size`, `keys.normal."g g"`. Empty when it is about the
    /// file as a whole.
    pub key: String,
    /// What is wrong, and what was done about it or what to do.
    pub message: String,
}

impl Warning {
    /// A warning about a key binding that turned out not to be usable only
    /// when it was applied: its keys are not valid notation, or are in the
    /// way of another binding. `problem` becomes the message.
    ///
    /// The warning names the binding's place in the file as the others do:
    /// its line and the path to its key.
    pub fn binding(binding: &Binding, problem: impl fmt::Display) -> Warning {
        let [keys, mode] = layout::bindings_of(binding.mode);
        Warning {
            line: binding.line,
            key: key_path(&[keys, mode, &binding.keys]),
            message: problem.to_string(),
        }
    }
}

impl Warning {
    /// A warning about a profile that turned out not to be usable only when
    /// the app made it into one a pane can be started with: its host is
    /// one that cannot be asked of `ssh`, say. `problem` becomes the message.
    ///
    /// It names the profile and the line it starts on.
    pub fn profile(profile: &Profile, problem: impl fmt::Display) -> Warning {
        let name = quoted(&profile.name);
        Warning {
            line: profile.place.0,
            key: "profiles".to_owned(),
            message: format!("profile {:?}: {problem}", &*name),
        }
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(f, "line {line}: ")?;
        }
        if !self.key.is_empty() {
            write!(f, "{}: ", self.key)?;
        }
        f.write_str(&self.message)
    }
}

/// The longest piece of the file that a warning repeats, in characters. A
/// warning is for reading, whatever the length of what it is about.
const QUOTE_CHARS: usize = 40;

/// A piece of the file as a warning repeats it: cut short, with an ellipsis
/// to show it, if it is long.
pub(super) fn quoted(written: &str) -> Cow<'_, str> {
    match written.char_indices().nth(QUOTE_CHARS) {
        Some((end, _)) => Cow::Owned(format!("{}…", &written[..end])),
        None => Cow::Borrowed(written),
    }
}

/// Writes the path to a key the way TOML does: the keys from the top of the
/// file down, with dots between them and quotes around each one that needs
/// them. A long key is cut short.
pub(super) fn key_path(keys: &[&str]) -> String {
    let mut path = String::new();
    for key in keys {
        if !path.is_empty() {
            path.push('.');
        }
        let key = quoted(key);
        let bare = !key.is_empty()
            && key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        if bare {
            path.push_str(&key);
        } else {
            path.push_str(&format!("{key:?}"));
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Mode;

    fn warning(line: Option<usize>, key: &str) -> Warning {
        Warning {
            line,
            key: key.to_owned(),
            message: "expected a string, found 5".to_owned(),
        }
    }

    #[test]
    fn a_warning_reads_as_one_line_with_the_place_first() {
        assert_eq!(
            warning(Some(3), "font.family").to_string(),
            "line 3: font.family: expected a string, found 5"
        );
        assert_eq!(
            warning(None, "font.family").to_string(),
            "font.family: expected a string, found 5"
        );
        assert_eq!(
            warning(Some(3), "").to_string(),
            "line 3: expected a string, found 5"
        );
        assert_eq!(warning(None, "").to_string(), "expected a string, found 5");
    }

    #[test]
    fn a_key_path_is_written_as_in_the_file() {
        assert_eq!(key_path(&[]), "");
        assert_eq!(key_path(&["font"]), "font");
        assert_eq!(
            key_path(&["colors", "ansi", "bright_red"]),
            "colors.ansi.bright_red"
        );
        assert_eq!(key_path(&["a-b", "C_3"]), "a-b.C_3");
    }

    #[test]
    fn a_key_that_is_not_a_bare_word_is_quoted() {
        assert_eq!(key_path(&["keys", "normal", "g g"]), r#"keys.normal."g g""#);
        assert_eq!(
            key_path(&["keys", "normal", "ctrl+w v"]),
            r#"keys.normal."ctrl+w v""#
        );
        assert_eq!(key_path(&["keys", "normal", "$"]), r#"keys.normal."$""#);
        assert_eq!(key_path(&["a.b"]), r#""a.b""#);
        assert_eq!(key_path(&[""]), r#""""#);
        assert_eq!(key_path(&["\"", "\\"]), r#""\""."\\""#);
        assert_eq!(key_path(&["é"]), r#""é""#);
    }

    #[test]
    fn a_long_piece_of_the_file_is_cut_short() {
        assert_eq!(quoted(""), "");
        assert_eq!(quoted("short"), "short");
        let forty = "x".repeat(40);
        assert_eq!(quoted(&forty), forty);
        assert_eq!(quoted(&"x".repeat(41)), format!("{forty}…"));
        // Between characters, never inside one.
        assert_eq!(quoted(&"é".repeat(100)), format!("{}…", "é".repeat(40)));

        let megabyte = "k".repeat(1 << 20);
        assert_eq!(
            key_path(&["keys", "normal", &megabyte]),
            format!("keys.normal.\"{}…\"", "k".repeat(40))
        );
        // A key sequence of ordinary length is whole.
        let sequence = "ctrl+shift+alt+super+pagedown g g";
        assert_eq!(key_path(&[sequence]), format!("\"{sequence}\""));
    }

    #[test]
    fn a_warning_about_a_binding_names_its_place_in_the_file() {
        let binding = |mode, keys: &str, line| Binding {
            mode,
            keys: keys.to_owned(),
            command: None,
            line,
        };
        let on_a_line = binding(Mode::Normal, "g", Some(12));
        let warning = Warning::binding(&on_a_line, "in the way of `g g`");
        assert_eq!(warning.line, Some(12));
        assert_eq!(warning.key, r#"keys.normal.g"#);
        assert_eq!(warning.message, "in the way of `g g`");
        assert_eq!(
            warning.to_string(),
            "line 12: keys.normal.g: in the way of `g g`"
        );

        let from_no_file = binding(Mode::Insert, "ctrl+shift+x", None);
        let warning = Warning::binding(&from_no_file, "unknown key `x`");
        assert_eq!(
            warning.to_string(),
            r#"keys.insert."ctrl+shift+x": unknown key `x`"#
        );
        assert_eq!(
            Warning::binding(&binding(Mode::Visual, "g g", Some(1)), "").key,
            r#"keys.visual."g g""#
        );
    }
}
