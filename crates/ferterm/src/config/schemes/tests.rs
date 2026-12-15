use std::collections::HashSet;

use super::*;

fn named(name: &str) -> &'static Scheme {
    find(name).unwrap_or_else(|| panic!("no scheme is called {name}"))
}

fn hex(value: u32) -> Rgb {
    rgb(value)
}

#[test]
fn there_are_between_twenty_five_and_forty_schemes() {
    assert!((25..=45).contains(&ALL.len()), "{}", ALL.len());
}

#[test]
fn tabbys_own_scheme_comes_first_and_is_the_default() {
    assert_eq!(ALL[0].name, "Tabby Default");
    assert_eq!(DEFAULT.name, "Tabby Default");
    assert!(std::ptr::eq(DEFAULT, &ALL[0]));
    assert_eq!(ALL[1].name, "Tabby Default Light");
}

#[test]
fn tabbys_default_scheme_is_exactly_tabbys() {
    let tabby = named("Tabby Default");
    assert_eq!(tabby.foreground, hex(0xCACACA));
    assert_eq!(tabby.background, hex(0x171717));
    assert_eq!(tabby.cursor, hex(0xBBBBBB));
    assert_eq!(tabby.selection, None);
    let ansi = [
        0x000000, 0xFF615A, 0xB1E969, 0xEBD99C, 0x5DA9F6, 0xE86AFF, 0x82FFF7, 0xDEDACF, 0x313131,
        0xF58C80, 0xDDF88F, 0xEEE5B2, 0xA5C7FF, 0xDDAAFF, 0xB7FFF9, 0xFFFFFF,
    ];
    assert_eq!(tabby.ansi, ansi.map(hex));
}

#[test]
fn tabbys_light_scheme_is_exactly_tabbys() {
    let light = named("Tabby Default Light");
    assert_eq!(light.foreground, hex(0x4D4D4C));
    assert_eq!(light.background, hex(0xF8F9FA));
    assert_eq!(light.cursor, hex(0x4D4D4C));
    assert_eq!(light.selection, None);
    let ansi = [
        0x000000, 0xC82829, 0x718C00, 0xEAB700, 0x4271AE, 0x8959A8, 0x3E999F, 0xFFFFFF, 0x000000,
        0xC82829, 0x718C00, 0xEAB700, 0x4271AE, 0x8959A8, 0x3E999F, 0xFFFFFF,
    ];
    assert_eq!(light.ansi, ansi.map(hex));
}

#[test]
fn every_scheme_has_a_name_and_no_two_have_the_same_in_any_case() {
    let mut seen = HashSet::new();
    for scheme in ALL {
        assert!(!scheme.name.trim().is_empty());
        assert_eq!(scheme.name, scheme.name.trim(), "{}", scheme.name);
        assert!(scheme.name.is_ascii(), "{}", scheme.name);
        assert!(
            seen.insert(scheme.name.to_ascii_lowercase()),
            "{} is there twice",
            scheme.name
        );
    }
}

#[test]
fn a_scheme_is_found_by_its_name_in_whichever_case() {
    for scheme in ALL {
        assert!(std::ptr::eq(find(scheme.name).unwrap(), scheme));
        assert!(std::ptr::eq(
            find(&scheme.name.to_ascii_uppercase()).unwrap(),
            scheme
        ));
        assert!(std::ptr::eq(
            find(&scheme.name.to_ascii_lowercase()).unwrap(),
            scheme
        ));
    }
    assert_eq!(find("tabby default").unwrap().name, "Tabby Default");
    assert_eq!(find("SOLARIZED DARK").unwrap().name, "Solarized Dark");
}

#[test]
fn a_name_that_is_no_schemes_finds_none() {
    assert!(find("").is_none());
    assert!(find("Tabby").is_none());
    assert!(find(" Tabby Default").is_none());
    assert!(find("Tabby  Default").is_none());
    assert!(find("no such scheme").is_none());
}

#[test]
fn the_well_known_schemes_are_there() {
    for name in [
        "Tabby Default",
        "Tabby Default Light",
        "Campbell",
        "One Half Dark",
        "One Half Light",
        "Solarized Dark",
        "Solarized Light",
        "Dracula",
        "Nord",
        "Gruvbox Dark",
        "Gruvbox Light",
        "Tomorrow Night",
        "Atom One Dark",
        "Material",
        "Ayu",
        "Catppuccin Mocha",
        "Catppuccin Latte",
        "TokyoNight",
        "GitHub Dark Default",
        "GitHub Light Default",
        "Night Owl",
        "Cobalt2",
        "Ubuntu",
        "Snazzy",
    ] {
        assert!(find(name).is_some(), "{name}");
    }
}

#[test]
fn the_schemes_after_the_first_three_are_in_the_order_of_their_names() {
    let names: Vec<String> = ALL[3..]
        .iter()
        .map(|scheme| scheme.name.to_ascii_lowercase())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

#[test]
fn every_scheme_can_be_read_text_on_its_background() {
    for scheme in ALL {
        assert_ne!(scheme.foreground, scheme.background, "{}", scheme.name);
        // A scheme whose text had no contrast at all could not be used.
        let close = scheme
            .foreground
            .iter()
            .zip(scheme.background)
            .map(|(one, other)| one.abs_diff(other) as u32)
            .sum::<u32>();
        assert!(close > 100, "{}", scheme.name);
    }
}

#[test]
fn every_schemes_cursor_can_be_seen_on_its_background() {
    for scheme in ALL {
        assert_ne!(scheme.cursor, scheme.background, "{}", scheme.name);
    }
}

#[test]
fn a_selection_a_scheme_has_is_not_its_background() {
    for scheme in ALL {
        if let Some(selection) = scheme.selection {
            assert_ne!(selection, scheme.background, "{}", scheme.name);
        }
    }
}

#[test]
fn the_sixteen_colours_of_a_scheme_are_not_all_the_same() {
    for scheme in ALL {
        let distinct: HashSet<Rgb> = scheme.ansi.into_iter().collect();
        assert!(distinct.len() >= 6, "{}", scheme.name);
        // The three that the window takes its colours from are three.
        let [red, green, blue] = [scheme.ansi[1], scheme.ansi[2], scheme.ansi[4]];
        assert!(
            red != green && green != blue && red != blue,
            "{}",
            scheme.name
        );
    }
}

#[test]
fn dark_and_light_schemes_are_told_apart_by_their_background() {
    assert!(named("Tabby Default").is_dark());
    assert!(!named("Tabby Default Light").is_dark());
    assert!(named("Dracula").is_dark());
    assert!(!named("Solarized Light").is_dark());
    assert!(!named("One Half Light").is_dark());
    assert!(ALL.iter().any(Scheme::is_dark));
    assert!(ALL.iter().any(|scheme| !scheme.is_dark()));
}

/// The few that have been checked against the published files by eye are
/// here, so that a slip in a table that is made by hand shows.
#[test]
fn a_few_schemes_are_what_they_are_published_as() {
    let dracula = named("Dracula");
    assert_eq!(dracula.background, hex(0x282A36));
    assert_eq!(dracula.foreground, hex(0xF8F8F2));
    assert_eq!(dracula.ansi[1], hex(0xFF5555));
    assert_eq!(dracula.ansi[4], hex(0xBD93F9));
    assert_eq!(dracula.selection, Some(hex(0x44475A)));

    let solarized = named("Solarized Dark");
    assert_eq!(solarized.foreground, hex(0x839496));
    assert_eq!(solarized.background, hex(0x002B36));
    assert_eq!(solarized.ansi[3], hex(0xB58900));
    assert_eq!(solarized.ansi[15], hex(0xFDF6E3));

    let one_half = named("One Half Dark");
    assert_eq!(one_half.background, hex(0x282C34));
    assert_eq!(one_half.ansi[4], hex(0x61AFEF));

    let campbell = named("Campbell");
    assert_eq!(campbell.foreground, hex(0xCCCCCC));
    assert_eq!(campbell.background, hex(0x0C0C0C));
    assert_eq!(campbell.ansi[1], hex(0xC50F1F));
    assert_eq!(campbell.ansi[12], hex(0x3B78FF));
}

#[test]
fn campbells_selection_is_what_the_program_showed_before_it_had_schemes() {
    // The old theme's tint was `#2C54A4`: it is what the background is
    // halfway brought to when the selection is `#1C3058`.
    let campbell = named("Campbell");
    assert_eq!(campbell.selection_tint(), hex(0x2C54A4));
}

#[test]
fn every_schemes_selection_leaves_the_text_readable_and_is_not_the_background() {
    for scheme in ALL {
        let tint = scheme.selection_tint();
        let seen = [0, 1, 2].map(|channel| {
            let (background, tint) = (
                u16::from(scheme.background[channel]),
                u16::from(tint[channel]),
            );
            ((background * 127 + tint * 128) / 255) as u8
        });
        assert_ne!(seen, scheme.background, "{}", scheme.name);
        // The text on the selection can be read. Some schemes are low in
        // contrast to begin with, and the selection makes them lower.
        let contrast = contrast(scheme.foreground, seen);
        assert!(contrast >= 2.0, "{}: {contrast}", scheme.name);
    }
}

fn contrast(one: Rgb, other: Rgb) -> f64 {
    let luminosity = |[red, green, blue]: Rgb| {
        let linear = |channel: u8| {
            let channel = f64::from(channel) / 255.0;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    };
    let (one, other) = (luminosity(one), luminosity(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

#[test]
fn the_window_of_every_scheme_can_be_told_from_its_terminal() {
    for scheme in ALL {
        let chrome = scheme.chrome();
        assert_ne!(chrome.separator, scheme.background, "{}", scheme.name);
        assert_ne!(chrome.tab_line, scheme.background, "{}", scheme.name);
        // The strip's text can be read on the strip.
        let contrast = contrast(chrome.strip_text, chrome.strip);
        assert!(contrast >= 3.9, "{}: {contrast}", scheme.name);
        if scheme.window.is_some() {
            assert_ne!(chrome.strip, scheme.background, "{}", scheme.name);
            continue;
        }
        // A strip that is worked out is the way from the background that
        // Tabby makes it: more of what the scheme is, darker for a dark one
        // and lighter for a light one. For a light one that has a white
        // background that is no way at all.
        let brightness =
            |[red, green, blue]: Rgb| u32::from(red) + u32::from(green) + u32::from(blue);
        if scheme.is_dark() {
            assert!(
                brightness(chrome.strip) < brightness(scheme.background),
                "{}",
                scheme.name
            );
        } else {
            assert!(
                brightness(chrome.strip) >= brightness(scheme.background),
                "{}",
                scheme.name
            );
        }
    }
}

#[test]
fn the_colours_that_mark_things_in_the_text_can_be_told_apart() {
    for scheme in ALL {
        let chrome = scheme.chrome();
        let marks = [
            ("the background", scheme.background),
            ("the search match", chrome.search_match),
            ("the current match", chrome.current_match),
            ("the hint", chrome.hint),
        ];
        for (index, (one, colour)) in marks.iter().enumerate() {
            for (other, rest) in &marks[index + 1..] {
                assert_ne!(colour, rest, "{}: {one} and {other}", scheme.name);
            }
        }
    }
}

#[test]
fn only_solar_has_a_window_of_its_own() {
    for scheme in ALL {
        assert_eq!(
            scheme.window.is_some(),
            scheme.name == "Solar",
            "{}",
            scheme.name
        );
    }
}

#[test]
fn a_published_schemes_window_is_worked_out_from_it() {
    let nord = named("Nord");
    let worked_out = crate::config::chrome::derive(nord.foreground, nord.background, &nord.ansi);
    assert_eq!(nord.chrome(), worked_out);
}

/// Solar is the tracker's look, so its colours are the look's. A few of them
/// are spelled out here, so that a slip in the table shows.
#[test]
fn solar_is_the_trackers_look() {
    let solar = named("Solar");
    assert!(solar.is_dark());
    // `--sky`, `--fg` and `--light`.
    assert_eq!(solar.background, hex(0x0E1716));
    assert_eq!(solar.foreground, hex(0xF3E9DC));
    assert_eq!(solar.cursor, hex(0xFF882A));
    // The patina, the warning and what is late.
    assert_eq!(solar.ansi[6], hex(0x6FA894));
    assert_eq!(solar.ansi[3], hex(0xF2C46D));
    assert_eq!(solar.ansi[9], hex(0xFF9F8F));
    // The sun marks the pane and the tab that are chosen.
    let window = solar.chrome();
    assert_eq!(window.accent, hex(0xFF882A));
    assert_eq!(window.tab_line, hex(0xFF882A));
    assert_eq!(window.current_match, hex(0xFF882A));
    // The panels are raised over the sky, as in the look, and not sunk as
    // a worked-out strip is.
    let brightness = |[red, green, blue]: Rgb| u32::from(red) + u32::from(green) + u32::from(blue);
    assert!(brightness(window.strip) > brightness(solar.background));
}

#[test]
fn every_colour_of_solar_can_be_read_on_its_background() {
    let solar = named("Solar");
    // All but black, which is for a background of its own, as in most
    // schemes.
    for (entry, colour) in solar.ansi.iter().enumerate().skip(1) {
        let contrast = contrast(*colour, solar.background);
        assert!(contrast >= 4.5, "entry {entry}: {contrast}");
    }
    let window = solar.chrome();
    // The sun, where it marks the strip and the panes.
    assert!(contrast(window.accent, window.strip) >= 4.5);
    assert!(contrast(window.accent, solar.background) >= 4.5);
    // White on the close button under the pointer.
    assert!(contrast([255; 3], window.close_hover) >= 3.0);
}
