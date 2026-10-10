use super::*;
use crate::{Cell, Color};

/// The cell printed by `X` after the given SGR parameters.
fn styled(params: &str) -> Cell {
    fed(10, 1, &format!("\x1b[{params}mX")).row(0)[0]
}

fn fg(params: &str) -> Color {
    styled(params).fg
}

fn bg(params: &str) -> Color {
    styled(params).bg
}

fn attrs(params: &str) -> Attrs {
    styled(params).attrs
}

#[test]
fn text_is_plain_by_default() {
    let cell = fed(10, 1, "X").row(0)[0];
    assert_eq!(
        cell,
        Cell {
            ch: 'X',
            ..Cell::default()
        }
    );
}

#[test]
fn each_attribute_can_be_set() {
    assert_eq!(attrs("1"), Attrs::BOLD);
    assert_eq!(attrs("2"), Attrs::DIM);
    assert_eq!(attrs("3"), Attrs::ITALIC);
    assert_eq!(attrs("4"), Attrs::UNDERLINE);
    assert_eq!(attrs("7"), Attrs::INVERSE);
    assert_eq!(attrs("8"), Attrs::HIDDEN);
    assert_eq!(attrs("9"), Attrs::STRIKETHROUGH);
    assert_eq!(attrs("21"), Attrs::UNDERLINE);
}

#[test]
fn each_attribute_can_be_reset_on_its_own() {
    let all = "1;2;3;4;7;8;9";
    let everything = attrs(all);
    assert_eq!(
        attrs(&format!("{all};22")),
        everything - Attrs::BOLD - Attrs::DIM
    );
    assert_eq!(attrs(&format!("{all};23")), everything - Attrs::ITALIC);
    assert_eq!(attrs(&format!("{all};24")), everything - Attrs::UNDERLINE);
    assert_eq!(attrs(&format!("{all};27")), everything - Attrs::INVERSE);
    assert_eq!(attrs(&format!("{all};28")), everything - Attrs::HIDDEN);
    assert_eq!(
        attrs(&format!("{all};29")),
        everything - Attrs::STRIKETHROUGH
    );
}

#[test]
fn zero_or_no_parameter_resets_everything() {
    let plain = Cell {
        ch: 'X',
        ..Cell::default()
    };
    assert_eq!(styled("1;3;31;42;0"), plain);
    assert_eq!(fed(10, 1, "\x1b[1;3;31;42m\x1b[mX").row(0)[0], plain);
    // An empty parameter is a zero.
    assert_eq!(
        styled("1;31;;4"),
        Cell {
            attrs: Attrs::UNDERLINE,
            ..plain
        }
    );
}

#[test]
fn the_sixteen_colours() {
    assert_eq!(fg("30"), Color::Indexed(0));
    assert_eq!(fg("37"), Color::Indexed(7));
    assert_eq!(fg("90"), Color::Indexed(8));
    assert_eq!(fg("97"), Color::Indexed(15));
    assert_eq!(bg("40"), Color::Indexed(0));
    assert_eq!(bg("47"), Color::Indexed(7));
    assert_eq!(bg("100"), Color::Indexed(8));
    assert_eq!(bg("107"), Color::Indexed(15));
    assert_eq!(bg("31"), Color::Default);
    assert_eq!(fg("41"), Color::Default);
}

#[test]
fn default_colours_can_be_restored_separately() {
    assert_eq!(fg("31;42;39"), Color::Default);
    assert_eq!(bg("31;42;39"), Color::Indexed(2));
    assert_eq!(fg("31;42;49"), Color::Indexed(1));
    assert_eq!(bg("31;42;49"), Color::Default);
}

#[test]
fn palette_colours_in_both_forms() {
    assert_eq!(fg("38;5;200"), Color::Indexed(200));
    assert_eq!(bg("48;5;17"), Color::Indexed(17));
    assert_eq!(fg("38:5:200"), Color::Indexed(200));
    assert_eq!(bg("48:5:17"), Color::Indexed(17));
}

#[test]
fn direct_colours_in_every_form() {
    assert_eq!(fg("38;2;1;2;3"), Color::Rgb(1, 2, 3));
    assert_eq!(bg("48;2;255;128;0"), Color::Rgb(255, 128, 0));
    assert_eq!(fg("38:2:1:2:3"), Color::Rgb(1, 2, 3));
    assert_eq!(bg("48:2:255:128:0"), Color::Rgb(255, 128, 0));
    // With a colour-space identifier, empty or not.
    assert_eq!(fg("38:2::1:2:3"), Color::Rgb(1, 2, 3));
    assert_eq!(bg("48:2:0:255:128:0"), Color::Rgb(255, 128, 0));
}

#[test]
fn parameters_after_a_colour_still_apply() {
    let cell = styled("1;38;5;200;4;48;2;1;2;3;7");
    assert_eq!(cell.fg, Color::Indexed(200));
    assert_eq!(cell.bg, Color::Rgb(1, 2, 3));
    assert_eq!(cell.attrs, Attrs::BOLD | Attrs::UNDERLINE | Attrs::INVERSE);

    let cell = styled("38:2:1:2:3;1");
    assert_eq!(cell.fg, Color::Rgb(1, 2, 3));
    assert_eq!(cell.attrs, Attrs::BOLD);
}

#[test]
fn colours_that_make_no_sense_are_ignored() {
    assert_eq!(fg("31;38;5;256"), Color::Indexed(1));
    assert_eq!(fg("31;38;2;1;2;300"), Color::Indexed(1));
    assert_eq!(fg("31;38:5:256"), Color::Indexed(1));
    assert_eq!(fg("31;38:2:1:2"), Color::Indexed(1));
    assert_eq!(fg("31;38:7:1"), Color::Indexed(1));
    // Cut short.
    assert_eq!(fg("31;38"), Color::Indexed(1));
    assert_eq!(fg("31;38;5"), Color::Indexed(1));
    assert_eq!(fg("31;38;2;1;2"), Color::Indexed(1));
}

#[test]
fn underline_styles_and_colours_are_accepted() {
    assert_eq!(attrs("4:3"), Attrs::UNDERLINE);
    assert_eq!(attrs("4;4:0"), Attrs::empty());
    // The colour is not kept, and its parameters are not read as attributes.
    assert_eq!(
        styled("58;5;1"),
        Cell {
            ch: 'X',
            ..Cell::default()
        }
    );
    assert_eq!(
        styled("58;2;1;3;7"),
        Cell {
            ch: 'X',
            ..Cell::default()
        }
    );
    assert_eq!(
        styled("58:2::1:3:7"),
        Cell {
            ch: 'X',
            ..Cell::default()
        }
    );
}

#[test]
fn unknown_parameters_and_other_sequences_ending_in_m_are_ignored() {
    assert_eq!(attrs("5;6;25;26;50;99;1"), Attrs::BOLD);
    let plain = Cell {
        ch: 'X',
        ..Cell::default()
    };
    assert_eq!(fed(10, 1, "\x1b[>4;1mX").row(0)[0], plain);
    assert_eq!(fed(10, 1, "\x1b[?4mX").row(0)[0], plain);
}

#[test]
fn the_style_stays_until_changed() {
    let term = fed(10, 2, "\x1b[1;31mab\r\ncd\x1b[22me");
    for (row, col) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let cell = term.row(row)[col];
        assert_eq!((cell.fg, cell.attrs), (Color::Indexed(1), Attrs::BOLD));
    }
    let cell = term.row(1)[2];
    assert_eq!((cell.fg, cell.attrs), (Color::Indexed(1), Attrs::empty()));
    // Cells that were never printed stay plain.
    assert_eq!(term.row(0)[2], Cell::default());
}

#[test]
fn both_halves_of_a_double_width_character_carry_the_style() {
    let term = fed(10, 1, "\x1b[7;44m世");
    let row = term.row(0);
    assert_eq!(row[0].attrs, Attrs::INVERSE | Attrs::WIDE);
    assert_eq!(row[1].attrs, Attrs::INVERSE | Attrs::WIDE_SPACER);
    assert_eq!(row[0].bg, Color::Indexed(4));
    assert_eq!(row[1].bg, Color::Indexed(4));
}

#[test]
fn erased_cells_take_the_background_and_nothing_else() {
    let erased = Cell {
        bg: Color::Indexed(1),
        ..Cell::default()
    };

    let term = fed(4, 2, "abcd\x1b[1;4;32;41m\x1b[1;2H\x1b[K");
    assert_eq!(term.row(0)[0].bg, Color::Default);
    assert_eq!(term.row(0)[1..], [erased; 3]);

    let term = fed(4, 2, "abcd\x1b[41m\x1b[2J");
    assert_eq!(term.row(0), [erased; 4]);
    assert_eq!(term.row(1), [erased; 4]);

    let term = fed(4, 2, "abcd\x1b[41m\x1b[1;2H\x1b[2X");
    assert_eq!(term.row(0)[1..3], [erased; 2]);
}

#[test]
fn cells_and_rows_opened_by_editing_take_the_background() {
    let erased = Cell {
        bg: Color::Indexed(1),
        ..Cell::default()
    };

    let term = fed(4, 2, "abcd\x1b[41m\x1b[1;2H\x1b[@");
    assert_eq!(term.row(0)[1], erased);
    let term = fed(4, 2, "abcd\x1b[41m\x1b[1;2H\x1b[P");
    assert_eq!(term.row(0)[3], erased);
    let term = fed(4, 2, "abcd\x1b[41m\x1b[L");
    assert_eq!(term.row(0), [erased; 4]);
    let term = fed(4, 2, "abcd\x1b[41m\x1b[M");
    assert_eq!(term.row(1), [erased; 4]);
    let term = fed(4, 2, "abcd\x1b[41m\x1b[S");
    assert_eq!(term.row(1), [erased; 4]);
    let term = fed(4, 2, "abcd\x1b[41m\x1b[T");
    assert_eq!(term.row(0), [erased; 4]);
    let term = fed(4, 2, "abcd\x1b[41m\r\n\n");
    assert_eq!(term.row(1), [erased; 4]);
}
