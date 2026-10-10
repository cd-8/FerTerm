//! User settings and their defaults.

mod document;
mod layout;
mod path;
mod read;
mod settings;
mod warning;

// Nothing outside this module names any of it until the app reads a config
// file.
#[allow(unused_imports)]
pub use path::default_path;
#[allow(unused_imports)]
pub use settings::{Binding, Colors, Font, Rgb, Settings, Shell};
#[allow(unused_imports)]
pub use warning::Warning;
