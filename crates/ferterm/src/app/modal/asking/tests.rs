use ferterm_core::Size;

use super::*;

const NO_MODS: Mods = Mods::empty();

fn asking(text: &str) -> Asking {
    Asking::tab_name(text)
}

/// Types every character of `text` as a key press.
fn type_keys(asking: &mut Asking, text: &str) {
    for c in text.chars() {
        assert_eq!(asking.key(Key::Char(c), NO_MODS), Outcome::Stay);
    }
}

fn terminal() -> Terminal {
    Terminal::new(Size::new(40, 6))
}

/// What the line shows over a terminal, as the prompt of the overlay.
fn shown(asking: &mut Asking) -> Option<String> {
    let mut overlay = Overlay::default();
    asking.overlay(&terminal(), &mut overlay);
    // Nothing else is put over the pane.
    let alone = Overlay {
        prompt: overlay.prompt.clone(),
        ..Overlay::default()
    };
    assert_eq!(overlay, alone);
    overlay.prompt
}

#[test]
fn the_line_starts_with_the_text_it_is_given_after_what_it_asks_for() {
    let mut line = asking("build");
    assert_eq!(line.typed(), "build");
    assert_eq!(shown(&mut line).as_deref(), Some("rename tab: build"));
    let mut empty = asking("");
    assert_eq!(shown(&mut empty).as_deref(), Some("rename tab: "));
}

#[test]
fn what_is_typed_goes_to_the_end_of_the_text() {
    let mut line = asking("build");
    type_keys(&mut line, " 2");
    assert_eq!(line.typed(), "build 2");
    // Shift is applied to the character already, and means nothing more.
    assert_eq!(line.key(Key::Char('Z'), Mods::SHIFT), Outcome::Stay);
    assert_eq!(line.typed(), "build 2Z");
    assert_eq!(shown(&mut line).as_deref(), Some("rename tab: build 2Z"));
}

#[test]
fn text_that_is_not_a_key_press_is_typed_too_without_what_a_line_cannot_show() {
    let mut line = asking("");
    line.text("é");
    line.text("a\tb\r\nc\u{7}");
    assert_eq!(line.typed(), "éabc");
    assert!(line.takes_text());
}

#[test]
fn backspace_takes_a_character_back_and_leaves_an_empty_line_as_it_is() {
    let mut line = asking("né");
    assert_eq!(line.key(Key::Backspace, NO_MODS), Outcome::Stay);
    assert_eq!(line.typed(), "n");
    assert_eq!(line.key(Key::Backspace, NO_MODS), Outcome::Stay);
    assert_eq!(line.typed(), "");
    // An empty answer is an answer: the line is not closed by it.
    assert_eq!(line.key(Key::Backspace, NO_MODS), Outcome::Stay);
    assert_eq!(shown(&mut line).as_deref(), Some("rename tab: "));
}

#[test]
fn ctrl_u_takes_all_of_the_text_back() {
    let mut line = asking("build");
    assert_eq!(line.key(Key::Char('u'), Mods::CTRL), Outcome::Stay);
    assert_eq!(line.typed(), "");
    type_keys(&mut line, "x");
    assert_eq!(line.typed(), "x");
}

#[test]
fn enter_gives_the_text_as_the_answer_even_when_it_is_empty() {
    let mut line = asking("build");
    type_keys(&mut line, "s");
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::RenameTab("builds".to_owned())
    );

    let mut line = asking("build");
    line.key(Key::Char('u'), Mods::CTRL);
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::RenameTab(String::new())
    );
}

#[test]
fn escape_leaves_without_an_answer() {
    let mut line = asking("build");
    assert_eq!(line.key(Key::Escape, NO_MODS), Outcome::Leave);
    assert_eq!(line.typed(), "build");
}

#[test]
fn any_other_key_or_chord_does_nothing() {
    let mut line = asking("build");
    for (key, mods) in [
        (Key::Up, NO_MODS),
        (Key::Down, NO_MODS),
        (Key::Left, NO_MODS),
        (Key::Tab, NO_MODS),
        (Key::Home, NO_MODS),
        (Key::PageUp, NO_MODS),
        (Key::F(5), NO_MODS),
        (Key::Char('c'), Mods::CTRL),
        (Key::Char('w'), Mods::CTRL),
        (Key::Char('x'), Mods::ALT),
        (Key::Char('p'), Mods::SUPER),
    ] {
        assert_eq!(line.key(key, mods), Outcome::Stay, "{key:?} with {mods:?}");
        assert_eq!(line.typed(), "build", "{key:?} with {mods:?}");
    }
}

#[test]
fn a_change_of_the_terminal_leaves_the_line_alone() {
    let mut line = asking("build");
    assert_eq!(line.terminal_changed(&terminal()), Outcome::Stay);
    assert_eq!(line.typed(), "build");
}

#[test]
fn any_question_can_be_asked_with_its_own_answer() {
    fn doubled(text: String) -> Outcome {
        Outcome::Tell(format!("{text}{text}"))
    }
    let mut line = Asking::new("name? ", "ab", doubled);
    assert_eq!(shown(&mut line).as_deref(), Some("name? ab"));
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::Tell("abab".to_owned())
    );
}

#[test]
fn the_line_that_asks_for_a_file_starts_with_the_path_and_answers_with_what_is_left_of_it() {
    let mut line = Asking::output_path(r"C:\Users\ada\Documents\ferterm-bash.txt");
    assert_eq!(
        shown(&mut line).as_deref(),
        Some(r"save output to: C:\Users\ada\Documents\ferterm-bash.txt")
    );
    // The end of the path is edited by backspace, and all of it by ctrl+u.
    for _ in 0..3 {
        line.key(Key::Backspace, NO_MODS);
    }
    type_keys(&mut line, "log");
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::SaveOutput(r"C:\Users\ada\Documents\ferterm-bash.log".to_owned())
    );
    let mut again = Asking::output_path("a.txt");
    assert_eq!(again.key(Key::Escape, NO_MODS), Outcome::Leave);
}
