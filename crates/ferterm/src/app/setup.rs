//! What the program is set up with: the command line and the config file,
//! each setting handed out as what the part of the program it is for is
//! made of.
//!
//! `config` gives the settings as plain values in its own terms, and knows
//! nothing of the modules they are for. Here they become a theme, a keymap,
//! fonts and a program to run. What turns out on the way not to be usable
//! is added to what was wrong with the file itself, so that the user is
//! told all of it in one place.
//!
//! No setting can keep the program from starting. One that cannot be used
//! is left at its default, with a warning.
//!
//! # Profiles
//!
//! What a new tab runs is a [`Profile`]. There are three places that one
//! comes from, from the strongest: the command line (`-e` for every tab,
//! `--profile` for the first one), the settings (`[shell] profile`, or
//! `[shell] program` and `args`), and the platform's shell. A profile is
//! asked for by name among those of the config file and then among the
//! shells that the machine has, which are looked for only when a name is
//! not found among the first ([`Catalog`]).
//!
//! A profile that cannot be started is a mistake in what asked for it: the
//! next place is used, and the user is told.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ferterm_core::Size;

use super::args::Args;
use super::window::{Options as WindowOptions, Side};
use crate::config::{self, Binding, Colors, Dock, Settings, Warning};
use crate::hotkey::Hotkey;
use crate::input::{KeyPress, Keymap};
use crate::profiles::{self, Catalog, Detect, Profile, Run, Ssh, Telnet};
use crate::pty::Shell;
use crate::render::{Fonts, Rgb, Theme, UnusedFonts};

/// The keys of the config file that the warnings made here are about, each
/// as the file's own warnings name it.
const FONT_FAMILY: &str = "font.family";
const FONT_FILE: &str = "font.file";
const SHELL_PROGRAM: &str = "shell.program";
const SHELL_PROFILE: &str = "shell.profile";
const GLOBAL_HOTKEY: &str = "window.global_hotkey";

/// How far the first pane has fallen back: which of the places that a
/// profile can come from it was last started with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The profile that the command line names.
    Asked,
    /// The profile that new tabs are opened with.
    Default,
    /// The platform's shell.
    Platform,
}

/// The profile that new tabs are opened with, and what is to be blamed if
/// it cannot be started.
struct Chosen {
    profile: Profile,
    /// The key of the config file that named it. `None` when it is the
    /// command line's or the platform's.
    blame: Option<&'static str>,
}

/// The command line and the user's settings, as one account of how the
/// program is to be set up.
///
/// It is asked for each thing in the terms of whichever part of the program
/// the thing is for. The asking is cheap but for the fonts, which are
/// looked for and read, so only what the first shell is started with has
/// to be asked for before that shell is under way.
pub struct Setup {
    /// The program the command line asks for.
    program: Option<Shell>,
    /// The recording the command line asks to have played.
    recording: Option<PathBuf>,
    /// The name of the profile the command line asks the first tab to open
    /// with.
    asked: Option<String>,
    /// The directory the command line asks the first pane to start in, if
    /// it is one.
    directory: Option<PathBuf>,
    /// The config file the settings are from. `None` where the user named
    /// none and the platform has no place for one.
    file: Option<PathBuf>,
    settings: Settings,
    /// What was wrong with the file, and what of it could not be used.
    warnings: Vec<Warning>,
    /// What there is to tell about the command line, or about what the
    /// first pane was started with, which is not a mistake of the file.
    notices: Vec<String>,
    /// The profiles of the file and the shells of the machine, until they
    /// are handed to the session.
    catalog: Catalog,
    /// The profile that new tabs open with, once it has been worked out.
    chosen: Option<Chosen>,
    /// The profile that the first pane is started with, once it has been
    /// worked out, and how far it has fallen back since.
    first: Option<Profile>,
    stage: Stage,
}

impl Setup {
    /// Reads the settings from the config file that the command line names,
    /// or else from the one at the platform's place for it.
    ///
    /// This cannot fail. Whatever is wrong with the file, down to there
    /// being none, there are settings to start with, and what was wrong is
    /// in [`Setup::problems`]. A file at the platform's place that is not
    /// there is nothing wrong; one that the command line names is.
    pub fn load(args: Args) -> Setup {
        Setup::read(args, config::default_path)
    }

    /// As [`Setup::load`], with `default_path` asked for the platform's
    /// place for the config file, if that comes to be needed.
    fn read(args: Args, default_path: impl FnOnce() -> Option<PathBuf>) -> Setup {
        let Args {
            config,
            play,
            profile,
            cwd,
            shell,
        } = args;
        let (file, (settings, mut warnings)) = match config {
            Some(named) => {
                let loaded = config::load_named(&named);
                (Some(named), loaded)
            }
            None => match default_path() {
                Some(usual) => {
                    let loaded = config::load(&usual);
                    (Some(usual), loaded)
                }
                None => (None, (Settings::default(), Vec::new())),
            },
        };
        let mut notices = Vec::new();
        let directory = cwd.and_then(|directory| match directory.is_dir() {
            true => Some(directory),
            false => {
                let message = format!("--cwd {}: not a folder; it is ignored", directory.display());
                notices.push(message);
                None
            }
        });
        let on_exit = on_exit(settings.shell.on_exit);
        let own = own_profiles(&settings.profiles, on_exit, &mut warnings);
        let detect = settings.shell.detect.then_some(profiles::detect as Detect);
        // The serial ports are found out with the shells, or not at all.
        let catalog = Catalog::new(own, detect, on_exit);
        let catalog = match detect {
            Some(_) => catalog.with_ports(profiles::serial_ports),
            None => catalog,
        };
        Setup {
            program: shell,
            recording: play,
            asked: profile,
            directory,
            file,
            settings,
            warnings,
            notices,
            catalog,
            chosen: None,
            first: None,
            stage: Stage::Default,
        }
    }

    /// The recording that the first pane is to play, in place of running a
    /// shell: the one the command line asks for, if it asks for one. Of
    /// what kind the file is, and whether it is there, is the pane's to
    /// find out and to tell.
    pub fn recording(&self) -> Option<&Path> {
        self.recording.as_deref()
    }

    /// What a tab is opened with when nothing else is asked for: the
    /// program that the command line asks for, or else the profile that
    /// `[shell] profile` names, or else the program that the settings name,
    /// or else the platform's shell.
    ///
    /// A name that no profile has is a warning on `shell.profile`, and the
    /// program of the settings is used.
    pub fn profile(&mut self) -> Profile {
        self.chosen().profile.clone()
    }

    fn chosen(&mut self) -> &Chosen {
        if self.chosen.is_none() {
            let chosen = self.choose();
            self.chosen = Some(chosen);
        }
        self.chosen
            .get_or_insert_with(|| unreachable!("it was just chosen"))
    }

    fn choose(&mut self) -> Chosen {
        let on_exit = on_exit(self.settings.shell.on_exit);
        if self.program.is_some() {
            return Chosen {
                profile: profile_of(self.shell(), on_exit),
                blame: None,
            };
        }
        if let Some(name) = self.settings.shell.profile.clone() {
            match self.catalog.find(&name) {
                Some(profile) => {
                    return Chosen {
                        profile,
                        blame: Some(SHELL_PROFILE),
                    };
                }
                None => {
                    let message =
                        format!("no profile is called {name:?}; the program is run instead");
                    self.warnings.push(warning(SHELL_PROFILE, message));
                }
            }
        }
        let blame = self
            .settings
            .shell
            .program
            .is_some()
            .then_some(SHELL_PROGRAM);
        Chosen {
            profile: profile_of(self.shell(), on_exit),
            blame,
        }
    }

    /// What the first tab is opened with: the profile that the command line
    /// names, or else the one that new tabs are opened with, in the
    /// directory that the command line names if it names one. A name that no
    /// profile has is a notice.
    pub fn first_profile(&mut self) -> Profile {
        if let Some(first) = &self.first {
            return first.clone();
        }
        let mut profile = None;
        if let Some(name) = self.asked.take() {
            profile = self.catalog.find(&name);
            match &profile {
                Some(_) => self.stage = Stage::Asked,
                None => {
                    let message =
                        format!("--profile: no profile is called {name:?}; the default is used");
                    self.notices.push(message);
                }
            }
        }
        let mut profile = profile.unwrap_or_else(|| self.profile());
        if let Some(directory) = &self.directory {
            profile.directory = Some(directory.clone());
        }
        self.first = Some(profile.clone());
        profile
    }

    /// What to start the first pane with in place of the profile that
    /// could not be started: `why` says so, for the user.
    ///
    /// What cannot be started is a mistake in what asked for it, and the
    /// next place is tried: the profile that the command line names gives
    /// way to the one that new tabs open with; that one, if the settings
    /// named it, to the platform's shell, with a warning on the key that
    /// named it. What is started instead is the profile of new tabs from
    /// then on: ask [`Setup::profile`] again.
    ///
    /// # Errors
    ///
    /// Returns `why` if there is nothing else to run: the program of the
    /// command line, and the platform's shell, have nothing behind them.
    pub fn start_failed(&mut self, why: String) -> Result<Profile, String> {
        let directory = self.directory.clone();
        let with_directory = |mut profile: Profile| {
            if directory.is_some() {
                profile.directory = directory;
            }
            profile
        };
        let blamed = self.chosen().blame;
        match self.stage {
            Stage::Asked => {
                self.notices
                    .push(format!("{why}; the default profile is used instead"));
                self.stage = Stage::Default;
                Ok(with_directory(self.profile()))
            }
            Stage::Default if blamed == Some(SHELL_PROFILE) => {
                let message = format!("{why}; the platform's shell is run instead");
                self.warnings.push(warning(SHELL_PROFILE, message));
                Ok(with_directory(self.use_platform_shell()))
            }
            Stage::Default => {
                let shell = self.fall_back(why)?;
                let on_exit = on_exit(self.settings.shell.on_exit);
                self.chosen = Some(Chosen {
                    profile: profile_of(shell, on_exit),
                    blame: None,
                });
                self.stage = Stage::Platform;
                Ok(with_directory(self.profile()))
            }
            Stage::Platform => Err(why),
        }
    }

    /// Makes the platform's shell what new tabs open with.
    fn use_platform_shell(&mut self) -> Profile {
        let on_exit = on_exit(self.settings.shell.on_exit);
        let profile = profile_of(Shell::platform_default(), on_exit);
        self.chosen = Some(Chosen {
            profile: profile.clone(),
            blame: None,
        });
        self.stage = Stage::Platform;
        profile
    }

    /// The profiles of the file and the shells of the machine, for the
    /// session to list: they are handed over, and ask for them once
    /// [`Setup::profile`] and [`Setup::first_profile`] have been asked.
    pub fn catalog(&mut self) -> Catalog {
        std::mem::take(&mut self.catalog)
    }

    /// The program to run in every pane: the one the command line asks for.
    /// Without that it is the one the settings name, with the arguments
    /// they give it, or the platform's shell with those arguments where
    /// they name none.
    pub fn shell(&self) -> Shell {
        if let Some(asked_for) = &self.program {
            return asked_for.clone();
        }
        let config::Shell { program, args, .. } = &self.settings.shell;
        let usual = || Shell::platform_default().program;
        Shell {
            program: program.as_ref().map_or_else(usual, Into::into),
            args: args.iter().map(Into::into).collect(),
            cwd: None,
            env: Vec::new(),
        }
    }

    /// What to run in place of the program of [`Setup::shell`], which could
    /// not be started: `why` says so, for the user.
    ///
    /// A program that the config file names and that cannot be run is a
    /// mistake in the file like any other. It becomes a warning, and the
    /// platform's shell is run instead, as it is where the file names no
    /// program, without the arguments that were for the other one.
    ///
    /// # Errors
    ///
    /// Returns `why` if the program was not the config file's: then there
    /// is nothing else to run.
    pub fn fall_back(&mut self, why: String) -> Result<Shell, String> {
        if self.program.is_some() || self.settings.shell.program.is_none() {
            return Err(why);
        }
        let message = format!("{why}; the platform's shell is run instead");
        self.warnings.push(warning(SHELL_PROGRAM, message));
        Ok(Shell::platform_default())
    }

    /// The grid a new window is sized for, in cells.
    pub fn grid(&self) -> Size {
        self.settings.grid
    }

    /// What the window is asked to be besides its size: docked to an edge
    /// of the screen or not, above the others, and how much of it shows.
    pub fn window_options(&self) -> WindowOptions {
        let window = &self.settings.window;
        let side = match window.dock {
            Dock::None => None,
            Dock::Top => Some(Side::Top),
            Dock::Bottom => Some(Side::Bottom),
            Dock::Left => Some(Side::Left),
            Dock::Right => Some(Side::Right),
        };
        WindowOptions {
            dock: side.map(|side| (side, window.dock_size)),
            always_on_top: window.always_on_top,
            opacity: window.opacity,
        }
    }

    /// Whether the window goes off the screen when it loses the keyboard.
    pub fn hide_on_focus_loss(&self) -> bool {
        self.settings.window.hide_on_focus_loss
    }

    /// The key press that shows and hides the window from whichever program
    /// has the keyboard: the one the settings name, if they name one that
    /// can be a hotkey. `None` where they name none, which is no mistake,
    /// and where what they name is not a key press in the notation of the
    /// key bindings, or is not one that can be taken from every other
    /// program, which is a warning.
    ///
    /// Ask once, and before [`Setup::problems`].
    pub fn global_hotkey(&mut self) -> Option<Hotkey> {
        let written = self.settings.window.global_hotkey.clone()?;
        let hotkey = written
            .parse::<KeyPress>()
            .map_err(|error| error.to_string())
            .and_then(|press| Hotkey::new(press.key(), press.mods()));
        match hotkey {
            Ok(hotkey) => Some(hotkey),
            Err(problem) => {
                let message = format!("{written:?}: {problem}; there is no global hotkey");
                self.warnings.push(warning(GLOBAL_HOTKEY, message));
                None
            }
        }
    }

    /// Notes that the hotkey of [`Setup::global_hotkey`] could not be
    /// registered, which `why` says, for the user. It becomes a warning, and
    /// there is no hotkey.
    pub fn hotkey_refused(&mut self, why: &str) {
        let written = self.settings.window.global_hotkey.as_deref().unwrap_or("");
        let message = format!("{written:?} cannot be a hotkey: {why}; there is none");
        self.warnings.push(warning(GLOBAL_HOTKEY, message));
    }

    /// How many lines that have scrolled off the top of its screen the
    /// terminal of each pane keeps.
    pub fn scrollback(&self) -> usize {
        self.settings.scrollback
    }

    /// The size of the terminals' text that a window starts with, in pixels
    /// per em on a display at 100% scale.
    pub fn font_px(&self) -> f32 {
        self.settings.font.size
    }

    /// The keys that the labels of hint mode are made of, the ones to use
    /// first coming first.
    pub fn hint_alphabet(&self) -> &str {
        &self.settings.hint_alphabet
    }

    /// The folder that recordings are written to and listed from: the one
    /// the settings name, or else the platform's place for them. `None`
    /// where the settings name none and the platform has no such place.
    /// Whether the folder is there is not looked into.
    pub fn recordings_dir(&self) -> Option<PathBuf> {
        let named = self.settings.recordings_dir.clone();
        named.or_else(config::default_recordings_dir)
    }

    /// The colours everything is drawn in.
    pub fn theme(&self) -> Theme {
        theme(&self.settings.colors)
    }

    /// The fonts all text is drawn in: those of the file the settings name.
    /// Where they name none, or it cannot be used, they are those of the
    /// family the settings name, and where there is none of that either,
    /// the platform's usual monospace family. What the settings name and
    /// cannot be used becomes a warning.
    ///
    /// The fonts are looked for and read here, which takes a millisecond or
    /// a few. Ask once: clones of what this returns share the files.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if it comes to the platform's usual
    /// fonts and none of them is installed.
    pub fn fonts(&mut self) -> Result<Fonts, String> {
        let config::Font { family, file, .. } = &self.settings.font;
        let (fonts, unused) = Fonts::find(file.as_deref(), family.as_deref());
        let UnusedFonts {
            file: file_unused,
            family: family_unused,
        } = unused;
        let usual = "the platform's monospace font is used instead";
        if let (Some(file), Some(reason)) = (file, file_unused) {
            // The family is next in line, if one is named and can be used.
            let family_used = family.is_some() && family_unused.is_none();
            let instead = if family_used {
                "the family is used instead"
            } else {
                usual
            };
            let message = format!("{}: {reason}; {instead}", file.display());
            self.warnings.push(warning(FONT_FILE, message));
        }
        if let (Some(family), Some(reason)) = (family, family_unused) {
            let message = format!("{family:?}: {reason}; {usual}");
            self.warnings.push(warning(FONT_FAMILY, message));
        }
        fonts.map_err(|error| format!("cannot find a font: {error}"))
    }

    /// The built-in key bindings with the changes that the settings make to
    /// them, as far as they can be made. A change becomes a warning and is
    /// left out, while the others are still made, when its keys are not
    /// valid notation, when they would be in the way of another binding or
    /// that one in theirs, and when keys to unbind are not bound.
    pub fn keymap(&mut self) -> Keymap {
        let mut keymap = Keymap::default();
        for change in &self.settings.keys {
            let Binding {
                mode,
                keys,
                command,
                ..
            } = change;
            let refused = match command {
                Some(command) => {
                    let bound = keymap.bind(*mode, keys, *command);
                    bound.err().map(|error| error.to_string())
                }
                None => match keymap.unbind(*mode, keys) {
                    Ok(Some(_)) => None,
                    Ok(None) => Some("these keys are not bound, so nothing is unbound".to_owned()),
                    Err(error) => Some(error.to_string()),
                },
            };
            if let Some(problem) = refused {
                self.warnings.push(Warning::binding(change, problem));
            }
        }
        keymap
    }

    /// What to tell the user about the config file: a first line that names
    /// the file, and then a line for each warning, in the order of the
    /// lines of the file they are about. No lines at all when there is
    /// nothing to tell.
    ///
    /// Ask last. Asking for the fonts and the keymap, and falling back to
    /// another shell, add warnings.
    pub fn problems(&self) -> Vec<String> {
        let mut told = Vec::new();
        if !self.warnings.is_empty() {
            told.push(match &self.file {
                Some(file) => format!("In the config file {}:", file.display()),
                None => "In the settings:".to_owned(),
            });
            // Those about the file as a whole have no line, and come first.
            let mut warnings: Vec<&Warning> = self.warnings.iter().collect();
            warnings.sort_by_key(|warning| warning.line);
            told.extend(warnings.into_iter().map(ToString::to_string));
        }
        // What is not about the file comes after it, under no heading.
        told.extend(self.notices.iter().cloned());
        told
    }
}

/// The profiles of the config file as profiles a pane can be started
/// with. One that cannot be is a warning, with the line it starts on, and
/// is left out. `on_exit` is what a profile that says nothing of it has.
fn own_profiles(
    wanted: &[config::Profile],
    on_exit: profiles::OnExit,
    warnings: &mut Vec<Warning>,
) -> Vec<Profile> {
    let mut made = Vec::new();
    for profile in wanted {
        match profile_from(profile, on_exit) {
            Ok(made_profile) => {
                if let Some(problem) = frame_said_twice(profile) {
                    warnings.push(Warning::profile(profile, problem));
                }
                made.push(made_profile);
            }
            Err(why) => {
                let problem = format!("{why}; the profile is ignored");
                warnings.push(Warning::profile(profile, problem));
            }
        }
    }
    made
}

/// What `wanted` says as a profile that can be started. The error says, for
/// the user, why not.
fn profile_from(wanted: &config::Profile, on_exit: profiles::OnExit) -> Result<Profile, String> {
    let run = match wanted.kind {
        config::Kind::Program => {
            let program = wanted.program.as_deref().unwrap_or_default();
            Run::Program {
                program: program.into(),
                args: wanted.args.iter().map(OsString::from).collect(),
            }
        }
        config::Kind::Ssh => {
            let ssh = &wanted.ssh;
            let ssh = Ssh {
                host: ssh.host.clone(),
                port: ssh.port,
                user: ssh.user.clone(),
                identity_file: ssh.identity_file.as_ref().map(PathBuf::from),
                jump_host: ssh.jump_host.clone(),
                local_forwards: ssh.local_forwards.clone(),
                remote_forwards: ssh.remote_forwards.clone(),
                dynamic_forwards: ssh.dynamic_forwards.clone(),
                agent_forwarding: ssh.agent_forwarding,
                x11: ssh.x11,
                keepalive: ssh.keepalive,
                args: wanted.args.clone(),
            };
            ssh.check()?;
            Run::Ssh(ssh)
        }
        config::Kind::Telnet => {
            let connection = &wanted.ssh;
            let mut telnet = Telnet::to(connection.host.clone());
            telnet.port = connection.port.unwrap_or(telnet.port);
            telnet.check()?;
            Run::Telnet(telnet)
        }
        config::Kind::Serial => Run::Serial(serial_from(&wanted.serial)?),
    };
    Ok(Profile {
        name: wanted.name.clone(),
        run,
        directory: wanted.directory.as_ref().map(PathBuf::from),
        env: wanted
            .env
            .iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
        tab_color: wanted.tab_color,
        color_scheme: wanted.color_scheme.clone(),
        on_exit: wanted.on_exit.map_or(on_exit, self::on_exit),
    })
}

/// The serial port that `wanted` says, as its words are read by the `serial`
/// module: a frame that is `frame`, or else the data bits, the parity and
/// the stop bits that are given, and what is not given is what most devices
/// have.
fn serial_from(wanted: &config::Serial) -> Result<profiles::Serial, String> {
    let mut serial = profiles::Serial::on(wanted.port.clone());
    let settings = &mut serial.settings;
    if let Some(baud) = wanted.baud {
        settings.baud = baud;
    }
    if let Some(frame) = &wanted.frame {
        *settings = settings.clone().with_frame(parsed(frame)?);
    } else {
        if let Some(bits) = &wanted.data_bits {
            settings.data_bits = parsed(bits)?;
        }
        if let Some(parity) = &wanted.parity {
            settings.parity = parsed(parity)?;
        }
        if let Some(bits) = &wanted.stop_bits {
            settings.stop_bits = parsed(bits)?;
        }
    }
    if let Some(flow) = &wanted.flow_control {
        settings.flow_control = parsed(flow)?;
    }
    if let Some(newline) = &wanted.input_newline {
        serial.input_newline = Some(parsed(newline)?);
    }
    if let Some(newline) = &wanted.output_newline {
        serial.output_newline = parsed(newline)?;
    }
    serial.local_echo = wanted.local_echo;
    serial.hex_output = wanted.hex_output;
    serial.check()?;
    Ok(serial)
}

/// `text` read as what a serial setting is, or why not.
fn parsed<T: std::str::FromStr>(text: &str) -> Result<T, String>
where
    T::Err: std::fmt::Display,
{
    text.parse().map_err(|error: T::Err| error.to_string())
}

/// What to warn of in `wanted`, a serial profile that has a `frame` and also
/// some of what the frame is made of: the frame is used, and the rest is not.
fn frame_said_twice(wanted: &config::Profile) -> Option<String> {
    let serial = &wanted.serial;
    let separate = serial.data_bits.is_some() || serial.parity.is_some() || serial.stop_bits.is_some();
    (wanted.kind == config::Kind::Serial && serial.frame.is_some() && separate).then(|| {
        "`frame` is given with `data_bits`, `parity` or `stop_bits`; the frame is used and the \
         others are not"
            .to_owned()
    })
}

/// What the settings say becomes of a pane, as the profiles say it.
fn on_exit(exit: config::OnExit) -> profiles::OnExit {
    match exit {
        config::OnExit::Close => profiles::OnExit::Close,
        config::OnExit::Keep => profiles::OnExit::Keep,
        config::OnExit::Auto => profiles::OnExit::Auto,
        config::OnExit::Reconnect => profiles::OnExit::Reconnect,
    }
}

/// A program, as a profile that has no name.
pub(super) fn profile_of(shell: Shell, on_exit: profiles::OnExit) -> Profile {
    Profile {
        directory: shell.cwd,
        env: shell.env,
        on_exit,
        ..Profile::program(shell.program, shell.args)
    }
}

/// A warning about the setting at `key` that names no line of the file: by
/// the time a setting is found out here not to be usable, where it was
/// written is no longer known.
fn warning(key: &str, message: String) -> Warning {
    Warning {
        line: None,
        key: key.to_owned(),
        message,
    }
}

/// The settings' colours as the theme that everything is drawn in.
fn theme(colors: &Colors) -> Theme {
    let rgb = |[red, green, blue]: config::Rgb| Rgb(red, green, blue);
    Theme {
        foreground: rgb(colors.foreground),
        background: rgb(colors.background),
        cursor: rgb(colors.cursor),
        ansi: colors.ansi.map(rgb),
        selection: rgb(colors.selection),
        search_match: rgb(colors.search_match),
        current_match: rgb(colors.current_match),
        hint: rgb(colors.hint),
        strip: rgb(colors.strip),
        strip_text: rgb(colors.strip_text),
        close_hover: rgb(colors.close_hover),
        separator: rgb(colors.separator),
        accent: rgb(colors.accent),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{env, fs, process};

    use ferterm_core::{Cell, Key, Mods, Terminal};

    use super::super::hints;
    use super::super::strip::tests::{font_file, usual_fonts};
    use super::*;
    use crate::command::{Command, Direction, Mode, Motion, ScrollAmount};
    use crate::input::{KeyPress, Outcome};
    use crate::render::{Canvas, Renderer};

    /// The file's reference, which users copy from.
    const EXAMPLE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/config.example.toml"
    ));

    /// A config file in the temporary folder that is gone when the test is
    /// over.
    struct TempFile(PathBuf);

    impl TempFile {
        /// A path that nothing else uses, with nothing there: not another
        /// call, whatever its `name`, and not another run of the tests.
        fn missing(name: &str) -> TempFile {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let number = COUNT.fetch_add(1, Ordering::Relaxed);
            let file = format!("ferterm-setup-{}-{number}-{name}.toml", process::id());
            TempFile(env::temp_dir().join(file))
        }

        fn holding(name: &str, text: &str) -> TempFile {
            let file = TempFile::missing(name);
            fs::write(&file.0, text).unwrap();
            file
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            // Some were never made.
            let _ = fs::remove_file(&self.0);
        }
    }

    /// No place for a config file, and a test that asks for it has failed.
    fn no_default() -> Option<PathBuf> {
        panic!("the platform's place for the file was asked for");
    }

    /// The setup of a program started with `--config` and a file that holds
    /// `text`. The name is for whoever finds such a file left behind.
    fn from_text(name: &str, text: &str) -> Setup {
        let file = TempFile::holding(name, text);
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        Setup::read(args, no_default)
    }

    /// The setup of a program started with no arguments where there is no
    /// config file at all.
    fn without_a_file() -> Setup {
        Setup::read(Args::default(), || None)
    }

    /// What `setup` has to tell the user, without the line that names the
    /// file.
    fn told(setup: &Setup) -> Vec<String> {
        let mut problems = setup.problems();
        if !problems.is_empty() {
            assert!(problems[0].starts_with("In the "), "{problems:?}");
            problems.remove(0);
        }
        problems
    }

    /// What typing `keys` comes to in `mode`: the outcome of the last
    /// press, the ones before it having been swallowed.
    fn typed(keymap: &mut Keymap, mode: Mode, keys: &str) -> Outcome {
        let mut outcome = Outcome::Unbound;
        for key in keys.split(' ') {
            let press: KeyPress = key.parse().unwrap();
            outcome = keymap.feed(mode, press);
        }
        outcome
    }

    fn runs(command: Command) -> Outcome {
        Outcome::Command(command)
    }

    fn program(program: &str, args: &[&str]) -> Shell {
        Shell {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
            env: Vec::new(),
        }
    }

    // Where the settings come from.

    #[test]
    fn without_a_config_file_the_program_is_as_it_was_before_it_read_one() {
        let mut setup = without_a_file();
        assert_eq!(setup.grid(), Size::new(100, 30));
        assert_eq!(setup.font_px(), 16.0);
        assert_eq!(setup.scrollback(), 10_000);
        assert_eq!(setup.shell(), Shell::platform_default());
        assert_eq!(setup.theme(), Theme::default());
        if let Some(usual) = usual_fonts() {
            assert!(look(&setup.fonts().unwrap()) == look(&usual));
        }

        // The built-in bindings: a few of them, and nothing besides.
        let mut keymap = setup.keymap();
        let to_normal = runs(Command::EnterMode(Mode::Normal));
        assert_eq!(
            typed(&mut keymap, Mode::Insert, "ctrl+shift+space"),
            to_normal
        );
        assert_eq!(typed(&mut keymap, Mode::Normal, "Z Z"), runs(Command::Quit));
        assert_eq!(
            typed(&mut keymap, Mode::Normal, "ctrl+x c"),
            Outcome::Unbound
        );
        assert_eq!(
            typed(&mut keymap, Mode::Insert, "ctrl+shift+t"),
            runs(Command::ChooseProfile)
        );

        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    /// The default is in the settings and in the core, which cannot see
    /// each other.
    #[test]
    fn the_default_scrollback_is_the_one_a_terminal_has_by_itself() {
        let size = Size::new(20, 5);
        let mut by_itself = Terminal::new(size);
        let mut set_up = Terminal::with_scrollback(size, without_a_file().scrollback());
        let output = b"line\r\n".repeat(10_100);
        by_itself.advance(&output);
        set_up.advance(&output);
        assert_eq!(by_itself.lines(), set_up.lines());
        assert_eq!(set_up.lines().count(), 10_000 + 5);
    }

    /// This default too is in two modules that cannot see each other: the
    /// settings, and the hints that fall back on theirs.
    #[test]
    fn the_default_hint_alphabet_is_the_one_hints_have_by_themselves() {
        assert_eq!(without_a_file().hint_alphabet(), hints::ALPHABET);
    }

    #[test]
    fn the_hint_alphabet_is_the_files_unless_it_is_not_one() {
        let setup = from_text("alphabet", "[hints]\nalphabet = \"jfkdls\"\n");
        assert_eq!(setup.hint_alphabet(), "jfkdls");
        assert_eq!(setup.problems(), [] as [&str; 0]);

        let setup = from_text("no-alphabet", "[hints]\nalphabet = \"jj\"\n");
        assert_eq!(setup.hint_alphabet(), hints::ALPHABET);
        assert_eq!(
            told(&setup),
            [
                "line 2: hints.alphabet: expected a string of 2 to 64 different characters, none \
              of them a blank, found \"jj\"; the default is used"
            ]
        );
    }

    // The window.

    #[test]
    fn a_window_that_is_asked_nothing_is_a_plain_one() {
        let mut setup = without_a_file();
        assert_eq!(setup.window_options(), WindowOptions::default());
        assert!(!setup.hide_on_focus_loss());
        // Nothing is taken from other programs unless it is asked for.
        assert_eq!(setup.global_hotkey(), None);
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    #[test]
    fn the_window_is_docked_to_the_side_the_file_names_and_as_big_as_it_says() {
        for (name, side) in [
            ("top", Side::Top),
            ("bottom", Side::Bottom),
            ("left", Side::Left),
            ("right", Side::Right),
        ] {
            let text = format!("[window]\ndock = \"{name}\"\ndock_size = 0.3\n");
            let setup = from_text("dock", &text);
            assert_eq!(setup.window_options().dock, Some((side, 0.3)), "{name}");
            assert_eq!(setup.problems(), [] as [&str; 0]);
        }
        // Half of the screen is what a docked window takes without a size.
        let setup = from_text("dock-size", "[window]\ndock = \"top\"\n");
        assert_eq!(setup.window_options().dock, Some((Side::Top, 0.5)));
        // A size without a side is a size for no side.
        let setup = from_text("no-dock", "[window]\ndock_size = 0.3\n");
        assert_eq!(setup.window_options().dock, None);
        assert_eq!(
            from_text("none", "[window]\ndock = \"none\"\n").window_options(),
            WindowOptions::default()
        );
    }

    #[test]
    fn the_window_is_above_the_others_see_through_and_hidden_as_the_file_says() {
        let text = "[window]\nalways_on_top = true\nopacity = 0.7\nhide_on_focus_loss = true\n";
        let setup = from_text("look", text);
        let options = setup.window_options();
        assert!(options.always_on_top);
        assert_eq!(options.opacity, 0.7);
        assert_eq!(options.dock, None);
        assert!(setup.hide_on_focus_loss());
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    fn hotkey(key: Key, mods: Mods) -> Option<Hotkey> {
        Some(Hotkey::new(key, mods).unwrap())
    }

    #[test]
    fn a_hotkey_is_written_as_the_keys_of_a_binding_are() {
        let ctrl_alt = Mods::CTRL | Mods::ALT;
        for (written, expected) in [
            ("ctrl+`", hotkey(Key::Char('`'), Mods::CTRL)),
            ("super+f12", hotkey(Key::F(12), Mods::SUPER)),
            ("ctrl+alt+t", hotkey(Key::Char('t'), ctrl_alt)),
            ("alt+ctrl+t", hotkey(Key::Char('t'), ctrl_alt)),
            ("ctrl+shift+n", hotkey(Key::Char('N'), Mods::CTRL)),
            ("f9", hotkey(Key::F(9), Mods::empty())),
            ("ctrl+space", hotkey(Key::Char(' '), Mods::CTRL)),
        ] {
            let text = format!("[window]\nglobal_hotkey = \"{written}\"\n");
            let mut setup = from_text("hotkey", &text);
            assert_eq!(setup.global_hotkey(), expected, "{written}");
            assert_eq!(setup.problems(), [] as [&str; 0], "{written}");
        }
    }

    #[test]
    fn a_hotkey_that_is_empty_is_none_and_no_warning() {
        let mut setup = from_text("no-hotkey", "[window]\nglobal_hotkey = \"\"\n");
        assert_eq!(setup.global_hotkey(), None);
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    #[test]
    fn a_hotkey_that_is_no_key_press_is_a_warning_and_there_is_none() {
        let cases = [
            (
                "ctrl+foo",
                "window.global_hotkey: \"ctrl+foo\": unknown key `foo`: expected a key name \
                 such as `enter` or a single character, after any of `ctrl+`, `shift+`, \
                 `alt+`, `super+`, all in lower case; there is no global hotkey",
            ),
            (
                "ctrl+a b",
                "window.global_hotkey: \"ctrl+a b\": unknown key `a b`: expected a key name \
                 such as `enter` or a single character, after any of `ctrl+`, `shift+`, \
                 `alt+`, `super+`, all in lower case; there is no global hotkey",
            ),
            (
                "g",
                "window.global_hotkey: \"g\": `g` would be taken from every program for the \
                 typing of it: put ctrl+, alt+ or super+ in front of it; there is no global \
                 hotkey",
            ),
            (
                "shift+tab",
                "window.global_hotkey: \"shift+tab\": `tab` would be taken from every \
                 program for the typing of it: put ctrl+, alt+ or super+ in front of it; there \
                 is no global hotkey",
            ),
            (
                "ctrl+é",
                "window.global_hotkey: \"ctrl+é\": `é` is not a key that can be a hotkey; \
                 there is no global hotkey",
            ),
        ];
        for (written, warning) in cases {
            let text = format!("[window]\nglobal_hotkey = \"{written}\"\n");
            let mut setup = from_text("bad-hotkey", &text);
            assert_eq!(setup.global_hotkey(), None, "{written}");
            assert_eq!(told(&setup), [warning], "{written}");
        }
    }

    #[test]
    fn a_hotkey_that_another_program_has_is_a_warning_and_there_is_none() {
        let mut setup = from_text("taken", "[window]\nglobal_hotkey = \"ctrl+`\"\n");
        assert!(setup.global_hotkey().is_some());
        assert_eq!(told(&setup), [] as [&str; 0]);
        setup.hotkey_refused("another program has taken it");
        assert_eq!(
            told(&setup),
            [
                "window.global_hotkey: \"ctrl+`\" cannot be a hotkey: another program has \
              taken it; there is none"
            ]
        );
    }

    #[test]
    fn the_recording_to_play_is_the_command_lines_and_there_is_none_without() {
        assert_eq!(without_a_file().recording(), None);
        assert_eq!(from_text("no-recording", "").recording(), None);
        // Wherever the file is, and whatever the settings say of a folder.
        let args = Args {
            play: Some(PathBuf::from(r"D:\elsewhere\demo.cast")),
            ..Args::default()
        };
        let setup = Setup::read(args, || None);
        let asked_for = Path::new(r"D:\elsewhere\demo.cast");
        assert_eq!(setup.recording(), Some(asked_for));
        // The shell is what it is without: the panes opened later run it.
        assert_eq!(setup.shell(), Shell::platform_default());
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    #[test]
    fn the_recordings_are_in_the_folder_the_file_names_or_else_the_platforms() {
        let setup = from_text("recordings", "[recordings]\ndirectory = 'D:\\Casts'\n");
        assert_eq!(setup.recordings_dir(), Some(PathBuf::from(r"D:\Casts")));
        assert_eq!(setup.problems(), [] as [&str; 0]);

        // Asking for the platform's place reads the environment and
        // nothing else: no folder is looked at or made.
        let usual = config::default_recordings_dir();
        assert_eq!(without_a_file().recordings_dir(), usual);
        let setup = from_text("no-recordings", "[recordings]\ndirectory = 7\n");
        assert_eq!(setup.recordings_dir(), usual);
        assert_eq!(
            told(&setup),
            ["line 2: recordings.directory: expected a string, found 7; the default is used"]
        );
    }

    #[test]
    fn the_settings_are_read_from_the_file_the_command_line_names() {
        let named = TempFile::holding("named", "[window]\ncolumns = 80\nrows = 24\n");
        let usual = TempFile::holding("usual-unread", "[window]\ncolumns = 132\n");
        let args = Args {
            config: Some(named.0.clone()),
            ..Args::default()
        };
        // The platform's place is not even asked for.
        let setup = Setup::read(args.clone(), no_default);
        assert_eq!(setup.grid(), Size::new(80, 24));
        assert_eq!(setup.problems(), [] as [&str; 0]);
        let setup = Setup::read(args, || Some(usual.0.clone()));
        assert_eq!(setup.grid(), Size::new(80, 24));
    }

    #[test]
    fn without_a_named_file_the_settings_are_read_from_the_platforms_place() {
        let usual = TempFile::holding("usual", "[window]\ncolumns = 132\n[font]\nsiez = 3\n");
        let setup = Setup::read(Args::default(), || Some(usual.0.clone()));
        assert_eq!(setup.grid(), Size::new(132, 30));
        let about = format!("In the config file {}:", usual.0.display());
        let unknown = "line 4: font.siez: unknown key, ignored; did you mean `size`?";
        assert_eq!(setup.problems(), [about.as_str(), unknown]);
    }

    #[test]
    fn a_file_that_is_not_there_is_worth_a_warning_only_if_it_was_named() {
        let missing = TempFile::missing("not-there");
        let setup = Setup::read(Args::default(), || Some(missing.0.clone()));
        assert_eq!(setup.problems(), [] as [&str; 0]);
        assert_eq!(setup.grid(), Size::new(100, 30));

        let args = Args {
            config: Some(missing.0.clone()),
            ..Args::default()
        };
        let setup = Setup::read(args, no_default);
        let about = format!("In the config file {}:", missing.0.display());
        let none = format!(
            "there is no file {}; the defaults are used",
            missing.0.display()
        );
        assert_eq!(setup.problems(), [about, none]);
        assert_eq!(setup.grid(), Size::new(100, 30));
        assert_eq!(setup.theme(), Theme::default());
    }

    // The example file.

    #[test]
    fn the_example_file_sets_the_program_up_as_no_file_does() {
        let mut setup = from_text("example", EXAMPLE);
        let mut plain = without_a_file();
        assert_eq!(setup.settings, plain.settings);
        assert_eq!(setup.grid(), plain.grid());
        assert_eq!(setup.font_px(), plain.font_px());
        assert_eq!(setup.scrollback(), plain.scrollback());
        assert_eq!(setup.hint_alphabet(), plain.hint_alphabet());
        assert_eq!(setup.shell(), plain.shell());
        assert_eq!(setup.theme(), Theme::default());
        if let (Ok(fonts), Ok(plain)) = (setup.fonts(), plain.fonts()) {
            assert!(look(&fonts) == look(&plain));
        }
        setup.keymap();
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    /// The example with the bindings it shows commented out, under each
    /// table of bindings, made real.
    fn example_with_its_bindings() -> String {
        // `# "keys" = "command"` at the start of a line, and no other
        // comment.
        let binding = |line: &'static str| {
            let shown = line.strip_prefix("# ")?;
            (shown.starts_with('"') && shown.contains("\" = \"")).then_some(shown)
        };
        let lines = EXAMPLE.lines().map(|line| binding(line).unwrap_or(line));
        lines.collect::<Vec<&str>>().join("\n")
    }

    #[test]
    fn the_bindings_the_example_shows_change_the_built_in_ones_without_a_warning() {
        let mut setup = from_text("example-bindings", &example_with_its_bindings());
        assert_eq!(setup.settings.keys.len(), 6);
        let mut keymap = setup.keymap();
        assert_eq!(setup.problems(), [] as [&str; 0]);

        let mut usual = Keymap::default();
        // Each is new, or takes the place of what the keys did before.
        let changes = [
            (Mode::Insert, "ctrl+shift+t", Some(Command::NewTab)),
            (Mode::Insert, "alt+h", None),
            (Mode::Insert, "ctrl+w", None),
            (Mode::Normal, "ctrl+x c", Some(Command::ClosePane)),
            (Mode::Normal, "Z Z", None),
            (
                Mode::Visual,
                "ctrl+j",
                Some(Command::ScrollDown(ScrollAmount::Line)),
            ),
        ];
        for (mode, keys, command) in changes {
            let expected = command.map_or(Outcome::Unbound, Outcome::Command);
            assert_eq!(typed(&mut keymap, mode, keys), expected, "`{keys}`");
            assert_ne!(typed(&mut usual, mode, keys), expected, "`{keys}`");
        }
        // The built-in ones around them are as they were.
        assert_eq!(
            typed(&mut keymap, Mode::Normal, "ctrl+shift+w"),
            runs(Command::ClosePane)
        );
        assert_eq!(
            typed(&mut keymap, Mode::Normal, "g g"),
            typed(&mut usual, Mode::Normal, "g g")
        );
        // And a key that one mode has given back is still bound in the
        // others.
        let to_the_left = runs(Command::FocusPane(Direction::Left));
        assert_eq!(typed(&mut keymap, Mode::Normal, "alt+h"), to_the_left);
        assert_eq!(
            typed(&mut keymap, Mode::Normal, "ctrl+w"),
            runs(Command::CloseTab)
        );
    }

    /// What the example says about key bindings, tried on the keymap.
    #[test]
    fn the_built_in_bindings_take_changes_as_the_example_file_says() {
        // "FerTerm comes with bindings for every command."
        let listed = EXAMPLE
            .lines()
            .skip_while(|line| *line != "# The commands:")
            .skip(2)
            .map_while(|line| line.strip_prefix("#   "))
            .flat_map(str::split_whitespace);
        assert_eq!(listed.count(), Command::ALL.len());

        // "g" and "g g" cannot both be bound. To bind "g" in normal mode,
        // unbind what starts with it first ("g g", "g t" and "g T"), and
        // to bind "ctrl+w v" there, unbind "ctrl+w". The unbinding is done
        // before the binding, whatever order the lines are in.
        let mut refused = from_text("example-g", "[keys.normal]\n\"g\" = \"quit\"\n");
        let mut keymap = refused.keymap();
        assert_eq!(typed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        let problems = told(&refused);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with("line 2: keys.normal.g: `g` conflicts with the binding `g g`")
        );

        let text = "[keys.normal]\n\"g\" = \"quit\"\n\"g g\" = \"unbind\"\n\
                    \"g T\" = \"unbind\"\n\"g t\" = \"unbind\"\n";
        let mut freed = from_text("example-g-freed", text);
        let mut keymap = freed.keymap();
        assert_eq!(told(&freed), [] as [&str; 0]);
        assert_eq!(typed(&mut keymap, Mode::Normal, "g"), runs(Command::Quit));
        // "A binding that is wanted in two modes is written in both
        // tables": visual mode still has its own `g g`.
        assert_eq!(
            typed(&mut keymap, Mode::Visual, "g g"),
            runs(Command::Move(Motion::Top))
        );

        // The other way round: a sequence that starts with a key that is
        // bound. It is what a file has that was written when `ctrl+w`
        // started the keys for panes, and did not close a tab.
        let behind = "[keys.normal]\n\"ctrl+w v\" = \"split_right\"\n";
        let mut refused = from_text("example-ctrl-w", behind);
        let mut keymap = refused.keymap();
        let closes = runs(Command::CloseTab);
        assert_eq!(typed(&mut keymap, Mode::Normal, "ctrl+w"), closes);
        assert_eq!(
            told(&refused),
            [
                "line 2: keys.normal.\"ctrl+w v\": `ctrl+w v` conflicts with the binding \
                 `ctrl+w`: one is the start of the other, so the longer one could never be reached"
            ]
        );

        let text = format!("{behind}\"ctrl+w\" = \"unbind\"\n");
        let mut freed = from_text("example-ctrl-w-freed", &text);
        let mut keymap = freed.keymap();
        assert_eq!(told(&freed), [] as [&str; 0]);
        let split = runs(Command::Split(Direction::Right));
        assert_eq!(typed(&mut keymap, Mode::Normal, "ctrl+w v"), split);
        // In the mode it was unbound in alone.
        assert_eq!(typed(&mut keymap, Mode::Visual, "ctrl+w"), closes);

        // Unbound keys "are not bound any more: in insert mode they go to
        // the shell again, in the other modes they do nothing".
        let text = "[keys.insert]\n\"ctrl+shift+v\" = \"unbind\"\n";
        let mut unbound = from_text("example-unbound", text);
        let mut keymap = unbound.keymap();
        assert_eq!(
            typed(&mut keymap, Mode::Insert, "ctrl+shift+v"),
            Outcome::Unbound
        );
        assert_eq!(told(&unbound), [] as [&str; 0]);
    }

    // Each setting.

    #[test]
    fn the_window_the_scrollback_and_the_font_size_are_the_files() {
        let text = "[window]\ncolumns = 80\nrows = 24\n[scrollback]\nlines = 0\n\
                    [font]\nsize = 21.5\n";
        let setup = from_text("sizes", text);
        assert_eq!(setup.grid(), Size::new(80, 24));
        assert_eq!(setup.scrollback(), 0);
        assert_eq!(setup.font_px(), 21.5);
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    /// The two lists of default colours are in two modules that cannot see
    /// each other.
    #[test]
    fn the_default_colours_are_the_default_theme() {
        assert_eq!(theme(&Colors::default()), Theme::default());
    }

    #[test]
    fn every_colour_reaches_its_place_in_the_theme() {
        // A colour for each, which says in its red which one it is.
        let colors = Colors {
            foreground: [1, 0, 0xF0],
            background: [2, 0, 0xF0],
            cursor: [3, 0, 0xF0],
            ansi: std::array::from_fn(|index| [100 + index as u8, 0, 0xF0]),
            selection: [4, 0, 0xF0],
            search_match: [5, 0, 0xF0],
            current_match: [6, 0, 0xF0],
            hint: [12, 0, 0xF0],
            strip: [7, 0, 0xF0],
            strip_text: [8, 0, 0xF0],
            close_hover: [9, 0, 0xF0],
            separator: [10, 0, 0xF0],
            accent: [11, 0, 0xF0],
        };
        let expected = Theme {
            foreground: Rgb(1, 0, 0xF0),
            background: Rgb(2, 0, 0xF0),
            cursor: Rgb(3, 0, 0xF0),
            ansi: std::array::from_fn(|index| Rgb(100 + index as u8, 0, 0xF0)),
            selection: Rgb(4, 0, 0xF0),
            search_match: Rgb(5, 0, 0xF0),
            current_match: Rgb(6, 0, 0xF0),
            hint: Rgb(12, 0, 0xF0),
            strip: Rgb(7, 0, 0xF0),
            strip_text: Rgb(8, 0, 0xF0),
            close_hover: Rgb(9, 0, 0xF0),
            separator: Rgb(10, 0, 0xF0),
            accent: Rgb(11, 0, 0xF0),
        };
        assert_eq!(theme(&colors), expected);
        // All three parts of a colour, each in its place.
        let colors = Colors {
            cursor: [0x12, 0x34, 0x56],
            ..Colors::default()
        };
        assert_eq!(theme(&colors).cursor, Rgb(0x12, 0x34, 0x56));
    }

    #[test]
    fn the_colours_of_the_file_are_the_theme() {
        let text = "[colors]\nbackground = \"#102030\"\naccent = \"#FF8000\"\n\
                    [colors.ansi]\nbright_blue = \"#0000FF\"\n";
        let theme = from_text("colours", text).theme();
        let mut ansi = Theme::default().ansi;
        ansi[12] = Rgb(0, 0, 0xFF);
        let expected = Theme {
            background: Rgb(0x10, 0x20, 0x30),
            accent: Rgb(0xFF, 0x80, 0),
            ansi,
            ..Theme::default()
        };
        assert_eq!(theme, expected);
    }

    #[test]
    fn the_shell_is_the_command_lines_before_the_files_before_the_platforms() {
        let text = "[shell]\nprogram = \"nu.exe\"\nargs = [\"--login\", \"-n\"]\n";
        let file = TempFile::holding("shell", text);
        let from = |shell: Option<Shell>| {
            let args = Args {
                config: Some(file.0.clone()),
                shell,
                ..Args::default()
            };
            Setup::read(args, no_default)
        };
        // The file's program with its arguments, in the directory the
        // terminal was started in.
        assert_eq!(from(None).shell(), program("nu.exe", &["--login", "-n"]));
        // The command line's, with none of the file's arguments.
        let asked_for = program("cmd.exe", &["/k", "ver"]);
        assert_eq!(from(Some(asked_for.clone())).shell(), asked_for);
        assert_eq!(from(Some(program("cmd.exe", &[]))).shell().args, [""; 0]);

        // Arguments without a program are for the platform's shell.
        let setup = from_text("shell-args", "[shell]\nargs = [\"-NoLogo\"]\n");
        let usual = Shell::platform_default();
        assert_eq!(setup.shell().program, usual.program);
        assert_eq!(setup.shell().args, ["-NoLogo"]);
        assert_eq!(setup.shell().cwd, None);
        // And an empty program is none.
        let setup = from_text("shell-empty", "[shell]\nprogram = \"\"\nargs = []\n");
        assert_eq!(setup.shell(), usual);
    }

    #[test]
    fn a_shell_of_the_file_that_cannot_be_started_gives_way_to_the_platforms() {
        let text = "[shell]\nprogram = \"nu.exe\"\nargs = [\"--login\"]\n";
        let why = "cannot start nu.exe: no such program";
        let mut setup = from_text("shell-fallback", text);
        assert_eq!(
            setup.fall_back(why.to_owned()),
            Ok(Shell::platform_default())
        );
        assert_eq!(
            told(&setup),
            [
                "shell.program: cannot start nu.exe: no such program; the platform's shell \
              is run instead"
            ]
        );

        // The command line's program has nothing behind it, and neither
        // has the platform's own shell.
        let file = TempFile::holding("shell-fallback-named", text);
        let args = Args {
            config: Some(file.0.clone()),
            shell: Some(program("no-such.exe", &[])),
            ..Args::default()
        };
        let mut asked_for = Setup::read(args, no_default);
        assert_eq!(asked_for.fall_back(why.to_owned()), Err(why.to_owned()));
        let mut plain = without_a_file();
        assert_eq!(plain.fall_back(why.to_owned()), Err(why.to_owned()));
        let mut only_args = from_text("shell-fallback-args", "[shell]\nargs = [\"-x\"]\n");
        assert_eq!(only_args.fall_back(why.to_owned()), Err(why.to_owned()));
        for setup in [&asked_for, &plain, &only_args] {
            assert_eq!(setup.problems(), [] as [&str; 0]);
        }
    }

    // Fonts.

    /// A family that Windows comes with, which is neither the platform's
    /// usual monospace one nor that of `font_file`.
    const FAMILY: &str = "Times New Roman";

    /// A family that no machine has.
    const NO_FAMILY: &str = "No Such Family Of FerTerm";

    /// What a few letters look like in `fonts`, with the size of a cell: by
    /// this two sets of fonts are found to be the same or told apart.
    fn look(fonts: &Fonts) -> Vec<u32> {
        let mut renderer = Renderer::new(fonts.clone(), 20.0, Theme::default()).unwrap();
        let cells: Vec<Cell> = "Sphinx".chars().map(letter).collect();
        let (cell_width, height) = renderer.cell_size();
        let width = cell_width * cells.len() as u32;
        let mut pixels = vec![0; (width * height) as usize];
        renderer.draw_cells(&mut Canvas::new(&mut pixels, width, height), 0, 0, &cells);
        pixels.extend([cell_width, height]);
        pixels
    }

    fn letter(ch: char) -> Cell {
        Cell {
            ch,
            ..Cell::default()
        }
    }

    /// The looks of the fonts that a test of them needs to compare with:
    /// the platform's usual ones, those of `font_file` and those of
    /// `FAMILY`. `None`, after saying why the calling test is skipped, on a
    /// machine that lacks any of them.
    fn known_looks() -> Option<[Vec<u32>; 3]> {
        let (usual, file) = (usual_fonts()?, font_file()?);
        let family = match Fonts::family(FAMILY) {
            Ok(family) => family,
            Err(error) => {
                eprintln!("skipped: {FAMILY}: {error}");
                return None;
            }
        };
        let looks = [usual, Fonts::from_file(&file).unwrap(), family];
        let [usual, file, family] = looks.each_ref().map(look);
        assert!(usual != file && file != family && usual != family);
        Some([usual, file, family])
    }

    /// The look of the fonts that a `[font]` table with these lines sets
    /// the program up with, and what the user is told about it.
    fn fonts_of(lines: &str) -> (Vec<u32>, Vec<String>) {
        let mut setup = from_text("fonts", &format!("[font]\n{lines}\n"));
        let fonts = setup.fonts().unwrap();
        (look(&fonts), told(&setup))
    }

    const USUAL_INSTEAD: &str = "; the platform's monospace font is used instead";

    #[test]
    fn the_fonts_are_those_of_the_file_or_else_of_the_family_of_the_settings() {
        let (Some([usual, of_file, of_family]), Some(file)) = (known_looks(), font_file()) else {
            return;
        };
        // A Windows path in single quotes, as the example says to write it.
        let file = format!("file = '{}'", file.display());
        let family = format!("family = \"{FAMILY}\"");
        let no_family = format!("family = \"{NO_FAMILY}\"");
        // Each with nothing to tell the user.
        let found = [
            (file.clone(), &of_file),
            (family.clone(), &of_family),
            // The file comes first, and the family is then not even looked
            // for.
            (format!("{family}\n{file}"), &of_file),
            (format!("{file}\n{no_family}"), &of_file),
            // Neither, which an empty name is too, leaves the platform's.
            (String::new(), &usual),
            ("family = \"\"\nfile = \"\"".to_owned(), &usual),
        ];
        for (lines, expected) in found {
            let (look, told) = fonts_of(&lines);
            assert!(look == *expected, "{lines}");
            assert_eq!(told, [] as [&str; 0], "{lines}");
        }
    }

    #[test]
    fn a_font_that_cannot_be_used_gives_way_to_the_next_in_line_with_a_warning() {
        let Some([usual, _, of_family]) = known_looks() else {
            return;
        };
        let missing = env::temp_dir().join("ferterm-setup-no-such-font.ttf");
        let not_a_font = TempFile::holding("not-a-font", "[font]\n");
        for path in [missing.as_path(), not_a_font.0.as_path()] {
            let file = format!("file = '{}'", path.display());
            let about_file = format!("font.file: {}: ", path.display());

            // Alone, a file gives way to the platform's fonts.
            let (look, told) = fonts_of(&file);
            assert!(look == usual);
            assert_eq!(told.len(), 1, "{told:?}");
            assert!(told[0].starts_with(&about_file), "{told:?}");
            assert!(told[0].ends_with(USUAL_INSTEAD), "{told:?}");

            // With a family that is installed, to that.
            let (look, told) = fonts_of(&format!("{file}\nfamily = \"{FAMILY}\""));
            assert!(look == of_family);
            assert_eq!(told.len(), 1, "{told:?}");
            assert!(told[0].starts_with(&about_file), "{told:?}");
            assert!(told[0].ends_with("; the family is used instead"));

            // And each of the two is told of when neither can be used.
            let (look, told) = fonts_of(&format!("family = \"{NO_FAMILY}\"\n{file}"));
            assert!(look == usual);
            assert_eq!(told.len(), 2, "{told:?}");
            assert!(told.iter().all(|line| line.ends_with(USUAL_INSTEAD)));
            assert!(told.iter().any(|line| line.starts_with(&about_file)));
        }

        let (look, told) = fonts_of(&format!("family = \"{NO_FAMILY}\"\nsize = 20"));
        assert!(look == usual);
        let expected = format!(
            "font.family: \"{NO_FAMILY}\": no font of that family is installed{USUAL_INSTEAD}"
        );
        assert_eq!(told, [expected]);
    }

    #[test]
    fn the_rest_of_the_font_table_applies_whatever_the_font() {
        let text = format!("[font]\nfamily = \"{NO_FAMILY}\"\nsize = 20\n");
        let mut setup = from_text("font-size", &text);
        if setup.fonts().is_err() {
            eprintln!("skipped: no font is installed");
            return;
        }
        assert_eq!(setup.font_px(), 20.0);
        assert_eq!(told(&setup).len(), 1);
    }

    /// The keys that the warnings made here name are the ones the file's
    /// own warnings name: a value that no key takes gets one of those.
    #[test]
    fn the_keys_named_here_are_keys_of_the_file() {
        let text = "[font]\nfamily = 1\nfile = 2\n[shell]\nprogram = 3\n";
        let file = TempFile::holding("key-names", text);
        let (_, warnings) = config::load(&file.0);
        let named: Vec<&str> = warnings
            .iter()
            .map(|warning| warning.key.as_str())
            .collect();
        assert_eq!(named, [FONT_FAMILY, FONT_FILE, SHELL_PROGRAM]);
    }

    // Key bindings.

    #[test]
    fn the_bindings_of_the_file_are_made_on_top_of_the_built_in_ones() {
        let text = "[keys.insert]\n\"ctrl+shift+t\" = \"new_tab\"\n\"ctrl+shift+space\" = \"unbind\"\n\
                    \"f2\" = \"enter_normal\"\n\
                    [keys.normal]\n\"Z\" = \"close_pane\"\n\"Z Z\" = \"unbind\"\n\
                    \"j\" = \"move_up\"\n";
        let mut setup = from_text("bindings", text);
        let mut keymap = setup.keymap();
        assert_eq!(setup.problems(), [] as [&str; 0]);

        let to_normal = runs(Command::EnterMode(Mode::Normal));
        assert_eq!(
            typed(&mut keymap, Mode::Insert, "ctrl+shift+t"),
            runs(Command::NewTab)
        );
        assert_eq!(
            typed(&mut keymap, Mode::Insert, "ctrl+shift+space"),
            Outcome::Unbound
        );
        assert_eq!(typed(&mut keymap, Mode::Insert, "f2"), to_normal);
        // A prefix that the unbinding has freed is bound by itself.
        assert_eq!(
            typed(&mut keymap, Mode::Normal, "Z"),
            runs(Command::ClosePane)
        );
        // A key that was bound runs the other command.
        let up = runs(Command::Move(Motion::Up));
        assert_eq!(typed(&mut keymap, Mode::Normal, "j"), up);
        // In the mode it was written for alone, and the rest is as it was.
        let down = runs(Command::Move(Motion::Down));
        assert_eq!(typed(&mut keymap, Mode::Visual, "j"), down);
        let top = runs(Command::Move(Motion::Top));
        assert_eq!(typed(&mut keymap, Mode::Normal, "g g"), top);
        assert_eq!(
            typed(&mut keymap, Mode::Insert, "ctrl+shift+v"),
            runs(Command::Paste)
        );
    }

    #[test]
    fn a_binding_the_keymap_refuses_is_a_warning_and_the_others_are_made() {
        let text = "[keys.normal]\n\
                    \"g\" = \"quit\"\n\
                    \"x nope\" = \"quit\"\n\
                    \"shift+1\" = \"unbind\"\n\
                    \"q\" = \"unbind\"\n\
                    \"Z\" = \"unbind\"\n\
                    \"Z Z Z\" = \"new_tab\"\n\
                    \"x\" = \"quit\"\n\
                    [keys.visual]\n\
                    \"\" = \"yank\"\n\
                    \"Y\" = \"yank\"\n";
        let mut setup = from_text("refused", text);
        let mut keymap = setup.keymap();

        let told = told(&setup);
        let starts = [
            "line 2: keys.normal.g: `g` conflicts with the binding `g g`: one is the start",
            "line 3: keys.normal.\"x nope\": unknown key `nope`: expected a key name",
            "line 4: keys.normal.\"shift+1\": `shift+1` depends on the keyboard layout",
            "line 5: keys.normal.q: these keys are not bound, so nothing is unbound",
            "line 6: keys.normal.Z: these keys are not bound, so nothing is unbound",
            "line 7: keys.normal.\"Z Z Z\": `Z Z Z` conflicts with the binding `Z Z`",
            "line 10: keys.visual.\"\": no key given",
        ];
        assert_eq!(told.len(), starts.len(), "{told:#?}");
        for (line, start) in told.iter().zip(starts) {
            assert!(line.starts_with(start), "{line}");
        }

        // Nothing of a refused one is left behind, and the ones around
        // them are made.
        assert_eq!(typed(&mut keymap, Mode::Normal, "x"), runs(Command::Quit));
        assert_eq!(typed(&mut keymap, Mode::Visual, "Y"), runs(Command::Yank));
        let top = runs(Command::Move(Motion::Top));
        assert_eq!(typed(&mut keymap, Mode::Normal, "g g"), top);
        assert_eq!(typed(&mut keymap, Mode::Normal, "Z Z"), runs(Command::Quit));
    }

    // What the user is told.

    #[test]
    fn the_problems_are_the_files_and_those_found_here_in_the_order_of_its_lines() {
        let font = Path::new("no-such-font-for-ferterm.ttf");
        let text = format!(
            "[keys.normal]\n\"g\" = \"quit\"\n\"q\" = \"unbind\"\n\
             [font]\nsiez = 3\nfile = '{}'\nfamily = \"{NO_FAMILY}\"\n[colours]\n",
            font.display()
        );
        let file = TempFile::holding("problems", &text);
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let mut setup = Setup::read(args, no_default);
        // Asked in another order than the file has them. Whether there is
        // a font at all in the end is not what this is about.
        let _ = setup.fonts();
        setup.keymap();
        let problems = setup.problems();
        let starts = [
            format!("In the config file {}:", file.0.display()),
            "font.file: no-such-font-for-ferterm.ttf: ".to_owned(),
            format!("font.family: \"{NO_FAMILY}\": no font of that family is installed"),
            "line 2: keys.normal.g: `g` conflicts".to_owned(),
            "line 3: keys.normal.q: these keys are not bound".to_owned(),
            "line 5: font.siez: unknown key".to_owned(),
            "line 8: colours: unknown table".to_owned(),
        ];
        assert_eq!(problems.len(), starts.len(), "{problems:#?}");
        for (line, start) in problems.iter().zip(&starts) {
            assert!(line.starts_with(start), "{line}");
        }
        assert_eq!(problems[0], starts[0]);
        // One line each, whatever is in them.
        assert!(problems.iter().all(|line| !line.contains('\n')));
    }

    // Profiles.

    /// The setup of a program started with `args` and a file that holds
    /// `text`. The shells of the machine are not looked for, and so are not
    /// among the profiles whatever the machine has.
    fn with_profiles(name: &str, text: &str, args: Args) -> Setup {
        let file = TempFile::holding(name, &format!("[shell]\ndetect = false\n{text}"));
        let args = Args {
            config: Some(file.0.clone()),
            ..args
        };
        Setup::read(args, no_default)
    }

    /// A `[[profiles]]` table for a program that is called `name`.
    fn table(name: &str, program: &str) -> String {
        format!("[[profiles]]\nname = \"{name}\"\nprogram = \"{program}\"\n")
    }

    fn named(setup: &mut Setup, name: &str) -> Option<Profile> {
        setup.catalog.find(name)
    }

    #[test]
    fn without_a_file_new_tabs_open_with_the_platforms_shell_and_nothing_is_said() {
        let mut setup = without_a_file();
        let usual = profile_of(Shell::platform_default(), profiles::OnExit::Auto);
        assert_eq!(setup.profile(), usual);
        assert_eq!(setup.first_profile(), usual);
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    #[test]
    fn the_profiles_of_the_file_are_what_the_catalog_lists_and_are_handed_over_once() {
        let text = format!("{}{}", table("Work", "nu.exe"), table("Home", "zsh.exe"));
        let mut setup = with_profiles("catalog", &text, Args::default());
        let mut catalog = setup.catalog();
        let names: Vec<String> = catalog.list().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Work", "Home"]);
        // What is left has nothing in it.
        assert!(setup.catalog().list().is_empty());
        assert_eq!(told(&setup), [] as [&str; 0]);
    }

    #[test]
    fn a_profile_of_the_file_is_a_profile_a_pane_can_be_started_with() {
        let text = r##"
[[profiles]]
name = "Dev"
program = "nu.exe"
args = ["-l", "-c", "a b"]
directory = "C:\\src"
env = { A = "1" }
tab_color = "#112233"
color_scheme = "Night"
on_exit = "keep"

[[profiles]]
name = "Server"
type = "ssh"
host = "example.com"
port = 2222
user = "me"
identity_file = "C:\\keys\\id"
jump_host = "bastion"
local_forwards = ["8080:localhost:80"]
agent_forwarding = true
keepalive = 30
args = ["-v"]
"##;
        let mut setup = with_profiles("converted", text, Args::default());
        assert_eq!(told(&setup), [] as [&str; 0]);

        let dev = named(&mut setup, "dev").unwrap();
        assert_eq!(dev.name, "Dev");
        assert_eq!(
            dev.run,
            Run::Program {
                program: "nu.exe".into(),
                args: ["-l", "-c", "a b"].map(OsString::from).to_vec(),
            }
        );
        assert_eq!(dev.directory, Some(PathBuf::from("C:\\src")));
        assert_eq!(dev.env, [("A".into(), "1".into())]);
        assert_eq!(dev.tab_color, Some([0x11, 0x22, 0x33]));
        assert_eq!(dev.color_scheme.as_deref(), Some("Night"));
        assert_eq!(dev.on_exit, profiles::OnExit::Keep);

        let server = named(&mut setup, "Server").unwrap();
        let Run::Ssh(ssh) = &server.run else {
            panic!("{server:?}");
        };
        assert_eq!(
            ssh.command_line(),
            [
                "-p",
                "2222",
                "-i",
                "C:\\keys\\id",
                "-J",
                "bastion",
                "-L",
                "8080:localhost:80",
                "-A",
                "-o",
                "ServerAliveInterval=30",
                "-v",
                "--",
                "me@example.com"
            ]
        );
        // What is not said is what the settings say for them all.
        assert_eq!(server.on_exit, profiles::OnExit::Auto);
    }

    #[test]
    fn the_exit_the_settings_have_is_the_one_of_a_profile_that_says_nothing_of_it() {
        let text = format!(
            "{}[[profiles]]\nname = \"Closes\"\nprogram = \"a.exe\"\non_exit = \"close\"\n",
            table("Says nothing", "b.exe")
        );
        let mut setup = with_profiles(
            "on-exit",
            &format!("on_exit = \"reconnect\"\n{text}"),
            Args::default(),
        );
        // `[shell]` came first in the text of the helper, and has `on_exit`
        // twice there if the helper's table were closed: it is one table.
        assert_eq!(told(&setup), [] as [&str; 0]);
        assert_eq!(
            named(&mut setup, "Says nothing").unwrap().on_exit,
            profiles::OnExit::Reconnect
        );
        assert_eq!(
            named(&mut setup, "Closes").unwrap().on_exit,
            profiles::OnExit::Close
        );
        // And what new tabs open with, and a connection made of what is typed.
        assert_eq!(setup.profile().on_exit, profiles::OnExit::Reconnect);
        let ssh = Ssh::to("host");
        assert_eq!(
            setup.catalog.connect(Run::Ssh(ssh)).on_exit,
            profiles::OnExit::Reconnect
        );
    }

    #[test]
    fn a_profile_that_cannot_be_used_is_a_warning_with_its_line_and_is_left_out() {
        let text = format!(
            "{}[[profiles]]\nname = \"Bad\"\ntype = \"ssh\"\nhost = \"-oProxyCommand=x\"\n{}",
            table("Good", "a.exe"),
            table("Fine", "b.exe")
        );
        let mut setup = with_profiles("bad-host", &text, Args::default());
        let said = told(&setup);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with("line "), "{said:?}");
        assert!(said[0].contains("profile \"Bad\""), "{said:?}");
        assert!(said[0].ends_with("; the profile is ignored"), "{said:?}");
        assert!(named(&mut setup, "Bad").is_none());
        assert!(named(&mut setup, "Good").is_some() && named(&mut setup, "Fine").is_some());
    }

    #[test]
    fn the_profile_the_settings_name_is_what_new_tabs_open_with() {
        let text = format!("profile = \"WORK\"\n{}", table("Work", "nu.exe"));
        let mut setup = with_profiles("shell-profile", &text, Args::default());
        let profile = setup.profile();
        assert_eq!(profile.name, "Work");
        assert_eq!(
            profile.run,
            Run::Program {
                program: "nu.exe".into(),
                args: Vec::new()
            }
        );
        assert_eq!(told(&setup), [] as [&str; 0]);
        // The first tab too, if nothing else is asked for it.
        assert_eq!(setup.first_profile(), profile);
    }

    #[test]
    fn a_profile_that_is_named_and_not_there_is_a_warning_and_the_program_of_the_settings_runs() {
        let mut setup = with_profiles(
            "shell-profile-unknown",
            "profile = \"Nope\"\nprogram = \"nu.exe\"\n",
            Args::default(),
        );
        let profile = setup.profile();
        assert_eq!(
            profile.run,
            Run::Program {
                program: "nu.exe".into(),
                args: Vec::new()
            }
        );
        assert_eq!(
            told(&setup),
            ["shell.profile: no profile is called \"Nope\"; the program is run instead"]
        );
        // Said once, however many times it is asked.
        setup.profile();
        assert_eq!(told(&setup).len(), 1);
    }

    #[test]
    fn the_program_of_the_command_line_is_what_every_tab_opens_with_before_any_profile() {
        let args = Args {
            shell: Some(program("cmd.exe", &["/k", "ver"])),
            profile: Some("Work".to_owned()),
            ..Args::default()
        };
        let text = format!("profile = \"Work\"\n{}", table("Work", "nu.exe"));
        let mut setup = with_profiles("dash-e", &text, args);
        let profile = setup.profile();
        assert_eq!(
            profile.run,
            Run::Program {
                program: "cmd.exe".into(),
                args: ["/k", "ver"].map(OsString::from).to_vec()
            }
        );
        // `--profile` is for the first tab, and a profile of that name is
        // there.
        assert_eq!(setup.first_profile().name, "Work");
        assert_eq!(told(&setup), [] as [&str; 0]);
    }

    #[test]
    fn dash_dash_profile_is_the_profile_of_the_first_tab_alone() {
        let args = Args {
            profile: Some("home".to_owned()),
            ..Args::default()
        };
        let text = format!("{}{}", table("Work", "a.exe"), table("Home", "b.exe"));
        let mut setup = with_profiles("dash-profile", &text, args);
        assert_eq!(setup.first_profile().name, "Home");
        assert_eq!(setup.profile().name, "");
        assert_eq!(told(&setup), [] as [&str; 0]);
    }

    #[test]
    fn dash_dash_profile_with_a_name_that_no_profile_has_is_a_notice_and_the_default() {
        let args = Args {
            profile: Some("Nope".to_owned()),
            ..Args::default()
        };
        let mut setup = with_profiles("dash-profile-unknown", &table("Work", "a.exe"), args);
        assert_eq!(setup.first_profile(), setup.profile());
        // Not about the file, so no line says that it is.
        assert_eq!(
            setup.problems(),
            ["--profile: no profile is called \"Nope\"; the default is used"]
        );
    }

    #[test]
    fn dash_dash_cwd_is_where_the_first_pane_starts_and_no_other() {
        let dir = env::temp_dir();
        let args = Args {
            cwd: Some(dir.clone()),
            ..Args::default()
        };
        let mut setup = with_profiles("dash-cwd", &table("Work", "a.exe"), args);
        assert_eq!(setup.first_profile().directory, Some(dir.clone()));
        assert_eq!(setup.profile().directory, None);
        assert_eq!(setup.problems(), [] as [&str; 0]);

        // Over the directory the profile has.
        let args = Args {
            cwd: Some(dir.clone()),
            profile: Some("Work".to_owned()),
            ..Args::default()
        };
        let text = "[[profiles]]\nname = \"Work\"\nprogram = \"a.exe\"\ndirectory = \"C:\\\\x\"\n";
        let mut setup = with_profiles("dash-cwd-over", text, args);
        assert_eq!(setup.first_profile().directory, Some(dir));
    }

    #[test]
    fn dash_dash_cwd_that_is_not_a_folder_is_a_notice_and_is_ignored() {
        let file = TempFile::missing("not-a-folder");
        let args = Args {
            cwd: Some(file.0.clone()),
            ..Args::default()
        };
        let mut setup = with_profiles("dash-cwd-missing", "", args);
        assert_eq!(setup.first_profile().directory, None);
        let problems = setup.problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with("--cwd "), "{problems:?}");
        assert!(
            problems[0].ends_with("not a folder; it is ignored"),
            "{problems:?}"
        );
    }

    #[test]
    fn a_first_profile_that_cannot_be_started_gives_way_to_the_default_with_a_notice() {
        let args = Args {
            profile: Some("Work".to_owned()),
            cwd: Some(env::temp_dir()),
            ..Args::default()
        };
        let mut setup = with_profiles("fall-asked", &table("Work", "no-such.exe"), args);
        let first = setup.first_profile();
        assert_eq!(first.name, "Work");
        let why = "cannot start no-such.exe: no such program";
        let next = setup.start_failed(why.to_owned()).unwrap();
        // The default, still in the directory that was asked for.
        assert_eq!(next.name, "");
        assert_eq!(next.directory, Some(env::temp_dir()));
        assert_eq!(
            setup.problems(),
            [format!("{why}; the default profile is used instead")]
        );
        // And past that there is nothing: this is the platform's shell.
        assert_eq!(
            setup.start_failed("cannot start cmd.exe".to_owned()),
            Err("cannot start cmd.exe".to_owned())
        );
    }

    #[test]
    fn a_profile_of_the_settings_that_cannot_be_started_gives_way_to_the_platforms_shell() {
        let text = format!("profile = \"Work\"\n{}", table("Work", "no-such.exe"));
        let mut setup = with_profiles("fall-profile", &text, Args::default());
        assert_eq!(setup.first_profile().name, "Work");
        let why = "cannot start no-such.exe: no such program";
        let next = setup.start_failed(why.to_owned()).unwrap();
        assert_eq!(
            next,
            profile_of(Shell::platform_default(), profiles::OnExit::Auto)
        );
        assert_eq!(
            told(&setup),
            [format!(
                "shell.profile: {why}; the platform's shell is run instead"
            )]
        );
        // What new tabs open with from then on.
        assert_eq!(setup.profile(), next);
        assert_eq!(
            setup.start_failed("again".to_owned()),
            Err("again".to_owned())
        );
    }

    #[test]
    fn a_program_of_the_settings_that_cannot_be_started_gives_way_to_the_platforms_shell() {
        let mut setup = with_profiles("fall-program", "program = \"nu.exe\"\n", Args::default());
        let why = "cannot start nu.exe: no such program";
        let next = setup.start_failed(why.to_owned()).unwrap();
        assert_eq!(
            next.run,
            profile_of(Shell::platform_default(), profiles::OnExit::Auto).run
        );
        assert_eq!(setup.profile().run, next.run);
        assert_eq!(
            told(&setup),
            [format!(
                "shell.program: {why}; the platform's shell is run instead"
            )]
        );
    }
}
