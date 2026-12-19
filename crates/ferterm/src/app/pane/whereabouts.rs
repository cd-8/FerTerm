//! Has the shell of a pane say which directory it is in.
//!
//! A program outside a shell cannot see where the shell is: PowerShell keeps
//! that to itself. A shell can say it, by OSC 9;9, each time it shows its
//! prompt, and what [`Pane::working_directory`](super::Pane::working_directory)
//! makes of it is where a split starts and which repository the git panel
//! shows. Few shells are set up to, so FerTerm sees to it as it starts one:
//! Bash and PowerShell are given what does it along with what they were to be
//! started with. No file of the user's is written or needed, and a shell that
//! says it already goes on doing so.
//!
//! It is only ever an addition. A shell that is started to run something and
//! end, or with an argument that is not known here, is started as it was
//! asked for, and so is any other program. A shell whose own files put
//! something else in the place of what it was given does not say where it is,
//! as before.

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::pty::Shell;

/// The variable that Bash runs as a command before each prompt. It takes it
/// from the environment, and only when it is interactive.
const BEFORE_PROMPT: &str = "PROMPT_COMMAND";

/// What Bash says, for a Bash that knows the directory as Windows does, which
/// those of Git and MSYS2 do: in others `pwd -W` is an error, and what is
/// said is empty and ignored. The line break that ends the path is inside the
/// command, where a terminal skips it: a `$(pwd -W)` would be without it,
/// and takes a new process each time, which is slow on Windows.
///
/// What Bash starts has no use for the variable and is not given it.
const BASH: &str =
    r"printf '\033]9;9;'; pwd -W 2>/dev/null; printf '\007'; export -n PROMPT_COMMAND";

/// What PowerShell runs once its profile has: it puts a prompt around the
/// one that there is by then, which is called first, for it to see `$?` as
/// the last command left it. The directory is that of the file system, also
/// while PowerShell is somewhere else, as in the registry. Where a policy
/// limits the language, what this takes is not allowed, and it does nothing.
///
/// There are no double quotes in it, so that none need to be escaped.
const POWERSHELL: &str = "\
    if ($ExecutionContext.SessionState.LanguageMode -eq 'FullLanguage') { \
    $function:global:prompt = & { param($own) { \
    $text = & $own; \
    $Host.UI.Write([char]27 + ']9;9;' + (Get-Location -PSProvider FileSystem).ProviderPath + [char]7); \
    $text }.GetNewClosure() } $function:prompt }";

/// The arguments of PowerShell that leave it a shell to type in, and that
/// may come before those that are added.
const PLAIN_SWITCHES: [&str; 4] = ["-nologo", "-noprofile", "-noexit", "-login"];

/// `shell`, started so that it says where it is, if it is one that can be.
pub fn reporting(shell: Shell) -> Shell {
    let program = Path::new(&shell.program).file_stem();
    let program = program.unwrap_or_default().to_string_lossy().to_lowercase();
    match program.as_str() {
        "bash" => bash(shell, env::var_os(BEFORE_PROMPT).is_some()),
        "powershell" | "pwsh" => powershell(shell),
        _ => shell,
    }
}

/// Bash, unless it is given a command of the user's own to run before its
/// prompt, by its profile or, if `inherited`, by the environment.
fn bash(mut shell: Shell, inherited: bool) -> Shell {
    let is_it = |name: &OsStr| name.eq_ignore_ascii_case(BEFORE_PROMPT);
    if !inherited && !shell.env.iter().any(|(name, _)| is_it(name)) {
        shell.env.push((BEFORE_PROMPT.into(), BASH.into()));
    }
    shell
}

fn powershell(mut shell: Shell) -> Shell {
    let is_plain = |arg: &OsString| PLAIN_SWITCHES.iter().any(|known| arg.eq_ignore_ascii_case(known));
    if shell.args.iter().all(is_plain) {
        let added = ["-NoExit", "-Command", POWERSHELL];
        shell.args.extend(added.map(OsString::from));
    }
    shell
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(program: &str, args: &[&str]) -> Shell {
        Shell {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
            env: Vec::new(),
        }
    }

    #[test]
    fn bash_is_given_a_command_to_run_before_its_prompt() {
        let asked = shell(r"C:\Program Files\Git\bin\bash.exe", &["--login", "-i"]);
        let started = bash(asked.clone(), false);
        assert_eq!(started.env, [(BEFORE_PROMPT.into(), BASH.into())]);
        assert_eq!((started.program, started.args), (asked.program, asked.args));
    }

    #[test]
    fn a_command_of_the_users_own_before_the_prompt_stays() {
        let mut asked = shell("bash", &[]);
        assert_eq!(bash(asked.clone(), true), asked);
        asked.env.push(("prompt_command".into(), "date".into()));
        assert_eq!(bash(asked.clone(), false), asked);
    }

    #[test]
    fn powershell_is_given_a_prompt_after_the_arguments_it_has() {
        for program in ["powershell.exe", r"C:\Program Files\PowerShell\7\PWSH.EXE"] {
            let started = reporting(shell(program, &["-nologo", "-NoProfile"]));
            assert_eq!(
                started.args,
                ["-nologo", "-NoProfile", "-NoExit", "-Command", POWERSHELL]
            );
            assert!(started.env.is_empty());
        }
        assert!(!POWERSHELL.contains('"'));
    }

    #[test]
    fn what_is_started_to_run_something_is_started_as_it_was_asked_for() {
        for args in [
            &["-Command", "dir"][..],
            &["-nologo", "-File", "build.ps1"],
            &["build.ps1"],
            &["-ExecutionPolicy", "Bypass"],
        ] {
            let asked = shell("powershell", args);
            assert_eq!(reporting(asked.clone()), asked);
        }
        for program in ["cmd.exe", "ssh.exe", "python", ""] {
            let asked = shell(program, &["-i"]);
            assert_eq!(reporting(asked.clone()), asked);
        }
    }
}
