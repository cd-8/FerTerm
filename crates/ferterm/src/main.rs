//! FerTerm: a keyboard-driven terminal emulator.
//!
//! `app` is the only module that knows all the others; see docs/PLAN.md for the
//! dependency rule.

// A release build on Windows is a window and nothing else: without this, a
// console would open next to it whenever it is not started from one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// A few things the modules offer have no caller outside their tests yet:
// questions that only tests ask of the models, and the keymap's account of
// a key sequence in progress, which is waiting for something that shows it
// to the user.
#![allow(dead_code)]

mod app;
mod clipboard;
mod command;
mod config;
mod hotkey;
mod input;
mod open;
mod profiles;
mod pty;
mod record;
mod render;
// The app wires this next.
#[allow(dead_code)]
mod serial;
// The app wires this next.
#[allow(dead_code, unused_imports)]
mod state;
// The app wires this next.
#[allow(dead_code)]
mod telnet;
mod watch;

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
