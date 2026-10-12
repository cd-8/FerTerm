//! Puts into `ferterm.exe` what makes it a program of its own to Windows:
//! its icon, and what it says of itself, its name and its version, which
//! Explorer, the Start menu and Task Manager show for it.
//!
//! Both are resources of the executable, and they are in
//! `resources/ferterm.res` as the linker takes them. All that is done here
//! is to have cargo pass that file to the linker. `resources/make.ps1`
//! writes it, and it is kept in the repository, so building needs no
//! resource compiler and nothing but what building a Rust program for
//! Windows needs anyway.
//!
//! The file repeats the version of the package, which is one place too
//! many for it. Making the file here, from the version, would do away with
//! that, and would have this script write a file. A machine can forbid
//! that to a program it has only just seen built, and the one this is
//! developed on does. So the file is checked instead: the build stops when
//! it is not for the version that is being built, and says what to run.
//!
//! This is for Windows and its own linker, which is the one that takes
//! such a file. Built for anything else, the program has no resources, and
//! is no worse for it than that its window has the icon the system gives
//! one that has none.

use std::path::Path;
use std::{env, fs};

/// What writes the resources, from the top of the repository.
const MAKE: &str =
    r"powershell -NoProfile -ExecutionPolicy Bypass -File crates\ferterm\resources\make.ps1";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=resources/ferterm.res");

    // What the program is built for, which need not be what this runs on.
    let target = |what: &str| env::var(format!("CARGO_CFG_TARGET_{what}")).unwrap_or_default();
    if target("OS") != "windows" || target("ENV") != "msvc" {
        return;
    }

    let package = env::var("CARGO_MANIFEST_DIR").expect("cargo says where the package is");
    let version = env::var("CARGO_PKG_VERSION").expect("cargo says which version it builds");
    let resources = Path::new(&package).join("resources").join("ferterm.res");
    let made_for = match fs::read(&resources) {
        Ok(bytes) => version_in(&bytes),
        Err(error) => {
            println!("cargo::error=cannot read {}: {error}", resources.display());
            return;
        }
    };
    if made_for.as_deref() == Some(version.as_str()) {
        // For the program and for its tests, which are a program too.
        println!("cargo::rustc-link-arg-bins={}", resources.display());
    } else {
        let found = made_for.map_or("no version".to_owned(), |it| format!("version {it}"));
        println!(
            "cargo::error=resources/ferterm.res was made for {found}, and this is version \
             {version}: make it again with `{MAKE}`"
        );
    }
}

/// The version that `resources` say the program has: the text they give
/// under the name `ProductVersion`, or `None` if they have no such name.
///
/// All the text in them is UTF-16 that ends with a NUL and starts where a
/// character can, an even number of bytes in, with NULs between a name and
/// its text to bring the text to a multiple of four bytes.
fn version_in(resources: &[u8]) -> Option<String> {
    let units: Vec<u16> = resources
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let name: Vec<u16> = "ProductVersion\0".encode_utf16().collect();
    let found = units.windows(name.len()).position(|here| here == name)?;
    let text: Vec<u16> = units[found + name.len()..]
        .iter()
        .copied()
        .skip_while(|&unit| unit == 0)
        .take_while(|&unit| unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&text))
}
