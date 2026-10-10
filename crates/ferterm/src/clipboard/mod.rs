//! Text in and out of the system clipboard.

#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
compile_error!(
    "ferterm::clipboard is only implemented for Windows so far; this platform has no clipboard backend yet"
);
