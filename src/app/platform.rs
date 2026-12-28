//! What differs between operating systems, for the app: desktop services that exist on
//! one platform and not another. The library's platform code (folders, processes, the
//! local endpoint) is `rex_rune::platform`.
//!
//! A `cfg` for an operating system belongs in here, not at a call site. A service that a
//! platform does not have says so through its interface, so the app can leave the feature
//! out instead of offering something that does nothing.
pub mod appearance;
pub mod chrome;
pub mod fonts;
pub mod keys;
pub mod notify;
pub mod open;
pub mod selection;
pub mod session_link;
pub mod voice;

#[cfg(target_os = "linux")]
mod launcher;
#[cfg(target_os = "linux")]
pub use launcher::{sync_launcher, update_launcher};
#[cfg(not(target_os = "linux"))]
pub fn update_launcher(_: &super::workspace::Workspace) -> anyhow::Result<()> {
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub fn sync_launcher(_: &super::workspace::Workspace) -> anyhow::Result<()> {
    Ok(())
}

/// Whether `path` is a sound player that can be run.
pub fn sound_player_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Replace this process after an update. Returns only when that failed.
pub fn restart(binary: std::path::PathBuf, args: &[std::ffi::OsString]) -> anyhow::Error {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(binary).args(args).exec().into()
}

/// Ends the process at once with `code`, as Rune's fast exit does: no destructors and no
/// `atexit` handlers, which would tear down the windows and the display connection Rune
/// deliberately left alone. Flush what must be seen first.
pub fn end_now(code: i32) -> ! {
    // SAFETY: `_exit` ends the process without running anything of this process's.
    unsafe { libc::_exit(code) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_players_need_an_executable_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("player");
        std::fs::write(&path, b"").unwrap();
        assert!(!sound_player_executable(&path));
        assert!(!sound_player_executable(temp.path()));
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(sound_player_executable(&path));
    }
}
