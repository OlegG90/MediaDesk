//! Writes to the user's files that must not be cut off: the process ends only
//! after them, whoever closes the app.

use std::sync::atomic::{AtomicUsize, Ordering};

static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// A write that runs while this lives. Keep it in the thread that writes: a
/// command may stop waiting for that thread before it is done.
pub struct Write(());

impl Write {
    pub fn start() -> Self {
        RUNNING.fetch_add(1, Ordering::SeqCst);
        Write(())
    }
}

impl Drop for Write {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn is_writing() -> bool {
    RUNNING.load(Ordering::SeqCst) > 0
}

#[cfg(test)]
mod tests {
    use super::{is_writing, Write};

    #[test]
    fn a_write_counts_until_it_ends() {
        let (one, two) = (Write::start(), Write::start());
        drop(one);
        assert!(is_writing());
        drop(two);
        assert!(!is_writing());
    }
}
