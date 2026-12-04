use std::sync::atomic::{AtomicUsize, Ordering};

/// Identity + mutation counter for a Layout instance. Not persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LayoutVersion {
    pub(crate) instance: usize,
    pub(crate) version: usize,
}

impl Default for LayoutVersion {
    fn default() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        Self {
            instance: COUNTER.fetch_add(1, Ordering::Relaxed),
            version: 0,
        }
    }
}

impl LayoutVersion {
    pub(crate) fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
    }
}
