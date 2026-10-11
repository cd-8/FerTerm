//! What stands in for the system in tests: a list in memory of what was
//! handed over, one to each thread, so that tests running side by side do
//! not see each other's addresses. Nothing is opened.

use std::cell::{Cell, RefCell};
use std::io;

thread_local! {
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static FAILING: Cell<bool> = const { Cell::new(false) };
}

/// Notes `address` as opened by this thread, unless [`fail_next`] said
/// that this one is to fail.
pub fn launch(address: &str) -> io::Result<()> {
    if FAILING.replace(false) {
        return Err(io::Error::other("the system has nothing to open it with"));
    }
    OPENED.with_borrow_mut(|opened| opened.push(address.to_owned()));
    Ok(())
}

/// The addresses this thread has had opened since it last asked, the first
/// one first.
pub fn opened() -> Vec<String> {
    OPENED.take()
}

/// Makes the next address this thread hands over fail, as it does when the
/// system has no program for it.
pub fn fail_next() {
    FAILING.set(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn what_is_handed_over_is_listed_once_in_the_order_it_came() {
        assert_eq!(opened(), [] as [&str; 0]);
        launch("one").unwrap();
        launch("two").unwrap();
        assert_eq!(opened(), ["one", "two"]);
        assert_eq!(opened(), [] as [&str; 0]);
    }

    #[test]
    fn each_thread_has_a_list_of_its_own() {
        launch("mine").unwrap();
        fail_next();
        let theirs = thread::spawn(|| {
            launch("theirs").unwrap();
            opened()
        });
        assert_eq!(theirs.join().unwrap(), ["theirs"]);
        assert!(launch("failing").is_err());
        assert_eq!(opened(), ["mine"]);
    }
}
