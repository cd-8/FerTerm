//! What stands in for the system in tests: a count in memory of the sounds
//! that were made, one to each thread, so that tests running side by side
//! do not hear each other's. Nothing is played.

use std::cell::Cell;

thread_local! {
    static SOUNDED: Cell<usize> = const { Cell::new(0) };
}

/// Notes a sound made by this thread.
pub fn sound() {
    SOUNDED.set(SOUNDED.get() + 1);
}

/// How many sounds this thread has made since it last asked.
pub fn sounded() -> usize {
    SOUNDED.replace(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn each_sound_is_counted_once_and_by_the_thread_that_made_it() {
        assert_eq!(sounded(), 0);
        sound();
        sound();
        let theirs = thread::spawn(|| {
            sound();
            sounded()
        })
        .join()
        .unwrap();
        assert_eq!(theirs, 1);
        assert_eq!(sounded(), 2);
        assert_eq!(sounded(), 0);
    }
}
