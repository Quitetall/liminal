//! The file the running thread is working on, so that a crash can say
//! which file it was: `lim`'s panic hook, which runs on the thread that
//! panicked, reads it with [`current`].

use std::cell::RefCell;

thread_local! {
    static FILE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Marks the running thread as working on a file until it is dropped,
/// when the file it was working on before is marked again.
#[derive(Debug)]
#[must_use = "the file is marked only while the guard lives"]
pub struct Reading {
    previous: Option<String>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        let previous = self.previous.take();
        FILE.with(|file| *file.borrow_mut() = previous);
    }
}

/// Marks the running thread as working on `name`, a path or a name of a
/// workspace, until the guard is dropped.
pub fn reading(name: &str) -> Reading {
    let previous = FILE.with(|file| file.borrow_mut().replace(name.to_owned()));
    Reading { previous }
}

/// The file the running thread is working on, if one is marked.
#[must_use]
pub fn current() -> Option<String> {
    FILE.with(|file| file.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_lasts_as_long_as_its_guard() {
        assert_eq!(current(), None);
        {
            let _outer = reading("a.md");
            assert_eq!(current().as_deref(), Some("a.md"));
            {
                let _inner = reading("b.md");
                assert_eq!(current().as_deref(), Some("b.md"));
            }
            assert_eq!(current().as_deref(), Some("a.md"));
            let other = std::thread::spawn(current).join().unwrap();
            assert_eq!(other, None, "each thread has its own");
        }
        assert_eq!(current(), None);
    }
}
