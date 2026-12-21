//! Update the app icon of Rex Rune's desktop entry and its per-user icon theme.
//!
//! Package installs keep the launcher in a system data directory. A non-default icon choice
//! writes a marked per-user override only while that choice is active, and refreshes it from
//! the current system launcher on later starts. Removing the override returns to the package
//! launcher. Session-bus signals tell KDE's icon loader that the theme changed.
use crate::app::{APP_ID, app_icon, workspace::Workspace};
use anyhow::{Result, ensure};
use rex_rune::{
    platform::dirs,
    settings::{Settings, interface::AppIcon},
};
use rune::Icon;
use std::{
    ffi::OsStr,
    fs, io,
    io::Write,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

const OVERRIDE_MARKER: &str = "# Managed by Rex Rune for app icon override";
const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";
const ICON_CHANGED_PATH: &str = "/KIconLoader";
const ICON_CHANGED_INTERFACE: &str = "org.kde.KIconLoader";
const ICON_CHANGED_MEMBER: &str = "iconChanged";
const ICON_CHANGED_TIMEOUT: Duration = Duration::from_millis(1500);

pub fn update_launcher(s: &Workspace) -> Result<()> {
    if !editable(s) {
        return Ok(());
    }
    let data = dirs::xdg_data_dir();
    let dirs = system_data_dirs(&data, std::env::var_os("XDG_DATA_DIRS").as_deref());
    update(
        &data,
        s.settings.interface.app_icon,
        &dirs,
        &emit_icon_changed,
    )
}

/// Refresh a managed override at startup, creating one for a saved non-default icon when only
/// a package launcher exists.
pub fn sync_launcher(s: &Workspace) -> Result<()> {
    if !editable(s) {
        return Ok(());
    }
    let data = dirs::xdg_data_dir();
    let dirs = system_data_dirs(&data, std::env::var_os("XDG_DATA_DIRS").as_deref());
    sync_managed(
        &data,
        s.settings.interface.app_icon,
        &dirs,
        &emit_icon_changed,
    )
}

fn editable(s: &Workspace) -> bool {
    !(cfg!(test)
        || s.options.app_id.is_some()
        || s.options.config.is_some()
        || std::env::var_os("REX_CONFIG_DIR").is_some()
        || s.settings_path != Settings::path())
}

/// Absolute `$XDG_DATA_DIRS` entries, excluding this user's own data directory.
fn system_data_dirs(data: &Path, value: Option<&OsStr>) -> Vec<PathBuf> {
    let value = match value {
        Some(value) if !value.is_empty() => value,
        _ => OsStr::new(DEFAULT_DATA_DIRS),
    };
    value
        .as_bytes()
        .split(|byte| *byte == b':')
        .filter(|part| !part.is_empty())
        .map(|part| PathBuf::from(OsStr::from_bytes(part)))
        .filter(|path| path.is_absolute() && path.as_path() != data)
        .collect()
}

fn name(icon: &Icon) -> String {
    format!("{APP_ID}-{}", icon.name.to_ascii_lowercase())
}

fn own_icon(value: &str) -> bool {
    value == APP_ID || app_icon::ICONS.iter().any(|(_, icon)| value == name(icon))
}

fn has_own_icon(entry: &str) -> bool {
    main_icon_span(entry).is_some_and(|(start, end)| own_icon(&entry[start..end]))
}

fn is_managed(entry: &str) -> bool {
    entry.lines().any(|line| line == OVERRIDE_MARKER)
}

/// Byte span of the `Icon=` value inside `[Desktop Entry]`, ignoring desktop action groups.
fn main_icon_span(entry: &str) -> Option<(usize, usize)> {
    if entry.contains('\r') {
        return None;
    }
    let mut in_main = false;
    let mut offset = 0;
    for line in entry.split('\n') {
        let line_start = offset;
        offset += line.len() + 1;
        if !in_main {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "[Desktop Entry]" {
                in_main = true;
                continue;
            }
            return None;
        }
        if line.starts_with('[') {
            return None;
        }
        if let Some(value) = line.strip_prefix("Icon=") {
            let start = line_start + "Icon=".len();
            return Some((start, start + value.len()));
        }
    }
    None
}

fn replaced_entry(entry: &str, (start, end): (usize, usize), next: &str) -> String {
    let mut updated = String::with_capacity(entry.len() + next.len());
    updated.push_str(&entry[..start]);
    updated.push_str(next);
    updated.push_str(&entry[end..]);
    updated
}

fn marked_entry(system: &str, next: &str) -> Option<String> {
    let (start, end) = main_icon_span(system)?;
    let mut entry = String::with_capacity(system.len() + next.len() + OVERRIDE_MARKER.len() + 1);
    if !is_managed(system) {
        entry.push_str(OVERRIDE_MARKER);
        entry.push('\n');
    }
    entry.push_str(&system[..start]);
    entry.push_str(next);
    entry.push_str(&system[end..]);
    Some(entry)
}

enum SystemDesktop {
    /// The active system launcher uses one of our icon names; this is the marked override
    /// built from its current content.
    Found(String),
    /// No system launcher exists, or the active one no longer uses our icon.
    MissingOrIncompatible,
    /// The lookup or read failed transiently; keep any existing override for now.
    IoError(io::Error),
}

/// Existing parent components beneath `data` must be real directories, never symlinks, so
/// writes cannot escape the per-user data root.
fn real_dirs_under(data: &Path, parts: &[&str]) -> bool {
    let mut path = data.to_path_buf();
    for part in parts {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return false,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    true
}

/// The first packaged launcher in `$XDG_DATA_DIRS`, following symlinks.
fn managed_from_system(dirs: &[PathBuf], next: &str) -> SystemDesktop {
    for dir in dirs {
        if !dir.is_absolute() {
            continue;
        }
        let path = dir.join("applications").join(format!("{APP_ID}.desktop"));
        let meta = match fs::metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return SystemDesktop::IoError(error),
        };
        if !meta.is_file() {
            continue;
        }
        let system = match fs::read_to_string(&path) {
            Ok(system) => system,
            Err(error) => return SystemDesktop::IoError(error),
        };
        if !has_own_icon(&system) {
            return SystemDesktop::MissingOrIncompatible;
        }
        return match marked_entry(&system, next) {
            Some(entry) => SystemDesktop::Found(entry),
            None => SystemDesktop::MissingOrIncompatible,
        };
    }
    SystemDesktop::MissingOrIncompatible
}

/// Write the chosen icon's SVG into the per-user hicolor theme, returning whether anything
/// was newly created. `None` means a parent beneath `data` is a symlink or not a directory.
fn ensure_art(data: &Path, choice: AppIcon) -> Result<Option<bool>> {
    if !real_dirs_under(data, &["icons", "hicolor", "scalable", "apps"]) {
        return Ok(None);
    }
    let art = app_icon::svg(choice);
    let next = name(art);
    let theme = data.join("icons/hicolor");
    let icons = theme.join("scalable/apps");
    let icons_existed = fs::symlink_metadata(&icons).is_ok();
    fs::create_dir_all(&icons)?;
    let mut changed = !icons_existed;
    let svg = icons.join(format!("{next}.svg"));
    match fs::symlink_metadata(&svg) {
        Ok(svg_meta) => {
            ensure!(
                svg_meta.is_file() && fs::read_to_string(&svg)? == art.body,
                "another file already uses {}",
                svg.display()
            );
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut file = NamedTempFile::new_in(&icons)?;
            file.write_all(art.body.as_bytes())?;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o644))?;
            file.persist_noclobber(&svg)?;
            changed = true;
        }
        Err(error) => return Err(error.into()),
    }
    Ok(Some(changed))
}

fn touch_theme(data: &Path) -> Result<()> {
    if !real_dirs_under(data, &["icons", "hicolor"]) {
        return Ok(());
    }
    // Desktop icon loaders check the theme root's timestamp for stale caches.
    let theme = data.join("icons/hicolor");
    fs::File::open(theme)?.set_modified(std::time::SystemTime::now())?;
    Ok(())
}

fn staged_file(
    directory: &Path,
    content: &str,
    permissions: fs::Permissions,
) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(directory)?;
    file.write_all(content.as_bytes())?;
    file.as_file().set_permissions(permissions)?;
    Ok(file)
}

fn write_atomic(
    path: &Path,
    directory: &Path,
    content: &str,
    permissions: fs::Permissions,
) -> Result<()> {
    staged_file(directory, content, permissions)?.persist(path)?;
    Ok(())
}

/// Create a new file atomically without replacing anything that appeared concurrently.
fn create_atomic(
    path: &Path,
    directory: &Path,
    content: &str,
    permissions: fs::Permissions,
) -> Result<bool> {
    match staged_file(directory, content, permissions)?.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Remove a managed override, reporting whether a file was actually removed.
fn remove_override(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn create_override(
    data: &Path,
    choice: AppIcon,
    dirs: &[PathBuf],
    notify: &dyn Fn(),
) -> Result<()> {
    if choice == AppIcon::default() || !real_dirs_under(data, &["applications"]) {
        return Ok(());
    }
    let next = name(app_icon::svg(choice));
    let entry = match managed_from_system(dirs, &next) {
        SystemDesktop::Found(entry) => entry,
        SystemDesktop::MissingOrIncompatible => return Ok(()),
        SystemDesktop::IoError(error) => return Err(error.into()),
    };
    if ensure_art(data, choice)?.is_none() {
        return Ok(());
    }
    let applications = data.join("applications");
    fs::create_dir_all(&applications)?;
    let path = applications.join(format!("{APP_ID}.desktop"));
    if !create_atomic(
        &path,
        &applications,
        &entry,
        fs::Permissions::from_mode(0o644),
    )? {
        return Ok(());
    }
    touch_theme(data)?;
    notify();
    Ok(())
}

fn update(data: &Path, choice: AppIcon, dirs: &[PathBuf], notify: &dyn Fn()) -> Result<()> {
    if !data.is_absolute() || !real_dirs_under(data, &["applications"]) {
        return Ok(());
    }
    let applications = data.join("applications");
    let path = applications.join(format!("{APP_ID}.desktop"));
    let next = name(app_icon::svg(choice));
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return create_override(data, choice, dirs, notify);
        }
        Err(error) => return Err(error.into()),
    };
    let entry = fs::read_to_string(&path)?;
    // Leave custom icons and the icons of any desktop actions alone.
    let Some(span) = main_icon_span(&entry) else {
        return Ok(());
    };
    if !own_icon(&entry[span.0..span.1]) {
        return Ok(());
    }
    if is_managed(&entry) {
        return refresh_managed(
            data,
            &path,
            &applications,
            &meta,
            &entry,
            choice,
            dirs,
            notify,
        );
    }
    let target = replaced_entry(&entry, span, &next);
    let Some(art_changed) = ensure_art(data, choice)? else {
        return Ok(());
    };
    let launcher_changed = target != entry;
    if launcher_changed {
        write_atomic(&path, &applications, &target, meta.permissions())?;
    }
    if art_changed || launcher_changed {
        touch_theme(data)?;
        notify();
    }
    Ok(())
}

/// Refresh or create a managed override at startup, leaving unmarked files untouched.
fn sync_managed(data: &Path, choice: AppIcon, dirs: &[PathBuf], notify: &dyn Fn()) -> Result<()> {
    if !data.is_absolute() || !real_dirs_under(data, &["applications"]) {
        return Ok(());
    }
    let applications = data.join("applications");
    let path = applications.join(format!("{APP_ID}.desktop"));
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return create_override(data, choice, dirs, notify);
        }
        Err(error) => return Err(error.into()),
    };
    let entry = fs::read_to_string(&path)?;
    if !is_managed(&entry) {
        return Ok(());
    }
    let Some(span) = main_icon_span(&entry) else {
        return Ok(());
    };
    if !own_icon(&entry[span.0..span.1]) {
        return Ok(());
    }
    refresh_managed(
        data,
        &path,
        &applications,
        &meta,
        &entry,
        choice,
        dirs,
        notify,
    )
}

#[allow(clippy::too_many_arguments)]
fn refresh_managed(
    data: &Path,
    path: &Path,
    applications: &Path,
    meta: &fs::Metadata,
    entry: &str,
    choice: AppIcon,
    dirs: &[PathBuf],
    notify: &dyn Fn(),
) -> Result<()> {
    if choice == AppIcon::default() {
        if remove_override(path)? {
            notify();
        }
        return Ok(());
    }
    let next = name(app_icon::svg(choice));
    let target = match managed_from_system(dirs, &next) {
        SystemDesktop::Found(system) => system,
        SystemDesktop::MissingOrIncompatible => {
            if remove_override(path)? {
                notify();
            }
            return Ok(());
        }
        SystemDesktop::IoError(error) => return Err(error.into()),
    };
    let Some(art_changed) = ensure_art(data, choice)? else {
        return Ok(());
    };
    let launcher_changed = target != entry;
    if launcher_changed {
        write_atomic(path, applications, &target, meta.permissions())?;
    }
    if art_changed || launcher_changed {
        touch_theme(data)?;
        notify();
    }
    Ok(())
}

fn emit_icon_changed() {
    emit_icon_changed_at(std::env::var_os("DBUS_SESSION_BUS_ADDRESS"));
}

/// KDE's icon loader reloads icon themes on this session-bus signal. It runs off the UI
/// thread and is dropped quietly when there is no session bus or nobody is listening.
fn emit_icon_changed_at(address: Option<std::ffi::OsString>) {
    let Some(address) = address.filter(|value| !value.is_empty()) else {
        return;
    };
    let Ok(address) = address.into_string() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("rex-icon-changed".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let _ = runtime.block_on(async {
                tokio::time::timeout(ICON_CHANGED_TIMEOUT, emit_to_address(&address)).await
            });
        });
}

async fn emit_to_address(address: &str) -> zbus::Result<()> {
    let connection = zbus::connection::Builder::address(address).build().await?;
    send_icon_changed(&connection).await
}

async fn send_icon_changed(connection: &zbus::Connection) -> zbus::Result<()> {
    connection
        .emit_signal(
            None::<&str>,
            ICON_CHANGED_PATH,
            ICON_CHANGED_INTERFACE,
            ICON_CHANGED_MEMBER,
            &(0i32,),
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::scratch::Folder;
    use futures_util::StreamExt;
    use std::{
        cell::Cell,
        process::{Child, Command, Stdio},
        time::{Instant, SystemTime},
    };

    const ENTRY: &str = include_str!("../../../resources/dev.shuv.rex-rune.desktop");

    fn desktop(icon: &str) -> String {
        ENTRY.replace("Icon=dev.shuv.rex-rune", &format!("Icon={icon}"))
    }

    fn write_system(folder: &Folder, label: &str, entry: &str) -> PathBuf {
        let root = folder.join(label);
        let applications = root.join("applications");
        fs::create_dir_all(&applications).unwrap();
        fs::write(applications.join(format!("{APP_ID}.desktop")), entry).unwrap();
        root
    }

    fn svg_path(data: &Path, choice: AppIcon) -> PathBuf {
        data.join("icons/hicolor/scalable/apps")
            .join(format!("{}.svg", name(app_icon::svg(choice))))
    }

    #[test]
    fn app_icon_switches_only_the_main_launcher_icon() -> Result<()> {
        let folder = Folder::new("launcher-icon");
        let data = folder.path();
        let applications = data.join("applications");
        let desktop = applications.join(format!("{APP_ID}.desktop"));
        let default = app_icon::svg(AppIcon::Rex);
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);
        update(data, AppIcon::Rex, &[], &notify)?;
        assert!(!applications.exists());
        assert_eq!(emits.get(), 0);

        fs::create_dir(&applications)?;
        let original = format!(
            "# Installed by desktop-file-install\n\n{ENTRY}\n[Desktop Action New]\nIcon={APP_ID}\n"
        );
        fs::write(&desktop, &original)?;
        update(data, AppIcon::Rex, &[], &notify)?;
        assert_eq!(
            fs::read_to_string(&desktop)?,
            original.replacen(
                &format!("Icon={APP_ID}\n"),
                &format!("Icon={APP_ID}-rex\n"),
                1
            )
        );
        let svg = data.join(format!("icons/hicolor/scalable/apps/{APP_ID}-rex.svg"));
        assert_eq!(fs::read_to_string(&svg)?, default.body);
        assert_eq!(
            fs::symlink_metadata(&svg)?.permissions().mode() & 0o777,
            0o644
        );
        assert_eq!(emits.get(), 1);

        let theme = data.join("icons/hicolor");
        fs::File::open(&theme)?.set_modified(SystemTime::UNIX_EPOCH)?;
        update(data, AppIcon::Bright, &[], &notify)?;
        assert!(theme.metadata()?.modified()? > SystemTime::UNIX_EPOCH);
        assert_eq!(emits.get(), 2);

        // If an installer overwrote the launcher back to the default icon, choosing the same
        // icon again reapplies it.
        fs::write(&desktop, &original)?;
        update(data, AppIcon::Rex, &[], &notify)?;
        let restored = fs::read_to_string(&desktop)?;
        assert!(restored.contains(&format!("Icon={APP_ID}-rex\n")));
        assert!(restored.ends_with(&format!("[Desktop Action New]\nIcon={APP_ID}\n")));
        assert_eq!(emits.get(), 3);

        // Foreign content or a broken symlink at the SVG path refuses without altering the
        // launcher.
        fs::write(&svg, "other artwork")?;
        assert!(update(data, AppIcon::Rex, &[], &notify).is_err());
        assert_eq!(fs::read_to_string(&svg)?, "other artwork");
        assert_eq!(fs::read_to_string(&desktop)?, restored);
        assert_eq!(emits.get(), 3);

        let broken_svg = data.join(format!("icons/hicolor/scalable/apps/{APP_ID}-vibe.svg"));
        std::os::unix::fs::symlink(data.join("missing.svg"), &broken_svg)?;
        assert!(update(data, AppIcon::Vibe, &[], &notify).is_err());
        assert!(broken_svg.is_symlink());
        assert_eq!(fs::read_to_string(&desktop)?, restored);
        assert_eq!(emits.get(), 3);
        Ok(())
    }

    #[test]
    fn app_icon_leaves_custom_and_linked_launchers_alone() -> Result<()> {
        let folder = Folder::new("launcher-custom");
        let data = folder.path();
        let apps = data.join("applications");
        fs::create_dir(&apps)?;
        let path = apps.join(format!("{APP_ID}.desktop"));
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);
        let custom = desktop("custom");
        fs::write(&path, &custom)?;
        update(data, AppIcon::Rex, &[], &notify)?;
        assert_eq!(fs::read_to_string(&path)?, custom);
        assert!(!data.join("icons").exists());
        assert_eq!(emits.get(), 0);

        let target = data.join("managed.desktop");
        fs::rename(&path, &target)?;
        fs::write(&target, ENTRY)?;
        std::os::unix::fs::symlink(&target, &path)?;
        update(data, AppIcon::Rex, &[], &notify)?;
        assert!(path.is_symlink());
        assert_eq!(fs::read_to_string(&target)?, ENTRY);
        assert!(!data.join("icons").exists());
        assert_eq!(emits.get(), 0);

        // A broken symlink is ignored quietly too.
        fs::remove_file(&target)?;
        update(data, AppIcon::Rex, &[], &notify)?;
        assert!(path.is_symlink());
        assert!(!data.join("icons").exists());
        assert_eq!(emits.get(), 0);
        Ok(())
    }

    #[test]
    fn package_install_creates_refreshes_and_removes_a_managed_override() -> Result<()> {
        let folder = Folder::new("launcher-package");
        let data = folder.join("data");
        let v1 = ENTRY
            .replace("Exec=rex-rune %u", "Exec=/usr/bin/rex-rune %u")
            .replace(
                "Comment=Connect to Rex sessions in a native Linux workspace",
                "Comment=Package v1",
            );
        let system = write_system(&folder, "system", &v1);
        let dirs = vec![system];
        let target = data.join("applications").join(format!("{APP_ID}.desktop"));
        let theme = data.join("icons/hicolor");
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        // The default icon leaves a package install alone and creates no override.
        update(&data, AppIcon::Rex, &dirs, &notify)?;
        assert!(!data.exists());
        assert_eq!(emits.get(), 0);

        update(&data, AppIcon::Bright, &dirs, &notify)?;
        let entry = fs::read_to_string(&target)?;
        assert!(entry.starts_with(&format!("{OVERRIDE_MARKER}\n")));
        assert!(entry.contains(&format!("Icon={APP_ID}-bright\n")));
        assert!(entry.contains("Exec=/usr/bin/rex-rune %u\n"));
        assert!(entry.contains("Comment=Package v1\n"));
        assert_eq!(entry.matches(OVERRIDE_MARKER).count(), 1);
        assert!(!fs::symlink_metadata(&target)?.file_type().is_symlink());
        assert_eq!(
            fs::read_to_string(svg_path(&data, AppIcon::Bright))?,
            app_icon::svg(AppIcon::Bright).body
        );
        assert!(theme.metadata()?.modified()? > SystemTime::UNIX_EPOCH);
        assert_eq!(emits.get(), 1);

        // A package upgrade reaches an existing managed override on the next launch.
        let v2 = v1
            .replace("Exec=/usr/bin/rex-rune %u", "Exec=/usr/bin/rex-rune-new %u")
            .replace("Comment=Package v1", "Comment=Package v2");
        fs::write(
            folder
                .join("system/applications")
                .join(format!("{APP_ID}.desktop")),
            &v2,
        )?;
        fs::File::open(&theme)?.set_modified(SystemTime::UNIX_EPOCH)?;
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        let entry = fs::read_to_string(&target)?;
        assert!(entry.starts_with(&format!("{OVERRIDE_MARKER}\n")));
        assert!(entry.contains(&format!("Icon={APP_ID}-bright\n")));
        assert!(entry.contains("Exec=/usr/bin/rex-rune-new %u\n"));
        assert!(entry.contains("Comment=Package v2\n"));
        assert_eq!(entry.matches(OVERRIDE_MARKER).count(), 1);
        assert!(theme.metadata()?.modified()? > SystemTime::UNIX_EPOCH);
        assert_eq!(emits.get(), 2);

        // Syncing unchanged content touches no theme timestamp and emits nothing.
        fs::File::open(&theme)?.set_modified(SystemTime::UNIX_EPOCH)?;
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        assert_eq!(emits.get(), 2);
        assert_eq!(theme.metadata()?.modified()?, SystemTime::UNIX_EPOCH);

        // Choosing another icon refreshes from the current package entry too.
        let v3 = v2.replace("Comment=Package v2", "Comment=Package v3");
        fs::write(
            folder
                .join("system/applications")
                .join(format!("{APP_ID}.desktop")),
            &v3,
        )?;
        update(&data, AppIcon::Twilight, &dirs, &notify)?;
        let entry = fs::read_to_string(&target)?;
        assert!(entry.contains("Comment=Package v3\n"));
        assert!(entry.contains(&format!("Icon={APP_ID}-twilight\n")));
        assert_eq!(entry.matches(OVERRIDE_MARKER).count(), 1);
        assert_eq!(emits.get(), 3);

        // Returning to the default stops shadowing the package launcher.
        update(&data, AppIcon::Rex, &dirs, &notify)?;
        assert!(!target.exists());
        assert!(
            folder
                .join("system/applications")
                .join(format!("{APP_ID}.desktop"))
                .is_file()
        );
        assert_eq!(emits.get(), 4);
        Ok(())
    }

    #[test]
    fn package_install_follows_a_symlinked_system_launcher() -> Result<()> {
        let folder = Folder::new("launcher-nix");
        let data = folder.join("data");
        let store = folder.join("store");
        fs::create_dir_all(&store)?;
        let current = store.join(format!("{APP_ID}-1.desktop"));
        fs::write(
            &current,
            ENTRY.replace("Exec=rex-rune %u", "Exec=/nix/store/one %u"),
        )?;
        let system = folder.join("system");
        let applications = system.join("applications");
        fs::create_dir_all(&applications)?;
        let system_desktop = applications.join(format!("{APP_ID}.desktop"));
        std::os::unix::fs::symlink(&current, &system_desktop)?;
        let dirs = vec![system];
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        update(&data, AppIcon::Vibe, &dirs, &notify)?;
        let target = data.join("applications").join(format!("{APP_ID}.desktop"));
        let entry = fs::read_to_string(&target)?;
        assert!(entry.contains("Exec=/nix/store/one %u\n"));
        assert!(entry.contains(&format!("Icon={APP_ID}-vibe\n")));
        assert_eq!(emits.get(), 1);

        let next = store.join(format!("{APP_ID}-2.desktop"));
        fs::write(
            &next,
            ENTRY.replace("Exec=rex-rune %u", "Exec=/nix/store/two %u"),
        )?;
        fs::remove_file(&system_desktop)?;
        std::os::unix::fs::symlink(&next, &system_desktop)?;
        sync_managed(&data, AppIcon::Vibe, &dirs, &notify)?;
        let entry = fs::read_to_string(&target)?;
        assert!(entry.contains("Exec=/nix/store/two %u\n"));
        assert!(entry.contains(&format!("Icon={APP_ID}-vibe\n")));
        assert_eq!(emits.get(), 2);
        Ok(())
    }

    #[test]
    fn unmarked_per_user_launcher_is_updated_in_place_and_never_deleted() -> Result<()> {
        let folder = Folder::new("launcher-unmarked");
        let data = folder.join("data");
        let applications = data.join("applications");
        fs::create_dir_all(&applications)?;
        let path = applications.join(format!("{APP_ID}.desktop"));
        fs::write(&path, ENTRY)?;
        let system = write_system(
            &folder,
            "system",
            &ENTRY.replace("Exec=rex-rune %u", "Exec=/usr/bin/rex-rune %u"),
        );
        let dirs = vec![system];
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        update(&data, AppIcon::Bright, &dirs, &notify)?;
        let entry = fs::read_to_string(&path)?;
        assert!(!is_managed(&entry));
        assert!(entry.contains(&format!("Icon={APP_ID}-bright\n")));
        assert!(entry.contains("Exec=rex-rune %u\n"));
        assert_eq!(emits.get(), 1);

        // The default updates the unmarked file as before and leaves it in place.
        update(&data, AppIcon::Rex, &dirs, &notify)?;
        let entry = fs::read_to_string(&path)?;
        assert!(!is_managed(&entry));
        assert!(entry.contains(&format!("Icon={APP_ID}-rex\n")));
        assert!(entry.contains("Exec=rex-rune %u\n"));
        assert_eq!(emits.get(), 2);
        Ok(())
    }

    #[test]
    fn marked_overrides_with_custom_icons_or_symlinks_are_left_alone() -> Result<()> {
        let folder = Folder::new("launcher-marked-custom");
        let data = folder.join("data");
        let applications = data.join("applications");
        fs::create_dir_all(&applications)?;
        let path = applications.join(format!("{APP_ID}.desktop"));
        let custom = format!("{OVERRIDE_MARKER}\n{}", desktop("custom"));
        fs::write(&path, &custom)?;
        let system = write_system(&folder, "system", ENTRY);
        let dirs = vec![system];
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        update(&data, AppIcon::Bright, &dirs, &notify)?;
        update(&data, AppIcon::Rex, &dirs, &notify)?;
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        assert_eq!(fs::read_to_string(&path)?, custom);
        assert!(!data.join("icons").exists());
        assert_eq!(emits.get(), 0);

        // A symlink pointing at a marked override is still a symlink and stays untouched.
        let target = data.join("real.desktop");
        fs::write(
            &target,
            format!(
                "{OVERRIDE_MARKER}\n{}",
                desktop(&format!("{APP_ID}-bright"))
            ),
        )?;
        fs::remove_file(&path)?;
        std::os::unix::fs::symlink(&target, &path)?;
        let linked = fs::read_to_string(&target)?;
        update(&data, AppIcon::Rex, &dirs, &notify)?;
        sync_managed(&data, AppIcon::Rex, &dirs, &notify)?;
        assert!(path.is_symlink());
        assert_eq!(fs::read_to_string(&target)?, linked);
        assert_eq!(emits.get(), 0);
        Ok(())
    }

    #[test]
    fn xdg_data_dirs_use_default_and_skip_invalid_entries() {
        let data = Path::new("/home/me/.local/share");
        let default = vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ];
        assert_eq!(system_data_dirs(data, None), default);
        assert_eq!(system_data_dirs(data, Some(OsStr::new(""))), default);
        let value =
            OsStr::new(":/opt/first::relative/dir:/home/me/.local/share:/opt/second:/opt/first:");
        assert_eq!(
            system_data_dirs(data, Some(value)),
            vec![
                PathBuf::from("/opt/first"),
                PathBuf::from("/opt/second"),
                PathBuf::from("/opt/first"),
            ]
        );
    }

    #[test]
    fn startup_sync_creates_override_for_saved_non_default_icon_and_removes_it_for_shell()
    -> Result<()> {
        let folder = Folder::new("launcher-startup");
        let data = folder.join("data");
        let system = write_system(&folder, "system", ENTRY);
        let dirs = vec![system];
        let target = data.join("applications").join(format!("{APP_ID}.desktop"));
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        // A saved default choice creates nothing on a package install.
        sync_managed(&data, AppIcon::Rex, &dirs, &notify)?;
        assert!(!data.exists());
        assert_eq!(emits.get(), 0);

        // A saved non-default choice creates the marked override at startup.
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        let entry = fs::read_to_string(&target)?;
        assert!(entry.starts_with(&format!("{OVERRIDE_MARKER}\n")));
        assert!(entry.contains(&format!("Icon={APP_ID}-bright\n")));
        assert_eq!(entry.matches(OVERRIDE_MARKER).count(), 1);
        assert_eq!(
            fs::read_to_string(svg_path(&data, AppIcon::Bright))?,
            app_icon::svg(AppIcon::Bright).body
        );
        assert_eq!(emits.get(), 1);

        // A second sync with nothing changed writes nothing and stays quiet.
        let theme = data.join("icons/hicolor");
        fs::File::open(&theme)?.set_modified(SystemTime::UNIX_EPOCH)?;
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        assert_eq!(emits.get(), 1);
        assert_eq!(theme.metadata()?.modified()?, SystemTime::UNIX_EPOCH);

        // Returning to Rex at startup removes an existing marked override.
        sync_managed(&data, AppIcon::Rex, &dirs, &notify)?;
        assert!(!target.exists());
        assert_eq!(emits.get(), 2);
        Ok(())
    }

    #[test]
    fn stale_managed_override_is_removed_when_system_launcher_disappears_or_changes_icon()
    -> Result<()> {
        let folder = Folder::new("launcher-stale");
        let data = folder.join("data");
        let system = write_system(&folder, "system", ENTRY);
        let system_desktop = system
            .join("applications")
            .join(format!("{APP_ID}.desktop"));
        let dirs = vec![system];
        let target = data.join("applications").join(format!("{APP_ID}.desktop"));
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        update(&data, AppIcon::Bright, &dirs, &notify)?;
        assert!(target.is_file());
        assert_eq!(emits.get(), 1);

        // A system launcher that no longer uses our icon retires the stale override.
        fs::write(&system_desktop, desktop("custom"))?;
        update(&data, AppIcon::Twilight, &dirs, &notify)?;
        assert!(!target.exists());
        assert_eq!(emits.get(), 2);

        // Recreate a valid override, then remove the package launcher entirely.
        fs::write(&system_desktop, ENTRY)?;
        update(&data, AppIcon::Vibe, &dirs, &notify)?;
        assert!(target.is_file());
        assert_eq!(emits.get(), 3);
        fs::remove_file(&system_desktop)?;
        sync_managed(&data, AppIcon::Vibe, &dirs, &notify)?;
        assert!(!target.exists());
        assert_eq!(emits.get(), 4);
        Ok(())
    }

    #[test]
    fn transient_system_lookup_error_preserves_a_managed_override() -> Result<()> {
        let folder = Folder::new("launcher-read-error");
        let data = folder.join("data");
        let system = write_system(&folder, "system", ENTRY);
        let dirs = vec![system];
        let target = data.join("applications").join(format!("{APP_ID}.desktop"));
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        update(&data, AppIcon::Bright, &dirs, &notify)?;
        let original = fs::read_to_string(&target)?;
        assert_eq!(emits.get(), 1);

        // A directory that cannot be traversed reports an I/O error, not a missing launcher.
        let broken = folder.join("broken");
        fs::create_dir_all(&broken)?;
        fs::write(broken.join("applications"), b"not a directory")?;
        let broken_dirs = vec![broken];
        assert!(sync_managed(&data, AppIcon::Twilight, &broken_dirs, &notify).is_err());
        assert_eq!(fs::read_to_string(&target)?, original);
        assert_eq!(emits.get(), 1);

        assert!(update(&data, AppIcon::Twilight, &broken_dirs, &notify).is_err());
        assert_eq!(fs::read_to_string(&target)?, original);
        assert_eq!(emits.get(), 1);

        // An unreadable launcher is also an I/O error, not a missing launcher.
        if unsafe { libc::geteuid() } != 0 {
            let unreadable = write_system(&folder, "unreadable", ENTRY);
            let source = unreadable
                .join("applications")
                .join(format!("{APP_ID}.desktop"));
            fs::set_permissions(&source, fs::Permissions::from_mode(0o000))?;
            let unreadable_dirs = vec![unreadable];
            assert!(sync_managed(&data, AppIcon::Twilight, &unreadable_dirs, &notify).is_err());
            assert_eq!(fs::read_to_string(&target)?, original);
            assert_eq!(emits.get(), 1);
            fs::set_permissions(&source, fs::Permissions::from_mode(0o644))?;
        }
        Ok(())
    }

    #[test]
    fn symlinked_parent_directories_under_data_are_left_alone() -> Result<()> {
        let folder = Folder::new("launcher-symlink-parents");
        let system = write_system(&folder, "system", ENTRY);
        let dirs = vec![system];
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);

        // applications is a symlink to a directory outside the per-user data root.
        let data = folder.join("data-apps");
        let outside = folder.join("outside-apps");
        fs::create_dir_all(&data)?;
        fs::create_dir_all(&outside)?;
        std::os::unix::fs::symlink(&outside, data.join("applications"))?;
        update(&data, AppIcon::Bright, &dirs, &notify)?;
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        assert_eq!(fs::read_dir(&outside)?.count(), 0);
        assert!(!data.join("icons").exists());
        assert_eq!(emits.get(), 0);
        let outside_target = outside.join(format!("{APP_ID}.desktop"));
        fs::write(
            &outside_target,
            format!(
                "{OVERRIDE_MARKER}\n{}",
                desktop(&format!("{APP_ID}-bright"))
            ),
        )?;
        let before = fs::read_to_string(&outside_target)?;
        update(&data, AppIcon::Rex, &dirs, &notify)?;
        sync_managed(&data, AppIcon::Rex, &dirs, &notify)?;
        assert_eq!(fs::read_to_string(&outside_target)?, before);
        assert_eq!(emits.get(), 0);

        // icons/hicolor is a symlink to a directory outside the per-user data root.
        let data = folder.join("data-hicolor");
        let outside = folder.join("outside-hicolor");
        fs::create_dir_all(data.join("icons"))?;
        fs::create_dir_all(&outside)?;
        std::os::unix::fs::symlink(&outside, data.join("icons/hicolor"))?;
        update(&data, AppIcon::Bright, &dirs, &notify)?;
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        assert_eq!(fs::read_dir(&outside)?.count(), 0);
        assert!(!data.join("applications").exists());
        assert_eq!(emits.get(), 0);

        // scalable/apps is a symlink to a directory outside the per-user data root.
        let data = folder.join("data-scalable-apps");
        let outside = folder.join("outside-scalable-apps");
        fs::create_dir_all(data.join("icons/hicolor/scalable"))?;
        fs::create_dir_all(&outside)?;
        std::os::unix::fs::symlink(&outside, data.join("icons/hicolor/scalable/apps"))?;
        update(&data, AppIcon::Bright, &dirs, &notify)?;
        sync_managed(&data, AppIcon::Bright, &dirs, &notify)?;
        assert_eq!(fs::read_dir(&outside)?.count(), 0);
        assert!(!data.join("applications").exists());
        assert_eq!(emits.get(), 0);
        Ok(())
    }

    #[test]
    fn atomic_creation_refuses_to_clobber_and_removal_tolerates_missing_files() -> Result<()> {
        let folder = Folder::new("launcher-atomic");
        let path = folder.join("existing");
        fs::write(&path, "original")?;
        let permissions = fs::Permissions::from_mode(0o644);
        assert!(!create_atomic(
            &path,
            folder.path(),
            "replacement",
            permissions
        )?);
        assert_eq!(fs::read_to_string(&path)?, "original");
        assert!(!remove_override(&folder.join("missing"))?);
        assert!(remove_override(&path)?);
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn first_system_data_dir_match_wins() -> Result<()> {
        let folder = Folder::new("launcher-precedence");
        let data = folder.join("data");
        let first = write_system(
            &folder,
            "first",
            &ENTRY.replace(
                "Comment=Connect to Rex sessions in a native Linux workspace",
                "Comment=First package",
            ),
        );
        let second = write_system(
            &folder,
            "second",
            &ENTRY.replace(
                "Comment=Connect to Rex sessions in a native Linux workspace",
                "Comment=Second package",
            ),
        );
        let raw = format!("{}:{}", first.display(), second.display());
        let dirs = system_data_dirs(&data, Some(OsStr::new(&raw)));
        assert_eq!(dirs, vec![first, second]);
        let emits = Cell::new(0);
        let notify = || emits.set(emits.get() + 1);
        update(&data, AppIcon::Spookie, &dirs, &notify)?;
        let entry =
            fs::read_to_string(data.join("applications").join(format!("{APP_ID}.desktop")))?;
        assert!(entry.contains("Comment=First package\n"));
        assert!(!entry.contains("Second package"));
        assert!(entry.contains(&format!("Icon={APP_ID}-spookie\n")));
        Ok(())
    }

    struct Daemon(Child);

    impl Drop for Daemon {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn private_bus(folder: &Folder) -> Option<(Daemon, String)> {
        let bus = folder.join("bus");
        let config = folder.join("bus.conf");
        fs::write(
            &config,
            format!(
                "<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/><allow send_destination=\"*\"/><allow receive_sender=\"*\"/></policy></busconfig>",
                bus.display()
            ),
        )
        .ok()?;
        let child = match Command::new("dbus-daemon")
            .arg("--config-file")
            .arg(&config)
            .arg("--nofork")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => panic!("start private dbus-daemon: {error}"),
        };
        Some((Daemon(child), format!("unix:path={}", bus.display())))
    }

    #[test]
    fn icon_changed_signal_is_emitted_on_a_private_bus() -> Result<()> {
        let folder = Folder::new("launcher-signal");
        let Some((_daemon, address)) = private_bus(&folder) else {
            // dbus-daemon is not installed here; the message shape is still covered by the
            // constants and the quiet-failure test below.
            return Ok(());
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let deadline = Instant::now() + Duration::from_secs(5);
            let observer = loop {
                match zbus::connection::Builder::address(address.as_str())
                    .build()
                    .await
                {
                    Ok(connection) => break connection,
                    Err(_) if Instant::now() < deadline => {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                    Err(error) => panic!("private bus did not start: {error}"),
                }
            };
            let rule = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(ICON_CHANGED_INTERFACE)
                .member(ICON_CHANGED_MEMBER)
                .path(ICON_CHANGED_PATH)
                .build()?;
            let mut stream = zbus::MessageStream::for_match_rule(rule, &observer, None).await?;
            emit_icon_changed_at(Some(address.clone().into()));
            let signal = tokio::time::timeout(Duration::from_secs(2), stream.next())
                .await
                .expect("iconChanged signal timed out")
                .expect("signal stream ended")?;
            let header = signal.header();
            assert_eq!(
                header.path().map(|path| path.as_str()),
                Some(ICON_CHANGED_PATH)
            );
            assert_eq!(
                header.interface().map(|interface| interface.as_str()),
                Some(ICON_CHANGED_INTERFACE)
            );
            assert_eq!(
                header.member().map(|member| member.as_str()),
                Some(ICON_CHANGED_MEMBER)
            );
            assert_eq!(header.destination(), None);
            let body: (i32,) = signal.body().deserialize()?;
            assert_eq!(body, (0,));
            Ok::<_, anyhow::Error>(())
        })
    }

    #[test]
    fn icon_changed_emission_is_quiet_without_a_bus() -> Result<()> {
        emit_icon_changed_at(None);
        emit_icon_changed_at(Some(std::ffi::OsString::new()));
        let folder = Folder::new("launcher-no-bus");
        let address = format!("unix:path={}", folder.join("missing-bus").display());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let result =
                tokio::time::timeout(Duration::from_secs(2), emit_to_address(&address)).await;
            assert!(matches!(result, Ok(Err(_))));
        });
        Ok(())
    }
}
