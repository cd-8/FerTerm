use super::*;

fn set(text: &str, table: &str, key: &str, value: Literal) -> String {
    set_value(text, table, key, &value).unwrap_or_else(|why| panic!("{text:?}: {why}"))
}

fn text(word: &str) -> Literal {
    Literal::Text(word.to_owned())
}

fn remove(text: &str, table: &str, key: &str) -> String {
    remove_value(text, table, key).unwrap_or_else(|why| panic!("{text:?}: {why}"))
}

// --- How a value is written ---

#[test]
fn each_kind_of_value_is_written_as_toml_has_it() {
    let written = |literal: Literal| literal.toml().unwrap();
    assert_eq!(written(Literal::Flag(true)), "true");
    assert_eq!(written(Literal::Integer(-4)), "-4");
    assert_eq!(written(Literal::Number(0.5)), "0.5");
    assert_eq!(written(Literal::Number(14.0)), "14");
    assert_eq!(written(text("block")), "\"block\"");
    assert_eq!(
        written(Literal::Texts(vec!["-NoLogo".into(), "a b".into()])),
        "[\"-NoLogo\", \"a b\"]"
    );
    assert_eq!(written(Literal::Texts(Vec::new())), "[]");
}

#[test]
fn a_path_is_in_single_quotes_and_what_needs_escapes_is_not() {
    assert_eq!(
        text("C:\\Fonts\\Mono.ttf").toml().unwrap(),
        "'C:\\Fonts\\Mono.ttf'"
    );
    assert_eq!(text("say \"hi\"").toml().unwrap(), "\"say \\\"hi\\\"\"");
    assert_eq!(text("it's C:\\a").toml().unwrap(), "\"it's C:\\\\a\"");
    assert_eq!(text("a\\\nb").toml().unwrap(), "\"a\\\\\\nb\"");
}

#[test]
fn a_number_that_is_none_is_refused() {
    assert!(Literal::Number(f64::NAN).toml().is_err());
    assert!(set_value("", "font", "size", &Literal::Number(f64::INFINITY)).is_err());
}

// --- Setting a key that the file has ---

#[test]
fn a_key_that_is_set_has_only_its_value_replaced() {
    let was = "# mine\n[font]\nsize = 14 # big\nfamily = \"Cascadia Mono\"\n";
    assert_eq!(
        set(was, "font", "size", Literal::Number(16.5)),
        "# mine\n[font]\nsize = 16.5 # big\nfamily = \"Cascadia Mono\"\n"
    );
    assert_eq!(
        set(was, "font", "family", text("Consolas")),
        "# mine\n[font]\nsize = 14 # big\nfamily = \"Consolas\"\n"
    );
}

#[test]
fn a_flag_a_whole_number_and_a_list_replace_a_value_of_any_kind() {
    assert_eq!(
        set(
            "[tabs]\nshow_index = true\n",
            "tabs",
            "show_index",
            Literal::Flag(false)
        ),
        "[tabs]\nshow_index = false\n"
    );
    assert_eq!(
        set(
            "[window]\ncolumns = 100\nrows = 30\n",
            "window",
            "rows",
            Literal::Integer(40)
        ),
        "[window]\ncolumns = 100\nrows = 40\n"
    );
    assert_eq!(
        set(
            "[shell]\nargs = [\n  \"-NoLogo\",\n]\nprofile = \"\"\n",
            "shell",
            "args",
            Literal::Texts(vec!["-NoProfile".into()])
        ),
        "[shell]\nargs = [\"-NoProfile\"]\nprofile = \"\"\n"
    );
}

#[test]
fn a_key_in_a_table_written_in_any_way_is_replaced() {
    let new = || text("beam");
    assert_eq!(
        set(
            "cursor = { shape = \"block\", blink = true }\n",
            "cursor",
            "shape",
            new()
        ),
        "cursor = { shape = \"beam\", blink = true }\n"
    );
    assert_eq!(
        set(
            "cursor.shape = \"block\"\ncursor.blink = true\n",
            "cursor",
            "shape",
            new()
        ),
        "cursor.shape = \"beam\"\ncursor.blink = true\n"
    );
    assert_eq!(
        set(
            "[ \"cursor\" ]  # mine\nshape = 'block'\n",
            "cursor",
            "shape",
            new()
        ),
        "[ \"cursor\" ]  # mine\nshape = \"beam\"\n"
    );
}

#[test]
fn a_key_set_to_what_it_is_changes_nothing() {
    let was = "[font]\nsize = 14\n";
    assert_eq!(set(was, "font", "size", Literal::Integer(14)), was);
    assert_eq!(set(was, "font", "size", Literal::Number(14.0)), was);
}

// --- Setting a key that the file has not ---

#[test]
fn a_file_that_is_not_there_is_a_file_of_only_the_key() {
    assert_eq!(
        set("", "bell", "mode", text("visual")),
        "[bell]\nmode = \"visual\"\n"
    );
    assert_eq!(
        set("\r\n\r\n", "bell", "mode", text("visual")),
        "[bell]\r\nmode = \"visual\"\r\n"
    );
}

#[test]
fn a_table_that_the_file_has_not_is_added_after_a_blank_line() {
    assert_eq!(
        set(
            "# my settings\n[font]\nsize = 18 # big\n",
            "bell",
            "flash_taskbar",
            Literal::Flag(false)
        ),
        "# my settings\n[font]\nsize = 18 # big\n\n[bell]\nflash_taskbar = false\n"
    );
    assert_eq!(
        set("[font]\nsize = 18", "bell", "mode", text("off")),
        "[font]\nsize = 18\n\n[bell]\nmode = \"off\"\n"
    );
    assert_eq!(
        set("[font]\nsize = 18\n\n", "bell", "mode", text("off")),
        "[font]\nsize = 18\n\n[bell]\nmode = \"off\"\n"
    );
}

#[test]
fn a_key_that_is_not_there_is_the_first_line_below_the_header() {
    let was = "# top\n[font]\n# size\nsize = 14\n\n[window]\nrows = 30\n";
    assert_eq!(
        set(was, "window", "columns", Literal::Integer(120)),
        "# top\n[font]\n# size\nsize = 14\n\n[window]\ncolumns = 120\nrows = 30\n"
    );
}

#[test]
fn a_header_may_be_written_with_blanks_quotes_and_a_comment() {
    for header in [
        "[ window ]",
        "[\"window\"]",
        "['window'] # mine",
        "  [window]  ",
    ] {
        let was = format!("{header}\nrows = 30\n");
        let done = set(&was, "window", "columns", Literal::Integer(120));
        assert_eq!(done, format!("{header}\ncolumns = 120\nrows = 30\n"));
    }
}

#[test]
fn a_header_that_is_the_last_line_is_given_the_key_below_it() {
    assert_eq!(
        set("[window]", "window", "rows", Literal::Integer(20)),
        "[window]\nrows = 20\n"
    );
    assert_eq!(
        set("[window]\n", "window", "rows", Literal::Integer(20)),
        "[window]\nrows = 20\n"
    );
}

#[test]
fn a_table_of_the_same_name_in_an_array_of_tables_is_not_the_table() {
    let was = "[[window]]\nrows = 3\n";
    // The key cannot be put into a table that is an array: nothing checks out.
    assert!(set_value(was, "window", "columns", &Literal::Integer(1)).is_err());
    let fine = "[[profiles]]\nname = \"a\"\n";
    assert_eq!(
        set(fine, "window", "rows", Literal::Integer(20)),
        "[[profiles]]\nname = \"a\"\n\n[window]\nrows = 20\n"
    );
}

#[test]
fn a_header_in_a_comment_or_a_string_is_not_the_table() {
    assert_eq!(
        set("# [window]\n", "window", "rows", Literal::Integer(20)),
        "# [window]\n\n[window]\nrows = 20\n"
    );
    let in_a_string = "[font]\nfamily = \"\"\"\n[window]\n\"\"\"\n";
    assert_eq!(
        set(in_a_string, "window", "rows", Literal::Integer(20)),
        format!("{in_a_string}\n[window]\nrows = 20\n")
    );
}

#[test]
fn an_inline_table_has_the_key_put_first() {
    assert_eq!(
        set(
            "cursor = { blink = true }\n",
            "cursor",
            "shape",
            text("beam")
        ),
        "cursor = { shape = \"beam\", blink = true }\n"
    );
    assert_eq!(
        set("cursor = {}\n", "cursor", "shape", text("beam")),
        "cursor = { shape = \"beam\" }\n"
    );
}

#[test]
fn dotted_keys_are_given_a_dotted_key() {
    assert_eq!(
        set(
            "cursor.blink = true\nfont.size = 9\n",
            "cursor",
            "shape",
            text("beam")
        ),
        "cursor.shape = \"beam\"\ncursor.blink = true\nfont.size = 9\n"
    );
    assert_eq!(
        set(
            "# one\n  \ncursor.blink = true\n",
            "cursor",
            "shape",
            text("beam")
        ),
        "# one\n  \ncursor.shape = \"beam\"\ncursor.blink = true\n"
    );
}

#[test]
fn a_table_of_a_table_is_found_and_made_where_the_file_has_it_or_has_not() {
    // Its own header is there.
    assert_eq!(
        set(
            "[colors]\nscheme = \"Nord\"\n\n[colors.ansi]\n# black\nred = \"#111111\"\n",
            "colors.ansi",
            "black",
            text("#000000")
        ),
        "[colors]\nscheme = \"Nord\"\n\n[colors.ansi]\nblack = \"#000000\"\n# black\nred = \"#111111\"\n"
    );
    // The table above it is there, and not it.
    assert_eq!(
        set(
            "[colors]\nscheme = \"Nord\"\n",
            "colors.ansi",
            "black",
            text("#000000")
        ),
        "[colors]\nscheme = \"Nord\"\n\n[colors.ansi]\nblack = \"#000000\"\n"
    );
    // Neither.
    assert_eq!(
        set(
            "[font]\nsize = 9\n",
            "colors.ansi",
            "black",
            text("#000000")
        ),
        "[font]\nsize = 9\n\n[colors.ansi]\nblack = \"#000000\"\n"
    );
    // It is replaced where it is.
    assert_eq!(
        set(
            "[colors.ansi]\nblack = \"#111111\"\n",
            "colors.ansi",
            "black",
            text("#000000")
        ),
        "[colors.ansi]\nblack = \"#000000\"\n"
    );
}

#[test]
fn a_table_of_a_table_that_is_dotted_in_the_file_is_found() {
    assert_eq!(
        set(
            "colors.ansi.red = \"#111111\"\n",
            "colors.ansi",
            "black",
            text("#000000")
        ),
        "colors.ansi.black = \"#000000\"\ncolors.ansi.red = \"#111111\"\n"
    );
    assert_eq!(
        set(
            "colors.ansi.black = \"#111111\"\n",
            "colors.ansi",
            "black",
            text("#000000")
        ),
        "colors.ansi.black = \"#000000\"\n"
    );
}

// --- Line breaks and the byte order mark ---

#[test]
fn the_lines_that_are_added_end_as_the_file_does() {
    assert_eq!(
        set("[font]\r\nsize = 14\r\n", "bell", "mode", text("off")),
        "[font]\r\nsize = 14\r\n\r\n[bell]\r\nmode = \"off\"\r\n"
    );
    assert_eq!(
        set(
            "[bell]\r\nflash_taskbar = true\r\n",
            "bell",
            "mode",
            text("off")
        ),
        "[bell]\r\nmode = \"off\"\r\nflash_taskbar = true\r\n"
    );
    // The first line's ending is the file's.
    assert_eq!(
        set(
            "[bell]\nflash_taskbar = true\r\n",
            "bell",
            "mode",
            text("off")
        ),
        "[bell]\nmode = \"off\"\nflash_taskbar = true\r\n"
    );
}

#[test]
fn a_byte_order_mark_stays_at_the_start() {
    assert_eq!(
        set(
            "\u{feff}[bell]\nflash_taskbar = true\n",
            "bell",
            "mode",
            text("off")
        ),
        "\u{feff}[bell]\nmode = \"off\"\nflash_taskbar = true\n"
    );
    assert_eq!(
        set(
            "\u{feff}bell.flash_taskbar = true\n",
            "bell",
            "mode",
            text("off")
        ),
        "\u{feff}bell.mode = \"off\"\nbell.flash_taskbar = true\n"
    );
    assert_eq!(
        set("\u{feff}[font]\nsize = 9\n", "bell", "mode", text("off")),
        "\u{feff}[font]\nsize = 9\n\n[bell]\nmode = \"off\"\n"
    );
    assert_eq!(
        set(
            "\u{feff}[bell]\nmode = \"visual\"\n",
            "bell",
            "mode",
            text("off")
        ),
        "\u{feff}[bell]\nmode = \"off\"\n"
    );
}

// --- What cannot be done with certainty ---

#[test]
fn a_file_that_is_not_toml_is_refused_and_the_message_says_what_to_do() {
    let said = set_value("[font\nsize = 1", "font", "size", &Literal::Integer(2)).unwrap_err();
    assert!(said.contains("not valid TOML"), "{said}");
    assert!(said.contains("put that right first"), "{said}");
    let said = remove_value("[font\nsize = 1", "font", "size").unwrap_err();
    assert!(said.contains("not valid TOML"), "{said}");
}

#[test]
fn a_table_that_is_something_else_is_refused_with_what_to_do_by_hand() {
    let said = set_value("font = 3\n", "font", "size", &Literal::Integer(2)).unwrap_err();
    assert!(said.contains("by hand"), "{said}");
    assert!(said.contains("size = 2"), "{said}");
    assert!(said.contains("[font]"), "{said}");
    let said = remove_value("font = 3\n", "font", "size").unwrap_err();
    assert!(said.contains("by hand"), "{said}");
}

#[test]
fn a_key_that_is_a_table_is_not_replaced_by_a_value() {
    assert!(
        set_value(
            "[colors.ansi]\nred = \"#111111\"\n",
            "colors",
            "ansi",
            &text("x")
        )
        .is_err()
    );
}

#[test]
fn an_inline_table_cannot_be_given_a_table_inside_it() {
    let was = "colors = { scheme = \"Nord\" }\n";
    assert!(set_value(was, "colors.ansi", "black", &text("#000000")).is_err());
}

// --- Everything else stays ---

#[test]
fn a_whole_file_is_kept_but_for_the_key() {
    let was = "\u{feff}# FerTerm\r\n\r\n[font] # the font\r\nfamily = 'Fira Code'\r\nsize = 13\r\n\r\n\
               [[profiles]]\r\nname = \"a\"\r\nprogram = \"x\"\r\n\r\n[keys.insert]\r\n\
               \"ctrl+t\" = \"new_tab\"\r\n";
    let done = set(was, "font", "size", Literal::Number(15.5));
    assert_eq!(done, was.replace("size = 13", "size = 15.5"));
    let done = set(was, "window", "rows", Literal::Integer(33));
    assert_eq!(done, format!("{was}\r\n[window]\r\nrows = 33\r\n"));
}

// --- Taking a key out ---

#[test]
fn a_key_goes_with_its_line_and_the_comment_at_the_end_of_it() {
    assert_eq!(
        remove(
            "[font]\nfamily = \"x\"\nsize = 14 # big\nfile = \"\"\n",
            "font",
            "size"
        ),
        "[font]\nfamily = \"x\"\nfile = \"\"\n"
    );
}

#[test]
fn the_comments_on_lines_of_their_own_stay() {
    assert_eq!(
        remove("[font]\n# how big\nsize = 14\n# the end\n", "font", "size"),
        "[font]\n# how big\n# the end\n"
    );
}

#[test]
fn the_last_key_of_a_table_leaves_the_table_and_its_header() {
    assert_eq!(remove("[font]\nsize = 14\n", "font", "size"), "[font]\n");
    assert_eq!(remove("[font]\nsize = 14", "font", "size"), "[font]\n");
    assert_eq!(
        remove("size_is = 1\n[font]\nsize = 14\n[bell]\n", "font", "size"),
        "size_is = 1\n[font]\n[bell]\n"
    );
}

#[test]
fn a_key_that_takes_several_lines_goes_with_all_of_them() {
    let was = "[shell]\nprogram = \"x\"\nargs = [\n  \"-a\", # one\n  \"-b\",\n] # all\nprofile = \"p\"\n";
    assert_eq!(
        remove(was, "shell", "args"),
        "[shell]\nprogram = \"x\"\nprofile = \"p\"\n"
    );
}

#[test]
fn a_key_is_taken_out_of_a_table_written_in_any_way() {
    assert_eq!(
        remove(
            "cursor.shape = \"beam\"\ncursor.blink = false\n",
            "cursor",
            "shape"
        ),
        "cursor.blink = false\n"
    );
    assert_eq!(
        remove(
            "cursor = { shape = \"beam\", blink = false }\n",
            "cursor",
            "shape"
        ),
        "cursor = { blink = false }\n"
    );
    assert_eq!(
        remove(
            "cursor = { shape = \"beam\", blink = false }\n",
            "cursor",
            "blink"
        ),
        "cursor = { shape = \"beam\" }\n"
    );
    assert_eq!(
        remove("cursor = { shape = \"beam\" }\n", "cursor", "shape"),
        "cursor = {  }\n"
    );
    assert_eq!(
        remove("[ cursor ]\n  shape = \"beam\"\n", "cursor", "shape"),
        "[ cursor ]\n"
    );
}

#[test]
fn a_key_of_a_table_of_a_table_is_taken_out() {
    assert_eq!(
        remove(
            "[colors.ansi]\nblack = \"#111111\"\nred = \"#222222\"\n",
            "colors.ansi",
            "red"
        ),
        "[colors.ansi]\nblack = \"#111111\"\n"
    );
}

#[test]
fn a_key_that_is_not_there_is_taken_out_already() {
    let was = "[font]\nsize = 14\n";
    assert_eq!(remove(was, "font", "family"), was);
    assert_eq!(remove(was, "bell", "mode"), was);
    assert_eq!(remove("", "bell", "mode"), "");
    assert_eq!(remove("a = 1\n", "colors.ansi", "red"), "a = 1\n");
}

#[test]
fn taking_out_keeps_the_line_breaks_and_the_byte_order_mark() {
    assert_eq!(
        remove(
            "\u{feff}[font]\r\nsize = 14\r\nfamily = \"x\"\r\n",
            "font",
            "size"
        ),
        "\u{feff}[font]\r\nfamily = \"x\"\r\n"
    );
    assert_eq!(
        remove(
            "\u{feff}font.size = 14\r\nfont.file = \"\"\r\n",
            "font",
            "size"
        ),
        "\u{feff}font.file = \"\"\r\n"
    );
}

#[test]
fn a_key_that_is_one_of_several_on_a_line_is_not_taken_with_the_others() {
    // Only an inline table has keys side by side; the others are left whole.
    assert_eq!(
        remove("a = { b = 1 }\n[font]\nsize = 14\n", "font", "size"),
        "a = { b = 1 }\n[font]\n"
    );
}

// --- Setting and taking out agree ---

#[test]
fn what_is_set_is_read_back_and_what_is_taken_out_is_not() {
    let was = "[font]\nfamily = \"x\"\n";
    let with = set(was, "font", "size", Literal::Number(16.0));
    let root = document::parse(&with).unwrap();
    assert!(matches!(find(&root, &["font"], "size"), Found::Key(_)));
    let without = remove(&with, "font", "size");
    assert_eq!(without, was);
}
