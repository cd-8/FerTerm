# FerTerm

A terminal emulator for Windows, written in Rust. It runs shells through ConPTY and draws its own window on the CPU. The layout and most features follow the Tabby terminal. The release build is a single executable of about 2.3 MB and uses no CPU while idle.

![A window with three tabs and three split panes](docs/images/main.png)

## Features

- Tabs and split panes. Panes can be zoomed, resized from the keyboard, and typed into all at once.
- Tabs can be reordered, pinned, renamed, coloured, and dragged out of the window into a new one. The tabs, splits and directories of every window are restored at the next start.
- Profiles for detected shells (PowerShell, PowerShell 7, Command Prompt, WSL, Git Bash, MSYS2, Cygwin), SSH, serial ports and Telnet. SSH runs through the system `ssh.exe`, with jump hosts, port forwarding and agent forwarding. Profiles are created and edited from a form and saved to the config file. No passwords are stored.
- Vim-like modes: insert mode sends keys to the shell, normal and visual mode move through the scrollback, select, copy and search.
- Command palette listing every command with its keys.
- Hints: label every URL, path and hash on screen to copy or open it.
- Settings page that edits the config file in place, with built-in colour schemes previewed as you select them.
- Recording of a pane to an asciicast v2 file, and playback with pause, speed and seeking.
- Mouse: selection, copy on select, right click to paste, Ctrl+click on links, and mouse reporting for programs that ask for it.
- Bell, notifications when a tab shows activity or goes quiet, and a warning before pasting several lines.
- Global hotkey with an optional console docked to a screen edge, always on top, full screen and opacity.
- Portable mode: a `data` folder next to `ferterm.exe` holds the config and the saved session.

## Screenshots

The Solar colour scheme, which paints a low sun and film grain behind the text (`backdrop = false` under `[colors]` turns that off):

![Three split panes in the Solar colour scheme, over a teal sky with an amber sun in the bottom-right corner](docs/images/solar.jpg)

The settings page, with the built-in colour schemes:

![Settings page showing the list of colour schemes](docs/images/settings.png)

The profile list, with saved connections and detected shells:

![Profile list with SSH and Telnet profiles and installed shells](docs/images/profiles.png)

The command palette:

![Command palette filtered to the split commands](docs/images/palette.png)

## Default keys

| Keys | Action |
|---|---|
| Ctrl+T, Ctrl+W | New tab, close tab |
| Ctrl+Shift+T | New tab with a chosen profile |
| Ctrl+Tab, Alt+1 to Alt+9 | Switch tabs |
| Ctrl+Shift+Arrow or Ctrl+Shift+H/J/K/L | Split the pane |
| Alt+Arrow or Alt+H/J/K/L | Move to the pane on that side |
| Ctrl+Shift+W | Close the pane |
| Ctrl+Shift+Enter | Zoom the pane |
| Ctrl+Shift+C, Ctrl+Shift+V | Copy, paste |
| Ctrl+Shift+F, Ctrl+Shift+O | Hints to copy, hints to open |
| Ctrl+Shift+Space | Normal mode (`i` returns to insert mode) |
| Ctrl+Shift+P | Command palette |
| Ctrl+, | Settings |

Every key can be rebound or unbound in the config file.

## Building

Requires Windows 10 (1809) or later and a Rust toolchain that supports edition 2024.

    cargo build --release

The program is `target\release\ferterm.exe`. To build an MSI installer, see `packaging/README.md`.

## Configuration

The config file is `%APPDATA%\ferterm\config.toml`. `docs/config.example.toml` lists every setting with its default and what it does. Most changes apply while FerTerm runs.

Command line options:

    --config <file>     use another config file
    --profile <name>    start with a profile
    --cwd <dir>         start in a directory
    -e <program> ...    run a program instead of the shell
    --play <file>       play a recording
    --no-restore        do not restore the last session
