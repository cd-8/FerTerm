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
use super::remember::{Restored, Start};
use super::settings_page::SettingChange;
use super::strip::Position as TabBar;
use super::window::{Options as WindowOptions, Side};
use crate::config::{self, Binding, Colors, Dock, Scheme, Settings, Warning};
use crate::hotkey::Hotkey;
use crate::input::{KeyPress, Keymap};
use crate::open;
use crate::profiles::{self, Catalog, Detect, LoginStep, Profile, Run, Ssh, Telnet};
use crate::pty::Shell;
use crate::render::{Fonts, Rgb, Sun, Theme, UnusedFonts};
use crate::state;

/// The keys of the config file that the warnings made here are about, each
/// as the file's own warnings name it.
const FONT_FAMILY: &str = "font.family";
const FONT_FILE: &str = "font.file";
const SHELL_PROGRAM: &str = "shell.program";
const SHELL_PROFILE: &str = "shell.profile";
const GLOBAL_HOTKEY: &str = "window.global_hotkey";

/// What is said of a profile that is to be written or deleted where there is
/// no config file to do it in.
const NO_FILE_FOR_PROFILES: &str =
    "this platform has no place for a config file, so no profile can be saved or deleted";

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

/// What is different in the settings after the config file was read again,
/// by what each part of the running program is to be told.
///
/// A setting that the file leaves as it was is not in it: the part of the
/// program that it is for is not touched, and keeps what it has made of it.
/// So a user who has zoomed in with the keys does not lose that by saving
/// the file with another colour in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The colour scheme, or the colours that are set in place of it.
    pub colors: bool,
    /// The font family or the font file: the fonts all text is drawn in.
    pub fonts: bool,
    /// The size of the terminals' text that the file asks for.
    pub font_size: bool,
    /// The changes to the key bindings.
    pub keys: bool,
    /// The keys that the labels of hint mode are made of.
    pub hint_alphabet: bool,
    /// The folder that recordings are made in.
    pub recordings: bool,
    /// What the window is asked to be: docked, above the others, how much
    /// of it shows, and whether it goes off the screen with the keyboard.
    pub window: bool,
    /// The global hotkey.
    pub hotkey: bool,
    /// The program that new tabs run and the arguments it is given, the
    /// profile that they open with, the profiles and the shells that are
    /// listed: for the panes that are opened from then on.
    pub shell: bool,
    /// How many lines each pane keeps that have scrolled off its screen:
    /// for the panes that are opened from then on.
    pub scrollback: bool,
    /// What the bell does, how the cursor looks and what is done with a
    /// paste: for the panes that are open as well.
    pub signals: bool,
    /// What the mouse does in the panes: whether it copies what it selects,
    /// the right and the middle button, and the characters that end a word.
    pub mouse: bool,
}

impl Changes {
    /// Whether anything is different.
    pub fn any(&self) -> bool {
        *self != Changes::default()
    }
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
    /// The file that the tabs of the last run are in, and that those of
    /// this one are written to. `None` where they are neither: the
    /// settings say not, or the command line asks for something of its own,
    /// or the platform has no place to keep it.
    session_file: Option<PathBuf>,
    /// What the file of the last run's tabs makes, once it was asked for.
    resumed: Resume,
    /// The tabs of the last run in the windows after the first.
    more_resumed: Vec<Restored>,
}

/// Whether the tabs of the last run have been read, and what became of them.
enum Resume {
    Unread,
    Read(Option<Restored>),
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
        let plain = args.is_plain();
        let mut setup = Setup::read(args, config::default_path);
        // Where the settings leave the tabs alone, they are not read or
        // written, and the platform has a place to keep them.
        if plain && setup.settings.session.restore {
            setup.session_file = config::state_dir().map(|folder| state::file_in(&folder));
        }
        setup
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
            no_restore: _,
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
        let catalog = catalog_of(own, settings.shell.detect, on_exit);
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
            session_file: None,
            resumed: Resume::Unread,
            more_resumed: Vec::new(),
        }
    }

    /// The file that the tabs are written to as they change and as the
    /// program ends, and were read from at the start. `None` where they are
    /// neither written nor read: `[session] restore` is false, the command
    /// line asked for a first tab of its own, or there is no place to keep
    /// the file.
    pub fn session_file(&self) -> Option<&Path> {
        self.session_file.as_deref()
    }

    /// Where the window was when the program last ran, if the tabs of the
    /// last run are to be opened again and the file says.
    pub fn resumed_window(&mut self) -> Option<state::Window> {
        self.resume();
        match &self.resumed {
            Resume::Read(Some(restored)) => restored.window,
            _ => None,
        }
    }

    /// The tabs of the last run, if they are to be opened again and there
    /// are any, as this run starts them: for the window to open on. They are
    /// handed over once, and [`Setup::first_profile`] is what the first of
    /// them is started with.
    pub fn take_resumed(&mut self) -> Option<Restored> {
        self.resume();
        match &mut self.resumed {
            Resume::Read(restored) => restored.take(),
            Resume::Unread => None,
        }
    }

    /// The tabs of the other windows that were open when the program last
    /// ran, a window to each, in the order they were opened in: those that
    /// are to be opened again, after the first. They are handed over once,
    /// and numbered from 0 as those of the first window are, for the
    /// window that opens on them to number as it needs.
    pub fn take_more_resumed(&mut self) -> Vec<Restored> {
        self.resume();
        std::mem::take(&mut self.more_resumed)
    }

    /// Reads the file of the last run's tabs, if that has not been done and
    /// they are to be read at all. A file that is not there or cannot be
    /// understood is no tabs: the program starts as it does the first time.
    /// A window of the file that has no tabs is not one to open.
    fn resume(&mut self) {
        if matches!(self.resumed, Resume::Read(_)) {
            return;
        }
        let windows = self.session_file.as_deref().and_then(state::load);
        let mut restored = Vec::new();
        for saved in windows.iter().flatten() {
            restored.extend(Restored::new(saved, |pane| self.start_listed(pane)));
        }
        let mut restored = restored.into_iter();
        self.resumed = Resume::Read(restored.next());
        self.more_resumed = restored.collect();
    }

    /// What a pane that the file of the last run lists is started with now.
    ///
    /// A profile or shell that is not there any more is the one that new
    /// tabs open with, and so is what a profile that cannot be started
    /// falls back to, in the same directory. A directory that is not a
    /// folder any more is not one to start in, and the profile has its own.
    /// A connection is the one that was typed, made as the list of
    /// profiles makes it.
    fn start_listed(&mut self, pane: &state::Pane) -> Start {
        let directory = pane.directory.clone().filter(|directory| directory.is_dir());
        let mut default = self.profile();
        if directory.is_some() {
            default.directory.clone_from(&directory);
        }
        let asked = match &pane.program {
            state::Program::Default => None,
            state::Program::Profile(name) => match self.catalog.find(name) {
                Some(mut profile) => {
                    // What a connection does in a directory is its own
                    // business: it is of the machine that it runs on.
                    if let (Some(directory), Run::Program { .. }) = (&directory, &profile.run) {
                        profile.directory = Some(directory.clone());
                    }
                    Some(profile)
                }
                None => {
                    let said = format!(
                        "the profile {name:?} of the last run is not there any more; \
                         the default profile is used"
                    );
                    if !self.notices.contains(&said) {
                        self.notices.push(said);
                    }
                    None
                }
            },
            state::Program::Connect(target) => {
                let quick = profiles::quick_connect(target);
                quick.map(|quick| self.catalog.connect(quick.run))
            }
        };
        match asked {
            Some(profile) => Start {
                profile: Some(profile),
                fallback: Some(default),
            },
            None => Start::of(Some(default)),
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
        self.resume();
        if let Resume::Read(Some(restored)) = &self.resumed
            && let Some(Start {
                profile: Some(profile),
                fallback,
            }) = restored.first().cloned()
        {
            // A first pane that cannot be started gives way to the default
            // profile, in the directory that it was in.
            self.directory = fallback.as_ref().and_then(|usual| usual.directory.clone());
            if fallback.is_some() {
                self.stage = Stage::Asked;
            }
            self.first = Some(profile.clone());
            return profile;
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

    /// The config file the settings are from, or would be: the one the
    /// command line names, or else the platform's place for it. `None` where
    /// the command line names none and the platform has no place for one.
    /// The file may not be there.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Opens the config file in the user's editor, after making it from the
    /// example, with its folder, if there is none: what the user has to
    /// change is in front of them with what each setting takes.
    ///
    /// Nothing waits for the editor.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no place for a config
    /// file, it cannot be made, or no editor can be started.
    pub fn open_file(&self) -> Result<(), String> {
        let Some(file) = self.file() else {
            return Err(
                "this platform has no place for a config file: start the program \
                        with --config and a file to have one"
                    .to_owned(),
            );
        };
        config::create_from_example(file)
            .map_err(|error| format!("cannot make {}: {error}", file.display()))?;
        open::config_file(file).map_err(|error| format!("cannot open {}: {error}", file.display()))
    }

    /// Reads the config file again, as it is now that it was saved, and
    /// keeps what it says in place of the settings. Returns what is
    /// different, which is for the caller to apply: asking for what changed,
    /// as [`Setup::fonts`], [`Setup::keymap`] and [`Setup::theme`] give it.
    ///
    /// A file that cannot be used at all is not read: it cannot be read, is
    /// larger than a config file is, is not UTF-8 text or is not TOML, or it
    /// has gone. The settings stay as they are then, nothing is different,
    /// and the one warning in [`Setup::problems`] says why. A mistake in one
    /// setting is a warning as at the start, and the rest of the file
    /// applies.
    ///
    /// What the command line asked for stays what it was: the file cannot
    /// undo it. Where there is no config file nothing is read.
    ///
    /// What was found out about the fonts, the shell and the hotkey at the
    /// start is still true of them as long as they are the same, and their
    /// warnings are kept. Ask for the fonts when they have changed, for the
    /// profile and then the catalog when the shell has, and for the keymap,
    /// before asking for [`Setup::problems`].
    pub fn reload(&mut self) -> Changes {
        let Some(file) = self.file.clone() else {
            return Changes::default();
        };
        let (settings, mut warnings) = match config::reload(&file) {
            Ok(read) => read,
            Err(whole) => {
                self.warnings = self.derived_warnings(|_| true);
                self.warnings.push(whole);
                return Changes::default();
            }
        };
        let old = std::mem::replace(&mut self.settings, settings);
        let new = &self.settings;
        let changes = Changes {
            colors: old.colors != new.colors,
            fonts: (&old.font.family, &old.font.file) != (&new.font.family, &new.font.file),
            font_size: old.font.size != new.font.size,
            keys: old.keys != new.keys,
            hint_alphabet: old.hint_alphabet != new.hint_alphabet,
            recordings: old.recordings_dir != new.recordings_dir,
            window: old.window != new.window || old.tabs.position != new.tabs.position,
            hotkey: old.window.global_hotkey != new.window.global_hotkey,
            shell: old.shell != new.shell || old.profiles != new.profiles,
            scrollback: old.scrollback != new.scrollback,
            signals: (old.bell, old.cursor, old.paste) != (new.bell, new.cursor, new.paste),
            mouse: old.mouse != new.mouse,
        };
        let carried = self.derived_warnings(|key| match key {
            FONT_FAMILY | FONT_FILE => !changes.fonts,
            SHELL_PROGRAM | SHELL_PROFILE => !changes.shell,
            GLOBAL_HOTKEY => !changes.hotkey,
            _ => false,
        });
        // What of the profiles cannot be started is the file's to be told
        // at each save, as the rest of it is.
        let on_exit = on_exit(new.shell.on_exit);
        let own = own_profiles(&new.profiles, on_exit, &mut warnings);
        if changes.shell {
            // The profile that new tabs open with is worked out again from
            // these, when it is asked for.
            self.catalog = catalog_of(own, new.shell.detect, on_exit);
            self.chosen = None;
        }
        warnings.extend(carried);
        self.warnings = warnings;
        changes
    }

    /// The warnings that were made here, from what turned out of the
    /// settings and not from the file, for the keys that `keep` says to
    /// keep.
    fn derived_warnings(&self, keep: impl Fn(&str) -> bool) -> Vec<Warning> {
        let derived = [
            FONT_FAMILY,
            FONT_FILE,
            SHELL_PROGRAM,
            SHELL_PROFILE,
            GLOBAL_HOTKEY,
        ];
        // The file's own warnings are about a line, or are about all of it.
        let kept = |warning: &&Warning| {
            warning.line.is_none()
                && derived.contains(&warning.key.as_str())
                && keep(warning.key.as_str())
        };
        self.warnings.iter().filter(kept).cloned().collect()
    }

    /// The grid a new window is sized for, in cells.
    pub fn grid(&self) -> Size {
        self.settings.grid
    }

    /// What the window is asked to be besides its size: docked to an edge
    /// of the screen or not, above the others, how much of it shows, and
    /// which edge its tab bar is along.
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
            tab_position: tab_bar(self.settings.tabs.position),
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

    /// What the bell of a pane does, how the cursor of a shell looks when
    /// the shell asks for nothing of its own, and what is done with a paste
    /// before it is sent.
    pub fn signals(&self) -> (config::Bell, config::CursorStyle, config::Paste) {
        let settings = &self.settings;
        (settings.bell, settings.cursor, settings.paste)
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

    /// What the mouse does in the panes.
    pub fn mouse(&self) -> &config::Mouse {
        &self.settings.mouse
    }

    /// What the tabs along the top of the window show.
    pub fn tabs(&self) -> &config::Tabs {
        &self.settings.tabs
    }

    /// The colours everything is drawn in: those of the colour scheme the
    /// settings name, and the ones the settings set in place of the
    /// scheme's own.
    pub fn theme(&self) -> Theme {
        colors_theme(&self.settings.colors)
    }

    /// The colours of `scheme` in place of the settings' own scheme, with
    /// the colours that the settings set still set. This is what choosing
    /// `scheme` makes of the window, which is what is shown while it is
    /// only looked at.
    pub fn theme_for(&self, scheme: &'static Scheme) -> Theme {
        colors_theme(&self.settings.colors.with_scheme(scheme))
    }

    /// The colour scheme the settings name.
    pub fn scheme(&self) -> &'static Scheme {
        self.settings.colors.scheme
    }

    /// Makes `scheme`, which the user chose, the colour scheme of the
    /// settings, and writes its name into the config file, where it is the
    /// one that the next start reads. The rest of the file stays as it is.
    ///
    /// The scheme is the settings' even if the file cannot be written.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no place for a config
    /// file or the file cannot be changed: it cannot be read or written, or
    /// it is not TOML that can be changed with certainty.
    pub fn keep_scheme(&mut self, scheme: &'static Scheme) -> Result<(), String> {
        self.settings.colors.scheme = scheme;
        let unsaved = "the scheme is in use until the program ends";
        let Some(file) = self.file() else {
            return Err(format!(
                "this platform has no place for a config file; {unsaved}"
            ));
        };
        config::write_color_scheme(file, scheme.name)
            .map_err(|problem| format!("{problem}; {unsaved}"))
    }

    /// Writes `profile` into the config file as a `[[profiles]]` table: in
    /// the place of the profile called `replacing`, if one is, and after the
    /// others if not. The rest of the file stays as it is. What the settings
    /// and the catalog make of it is for [`Setup::reload`] to find out, as it
    /// is after any other change of the file.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no place for a config
    /// file, or the profile cannot be written: the file cannot be read or
    /// written, is not TOML that can be changed with certainty, has no
    /// profile called `replacing` or has another with the name of this one,
    /// or the profile would not be read back as it is.
    pub fn save_profile(
        &self,
        replacing: Option<&str>,
        profile: &config::Profile,
    ) -> Result<(), String> {
        let Some(file) = self.file() else {
            return Err(NO_FILE_FOR_PROFILES.to_owned());
        };
        config::write_profile(file, replacing, profile)
    }

    /// Takes the profile called `name` out of the config file, and the rest
    /// of the file stays as it is.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no place for a config
    /// file, or the profile cannot be taken out: the file cannot be read or
    /// written, is not TOML that can be changed with certainty, or has no
    /// such profile.
    pub fn delete_profile(&self, name: &str) -> Result<(), String> {
        let Some(file) = self.file() else {
            return Err(NO_FILE_FOR_PROFILES.to_owned());
        };
        config::delete_profile(file, name)
    }

    /// Puts the setting that the page of settings asked for in the config
    /// file, or takes it out, as [`config::write_setting`] does: the rest of
    /// the file stays as it is. A file that is not there is made.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no place for a config
    /// file or the file cannot be changed: it cannot be read or written, or
    /// it is not TOML that can be changed with certainty. Nothing is
    /// written then.
    pub fn write_setting(&self, change: &SettingChange) -> Result<(), String> {
        let Some(file) = self.file() else {
            return Err(
                "this platform has no place for a config file: start the program \
                 with --config and a file to have one"
                    .to_owned(),
            );
        };
        config::write_setting(file, &change.table, &change.key, change.to.as_ref())
    }

    /// The config file as the page of settings shows it: where it is, and
    /// what it holds now, or `None` if it is not there, or why it cannot be
    /// read.
    pub fn settings_file(&self) -> (Option<String>, Result<Option<String>, String>) {
        let Some(file) = self.file() else {
            return (None, Ok(None));
        };
        (Some(file.display().to_string()), config::read_text(file))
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

/// What lists the profiles `own`, and the shells and the serial ports that
/// the machine has if `detect` says to look for them, which is for when the
/// list is wanted and not before.
fn catalog_of(own: Vec<Profile>, detect: bool, on_exit: profiles::OnExit) -> Catalog {
    let shells = detect.then_some(profiles::detect as Detect);
    let catalog = Catalog::new(own, shells, on_exit);
    match detect {
        true => catalog.with_ports(profiles::serial_ports),
        false => catalog,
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
pub(super) fn profile_from(
    wanted: &config::Profile,
    on_exit: profiles::OnExit,
) -> Result<Profile, String> {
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
        group: wanted.group.clone(),
        run,
        directory: wanted.directory.as_ref().map(PathBuf::from),
        env: wanted
            .env
            .iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
        tab_color: wanted.tab_color,
        color_scheme: wanted.color_scheme.clone(),
        dynamic_title: wanted.dynamic_title.unwrap_or(true),
        on_exit: wanted.on_exit.map_or(on_exit, self::on_exit),
        login_script: wanted
            .login_script
            .iter()
            .map(|step| LoginStep {
                expect: step.expect.clone(),
                send: step.send.clone(),
                optional: step.optional,
            })
            .collect(),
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
    // "keep" is what is typed sent as it is, which the others are not.
    let typed = wanted.input_newline.as_deref();
    if let Some(newline) = typed.filter(|word| !word.trim().eq_ignore_ascii_case("keep")) {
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
    let separate =
        serial.data_bits.is_some() || serial.parity.is_some() || serial.stop_bits.is_some();
    (wanted.kind == config::Kind::Serial && serial.frame.is_some() && separate).then(|| {
        "`frame` is given with `data_bits`, `parity` or `stop_bits`; the frame is used and the \
         others are not"
            .to_owned()
    })
}

/// The edge of the window that the settings put the tab bar along, as the
/// strip has it.
fn tab_bar(position: config::TabPosition) -> TabBar {
    match position {
        config::TabPosition::Top => TabBar::Top,
        config::TabPosition::Bottom => TabBar::Bottom,
        config::TabPosition::Left => TabBar::Left,
        config::TabPosition::Right => TabBar::Right,
    }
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

/// The colours of a colour scheme as the theme that everything is drawn in,
/// the colours of the window around the terminal included, which follow
/// from the scheme as they do in Tabby.
///
/// This is the whole of what a scheme is to the program, for whatever has
/// a scheme of its own: a profile that names one is drawn in this.
pub fn scheme_theme(scheme: &'static Scheme) -> Theme {
    colors_theme(&Colors::of(scheme))
}

/// The colours that a pane started from `profile` is drawn in, where they
/// are not the window's: those of the colour scheme the profile names.
/// `None` for a profile that names none, and for one that names a scheme
/// there is none of, which reading the config file has said: its panes are
/// drawn in the window's colours.
pub fn profile_theme(profile: &Profile) -> Option<Theme> {
    let scheme = config::schemes::find(profile.color_scheme.as_deref()?)?;
    Some(scheme_theme(scheme))
}

/// The settings' colours as the theme that everything is drawn in.
fn colors_theme(colors: &Colors) -> Theme {
    let config::Resolved {
        foreground,
        background,
        cursor,
        ansi,
        selection,
        search_match,
        current_match,
        hint,
        strip,
        strip_text,
        close_hover,
        separator,
        tab_line,
        accent,
        sun,
    } = colors.resolve();
    let rgb = |[red, green, blue]: config::Rgb| Rgb(red, green, blue);
    let sun = sun.map(|sun| Sun {
        tint: rgb(sun.tint),
        tint_deep: rgb(sun.tint_deep),
        light: rgb(sun.light),
        light_soft: rgb(sun.light_soft),
        light_pale: rgb(sun.light_pale),
        light_deep: rgb(sun.light_deep),
        light_ember: rgb(sun.light_ember),
    });
    Theme {
        foreground: rgb(foreground),
        background: rgb(background),
        cursor: rgb(cursor),
        ansi: ansi.map(rgb),
        selection: rgb(selection),
        search_match: rgb(search_match),
        current_match: rgb(current_match),
        hint: rgb(hint),
        strip: rgb(strip),
        strip_text: rgb(strip_text),
        close_hover: rgb(close_hover),
        separator: rgb(separator),
        tab_line: rgb(tab_line),
        accent: rgb(accent),
        sun,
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
    use crate::config::schemes;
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
        assert_eq!(setup.font_px(), 14.0);
        assert_eq!(setup.scrollback(), 10_000);
        assert_eq!(setup.shell(), Shell::platform_default());
        assert_eq!(setup.theme(), scheme_theme(schemes::DEFAULT));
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
    fn the_tab_bar_is_along_the_edge_the_file_names_and_along_the_top_without_one() {
        assert_eq!(without_a_file().window_options().tab_position, TabBar::Top);
        for (name, position) in [
            ("top", TabBar::Top),
            ("bottom", TabBar::Bottom),
            ("left", TabBar::Left),
            ("right", TabBar::Right),
        ] {
            let text = format!("[tabs]\nposition = \"{name}\"\n");
            let setup = from_text("tab-position", &text);
            assert_eq!(setup.window_options().tab_position, position, "{name}");
            assert_eq!(setup.problems(), [] as [&str; 0]);
        }
        // The rest of what the window is asked to be is not touched by it.
        let setup = from_text("tab-position-only", "[tabs]\nposition = \"left\"\n");
        let options = WindowOptions {
            tab_position: TabBar::Left,
            ..WindowOptions::default()
        };
        assert_eq!(setup.window_options(), options);
        // A word that is not an edge is not one, and the tab bar stays where
        // it is by default.
        let setup = from_text("tab-position-wrong", "[tabs]\nposition = \"middle\"\n");
        assert_eq!(setup.window_options().tab_position, TabBar::Top);
        let problems = setup.problems();
        assert!(problems.iter().any(|line| line.contains("tabs.position")));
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
        assert_eq!(setup.theme(), scheme_theme(schemes::DEFAULT));
    }

    // The file that is opened.

    #[test]
    fn the_file_is_made_from_the_example_and_handed_to_the_editor() {
        let file = TempFile::missing("opened-made");
        let setup = Setup::read(Args::default(), || Some(file.0.clone()));
        assert_eq!(setup.file(), Some(file.0.as_path()));
        assert!(!file.0.exists());
        setup.open_file().unwrap();
        assert_eq!(fs::read_to_string(&file.0).unwrap(), EXAMPLE);
        assert_eq!(open::opened_files(), std::slice::from_ref(&file.0));
    }

    #[test]
    fn a_file_that_is_there_is_handed_to_the_editor_as_it_is() {
        let file = TempFile::holding("opened-there", "[font]\nsize = 20\n");
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let setup = Setup::read(args, no_default);
        setup.open_file().unwrap();
        assert_eq!(fs::read_to_string(&file.0).unwrap(), "[font]\nsize = 20\n");
        assert_eq!(open::opened_files(), std::slice::from_ref(&file.0));
    }

    #[test]
    fn the_folder_of_the_file_is_made_with_it() {
        let file = TempFile::missing("opened-folder");
        let folder = file.0.with_extension("");
        let in_it = folder.join("ferterm").join("config.toml");
        let setup = Setup::read(Args::default(), || Some(in_it.clone()));
        setup.open_file().unwrap();
        assert_eq!(fs::read_to_string(&in_it).unwrap(), EXAMPLE);
        assert_eq!(open::opened_files(), std::slice::from_ref(&in_it));
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn there_is_nothing_to_open_where_there_is_no_place_for_the_file() {
        let setup = without_a_file();
        assert_eq!(setup.file(), None);
        let said = setup.open_file().unwrap_err();
        assert!(said.contains("no place for a config file"), "{said}");
        assert_eq!(open::opened_files(), [] as [PathBuf; 0]);
    }

    #[test]
    fn an_editor_that_cannot_be_started_is_a_message_for_the_user() {
        let file = TempFile::missing("opened-failing");
        let setup = Setup::read(Args::default(), || Some(file.0.clone()));
        open::fail_next();
        let said = setup.open_file().unwrap_err();
        assert!(said.starts_with("cannot open "), "{said}");
        assert!(said.contains(&file.0.display().to_string()), "{said}");
        // The file is there for the editor the user opens it with.
        assert!(file.0.exists());
    }

    #[test]
    fn a_file_that_cannot_be_made_is_a_message_for_the_user() {
        let file = TempFile::holding("opened-in-the-way", "");
        // A file where the folder is to be.
        let below = file.0.join("config.toml");
        let setup = Setup::read(Args::default(), || Some(below.clone()));
        let said = setup.open_file().unwrap_err();
        assert!(said.starts_with("cannot make "), "{said}");
        assert_eq!(open::opened_files(), [] as [PathBuf; 0]);
    }

    // The scheme that the user chose.

    #[test]
    fn a_scheme_that_is_kept_is_the_one_of_the_settings_and_is_written_to_the_file() {
        let file = TempFile::holding(
            "kept-scheme",
            "# my settings\n[font]\nsize = 20\n\n[colors]\nscheme = \"Nord\"\nforeground = \"#112233\"\n",
        );
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let mut setup = Setup::read(args, no_default);
        assert_eq!(setup.scheme().name, "Nord");
        let dracula = schemes::find("Dracula").unwrap();
        setup.keep_scheme(dracula).unwrap();
        assert!(std::ptr::eq(setup.scheme(), dracula));
        assert_eq!(
            fs::read_to_string(&file.0).unwrap(),
            "# my settings\n[font]\nsize = 20\n\n[colors]\nscheme = \"Dracula\"\nforeground = \"#112233\"\n"
        );
        // What the file says is the new scheme, with what else it sets.
        let again = Setup::read(
            Args {
                config: Some(file.0.clone()),
                ..Args::default()
            },
            no_default,
        );
        assert_eq!(again.scheme().name, "Dracula");
        assert_eq!(again.theme(), setup.theme());
        assert_eq!(again.theme().foreground, Rgb(0x11, 0x22, 0x33));
    }

    #[test]
    fn a_scheme_is_kept_in_a_file_that_is_not_there_yet_and_in_its_folder() {
        let file = TempFile::missing("kept-scheme-made");
        let folder = file.0.with_extension("");
        let place = folder.join("ferterm").join("config.toml");
        let mut setup = Setup::read(Args::default(), || Some(place.clone()));
        setup
            .keep_scheme(schemes::find("Zenburn").unwrap())
            .unwrap();
        let written = fs::read_to_string(&place).unwrap();
        assert_eq!(written.trim(), "[colors]\nscheme = \"Zenburn\"");
        let _ = fs::remove_dir_all(&folder);
    }

    fn change(table: &str, key: &str, to: Option<config::Literal>) -> SettingChange {
        SettingChange {
            table: table.to_owned(),
            key: key.to_owned(),
            to,
        }
    }

    #[test]
    fn a_setting_of_the_page_is_written_into_the_file_and_taken_out_again() {
        let file = TempFile::holding("page-setting", "# mine\n[font]\nsize = 15\n");
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let setup = Setup::read(args, no_default);
        let size = Some(config::Literal::Integer(18));
        setup.write_setting(&change("font", "size", size)).unwrap();
        assert_eq!(
            fs::read_to_string(&file.0).unwrap(),
            "# mine\n[font]\nsize = 18\n"
        );
        setup.write_setting(&change("font", "size", None)).unwrap();
        assert_eq!(fs::read_to_string(&file.0).unwrap(), "# mine\n[font]\n");
    }

    #[test]
    fn a_setting_of_the_page_makes_the_file_and_its_folder_when_there_is_none() {
        let file = TempFile::missing("page-setting-made");
        let folder = file.0.with_extension("");
        let place = folder.join("ferterm").join("config.toml");
        let setup = Setup::read(Args::default(), || Some(place.clone()));
        let flag = Some(config::Literal::Flag(true));
        setup
            .write_setting(&change("window", "always_on_top", flag))
            .unwrap();
        let written = fs::read_to_string(&place).unwrap();
        assert_eq!(written.trim(), "[window]\nalways_on_top = true");
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_setting_of_the_page_is_refused_where_there_is_no_file_and_where_the_file_is_not_toml() {
        let said = without_a_file()
            .write_setting(&change("font", "size", None))
            .unwrap_err();
        assert!(said.contains("no place for a config file"), "{said}");

        let file = TempFile::holding("page-setting-broken", "[font\nsize = 1\n");
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let setup = Setup::read(args, no_default);
        let size = Some(config::Literal::Integer(2));
        assert!(setup.write_setting(&change("font", "size", size)).is_err());
        assert_eq!(fs::read_to_string(&file.0).unwrap(), "[font\nsize = 1\n");
    }

    #[test]
    fn the_page_is_given_the_place_and_the_text_of_the_file() {
        let (place, text) = without_a_file().settings_file();
        assert_eq!((place, text), (None, Ok(None)));

        let file = TempFile::holding("page-file", "[font]\nsize = 15\n");
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let (place, text) = Setup::read(args, no_default).settings_file();
        assert_eq!(place, Some(file.0.display().to_string()));
        assert_eq!(text, Ok(Some("[font]\nsize = 15\n".to_owned())));

        let missing = TempFile::missing("page-file-missing");
        let args = Args {
            config: Some(missing.0.clone()),
            ..Args::default()
        };
        let (place, text) = Setup::read(args, no_default).settings_file();
        assert_eq!(place, Some(missing.0.display().to_string()));
        assert_eq!(text, Ok(None));
    }

    #[test]
    fn a_scheme_that_cannot_be_written_is_still_in_use_and_the_user_is_told() {
        // No place for a file.
        let mut setup = without_a_file();
        let nord = schemes::find("Nord").unwrap();
        let said = setup.keep_scheme(nord).unwrap_err();
        assert!(said.contains("no place for a config file"), "{said}");
        assert!(said.contains("in use until the program ends"), "{said}");
        assert!(std::ptr::eq(setup.scheme(), nord));

        // A file that is not TOML is left as it is.
        let file = TempFile::holding("kept-scheme-broken", "[colors\nscheme = 1\n");
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let mut setup = Setup::read(args, no_default);
        let said = setup.keep_scheme(nord).unwrap_err();
        assert!(said.contains("in use until the program ends"), "{said}");
        assert!(std::ptr::eq(setup.scheme(), nord));
        assert_eq!(
            fs::read_to_string(&file.0).unwrap(),
            "[colors\nscheme = 1\n"
        );
    }

    /// A profile of the file that runs `program`, as a form makes it.
    fn made(name: &str, program: &str) -> config::Profile {
        config::Profile {
            name: name.to_owned(),
            program: Some(program.to_owned()),
            ..config::Profile::default()
        }
    }

    #[test]
    fn a_profile_that_is_saved_is_in_the_file_and_in_the_catalog_once_the_file_is_read_again() {
        let before = "# my settings\n[font]\nsize = 20\n";
        let (mut setup, file) = with_file("saved-profile", before);
        setup.save_profile(None, &made("Work", "nu.exe")).unwrap();
        let written = fs::read_to_string(&file.0).unwrap();
        assert!(written.starts_with(before), "{written}");
        assert!(written.contains("[[profiles]]"), "{written}");
        assert!(written.contains("name = \"Work\""), "{written}");

        // The profile is not in the catalog until the file is read again.
        let changes = setup.reload();
        assert!(changes.shell);
        let catalog = setup.catalog();
        let names: Vec<String> = catalog.list_own().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Work"]);
        assert_eq!(told(&setup), [] as [&str; 0]);
        // What the file holds that was not changed is as it was.
        assert_eq!(setup.font_px(), 20.0);
        // And one that was written is one that the watcher saying so finds
        // nothing new in.
        assert!(!setup.reload().shell);
    }

    #[test]
    fn a_profile_that_is_saved_in_place_of_another_has_its_place_and_one_that_is_deleted_is_gone() {
        let text = format!("{}{}", table("Work", "nu.exe"), table("Home", "zsh.exe"));
        let (mut setup, file) = with_file("replaced-profile", &text);
        setup
            .save_profile(Some("work"), &made("Office", "nu.exe"))
            .unwrap();
        assert!(setup.reload().shell);
        let catalog = setup.catalog();
        let names: Vec<String> = catalog.list_own().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Office", "Home"]);

        setup.delete_profile("OFFICE").unwrap();
        assert!(setup.reload().shell);
        let catalog = setup.catalog();
        let names: Vec<String> = catalog.list_own().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Home"]);
        assert_eq!(
            fs::read_to_string(&file.0).unwrap(),
            table("Home", "zsh.exe")
        );
    }

    #[test]
    fn a_profile_is_saved_in_a_file_that_is_not_there_yet() {
        let file = TempFile::missing("saved-profile-made");
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        let setup = Setup::read(args, no_default);
        setup.save_profile(None, &made("Work", "nu.exe")).unwrap();
        assert_eq!(
            fs::read_to_string(&file.0).unwrap(),
            "[[profiles]]\nname = \"Work\"\nprogram = \"nu.exe\"\n"
        );
    }

    #[test]
    fn a_profile_that_cannot_be_written_or_deleted_says_why_and_the_file_is_left_as_it_is() {
        // No place for a file.
        let setup = without_a_file();
        let said = setup
            .save_profile(None, &made("Work", "nu.exe"))
            .unwrap_err();
        assert!(said.contains("no place for a config file"), "{said}");
        let said = setup.delete_profile("Work").unwrap_err();
        assert!(said.contains("no place for a config file"), "{said}");

        // A name that the file has already, a profile that is not there to
        // replace or delete, and one the file would not read back.
        let text = table("Work", "nu.exe");
        let (setup, file) = with_file("refused-profile", &text);
        assert!(setup.save_profile(None, &made("work", "x.exe")).is_err());
        assert!(
            setup
                .save_profile(Some("Nobody"), &made("A", "x.exe"))
                .is_err()
        );
        assert!(setup.delete_profile("Nobody").is_err());
        assert!(setup.save_profile(None, &made("No program", "")).is_err());
        assert_eq!(fs::read_to_string(&file.0).unwrap(), text);

        // A file that is not TOML.
        let (setup, file) = with_file("broken-profile-file", "[colors\nscheme = 1\n");
        assert!(setup.save_profile(None, &made("Work", "nu.exe")).is_err());
        assert!(setup.delete_profile("Work").is_err());
        assert_eq!(
            fs::read_to_string(&file.0).unwrap(),
            "[colors\nscheme = 1\n"
        );
    }

    #[test]
    fn the_theme_of_another_scheme_keeps_the_colours_the_file_sets() {
        let setup = from_text(
            "theme-for",
            "[colors]\nscheme = \"Nord\"\nbackground = \"#101010\"\n",
        );
        let dracula = schemes::find("Dracula").unwrap();
        let theme = setup.theme_for(dracula);
        assert_eq!(theme.background, Rgb(0x10, 0x10, 0x10));
        assert_eq!(theme.foreground, scheme_theme(dracula).foreground);
        assert_ne!(theme, setup.theme());
        assert_eq!(setup.theme_for(setup.scheme()), setup.theme());
    }

    // The file read again.

    /// The setup of a program started with `--config` and a file that holds
    /// `text`, and the file, which is for the test to write again.
    fn with_file(name: &str, text: &str) -> (Setup, TempFile) {
        let file = TempFile::holding(name, text);
        let args = Args {
            config: Some(file.0.clone()),
            ..Args::default()
        };
        (Setup::read(args, no_default), file)
    }

    /// What `reload` finds different in the file when it is saved as `text`.
    fn changed_by(was: &str, text: &str) -> Changes {
        let (mut setup, file) = with_file("reload", was);
        fs::write(&file.0, text).unwrap();
        setup.reload()
    }

    #[test]
    fn a_file_that_is_as_it_was_changes_nothing() {
        let text = "[font]\nsize = 20\n[colors]\nscheme = \"Nord\"\n";
        let (mut setup, _file) = with_file("reload-same", text);
        let (theme, warnings) = (setup.theme(), setup.problems());
        let changes = setup.reload();
        assert_eq!(changes, Changes::default());
        assert!(!changes.any());
        assert_eq!((setup.theme(), setup.problems()), (theme, warnings));
        // Nor does a file that has only changed its way of saying it.
        assert!(
            !changed_by(
                text,
                "# new\n[colors]\nscheme = 'nord'\n[font]\nsize = 20.0\n"
            )
            .any()
        );
    }

    #[test]
    fn each_setting_that_is_different_is_found_different_and_nothing_else() {
        let none = Changes::default();
        let cases = [
            (
                "[colors]\nscheme = \"Nord\"",
                Changes {
                    colors: true,
                    ..none
                },
            ),
            (
                "[colors]\nbackground = \"#101010\"",
                Changes {
                    colors: true,
                    ..none
                },
            ),
            (
                "[colors.ansi]\nred = \"#ff0000\"",
                Changes {
                    colors: true,
                    ..none
                },
            ),
            (
                "[font]\nsize = 22",
                Changes {
                    font_size: true,
                    ..none
                },
            ),
            (
                "[font]\nfamily = \"Times New Roman\"",
                Changes {
                    fonts: true,
                    ..none
                },
            ),
            (
                "[font]\nfile = \"x.ttf\"",
                Changes {
                    fonts: true,
                    ..none
                },
            ),
            (
                "[keys.normal]\n\"ctrl+g\" = \"quit\"",
                Changes { keys: true, ..none },
            ),
            (
                "[hints]\nalphabet = \"jkl\"",
                Changes {
                    hint_alphabet: true,
                    ..none
                },
            ),
            (
                "[recordings]\ndirectory = \"somewhere\"",
                Changes {
                    recordings: true,
                    ..none
                },
            ),
            (
                "[window]\nopacity = 0.8",
                Changes {
                    window: true,
                    ..none
                },
            ),
            (
                "[window]\nalways_on_top = true",
                Changes {
                    window: true,
                    ..none
                },
            ),
            (
                "[window]\nhide_on_focus_loss = true",
                Changes {
                    window: true,
                    ..none
                },
            ),
            (
                "[tabs]\nposition = \"bottom\"",
                Changes {
                    window: true,
                    ..none
                },
            ),
            ("[tabs]\nshow_index = false", none),
            (
                "[window]\nglobal_hotkey = \"ctrl+`\"",
                Changes {
                    window: true,
                    hotkey: true,
                    ..none
                },
            ),
            (
                "[scrollback]\nlines = 500",
                Changes {
                    scrollback: true,
                    ..none
                },
            ),
            (
                "[bell]\nmode = \"visual\"",
                Changes {
                    signals: true,
                    ..none
                },
            ),
            (
                "[bell]\nflash_taskbar = false",
                Changes {
                    signals: true,
                    ..none
                },
            ),
            (
                "[cursor]\nshape = \"beam\"",
                Changes {
                    signals: true,
                    ..none
                },
            ),
            (
                "[cursor]\nblink = false",
                Changes {
                    signals: true,
                    ..none
                },
            ),
            (
                "[paste]\nwarn_on_multiline = false",
                Changes {
                    signals: true,
                    ..none
                },
            ),
            (
                "[paste]\ntrim_trailing_whitespace = false",
                Changes {
                    signals: true,
                    ..none
                },
            ),
            (
                "[mouse]\nright_click = \"paste\"",
                Changes {
                    mouse: true,
                    ..none
                },
            ),
            (
                "[mouse]\nword_separators = \" /\"",
                Changes {
                    mouse: true,
                    ..none
                },
            ),
            (
                "[mouse]\ncopy_on_select = false\nmiddle_click_paste = true",
                Changes {
                    mouse: true,
                    ..none
                },
            ),
            (
                "[shell]\nprogram = \"pwsh.exe\"",
                Changes {
                    shell: true,
                    ..none
                },
            ),
            (
                "[shell]\nargs = [\"-NoLogo\"]",
                Changes {
                    shell: true,
                    ..none
                },
            ),
        ];
        for (text, expected) in cases {
            let was = "# nothing set\n";
            assert_eq!(changed_by(was, text), expected, "{text}");
            // And back again: the same is different the other way.
            assert_eq!(changed_by(text, was), expected, "{text}, back");
        }
    }

    #[test]
    fn what_the_file_says_is_what_the_setup_gives_after_it_is_read_again() {
        let (mut setup, file) = with_file("reload-gives", "[colors]\nscheme = \"Nord\"\n");
        assert_eq!(setup.scheme().name, "Nord");
        fs::write(
            &file.0,
            "[font]\nsize = 21\n[colors]\nscheme = \"Dracula\"\nhint_alphabet = \"x\"\n\
             [window]\nopacity = 0.5\n",
        )
        .unwrap();
        let changes = setup.reload();
        assert!(changes.colors && changes.font_size && changes.window);
        assert_eq!(setup.scheme().name, "Dracula");
        assert_eq!(setup.font_px(), 21.0);
        assert_eq!(setup.window_options().opacity, 0.5);
        assert_eq!(
            setup.theme(),
            scheme_theme(schemes::find("Dracula").unwrap())
        );
    }

    #[test]
    fn a_file_that_cannot_be_used_leaves_the_settings_and_says_why() {
        let text = "[font]\nsize = 20\n[colors]\nscheme = \"Nord\"\n";
        let wrong = [
            "[font\nsize = 1\n".to_owned(),
            "size = = 1".to_owned(),
            "x".repeat(5_000_000),
        ];
        for broken in wrong {
            let (mut setup, file) = with_file("reload-broken", text);
            let before = (setup.theme(), setup.font_px());
            fs::write(&file.0, &broken).unwrap();
            assert_eq!(setup.reload(), Changes::default());
            assert_eq!((setup.theme(), setup.font_px()), before);
            let lines = told(&setup);
            assert_eq!(lines.len(), 1, "{lines:?}");
            // Nothing is applied, whichever way the file cannot be used.
            let says = |words: &str| lines[0].contains(words);
            assert!(
                says("not valid TOML") || says("are left as they are"),
                "{lines:?}"
            );

            // Put right, it is read.
            fs::write(&file.0, "[colors]\nscheme = \"Dracula\"\n").unwrap();
            assert_eq!(
                setup.reload(),
                Changes {
                    colors: true,
                    font_size: true,
                    ..Changes::default()
                }
            );
            assert_eq!(setup.problems(), [] as [&str; 0]);
        }
        // A file that has gone.
        let (mut setup, file) = with_file("reload-gone", text);
        drop(file);
        assert_eq!(setup.reload(), Changes::default());
        assert_eq!(setup.scheme().name, "Nord");
        let told = told(&setup);
        assert!(told[0].contains("there is no file"), "{told:?}");
    }

    #[test]
    fn what_is_wrong_in_the_file_is_told_each_time_it_is_read_and_not_when_put_right() {
        let (mut setup, file) = with_file("reload-warns", "");
        fs::write(&file.0, "[font]\nsize = -3\n").unwrap();
        setup.reload();
        let lines = told(&setup);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("line 2: font.size:"), "{lines:?}");
        // Saved again with the mistake still there: told again.
        fs::write(&file.0, "[font]\nsize = -3\n# more\n").unwrap();
        setup.reload();
        assert_eq!(told(&setup).len(), 1);
        fs::write(&file.0, "[font]\nsize = 12\n").unwrap();
        setup.reload();
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    #[test]
    fn what_was_found_wrong_with_the_fonts_stays_until_they_are_changed() {
        let Some(_) = usual_fonts() else { return };
        let (mut setup, file) = with_file(
            "reload-fonts",
            &format!("[font]\nfamily = \"{NO_FAMILY}\"\n"),
        );
        setup.fonts().unwrap();
        assert_eq!(told(&setup).len(), 1);
        // Something else changes: the fonts are not looked for again, and
        // the file is still wrong about them.
        fs::write(
            &file.0,
            format!("[font]\nfamily = \"{NO_FAMILY}\"\nsize = 20\n"),
        )
        .unwrap();
        let changes = setup.reload();
        assert!(!changes.fonts);
        let told_now = told(&setup);
        assert_eq!(told_now.len(), 1, "{told_now:?}");
        assert!(told_now[0].contains(NO_FAMILY), "{told_now:?}");
        // Another family: the old warning is gone, and it is looked for.
        fs::write(&file.0, "[font]\nfamily = \"Consolas\"\n").unwrap();
        assert!(setup.reload().fonts);
        assert_eq!(told(&setup).len(), 0);
        setup.fonts().unwrap();
        assert_eq!(told(&setup).len(), 0);
    }

    #[test]
    fn what_was_found_wrong_with_the_shell_and_the_hotkey_stays_until_they_are_changed() {
        let text = "[shell]\nprogram = \"ferterm-no-such-program.exe\"\n\
                    [window]\nglobal_hotkey = \"g\"\n";
        let (mut setup, file) = with_file("reload-carried", text);
        setup.fall_back("cannot start it".to_owned()).unwrap();
        setup.global_hotkey();
        assert_eq!(told(&setup).len(), 2);
        fs::write(&file.0, format!("{text}[scrollback]\nlines = 5\n")).unwrap();
        let changes = setup.reload();
        assert!(changes.scrollback && !changes.shell && !changes.hotkey);
        let told_now = told(&setup);
        assert_eq!(told_now.len(), 2, "{told_now:?}");

        // The shell is another one: that warning goes. The hotkey is
        // another: so does that.
        fs::write(&file.0, "[shell]\nprogram = \"cmd.exe\"\n").unwrap();
        let changes = setup.reload();
        assert!(changes.shell && changes.hotkey);
        assert_eq!(told(&setup).len(), 0);
    }

    /// The text of a file with the shells of the machine not listed, and
    /// then `text`.
    fn no_detect(text: &str) -> String {
        format!("[shell]\ndetect = false\n{text}")
    }

    /// A `[[profiles]]` table for a program that is called `name`.
    fn profile_table(name: &str, program: &str) -> String {
        format!("[[profiles]]\nname = \"{name}\"\nprogram = \"{program}\"\n")
    }

    #[test]
    fn the_profiles_of_the_file_are_given_again_when_it_is_read_again() {
        let was = no_detect(&profile_table("Work", "nu.exe"));
        let (mut setup, file) = with_file("reload-profiles", &was);
        // The session has the catalog by the time the file is saved.
        let mut first = setup.catalog();
        assert_eq!(first.list().len(), 1);
        assert!(setup.catalog().list().is_empty());

        let now = format!("{was}{}", profile_table("Home", "zsh.exe"));
        fs::write(&file.0, now).unwrap();
        let changes = setup.reload();
        assert!(changes.shell);
        let names: Vec<String> = setup.catalog().list().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Work", "Home"]);
        // Nothing else of the setup is different.
        let shell_only = Changes {
            shell: true,
            ..Changes::default()
        };
        assert_eq!(changes, shell_only);
    }

    #[test]
    fn the_profile_that_new_tabs_open_with_follows_the_file_when_it_is_read_again() {
        let tables = format!(
            "{}{}",
            profile_table("Work", "nu.exe"),
            profile_table("Home", "zsh.exe")
        );
        let was = no_detect(&format!("profile = \"Work\"\n{tables}"));
        let (mut setup, file) = with_file("reload-new-tabs", &was);
        assert_eq!(setup.profile().name, "Work");
        drop(setup.catalog());

        let now = was.replace("profile = \"Work\"", "profile = \"Home\"");
        fs::write(&file.0, now).unwrap();
        assert!(setup.reload().shell);
        // It is looked for among the profiles of the file as it is now.
        let home = setup.profile();
        assert_eq!(home.name, "Home");
        assert_eq!(home.run, Profile::program("zsh.exe", vec![]).run);
        assert_eq!(told(&setup), [] as [&str; 0]);
    }

    #[test]
    fn a_profile_that_is_named_and_not_there_is_told_until_the_shell_is_different() {
        let was = "[shell]\ndetect = false\nprofile = \"Ghost\"\n";
        let (mut setup, file) = with_file("reload-ghost", was);
        let usual = setup.profile();
        let said = told(&setup);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains("no profile is called \"Ghost\""),
            "{said:?}"
        );
        drop(setup.catalog());

        // A save that leaves the shell as it is leaves what was found out.
        fs::write(&file.0, format!("{was}[font]\nsize = 20\n")).unwrap();
        let changes = setup.reload();
        assert!(!changes.shell && changes.font_size);
        assert_eq!(told(&setup), said);
        assert_eq!(setup.profile(), usual);

        // A save that names the profile of another name finds out again.
        fs::write(&file.0, was.replace("Ghost", "Spirit")).unwrap();
        assert!(setup.reload().shell);
        let _ = setup.profile();
        let again = told(&setup);
        assert_eq!(again.len(), 1, "{again:?}");
        assert!(again[0].contains("\"Spirit\""), "{again:?}");

        // And a save that names none has nothing to tell.
        fs::write(&file.0, "[shell]\ndetect = false\n").unwrap();
        assert!(setup.reload().shell);
        let _ = setup.profile();
        assert_eq!(told(&setup), [] as [&str; 0]);
    }

    #[test]
    fn a_profile_that_cannot_be_started_is_told_at_each_save() {
        let bad = "[[profiles]]\nname = \"Bad\"\ntype = \"ssh\"\nhost = \"-oProxyCommand=x\"\n";
        let (mut setup, file) = with_file("reload-bad-profile", &no_detect(bad));
        assert_eq!(told(&setup).len(), 1, "{:?}", told(&setup));
        drop(setup.catalog());

        // Left as it is, it is as wrong as it was and is told once, not
        // twice, and is not a profile.
        fs::write(&file.0, format!("{}[font]\nsize = 20\n", no_detect(bad))).unwrap();
        assert!(!setup.reload().shell);
        let said = told(&setup);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("the profile is ignored"), "{said:?}");

        // Mended, it is a profile and nothing is told.
        let mended = "[[profiles]]\nname = \"Bad\"\ntype = \"ssh\"\nhost = \"example.com\"\n";
        fs::write(&file.0, no_detect(mended)).unwrap();
        assert!(setup.reload().shell);
        assert_eq!(told(&setup), [] as [&str; 0]);
        assert!(setup.catalog().find("bad").is_some());
    }

    #[test]
    fn a_setup_without_a_file_has_nothing_to_read_again() {
        let mut setup = without_a_file();
        assert_eq!(setup.reload(), Changes::default());
        assert_eq!(setup.problems(), [] as [&str; 0]);
    }

    #[test]
    fn what_the_command_line_asked_for_is_not_undone_by_the_file() {
        let file = TempFile::holding("reload-args", "");
        let args = Args {
            config: Some(file.0.clone()),
            shell: Some(Shell {
                program: "cmd.exe".into(),
                args: vec!["/q".into()],
                cwd: None,
                env: Vec::new(),
            }),
            ..Args::default()
        };
        let mut setup = Setup::read(args, no_default);
        fs::write(&file.0, "[shell]\nprogram = \"pwsh.exe\"\n").unwrap();
        let changes = setup.reload();
        // The file's shell is a different one, but the program is the one
        // that was asked for.
        assert!(changes.shell);
        assert_eq!(setup.shell().program, std::ffi::OsString::from("cmd.exe"));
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
        assert_eq!(setup.theme(), plain.theme());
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
        // unbind what starts with it first ("g g", "g t", "g T" and "g r"), and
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
                    \"g T\" = \"unbind\"\n\"g t\" = \"unbind\"\n\"g r\" = \"unbind\"\n";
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

    /// The window of a program that has been given nothing is Tabby's: its
    /// scheme, and what Tabby makes of it for the tab bar.
    #[test]
    fn the_default_theme_is_tabbys() {
        let theme = scheme_theme(schemes::DEFAULT);
        assert_eq!(colors_theme(&Colors::default()), theme);
        assert_eq!(theme.foreground, Rgb(0xCA, 0xCA, 0xCA));
        assert_eq!(theme.background, Rgb(0x17, 0x17, 0x17));
        assert_eq!(theme.cursor, Rgb(0xBB, 0xBB, 0xBB));
        assert_eq!(theme.ansi[1], Rgb(0xFF, 0x61, 0x5A));
        assert_eq!(theme.ansi[15], Rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(theme.strip, Rgb(0x0D, 0x0D, 0x0D));
        assert_eq!(theme.strip_text, Rgb(0x7A, 0x7A, 0x7A));
        assert_eq!(theme.tab_line, Rgb(0x65, 0x65, 0x65));
        assert_eq!(theme.accent, theme.ansi[4]);
    }

    #[test]
    fn every_colour_reaches_its_place_in_the_theme() {
        // A colour for each, which says in its red which one it is.
        let colors = Colors {
            foreground: Some([1, 0, 0xF0]),
            background: Some([2, 0, 0xF0]),
            cursor: Some([3, 0, 0xF0]),
            ansi: std::array::from_fn(|index| Some([100 + index as u8, 0, 0xF0])),
            selection: Some([4, 0, 0xF0]),
            search_match: Some([5, 0, 0xF0]),
            current_match: Some([6, 0, 0xF0]),
            hint: Some([12, 0, 0xF0]),
            strip: Some([7, 0, 0xF0]),
            strip_text: Some([8, 0, 0xF0]),
            close_hover: Some([9, 0, 0xF0]),
            separator: Some([10, 0, 0xF0]),
            tab_line: Some([13, 0, 0xF0]),
            accent: Some([11, 0, 0xF0]),
            ..Colors::default()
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
            tab_line: Rgb(13, 0, 0xF0),
            accent: Rgb(11, 0, 0xF0),
            sun: None,
        };
        assert_eq!(colors_theme(&colors), expected);
        // All three parts of a colour, each in its place.
        let colors = Colors {
            cursor: Some([0x12, 0x34, 0x56]),
            ..Colors::default()
        };
        assert_eq!(colors_theme(&colors).cursor, Rgb(0x12, 0x34, 0x56));
    }

    #[test]
    fn every_colour_of_a_sun_reaches_its_place_in_the_theme() {
        let grey = |level| [level; 3];
        let sun = schemes::Sun {
            tint: grey(1),
            tint_deep: grey(2),
            light: grey(3),
            light_soft: grey(4),
            light_pale: grey(5),
            light_deep: grey(6),
            light_ember: grey(7),
        };
        let scheme = Box::leak(Box::new(config::Scheme {
            sun: Some(sun),
            ..schemes::DEFAULT.clone()
        }));
        let grey = |level| Rgb(level, level, level);
        let expected = Sun {
            tint: grey(1),
            tint_deep: grey(2),
            light: grey(3),
            light_soft: grey(4),
            light_pale: grey(5),
            light_deep: grey(6),
            light_ember: grey(7),
        };
        assert_eq!(colors_theme(&Colors::of(scheme)).sun, Some(expected));
    }

    #[test]
    fn solar_paints_its_sky_unless_the_file_says_there_is_to_be_none() {
        let solar = from_text("solar", "[colors]\nscheme = \"Solar\"\n").theme();
        let sun = solar.sun.expect("Solar has a sky");
        assert_eq!(sun.light, Rgb(0xFF, 0x88, 0x2A));
        assert_eq!(sun.tint, Rgb(0x6F, 0xA8, 0x94));
        let text = "[colors]\nscheme = \"Solar\"\nbackdrop = false\n";
        let plain = from_text("solar-plain", text).theme();
        assert_eq!(plain.sun, None);
        assert_eq!(
            Theme {
                sun: Some(sun),
                ..plain
            },
            solar
        );
        // A published scheme has no sky.
        assert_eq!(scheme_theme(schemes::DEFAULT).sun, None);
    }

    #[test]
    fn the_colours_of_the_file_are_the_theme() {
        let text = "[colors]\ncursor = \"#102030\"\naccent = \"#FF8000\"\n\
                    [colors.ansi]\nbright_blue = \"#0000FF\"\n";
        let theme = from_text("colours", text).theme();
        let tabby = scheme_theme(schemes::DEFAULT);
        let mut ansi = tabby.ansi;
        ansi[12] = Rgb(0, 0, 0xFF);
        let expected = Theme {
            cursor: Rgb(0x10, 0x20, 0x30),
            accent: Rgb(0xFF, 0x80, 0),
            ansi,
            ..tabby
        };
        assert_eq!(theme, expected);
    }

    #[test]
    fn the_scheme_of_the_file_is_the_theme_and_the_colours_it_sets_are_still_its_own() {
        let text = "[colors]\nscheme = \"dracula\"\ncursor = \"#102030\"\n";
        let setup = from_text("scheme", text);
        assert_eq!(setup.scheme().name, "Dracula");
        assert_eq!(setup.problems(), [] as [&str; 0]);
        let dracula = schemes::find("Dracula").unwrap();
        let theme = setup.theme();
        assert_eq!(theme.background, Rgb(0x28, 0x2A, 0x36));
        assert_eq!(theme.foreground, Rgb(0xF8, 0xF8, 0xF2));
        assert_eq!(theme.cursor, Rgb(0x10, 0x20, 0x30));
        assert_eq!(
            theme,
            Theme {
                cursor: Rgb(0x10, 0x20, 0x30),
                ..scheme_theme(dracula)
            }
        );
    }

    #[test]
    fn another_scheme_is_shown_with_what_the_file_sets_and_without_its_own_scheme() {
        let setup = from_text(
            "preview",
            "[colors]\nscheme = \"nord\"\ncursor = \"#102030\"\n",
        );
        let gruvbox = schemes::find("Gruvbox Dark").unwrap();
        let shown = setup.theme_for(gruvbox);
        assert_eq!(shown.cursor, Rgb(0x10, 0x20, 0x30));
        assert_eq!(shown.background, scheme_theme(gruvbox).background);
        assert_ne!(shown, setup.theme());
        // What the scheme of the settings gives, it gives back.
        assert_eq!(setup.theme_for(setup.scheme()), setup.theme());
    }

    #[test]
    fn a_scheme_without_a_selection_colour_still_has_one_to_show() {
        let theme = scheme_theme(schemes::DEFAULT);
        assert_eq!(theme.selection, Rgb(0x8F, 0x8F, 0x8F));
        assert_ne!(theme.selection, theme.background);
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
color_scheme = "Night Owl"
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
        assert_eq!(dev.color_scheme.as_deref(), Some("Night Owl"));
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

    /// What a profile that the file says is, or the warnings it got.
    fn read_one(name: &str, body: &str) -> (Option<Profile>, Vec<String>) {
        let text = format!("[[profiles]]\nname = \"P\"\n{body}");
        let mut setup = with_profiles(name, &text, Args::default());
        (named(&mut setup, "P"), told(&setup))
    }

    #[test]
    fn a_profile_that_names_a_scheme_is_drawn_in_its_colours_and_one_that_does_not_in_the_windows()
    {
        let (profile, said) = read_one(
            "scheme",
            "program = \"p.exe\"\ncolor_scheme = \"dracula\"\n",
        );
        assert_eq!(said, [] as [&str; 0]);
        let dracula = schemes::find("Dracula").unwrap();
        assert_eq!(
            profile_theme(&profile.unwrap()),
            Some(scheme_theme(dracula))
        );

        let (profile, said) = read_one("no-scheme", "program = \"p.exe\"\n");
        assert_eq!(said, [] as [&str; 0]);
        assert_eq!(profile_theme(&profile.unwrap()), None);

        // A scheme there is none of is said so when the file is read, and
        // its profile is drawn in the colours of the window.
        let (profile, said) = read_one(
            "odd-scheme",
            "program = \"p.exe\"\ncolor_scheme = \"Dracul\"\n",
        );
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains("unknown colour scheme \"Dracul\""),
            "{said:?}"
        );
        let profile = profile.unwrap();
        assert_eq!(profile.color_scheme, None);
        assert_eq!(profile_theme(&profile), None);
    }

    #[test]
    fn a_profile_that_says_dynamic_title_false_keeps_the_name_it_has() {
        let (profile, said) = read_one("fixed", "program = \"p.exe\"\ndynamic_title = false\n");
        assert_eq!(said, [] as [&str; 0]);
        assert!(!profile.unwrap().dynamic_title);
        let (profile, _) = read_one("dynamic", "program = \"p.exe\"\n");
        assert!(profile.unwrap().dynamic_title);
        let (profile, _) = read_one("on", "program = \"p.exe\"\ndynamic_title = true\n");
        assert!(profile.unwrap().dynamic_title);
    }

    #[test]
    fn a_telnet_profile_is_a_host_and_the_port_telnet_has_unless_it_is_given_another() {
        let (profile, said) = read_one("telnet", "type = \"telnet\"\nhost = \"router.lab\"\n");
        assert_eq!(said, [] as [&str; 0]);
        assert_eq!(profile.unwrap().run, Run::Telnet(Telnet::to("router.lab")));
        let (profile, said) = read_one(
            "telnet-port",
            "type = \"telnet\"\nhost = \"10.0.0.1\"\nport = 2323\n",
        );
        assert_eq!(said, [] as [&str; 0]);
        let mut telnet = Telnet::to("10.0.0.1");
        telnet.port = 2323;
        assert_eq!(profile.unwrap().run, Run::Telnet(telnet));
    }

    #[test]
    fn a_telnet_profile_whose_host_cannot_be_asked_for_is_a_warning_and_is_left_out() {
        let (profile, said) = read_one("telnet-bad", "type = \"telnet\"\nhost = \"-x\"\n");
        assert!(profile.is_none());
        let [said] = &said[..] else {
            panic!("{said:?}");
        };
        assert!(said.starts_with("line "), "{said}");
        assert!(said.contains("profiles: profile \"P\": "), "{said}");
        assert!(said.ends_with("; the profile is ignored"), "{said}");
    }

    #[test]
    fn a_serial_profile_has_the_speed_and_frame_that_most_devices_have_unless_it_says_other() {
        let (profile, said) = read_one("serial", "type = \"serial\"\nport = \"COM3\"\n");
        assert_eq!(said, [] as [&str; 0]);
        assert_eq!(
            profile.unwrap().run,
            Run::Serial(profiles::Serial::on("COM3"))
        );
    }

    #[test]
    fn a_serial_profile_is_read_with_every_key_it_has() {
        let body = "type = \"serial\"\nport = \"COM12\"\nbaud = 9600\nframe = \"7E2\"\n\
                    flow_control = \"rtscts\"\ninput_newline = \"crlf\"\n\
                    output_newline = \"lf_to_crlf\"\nlocal_echo = true\nhex_output = true\n";
        let (profile, said) = read_one("serial-all", body);
        assert_eq!(said, [] as [&str; 0]);
        let Run::Serial(serial) = profile.unwrap().run else {
            panic!("not a serial port");
        };
        assert_eq!(serial.settings.port, "COM12");
        assert_eq!(serial.settings.baud, 9600);
        assert_eq!(serial.settings.frame().to_string(), "7E2");
        assert_eq!(serial.settings.flow_control.to_string(), "rtscts");
        assert_eq!(
            serial.input_newline,
            Some(crate::serial::TypedNewline::CrLf)
        );
        assert_eq!(
            serial.output_newline,
            crate::serial::ReceivedNewline::LfToCrLf
        );
        assert!(serial.local_echo && serial.hex_output);
    }

    #[test]
    fn a_serial_profile_can_give_the_parts_of_the_frame_apart() {
        let body = "type = \"serial\"\nport = \"COM4\"\ndata_bits = 7\nparity = \"even\"\n\
                    stop_bits = 2\ninput_newline = \"keep\"\n";
        let (profile, said) = read_one("serial-parts", body);
        assert_eq!(said, [] as [&str; 0]);
        let Run::Serial(serial) = profile.unwrap().run else {
            panic!("not a serial port");
        };
        assert_eq!(serial.settings.frame().to_string(), "7E2");
        // "keep" is what is typed sent as it is.
        assert_eq!(serial.input_newline, None);
    }

    #[test]
    fn a_frame_that_is_given_with_the_parts_of_one_is_used_and_the_parts_are_warned_of() {
        let body = "type = \"serial\"\nport = \"COM4\"\nframe = \"8N1\"\nparity = \"even\"\n";
        let (profile, said) = read_one("serial-twice", body);
        let Run::Serial(serial) = profile.unwrap().run else {
            panic!("not a serial port");
        };
        assert_eq!(serial.settings.frame().to_string(), "8N1");
        let [said] = &said[..] else {
            panic!("{said:?}");
        };
        assert!(
            said.contains("profiles: profile \"P\": `frame` is given with"),
            "{said}"
        );
    }

    #[test]
    fn a_serial_profile_whose_settings_are_not_any_a_port_has_is_a_warning_and_is_left_out() {
        for (name, setting) in [
            ("serial-frame", "frame = \"9X9\""),
            ("serial-parity", "parity = \"sometimes\""),
            ("serial-flow", "flow_control = \"smoke\""),
            ("serial-newline", "input_newline = \"nl\""),
            ("serial-output", "output_newline = \"all\""),
            // Five data bits and two stop bits are not what a port has.
            ("serial-together", "data_bits = 5\nstop_bits = 2"),
        ] {
            let body = format!("type = \"serial\"\nport = \"COM3\"\n{setting}\n");
            let (profile, said) = read_one(name, &body);
            assert!(profile.is_none(), "{setting}");
            let [said] = &said[..] else {
                panic!("{setting}: {said:?}");
            };
            assert!(said.ends_with("; the profile is ignored"), "{said}");
        }
    }

    #[test]
    fn the_port_of_a_serial_profile_is_a_string_and_the_port_of_a_connection_is_a_number() {
        let (profile, said) = read_one("serial-number", "type = \"serial\"\nport = 3\n");
        assert!(profile.is_none());
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(
            said[0].contains("it is `type = \"serial\"` and has no `port`"),
            "{said:?}"
        );
        assert!(
            said[1].contains("profiles.port: expected the name of a serial port"),
            "{said:?}"
        );
        let body = "type = \"telnet\"\nhost = \"h\"\nport = \"COM3\"\n";
        let (profile, said) = read_one("telnet-string", body);
        // The profile is kept, with the port that telnet has.
        assert_eq!(profile.unwrap().run, Run::Telnet(Telnet::to("h")));
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0]
                .contains("profiles.port: expected a whole number from 1 to 65535, found \"COM3\""),
            "{said:?}"
        );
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

    // The tabs of the last run.

    /// A folder in the temporary folder for the file of the last run's
    /// tabs, which is gone when the test is over.
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str) -> TempFolder {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let number = COUNT.fetch_add(1, Ordering::Relaxed);
            let folder = format!("ferterm-resume-{}-{number}-{name}", process::id());
            TempFolder(env::temp_dir().join(folder))
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn pane_of(program: state::Program, directory: Option<&Path>) -> state::Pane {
        state::Pane {
            program,
            directory: directory.map(Path::to_path_buf),
        }
    }

    /// A file with one tab of the panes `panes` in a row, and the second of
    /// two tabs with `last` in it, shown.
    fn last_run(panes: Vec<state::Pane>, window: Option<state::Window>) -> state::Saved {
        let mut tab = state::Tab::of(panes[0].clone());
        for pane in &panes[1..] {
            tab.layout = state::Node::Split(Box::new(state::Split {
                axis: state::Axis::Vertical,
                share: 30_000,
                first: tab.layout,
                second: state::Node::Pane(pane.clone()),
            }));
        }
        state::Saved {
            tabs: vec![tab],
            active: 0,
            window,
        }
    }

    /// A setup that has the profiles of `text` and `saved` as the tabs of
    /// the last run, and the folder that holds the file of them.
    fn resuming(name: &str, text: &str, saved: &state::Saved) -> (Setup, TempFolder) {
        let folder = TempFolder::new(name);
        let file = state::file_in(&folder.0);
        state::save(&file, std::slice::from_ref(saved)).unwrap();
        let mut setup = with_profiles(name, text, Args::default());
        setup.session_file = Some(file);
        (setup, folder)
    }

    #[test]
    fn without_the_place_for_a_file_of_tabs_there_are_none_to_open_again() {
        let mut setup = without_a_file();
        assert_eq!(setup.session_file(), None);
        assert_eq!(setup.take_resumed(), None);
        assert_eq!(setup.resumed_window(), None);
    }

    #[test]
    fn a_file_of_tabs_that_is_not_there_or_is_damaged_is_no_tabs_and_not_a_problem() {
        let folder = TempFolder::new("not-there");
        let mut setup = with_profiles("resume-none", "", Args::default());
        let file = state::file_in(&folder.0);
        setup.session_file = Some(file.clone());
        let usual = setup.first_profile();
        assert_eq!(setup.take_resumed(), None);
        assert_eq!(setup.first_profile(), usual);
        assert_eq!(told(&setup), [] as [&str; 0]);

        fs::create_dir_all(&folder.0).unwrap();
        fs::write(&file, b"\xff\xfe not a session at all").unwrap();
        let mut setup = with_profiles("resume-damaged", "", Args::default());
        setup.session_file = Some(file);
        assert_eq!(setup.take_resumed(), None);
        assert_eq!(told(&setup), [] as [&str; 0]);
    }

    #[test]
    fn the_first_pane_is_started_with_what_the_last_run_had_in_the_pane_with_the_keyboard() {
        let there = TempFolder::new("there");
        fs::create_dir_all(&there.0).unwrap();
        let saved = last_run(
            vec![
                pane_of(state::Program::Profile("Work".into()), Some(&there.0)),
                pane_of(state::Program::Profile("Play".into()), None),
            ],
            None,
        );
        let text = table("Work", "nu.exe") + &table("Play", "fish.exe");
        let (mut setup, _folder) = resuming("resume-first", &text, &saved);
        let first = setup.first_profile();
        assert_eq!(first.name, "Work");
        assert_eq!(first.directory.as_deref(), Some(there.0.as_path()));
        // Asked again, it is the same, and the tabs are still to be had.
        assert_eq!(setup.first_profile(), first);
        let restored = setup.take_resumed().expect("there are tabs");
        assert_eq!(restored.tabs.len(), 1);
        assert_eq!(restored.pane_count(), 2);
        // The first of them is started as the first pane is.
        let start = restored.first().unwrap();
        assert_eq!(start.profile.as_ref(), Some(&first));
        assert_eq!(setup.take_resumed(), None);
        assert_eq!(told(&setup), [] as [&str; 0]);
    }

    #[test]
    fn the_windows_after_the_first_are_handed_over_after_it_and_those_without_tabs_are_not() {
        let place = |x: i32| state::Window {
            width: 900,
            height: 600,
            position: Some((x, 0)),
            maximised: false,
        };
        let window = |name: &str, x: i32| {
            let pane = pane_of(state::Program::Profile(name.into()), None);
            last_run(vec![pane], Some(place(x)))
        };
        let empty = state::Saved::default();
        let windows = [empty, window("Work", 10), window("Play", 20), window("Work", 30)];
        let folder = TempFolder::new("resume-windows");
        let file = state::file_in(&folder.0);
        state::save(&file, &windows).unwrap();
        let text = table("Work", "nu.exe") + &table("Play", "fish.exe");
        let mut setup = with_profiles("resume-windows", &text, Args::default());
        setup.session_file = Some(file);

        // The first window with tabs is the first window, and what starts
        // the first pane is what it had.
        assert_eq!(setup.resumed_window(), Some(place(10)));
        let first = setup.first_profile();
        assert_eq!(first.name, "Work");
        let restored = setup.take_resumed().unwrap();
        assert_eq!(restored.window, Some(place(10)));
        let more = setup.take_more_resumed();
        let places: Vec<_> = more.iter().map(|restored| restored.window).collect();
        assert_eq!(places, [Some(place(20)), Some(place(30))]);
        // Numbered from 0 as the first is, which is for the window to change.
        assert!(more.iter().all(|restored| restored.next_number() == 1));
        assert_eq!(setup.take_more_resumed(), []);
        assert_eq!(setup.take_resumed(), None);
    }

    #[test]
    fn a_profile_that_is_gone_is_the_default_one_in_the_same_directory_and_is_told_once() {
        let there = TempFolder::new("gone-there");
        fs::create_dir_all(&there.0).unwrap();
        let ghost = pane_of(state::Program::Profile("Ghost".into()), Some(&there.0));
        let saved = last_run(vec![ghost.clone(), ghost], None);
        let (mut setup, _folder) = resuming("resume-ghost", "", &saved);
        let usual = setup.profile();
        let first = setup.first_profile();
        assert_eq!(first.run, usual.run);
        assert_eq!(first.directory.as_deref(), Some(there.0.as_path()));
        let restored = setup.take_resumed().unwrap();
        for (_, start) in restored.shown() {
            assert_eq!(start.profile.as_ref().unwrap().run, usual.run);
        }
        // A notice, which has no heading as the file's own warnings have.
        let said = setup.problems();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("\"Ghost\""), "{said:?}");
    }

    #[test]
    fn a_directory_that_is_gone_is_left_to_the_profile_and_so_is_one_of_a_connection() {
        let gone = TempFolder::new("gone-dir");
        let saved = last_run(
            vec![
                pane_of(state::Program::Profile("Work".into()), Some(&gone.0)),
                pane_of(state::Program::Default, Some(&gone.0)),
            ],
            None,
        );
        let text = "[[profiles]]\nname = \"Work\"\nprogram = \"nu.exe\"\ndirectory = \"C:/own\"\n";
        let (mut setup, _folder) = resuming("resume-gone-dir", text, &saved);
        let first = setup.first_profile();
        assert_eq!(first.directory.as_deref(), Some(Path::new("C:/own")));
        let restored = setup.take_resumed().unwrap();
        let usual = restored.tabs[0].starts.values().find(|start| start.profile != Some(first.clone()));
        assert_eq!(usual.unwrap().profile.as_ref().unwrap().directory, None);
    }

    #[test]
    fn a_connection_that_was_typed_is_made_again_as_the_list_of_profiles_makes_it() {
        let saved = last_run(
            vec![
                pane_of(state::Program::Default, None),
                pane_of(state::Program::Connect("ada@example.com:2222".into()), None),
            ],
            None,
        );
        let (mut setup, _folder) = resuming("resume-connect", "", &saved);
        let _ = setup.first_profile();
        let restored = setup.take_resumed().unwrap();
        let connections: Vec<&Profile> = restored
            .shown()
            .filter_map(|(_, start)| start.profile.as_ref())
            .filter(|profile| profile.run.is_connection())
            .collect();
        assert_eq!(connections.len(), 1);
        assert_eq!(connections[0].name, "ada@example.com:2222");
        assert!(matches!(connections[0].run, Run::Ssh(_)));

        // A Telnet connection and a serial port are made again the same way.
        let saved = last_run(
            vec![
                pane_of(state::Program::Default, None),
                pane_of(state::Program::Connect("telnet://example.com:2323".into()), None),
                pane_of(state::Program::Connect("COM3:9600".into()), None),
            ],
            None,
        );
        let (mut setup, _folder) = resuming("resume-links", "", &saved);
        let _ = setup.first_profile();
        let restored = setup.take_resumed().unwrap();
        let mut made: Vec<Profile> = restored
            .shown()
            .filter_map(|(_, start)| start.profile.clone())
            .filter(|profile| profile.run.is_connection())
            .collect();
        made.sort_by_key(|profile| profile.name.clone());
        assert_eq!(made.len(), 2);
        assert_eq!(made[0].name, "COM3");
        let Run::Serial(serial) = &made[0].run else {
            panic!("{:?}", made[0]);
        };
        assert_eq!(serial.settings.baud, 9600);
        let Run::Telnet(telnet) = &made[1].run else {
            panic!("{:?}", made[1]);
        };
        assert_eq!((telnet.host.as_str(), telnet.port), ("example.com", 2323));
        // Where that cannot be read as one, it is the default profile.
        let saved = last_run(
            vec![pane_of(state::Program::Connect("-oProxyCommand=x".into()), None)],
            None,
        );
        let (mut setup, _folder) = resuming("resume-connect-bad", "", &saved);
        assert!(!setup.first_profile().run.is_connection());
    }

    #[test]
    fn a_first_pane_that_cannot_be_started_gives_way_to_the_default_in_its_directory() {
        let there = TempFolder::new("fall-there");
        fs::create_dir_all(&there.0).unwrap();
        let saved = last_run(
            vec![pane_of(state::Program::Profile("Work".into()), Some(&there.0))],
            None,
        );
        let (mut setup, _folder) = resuming("resume-fall", &table("Work", "nu.exe"), &saved);
        let usual = setup.profile();
        assert_eq!(setup.first_profile().name, "Work");
        let why = "cannot start nu.exe: no such program";
        let next = setup.start_failed(why.to_owned()).unwrap();
        assert_eq!(next.run, usual.run);
        assert_eq!(next.directory.as_deref(), Some(there.0.as_path()));
        assert_eq!(
            setup.problems(),
            [format!("{why}; the default profile is used instead")]
        );
    }

    #[test]
    fn the_window_of_the_last_run_comes_with_its_tabs() {
        let window = state::Window {
            width: 900,
            height: 600,
            position: Some((10, 20)),
            maximised: false,
        };
        let saved = last_run(vec![pane_of(state::Program::Default, None)], Some(window));
        let (mut setup, _folder) = resuming("resume-window", "", &saved);
        assert_eq!(setup.resumed_window(), Some(window));
        assert_eq!(setup.take_resumed().unwrap().window, Some(window));
    }

    #[test]
    fn a_setup_that_is_read_is_not_given_a_file_of_tabs_whatever_the_settings_say() {
        // Where the file is is the platform's, and found by `load`.
        let setup = with_profiles("resume-read", "[session]\nrestore = true\n", Args::default());
        assert_eq!(setup.session_file(), None);
    }
}
