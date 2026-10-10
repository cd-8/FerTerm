//! FerTerm: a keyboard-driven terminal emulator.
//!
//! `app` is the only module that knows all the others; see docs/PLAN.md for the
//! dependency rule.

// A release build on Windows is a window and nothing else: without this, a
// console would open next to it whenever it is not started from one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// A few things the modules offer have no caller outside their tests yet. The
// keymap's account of a key sequence in progress and of the parts of a press
// is waiting for something that shows bindings to the user (M7), and loading
// a font from a named file is waiting for the config file (M6).
#![allow(dead_code)]

mod app;
mod clipboard;
mod command;
mod config;
mod input;
mod pty;
mod render;

use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    match app::run(env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            report(&message);
            ExitCode::FAILURE
        }
    }
}

/// Tells the user why the program is not running.
fn report(message: &str) {
    eprintln!("ferterm: {message}");
    // A release build on Windows has no console, so the line above usually
    // goes nowhere.
    #[cfg(all(windows, not(debug_assertions)))]
    message_box(message);
}

/// Shows `message` in a dialog and waits for it to be dismissed.
#[cfg(all(windows, not(debug_assertions)))]
fn message_box(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (text, caption) = (wide(message), wide("FerTerm"));
    // SAFETY: both strings end in a NUL and live until the call returns. A
    // null owner means the dialog belongs to no window.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
