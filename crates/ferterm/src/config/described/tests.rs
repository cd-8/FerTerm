use super::*;

fn setting(path: &str) -> &'static Setting {
    sections()
        .iter()
        .flat_map(|section| &section.settings)
        .find(|setting| setting.path() == path)
        .unwrap_or_else(|| panic!("no setting {path}"))
}

/// Every key the layout has that a person sets here, as its path.
fn layout_keys() -> Vec<String> {
    fn walk(path: &str, keys: &'static [(&'static str, Takes)], into: &mut Vec<String>) {
        for (key, takes) in keys {
            match takes {
                Takes::Table(inner) => walk(&format!("{path}.{key}"), inner, into),
                other if kind_of(other).is_some() => into.push(format!("{path}.{key}")),
                _ => {}
            }
        }
    }
    let mut keys = Vec::new();
    for (table, takes) in ROOT {
        if let Takes::Table(inner) = takes
            && *table != "keys"
        {
            walk(table, inner, &mut keys);
        }
    }
    keys
}

fn given(text: &str, path: &str) -> Option<Given> {
    let all = given_in(text).unwrap();
    for (section, row) in sections().iter().zip(all) {
        for (setting, given) in section.settings.iter().zip(row) {
            if setting.path() == path {
                return given;
            }
        }
    }
    panic!("no setting {path}");
}

#[test]
fn every_key_of_the_layout_has_a_description_and_a_default() {
    let keys = layout_keys();
    assert!(keys.len() > 40, "{} keys", keys.len());
    for path in &keys {
        let has = sections()
            .iter()
            .flat_map(|section| &section.settings)
            .find(|setting| &setting.path() == path);
        let setting = has
            .unwrap_or_else(|| panic!("`{path}` is not described: the example has no line for it"));
        assert!(!setting.about.is_empty(), "`{path}` has no description");
        assert!(
            setting.about.chars().next().is_some_and(char::is_uppercase),
            "`{path}`: {}",
            setting.about
        );
    }
    let described: usize = sections()
        .iter()
        .map(|section| section.settings.len())
        .sum();
    assert_eq!(
        described,
        keys.len(),
        "a setting is described that the layout has not"
    );
}

#[test]
fn a_description_is_plain_paragraphs_of_one_line() {
    for setting in sections().iter().flat_map(|section| &section.settings) {
        let path = setting.path();
        assert!(!setting.about.contains("\n\n\n"), "{path}");
        for paragraph in setting.about.split("\n\n") {
            assert!(!paragraph.is_empty(), "{path}");
            assert!(!paragraph.contains('\n'), "{path}");
            assert!(!paragraph.starts_with(' '), "{path}: {paragraph}");
            assert!(!paragraph.starts_with('#'), "{path}: {paragraph}");
            assert!(!paragraph.ends_with(':'), "{path}: {paragraph}");
        }
    }
}

#[test]
fn the_colours_come_first_and_the_other_sections_in_the_order_of_the_example() {
    let tables: Vec<&str> = sections().iter().map(|section| section.table).collect();
    assert_eq!(
        tables,
        [
            "colors",
            "font",
            "window",
            "scrollback",
            "bell",
            "cursor",
            "paste",
            "shell",
            "hints",
            "recordings",
            "tabs",
            "mouse",
            "session"
        ]
    );
    let titles: Vec<&str> = sections()
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles[..3], ["Colours", "Font", "Window"]);
}

#[test]
fn the_text_of_a_key_is_the_comment_above_it_in_the_words_of_the_example() {
    let size = setting("font.size");
    assert_eq!(
        size.about,
        "The size of the text, in pixels on a display at 100% scale: a number from 6 to 72. The \
         commands that change the size stay within the same limits, and reset_font_size returns \
         to this one."
    );
    assert_eq!(size.kind, Kind::Number(6.0..=72.0));
    assert_eq!(size.default, Literal::Number(14.0));
    assert_eq!(size.label, "size");
}

#[test]
fn a_key_has_the_default_that_the_line_of_the_example_gives() {
    assert_eq!(setting("window.columns").default, Literal::Integer(100));
    assert_eq!(setting("window.opacity").default, Literal::Number(1.0));
    assert_eq!(setting("bell.flash_taskbar").default, Literal::Flag(true));
    assert_eq!(
        setting("bell.mode").default,
        Literal::Text("off".to_owned())
    );
    assert_eq!(setting("shell.args").default, Literal::Texts(Vec::new()));
    assert_eq!(setting("font.family").default, Literal::Text(String::new()));
    assert_eq!(
        setting("mouse.word_separators").default,
        Literal::Text(" ()[]{}'\"".to_owned())
    );
    assert_eq!(
        setting("colors.scheme").default,
        Literal::Text("Tabby Default".to_owned())
    );
}

#[test]
fn a_key_that_is_commented_out_in_the_example_has_its_default_all_the_same() {
    assert_eq!(
        setting("colors.foreground").default,
        Literal::Text("#CACACA".to_owned())
    );
    assert_eq!(
        setting("colors.accent").default,
        Literal::Text("#5DA9F6".to_owned())
    );
    assert_eq!(
        setting("colors.ansi.black").default,
        Literal::Text("#000000".to_owned())
    );
    assert_eq!(
        setting("colors.ansi.bright_white").default,
        Literal::Text("#FFFFFF".to_owned())
    );
    assert_eq!(
        setting("colors.foreground").about,
        "Text that asks for no colour of its own."
    );
}

#[test]
fn a_list_that_leads_into_an_indented_one_is_left_to_the_user_to_read_in_the_file() {
    let scheme = &setting("colors.scheme").about;
    assert!(scheme.ends_with("the default is used."), "{scheme}");
    assert!(!scheme.contains("Dracula"), "{scheme}");
    let folder = &setting("recordings.directory").about;
    assert!(
        folder.ends_with("which is made when the first recording is."),
        "{folder}"
    );
    assert!(!folder.contains("APPDATA"), "{folder}");
}

#[test]
fn a_key_with_no_comment_of_its_own_has_that_of_its_table() {
    let red = setting("colors.ansi.red");
    assert!(
        red.about
            .starts_with("The sixteen colours that programs ask for by number"),
        "{}",
        red.about
    );
    assert_eq!(red.label, "ansi.red");
    assert_eq!(red.table, "colors.ansi");
    assert_eq!(red.kind, Kind::Color);
}

#[test]
fn a_comment_of_several_paragraphs_keeps_them_apart() {
    let mode = &setting("bell.mode").about;
    let paragraphs: Vec<&str> = mode.split("\n\n").collect();
    assert_eq!(paragraphs.len(), 2, "{mode}");
    assert!(
        paragraphs[1].starts_with("Whatever this says, a bell in a tab"),
        "{mode}"
    );
}

#[test]
fn what_a_key_takes_is_what_the_layout_says() {
    assert_eq!(
        setting("window.dock").kind,
        Kind::Choice(&["none", "top", "bottom", "left", "right"])
    );
    assert_eq!(setting("window.columns").kind, Kind::Count(20..=1000));
    assert_eq!(setting("hints.alphabet").kind, Kind::Alphabet(2..=64));
    assert_eq!(setting("colors.scheme").kind, Kind::Scheme);
    assert_eq!(setting("shell.args").kind, Kind::Texts);
    assert_eq!(setting("tabs.show_index").kind, Kind::Flag);
    assert_eq!(setting("mouse.word_separators").kind, Kind::Text);
}

#[test]
fn the_commented_keys_of_the_profiles_are_not_settings() {
    for section in sections() {
        for setting in &section.settings {
            let from_a_profile = ["host", "user", "tab_color", "baud", "login_script", "group"];
            assert!(
                !(section.table != "colors" && from_a_profile.contains(&setting.key)),
                "{}",
                setting.path()
            );
        }
    }
    // `on_exit` is a key of the shell, and is its line, not the profile's.
    assert_eq!(
        setting("shell.on_exit").default,
        Literal::Text("auto".to_owned())
    );
    assert!(
        setting("shell.on_exit")
            .about
            .starts_with("What becomes of a pane when its program has ended")
    );
}

// --- What is typed ---

fn parses(path: &str, typed: &str) -> Result<Literal, String> {
    setting(path).parse(typed)
}

#[test]
fn what_is_typed_for_a_number_is_held_to_the_limits() {
    assert_eq!(parses("font.size", " 16.5 "), Ok(Literal::Number(16.5)));
    assert_eq!(parses("font.size", "6"), Ok(Literal::Number(6.0)));
    assert_eq!(parses("font.size", "72"), Ok(Literal::Number(72.0)));
    for wrong in ["5.9", "73", "big", "", "NaN", "inf"] {
        assert_eq!(
            parses("font.size", wrong),
            Err("expected a number from 6 to 72".to_owned()),
            "{wrong}"
        );
    }
}

#[test]
fn what_is_typed_for_a_count_is_whole_and_held_to_the_limits() {
    assert_eq!(parses("window.columns", "120"), Ok(Literal::Integer(120)));
    for wrong in ["19", "1001", "12.5", "x", ""] {
        assert_eq!(
            parses("window.columns", wrong),
            Err("expected a whole number from 20 to 1000".to_owned()),
            "{wrong}"
        );
    }
}

#[test]
fn what_is_typed_for_a_choice_is_one_of_its_words() {
    assert_eq!(
        parses("bell.mode", "Audible"),
        Ok(Literal::Text("audible".to_owned()))
    );
    let said = parses("bell.mode", "loud").unwrap_err();
    assert_eq!(said, "expected one of \"off\", \"visual\" or \"audible\"");
}

#[test]
fn what_is_typed_for_a_colour_is_a_colour_in_capitals() {
    assert_eq!(
        parses("colors.cursor", "#aabbcc"),
        Ok(Literal::Text("#AABBCC".to_owned()))
    );
    for wrong in ["aabbcc", "#abc", "#gggggg", "red", ""] {
        assert_eq!(
            parses("colors.cursor", wrong),
            Err("expected a colour written as \"#RRGGBB\"".to_owned()),
            "{wrong}"
        );
    }
}

#[test]
fn what_is_typed_for_a_list_is_split_at_the_commas() {
    assert_eq!(
        parses("shell.args", "-NoLogo, -NoProfile ,, "),
        Ok(Literal::Texts(vec![
            "-NoLogo".to_owned(),
            "-NoProfile".to_owned()
        ]))
    );
    assert_eq!(parses("shell.args", "  "), Ok(Literal::Texts(Vec::new())));
}

#[test]
fn what_is_typed_for_text_is_kept_as_it_is() {
    assert_eq!(
        parses("font.family", " Cascadia Mono "),
        Ok(Literal::Text(" Cascadia Mono ".to_owned()))
    );
    assert_eq!(parses("font.family", ""), Ok(Literal::Text(String::new())));
}

#[test]
fn what_is_typed_for_the_alphabet_is_keys_that_are_all_different() {
    assert_eq!(
        parses("hints.alphabet", "abcd"),
        Ok(Literal::Text("abcd".to_owned()))
    );
    for wrong in ["a", "aab", "a b"] {
        assert!(parses("hints.alphabet", wrong).is_err(), "{wrong}");
    }
}

#[test]
fn what_is_typed_for_a_scheme_is_the_name_of_one() {
    assert_eq!(
        parses("colors.scheme", "dracula"),
        Ok(Literal::Text("Dracula".to_owned()))
    );
    assert!(parses("colors.scheme", "Rainbow").is_err());
}

#[test]
fn what_is_typed_for_a_flag_is_true_or_false() {
    assert_eq!(parses("tabs.show_index", "FALSE"), Ok(Literal::Flag(false)));
    assert!(parses("tabs.show_index", "maybe").is_err());
}

// --- What the file has ---

#[test]
fn a_file_with_nothing_sets_nothing() {
    for text in ["", "# nothing\n", "[font]\n"] {
        let all = given_in(text).unwrap();
        assert!(all.iter().flatten().all(Option::is_none), "{text:?}");
        assert_eq!(all.len(), sections().len());
    }
}

#[test]
fn a_value_of_each_kind_is_found() {
    let text = "[font]\nfamily = \"Fira\"\nsize = 16\n[window]\ncolumns = 90\nopacity = 0.8\n\
                dock = \"top\"\nalways_on_top = true\n[shell]\nargs = [\"-a\", \"-b\"]\n\
                [colors]\nscheme = \"nord\"\ncursor = \"#aabbcc\"\n[hints]\nalphabet = \"xyz\"\n";
    let is = |path, value| assert_eq!(given(text, path), Some(Given::Valid(value)), "{path}");
    is("font.family", Literal::Text("Fira".to_owned()));
    is("font.size", Literal::Number(16.0));
    is("window.columns", Literal::Integer(90));
    is("window.opacity", Literal::Number(0.8));
    is("window.dock", Literal::Text("top".to_owned()));
    is("window.always_on_top", Literal::Flag(true));
    is(
        "shell.args",
        Literal::Texts(vec!["-a".to_owned(), "-b".to_owned()]),
    );
    is("colors.scheme", Literal::Text("Nord".to_owned()));
    is("colors.cursor", Literal::Text("#AABBCC".to_owned()));
    is("hints.alphabet", Literal::Text("xyz".to_owned()));
    assert_eq!(given(text, "font.file"), None);
    assert_eq!(given(text, "window.rows"), None);
}

#[test]
fn a_table_written_in_any_way_is_read() {
    let want = Some(Given::Valid(Literal::Text("beam".to_owned())));
    for text in [
        "[cursor]\nshape = \"beam\"\n",
        "[ \"cursor\" ] # mine\nshape = 'beam'\n",
        "cursor = { shape = \"beam\" }\n",
        "cursor.shape = \"beam\"\n",
        "\u{feff}cursor.shape = \"beam\"\r\n",
    ] {
        assert_eq!(given(text, "cursor.shape"), want, "{text:?}");
    }
    let want = Some(Given::Valid(Literal::Text("#112233".to_owned())));
    assert_eq!(
        given("[colors.ansi]\nred = \"#112233\"\n", "colors.ansi.red"),
        want
    );
    assert_eq!(
        given("colors.ansi.red = \"#112233\"\n", "colors.ansi.red"),
        want
    );
    assert_eq!(
        given(
            "colors = { ansi = { red = \"#112233\" } }\n",
            "colors.ansi.red"
        ),
        want
    );
}

#[test]
fn a_value_that_the_key_does_not_take_is_found_as_the_file_has_it() {
    let wrong = |text: &str, path: &str, shown: &str| {
        assert_eq!(
            given(text, path),
            Some(Given::Invalid(shown.to_owned())),
            "{text:?}"
        );
    };
    wrong("[font]\nsize = 100\n", "font.size", "100");
    wrong("[font]\nsize = \"big\"\n", "font.size", "\"big\"");
    wrong("[window]\ncolumns = 12.5\n", "window.columns", "12.5");
    wrong("[bell]\nmode = \"loud\"\n", "bell.mode", "\"loud\"");
    wrong("[bell]\nflash_taskbar = 1\n", "bell.flash_taskbar", "1");
    wrong("[colors]\ncursor = \"red\"\n", "colors.cursor", "\"red\"");
    wrong(
        "[colors]\nscheme = \"Rainbow\"\n",
        "colors.scheme",
        "\"Rainbow\"",
    );
    wrong("[shell]\nargs = [1, 2]\n", "shell.args", "[1, 2]");
    wrong("[hints]\nalphabet = \"aa\"\n", "hints.alphabet", "\"aa\"");
}

#[test]
fn a_file_that_is_not_toml_is_refused() {
    let said = given_in("[font\nsize = 1").unwrap_err();
    assert!(said.contains("not valid TOML"), "{said}");
}

#[test]
fn a_table_that_is_not_one_leaves_its_keys_unset() {
    assert_eq!(given("font = 3\n", "font.size"), None);
}
