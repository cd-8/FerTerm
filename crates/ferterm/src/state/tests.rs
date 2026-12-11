//! Tests of the session file: what is written is read back as it was, what
//! is damaged or older or newer is read as far as it can be, and the file
//! is replaced whole.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::format;
use super::saved::MAX_WINDOWS;
use super::*;

/// A folder in the temporary folder, and what is in it, that are gone when
/// the test is over.
struct TempFolder(PathBuf);

impl TempFolder {
    /// A folder that nothing else uses, not made yet.
    fn new() -> TempFolder {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("ferterm-state-{}-{count}", std::process::id());
        TempFolder(std::env::temp_dir().join(name))
    }

    /// The place of the session file, within a folder that is not there.
    fn file(&self) -> PathBuf {
        file_in(&self.0.join("state"))
    }

    /// The names of the files that are in the folder of the session file.
    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(self.0.join("state")).unwrap();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The text of the file for the one window `saved`.
fn encode(saved: &Saved) -> String {
    format::encode(std::slice::from_ref(saved))
}

/// The first window of the file in `text`, which is its only one in a file
/// of one.
fn decode(text: &str) -> Option<Saved> {
    format::decode(text)?.into_iter().next()
}

fn pane(program: Program, directory: Option<&str>) -> Pane {
    Pane {
        program,
        directory: directory.map(PathBuf::from),
    }
}

fn shell() -> Node {
    Node::Pane(pane(Program::Default, None))
}

fn split(axis: Axis, share: u32, first: Node, second: Node) -> Node {
    Node::Split(Box::new(Split {
        axis,
        share,
        first,
        second,
    }))
}

/// A tab of three panes: one on the left, and two on the right, one above
/// the other.
fn three_panes() -> Tab {
    let right = split(
        Axis::Horizontal,
        20_000,
        Node::Pane(pane(Program::Profile("PowerShell".to_owned()), Some(r"C:\work"))),
        Node::Pane(pane(
            Program::Connect("ada@example.com:2222".to_owned()),
            None,
        )),
    );
    Tab {
        name: Some("build".to_owned()),
        color: Some([0x02, 0x75, 0xd8]),
        pinned: false,
        focus: 2,
        zoom: Some(1),
        layout: split(
            Axis::Vertical,
            32_768,
            Node::Pane(pane(Program::Default, Some(r"C:\Users\ada\project"))),
            right,
        ),
    }
}

fn window() -> Window {
    Window {
        width: 1280,
        height: 800,
        position: Some((-1920, 40)),
        maximised: true,
    }
}

fn session() -> Saved {
    Saved {
        tabs: vec![Tab::of(pane(Program::Default, None)), three_panes()],
        active: 1,
        window: Some(window()),
    }
}

/// The text of a file that has the lines `body` after the first.
fn file(body: &str) -> String {
    format!("ferterm-session 1\n{body}")
}

/// The names the tabs of `saved` have, `-` for a tab that has none.
fn names(saved: &Saved) -> Vec<String> {
    let name = |tab: &Tab| tab.name.clone().unwrap_or_else(|| "-".to_owned());
    saved.tabs.iter().map(name).collect()
}

/// Adds the lines of a tree of `count` panes that is as shallow as it can
/// be, to `text`.
fn balanced(text: &mut String, count: usize) {
    if count == 1 {
        text.push_str("pane default\n");
        return;
    }
    text.push_str("split vertical 100\n");
    balanced(text, count / 2);
    balanced(text, count - count / 2);
}

// Round trips.

#[test]
fn a_session_is_read_back_as_it_was_written() {
    let saved = session();
    let text = encode(&saved);
    assert_eq!(decode(&text), Some(saved));
}

#[test]
fn a_session_of_no_tabs_and_no_window_is_a_session() {
    let saved = Saved::default();
    assert_eq!(decode(&encode(&saved)), Some(saved));
}

#[test]
fn a_pinned_tab_is_a_line_of_its_own_and_is_read_back_pinned() {
    let mut pinned = Tab::of(pane(Program::Default, None));
    pinned.pinned = true;
    let saved = Saved {
        tabs: vec![pinned, Tab::of(pane(Program::Default, None))],
        active: 1,
        window: None,
    };
    let text = encode(&saved);
    assert_eq!(
        text,
        "ferterm-session 1\n\
         active 1\n\
         tab\n\
         pinned\n\
         focus 0\n\
         pane default\n\
         tab\n\
         focus 0\n\
         pane default\n"
    );
    assert_eq!(decode(&text), Some(saved));
    // A file from before there were pins has none, and a file that says it
    // twice or in another place of the tab says it once.
    let old = decode(&file("tab\npane default\n")).unwrap();
    assert!(!old.tabs[0].pinned);
    let odd = decode(&file("tab\nfocus 0\npinned\npane default\npinned\n")).unwrap();
    assert!(odd.tabs[0].pinned);
}

#[test]
fn the_text_of_a_session_is_the_lines_that_the_documentation_shows() {
    let saved = Saved {
        tabs: vec![
            Tab {
                name: Some("a b".to_owned()),
                color: Some([1, 2, 255]),
                pinned: false,
                focus: 1,
                zoom: Some(0),
                layout: split(Axis::Vertical, 100, shell(), shell()),
            },
            Tab::of(pane(Program::Profile("x".to_owned()), Some("D:\\"))),
        ],
        active: 0,
        window: Some(Window {
            width: 90,
            height: 80,
            position: None,
            maximised: false,
        }),
    };
    assert_eq!(
        encode(&saved),
        "ferterm-session 1\n\
         size 90 80\n\
         active 0\n\
         tab\n\
         name \"a b\"\n\
         color #0102ff\n\
         focus 1\n\
         zoom 0\n\
         split vertical 100\n\
         pane default\n\
         pane default\n\
         tab\n\
         focus 0\n\
         pane profile \"x\" dir \"D:\\\\\"\n"
    );
}

#[test]
fn names_and_directories_of_every_kind_are_read_back_as_they_were() {
    let odd = [
        "two words",
        "  leading and trailing  ",
        "a \"quoted\" name",
        r"back\slash and \n that is not a line feed",
        "line one\nline two\r\nline three",
        "tab\there",
        "\u{1b}[31mred\u{1b}[0m",
        "caf\u{e9} \u{65e5}\u{672c}\u{8a9e} \u{1f600} \u{5d0}\u{5d1}\u{5d2}",
        "\u{2028}\u{2029}",
        "# not a comment",
        "name \"inside\" focus 3",
        "pane default",
        "",
    ];
    let mut tabs = Vec::new();
    for text in odd {
        tabs.push(Tab {
            name: Some(text.to_owned()),
            color: None,
            pinned: false,
            focus: 0,
            zoom: None,
            layout: split(
                Axis::Vertical,
                1,
                Node::Pane(pane(Program::Profile(text.to_owned()), Some(text))),
                Node::Pane(pane(Program::Connect(text.to_owned()), Some(text))),
            ),
        });
    }
    let saved = Saved {
        tabs,
        active: 0,
        window: None,
    };
    let text = encode(&saved);
    // Whatever is in them, a name and a path are one line, and so is each of
    // `tab`, `name`, `focus`, `split` and the two panes that are in a tab,
    // after the two lines that start the file.
    assert_eq!(text.lines().count(), 2 + 6 * saved.tabs.len());
    assert_eq!(decode(&text), Some(saved));
}

/// Windows paths can hold what is not Unicode: a half of a pair of
/// surrogates stands for itself.
#[cfg(windows)]
#[test]
fn a_directory_that_is_not_text_is_left_out_and_the_pane_is_kept() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let wide: Vec<u16> = "C:\\a".encode_utf16().chain([0xD800]).collect();
    let directory = PathBuf::from(OsString::from_wide(&wide));
    assert!(directory.to_str().is_none());
    let saved = Saved {
        tabs: vec![Tab::of(Pane {
            program: Program::Profile("x".to_owned()),
            directory: Some(directory),
        })],
        active: 0,
        window: None,
    };
    let text = encode(&saved);
    assert!(!text.contains("dir"), "{text}");
    let read = decode(&text).unwrap();
    assert_eq!(
        read.tabs[0].layout,
        Node::Pane(pane(Program::Profile("x".to_owned()), None))
    );
}

#[test]
fn a_deep_tree_is_read_back_as_it_was() {
    // Each split has the pane it divides as its first side and a split of
    // the next one as its second, as splits made one after the other do.
    let mut node = shell();
    for depth in 0..40 {
        let axis = if depth % 2 == 0 {
            Axis::Horizontal
        } else {
            Axis::Vertical
        };
        node = split(axis, 1000 + depth, shell(), node);
    }
    let tab = Tab {
        name: None,
        color: None,
        pinned: false,
        focus: 20,
        zoom: Some(7),
        layout: node,
    };
    let saved = Saved {
        tabs: vec![tab],
        active: 0,
        window: None,
    };
    assert_eq!(decode(&encode(&saved)), Some(saved));
}

#[test]
fn a_window_is_written_only_as_far_as_it_is_known() {
    let mut saved = session();
    saved.window = Some(Window {
        position: None,
        maximised: false,
        ..window()
    });
    let text = encode(&saved);
    assert!(text.contains("size 1280 800\n"));
    assert!(!text.contains("position") && !text.contains("maximised"));
    assert_eq!(decode(&text), Some(saved.clone()));

    saved.window = None;
    assert!(!encode(&saved).contains("size"));
}

// Files that are not what they were.

#[test]
fn a_file_that_is_not_a_session_is_none() {
    for text in [
        "",
        "\n\n",
        "hello",
        "tab\npane default\n",
        "ferterm-session\n",
        "ferterm-session x\n",
        "ferterm-session 0\n",
        "ferterm-session -1\n",
        "ferterm-session 1 2\n",
        "ferterm-sessions 1\n",
        "\"ferterm-session\" 1\n",
        "{\"json\": true}",
        "\u{0}\u{1}\u{2}",
    ] {
        assert_eq!(decode(text), None, "{text:?}");
    }
}

#[test]
fn a_file_may_have_blank_lines_a_byte_order_mark_and_windows_line_ends() {
    let text = "\u{feff}\r\n\r\nferterm-session 1\r\n\r\nactive 0\r\ntab\r\nname \"x\"\r\n\r\npane default\r\n";
    let saved = decode(text).unwrap();
    assert_eq!(saved.tabs.len(), 1);
    assert_eq!(saved.tabs[0].name.as_deref(), Some("x"));
}

#[test]
fn a_file_of_a_later_version_is_read_for_what_this_version_knows() {
    let text = "ferterm-session 7\n\
        theme \"dark\"\n\
        size 800 600\n\
        flavour spicy\n\
        active 0\n\
        tab\n\
        name \"x\"\n\
        pinned\n\
        icon \"star\" 3\n\
        pane default dir \"C:\\\\x\" size 5 colour \"red\"\n";
    let saved = decode(text).unwrap();
    assert_eq!(saved.tabs.len(), 1);
    assert_eq!(
        saved.tabs[0].layout,
        Node::Pane(pane(Program::Default, Some(r"C:\x")))
    );
    assert_eq!(saved.window.unwrap().width, 800);
}

#[test]
fn a_pane_of_a_kind_this_version_does_not_know_runs_the_default_where_it_was() {
    let text = file(
        "tab\n\
         split vertical 100\n\
         pane serial \"COM3\" dir \"C:\\\\here\"\n\
         pane default\n",
    );
    let saved = decode(&text).unwrap();
    assert_eq!(
        saved.tabs[0].layout,
        split(
            Axis::Vertical,
            100,
            Node::Pane(pane(Program::Default, Some(r"C:\here"))),
            shell()
        )
    );
}

#[test]
fn a_pane_with_a_kind_that_is_named_and_lacks_its_name_is_damaged() {
    let text = file("tab\npane profile\ntab\npane default\n");
    let saved = decode(&text).unwrap();
    assert_eq!(saved.tabs.len(), 1);
    assert_eq!(saved.tabs[0].layout, shell());
}

#[test]
fn a_damaged_tab_is_left_out_and_the_others_are_kept() {
    // Each of these is a tab that is not a tree, or has a line that cannot
    // be read, between two that are whole.
    let damaged = [
        // A split that has one side.
        "tab\nname \"one\"\nsplit vertical 5\npane default\n",
        // A split that has none.
        "tab\nsplit vertical 5\n",
        // No pane.
        "tab\nname \"empty\"\n",
        // Two trees.
        "tab\npane default\npane default\n",
        // A pane after the tree is whole.
        "tab\nsplit horizontal 9\npane default\npane default\npane default\n",
        // An axis that is not one, and a share that is not a number.
        "tab\nsplit sideways 9\npane default\npane default\n",
        "tab\nsplit vertical lots\npane default\npane default\n",
        "tab\nsplit vertical\npane default\npane default\n",
        // A line that was cut off in a name, and one in a pane.
        "tab\nname \"cut off\npane default\n",
        "tab\npane profile \"cut\n",
        // A pane that is nothing.
        "tab\npane\n",
        // A pane whose directory is not text that was quoted.
        "tab\npane default dir \"a\\qb\"\n",
    ];
    for tab in damaged {
        let text = file(&format!(
            "tab\nname \"before\"\npane default\n{tab}tab\nname \"after\"\npane default\n"
        ));
        let saved = decode(&text).unwrap();
        assert_eq!(names(&saved), ["before", "after"], "{tab:?}");
    }
}

#[test]
fn a_file_cut_off_in_the_middle_keeps_the_tabs_before_the_cut() {
    let text = encode(&session());
    // Every length that ends a line or does not: what is read is the tabs
    // that are whole, which are never more than were written, and the file
    // is never a failure.
    for length in 0..text.len() {
        if !text.is_char_boundary(length) {
            continue;
        }
        let Some(saved) = decode(&text[..length]) else {
            continue;
        };
        assert!(saved.tabs.len() <= 2, "{length}");
        for tab in &saved.tabs {
            assert!(tab.focus < tab.layout.count());
        }
    }
    // Cut after the first tab, with a whole second tab not there yet.
    let first_tab_ends = text.find("tab\nname").unwrap();
    let saved = decode(&text[..first_tab_ends]).unwrap();
    assert_eq!(saved.tabs.len(), 1);
}

#[test]
fn what_is_out_of_range_is_brought_within_range() {
    let text = file(
        "active 9\n\
         size 0 600\n\
         tab\n\
         focus 40\n\
         zoom 40\n\
         color #12345\n\
         pane default\n\
         tab\n\
         focus 1\n\
         zoom 5\n\
         split vertical 100\n\
         pane default\n\
         pane default\n\
         tab\n\
         zoom 0\n\
         pane default\n",
    );
    let saved = decode(&text).unwrap();
    // A tab that does not exist is the last, and a window of no size is no
    // window.
    assert_eq!(saved.active, 2);
    assert_eq!(saved.window, None);
    let tab = |at: usize| &saved.tabs[at];
    assert_eq!((tab(0).focus, tab(0).zoom, tab(0).color), (0, None, None));
    assert_eq!((tab(1).focus, tab(1).zoom), (1, None));
    // Zooming the only pane there is is zooming nothing.
    assert_eq!(tab(2).zoom, None);
}

#[test]
fn the_tab_that_was_shown_is_still_the_one_when_an_earlier_one_was_damaged() {
    let text = file(
        "active 2\n\
         tab\nname \"a\"\npane default\n\
         tab\nname \"b\"\nsplit vertical 1\npane default\n\
         tab\nname \"c\"\npane default\n\
         tab\nname \"d\"\npane default\n",
    );
    let saved = decode(&text).unwrap();
    assert_eq!(names(&saved), ["a", "c", "d"]);
    assert_eq!(saved.active, 1);

    // The one that was shown is the damaged one: the next that is whole
    // is.
    let text = text.replace("active 2", "active 1");
    assert_eq!(decode(&text).unwrap().active, 1);
    // Past every tab that was kept: the last.
    let text = text.replace("active 1", "active 100");
    assert_eq!(decode(&text).unwrap().active, 2);
}

#[test]
fn a_tab_of_the_file_that_there_is_no_room_for_is_left_out() {
    let mut text = file("");
    for number in 0..MAX_TABS + 10 {
        text.push_str(&format!("tab\nname \"{number}\"\npane default\n"));
    }
    let saved = decode(&text).unwrap();
    assert_eq!(saved.tabs.len(), MAX_TABS);
    assert_eq!(saved.tabs[0].name.as_deref(), Some("0"));
}

#[test]
fn a_tab_of_more_panes_or_deeper_splits_than_there_is_room_for_is_left_out() {
    // As many panes as there is room for is not too many, and one more is.
    let mut text = file("tab\nname \"enough\"\n");
    balanced(&mut text, MAX_PANES);
    let saved = decode(&text).unwrap();
    assert_eq!(saved.tabs[0].layout.count(), MAX_PANES);

    let mut text = file("tab\nname \"many\"\n");
    balanced(&mut text, MAX_PANES + 1);
    text.push_str("tab\nname \"fine\"\npane default\n");
    assert_eq!(names(&decode(&text).unwrap()), ["fine"]);

    // Splits that are all open before a pane is read: as deep as there is
    // room for, which is one pane more than splits, and one split deeper.
    for (depth, kept) in [(MAX_DEPTH, true), (MAX_DEPTH + 1, false)] {
        let mut text = file("tab\nname \"deep\"\n");
        text.push_str(&"split vertical 100\n".repeat(depth));
        text.push_str(&"pane default\n".repeat(depth + 1));
        text.push_str("tab\nname \"fine\"\npane default\n");
        let saved = decode(&text).unwrap();
        let expected: &[&str] = if kept { &["deep", "fine"] } else { &["fine"] };
        assert_eq!(names(&saved), expected, "{depth}");
    }
}

// The file.

#[test]
fn a_session_is_written_to_its_file_with_the_folder_made_and_read_back() {
    let folder = TempFolder::new();
    let path = folder.file();
    assert_eq!(load(&path), None);
    save(&path, &[session()]).unwrap();
    assert_eq!(load(&path), Some(vec![session()]));
    // Nothing but the file is left in the folder.
    assert_eq!(folder.names(), [FILE]);
}

#[test]
fn a_session_replaces_the_one_that_was_there_whole() {
    let folder = TempFolder::new();
    let path = folder.file();
    save(&path, &[session()]).unwrap();
    let other = Saved {
        tabs: vec![Tab::of(pane(Program::Profile("Bash".to_owned()), None))],
        active: 0,
        window: None,
    };
    save(&path, std::slice::from_ref(&other)).unwrap();
    assert_eq!(load(&path), Some(vec![other]));
    assert_eq!(folder.names(), [FILE]);
    // Saving what is there is no change.
    save(&path, &[session()]).unwrap();
    save(&path, &[session()]).unwrap();
    assert_eq!(load(&path), Some(vec![session()]));
}

#[test]
fn a_session_that_cannot_be_written_leaves_the_one_that_was_there() {
    let folder = TempFolder::new();
    let path = folder.file();
    save(&path, &[session()]).unwrap();
    // The file's place is taken by a folder, which no file can replace.
    let taken = folder.0.join("state").join("taken");
    fs::create_dir_all(taken.join("inside")).unwrap();
    assert!(save(&taken, &[session()]).is_err());
    assert_eq!(load(&path), Some(vec![session()]));
    // The file that was to be written is not left behind.
    assert_eq!(folder.names(), [FILE, "taken"]);
}

#[test]
fn a_file_that_cannot_be_used_is_no_session() {
    let folder = TempFolder::new();
    let path = folder.file();
    fs::create_dir_all(path.parent().unwrap()).unwrap();

    fs::write(&path, b"").unwrap();
    assert_eq!(load(&path), None);
    // Not UTF-8, as what a program that writes UTF-16 leaves.
    fs::write(&path, b"f\0e\0r\0").unwrap();
    assert_eq!(load(&path), None);
    fs::write(&path, [0xff, 0xfe, 0xfd]).unwrap();
    assert_eq!(load(&path), None);
    // Larger than any session is, which is a file of something else.
    let mut large = encode(&session());
    large.push_str(&"tab\n".repeat(400_000));
    assert!(large.len() > 1024 * 1024);
    fs::write(&path, large).unwrap();
    assert_eq!(load(&path), None);
    // A folder in its place.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(load(&path), None);
}

#[test]
fn the_file_is_in_the_folder_of_the_state_under_its_own_name() {
    assert_eq!(
        file_in(std::path::Path::new("state")),
        std::path::Path::new("state").join("session.txt")
    );
}

// Several windows.

/// A window of one tab, which runs the profile `name`, at `position`.
fn window_of(name: &str, position: (i32, i32)) -> Saved {
    Saved {
        tabs: vec![Tab::of(pane(Program::Profile(name.to_owned()), None))],
        active: 0,
        window: Some(Window {
            width: 900,
            height: 600,
            position: Some(position),
            maximised: false,
        }),
    }
}

#[test]
fn several_windows_are_read_back_as_they_were_written_and_in_their_order() {
    let windows = vec![session(), window_of("Bash", (200, 80)), window_of("Zsh", (0, 0))];
    let text = format::encode(&windows);
    assert!(text.starts_with("ferterm-session 2\n"), "{text}");
    assert_eq!(format::decode(&text), Some(windows));
}

#[test]
fn a_file_of_one_window_is_the_file_that_the_first_version_wrote() {
    let text = format::encode(&[session()]);
    assert!(text.starts_with("ferterm-session 1\n"));
    assert!(!text.contains("window\n"), "{text}");
    assert_eq!(text, encode(&session()));
    assert_eq!(format::decode(&text), Some(vec![session()]));
}

#[test]
fn a_file_that_a_program_of_one_window_wrote_is_read_as_that_window() {
    // As the first version wrote it, with the lines of the window before
    // the first tab.
    let text = "ferterm-session 1\nsize 1280 800\nposition 100 50\nactive 1\n\
                tab\nname \"a\"\npane default\ntab\nname \"b\"\npane default\n";
    let windows = format::decode(text).unwrap();
    assert_eq!(windows.len(), 1);
    assert_eq!(names(&windows[0]), ["a", "b"]);
    assert_eq!(windows[0].active, 1);
    let place = windows[0].window.unwrap();
    assert_eq!((place.width, place.height, place.position), (1280, 800, Some((100, 50))));
}

#[test]
fn each_window_has_the_lines_of_its_own_and_none_leak_into_the_next() {
    let text = "ferterm-session 2\nsize 1280 800\nmaximised\nactive 1\n\
                tab\nname \"a\"\npane default\ntab\nname \"b\"\npane default\n\
                window\nactive 0\ntab\nname \"c\"\npane default\n\
                window\nsize 300 200\nposition 5 6\ntab\nname \"d\"\npane default\n";
    let windows = format::decode(text).unwrap();
    assert_eq!(windows.len(), 3);
    assert_eq!(names(&windows[0]), ["a", "b"]);
    assert_eq!(windows[0].active, 1);
    assert!(windows[0].window.unwrap().maximised);
    // The second says nothing of its size, and is not the first's.
    assert_eq!((names(&windows[1]), windows[1].window), (vec!["c".to_owned()], None));
    let third = windows[2].window.unwrap();
    assert_eq!((third.width, third.position, third.maximised), (300, Some((5, 6)), false));
}

#[test]
fn a_window_whose_tabs_are_damaged_is_a_window_of_no_tab_and_the_others_are_kept() {
    let text = "ferterm-session 2\ntab\nname \"a\"\npane default\n\
                window\ntab\nsplit vertical 1\npane default\n\
                window\ntab\nname \"c\"\npane default\n";
    let windows = format::decode(text).unwrap();
    assert_eq!(windows.len(), 3);
    assert_eq!(names(&windows[0]), ["a"]);
    assert!(windows[1].tabs.is_empty());
    assert_eq!(names(&windows[2]), ["c"]);
}

#[test]
fn no_window_is_written_as_a_session_of_no_tab() {
    let text = format::encode(&[]);
    assert_eq!(format::decode(&text), Some(vec![Saved::default()]));
}

#[test]
fn windows_past_as_many_as_a_program_has_are_left_out() {
    let windows: Vec<Saved> = (0..MAX_WINDOWS + 5).map(|at| window_of("Bash", (at as i32, 0))).collect();
    let read = format::decode(&format::encode(&windows)).unwrap();
    assert_eq!(read.len(), MAX_WINDOWS);
    assert_eq!(read[..], windows[..MAX_WINDOWS]);
}

#[test]
fn a_file_of_several_windows_is_written_to_its_file_and_read_back() {
    let folder = TempFolder::new();
    let path = folder.file();
    let windows = vec![session(), window_of("Bash", (200, 80))];
    save(&path, &windows).unwrap();
    assert_eq!(load(&path), Some(windows));
    assert_eq!(folder.names(), [FILE]);
}
