//! Theme files that change while the window runs.
use super::*;
use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use std::sync::atomic::{AtomicBool, Ordering};

/// Marks the custom themes folder changed and wakes the window, whose poll then reads the
/// theme in use again. Without the folder at launch nothing is watched, and the poll reads the
/// file once a second instead.
#[derive(Default)]
pub struct ThemeWatch {
    changed: Arc<AtomicBool>,
    // Dropping it ends the watch.
    watcher: Option<RecommendedWatcher>,
}

impl ThemeWatch {
    pub fn new(dir: &Path, wake: impl Fn() + Send + 'static) -> Self {
        let changed = Arc::new(AtomicBool::new(false));
        let mark = changed.clone();
        // Reading a theme opens it, so open events would start the next read. A write still
        // reports its changes, and closing the file after it.
        let config =
            Config::default().with_event_kinds(EventKindMask::CORE | EventKindMask::ACCESS_CLOSE);
        let watcher = RecommendedWatcher::new(
            move |_| {
                if !mark.swap(true, Ordering::AcqRel) {
                    wake();
                }
            },
            config,
        )
        .and_then(|mut watcher| {
            watcher.watch(dir, RecursiveMode::NonRecursive)?;
            Ok(watcher)
        })
        .inspect_err(|error| {
            if dir.is_dir() {
                eprintln!(
                    "Could not watch {} ({error}); reading the theme in use once a second.",
                    dir.display()
                );
            }
        })
        .ok();
        Self { changed, watcher }
    }

    /// Whether the folder changed since the last call. Taken before the files are read, so a
    /// write during the read marks it again.
    pub fn take(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }

    /// Whether a change in the folder is reported.
    pub fn active(&self) -> bool {
        self.watcher.is_some()
    }

    #[cfg(test)]
    pub fn mark(&self) {
        self.changed.store(true, Ordering::Release);
    }
}
