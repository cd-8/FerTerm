//! Tests of the profiles that are made, changed and deleted from the
//! program, as far as the session goes: what each command opens, what a
//! filled form comes to, and what is recorded for the file.

use std::ffi::OsString;

use super::modal::{nothing_is_up, patches};
use super::*;
use crate::config::Kind;
use crate::profiles::{Catalog, OnExit, Profile, Ssh};

/// A profile for `cmd.exe`.
fn cmd(name: &str) -> Profile {
    let args: Vec<OsString> = vec!["/d".into(), "/k".into()];
    Profile {
        name: name.to_owned(),
        ..Profile::program("cmd.exe", args)
    }
}

/// An SSH connection to `work.example.com`, in a group if one is given.
fn ssh(name: &str, group: Option<&str>) -> Profile {
    let ssh = Ssh {
        user: Some("me".to_owned()),
        port: Some(22),
        ..Ssh::to("work.example.com")
    };
    Profile {
        name: name.to_owned(),
        group: group.map(str::to_owned),
        ..Profile::connecting(ssh)
    }
}

/// Two profiles of a config file, and one shell that the machine has.
fn catalog() -> Catalog {
    let own = vec![cmd("Quiet"), ssh("Work", Some("Work"))];
    Catalog::new(own, Some(|| vec![cmd("Detected")]), OnExit::Auto)
}

fn session_with_profiles() -> (Session, Shells) {
    let (mut session, shells) = session();
    session.set_profiles(catalog());
    (session, shells)
}

/// Every row that the window has to show over the pane.
fn shown(session: &mut Session) -> Vec<String> {
    patches(session)
}

/// Whether a form is up, which is that its title is the top row.
fn form_titled(session: &mut Session, title: &str) -> bool {
    shown(session)
        .first()
        .is_some_and(|row| row.trim_start().starts_with(title))
}

/// The value of the field that is called `label` in the form that is up: what
/// is on its row after the label, without the blanks round it.
fn value_of(session: &mut Session, label: &str) -> Option<String> {
    let rows = shown(session);
    let row = rows
        .iter()
        .find(|row| row.trim_start().starts_with(label))?;
    Some(row.trim_start()[label.len()..].trim().to_owned())
}

/// Moves the focus of the form that is up to the field called `label`.
fn focus(session: &mut Session, label: &str) {
    for _ in 0..40 {
        let overlay = session.overlay();
        let focused = overlay
            .highlights
            .iter()
            .find(|run| run.kind == HighlightKind::Chosen)
            .map(|run| usize::from(run.row));
        let rows = patches(session);
        let at_label = focused
            .and_then(|row| rows.get(row))
            .is_some_and(|row| row.trim_start().starts_with(label));
        if at_label {
            return;
        }
        press(session, "tab");
    }
    panic!("no field {label:?} to focus");
}

/// Types `text` in the field called `label` of the form that is up, in the
/// place of what is there.
fn fill(session: &mut Session, label: &str, text: &str) {
    focus(session, label);
    press(session, "ctrl+u");
    session.type_text(text);
}

/// The profile that the form comes to, which is what Enter records.
fn recorded(session: &mut Session) -> Vec<ProfileChange> {
    press(session, "enter");
    session.take_profile_changes()
}

fn work_as_the_file_has_it() -> config::Profile {
    let mut table = config::Profile {
        name: "Work".to_owned(),
        group: Some("Work".to_owned()),
        kind: Kind::Ssh,
        ..config::Profile::default()
    };
    table.ssh.host = "work.example.com".to_owned();
    table.ssh.port = Some(22);
    table.ssh.user = Some("me".to_owned());
    table
}

// The form of a new profile.

#[test]
fn new_profile_opens_the_form_of_an_ssh_connection_with_the_name_in_focus() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::NewProfile);
    assert!(form_titled(&mut session, "New profile"));
    assert_eq!(
        value_of(&mut session, "Type").as_deref(),
        Some("\u{2039} SSH \u{203a}")
    );
    assert!(value_of(&mut session, "Host").is_some());
    assert!(value_of(&mut session, "Program").is_none());
    // What is typed goes to the name.
    assert!(session.takes_text());
    session.type_text("Build");
    assert_eq!(value_of(&mut session, "Name").as_deref(), Some("Build"));
    close(session);
}

#[test]
fn a_form_that_is_filled_in_and_entered_records_the_profile_for_the_file_and_closes() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::NewProfile);
    session.type_text("Build box");
    fill(&mut session, "Group", "Lab");
    fill(&mut session, "Host", "build.example.com");
    fill(&mut session, "User", "ci");
    fill(&mut session, "Port", "2200");
    focus(&mut session, "Agent forwarding");
    press(&mut session, "space");
    assert!(session.take_profile_changes().is_empty());
    let changes = recorded(&mut session);
    assert!(nothing_is_up(&mut session));

    let mut table = config::Profile {
        name: "Build box".to_owned(),
        group: Some("Lab".to_owned()),
        kind: Kind::Ssh,
        ..config::Profile::default()
    };
    table.ssh.host = "build.example.com".to_owned();
    table.ssh.user = Some("ci".to_owned());
    table.ssh.port = Some(2200);
    table.ssh.agent_forwarding = true;
    assert_eq!(
        changes,
        [ProfileChange::Save {
            replacing: None,
            profile: Box::new(table)
        }]
    );
    // Each is given once.
    assert!(session.take_profile_changes().is_empty());
    close(session);
}

#[test]
fn a_form_that_comes_to_nothing_stays_up_with_what_is_wrong_and_records_nothing() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::NewProfile);
    // No name.
    press(&mut session, "enter");
    assert!(form_titled(&mut session, "New profile"));
    let rows = shown(&mut session).join("\n");
    assert!(rows.contains("name"), "{rows}");
    assert!(session.take_profile_changes().is_empty());
    // A name that is there already, in another case.
    session.type_text("quiet");
    fill(&mut session, "Host", "h.example.com");
    press(&mut session, "enter");
    let rows = shown(&mut session).join("\n");
    assert!(rows.contains("is there already"), "{rows}");
    assert!(session.take_profile_changes().is_empty());
    // A number that is none.
    fill(&mut session, "Name", "Other");
    fill(&mut session, "Port", "ssh");
    press(&mut session, "enter");
    let rows = shown(&mut session).join("\n");
    assert!(rows.contains("Port: \"ssh\""), "{rows}");
    // Put right, it goes through.
    fill(&mut session, "Port", "");
    let changes = recorded(&mut session);
    assert_eq!(changes.len(), 1);
    assert!(nothing_is_up(&mut session));
    close(session);
}

#[test]
fn escape_leaves_the_form_and_records_nothing() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::NewProfile);
    session.type_text("Never");
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert!(session.take_profile_changes().is_empty());
    close(session);
}

// Changing a profile.

#[test]
fn edit_profile_lists_the_profiles_and_opens_the_form_of_the_one_chosen() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::EditProfile);
    let rows = shown(&mut session);
    assert_eq!(rows[0], "edit profile:");
    assert!(rows[1].starts_with(" Quiet"), "{rows:?}");
    assert!(rows[2].starts_with(" Work \u{203a} Work"), "{rows:?}");
    assert!(rows[3].starts_with(" Detected"), "{rows:?}");
    assert_eq!(rows.len(), 4, "{rows:?}");

    session.type_text("quiet");
    press(&mut session, "enter");
    assert!(form_titled(&mut session, "Edit profile Quiet"));
    assert_eq!(
        value_of(&mut session, "Type").as_deref(),
        Some("\u{2039} Local \u{203a}")
    );
    assert_eq!(
        value_of(&mut session, "Program").as_deref(),
        Some("cmd.exe")
    );
    assert_eq!(
        value_of(&mut session, "Arguments").as_deref(),
        Some("/d /k")
    );
    close(session);
}

#[test]
fn a_profile_of_the_file_that_is_changed_replaces_the_one_it_was_opened_on_by_its_name() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::EditProfile);
    session.type_text("work");
    press(&mut session, "enter");
    assert!(form_titled(&mut session, "Edit profile Work"));
    // Nothing changed: the profile is as the file has it.
    let changes = recorded(&mut session);
    assert_eq!(
        changes,
        [ProfileChange::Save {
            replacing: Some("Work".to_owned()),
            profile: Box::new(work_as_the_file_has_it())
        }]
    );

    // Renamed, it is still the one that is replaced.
    session.execute(Command::EditProfile);
    session.type_text("work");
    press(&mut session, "enter");
    fill(&mut session, "Name", "Office");
    let changes = recorded(&mut session);
    let [ProfileChange::Save { replacing, profile }] = &changes[..] else {
        panic!("{changes:?}");
    };
    assert_eq!(replacing.as_deref(), Some("Work"));
    assert_eq!(profile.name, "Office");
    close(session);
}

#[test]
fn a_profile_may_keep_its_own_name_and_not_another_ones_when_it_is_changed() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::EditProfile);
    session.type_text("quiet");
    press(&mut session, "enter");
    fill(&mut session, "Name", "QUIET");
    // Its own name in another case.
    assert_eq!(recorded(&mut session).len(), 1);

    session.execute(Command::EditProfile);
    session.type_text("quiet");
    press(&mut session, "enter");
    fill(&mut session, "Name", "work");
    press(&mut session, "enter");
    let rows = shown(&mut session).join("\n");
    assert!(rows.contains("is there already"), "{rows}");
    assert!(session.take_profile_changes().is_empty());
    close(session);
}

#[test]
fn a_shell_that_was_found_is_made_a_new_profile_by_its_form() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::EditProfile);
    session.type_text("detected");
    press(&mut session, "enter");
    // There is no table to change: this is a new profile.
    assert!(form_titled(&mut session, "New profile"));
    assert_eq!(value_of(&mut session, "Name").as_deref(), Some("Detected"));
    assert_eq!(
        value_of(&mut session, "Program").as_deref(),
        Some("cmd.exe")
    );
    let changes = recorded(&mut session);
    let [ProfileChange::Save { replacing, profile }] = &changes[..] else {
        panic!("{changes:?}");
    };
    assert_eq!(*replacing, None);
    assert_eq!(profile.name, "Detected");
    assert_eq!(profile.kind, Kind::Program);
    assert_eq!(profile.program.as_deref(), Some("cmd.exe"));
    close(session);
}

// Deleting a profile.

#[test]
fn delete_profile_lists_the_profiles_of_the_file_and_asks_before_it_deletes() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::DeleteProfile);
    let rows = shown(&mut session);
    assert_eq!(rows[0], "delete profile:");
    // The shell that was found is in no file.
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(rows[1].starts_with(" Quiet"), "{rows:?}");

    session.type_text("work");
    press(&mut session, "enter");
    let question = session.overlay().prompt.clone();
    assert_eq!(
        question.as_deref(),
        Some("Delete the profile Work? Enter to delete, Esc to keep it")
    );
    // No: nothing is recorded.
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert!(session.take_profile_changes().is_empty());

    // Yes.
    session.execute(Command::DeleteProfile);
    session.type_text("work");
    press(&mut session, "enter");
    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(
        session.take_profile_changes(),
        [ProfileChange::Delete("Work".to_owned())]
    );
    close(session);
}

#[test]
fn nothing_is_deleted_where_the_file_has_no_profiles() {
    let (mut session, _shells) = session();
    session.execute(Command::DeleteProfile);
    assert!(nothing_is_up(&mut session));
    assert_eq!(
        notice(&mut session),
        ["the config file has no profiles to delete"]
    );
    close(session);
}

// Keeping what a pane runs.

#[test]
fn save_profile_opens_the_form_that_changes_the_profile_a_pane_was_started_from_if_the_file_has_it()
{
    let (mut session, _shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t");
    session.type_text("work");
    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    session.execute(Command::SaveProfile);
    assert!(form_titled(&mut session, "Edit profile Work"));
    let changes = recorded(&mut session);
    assert_eq!(
        changes,
        [ProfileChange::Save {
            replacing: Some("Work".to_owned()),
            profile: Box::new(work_as_the_file_has_it())
        }]
    );
    close(session);
}

#[test]
fn save_profile_makes_a_new_profile_of_a_shell_that_was_found_and_of_a_place_that_was_typed() {
    let (mut session, _shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t");
    session.type_text("detected");
    press(&mut session, "enter");
    session.execute(Command::SaveProfile);
    assert!(form_titled(&mut session, "New profile"));
    assert_eq!(value_of(&mut session, "Name").as_deref(), Some("Detected"));
    press(&mut session, "esc");

    press(&mut session, "ctrl+shift+t");
    session.type_text("me@build:2222");
    press(&mut session, "enter");
    session.execute(Command::SaveProfile);
    assert!(form_titled(&mut session, "New profile"));
    assert_eq!(
        value_of(&mut session, "Name").as_deref(),
        Some("me@build:2222")
    );
    assert_eq!(value_of(&mut session, "Host").as_deref(), Some("build"));
    assert_eq!(value_of(&mut session, "Port").as_deref(), Some("2222"));
    assert_eq!(value_of(&mut session, "User").as_deref(), Some("me"));
    close(session);
}

#[test]
fn a_pane_that_was_not_started_from_a_profile_has_none_to_save() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::SaveProfile);
    assert!(nothing_is_up(&mut session));
    let said = notice(&mut session);
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("not started from a profile"), "{said:?}");
    close(session);
}

#[test]
fn the_menu_of_a_tab_has_save_as_profile() {
    let (mut session, _shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t");
    session.type_text("quiet");
    press(&mut session, "enter");
    session.execute(Command::TabMenu);
    session.type_text("save as");
    let rows = shown(&mut session);
    assert!(rows[1].starts_with(" Save as profile"), "{rows:?}");
    press(&mut session, "enter");
    assert!(form_titled(&mut session, "Edit profile Quiet"));
    close(session);
}

// The lists of profiles.

#[test]
fn the_list_of_profiles_ends_with_a_row_that_opens_the_form_of_a_new_one() {
    for keys in ["ctrl+shift+t", "ctrl+alt+t"] {
        let (mut session, _shells) = session_with_profiles();
        press(&mut session, keys);
        let rows = shown(&mut session);
        assert!(rows.last().unwrap().starts_with(" New profile"), "{rows:?}");
        press(&mut session, "end");
        press(&mut session, "enter");
        assert!(form_titled(&mut session, "New profile"), "{keys}");
        assert_eq!(value_of(&mut session, "Name").as_deref(), Some(""));
        close(session);
    }
}

#[test]
fn a_place_that_is_typed_in_the_list_of_profiles_is_offered_as_a_profile_too() {
    for keys in ["ctrl+shift+t", "ctrl+alt+t"] {
        let (mut session, _shells) = session_with_profiles();
        press(&mut session, keys);
        session.type_text("me@build:2222");
        let rows = shown(&mut session);
        assert!(rows[1].starts_with(" Connect to me@build:2222"), "{rows:?}");
        assert!(
            rows[2].starts_with(" Save me@build:2222 as a profile"),
            "{rows:?}"
        );
        press(&mut session, "down");
        press(&mut session, "enter");
        assert!(form_titled(&mut session, "New profile"), "{keys}");
        assert_eq!(
            value_of(&mut session, "Name").as_deref(),
            Some("me@build:2222")
        );
        assert_eq!(value_of(&mut session, "Host").as_deref(), Some("build"));
        let changes = recorded(&mut session);
        let [ProfileChange::Save { replacing, profile }] = &changes[..] else {
            panic!("{changes:?}");
        };
        assert_eq!(*replacing, None);
        assert_eq!(profile.ssh.port, Some(2222));
        close(session);
    }
}

#[test]
fn ctrl_e_in_the_list_of_profiles_opens_the_form_of_the_profile_selected() {
    let (mut session, _shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t");
    session.type_text("quiet");
    press(&mut session, "ctrl+e");
    assert!(form_titled(&mut session, "Edit profile Quiet"));
    press(&mut session, "esc");

    // The list to switch with has it too, and so does a shell that was found,
    // of which it makes a new profile.
    press(&mut session, "ctrl+alt+t");
    session.type_text("detected");
    press(&mut session, "ctrl+e");
    assert!(form_titled(&mut session, "New profile"));
    assert_eq!(value_of(&mut session, "Name").as_deref(), Some("Detected"));
    close(session);
}

#[test]
fn shift_delete_in_the_list_of_profiles_asks_whether_to_delete_the_profile_selected() {
    let (mut session, _shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t");
    session.type_text("quiet");
    press(&mut session, "shift+delete");
    let question = session.overlay().prompt.clone();
    assert_eq!(
        question.as_deref(),
        Some("Delete the profile Quiet? Enter to delete, Esc to keep it")
    );
    press(&mut session, "enter");
    assert_eq!(
        session.take_profile_changes(),
        [ProfileChange::Delete("Quiet".to_owned())]
    );

    // A shell that was found is in no file.
    press(&mut session, "ctrl+shift+t");
    session.type_text("detected");
    press(&mut session, "shift+delete");
    assert!(nothing_is_up(&mut session));
    let said = notice(&mut session);
    assert!(
        said[0].contains("not a profile of the config file"),
        "{said:?}"
    );
    assert!(session.take_profile_changes().is_empty());
    close(session);
}

#[test]
fn the_profiles_of_a_group_are_listed_together_where_its_first_is() {
    let (mut session, _shells) = session();
    let own = vec![
        cmd("a"),
        ssh("b", Some("Work")),
        cmd("c"),
        ssh("d", Some("work")),
    ];
    session.set_profiles(Catalog::new(own, None, OnExit::Auto));
    press(&mut session, "ctrl+shift+t");
    let rows = shown(&mut session);
    let names: Vec<&str> = rows[1..]
        .iter()
        .map(|row| row.split("  ").next().unwrap().trim())
        .collect();
    assert_eq!(
        names,
        [
            "a",
            "Work \u{203a} b",
            "work \u{203a} d",
            "c",
            "New profile"
        ]
    );
    close(session);
}

// What does not come out.

#[test]
fn a_profile_that_could_not_be_written_is_given_back_in_its_form_as_it_was_filled_in() {
    let (mut session, _shells) = session_with_profiles();
    let table = work_as_the_file_has_it();
    session.reopen_profile_form(Some("Work"), &table, "the file is read only".to_owned());
    assert!(form_titled(&mut session, "Edit profile Work"));
    assert_eq!(
        value_of(&mut session, "Host").as_deref(),
        Some("work.example.com")
    );
    assert_eq!(value_of(&mut session, "User").as_deref(), Some("me"));
    // What went wrong is in the form and in a notice.
    let rows = shown(&mut session).join("\n");
    assert!(rows.contains("the file is read only"), "{rows}");
    assert_eq!(notice(&mut session), ["the file is read only"]);
    // And it can be entered again as it is.
    let changes = recorded(&mut session);
    assert_eq!(
        changes,
        [ProfileChange::Save {
            replacing: Some("Work".to_owned()),
            profile: Box::new(table)
        }]
    );
    close(session);
}

#[test]
fn a_new_profile_that_could_not_be_written_comes_back_as_a_new_one() {
    let (mut session, _shells) = session_with_profiles();
    let mut table = work_as_the_file_has_it();
    table.name = "Fresh".to_owned();
    session.reopen_profile_form(None, &table, "no place for a config file".to_owned());
    assert!(form_titled(&mut session, "New profile"));
    assert_eq!(value_of(&mut session, "Name").as_deref(), Some("Fresh"));
    let changes = recorded(&mut session);
    let [ProfileChange::Save { replacing, .. }] = &changes[..] else {
        panic!("{changes:?}");
    };
    assert_eq!(*replacing, None);
    close(session);
}

#[test]
fn a_run_of_changes_is_given_in_the_order_it_was_asked_for() {
    let (mut session, _shells) = session_with_profiles();
    session.execute(Command::DeleteProfile);
    session.type_text("quiet");
    press(&mut session, "enter");
    press(&mut session, "enter");
    session.execute(Command::EditProfile);
    session.type_text("work");
    press(&mut session, "enter");
    press(&mut session, "enter");
    let changes = session.take_profile_changes();
    assert!(matches!(&changes[0], ProfileChange::Delete(name) if name == "Quiet"));
    assert!(
        matches!(&changes[1], ProfileChange::Save { replacing: Some(name), .. } if name == "Work")
    );
    assert_eq!(changes.len(), 2);
    close(session);
}

#[test]
fn the_catalog_of_a_session_gives_the_names_that_a_new_profile_may_not_have() {
    let (mut session, _shells) = session_with_profiles();
    assert_eq!(session.names_in_file(), ["Quiet", "Work"]);
    // A shell that was found is not in a file: a profile may take its name.
    session.execute(Command::NewProfile);
    session.type_text("Detected");
    fill(&mut session, "Host", "h");
    assert_eq!(recorded(&mut session).len(), 1);
    close(session);
}
