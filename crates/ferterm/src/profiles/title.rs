//! Whether a title says more than the name of a program.
//!
//! A console reports the path of the program it runs as the title of its
//! window before the program sets one of its own:
//! `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe`, or that path
//! with the arguments it was started with after it. Such a title is no name
//! for a tab. What the profile is called is: "Windows PowerShell", "Ubuntu".
//! A pane shows the name instead for as long as this is what the title is.
//!
//! Nothing here asks the machine anything, since a title is looked at after
//! every piece of output: a connection is told by the `ssh` that it runs
//! without looking for where on this machine that is.

use std::borrow::Cow;
use std::ffi::OsString;

use super::{Profile, Run};

impl Profile {
    /// Whether `title` is only the name of the program this profile runs: its
    /// path, the file name of that, or either with the arguments the program
    /// was started with after it. The case of the letters and a missing or
    /// added `.exe` make no difference, and neither do quotes round the path.
    /// A connection that is Telnet or serial runs no program, and has none.
    pub fn is_titled_by_its_program(&self, title: &str) -> bool {
        let title = title.trim();
        let program = match &self.run {
            Run::Program { program, .. } => program.to_string_lossy(),
            Run::Ssh(_) => Cow::Borrowed("ssh"),
            Run::Telnet(_) | Run::Serial(_) => return false,
        };
        let stem = stem_of(&program);
        if stem.is_empty() || title.is_empty() {
            return false;
        }
        if names(title, stem) {
            return true;
        }
        // The command line that the program was started with: the path, then
        // the arguments.
        let arguments = match &self.run {
            Run::Program { args, .. } => joined(args),
            Run::Ssh(ssh) => joined(&ssh.command_line()),
            Run::Telnet(_) | Run::Serial(_) => return false,
        };
        !arguments.is_empty()
            && title
                .strip_suffix(&arguments)
                .is_some_and(|path| names(path, stem))
    }
}

impl Profile {
    /// What a tab calls a pane of this profile while its program has set no
    /// title of its own: the profile's name, or for a profile that has none,
    /// as the default one of `[shell]` has not, the name the program is
    /// known by ("Windows PowerShell" for `powershell.exe`) or else its file
    /// name, and where a connection goes. Empty only for a program with no
    /// name at all.
    pub fn shown_name(&self) -> Cow<'_, str> {
        if !self.name.is_empty() {
            return Cow::Borrowed(&self.name);
        }
        match &self.run {
            Run::Program { program, .. } => {
                let program = program.to_string_lossy();
                let stem = stem_of(&program);
                Cow::Owned(known_name(stem).unwrap_or(stem).to_owned())
            }
            run => Cow::Owned(run.target()),
        }
    }
}

/// The names that the shells of Windows are known by, after the file names
/// of their programs.
const KNOWN_NAMES: &[(&str, &str)] = &[
    ("powershell", "Windows PowerShell"),
    ("pwsh", "PowerShell"),
    ("cmd", "Command Prompt"),
    ("wsl", "WSL"),
    ("bash", "Bash"),
];

/// The name the program with the file name `stem` is known by, if it is
/// one of the shells of Windows.
fn known_name(stem: &str) -> Option<&'static str> {
    KNOWN_NAMES
        .iter()
        .find(|(file, _)| file.eq_ignore_ascii_case(stem))
        .map(|(_, name)| *name)
}

/// `words` as the words of a command line, with a blank between each.
fn joined(words: &[OsString]) -> String {
    let words: Vec<_> = words.iter().map(|word| word.to_string_lossy()).collect();
    words.join(" ")
}

/// Whether `path`, which is a title or the start of one, is a path or a file
/// name of the program that has `stem`. A title with words before the path,
/// as an elevated console has, is no path.
fn names(path: &str, stem: &str) -> bool {
    let path = path.trim().trim_matches('"');
    is_whole_path(path) && stem_of(path).eq_ignore_ascii_case(stem)
}

/// Whether `path` is a file name alone, or a path from the root of a drive
/// or of the machine.
fn is_whole_path(path: &str) -> bool {
    let separator = |c: char| matches!(c, '\\' | '/');
    let mut chars = path.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some(first), ..) if separator(first) => true,
        (Some(drive), Some(':'), Some(next)) => drive.is_ascii_alphabetic() && separator(next),
        _ => !path.contains(separator),
    }
}

/// The file name in `path` without a `.exe` after it.
fn stem_of(path: &str) -> &str {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let at = file.len().saturating_sub(".exe".len());
    match file.get(at..) {
        Some(tail) if at > 0 && tail.eq_ignore_ascii_case(".exe") => &file[..at],
        _ => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{Serial, Ssh, Telnet};

    fn runs(program: &str, args: &[&str]) -> Profile {
        Profile::program(program, args.iter().map(Into::into).collect())
    }

    #[test]
    fn a_profile_without_a_name_is_called_after_its_program() {
        let path = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
        assert_eq!(runs(path, &[]).shown_name(), "Windows PowerShell");
        assert_eq!(runs("PWSH.EXE", &["-NoLogo"]).shown_name(), "PowerShell");
        assert_eq!(runs("cmd.exe", &[]).shown_name(), "Command Prompt");
        assert_eq!(runs(r"C:\tools\nu.exe", &[]).shown_name(), "nu");
        assert_eq!(runs("", &[]).shown_name(), "");
        let named = Profile {
            name: "Work".to_owned(),
            ..runs("cmd.exe", &[])
        };
        assert_eq!(named.shown_name(), "Work");
    }

    #[test]
    fn the_path_of_the_program_is_the_name_of_the_program() {
        let shell = runs("powershell.exe", &[]);
        let path = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
        assert!(shell.is_titled_by_its_program(path));
        assert!(shell.is_titled_by_its_program("powershell.exe"));
        assert!(shell.is_titled_by_its_program("powershell"));
        assert!(!shell.is_titled_by_its_program("Windows PowerShell"));
        assert!(!shell.is_titled_by_its_program(""));
        assert!(!shell.is_titled_by_its_program("pwsh"));
    }

    #[test]
    fn the_case_of_the_letters_and_the_extension_make_no_difference() {
        let shell = runs(r"C:\Windows\System32\CMD.EXE", &[]);
        for title in [
            r"c:\windows\system32\cmd.exe",
            "Cmd.Exe",
            "cmd",
            r#""C:\Windows\System32\cmd.exe""#,
            "  cmd.exe  ",
            "C:/Windows/System32/cmd.exe",
        ] {
            assert!(shell.is_titled_by_its_program(title), "{title}");
        }
        // A program given by a bare name has the path it was found at for a
        // title.
        let bare = runs("pwsh", &[]);
        assert!(bare.is_titled_by_its_program(r"C:\Program Files\PowerShell\7\pwsh.exe"));
    }

    #[test]
    fn a_title_that_says_more_than_the_program_is_its_own() {
        let shell = runs("cmd.exe", &[]);
        for title in [
            "Administrator: C:\\Windows\\System32\\cmd.exe",
            "cmd.exe - ping localhost",
            "me@host: ~",
            "cmd2",
            "xcmd.exe",
            r"C:\tools\cmd.exe.bak",
            "exe",
            ".exe",
        ] {
            assert!(!shell.is_titled_by_its_program(title), "{title}");
        }
    }

    #[test]
    fn the_program_with_its_arguments_is_the_name_of_the_program_too() {
        let wsl = runs(r"C:\Windows\System32\wsl.exe", &["-d", "Ubuntu"]);
        assert!(wsl.is_titled_by_its_program("wsl.exe -d Ubuntu"));
        assert!(wsl.is_titled_by_its_program(r"C:\Windows\System32\wsl.exe -d Ubuntu"));
        assert!(wsl.is_titled_by_its_program(r#""C:\Windows\System32\wsl.exe" -d Ubuntu"#));
        assert!(wsl.is_titled_by_its_program("wsl.exe"));
        // Other arguments are another command line.
        assert!(!wsl.is_titled_by_its_program("wsl.exe -d Debian"));
        assert!(!wsl.is_titled_by_its_program("-d Ubuntu"));
        assert!(!wsl.is_titled_by_its_program("ubuntu"));
    }

    #[test]
    fn a_path_with_blanks_in_it_is_one_path() {
        let bash = runs(r"C:\Program Files\Git\bin\bash.exe", &["--login", "-i"]);
        assert!(bash.is_titled_by_its_program(r"C:\Program Files\Git\bin\bash.exe"));
        assert!(bash.is_titled_by_its_program(r#""C:\Program Files\Git\bin\bash.exe" --login -i"#));
        assert!(bash.is_titled_by_its_program(r"C:\Program Files\Git\bin\bash.exe --login -i"));
    }

    #[test]
    fn a_connection_that_ssh_makes_is_titled_by_ssh() {
        let ssh = Ssh {
            user: Some("me".into()),
            port: Some(2222),
            ..Ssh::to("host")
        };
        let line = joined(&ssh.command_line());
        let profile = Profile::connecting(ssh);
        assert!(profile.is_titled_by_its_program(r"C:\Windows\System32\OpenSSH\ssh.exe"));
        assert!(profile.is_titled_by_its_program("ssh"));
        assert!(profile.is_titled_by_its_program(&format!("ssh.exe {line}")));
        assert!(!profile.is_titled_by_its_program("me@host: ~"));
        assert!(!profile.is_titled_by_its_program("host"));
    }

    #[test]
    fn a_telnet_connection_and_a_serial_port_have_no_program_to_be_titled_by() {
        let telnet = Profile::connection(Run::Telnet(Telnet::to("example.org")));
        let serial = Profile::connection(Run::Serial(Serial::on("COM3")));
        for profile in [telnet, serial] {
            assert!(!profile.is_titled_by_its_program("ssh"));
            assert!(!profile.is_titled_by_its_program("COM3"));
            assert!(!profile.is_titled_by_its_program(""));
        }
    }

    #[test]
    fn a_program_of_no_name_is_no_title_for_anything() {
        let nameless = runs("", &[]);
        assert!(!nameless.is_titled_by_its_program(""));
        assert!(!nameless.is_titled_by_its_program(".exe"));
    }

    #[test]
    fn a_profile_shows_the_title_that_a_program_sets_unless_it_says_not_to() {
        assert!(runs("cmd.exe", &[]).dynamic_title);
        assert!(Profile::connection(Run::Serial(Serial::on("COM3"))).dynamic_title);
    }
}
