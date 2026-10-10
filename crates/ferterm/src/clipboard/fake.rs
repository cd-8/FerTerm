//! A clipboard for tests: in memory, and one to each thread, so that tests
//! running side by side do not see each other's text.
//!
//! It holds the text exactly as it was set. Line breaks are not converted and
//! NULs are kept, unlike on a real clipboard.

use std::cell::RefCell;
use std::io;

thread_local! {
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Makes `text` what this thread's clipboard holds. Never fails.
pub fn set_text(text: &str) -> io::Result<()> {
    TEXT.with_borrow_mut(|held| text.clone_into(held));
    Ok(())
}

/// The text this thread last set; empty if it set none. Never fails.
pub fn get_text() -> io::Result<String> {
    Ok(TEXT.with_borrow(String::clone))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn the_text_set_is_the_text_got() {
        assert_eq!(get_text().unwrap(), "");
        set_text("two\nlines").unwrap();
        assert_eq!(get_text().unwrap(), "two\nlines");
        set_text("").unwrap();
        assert_eq!(get_text().unwrap(), "");
    }

    #[test]
    fn each_thread_has_a_clipboard_of_its_own() {
        set_text("mine").unwrap();
        let theirs = thread::spawn(|| get_text().unwrap()).join().unwrap();
        assert_eq!(theirs, "");
        assert_eq!(get_text().unwrap(), "mine");
    }
}
