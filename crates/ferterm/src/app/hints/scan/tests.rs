use std::time::{Duration, Instant};

use super::Kind::{Hash, Path, Url};
use super::*;

fn scanned(line: &str) -> Vec<Found> {
    let chars: Vec<char> = line.chars().collect();
    let mut found = Vec::new();
    scan(&chars, &mut found);
    found
}

/// What is found in `line`, in the order it is found: the kind of each
/// thing and its text.
fn found(line: &str) -> Vec<(Kind, String)> {
    let chars: Vec<char> = line.chars().collect();
    let text = |found: &Found| chars[found.chars.clone()].iter().collect();
    let found = scanned(line);
    found
        .iter()
        .map(|found| (found.kind, text(found)))
        .collect()
}

fn url(text: &str) -> (Kind, String) {
    (Url, text.to_owned())
}

fn path(text: &str) -> (Kind, String) {
    (Path, text.to_owned())
}

fn hash(text: &str) -> (Kind, String) {
    (Hash, text.to_owned())
}

/// Checks that `line` holds nothing to find.
fn assert_nothing(line: &str) {
    assert_eq!(found(line), [], "in `{line}`");
}

/// A place in a file, as its line and its column.
type Place = Option<(u32, Option<u32>)>;

/// The paths found in `line`: what there is to open of each, and the place
/// in the file that goes with it.
fn opened(line: &str) -> Vec<(String, Place)> {
    let chars: Vec<char> = line.chars().collect();
    let paths = scanned(line).into_iter().filter(|found| found.kind == Path);
    paths
        .map(|found| {
            let target = &chars[found.chars.start..][..found.target];
            let place = found.position.map(|at| (at.line, at.column));
            (target.iter().collect(), place)
        })
        .collect()
}

// Addresses.

#[test]
fn an_address_is_found_by_its_scheme_in_either_case() {
    for address in [
        "http://example.com",
        "https://example.com/a/b.html",
        "file:///home/me/notes.txt",
        "FILE:///C:/Users/me/notes.txt",
        "HTTP://EXAMPLE.COM/A",
        "Https://example.com/?q=a+b&r=%20#top",
        "http://localhost:8080/",
        "http://[::1]:8080/x",
        "https://user:secret@example.com/~me/a_b-c.d",
    ] {
        assert_eq!(found(address), [url(address)]);
        let within = format!("see {address} there");
        assert_eq!(found(&within), [url(address)]);
    }
}

#[test]
fn what_ends_an_address_in_running_text_is_left_off() {
    let address = "https://example.com/a";
    let tails = [
        ".", ",", ";", ":", "!", "?", "'", "*", "**", "...", ").", ")", "]", "}", "\"", ">", "`",
        "',", ".)", "?!", " ", "\t",
    ];
    for tail in tails {
        let line = format!("{address}{tail} next");
        assert_eq!(found(&line), [url(address)], "before `{tail}`");
    }
    // What an address may well end with stays.
    for whole in [
        "https://example.com/",
        "https://example.com/a#",
        "https://example.com/a?b=",
        "https://example.com/a-",
        "https://example.com/a_",
        "https://example.com/~",
        "https://example.com/a&",
        "https://example.com/100%",
    ] {
        assert_eq!(found(&format!("{whole} next")), [url(whole)]);
    }
}

#[test]
fn a_closing_bracket_belongs_to_an_address_that_opened_it() {
    let wiki = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
    assert_eq!(found(wiki), [url(wiki)]);
    assert_eq!(found(&format!("({wiki})")), [url(wiki)]);
    assert_eq!(found(&format!("(see {wiki}).")), [url(wiki)]);
    assert_eq!(
        found("https://example.com/a(b)c(d)"),
        [url("https://example.com/a(b)c(d)")]
    );
    assert_eq!(
        found("[https://example.com/a[1]]"),
        [url("https://example.com/a[1]")]
    );
    assert_eq!(
        found("https://example.com/a)b"),
        [url("https://example.com/a")]
    );
    assert_eq!(
        found("https://example.com/a]b"),
        [url("https://example.com/a")]
    );
    // One that opens and does not close is kept: there is no telling.
    assert_eq!(
        found("https://example.com/a(b"),
        [url("https://example.com/a(b")]
    );
}

#[test]
fn addresses_are_found_in_what_wraps_them() {
    let (one, two) = ("https://example.com/a", "http://example.org/b?c=d&e=f");
    assert_eq!(
        found(&format!("<{one}>, \"{one}\", '{one}', `{one}`")),
        [url(one), url(one), url(one), url(one)]
    );
    assert_eq!(
        found(&format!("See {one}, or {two}.")),
        [url(one), url(two)]
    );
    assert_eq!(
        found(&format!("[a]({one})[b]({two})")),
        [url(one), url(two)]
    );
    assert_eq!(found(&format!("[the docs]({one} \"title\")")), [url(one)]);
    assert_eq!(
        found(&format!("<a href=\"{one}\">{two}</a>")),
        [url(one), url(two)]
    );
    assert_eq!(found(&format!("url({one});")), [url(one)]);
    assert_eq!(found(&format!("fetch('{one}').then(")), [url(one)]);
    assert_eq!(found(&format!("link={one}")), [url(one)]);
    assert_eq!(found(&format!("**{one}**")), [url(one)]);
}

#[test]
fn an_address_runs_on_through_the_letters_of_any_script() {
    assert_eq!(
        found("参见https://例え.jp/パス/页面。然后"),
        [url("https://例え.jp/パス/页面")]
    );
    assert_eq!(
        found("https://example.com/caf\u{e9}\u{3001}next"),
        [url("https://example.com/caf\u{e9}")]
    );
}

#[test]
fn an_address_without_a_scheme_is_found_from_its_www() {
    for address in [
        "www.example.com",
        "www.example.co.uk",
        "WWW.Example.COM/Path",
        "www.example.com/path?q=1#top",
        "www.example.com:8080/x",
        "www.a.b",
    ] {
        let scanned = scanned(&format!("visit {address}, or not."));
        assert_eq!(scanned.len(), 1, "{address}");
        assert_eq!(scanned[0].kind, Url);
        assert!(scanned[0].bare, "{address}");
        assert_eq!(scanned[0].chars, 6..6 + address.len());
    }
    assert!(!scanned("https://www.example.com")[0].bare);

    // A name of the web has a dot in it, and `www.` starts the name.
    for line in [
        "www.",
        "www.example",
        "www..com",
        "www.example.",
        "wwwexample.com",
    ] {
        assert_nothing(line);
    }
    assert_nothing("awww.example.com");
    assert_eq!(found("in/www.example.com"), [path("in/www.example.com")]);
}

#[test]
fn other_schemes_are_left_alone_and_so_is_what_is_in_them() {
    for line in [
        "ftp://ftp.example.com/pub/file.txt",
        "git clone ssh://git@github.com/me/ferterm.git",
        "s3://bucket/some/key.json",
        "ms-settings://display/a/b",
        "javascript://example.com/%0Aalert(1)",
        "vscode://file/C:/Users/me/x.rs:12:5",
        "xhttp://example.com/a/b",
        "redis://127.0.0.1:6379/0",
    ] {
        assert_nothing(line);
    }
    // What follows such an address is looked at as ever.
    assert_eq!(
        found("ssh://host/a/b then src/main.rs"),
        [path("src/main.rs")]
    );
}

#[test]
fn what_only_looks_like_the_start_of_an_address_is_none() {
    for line in [
        "http://",
        "https:// example.com",
        "http://.",
        "http://...",
        "http:/example.com",
        "http:example.com",
        "://example.com",
        "https",
        "https:",
    ] {
        assert_nothing(line);
    }
    // One letter before `://` is a drive, and what has no letter before it
    // is no scheme: the rest is read as any text is, here as a share.
    assert_eq!(found("C://Users/me"), [path("C://Users/me")]);
    assert_eq!(found("+://a/b/c"), [path("//a/b/c")]);
}

// Paths.

#[test]
fn a_path_from_a_drive_or_a_share_is_found() {
    for whole in [
        r"C:\Users\me\Documents\FerTerm",
        r"c:\x",
        r"C:\",
        "C:/Users/me/notes.txt",
        r"D:\a.b\c-d_e\f+g@h~i%j$k#l.txt",
        r"C:\\Users\\me\\escaped.json",
        r"\\server\share",
        r"\\server\share\dir\file.txt",
        "//server/share/dir",
        "C:\\Users\\\u{540d}\u{524d}\\\u{66f8}\u{985e}.txt",
    ] {
        assert_eq!(found(whole), [path(whole)]);
        assert_eq!(found(&format!("in {whole}, as said")), [path(whole)]);
    }
}

#[test]
fn a_rooted_path_is_found_when_it_has_a_second_name() {
    for whole in [
        "/usr/bin",
        "/usr/local/lib/libc.so.6",
        "/tmp/",
        "/proc/1234/fd",
        "/a/b",
    ] {
        assert_eq!(found(&format!("ls {whole} now")), [path(whole)]);
    }
    for whole in ["~/notes/todo.txt", "~/x", r"~\Documents\x.txt"] {
        assert_eq!(found(&format!("cat {whole}")), [path(whole)]);
    }
}

#[test]
fn anything_else_with_a_separator_and_a_letter_is_a_path() {
    for whole in [
        "src/main.rs",
        "./configure",
        "../up/x",
        r".\build\out.txt",
        r"..\up\x",
        r"crates\ferterm\src",
        "a/b",
        "src/",
        r"%APPDATA%\ferterm\config.toml",
        "$HOME/.config/ferterm",
        "node_modules/@types/node/index.d.ts",
        "docs/C#/notes.md",
        "target/release/ferterm.exe",
        "../../src/..",
        "foo/.",
        "2026-10-11/build.log",
    ] {
        assert_eq!(found(&format!("at {whole} here")), [path(whole)]);
    }
    // Which takes in what is no file. A label too many costs less than a
    // path that cannot be picked.
    assert_eq!(
        found("Proceed? [Y/n] and/or 24/7 on origin/main"),
        [path("Y/n"), path("and/or"), path("origin/main")]
    );
}

#[test]
fn what_only_looks_like_a_path_is_none() {
    for line in [
        // One name after the root: the options of Windows commands.
        "/tmp",
        "/all",
        "dir /b /s",
        "/?",
        "/",
        // The escapes of a text, and other things that start with one.
        r"\n",
        r"\t\tindented",
        r"\x1b[0m",
        r"\Windows\System32",
        r"\\",
        r"\\n",
        r"\\server",
        // No letter.
        "1/2",
        "10/11/2026",
        "24/7",
        "../..",
        "./",
        "//",
        "// a comment",
        "//TODO",
        "///",
        // No separator, however much it looks like a file.
        "Cargo.toml",
        "README",
        "main.c:10:5: error",
        "v0.1.0",
        "a.b.c",
        "...",
        "->",
        "C:",
        // A colon is no separator.
        "foo:bar",
        "localhost:8080",
        "127.0.0.1:8080",
        "12:30:45",
        "user@example.com",
        "-rw-r--r--",
    ] {
        assert_nothing(line);
    }
}

#[test]
fn an_option_stuck_to_its_path_is_not_told_from_it() {
    // What is found here is not what a user would have picked out. It is
    // what the rules give, and they are kept simple.
    assert_eq!(found("-I/usr/include"), [path("-I/usr/include")]);
    assert_nothing(r"-IC:\include");
    assert_eq!(found("--out=/tmp/x.o"), [path("/tmp/x.o")]);
    assert_eq!(found(r"--dir=C:\out\x"), [path(r"C:\out\x")]);
}

#[test]
fn a_full_stop_and_other_marks_after_a_path_are_left_off() {
    let whole = "src/main.rs";
    let tails = [
        ".", ",", ";", ":", "!", "?", ")", "]", "}", "\"", "'", ">", "...", ").", " ", ":.", "|",
        "*", "=", "&",
    ];
    for tail in tails {
        let line = format!("{whole}{tail} next");
        assert_eq!(found(&line), [path(whole)], "before `{tail}`");
    }
    for (line, whole) in [
        ("(src/main.rs)", "src/main.rs"),
        ("<src/main.rs>", "src/main.rs"),
        ("[src/main.rs]", "src/main.rs"),
        ("{src/main.rs}", "src/main.rs"),
        ("see C:\\x\\y.txt.", "C:\\x\\y.txt"),
        ("in /usr/lib/x.so.", "/usr/lib/x.so"),
        ("key=a/b,c/d", "a/b"),
    ] {
        assert_eq!(found(line)[0], path(whole), "in `{line}`");
    }
    assert_eq!(
        found("PATH=/usr/bin:/bin:/usr/local/bin"),
        [path("/usr/bin"), path("/usr/local/bin")]
    );
    assert_eq!(found(r"C:\a\b;D:\c\d"), [path(r"C:\a\b"), path(r"D:\c\d")]);
}

#[test]
fn a_bracketed_part_of_a_name_belongs_to_its_path() {
    for whole in [
        "app/(admin)/page.tsx",
        "pages/[id].tsx",
        "src/{gen}/out.rs",
        r"C:\apps\tool(old)\run.exe",
    ] {
        assert_eq!(found(&format!("({whole})")), [path(whole)]);
    }
    // Not one that opens before the path has a separator, or that does
    // not close, or that is within another.
    assert_eq!(found("open(src/main.rs)"), [path("src/main.rs")]);
    assert_eq!(found("src/a(b/c.rs"), [path("src/a"), path("b/c.rs")]);
    assert_eq!(found("a/b(c(d)e)"), [path("a/b")]);
    assert_eq!(found("a/b(c]d"), [path("a/b")]);
}

#[test]
fn the_place_in_a_file_goes_with_its_path() {
    let at = |line, column| Some((line, column));
    for (line, place) in [
        ("src/main.rs:12", at(12, None)),
        ("src/main.rs:12:5", at(12, Some(5))),
        ("src/main.rs:12:5: error", at(12, Some(5))),
        ("src/main.rs:12: error", at(12, None)),
        ("src/main.rs:12:x", at(12, None)),
        ("src/main.rs(12)", at(12, None)),
        ("src/main.rs(12,5)", at(12, Some(5))),
        ("src/main.rs(12,5): error TS2304", at(12, Some(5))),
        ("src/main.rs:0:0", at(0, Some(0))),
        (
            "src/main.rs:123456789:987654321",
            at(123_456_789, Some(987_654_321)),
        ),
        ("src/main.rs:13:#![allow(dead_code)]", at(13, None)),
        // None of these is one.
        ("src/main.rs", None),
        ("src/main.rs:", None),
        ("src/main.rs: 12", None),
        ("src/main.rs:x:5", None),
        ("src/main.rs (12)", None),
        ("src/main.rs(12", None),
        ("src/main.rs(12,)", None),
        ("src/main.rs.:12", None),
        // More digits than a place in a file has.
        ("src/main.rs:1234567890", None),
    ] {
        assert_eq!(opened(line), [("src/main.rs".to_owned(), place)], "{line}");
    }

    // Brackets around what is no number are a part of the name, as they
    // are anywhere in a path.
    assert_eq!(
        opened("src/main.rs(x) and src/main.rs(12x)"),
        [
            ("src/main.rs(x)".to_owned(), None),
            ("src/main.rs(12x)".to_owned(), None)
        ]
    );

    // The whole is what was found, and the path alone is what to open.
    assert_eq!(found("at src/main.rs:12:5."), [path("src/main.rs:12:5")]);
    assert_eq!(found("at src/main.rs(12,5)."), [path("src/main.rs(12,5)")]);
    assert_eq!(
        opened(r"C:\Users\me\app\index.js:12:5"),
        [(r"C:\Users\me\app\index.js".to_owned(), at(12, Some(5)))]
    );
    assert_eq!(
        opened("/usr/include/stdio.h:27 and ~/x/y.c:3:1"),
        [
            ("/usr/include/stdio.h".to_owned(), at(27, None)),
            ("~/x/y.c".to_owned(), at(3, Some(1)))
        ]
    );
}

#[test]
fn quotes_carry_a_path_over_blanks() {
    for whole in [
        r"C:\Program Files\Git\bin\git.exe",
        r"C:\Program Files (x86)\Common Files",
        "/home/me/My Documents/notes, final.txt",
        "~/my notes/todo.md",
        "./build output/app.exe",
        "../other dir/x",
        r"\\server\share\my docs\a.txt",
        "C:/Users/First Last/it's here.txt",
    ] {
        for quote in ['"', '`', '\''] {
            if whole.contains(quote) {
                continue;
            }
            let line = format!("open {quote}{whole}{quote} --flag");
            assert_eq!(found(&line), [path(whole)], "in {quote}");
        }
    }
    // The place in the file may be within them.
    assert_eq!(
        opened("\"./build output/app.rs:12:5\""),
        [("./build output/app.rs".to_owned(), Some((12, Some(5))))]
    );
    assert_eq!(
        opened(r"'C:\my app\main.py:7'"),
        [(r"C:\my app\main.py".to_owned(), Some((7, None)))]
    );
}

#[test]
fn only_what_starts_as_a_path_starts_is_taken_blanks_and_all() {
    assert_eq!(found("\"no/such thing here\""), [path("no/such")]);
    assert_eq!(
        found("'cannot find src/main.rs in the tree'"),
        [path("src/main.rs")]
    );
    assert_eq!(
        found("it's /usr/local/bin and that's it"),
        [path("/usr/local/bin")]
    );
    // Nor what does not close, has a blank at an end, or is no path.
    assert_eq!(
        found(r#""C:\Program Files\Git"#),
        [path(r"C:\Program"), path(r"Files\Git")]
    );
    assert_eq!(found("'/tmp/a b '"), [path("/tmp/a")]);
    assert_nothing("'/tmp'");
    assert_nothing("\"/ is the root\"");
    assert_nothing("'. /'");
}

#[test]
fn the_path_of_a_prompt_is_found_whole() {
    for (line, whole) in [
        (
            r"PS C:\Users\me\Documents\FerTerm> cargo test",
            r"C:\Users\me\Documents\FerTerm",
        ),
        (
            r"PS C:\Program Files\Git> git status",
            r"C:\Program Files\Git",
        ),
        (r"C:\Users\First Last>dir", r"C:\Users\First Last"),
        (
            r"C:\Users\me\OneDrive - Corp\Docs>",
            r"C:\Users\me\OneDrive - Corp\Docs",
        ),
        (
            r"(venv) PS C:\Users\me\my project> python",
            r"C:\Users\me\my project",
        ),
        (r"C:\Program Files (x86)>", r"C:\Program Files (x86)"),
        (r"PS \\server\share\my docs> dir", r"\\server\share\my docs"),
        (r"C:\>", r"C:\"),
        (r"C:\Users\me>", r"C:\Users\me"),
    ] {
        assert_eq!(found(line)[0], path(whole), "in `{line}`");
    }
}

#[test]
fn a_blank_ends_a_path_that_is_no_prompt() {
    // Output sent somewhere, and the head of an arrow.
    assert_eq!(
        found(r"type C:\logs\app.log > C:\logs\copy.log"),
        [path(r"C:\logs\app.log"), path(r"C:\logs\copy.log")]
    );
    assert_eq!(
        found(r"C:\src\a.rs -> C:\src\b.rs"),
        [path(r"C:\src\a.rs"), path(r"C:\src\b.rs")]
    );
    assert_eq!(found(r"C:\a => b>"), [path(r"C:\a")]);
    // Nothing that no name of a file has lies before a prompt's `>`.
    assert_eq!(
        found(r"copy C:\a\b.txt D:\c\d>"),
        [path(r"C:\a\b.txt"), path(r"D:\c\d")]
    );
    assert_eq!(found("C:\\a b \"c\">"), [path(r"C:\a")]);
    // Only the first drive of a line is looked at for one.
    assert_eq!(found(r"C:\a D:\my docs>"), [path(r"C:\a"), path(r"D:\my")]);
    // And a `>` that is far off is not a prompt's.
    let far = format!(r"C:\a {}>", "b ".repeat(200));
    assert_eq!(found(&far), [path(r"C:\a")]);
    // Without a `>` at all, it is two things.
    assert_eq!(
        found(r" Directory of C:\Program Files\Git"),
        [path(r"C:\Program"), path(r"Files\Git")]
    );
}

// Hashes.

#[test]
fn a_hash_is_found_where_it_stands_by_itself() {
    let full = "82881a5f0c1e9d3b7a6f5e4d3c2b1a0987654321";
    assert_eq!(full.len(), 40);
    for whole in [
        "82881a5",
        "13bafb1",
        "0a1b2c3d4e5f",
        full,
        "abc1234",
        "1234abc",
    ] {
        for line in [
            whole.to_owned(),
            format!("commit {whole}"),
            format!("({whole})"),
            format!("[{whole}]"),
            format!("{whole}: fix"),
            format!("rev={whole},"),
            format!("{whole}~2"),
            format!("{whole}^"),
            format!("\"{whole}\"."),
        ] {
            assert_eq!(found(&line), [hash(whole)], "in `{line}`");
        }
    }
    assert_eq!(
        found("Updating 82881a5..13bafb1"),
        [hash("82881a5"), hash("13bafb1")]
    );
    assert_eq!(
        found("82881a5:src/main.rs"),
        [hash("82881a5"), path("src/main.rs")]
    );
}

#[test]
fn a_word_or_a_number_is_no_hash() {
    let (forty, more) = ("a1".repeat(20), "a1".repeat(20) + "b");
    assert_eq!(found(&forty), [hash(&forty)]);
    for line in [
        // All letters and all digits.
        "acceded",
        "defaced",
        "deadbeef",
        "1234567",
        "100644",
        "1728600000",
        // Too short and too long.
        "abc123",
        "82881a",
        more.as_str(),
        // Not as git prints it.
        "82881A5",
        "ABCDEF12",
        "0x7ffe1234abcd",
        "g2414721",
        "82881a5g",
        "x82881a5",
        "82881a5\u{e9}",
        // Part of something else.
        "82881a5-dirty",
        "fix-82881a5",
        "feature_82881a5",
        "82881a5_old",
        "#1a2b3c4d",
        "color: #1a2b3c4d;",
        "550e8400-e29b-41d4-a716-446655440000",
        "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
    ] {
        assert_nothing(line);
    }
}

// One thing within another, and the order of things.

#[test]
fn what_lies_within_another_thing_is_not_found_by_itself() {
    for whole in [
        "https://github.com/me/ferterm/commit/82881a5",
        "https://example.com/src/main.rs:12:5",
        "https://example.com/?next=http://example.org/a/b",
        "file:///home/me/82881a5.txt",
        "http://www.example.com/www.example.org",
    ] {
        assert_eq!(found(&format!("at {whole} now")), [url(whole)]);
    }
    for whole in [
        ".git/objects/82/881a5f0c1e9d3b7a6f5e4d3c2b1a0987654321",
        r"target\debug\deps\ferterm-1a2b3c4d5e6f7a8b.exe",
        "cache/82881a5/www.example.com/index.html",
        r"C:\repos\82881a5\src",
    ] {
        assert_eq!(found(&format!("at {whole} now")), [path(whole)]);
    }
    assert_eq!(
        found("\"/srv/www.example.com/82881a5 backup/index.html\""),
        [path("/srv/www.example.com/82881a5 backup/index.html")]
    );
}

/// What a shell prints, line by line, and what is to be found in each.
const LINES: &[(&str, &[(Kind, &str)])] = &[
    // rustc and cargo.
    ("error[E0425]: cannot find value `x` in this scope", &[]),
    ("  --> src/main.rs:12:5", &[(Path, "src/main.rs:12:5")]),
    (
        r"   --> crates\ferterm\src\app\hints.rs:230:17",
        &[(Path, r"crates\ferterm\src\app\hints.rs:230:17")],
    ),
    ("   |", &[]),
    ("12 |     let y = x + 1;", &[]),
    ("   = note: `#[warn(unused_variables)]` on by default", &[]),
    (
        r"   Compiling ferterm v0.1.0 (C:\Users\me\FerTerm\crates\ferterm)",
        &[(Path, r"C:\Users\me\FerTerm\crates\ferterm")],
    ),
    (
        r"     Running `target\debug\deps\ferterm-1a2b3c4d5e6f7a8b.exe`",
        &[(Path, r"target\debug\deps\ferterm-1a2b3c4d5e6f7a8b.exe")],
    ),
    (
        "thread 'main' panicked at crates/ferterm/src/app/tabs.rs:424:57:",
        &[(Path, "crates/ferterm/src/app/tabs.rs:424:57")],
    ),
    (
        r"error: could not find `Cargo.toml` in `C:\Users\me\My Stuff` or any parent directory",
        &[(Path, r"C:\Users\me\My Stuff")],
    ),
    (
        "For more information about this error, try `rustc --explain E0425`.",
        &[],
    ),
    (
        "  = help: see https://doc.rust-lang.org/error_codes/E0425.html for more",
        &[(Url, "https://doc.rust-lang.org/error_codes/E0425.html")],
    ),
    // Other compilers.
    (
        "main.c:10:5: error: 'x' undeclared (first use in this function)",
        &[],
    ),
    (
        "src/parser.c:10:5: error: expected ';' before '}' token",
        &[(Path, "src/parser.c:10:5")],
    ),
    ("./main.go:12:5: undefined: x", &[(Path, "./main.go:12:5")]),
    (
        r"src\render\mod.cpp(42,17): error C2065: 'x': undeclared identifier",
        &[(Path, r"src\render\mod.cpp(42,17)")],
    ),
    (
        "src/app.ts(12,5): error TS2304: Cannot find name 'x'.",
        &[(Path, "src/app.ts(12,5)")],
    ),
    (
        r#"  File "C:\Users\me\my app\main.py", line 12, in <module>"#,
        &[(Path, r"C:\Users\me\my app\main.py")],
    ),
    (
        r"    at Object.<anonymous> (C:\Users\me\app\index.js:12:5)",
        &[(Path, r"C:\Users\me\app\index.js:12:5")],
    ),
    (
        "    at file:///C:/Users/me/app/index.mjs:12:5",
        &[(Url, "file:///C:/Users/me/app/index.mjs:12:5")],
    ),
    (
        "error in /usr/lib/x86_64-linux-gnu/libc.so.6: undefined symbol",
        &[(Path, "/usr/lib/x86_64-linux-gnu/libc.so.6")],
    ),
    (
        r"npm ERR! path C:\Users\me\app\package.json",
        &[(Path, r"C:\Users\me\app\package.json")],
    ),
    // git.
    (
        "82881a5 Tick scrollback memory in the plan",
        &[(Hash, "82881a5")],
    ),
    (
        "13bafb1 Merge scrollback: history kept as text and runs",
        &[(Hash, "13bafb1")],
    ),
    (
        "* 993b9ba (HEAD -> main) Test that word motions go through scrollback",
        &[(Hash, "993b9ba")],
    ),
    (
        "commit 82881a5f0c1e9d3b7a6f5e4d3c2b1a0987654321 (HEAD -> main, origin/main)",
        &[
            (Hash, "82881a5f0c1e9d3b7a6f5e4d3c2b1a0987654321"),
            (Path, "origin/main"),
        ],
    ),
    (
        "Merge: 13bafb1 993b9ba",
        &[(Hash, "13bafb1"), (Hash, "993b9ba")],
    ),
    ("Author: Some One <some.one@example.com>", &[]),
    ("Date:   Sat Oct 10 14:26:43 2026 +0200", &[]),
    (
        "Updating 82881a5..13bafb1",
        &[(Hash, "82881a5"), (Hash, "13bafb1")],
    ),
    (
        "diff --git a/src/main.rs b/src/main.rs",
        &[(Path, "a/src/main.rs"), (Path, "b/src/main.rs")],
    ),
    (
        "index 83db48f..bf0a8e1 100644",
        &[(Hash, "83db48f"), (Hash, "bf0a8e1")],
    ),
    ("@@ -12,7 +12,9 @@ fn main() {", &[]),
    ("On branch m7-models", &[]),
    ("Changes not staged for commit:", &[]),
    (
        "  (use \"git add <file>...\" to update what will be committed)",
        &[],
    ),
    (
        "\tmodified:   crates/ferterm/src/app/mod.rs",
        &[(Path, "crates/ferterm/src/app/mod.rs")],
    ),
    (
        "\trenamed:    docs/old.md -> docs/new.md",
        &[(Path, "docs/old.md"), (Path, "docs/new.md")],
    ),
    (
        "\tcrates/ferterm/src/app/hints/",
        &[(Path, "crates/ferterm/src/app/hints/")],
    ),
    (
        "remote:      https://github.com/me/ferterm/pull/new/m7-models",
        &[(Url, "https://github.com/me/ferterm/pull/new/m7-models")],
    ),
    ("To github.com:me/ferterm.git", &[(Path, "me/ferterm.git")]),
    // The prompts of PowerShell and of cmd, and what is typed at them.
    (
        r"PS C:\Users\me\Documents\FerTerm> cargo test --workspace -j 2",
        &[(Path, r"C:\Users\me\Documents\FerTerm")],
    ),
    (
        r"PS C:\Program Files\Git> git status",
        &[(Path, r"C:\Program Files\Git")],
    ),
    (
        r"C:\Users\First Last>dir /b",
        &[(Path, r"C:\Users\First Last")],
    ),
    (
        r"(venv) PS C:\Users\me\my project> python -m pytest tests/test_app.py",
        &[
            (Path, r"C:\Users\me\my project"),
            (Path, "tests/test_app.py"),
        ],
    ),
    (
        r#"C:\>cd "C:\Program Files (x86)\Common Files""#,
        &[
            (Path, r"C:\"),
            (Path, r"C:\Program Files (x86)\Common Files"),
        ],
    ),
    (
        r"At C:\Users\me\deploy.ps1:12 char:5",
        &[(Path, r"C:\Users\me\deploy.ps1:12")],
    ),
    (
        r" Directory of C:\Users\me\Documents",
        &[(Path, r"C:\Users\me\Documents")],
    ),
    ("10/11/2026  04:01 AM    <DIR>          crates", &[]),
    ("-rw-r--r-- 1 me staff 1234 Oct 11 04:01 Cargo.toml", &[]),
    ("-rw-r--r-- 1 me staff 10485760 Oct 11 04:01 big.bin", &[]),
    // Two things that the rules get wrong, kept here so that it is known.
    // A rate reads as a path, as anything with a separator and a letter
    // does. And the `$` of a shell's prompt is a character of names, which
    // `$HOME/x` and the share `\\server\c$` need it to be.
    (
        "Receiving objects: 100% (1234567/1234567), 12.34 MiB | 1.50 MiB/s, done.",
        &[(Path, "MiB/s")],
    ),
    (
        "me@host:~/src/ferterm$ cp ~/notes/todo.txt /mnt/backup/",
        &[
            (Path, "~/src/ferterm$"),
            (Path, "~/notes/todo.txt"),
            (Path, "/mnt/backup/"),
        ],
    ),
    // Addresses in what is written for people.
    (
        "See https://example.com/docs, or http://example.org/a?b=c&d=e.",
        &[
            (Url, "https://example.com/docs"),
            (Url, "http://example.org/a?b=c&d=e"),
        ],
    ),
    (
        "(see https://en.wikipedia.org/wiki/Rust_(programming_language))",
        &[(
            Url,
            "https://en.wikipedia.org/wiki/Rust_(programming_language)",
        )],
    ),
    (
        "[the docs](https://example.com/guide/intro.html) and [plan](docs/PLAN.md).",
        &[
            (Url, "https://example.com/guide/intro.html"),
            (Path, "docs/PLAN.md"),
        ],
    ),
    (
        "Visit www.example.com/path?q=1 for more.",
        &[(Url, "www.example.com/path?q=1")],
    ),
    (
        "curl -fsSL https://sh.rustup.rs | sh",
        &[(Url, "https://sh.rustup.rs")],
    ),
    (
        "Listening on http://127.0.0.1:8080/ (press Ctrl+C to quit)",
        &[(Url, "http://127.0.0.1:8080/")],
    ),
    ("git clone ssh://git@github.com/me/ferterm.git", &[]),
];

#[test]
fn the_lines_a_shell_prints_hold_what_a_reader_sees_in_them() {
    for &(line, expected) in LINES {
        let expected: Vec<(Kind, String)> = expected
            .iter()
            .map(|&(kind, text)| (kind, text.to_owned()))
            .collect();
        assert_eq!(found(line), expected, "in `{line}`");
    }
}

// Lines that are long, damaged or hostile.

#[test]
fn nothing_longer_than_the_longest_is_found_nor_any_part_of_it() {
    let address = |length: usize| {
        format!(
            "https://e.co/{}",
            "a/".repeat(length).split_at(length - 13).0
        )
    };
    assert_eq!(address(LONGEST).len(), LONGEST);
    assert_eq!(found(&address(LONGEST)), [url(&address(LONGEST))]);
    assert_nothing(&address(LONGEST + 1));
    assert_nothing(&format!("www.e.co/{}", "a/".repeat(LONGEST)));

    let relative = |length: usize| "a/".repeat(length).split_at(length).0.to_owned();
    assert_eq!(found(&relative(LONGEST)), [path(&relative(LONGEST))]);
    assert_nothing(&relative(LONGEST + 1));
    assert_nothing(&format!(r"C:\{}", "a\\".repeat(LONGEST)));
    assert_nothing(&format!("\"/a/{}\"", "b c/".repeat(LONGEST)).replace("b c/", "bc/"));

    // What comes after it is found as ever.
    let line = format!("{} src/main.rs", relative(3 * LONGEST));
    assert_eq!(found(&line), [path("src/main.rs")]);
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.0 >> 33) % sides as u64) as usize
    }
}

/// Checks what holds of whatever is found in any line at all.
fn assert_sound(line: &[char], found: &[Found]) {
    let mut reached = 0;
    for found in found {
        // Said only where a check fails: a line may be long and hold many.
        let what = || {
            let around = found.chars.start.saturating_sub(20)..line.len().min(found.chars.end + 20);
            let text: String = line[around].iter().collect();
            format!("{found:?} in `{text}`")
        };
        // In order, and no two share a character.
        assert!(found.chars.start >= reached, "{}", what());
        assert!(found.chars.start < found.chars.end, "{}", what());
        assert!(found.chars.end <= line.len(), "{}", what());
        reached = found.chars.end;
        assert!(found.chars.len() <= LONGEST, "{}", what());
        let target = 1..=found.chars.len();
        assert!(target.contains(&found.target), "{}", what());
        let placed = found.position.is_some();
        match found.kind {
            Url => assert!(!placed, "{}", what()),
            Path => assert!(!found.bare, "{}", what()),
            Hash => assert!(!placed && !found.bare, "{}", what()),
        }
        // A place in the file is what follows the path, and only then is
        // there more to a thing than what there is to open.
        assert_eq!(placed, found.target < found.chars.len(), "{}", what());
        // Nothing starts or ends with a blank.
        let ends = [line[found.chars.start], line[found.chars.end - 1]];
        assert!(!ends.iter().any(|c| c.is_whitespace()), "{}", what());
    }
}

#[test]
fn whatever_a_line_holds_what_is_found_in_it_is_sound() {
    let pieces = [
        "a", "b", "f", "1", "7", "e", "/", "/", "\\", "\\", ":", ".", ".", "(", ")", "[", "]", "{",
        "}", "\"", "'", "`", " ", " ", ">", "<", "-", "_", "#", "~", ",", ";", "=", "*", "?", "!",
        "\u{4e16}", "\u{e9}", "\t", "\u{7}", "http://", "https://", "file://", "www.", "C:\\",
        "\\\\", "://", "PS ", "abc1234", "src/", ".rs", ":12", "(3,4)", "x.com", "ssh://",
    ];
    let mut dice = Dice(11);
    let mut found = Vec::new();
    let mut kinds = [0_usize; 3];
    for _ in 0..20_000 {
        let length = 1 + dice.roll(40);
        let line: String = (0..length)
            .map(|_| pieces[dice.roll(pieces.len())])
            .collect();
        let chars: Vec<char> = line.chars().collect();
        found.clear();
        scan(&chars, &mut found);
        assert_sound(&chars, &found);
        for found in &found {
            kinds[found.kind as usize] += 1;
        }
    }
    // The lines were of a kind to hold all three.
    assert!(kinds.iter().all(|&count| count > 100), "{kinds:?}");
}

#[test]
fn a_long_line_of_anything_takes_time_in_step_with_its_length() {
    // Each of these makes some rule look ahead, give up or start over as
    // often as can be. Were any of that to cost more the longer the line
    // is, a line of this length would take minutes.
    let repeated = [
        "a",
        "1",
        "a1",
        "/",
        "\\",
        ".",
        ":",
        "(",
        ")",
        "'",
        "\"",
        " ",
        "a/",
        "a/b ",
        "a/(",
        "a/(b",
        "a/(1)",
        "a/b.",
        "a/b:1",
        "a/b:1:",
        "'/a ",
        "\"/a b",
        "'/a",
        "`./a b` ",
        "C:\\ ",
        "C:\\a b",
        "\\\\a\\b ",
        "\\\\a\\b c",
        "PS C:\\a b",
        "www.",
        "www.a.b ",
        "http://",
        "http://a ",
        "x://",
        "http://a(",
        "http://a)",
        "abc1234 ",
        "abc1234.",
        "abc1234-",
        "\u{4e16}/",
    ];
    const LENGTH: usize = 200_000;
    let mut found = Vec::new();
    for piece in repeated {
        let line: Vec<char> = piece.chars().cycle().take(LENGTH).collect();
        let started = Instant::now();
        found.clear();
        scan(&line, &mut found);
        let took = started.elapsed();
        assert!(took < Duration::from_secs(5), "`{piece}` took {took:?}");
        assert_sound(&line, &found);
        // No more is found than there is room for: the least of things
        // is two characters, and no two share one.
        assert!(found.len() <= LENGTH / 2, "`{piece}`: {}", found.len());
    }
}

#[test]
fn a_line_of_nothing_holds_nothing() {
    assert_nothing("");
    assert_nothing(" ");
    assert_nothing("\t \t");
    assert_nothing("\u{0}\u{7}\u{1b}");
    assert_nothing(&"\u{4e16}".repeat(50));
}
