//! What differs between operating systems, for the library: where files live, how another
//! process is identified, where a local Rex server listens, and the few system calls that
//! have no portable form.
//!
//! A `cfg` for an operating system belongs in here, not at a call site. Each function has
//! one meaning on every platform; where a platform cannot do something, the function says
//! so in its result instead of compiling to something that fails quietly. Nothing here
//! depends on the UI, so the probes build without it. The app's own platform code (the
//! primary selection, window chrome) is in `src/app/platform`.
/// Whether releases are published for this platform: packages, an installer and signed
/// updates. Elsewhere the client is always a source build. (`update::installer` itself is
/// compiled only where this is true; a module cannot be chosen by a constant.)
pub const HAS_RELEASES: bool = cfg!(target_os = "linux");

/// The terminal font size a fresh settings file starts from, in whole points (the
/// Settings stepper only steps whole points), drawn at about 15 logical pixels on
/// every platform: 11 pt off macOS (a point is 4/3 px at the 96 dpi reference, so
/// 14.67 px), 15 pt on macOS (a point already is a logical pixel).
pub const DEFAULT_FONT_SIZE: f32 = if cfg!(target_os = "macos") { 15. } else { 11. };

/// A point of terminal font size is not one logical pixel here, so a settings file saved
/// before sizes were points, which held pixels, is converted once when it is read.
pub const PIXELS_ARE_NOT_POINTS: bool = !cfg!(target_os = "macos");

/// The Control-key preset used when the app has not opted into Command shortcuts.
pub const CONTROL_KEYMAP: crate::keymap::DefaultPlatform = if cfg!(target_os = "linux") {
    crate::keymap::DefaultPlatform::Linux
} else {
    crate::keymap::DefaultPlatform::Control
};

/// Capture the umask, which downloads take their permissions from, before starting threads.
pub fn init() {
    process::umask();
}

pub mod dirs;
pub mod fs;
pub(crate) mod group;
pub(crate) mod listener;
pub mod local;
pub mod net;
pub(crate) mod notifications;
pub mod process;
pub mod pty;
pub mod tools;

/// Tests: `prefix` followed by a lone `0xff` byte, which an argument can hold and which is
/// not Unicode.
#[cfg(test)]
pub(crate) fn not_unicode(prefix: &str) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt as _;
    let mut bytes = prefix.as_bytes().to_vec();
    bytes.push(0xff);
    std::ffi::OsString::from_vec(bytes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_font_size_is_a_whole_number_of_points() {
        #[cfg(target_os = "macos")]
        assert_eq!(super::DEFAULT_FONT_SIZE, 15.);
        #[cfg(not(target_os = "macos"))]
        assert_eq!(super::DEFAULT_FONT_SIZE, 11.);
    }
}
