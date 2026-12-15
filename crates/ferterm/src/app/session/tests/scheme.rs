//! Tests of the colour scheme as a session has it: the scheme the window is
//! to be shown in, the list that the user chooses another from, and what
//! becomes of the scheme that is chosen.

use super::modal::{nothing_is_up, patches};
use super::*;
use crate::config::{Scheme, schemes};

const CHOOSE: Command = Command::ChooseColorScheme;

fn scheme_named(name: &str) -> &'static Scheme {
    schemes::find(name).unwrap_or_else(|| panic!("no scheme is called {name}"))
}

/// The scheme the window is asked to be shown in, by its name.
fn shown(session: &Session) -> &'static str {
    session.color_scheme().name
}

/// The names that the list of schemes shows, from its first row down, after
/// having checked that the list is up.
fn listed(session: &mut Session) -> Vec<String> {
    let rows = patches(session);
    assert!(
        rows[0].starts_with("scheme:"),
        "no list of schemes: {rows:?}"
    );
    let all = schemes::ALL.iter().map(|scheme| scheme.name);
    let name = |row: &String| {
        let row = row.trim_start();
        all.clone()
            .filter(|name| row.starts_with(name))
            .max_by_key(|name| name.len())
            .unwrap_or("")
            .to_owned()
    };
    rows[1..].iter().map(name).collect()
}

#[test]
fn a_session_shows_the_scheme_it_is_told_is_in_use() {
    let (mut session, _shells) = session();
    // Before it is told, the one that the program has without a file.
    assert_eq!(shown(&session), "Tabby Default");
    assert!(std::ptr::eq(session.color_scheme(), schemes::DEFAULT));
    session.set_color_scheme(scheme_named("Nord"));
    assert_eq!(shown(&session), "Nord");
    assert_eq!(session.take_kept_scheme(), None);
    close(session);
}

#[test]
fn the_command_puts_up_the_list_with_the_scheme_in_use_selected_and_shown() {
    let (mut session, _shells) = session();
    session.set_color_scheme(scheme_named("Nord"));
    assert!(nothing_is_up(&mut session));
    session.execute(CHOOSE);

    let rows = patches(&mut session);
    assert_eq!(rows[0], "scheme:");
    assert!(session.takes_text());
    assert_eq!(session.overlay().cursor, Some((8, 0)));
    // It is on the rows, and nothing has changed yet.
    assert!(rows.iter().any(|row| row.contains("Nord  ")), "{rows:?}");
    assert!(
        rows.iter().any(|row| row.ends_with("dark, in use")),
        "{rows:?}"
    );
    assert_eq!(shown(&session), "Nord");
    assert_eq!(session.take_kept_scheme(), None);
    // The mode is what it was beneath the list.
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn moving_the_selection_shows_each_scheme_and_escape_puts_the_scheme_in_use_back() {
    let (mut session, _shells) = session();
    session.execute(CHOOSE);
    assert_eq!(shown(&session), "Tabby Default");

    press(&mut session, "down");
    assert_eq!(shown(&session), schemes::ALL[1].name);
    press(&mut session, "down");
    assert_eq!(shown(&session), schemes::ALL[2].name);
    press(&mut session, "up");
    assert_eq!(shown(&session), schemes::ALL[1].name);
    press(&mut session, "end");
    assert_eq!(shown(&session), schemes::ALL[schemes::ALL.len() - 1].name);
    // Seen, and not chosen: nothing is kept for the file.
    assert_eq!(session.take_kept_scheme(), None);

    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert_eq!(shown(&session), "Tabby Default");
    assert_eq!(session.take_kept_scheme(), None);
    // The keyboard is the shell's again.
    assert!(session.takes_text());
    close(session);
}

#[test]
fn enter_keeps_the_scheme_that_is_shown_and_says_so_once() {
    let (mut session, _shells) = session();
    session.execute(CHOOSE);
    press(&mut session, "down down");
    let third = &schemes::ALL[2];
    assert_eq!(shown(&session), third.name);

    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    // The list is gone and the window stays as it was shown: it is the
    // scheme in use now.
    assert_eq!(shown(&session), third.name);
    let kept = session.take_kept_scheme().expect("a scheme was chosen");
    assert!(std::ptr::eq(kept, third));
    assert_eq!(session.take_kept_scheme(), None);
    assert_eq!(shown(&session), third.name);

    // The list opens on it the next time.
    session.execute(CHOOSE);
    assert!(listed(&mut session).contains(&third.name.to_owned()));
    let in_use: Vec<String> = patches(&mut session)
        .into_iter()
        .filter(|row| row.ends_with("in use"))
        .collect();
    assert_eq!(in_use.len(), 1, "{in_use:?}");
    assert!(in_use[0].trim_start().starts_with(third.name), "{in_use:?}");
    assert_eq!(shown(&session), third.name);
    close(session);
}

#[test]
fn choosing_the_scheme_that_is_in_use_is_a_choice_too() {
    let (mut session, _shells) = session();
    session.set_color_scheme(scheme_named("Dracula"));
    session.execute(CHOOSE);
    press(&mut session, "enter");
    let kept = session.take_kept_scheme().unwrap();
    assert_eq!(kept.name, "Dracula");
    close(session);
}

#[test]
fn what_is_typed_narrows_the_list_and_shows_the_best_find() {
    let (mut session, _shells) = session();
    session.execute(CHOOSE);
    for c in "solarized".chars() {
        session.key_press(Key::Char(c), NO_MODS);
    }
    assert_eq!(listed(&mut session), ["Solarized Dark", "Solarized Light"]);
    assert_eq!(shown(&session), "Solarized Dark");
    press(&mut session, "down");
    assert_eq!(shown(&session), "Solarized Light");
    press(&mut session, "enter");
    assert_eq!(session.take_kept_scheme().unwrap().name, "Solarized Light");
    close(session);
}

#[test]
fn solar_is_found_before_the_schemes_whose_names_begin_with_it() {
    let (mut session, _shells) = session();
    session.execute(CHOOSE);
    for c in "solar".chars() {
        session.key_press(Key::Char(c), NO_MODS);
    }
    assert_eq!(
        listed(&mut session),
        ["Solar", "Solarized Dark", "Solarized Light"]
    );
    assert_eq!(shown(&session), "Solar");
    press(&mut session, "enter");
    assert_eq!(session.take_kept_scheme().unwrap().name, "Solar");
    close(session);
}

#[test]
fn where_nothing_is_found_the_scheme_in_use_is_shown_and_enter_chooses_nothing() {
    let (mut session, _shells) = session();
    session.set_color_scheme(scheme_named("Nord"));
    session.execute(CHOOSE);
    press(&mut session, "down");
    assert_ne!(shown(&session), "Nord");
    for c in "zzzz".chars() {
        session.key_press(Key::Char(c), NO_MODS);
    }
    assert_eq!(shown(&session), "Nord");
    press(&mut session, "enter");
    assert_eq!(session.take_kept_scheme(), None);
    // The list is still up, to be put right.
    assert_eq!(patches(&mut session)[0], "scheme: zzzz");
    press(&mut session, "esc");
    assert_eq!(shown(&session), "Nord");
    close(session);
}

#[test]
fn the_list_is_found_in_the_palette_and_run_from_there() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+p");
    for c in "choose_color".chars() {
        session.key_press(Key::Char(c), NO_MODS);
    }
    assert_eq!(
        patches(&mut session)[1].split_whitespace().next(),
        Some("choose_color_scheme")
    );
    press(&mut session, "enter");
    assert_eq!(patches(&mut session)[0], "scheme:");
    assert_eq!(shown(&session), "Tabby Default");
    close(session);
}

#[test]
fn no_key_runs_the_command_in_any_mode() {
    let keymap = Keymap::default();
    for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
        let bound = keymap.bindings(mode);
        assert!(
            bound.iter().all(|&(_, command)| command != CHOOSE),
            "{mode:?}"
        );
    }
}

#[test]
fn a_list_that_is_taken_down_any_other_way_leaves_the_scheme_in_use_shown() {
    // A command run from elsewhere, as a click in the strip does.
    let (mut session, _shells) = session();
    session.execute(CHOOSE);
    press(&mut session, "down");
    assert_ne!(shown(&session), "Tabby Default");
    session.execute(Command::NewTab);
    assert!(nothing_is_up(&mut session));
    assert_eq!(shown(&session), "Tabby Default");
    assert_eq!(session.take_kept_scheme(), None);
    close(session);

    // The focus moves to another pane.
    let (mut session, _shells) = three_panes();
    session.execute(CHOOSE);
    press(&mut session, "down");
    assert_ne!(shown(&session), "Tabby Default");
    session.focus_pane(PaneId(0));
    assert!(nothing_is_up(&mut session));
    assert_eq!(shown(&session), "Tabby Default");
    assert_eq!(session.take_kept_scheme(), None);
    close(session);
}

#[test]
fn the_list_is_the_palette_with_other_entries_in_a_window_of_any_size() {
    let (mut session, _shells) = three_panes();
    session.execute(CHOOSE);
    // Three rows of ten cells: what is typed and two schemes, in their
    // order, with as much of their names as there is room for.
    let rows = patches(&mut session);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], "scheme:");
    press(&mut session, "down");
    assert_eq!(shown(&session), schemes::ALL[1].name);
    close(session);
}
