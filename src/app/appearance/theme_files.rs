//! Theme files that change while the window runs.
use super::*;
use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use std::sync::atomic::{AtomicBool, Ordering};

/// Marks the custom themes folder changed and wakes the window, whose poll then reads the
/// chosen themes again. Without the folder at launch, nothing is watched.
#[derive(Default)]
pub struct ThemeWatch {
    changed: Arc<AtomicBool>,
    // Dropping it ends the watch.
    _watcher: Option<RecommendedWatcher>,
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
                    "Could not watch {} ({error}); theme files apply on the next launch.",
                    dir.display()
                );
            }
        })
        .ok();
        Self {
            changed,
            _watcher: watcher,
        }
    }

    /// Whether the folder changed since the last call. Taken before the files are read, so a
    /// write during the read marks it again.
    pub fn take(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }

    #[cfg(test)]
    pub fn mark(&self) {
        self.changed.store(true, Ordering::Release);
    }
}

impl Workspace {
    /// Called from the poll hook: once the custom themes folder changed, read the chosen
    /// themes again and apply the active one, chrome and terminal declaration together.
    pub fn theme_files_changed(&mut self, tx: &mut Tx) -> bool {
        if !self.chrome.watch.take() {
            return false;
        }
        self.chrome.library.reread(
            &themes_dir_for(&self.settings_path),
            &self.theme_dirs,
            &chosen(&self.settings),
        );
        self.sync_chrome(tx)
    }
}
