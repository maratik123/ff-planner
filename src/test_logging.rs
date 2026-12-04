//! Shared test logger: captures `log` records into a buffer so tests can
//! assert on warnings without each installing their own (conflicting) logger.

use log::{Metadata, Record};
use std::sync::{LazyLock, Mutex, MutexGuard};

struct CaptureLogger;

static MESSAGES: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Serializes every capture → reset → log → assert cycle so one test cannot
/// clear the buffer while another is asserting on it.
static CAPTURE_LOCK: Mutex<()> = Mutex::new(());

impl log::Log for CaptureLogger {
    // Filtering is done solely via `set_max_level` in `capture()`; enabled
    // returns true so the level gate is the single mechanism.
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &Record<'_>) {
        MESSAGES
            .lock()
            .expect("messages lock")
            .push(record.args().to_string());
    }

    fn flush(&self) {}
}

/// Holds the capture lock for the whole test; drop it at the end.
pub(crate) struct CaptureGuard {
    _lock: MutexGuard<'static, ()>,
}

/// Clears the captured message buffer.
pub(crate) fn reset(_guard: &CaptureGuard) {
    MESSAGES.lock().expect("messages lock").clear();
}

/// Reads the captured message buffer.
pub(crate) fn messages(_guard: &CaptureGuard) -> MutexGuard<'static, Vec<String>> {
    MESSAGES.lock().expect("messages lock")
}

/// Installs the shared capture logger (idempotent) and returns a guard that
/// serializes the whole capture → reset → log → assert cycle.
pub(crate) fn capture() -> CaptureGuard {
    static CAPTURE_LOGGER: CaptureLogger = CaptureLogger;

    let lock = CAPTURE_LOCK.lock().expect("capture lock");
    // Ignore the error if another test already installed the logger.
    let _ignored: Result<(), _> = log::set_logger(&CAPTURE_LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
    CaptureGuard { _lock: lock }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_warn_but_not_info() {
        let guard = capture();
        reset(&guard);
        log::info!("info message");
        log::warn!("warn message");
        let captured = messages(&guard);
        assert!(captured.iter().any(|m| m.contains("warn message")));
        assert!(!captured.iter().any(|m| m.contains("info message")));
        drop(captured);
        reset(&guard);
    }

    #[test]
    fn reset_clears_buffer() {
        let guard = capture();
        log::warn!("test message");
        assert!(!messages(&guard).is_empty());
        reset(&guard);
        assert!(messages(&guard).is_empty());
    }

    #[test]
    fn capture_tests_are_serialized() {
        let guard = capture();
        let handle = std::thread::spawn(|| CAPTURE_LOCK.try_lock().is_ok());
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!handle.join().expect("thread"));
        drop(guard);
        assert!(CAPTURE_LOCK.try_lock().is_ok());
    }
}
