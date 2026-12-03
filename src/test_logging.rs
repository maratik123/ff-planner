//! Shared test logger: captures `log` records into a buffer so tests can
//! assert on warnings without each installing their own (conflicting) logger.

use log::{Level, Metadata, Record};
use std::sync::{LazyLock, Mutex};

struct CaptureLogger;

static CAPTURE_LOGGER: CaptureLogger = CaptureLogger;
static MESSAGES: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

impl log::Log for CaptureLogger {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &Record<'_>) {
        if record.level() <= Level::Warn {
            MESSAGES
                .lock()
                .expect("messages lock")
                .push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// Installs the shared capture logger (idempotent) and returns the message buffer.
pub(crate) fn capture() -> &'static Mutex<Vec<String>> {
    // Ignore the error if another test already installed the logger.
    let _ignored: Result<(), _> = log::set_logger(&CAPTURE_LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
    &MESSAGES
}

/// Clears the captured message buffer. Call at the start (or end) of any
/// test that asserts on `capture()` output.
pub(crate) fn reset() {
    MESSAGES.lock().expect("messages lock").clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_clears_buffer() {
        let messages = capture();
        log::warn!("test message");
        assert!(!messages.lock().expect("messages lock").is_empty());
        reset();
        assert!(messages.lock().expect("messages lock").is_empty());
    }
}
