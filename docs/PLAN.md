# FerTerm plan

FerTerm is a terminal emulator written in Rust. It hosts a shell over a PTY and
draws the result in its own window.

## Goals

- **Keyboard only.** Every user-facing action is reachable from the keyboard.
- **Really lightweight.** Small binary, low memory, fast start, zero CPU when idle.
- **Modular.** A feature added later should land in one module.
- **Cross-platform eventually.** Windows first, then Linux and macOS.

## Decisions

| Topic | Decision |
|---|---|
| Platforms | Windows first (ConPTY); Linux and macOS later (POSIX PTY) |
| Splits and tabs | Built in, no external multiplexer |
| Key model | Vim-like and modal |
| Escape-sequence syntax | The `vte` crate, hidden inside the core |
| Window and input | `winit` |
| Rendering | CPU: glyph outlines read with `ttf-parser` when first drawn and filled with `ab_glyph_rasterizer`, drawn straight into the pixels of the window's `softbuffer` surface. Only what changed is painted and presented. A character the font lacks is borrowed from a short list of fonts the platform comes with, looked for when it is first shown and mapped, not read; emoji are drawn in one colour. Box-drawing lines and block elements (U+2500 to U+259F) are drawn by code, so that they join from cell to cell |
| Threading | The main thread owns all state. Each PTY has a reader thread that forwards output over a bounded channel, and a writer thread inside `pty` so that sending input never blocks |
| Window chrome | No system title bar. FerTerm draws its own strip, in the style of Tabby: the title now, the tabs later, and the minimise, maximise and close buttons |
| Config file | TOML, read with the parser of the `toml` crate alone (no serde) and walked by hand against a declared layout. The crate is confined to `config/document.rs` |
| Recording format | asciinema's asciicast v2, so its tools can play our files and we can play theirs, plus one entry kind of our own (`B`, bytes that are not UTF-8, as hex) without which replay is not exact. Written and read by hand, no JSON crate |
| Async runtime, GUI toolkit | None |
| SSH | The system's OpenSSH client, run in a pane by a profile. No SSH library |
| Look | Tabby's: its tab bar, its default colours, its buttons |

## Architecture

The shell's output is an ordered byte stream and the screen is state derived
from it. The core is therefore a pure state machine: bytes in, grid out. It never
calls outward. When the terminal has to answer the shell, it queues the bytes and
the app drains them.

```
keys ─► keymap ─┬─ bound ───► Command ─► app (panes, modes, layout)
                └─ unbound ─► Terminal::encode_key ─► PTY ─► shell

shell ─► PTY reader thread ─(bounded channel)─► Terminal::advance(bytes)
                                                    └─► grid + damage ─► renderer
```

### Modules

| Module | Owns | Hides |
|---|---|---|
| `crates/ferterm-core` | `Terminal`, `Cell`, `Key` | VT parsing, grid, scrollback, modes, wide characters, key encoding |
| `ferterm::pty` | `Pty` | ConPTY now, POSIX later |
| `ferterm::render` | `Renderer` | Fonts, glyph cache, colour resolution, cells to pixels |
| `ferterm::clipboard` | Text in and out of the system clipboard | The OS clipboard API |
| `ferterm::open` | Opening a web address in the user's browser | The OS call. Refuses everything but `http` and `https` |
| `ferterm::record` | `Recorder`, `Recording`, `Player` | The file format of a recording, the thread that writes it, its size cap |
| `ferterm::command` | `Command`, `Mode` | The stable names of every user action |
| `ferterm::input` | `Keymap` | Key-sequence matching per mode |
| `ferterm::config` | Settings | The config file format and its defaults |
| `ferterm::app` | Event loop, panes, layout | Wiring; the only module that knows all the others. A pane runs a shell or plays a recording, and the rest of the app does not tell the two apart |

### Dependency rule

- `ferterm-core` depends on nothing of ours and does no I/O.
- `pty`, `render`, `clipboard`, `open`, `record`, `input`, `command` and `config` may use the core's types. They do not use each other, except that `input` and `config` use `command`.
- `app` is the only module that imports all of them.
- No trait is added for a boundary until a second implementation exists that must be chosen at runtime. ConPTY versus POSIX is chosen at compile time: one file per OS, same type name.

### Rules that keep it light

- Shell output is untrusted. Anything that lets output read the clipboard or inject keystrokes is off by default.
- Flooding is handled by backpressure: the channel is bounded, so a full channel blocks the reader, which blocks the shell.
- The main thread parses in time-sliced chunks and draws at most once per frame.
- `Terminal::advance` has no error path. Malformed sequences are ignored.
- Config is tolerant: unknown keys warn, every key has a default, command names stay stable.

## Budgets (starting proposals, to be measured)

- Startup: the first picture within about 80 ms of launch. The 50 ms first proposed is below what the process, `winit`'s event loop and showing a window take on the development machine (about 55 ms), and what is measured was accepted as it is.
- Idle: zero CPU and under about 30 MB with 10,000 lines of scrollback.
- Release binary under about 5 MB.
- Input latency tracked at p99 from key press to pixel.

## Key model

- **Insert** (default): every key goes to the shell, except the chords for panes and tabs below.
- **Normal**: entered with Ctrl+Shift+Space (rebindable; Esc is not used because programs in the shell need it), and left with `i` or `a`. `hjkl` moves through scrollback, `v` selects, `y` copies, `/` searches, and `g t` and `g T` go from tab to tab.
- **Visual**: normal mode with a selection.
- **Panes**, in every mode: `ctrl+shift+h`, `j`, `k` and `l`, or `ctrl+shift` with an arrow, split the focused pane with the new one on the left, below, above and on the right, and `alt+h`, `j`, `k` and `l`, or `alt` with an arrow, move the focus that way. In insert mode those `alt` keys therefore do not reach the shell, unless they are unbound. `ctrl+shift+w` closes the focused pane. A click in a pane gives it the focus: that is all the mouse does inside the terminal.
- **Tabs**, in every mode: `ctrl+t` opens one and `ctrl+w` closes the one that is shown, with every pane in it; closing the last one ends the program. In insert mode these two do not reach the shell either, where `ctrl+w` deletes a word in most programs that take a line of text: a user who wants that back unbinds the key.
- **Hints** (`f` to copy, `F` to open; `ctrl+shift+f` and `ctrl+shift+o` from insert mode): every address, path and hash the pane shows gets a short label, and typing a label picks it. Only `http` and `https` addresses are ever opened.
- **Command palette** (`:`, or `ctrl+shift+p` from any mode): every command with its description and keys, filtered by typing.
- **Recording** (`ctrl+shift+r`, or `R` in normal mode): starts recording the focused pane to a file, and stops it. `r` in normal mode lists the recordings and plays the chosen one in a new tab; `--play <file>` starts with one. The pane that plays has no shell: its insert-mode keys are the player's (Space, the arrows, `0` to `9`, `$`, `+` and `-`, `q`), and normal mode works in it as in any pane.
- The search prompt, hints, the palette, the list of recordings and the player's keys are not modes of the keymap: while one is up it takes the keys, and the mode beneath is untouched.

## Milestones

- [x] **M0 Scaffold.** Workspace, the two crates, the shared types every module builds against.
- [x] **M1 Building blocks**, built in parallel:
  - [x] Core: `Terminal` with grid, cursor, colours, erase, scrolling, scrollback, alternate screen, resize, key encoding. Tested by feeding bytes and checking the grid.
  - [x] PTY: spawn a shell under ConPTY, read, write, resize, notice exit.
  - [x] Render: draw cells into a pixel buffer with a glyph cache.
  - [x] Input: `Command`, `Mode`, and a keymap with multi-key sequences.
- [x] **M2 One usable pane.** `app` wires the blocks into a window running a shell.
- [x] **M3 Normal mode.** Scrollback movement, selection and copy, paste, search.
  - [x] Core: line numbers that stay valid while output arrives, the text of a span, search.
  - [x] PTY: writes that never block, so a large paste cannot deadlock.
  - [x] Clipboard: read and write text.
  - [x] Frame: an overlay for the mode's cursor, highlights and a prompt line.
  - [x] App: normal and visual mode with their cursor and motions, yank, paste, search.
- [x] **Title strip.** The window's own strip in place of the system title bar: title, window buttons, dragging and resizing, and padding around the text.
- [x] **M4 Performance pass.** Damage tracking end to end, measurements against the budgets.
  - [x] Font memory: a face costs its file, not a parsed copy of every glyph; the glyph cache is bounded.
  - [x] Start-up time. Measured from launch on the development machine: the first picture is on the screen after about 80 ms (it was about 105) and the prompt after about 110. About 55 ms of that is the process starting, `winit`'s event loop and window, and showing the window. Accepted as it is. Not tried, should it matter again: show the window before activating it, load `shell32` and `ole32` late, read the fonts once.
  - [x] Scrollback memory: history is kept as text and runs of cells that look alike, not as rows of cells. 10,000 lines of ordinary output cost about 0.6 MB (16.5 MB before), and a pane with a full scrollback idles at about 10 MB.
  - [x] Pixel memory: the picture is held once, in the window surface's own pixels, and a key press presents only what it changed.
- [x] **M5 Splits and tabs.** Layout tree with panes as leaves, tab list.
  - [x] Model: which panes exist, in which tab, and the cells each takes; split, close, focus by direction, tab switching. Knows nothing of shells or windows.
  - [x] Drawing: several panes in one frame with lines between them, and the tabs in the title strip.
  - [x] App: a shell per pane, the commands, focus, closing, and exit when the last pane goes.
- [x] **M6 Config.** TOML file for font, colours and key bindings.
  - [x] Config: a file to settings and warnings, where the file is on each platform, unbinding a key, and `docs/config.example.toml` as the reference.
  - [x] Render: a font by its family name or from a named file, and one loaded copy shared between renderers.
  - [x] App: apply the settings (colours, keys, font, shell, window size, scrollback), `--config`, and show the warnings in a notice over the bottom of the window until the next key press.
- [x] **M7 Hint mode and command palette.**
  - [x] Models: find and label the addresses, paths and hashes a pane shows and narrow them by typed keys; list the commands for what is typed, with their keys. Pure, no window.
  - [x] App: the commands and keys that open them, drawing the labels and the list, copying a picked hint, opening a picked address in the browser.
- [ ] **M8 Record and replay.** A session is a log of what the terminal was fed: output bytes and resizes, in the order they were applied, each with a time offset. The screen at any moment is rebuilt by replaying the log.
  - [x] Module: write a recording from a thread of its own with a 64 MiB cap, read one back whatever state the file is in, and play it into a terminal with pause, speed and seeking. Seeking replays from the start: about one second per 100 MiB, so no checkpoints.
  - Put off for now: the two items below that are open are not to be gone on with until it is asked for.
  - [ ] Core: the screen as output, so that a recording started in the middle of a session begins with what was on the screen, and a restored pane can be handed its history. Written and tested on the branch `m8-screen`, which is not merged: `Terminal::to_output(scrollback)` and `Terminal::unfinished()`. Open there before it can be: `advance` measured 10 to 13% slower on plain text, and the cause is not found (measure with the copy of the last bytes fed taken out, and with the width of a character looked up in `print` as before). The branch also mends how a character said to be three columns wide (U+17D8) is printed: it reports that `main` moves the cursor three columns for it and leaves a stale cell, which was not checked on `main` itself. Once merged, a recording begins with `to_output(0)` then `unfinished()`, at `screen_of` in `app/pane/tap.rs`.
  - [x] Record and play back: a command starts and stops recording to a file, shown in the title strip while it runs; a player pane replays a file with pause, speed and seeking. Until the core item above is in, a recording started in the middle of a session plays from a blank screen.
  - [ ] Restore after restart, opt-in: scrollback comes back with a fresh shell under it. Processes are not restored. To decide first: `to_output` gives back the alternate screen and the modes too, which a fresh shell should not find itself in.
  - Rules: off by default; keystrokes are never recorded; the log has a size cap; writing happens off the main thread; no cost while off. Seeking replays from the start, with in-memory checkpoints only if that proves slow. No snapshots of internal state on disk. Look at the asciinema format first.
- [ ] **M9 Linux and macOS.** POSIX PTY, font discovery, packaging. Put off for now: not to be started until it is asked for.
- [x] **M10 Panes by direction, clicks, and characters the font lacks.** Asked for after the first days of use.
  - [x] Panes: `ctrl+shift+h`, `j`, `k` and `l` split the focused pane with the new one on that side, and `alt+h`, `j`, `k` and `l` move the focus that way, in every mode. A click in a pane gives it the focus. Copying a hint from insert mode moves off `ctrl+shift+h`, to `ctrl+shift+f`.
  - [x] Glyphs: a character the font lacks is drawn from another installed font, which is looked for when the character is first shown, in place of the missing-glyph box. Programs such as Claude Code draw much of their screen with such characters. The lines and blocks that have to join from one cell to the next are drawn by code where the fonts do not make them join. Checked with a sample of Claude Code's characters and not with the program itself. Still a box: private-use characters (Powerline, Nerd Font icons) and scripts whose fonts are not on the list (Thai, Indic). The core drops what has no width of its own, so a combining mark, a variation selector and a joiner between emoji are lost before they are drawn.
- [x] **M11 Tabs on one chord, an icon, and an installer.**
  - [x] Keys: `ctrl+t` opens a tab and `ctrl+w` closes the one that is shown, in every mode. `ctrl+w` can then no longer start the pane commands of normal mode, which are all reached by chords of their own: `ctrl+shift+h`, `j`, `k` and `l` to split, `alt+h`, `j`, `k` and `l` for the focus, and `ctrl+shift+w` to close a pane.
  - [x] Icon: an icon of the program's own, in the executable and on its window and its button in the taskbar. It can be made again from what is in the repository: `crates/ferterm/resources/make.ps1` draws it and writes the `.ico` and the resources that are linked in, which also say the version, so the script is run again when the version changes (the build says so).
  - [x] Installer: an MSI for Windows that installs for the user who runs it, without administrator rights: the program, an entry in the Start menu, and an entry among the installed apps to remove it by. It leaves the config file and the recordings alone, also when it is removed. Built by `packaging/build-installer.ps1` with the WiX Toolset 5.0.2 as a .NET tool; `packaging/README.md` says the rest. Installed once on the development machine; replacing an installed copy and removing it have not been tried.

- [x] **M12 The features and the look of Tabby.** Asked for on 2026-12-10: what the Tabby terminal has, and to look like it, while staying light. Built by agents in parallel, each on a branch of its own, in three waves. Done on 2026-12-11: the release build is 1.97 MB, and an idle window with four tabs and five shells used no CPU over 20 seconds and had a working set of 20 MB.
  - How it stays light: SSH is the system's own OpenSSH client (`ssh.exe`, in Windows since 10) run in a pane from a profile, not an SSH library: no crypto, no async runtime, nothing added to the binary. Nothing new polls or runs a timer while idle: watching the config file and the global hotkey each block a thread of their own. Every addition is reachable from the keyboard and the palette; the mouse does what it does in Tabby on top of that.
  - Wave 1, in parallel:
    - [x] Core: the working directory a shell reports (OSC 7, OSC 9;9), progress (OSC 9;4), the bell, mouse reporting (modes 9, 1000, 1002, 1003 and SGR 1006), focus reporting (1004), the cursor's blinking, clearing the scrollback.
    - [x] Profiles: shells found on the machine (PowerShell, PowerShell 7, the command prompt, WSL distributions, Git Bash, MSYS2, Cygwin), profiles of the config file, SSH profiles run through `ssh.exe` with jump hosts, forwarded ports and agent forwarding, a list to open a tab with any of them, typing `user@host` in it to connect, duplicating a tab, `--profile` and `--cwd`, and what becomes of a pane whose program has ended (closed, kept, or started again with Enter).
    - [x] Colour schemes and settings: built-in schemes with Tabby's own as the default, a list that previews a scheme as it is selected and keeps the one chosen, the config file opened in an editor from a command, and the file applied again whenever it is saved.
    - [x] Strip and tabs: the strip drawn as Tabby draws its tab bar, tabs shown from the first one on, a close button on each, the profiles and settings buttons; renaming a tab, its colour, moving it, going to a tab by its number, closing the others or those to its right, a menu of a tab's commands on a right click, a middle click to close, dragging to reorder; activity on a tab that is not shown.
    - [x] Window: a global hotkey that shows and hides the window, docked to an edge of the screen if asked (Tabby's "quake" console), always on top, full screen, opacity, a new window, portable mode, "Open in FerTerm" in Explorer from the installer.
    - [x] Panes: zooming a pane to its whole tab and back, resizing by keys, focus to the next and the previous pane, input broadcast to every pane of the tab.
    - [x] Serial and Telnet: a COM port and a Telnet connection with the same interface as the PTY, not yet wired to panes.
  - Wave 2, on top of wave 1:
    - [x] Mouse in the terminal: the wheel, selecting by dragging and by double and triple clicks, copy on select, paste or copy on a right click, opening a link with ctrl+click, reporting the mouse to programs that ask, focus reporting, dragging the lines between panes.
    - [x] What a pane tells: the bell (off, seen or heard), notifying on activity and when a tab has gone quiet, the taskbar flashed when the window is not in front; the cursor's shape and blinking, which stops after a while without input so that an idle window wakes nothing; a warning before pasting several lines where the program does not take a bracketed paste, and trailing blanks trimmed from a paste.
    - [x] Commands: clearing the scrollback, selecting all, saving a pane's text to a file, copying its directory, and scrolling from insert mode with Tabby's and Windows Terminal's keys.
    - [x] Tabs remembered: the tabs, their splits, profiles, directories, names and colours, and the window's place, written as they change and opened again at the next start, with the shells of a tab started when it is first shown; and reopening a closed tab.
    - [x] Serial and Telnet profiles: in the config file and the list of profiles, typed as `telnet://host` or `COM3`, with the newline conversions, local echo and hex output of Tabby's serial profiles, and reconnecting.
  - Wave 3, what was still missing:
    - [x] Look: a profile's own colour scheme in its panes, the tab bar on any side of the window with a slim title bar where it is not at the top, and a tab called after its profile while its program has only reported its own path.
    - [x] Tabs and connections: pinning a tab, a tab exploded into one tab per pane and all tabs combined into one, switching the profile of a pane, typing into every tab at once, and login scripts that answer what a connection prints (not for passwords).
  - Left out, and why: plugins, and themes written in CSS (Tabby is a web page in Electron; FerTerm draws its own pixels); font ligatures (they need a text shaper, which is several times the rest of the renderer); Zmodem transfers and the SFTP panel (a file manager of their own; `sftp.exe` and `scp.exe` run in a pane meanwhile); an encrypted vault (OpenSSH keeps keys in its agent and files, and FerTerm keeps no secrets); syncing the config to a cloud; Clink; the web app.

- [x] **M13 Profiles saved from the program.** Asked for on 2026-12-11: to save profiles, SSH places among them, from FerTerm itself as Tabby does, and not only by writing the config file. A profile that is saved is a `[[profiles]]` table of the config file, written there as the colour scheme is: the rest of the file stays as it was, and a file that cannot be changed with certainty is left alone and the user told. The file stays the one place profiles are kept, and saving it by hand still works. FerTerm keeps no passwords: `ssh` asks for one itself, and keys and the OpenSSH agent are the way not to be asked.
  - [x] Writing profiles: a profile put into the file, in place of one of the same name or after the others, or taken out of it, with what reading it back would warn of told before it is written; and a group for each profile.
  - [x] Saving and editing: a form over the pane to make or change a profile, field by field, with the fields of its kind; a profile made of a connection that was typed, of the pane in front, or of a shell that was found; editing and deleting from the list of profiles; the profiles of a group listed together.

- [x] **M14 Tabs torn off into windows, and a settings page.** Asked for on 2026-12-11: to drag a tab out of the window into a window of its own, as browsers do, and settings that are shown and changed in FerTerm, colour schemes among them, rather than a TOML file opened in an editor.
  - [x] Windows: every window in one process, so that a tab can go from one to another with its shells still running. A tab dragged out of the strip and let go outside every window becomes a window of its own there; let go on the strip of another window, it joins that window's tabs. `new_window` opens a window in the same process. The tabs of every window are remembered. One process is also lighter than one for each window: the fonts and the settings are loaded once.
  - [x] Settings page: a tab that shows the settings, section by section, drawn by FerTerm in cells as a pane is, and changed there from the keyboard or with the mouse; each change written into the config file as the colour scheme is, and applied as the file is when it is saved. The colour schemes are shown with their colours, to choose one. What each setting does is said beside it, in the words of the example config file. The file stays the one place settings are kept, and can still be opened in an editor from the page.

## Working agreements

- Commit incrementally, one coherent step per commit.
- Commit messages are short: a one-line subject.
- No co-author or tool-attribution lines in commits.
- Tests accompany the code they cover. `cargo test --workspace` passes before a milestone is ticked.
- Each parallel task owns a set of paths and stays inside it.
