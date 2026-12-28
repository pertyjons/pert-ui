//! Where issue lines go.

use std::io::Write;

/// Runs `write` with the sink issue lines go to: standard error.
///
/// Direct writes, not `eprint!`, so a failing standard error is recorded in
/// [`ValidationReport::logging_error`](crate::ValidationReport::logging_error) and retried instead of panicking.
#[cfg(not(test))]
pub(super) fn with_log<R>(write: impl FnOnce(&mut dyn Write) -> R) -> R {
    write(&mut std::io::stderr().lock())
}

#[cfg(test)]
thread_local! {
    /// This crate's unit tests collect issue lines here instead: libtest
    /// captures only the `print!` family, so direct standard-error writes from
    /// tests that build invalid layouts on purpose would interleave with its
    /// output. Per thread, so each test sees only its own lines.
    static TEST_LOG: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs `write` with this thread's test log in place of standard error.
#[cfg(test)]
pub(super) fn with_log<R>(write: impl FnOnce(&mut dyn Write) -> R) -> R {
    TEST_LOG.with_borrow_mut(|log| write(log))
}

/// Takes the issue lines this thread's validators wrote so far.
#[cfg(test)]
pub(crate) fn take_test_log() -> String {
    TEST_LOG.with_borrow_mut(|log| String::from_utf8_lossy_owned(std::mem::take(log)))
}
