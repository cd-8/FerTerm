//! The settings as the windows have them: the config file read again when
//! it was saved, for every window, and what the windows ask to be written
//! in it.
//!
//! The file is one, and what is made of it is the same for every window, so
//! it is read once and each window is given what is different in it. What
//! the windows ask to be written, a profile or a setting, a colour scheme
//! that was chosen from a list, is written whichever window asked, and then
//! read again at once, for all of them: a profile that one window saved is in
//! the lists of the others as soon as it is.
//!
//! A notice is told in the window it is about: the one that asked for what
//! was written, and where it is about the file as a whole, the one that had
//! the keyboard last.

use std::io;

use winit::event_loop::EventLoopProxy;

use super::{Windows, latest_focus};
use crate::app::Wake;
use crate::app::Starter;
use crate::app::session::ProfileChange;
use crate::app::setup::Setup;
use crate::app::ui::Reloaded;
use crate::app::listen_for_hotkey;
use crate::watch;

/// The watch on the config file, which wakes the event loop when the file
/// has been saved.
pub struct ConfigWatch {
    /// The watch, while there is one: there is not where the file's folder
    /// is not there yet.
    watcher: Option<watch::Watcher>,
    /// The way to wake the event loop from another thread.
    proxy: EventLoopProxy<Wake>,
}

impl ConfigWatch {
    pub fn new(proxy: EventLoopProxy<Wake>) -> ConfigWatch {
        ConfigWatch {
            watcher: None,
            proxy,
        }
    }

    /// Has the config file watched, if it is not yet, so that it is read
    /// again each time it is saved. A file whose folder is not there cannot
    /// be: this is asked again where the folder may have been made. Where
    /// there is no file, there is nothing to watch.
    pub fn ensure(&mut self, setup: &Setup) {
        if self.watcher.is_some() {
            return;
        }
        let Some(file) = setup.file() else {
            return;
        };
        let proxy = self.proxy.clone();
        let wake = move || {
            // Fails only once the event loop is gone, when nobody is left
            // to wake.
            let _ = proxy.send_event(Wake::ConfigChanged);
        };
        match watch::watch(file, wake) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => eprintln!("ferterm: cannot watch the config file for changes: {error}"),
        }
    }

    /// Whether the file is watched.
    pub fn is_watching(&self) -> bool {
        self.watcher.is_some()
    }

    /// Has the file read again, as the watch would if it were to say that the
    /// file was saved.
    pub fn wake(&self) {
        // Fails only once the event loop is gone.
        let _ = self.proxy.send_event(Wake::ConfigChanged);
    }
}

impl Windows {
    /// The window that is to be told what is about the file as a whole: the
    /// one that had the keyboard last.
    fn latest(&self) -> Option<usize> {
        let focused: Vec<u64> = self.uis.iter().map(|ui| ui.focused_at).collect();
        latest_focus(&focused)
    }

    /// Opens the config file in the user's editor for the window `at`, making
    /// it first if there is none. The file and its folder are there now, if
    /// they were not, and so can be watched.
    pub(super) fn open_config_file(&mut self, setup: &Setup, at: usize) {
        match setup.open_file() {
            Ok(()) => self.watch.ensure(setup),
            Err(said) => self.uis[at].session.notify(vec![said]),
        }
    }

    /// Writes what the windows asked to put in the config file since the
    /// last time: a colour scheme that was chosen from the list, which is
    /// made the settings' own, and what the page of settings asked for, and
    /// gives each page the file as it is now. A setting that cannot be
    /// written is told on the page, and a scheme in a notice.
    ///
    /// The file is read again for what it sets as it is when it is saved:
    /// where it was written and nothing is watching it yet, that is asked
    /// for here, as the watch is what would ask.
    pub(super) fn follow_settings(&mut self, setup: &mut Setup) {
        for ui in &mut self.uis {
            if let Some(kept) = ui.session.take_kept_scheme() {
                match setup.keep_scheme(kept) {
                    Ok(()) => self.watch.ensure(setup),
                    Err(said) => ui.session.notify(vec![said]),
                }
            }
            let mut written = false;
            for change in ui.session.take_setting_changes() {
                match setup.write_setting(&change) {
                    Ok(()) => written = true,
                    Err(said) => ui.session.setting_refused(&said),
                }
            }
            if written {
                let watching = self.watch.is_watching();
                self.watch.ensure(setup);
                if !watching {
                    self.watch.wake();
                }
                ui.session.settings_file_changed();
            }
            if ui.session.take_settings_wanted() {
                let (file, text) = setup.settings_file();
                ui.session.set_settings_file(file, text);
            }
        }
    }

    /// Has `setup` write what the user asked of the profiles of the config
    /// file since the last time, in the order they asked, and then has the
    /// file read again at once, so that the lists of every window have what
    /// was written without waiting for the watcher to say that the file was
    /// saved.
    ///
    /// Told in a notice of the window that asked: that a profile was saved
    /// or deleted, and what the file says that is wrong, if anything is. A
    /// profile that cannot be written is not lost: a notice says why, and the
    /// form is open again as it was filled in.
    pub(super) fn follow_profile_changes(&mut self, setup: &mut Setup, starter: &mut Starter) {
        let mut asked = Vec::new();
        for ui in &mut self.uis {
            let id = ui.id();
            asked.extend(
                ui.session
                    .take_profile_changes()
                    .into_iter()
                    .map(|change| (id, change)),
            );
        }
        for (id, change) in asked {
            let (written, done) = match &change {
                ProfileChange::Save { replacing, profile } => (
                    setup.save_profile(replacing.as_deref(), profile),
                    format!("Saved the profile {}", profile.name),
                ),
                ProfileChange::Delete(name) => (
                    setup.delete_profile(name),
                    format!("Deleted the profile {name}"),
                ),
            };
            if written.is_ok() {
                self.watch.ensure(setup);
                self.config_changed(setup, starter);
            }
            // The window may be closed by now, which is the whole of it.
            let Some(at) = self.index_of(id) else {
                continue;
            };
            let session = &mut self.uis[at].session;
            match (written, change) {
                (Ok(()), _) => {
                    let mut lines = vec![done];
                    lines.extend(setup.problems());
                    session.notify(lines);
                }
                (Err(why), ProfileChange::Save { replacing, profile }) => {
                    session.reopen_profile_form(replacing.as_deref(), &profile, why);
                }
                (Err(why), ProfileChange::Delete(_)) => session.notify(vec![why]),
            }
        }
    }

    /// The config file was saved: reads it again and gives every window,
    /// and `starter`, what is different in it, and no more. What is wrong
    /// with the file is told in a notice, as at the start.
    pub fn config_changed(&mut self, setup: &mut Setup, starter: &mut Starter) {
        for ui in &mut self.uis {
            ui.session.settings_file_changed();
        }
        let changes = setup.reload();
        let mut told = Vec::new();
        // What is asked for once, and not by each window: the fonts are read
        // from the disk, and what is wrong with the bindings is told each
        // time they are asked for, whether or not they changed.
        let fonts = if changes.fonts {
            match setup.fonts() {
                Ok(fonts) => Some(fonts),
                Err(said) => {
                    told.push(said);
                    None
                }
            }
        } else {
            None
        };
        let keymap = setup.keymap();
        if let Some(fonts) = &fonts {
            self.parts.fonts = fonts.clone();
        }
        if changes.keys {
            self.parts.keymap = keymap.clone();
        }
        let catalog = changes.shell.then(|| {
            // The profile first, which is worked out from the catalog that
            // the windows are then given.
            starter.profile = setup.profile();
            setup.catalog()
        });
        if let Some(catalog) = &catalog {
            self.parts.catalog = catalog.clone();
        }
        if changes.scrollback {
            starter.scrollback = setup.scrollback();
        }
        let reload = Reloaded {
            changes: &changes,
            setup,
            fonts: fonts.as_ref(),
            keymap: &keymap,
            catalog: catalog.as_ref(),
            starter,
        };
        for ui in &mut self.uis {
            ui.reloaded(&reload);
        }
        if changes.hotkey {
            // The old one goes first, since the new one may be the same key
            // with another modifier or the same key held by this listener.
            self.hotkey = None;
            self.hotkey = listen_for_hotkey(setup, &self.proxy);
        }
        let mut problems = setup.problems();
        problems.append(&mut told);
        for line in &problems {
            eprintln!("ferterm: {line}");
        }
        if !problems.is_empty()
            && let Some(at) = self.latest()
        {
            self.uis[at].session.notify(problems);
        }
    }
}
