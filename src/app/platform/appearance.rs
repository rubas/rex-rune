//! Whether the desktop states a light or dark preference at all. Rune answers dark where a
//! Linux desktop says neither (no portal `color-scheme`, GSettings, GTK or KDE preference),
//! which is what a bare desktop, a container or a fresh minimal install looks like. Rex reads
//! the desktop's own answer here so that, following the system, it can draw such a desktop
//! light, as its other windows are, while a desktop that asks for dark still gets dark.
//!
//! Only Linux and the BSDs ask; macOS always states an appearance, so there this
//! stays [`Desktop::Unread`] and the system's answer is used as it is.

/// What the desktop said about its appearance.
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Desktop {
    /// No answer yet, or a platform that is not asked.
    #[default]
    Unread,
    Dark,
    Light,
    /// The desktop answered with no preference.
    Neither,
}

/// The desktop's answer as Rune gives it: dark, light or neither.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn desktop_from(dark: Option<bool>) -> Desktop {
    match dark {
        Some(true) => Desktop::Dark,
        Some(false) => Desktop::Light,
        None => Desktop::Neither,
    }
}

#[cfg(not(target_os = "macos"))]
mod watch {
    use super::Desktop;
    use std::sync::atomic::{AtomicU8, Ordering};

    static DESKTOP: AtomicU8 = AtomicU8::new(0);

    fn encode(desktop: Desktop) -> u8 {
        match desktop {
            Desktop::Unread => 0,
            Desktop::Dark => 1,
            Desktop::Light => 2,
            Desktop::Neither => 3,
        }
    }

    pub fn follow(wake: impl Fn() + Send + 'static) {
        rune::last_appearance(None, move |appearance| {
            DESKTOP.store(
                encode(super::desktop_from(appearance.dark)),
                Ordering::Relaxed,
            );
            wake();
        });
    }

    pub fn current() -> Desktop {
        if cfg!(test) {
            return Desktop::Unread;
        }
        match DESKTOP.load(Ordering::Relaxed) {
            1 => Desktop::Dark,
            2 => Desktop::Light,
            3 => Desktop::Neither,
            _ => Desktop::Unread,
        }
    }
}

#[cfg(target_os = "macos")]
mod watch {
    use super::Desktop;

    pub fn follow(wake: impl Fn() + Send + 'static) {
        let _ = wake;
    }

    pub fn current() -> Desktop {
        Desktop::Unread
    }
}

/// Hears the desktop's answers from now on, calling `wake` after each so the window can
/// read [`current`]. Call it before anything starts Rune's portal worker (a desktop setting
/// watch, the first window), so the first answer is not missed.
pub fn follow(wake: impl Fn() + Send + 'static) {
    watch::follow(wake)
}

/// The desktop's latest answer. Tests never read the desktop: there this is
/// [`Desktop::Unread`] until the test itself answers for it with [`answer`], and most set
/// the window's own copy instead.
pub fn current() -> Desktop {
    #[cfg(test)]
    if ANSWER.get() != Desktop::Unread {
        return ANSWER.get();
    }
    watch::current()
}

#[cfg(test)]
thread_local! {
    static ANSWER: std::cell::Cell<Desktop> = const { std::cell::Cell::new(Desktop::Unread) };
}

/// For a test: the desktop answers, as its windows on this thread hear on their next frame,
/// for as long as what is returned is held. Dropping it leaves the desktop unread again, so
/// one test's answer never reaches the next test run on the same thread.
#[cfg(test)]
pub fn answer(desktop: Desktop) -> Answer {
    ANSWER.set(desktop);
    Answer(())
}

/// A test's answer for the desktop (see [`answer`]).
#[cfg(test)]
#[must_use = "the desktop is unread again once this is dropped"]
pub struct Answer(());

#[cfg(test)]
impl Drop for Answer {
    fn drop(&mut self) {
        ANSWER.set(Desktop::Unread);
    }
}

/// Whether [`current`] will ever be anything but [`Desktop::Unread`]: only on Linux, where
/// Rune asks the portal and gives [`follow`] its first answer, or what it fell back to, once
/// the portal has had its say. Rune's first frame waits a tenth of a second for that and
/// then draws dark, so until the answer is in, dark is a guess there. Never in tests, which
/// say when a window is to wait.
pub fn answers() -> bool {
    cfg!(target_os = "linux") && !cfg!(test)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktops_answer_maps_to_dark_light_or_neither() {
        assert_eq!(desktop_from(Some(true)), Desktop::Dark);
        assert_eq!(desktop_from(Some(false)), Desktop::Light);
        assert_eq!(desktop_from(None), Desktop::Neither);
        assert_eq!(Desktop::default(), Desktop::Unread);
        assert_eq!(current(), Desktop::Unread, "tests never read the desktop");
        assert!(!answers(), "and no test window waits for it unasked");
        let light = answer(Desktop::Light);
        assert_eq!(current(), Desktop::Light, "until a test answers for it");
        drop(light);
        assert_eq!(
            current(),
            Desktop::Unread,
            "and only for as long as it does"
        );
    }
}
