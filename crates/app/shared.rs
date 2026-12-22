//! What every thread needs to know: the settings and the displays.

use std::sync::{Arc, PoisonError, RwLock};

use window_core::{Displays, Language, Settings};

/// The settings and displays at one moment. Threads keep the snapshot they
/// started a task with, so a change never reaches them halfway. Only a drag
/// can last long enough to need new displays before it ends.
#[derive(Debug)]
pub(crate) struct Snapshot {
    pub(crate) settings: Settings,
    pub(crate) displays: Displays,
    pub(crate) language: Language,
}

/// The newest snapshot.
#[derive(Clone)]
pub(crate) struct Shared(Arc<RwLock<Arc<Snapshot>>>);

impl Shared {
    pub(crate) fn new(snapshot: Snapshot) -> Self {
        Self(Arc::new(RwLock::new(Arc::new(snapshot))))
    }

    pub(crate) fn get(&self) -> Arc<Snapshot> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn set(&self, snapshot: Snapshot) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(snapshot);
    }
}
