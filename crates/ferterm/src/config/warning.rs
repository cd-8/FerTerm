//! What the user is told about a config file that was not applied in full.

use std::fmt;

use super::layout;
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
    /// is about the file as a whole, or about a setting whose line is not
    /// known any more.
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
    /// The warning names the binding's place in the file as the others do,
    /// though without a line: the settings do not keep one.
    pub fn binding(binding: &Binding, problem: impl fmt::Display) -> Warning {
        let [keys, mode] = layout::bindings_of(binding.mode);
        Warning {
            line: None,
            key: key_path(&[keys, mode, &binding.keys]),
            message: problem.to_string(),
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

/// Writes the path to a key the way TOML does: the keys from the top of the
/// file down, with dots between them and quotes around each one that needs
/// them.
pub(super) fn key_path(keys: &[&str]) -> String {
    let mut path = String::new();
    for key in keys {
        if !path.is_empty() {
            path.push('.');
        }
        let bare = !key.is_empty()
            && key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        if bare {
            path.push_str(key);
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
    fn a_warning_about_a_binding_names_its_place_in_the_file() {
        let binding = |mode, keys: &str| Binding {
            mode,
            keys: keys.to_owned(),
            command: None,
        };
        let warning = Warning::binding(&binding(Mode::Normal, "g"), "in the way of `g g`");
        assert_eq!(warning.line, None);
        assert_eq!(warning.key, r#"keys.normal.g"#);
        assert_eq!(warning.message, "in the way of `g g`");
        assert_eq!(warning.to_string(), "keys.normal.g: in the way of `g g`");

        assert_eq!(
            Warning::binding(&binding(Mode::Insert, "ctrl+shift+x"), "").key,
            r#"keys.insert."ctrl+shift+x""#
        );
        assert_eq!(
            Warning::binding(&binding(Mode::Visual, "g g"), "").key,
            r#"keys.visual."g g""#
        );
    }
}
