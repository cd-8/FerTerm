//! The Windows PTY, built on ConPTY (`CreatePseudoConsole`).

use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
use std::iter;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use super::Shell;

impl Shell {
    /// The user's interactive shell, started without arguments in the parent's
    /// working directory.
    ///
    /// On Windows this is PowerShell 7 (`pwsh.exe`) if it is on `PATH`, otherwise
    /// Windows PowerShell (`powershell.exe`) if that is, otherwise the command
    /// interpreter named by `%COMSPEC%`, falling back to `cmd.exe`.
    pub fn platform_default() -> Self {
        let path = env::var_os("PATH").unwrap_or_default();
        Self {
            program: default_program(&path, env::var_os("COMSPEC")),
            args: Vec::new(),
            cwd: None,
        }
    }
}

/// Chooses the default shell from the values of `PATH` and `COMSPEC`.
fn default_program(path: &OsStr, comspec: Option<OsString>) -> OsString {
    ["pwsh.exe", "powershell.exe"]
        .into_iter()
        .find_map(|file| find_on_path(file, path))
        .map(PathBuf::into_os_string)
        .or_else(|| comspec.filter(|program| !program.is_empty()))
        .unwrap_or_else(|| "cmd.exe".into())
}

/// Returns the first `file` found in the directories of `path`, a `PATH`-style
/// list. Relative entries are skipped: they would make the answer depend on the
/// current directory.
fn find_on_path(file: &str, path: &OsStr) -> Option<PathBuf> {
    env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(file))
        .find(|candidate| candidate.is_file())
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// Builds the NUL-terminated command line `CreateProcessW` takes: the program
/// followed by its arguments, quoted so that the child's argument parser gives
/// back exactly `shell.args`.
fn command_line(shell: &Shell) -> io::Result<Vec<u16>> {
    let program: Vec<u16> = shell.program.encode_wide().collect();
    // The program name is parsed without escapes, so a quote in it could not be
    // represented. No file name contains one anyway.
    if program.is_empty() || program.contains(&QUOTE) {
        return Err(invalid_input("the program name is empty or contains a quote"));
    }

    // Always quoted, so a path with spaces is never split at the first one.
    let mut line = vec![QUOTE];
    line.extend(program);
    line.push(QUOTE);
    for arg in &shell.args {
        line.push(b' ' as u16);
        append_quoted(&mut line, arg);
    }
    terminate(line)
}

/// Appends `arg` to a command line in the form the Microsoft C runtime and
/// `CommandLineToArgvW` parse back into the same string.
fn append_quoted(line: &mut Vec<u16>, arg: &OsStr) {
    let arg: Vec<u16> = arg.encode_wide().collect();
    let is_plain = !arg.is_empty()
        && !arg.iter().any(|&unit| unit == QUOTE || matches!(unit, 0x20 | 0x09 | 0x0A | 0x0B));
    if is_plain {
        line.extend(arg);
        return;
    }

    // Inside quotes a backslash is literal unless a run of them ends at a quote.
    // Such a run is doubled, and a quote that belongs to the argument gets one
    // more backslash to escape it.
    line.push(QUOTE);
    let mut backslashes = 0;
    for unit in arg {
        if unit == BACKSLASH {
            backslashes += 1;
        } else {
            if unit == QUOTE {
                line.extend(iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = 0;
        }
        line.push(unit);
    }
    line.extend(iter::repeat_n(BACKSLASH, backslashes));
    line.push(QUOTE);
}

/// Encodes `text` as a NUL-terminated wide string.
fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    terminate(text.encode_wide().collect())
}

/// Adds the terminating NUL, refusing strings that already contain one: Windows
/// would silently stop reading at it.
fn terminate(mut text: Vec<u16>) -> io::Result<Vec<u16>> {
    if text.contains(&0) {
        return Err(invalid_input("a NUL character in the program, an argument or the working directory"));
    }
    text.push(0);
    Ok(text)
}

fn invalid_input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn shell(program: &str, args: &[&str]) -> Shell {
        Shell {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
        }
    }

    /// The command line for `args`, without the program name and the NUL.
    fn quoted(args: &[&str]) -> String {
        let line = command_line(&shell("p", args)).unwrap();
        let line = String::from_utf16(&line[..line.len() - 1]).unwrap();
        line.strip_prefix("\"p\"").unwrap().trim_start().to_owned()
    }

    #[test]
    fn plain_arguments_are_left_alone() {
        assert_eq!(quoted(&["/c", "echo", r"C:\dir\file.txt"]), r"/c echo C:\dir\file.txt");
    }

    #[test]
    fn arguments_with_whitespace_or_nothing_in_them_are_quoted() {
        assert_eq!(quoted(&["two words"]), r#""two words""#);
        assert_eq!(quoted(&["tab\there"]), "\"tab\there\"");
        assert_eq!(quoted(&["", "x"]), r#""" x"#);
    }

    #[test]
    fn quotes_and_the_backslashes_before_them_are_escaped() {
        assert_eq!(quoted(&[r#"say "hi""#]), r#""say \"hi\"""#);
        assert_eq!(quoted(&[r#"a\"b"#]), r#""a\\\"b""#);
        assert_eq!(quoted(&[r#"a\\"b"#]), r#""a\\\\\"b""#);
    }

    #[test]
    fn trailing_backslashes_are_doubled_only_when_quoted() {
        assert_eq!(quoted(&[r"C:\dir\"]), r"C:\dir\");
        assert_eq!(quoted(&[r"C:\my dir\"]), r#""C:\my dir\\""#);
        assert_eq!(quoted(&[r"a\b c"]), r#""a\b c""#);
    }

    #[test]
    fn the_program_is_always_quoted() {
        let line = command_line(&shell(r"C:\Program Files\x\sh.exe", &["-l"])).unwrap();
        assert_eq!(String::from_utf16(&line).unwrap(), "\"C:\\Program Files\\x\\sh.exe\" -l\0");
    }

    #[test]
    fn unrepresentable_input_is_rejected() {
        for bad in [shell("", &[]), shell("a\"b", &[]), shell("a\0b", &[]), shell("p", &["a\0b"])] {
            let err = command_line(&bad).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }
        assert_eq!(wide(OsStr::new("a\0b")).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    /// A fresh directory holding empty files with the given names.
    fn dir_with(test: &str, files: &[&str]) -> PathBuf {
        let dir = env::temp_dir().join(format!("ferterm-pty-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for file in files {
            fs::write(dir.join(file), b"").unwrap();
        }
        dir
    }

    #[test]
    fn default_shell_prefers_pwsh_then_powershell_then_comspec() {
        let empty = dir_with("empty", &[]);
        let old = dir_with("old", &["powershell.exe"]);
        let both = dir_with("both", &["powershell.exe", "pwsh.exe"]);
        let comspec = || Some(OsString::from(r"C:\custom\cmd.exe"));
        let path = |dirs: &[&PathBuf]| env::join_paths(dirs).unwrap();

        // A later `pwsh.exe` still wins over an earlier `powershell.exe`.
        let chosen = default_program(&path(&[&empty, &old, &both]), comspec());
        assert_eq!(chosen, both.join("pwsh.exe"));

        let chosen = default_program(&path(&[&empty, &old]), comspec());
        assert_eq!(chosen, old.join("powershell.exe"));

        assert_eq!(default_program(&path(&[&empty]), comspec()), r"C:\custom\cmd.exe");
        assert_eq!(default_program(&path(&[&empty]), None), "cmd.exe");
        assert_eq!(default_program(&path(&[&empty]), Some(OsString::new())), "cmd.exe");

        for dir in [empty, old, both] {
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
