use super::*;

/// The text with the scheme set, which must be possible.
fn set(text: &str, name: &str) -> String {
    set_color_scheme(text, name).unwrap_or_else(|error| panic!("{text:?}: {error}"))
}

/// The scheme that a text has, if it is TOML and has one.
fn scheme_of(text: &str) -> Option<String> {
    let root = document::parse(text).ok()?;
    let colors = root.0.iter().find(|entry| entry.key == "colors")?;
    let Value::Table(table) = &colors.item.value else {
        return None;
    };
    match &table
        .0
        .iter()
        .find(|entry| entry.key == "scheme")?
        .item
        .value
    {
        Value::Text(name) => Some(name.clone()),
        _ => None,
    }
}

/// A text set to a scheme has that scheme, and setting it again changes
/// nothing; setting another changes the one and nothing else.
fn is_sound(text: &str, name: &str) -> String {
    let once = set(text, name);
    assert_eq!(scheme_of(&once).as_deref(), Some(name), "{once:?}");
    assert_eq!(set(&once, name), once, "twice: {text:?}");
    let other = set(&once, "Nord Light");
    assert_eq!(
        scheme_of(&other).as_deref(),
        Some("Nord Light"),
        "{other:?}"
    );
    assert_eq!(set(&other, name), once, "back: {text:?}");
    once
}

// --- No file, an empty file, and a file with no table of colours ---

#[test]
fn a_file_that_is_not_there_is_a_file_of_only_the_scheme() {
    assert_eq!(set("", "Dracula"), "[colors]\nscheme = \"Dracula\"\n");
    assert_eq!(is_sound("", "Dracula"), "[colors]\nscheme = \"Dracula\"\n");
}

#[test]
fn a_file_of_blanks_is_a_file_of_only_the_scheme() {
    assert_eq!(set("\n\n  \n", "Nord"), "[colors]\nscheme = \"Nord\"\n");
    assert_eq!(set("\r\n\r\n", "Nord"), "[colors]\r\nscheme = \"Nord\"\r\n");
}

#[test]
fn a_file_without_colours_has_the_table_added_after_a_blank_line() {
    let text = "# my settings\n[font]\nsize = 18 # big\n";
    assert_eq!(
        is_sound(text, "Gruvbox Dark"),
        "# my settings\n[font]\nsize = 18 # big\n\n[colors]\nscheme = \"Gruvbox Dark\"\n"
    );
}

#[test]
fn a_file_that_ends_in_a_blank_line_is_not_given_another() {
    let text = "[font]\nsize = 18\n\n";
    assert_eq!(
        set(text, "Nord"),
        "[font]\nsize = 18\n\n[colors]\nscheme = \"Nord\"\n"
    );
}

#[test]
fn a_file_that_ends_without_a_line_break_is_given_one() {
    assert_eq!(
        set("[font]\nsize = 18", "Nord"),
        "[font]\nsize = 18\n\n[colors]\nscheme = \"Nord\"\n"
    );
    assert_eq!(
        set("# only a comment", "Nord"),
        "# only a comment\n\n[colors]\nscheme = \"Nord\"\n"
    );
}

#[test]
fn a_file_with_only_comments_keeps_them_all() {
    let text = "# one\n\n# two\n";
    let done = is_sound(text, "Nord");
    assert!(done.starts_with(text));
    assert_eq!(done, "# one\n\n# two\n\n[colors]\nscheme = \"Nord\"\n");
}

#[test]
fn a_file_with_only_tables_below_colours_has_the_table_added_at_the_end() {
    let text = "[colors.ansi]\nred = \"#FF0000\"\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "[colors.ansi]\nred = \"#FF0000\"\n\n[colors]\nscheme = \"Nord\"\n"
    );
}

#[test]
fn a_table_of_colours_that_follows_its_own_tables_is_not_added_twice() {
    // `[colors]` after `[colors.ansi]` is the table that has the line.
    let text = "[colors.ansi]\nred = \"#FF0000\"\n\n[colors]\ncursor = \"#FFFFFF\"\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "[colors.ansi]\nred = \"#FF0000\"\n\n[colors]\nscheme = \"Nord\"\ncursor = \"#FFFFFF\"\n"
    );
}

// --- A table of colours with no scheme ---

#[test]
fn the_scheme_is_the_first_line_below_the_header() {
    let text =
        "[font]\nsize = 18\n\n[colors]\n# the cursor\ncursor = \"#FFFFFF\"\n\n[keys.normal]\n";
    assert_eq!(
        is_sound(text, "One Half Dark"),
        "[font]\nsize = 18\n\n[colors]\nscheme = \"One Half Dark\"\n# the cursor\n\
         cursor = \"#FFFFFF\"\n\n[keys.normal]\n"
    );
}

#[test]
fn a_header_may_be_written_with_blanks_quotes_and_a_comment() {
    for header in [
        "[colors]",
        "  [colors]",
        "[colors]   # mine",
        "[ colors ]",
        "[\"colors\"]",
        "['colors']",
        "\t[ \"colors\" ] # mine",
    ] {
        let text = format!("[font]\nsize = 1\n{header}\ncursor = \"#FFFFFF\"\n");
        let expected =
            format!("[font]\nsize = 1\n{header}\nscheme = \"Nord\"\ncursor = \"#FFFFFF\"\n");
        assert_eq!(is_sound(&text, "Nord"), expected, "{header}");
    }
}

#[test]
fn a_header_that_is_the_last_line_is_given_the_scheme_below_it() {
    assert_eq!(set("[colors]", "Nord"), "[colors]\nscheme = \"Nord\"\n");
    assert_eq!(set("[colors]\n", "Nord"), "[colors]\nscheme = \"Nord\"\n");
    assert_eq!(
        set("[colors]\r\n", "Nord"),
        "[colors]\r\nscheme = \"Nord\"\r\n"
    );
}

#[test]
fn a_table_of_colours_that_is_empty_is_given_the_scheme() {
    assert_eq!(
        is_sound("[font]\n[colors]\n[keys.normal]\n", "Nord"),
        "[font]\n[colors]\nscheme = \"Nord\"\n[keys.normal]\n"
    );
}

#[test]
fn another_table_that_looks_like_it_is_left_alone() {
    let text =
        "[colors.ansi]\nred = \"#FF0000\"\n[not.colors]\nx = 1\n[colors]\ncursor = \"#FFF000\"\n";
    let done = is_sound(text, "Nord");
    assert_eq!(
        done,
        "[colors.ansi]\nred = \"#FF0000\"\n[not.colors]\nx = 1\n[colors]\nscheme = \"Nord\"\n\
         cursor = \"#FFF000\"\n"
    );
}

#[test]
fn a_header_in_a_comment_is_not_the_table() {
    let text = "# [colors]\n[font]\nsize = 1\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "# [colors]\n[font]\nsize = 1\n\n[colors]\nscheme = \"Nord\"\n"
    );
}

#[test]
fn a_header_in_a_string_is_not_the_table() {
    let text = "[shell]\nargs = [\"-c\"]\nprogram = \"\"\"\n[colors]\n\"\"\"\n";
    let done = is_sound(text, "Nord");
    assert_eq!(
        done,
        "[shell]\nargs = [\"-c\"]\nprogram = \"\"\"\n[colors]\n\"\"\"\n\n[colors]\nscheme = \"Nord\"\n"
    );
}

#[test]
fn a_table_of_colours_that_is_beyond_a_header_in_a_string_is_refused_and_not_got_wrong() {
    // The first `[colors]` line is in a string. Putting the scheme there
    // would change the string, which the check finds out; the table that
    // is real is not found by the other ways, and the text is left alone.
    let text = "[shell]\nprogram = \"\"\"\n[colors]\n\"\"\"\n\n[colors]\ncursor = \"#FFFFFF\"\n";
    let error = set_color_scheme(text, "Nord").unwrap_err();
    assert!(error.contains("by hand"), "{error}");
    assert!(error.contains("scheme = \"Nord\""), "{error}");
}

// --- A scheme that is set already ---

#[test]
fn a_scheme_that_is_set_has_only_its_value_replaced() {
    let text = "[font]\nsize = 18\n[colors]\n# the scheme\nscheme = \"Dracula\" # I like it\ncursor = \"#FFFFFF\"\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "[font]\nsize = 18\n[colors]\n# the scheme\nscheme = \"Nord\" # I like it\n\
         cursor = \"#FFFFFF\"\n"
    );
}

#[test]
fn a_scheme_is_replaced_however_it_is_written() {
    for (before, after) in [
        ("scheme = \"Dracula\"", "scheme = \"Nord\""),
        ("scheme='Dracula'", "scheme=\"Nord\""),
        ("scheme   =   'dracula'   ", "scheme   =   \"Nord\"   "),
        ("'scheme' = \"Dracula\"", "'scheme' = \"Nord\""),
        ("\"scheme\" = \"\"", "\"scheme\" = \"Nord\""),
        ("scheme = \"\"\"Dracula\"\"\"", "scheme = \"Nord\""),
        ("scheme = 3", "scheme = \"Nord\""),
    ] {
        let text = format!("[colors]\n{before}\ncursor = \"#FFFFFF\"\n");
        let expected = format!("[colors]\n{after}\ncursor = \"#FFFFFF\"\n");
        assert_eq!(is_sound(&text, "Nord"), expected, "{before}");
    }
}

#[test]
fn a_scheme_in_a_table_that_is_written_in_any_way_is_replaced() {
    for (text, expected) in [
        (
            "colors.scheme = \"Dracula\"\ncolors.cursor = \"#FFFFFF\"\n",
            "colors.scheme = \"Nord\"\ncolors.cursor = \"#FFFFFF\"\n",
        ),
        (
            "colors = { scheme = \"Dracula\", cursor = \"#FFFFFF\" }\n",
            "colors = { scheme = \"Nord\", cursor = \"#FFFFFF\" }\n",
        ),
        (
            "[\"colors\"]\n\"scheme\" = \"Dracula\"\n",
            "[\"colors\"]\n\"scheme\" = \"Nord\"\n",
        ),
        (
            "[colors.ansi]\nred = \"#FF0000\"\n[colors]\nscheme = \"Dracula\"\n",
            "[colors.ansi]\nred = \"#FF0000\"\n[colors]\nscheme = \"Nord\"\n",
        ),
    ] {
        assert_eq!(is_sound(text, "Nord"), expected, "{text}");
    }
}

#[test]
fn a_scheme_set_to_what_it_is_changes_nothing() {
    let text = "# a\n[colors]\nscheme = \"Nord\"\n# z\n";
    assert_eq!(set(text, "Nord"), text);
}

// --- A table of colours that is not a header ---

#[test]
fn an_inline_table_of_colours_has_the_scheme_put_first() {
    for (text, expected) in [
        (
            "colors = { cursor = \"#FFFFFF\" }\n",
            "colors = { scheme = \"Nord\", cursor = \"#FFFFFF\" }\n",
        ),
        (
            "colors = {cursor = \"#FFFFFF\"}\n",
            "colors = { scheme = \"Nord\",cursor = \"#FFFFFF\"}\n",
        ),
        ("colors = {}\n", "colors = { scheme = \"Nord\" }\n"),
        ("colors = { }\n", "colors = { scheme = \"Nord\" }\n"),
        (
            "[font]\nsize = 1\n",
            "[font]\nsize = 1\n\n[colors]\nscheme = \"Nord\"\n",
        ),
    ] {
        assert_eq!(is_sound(text, "Nord"), expected, "{text}");
    }
}

#[test]
fn an_inline_table_of_colours_with_a_table_in_it_is_given_the_scheme() {
    let text = "colors = { ansi = { red = \"#FF0000\" }, cursor = \"#FFFFFF\" }\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "colors = { scheme = \"Nord\", ansi = { red = \"#FF0000\" }, cursor = \"#FFFFFF\" }\n"
    );
}

#[test]
fn colours_written_as_dotted_keys_are_given_a_dotted_scheme() {
    let text = "[font]\nsize = 1\n";
    // Dotted keys are only at the top of a file, before any header.
    assert_eq!(
        is_sound("colors.cursor = \"#FFFFFF\"\n", "Nord"),
        "colors.scheme = \"Nord\"\ncolors.cursor = \"#FFFFFF\"\n"
    );
    let text = format!("# first\ncolors.ansi.red = \"#FF0000\"\n{text}");
    assert_eq!(
        is_sound(&text, "Nord"),
        "# first\ncolors.scheme = \"Nord\"\ncolors.ansi.red = \"#FF0000\"\n[font]\nsize = 1\n"
    );
    assert_eq!(
        is_sound("\"colors\".cursor = \"#FFFFFF\"\n", "Nord"),
        "colors.scheme = \"Nord\"\n\"colors\".cursor = \"#FFFFFF\"\n"
    );
}

// --- Line breaks, byte order marks, whatever else the file has ---

#[test]
fn the_lines_that_are_added_end_as_the_file_does() {
    let text = "[font]\r\nsize = 18\r\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "[font]\r\nsize = 18\r\n\r\n[colors]\r\nscheme = \"Nord\"\r\n"
    );
    let text = "[colors]\r\ncursor = \"#FFFFFF\"\r\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "[colors]\r\nscheme = \"Nord\"\r\ncursor = \"#FFFFFF\"\r\n"
    );
    let text = "colors.cursor = \"#FFFFFF\"\r\n";
    assert_eq!(
        is_sound(text, "Nord"),
        "colors.scheme = \"Nord\"\r\ncolors.cursor = \"#FFFFFF\"\r\n"
    );
}

#[test]
fn a_file_that_has_both_kinds_of_line_break_is_added_to_as_its_first_line_is() {
    assert_eq!(
        set("[font]\nsize = 1\r\n", "Nord"),
        "[font]\nsize = 1\r\n\n[colors]\nscheme = \"Nord\"\n"
    );
}

#[test]
fn a_byte_order_mark_stays_at_the_start() {
    assert_eq!(
        is_sound("\u{feff}[font]\nsize = 1\n", "Nord"),
        "\u{feff}[font]\nsize = 1\n\n[colors]\nscheme = \"Nord\"\n"
    );
    assert_eq!(
        is_sound("\u{feff}[colors]\ncursor = \"#FFFFFF\"\n", "Nord"),
        "\u{feff}[colors]\nscheme = \"Nord\"\ncursor = \"#FFFFFF\"\n"
    );
    assert_eq!(
        is_sound("\u{feff}colors.cursor = \"#FFFFFF\"\n", "Nord"),
        "\u{feff}colors.scheme = \"Nord\"\ncolors.cursor = \"#FFFFFF\"\n"
    );
    assert_eq!(
        set("\u{feff}", "Nord"),
        "\u{feff}\n\n[colors]\nscheme = \"Nord\"\n"
    );
}

#[test]
fn a_whole_file_is_kept_but_for_the_scheme() {
    let text = "\
# FerTerm configuration.
# Mine.

[font]
family = \"Cascadia Mono\"   # nice
size = 15.5

[window]
columns = 120

[colors]
# Nothing set but this.
cursor = \"#00ff00\"   # green, like old terminals
selection = '#445566'

[colors.ansi]
red = \"#ff0000\"

[keys.normal]
\"g x\" = \"quit\"
";
    let done = is_sound(text, "Tokyo Night");
    // Everything that was there is there, in order: taking out the one
    // line that was added gives the file back.
    let added = "scheme = \"Tokyo Night\"\n";
    assert_eq!(done.matches(added).count(), 1);
    assert_eq!(done.replacen(added, "", 1), text);
}

#[test]
fn a_name_with_characters_that_need_escapes_comes_back_as_it_was_given() {
    for name in [
        "A \"b\" c",
        "back\\slash",
        "tab\there",
        "new\nline",
        "bell\u{7}",
        "é ü 中文",
    ] {
        let done = set("[colors]\ncursor = \"#FFFFFF\"\n", name);
        assert_eq!(scheme_of(&done).as_deref(), Some(name), "{done:?}");
        let done = set("", name);
        assert_eq!(scheme_of(&done).as_deref(), Some(name), "{done:?}");
    }
}

#[test]
fn the_names_of_every_scheme_can_be_written() {
    for scheme in crate::config::schemes::ALL {
        let done = set("[colors]\n", scheme.name);
        assert_eq!(scheme_of(&done).as_deref(), Some(scheme.name));
        assert_eq!(done, format!("[colors]\nscheme = \"{}\"\n", scheme.name));
    }
}

// --- What is refused ---

#[test]
fn a_file_that_is_not_toml_is_refused_and_not_written_over() {
    for text in [
        "[colors\n",
        "scheme = \n",
        "[colors]\nscheme = \"Nord\n",
        "= 3\n",
    ] {
        let error = set_color_scheme(text, "Nord").unwrap_err();
        assert!(error.contains("not valid TOML"), "{text:?}: {error}");
        assert!(error.contains("put that right first"), "{error}");
    }
}

#[test]
fn colours_that_are_not_a_table_are_refused() {
    for text in [
        "colors = 3\n",
        "colors = \"Nord\"\n",
        "colors = [1, 2]\n",
        "[[colors]]\nx = 1\n",
    ] {
        let error = set_color_scheme(text, "Nord").unwrap_err();
        assert!(error.contains("by hand"), "{text:?}: {error}");
    }
}

#[test]
fn a_table_of_colours_nested_beyond_the_stack_of_the_program_is_refused_not_crashed_on() {
    // Deeper than the parser allows: it says so.
    let deep = format!("a = {}1{}\n", "[".repeat(10_000), "]".repeat(10_000));
    let error = set_color_scheme(&deep, "Nord").unwrap_err();
    assert!(error.contains("not valid TOML"), "{error}");
}

#[test]
fn a_big_file_is_edited_all_the_same() {
    let mut text = String::new();
    for index in 0..5_000 {
        text.push_str(&format!("# line {index}\n"));
    }
    text.push_str("[colors]\ncursor = \"#FFFFFF\"\n");
    let done = set(&text, "Nord");
    assert!(done.ends_with("[colors]\nscheme = \"Nord\"\ncursor = \"#FFFFFF\"\n"));
}

#[test]
fn quoting_a_name_leaves_a_plain_one_alone() {
    assert_eq!(quoted("Tabby Default"), "\"Tabby Default\"");
    assert_eq!(quoted("a\"b"), "\"a\\\"b\"");
    assert_eq!(quoted("a\\b"), "\"a\\\\b\"");
    assert_eq!(quoted("\u{7f}"), "\"\\u007F\"");
}
