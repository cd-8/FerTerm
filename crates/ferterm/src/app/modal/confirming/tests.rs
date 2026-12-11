use ferterm_core::Size;

use super::*;

const NO_MODS: Mods = Mods::empty();

fn terminal() -> Terminal {
    Terminal::new(Size::new(60, 6))
}

fn paste(text: &str, lines: usize) -> Confirming {
    Confirming::paste(text.to_owned(), lines)
}

#[test]
fn the_question_is_one_line_that_says_how_much_is_pasted_and_which_keys_answer() {
    let mut line = paste("a\nb\nc", 3);
    let mut overlay = Overlay::default();
    line.overlay(&terminal(), &mut overlay);
    assert_eq!(
        overlay.prompt.as_deref(),
        Some("Paste 3 lines? Enter to paste, Esc to cancel")
    );
    // And nothing else is put over the pane.
    let alone = Overlay {
        prompt: overlay.prompt.clone(),
        ..Overlay::default()
    };
    assert_eq!(overlay, alone);
}

#[test]
fn enter_pastes_the_text_it_was_given() {
    let mut line = paste("a\nb\nc", 3);
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::Paste("a\nb\nc".to_owned())
    );
}

#[test]
fn escape_leaves_and_pastes_nothing() {
    let mut line = paste("a\nb", 2);
    assert_eq!(line.key(Key::Escape, NO_MODS), Outcome::Leave);
}

#[test]
fn no_other_key_answers() {
    let mut line = paste("a\nb", 2);
    let others = [
        (Key::Char('y'), NO_MODS),
        (Key::Char('n'), NO_MODS),
        (Key::Char(' '), NO_MODS),
        (Key::Char('c'), Mods::CTRL),
        (Key::Enter, Mods::CTRL),
        (Key::Backspace, NO_MODS),
        (Key::Tab, NO_MODS),
        (Key::Up, NO_MODS),
    ];
    for (key, mods) in others {
        assert_eq!(line.key(key, mods), Outcome::Stay, "{key:?} {mods:?}");
    }
    // The question is still there to answer.
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::Paste("a\nb".to_owned())
    );
}

#[test]
fn text_is_not_an_answer_and_none_is_composed() {
    let mut line = paste("a\nb", 2);
    line.text("y\r\n");
    assert!(!line.takes_text());
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::Paste("a\nb".to_owned())
    );
}

#[test]
fn a_change_of_the_terminal_leaves_the_question_up() {
    let mut line = paste("a\nb", 2);
    assert_eq!(line.terminal_changed(&terminal()), Outcome::Stay);
}

#[test]
fn any_question_comes_to_what_it_was_given_for_yes() {
    let mut line = Confirming::new("Close it?", Outcome::Run(crate::command::Command::Quit));
    assert_eq!(
        line.key(Key::Enter, NO_MODS),
        Outcome::Run(crate::command::Command::Quit)
    );
}
