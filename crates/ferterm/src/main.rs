//! FerTerm: a keyboard-driven terminal emulator.
//!
//! `app` is the only module that knows all the others; see docs/PLAN.md for the
//! dependency rule.

// Until `app` wires the modules together, most of them are reached only from tests.
#![allow(dead_code)]

mod app;
mod command;
mod config;
mod input;
mod pty;
mod render;

fn main() {
    app::run();
}
