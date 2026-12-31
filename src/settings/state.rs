//! What a launch puts back on screen, kept apart from the preferences (#491).
//!
//! The last host, the last session per host, folded hosts, the sidebar's width and whether it
//! is open, the window's size and the open workspace change with ordinary use. They live in
//! `state.json` in the state folder, so a `workspace.json` kept under version control changes
//! only when a preference does. In memory they stay on [`Settings`] and [`Host`](super::Host),
//! which still read them from a `workspace.json` an older version wrote and never write them
//! there.
//!
//! The move is lossless. A launch that finds no `state.json` uses the old values and writes
//! nothing. The first save of either kind writes `state.json`, and `workspace.json` loses the
//! old keys only once that has worked.
use super::{Settings, SettingsBaseline, merge_object, read_object, workspaces, write_locked};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf},
};

/// The keys `workspace.json` held at its top level before they moved. `collapsed`, in each of
/// its hosts, is the seventh.
const MOVED: [&str; 6] = [
    "last_host",
    "sessions",
    "sidebar_width",
    "sidebar_open",
    "window_size",
    "last_workspace",
];
const COLLAPSED: &str = "collapsed";
/// What `state.json` calls [`COLLAPSED`]; the other keys kept their names.
const COLLAPSED_HOSTS: &str = "collapsed_hosts";
/// Never in a `workspace.json`.
const RESULTS_READ: &str = "results_read";

/// `state.json`. Every key is always written: a missing one falls back to what an older
/// `workspace.json` holds, so `false`, `{}` and `null` have to be said.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RestoreState {
    pub last_host: Option<String>,
    /// The last session selected on each saved host, by endpoint.
    pub sessions: BTreeMap<String, String>,
    /// Folded hosts, each endpoint to `true`. An object, not a list, so two windows folding
    /// different hosts merge key by key.
    pub collapsed_hosts: BTreeMap<String, bool>,
    pub sidebar_width: f32,
    pub sidebar_open: bool,
    pub window_size: Option<[f32; 2]>,
    pub last_workspace: Option<String>,
    /// When the last result came that was read in each pane, by the endpoint of its host.
    pub results_read: BTreeMap<String, BTreeMap<String, String>>,
}

impl RestoreState {
    /// Through text, as the file has it (see [`Settings::to_object`]).
    fn to_object(&self) -> Result<Map<String, Value>> {
        match serde_json::from_slice(&serde_json::to_vec(self)?)? {
            Value::Object(map) => Ok(map),
            _ => anyhow::bail!("window state did not serialize to an object"),
        }
    }
}

/// `last_workspace`, as leniently as `workspace.json` read it.
#[derive(Deserialize)]
#[serde(transparent)]
struct LastWorkspace(#[serde(deserialize_with = "workspaces::lenient_id")] Option<String>);

/// `state.json` as read, one key at a time: one that is absent or not what this version
/// expects keeps its fallback, and is left out of `found` so the next save writes it.
struct Read<'a> {
    path: &'a Path,
    object: Map<String, Value>,
    found: BTreeSet<&'static str>,
}

impl Read<'_> {
    fn take<T: DeserializeOwned>(&mut self, key: &'static str) -> Option<T> {
        match T::deserialize(self.object.get(key)?) {
            Ok(value) => {
                self.found.insert(key);
                Some(value)
            }
            Err(error) => {
                eprintln!("Ignoring {key} in {}: {error}", self.path.display());
                None
            }
        }
    }
}

/// The file's object, or none when it is missing. One that cannot be read is said on stderr
/// and read as missing: window state never stops a launch.
fn read_or_warn(path: &Path) -> Option<Map<String, Value>> {
    let object = match std::fs::read(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => Err(error.to_string()),
        Ok(bytes) => {
            serde_json::from_slice::<Map<String, Value>>(&bytes).map_err(|error| error.to_string())
        }
    };
    object
        .inspect_err(|error| eprintln!("Ignoring window state in {}: {error}", path.display()))
        .ok()
}

/// Whether a `workspace.json` still holds any moved value.
pub(super) fn holds_moved(config: &Map<String, Value>) -> bool {
    MOVED.iter().any(|key| config.contains_key(*key))
        || config
            .get("hosts")
            .and_then(Value::as_array)
            .is_some_and(|hosts| hosts.iter().any(|host| host.get(COLLAPSED).is_some()))
}

/// Takes the moved values out of a `workspace.json`, and nothing else.
pub(super) fn strip_moved(config: &mut Map<String, Value>) {
    for key in MOVED {
        config.remove(key);
    }
    if let Some(Value::Array(hosts)) = config.get_mut("hosts") {
        for host in hosts.iter_mut().filter_map(Value::as_object_mut) {
            host.remove(COLLAPSED);
        }
    }
}

/// Whether a `state.json` has every key, so `workspace.json` has nothing left to give it.
fn holds_every_key(state: &Map<String, Value>) -> bool {
    MOVED
        .iter()
        .chain(&[COLLAPSED_HOSTS])
        .all(|key| state.contains_key(*key))
}

/// Takes out of a `state.json` the per-host entries this version cannot read. A merge goes
/// entry by entry, so it would keep them, and one is enough for a launch to ignore the lot.
fn drop_unreadable_entries(state: &mut Map<String, Value>) {
    let readable = |v: &Value| BTreeMap::<String, BTreeMap<String, String>>::deserialize(v).is_ok();
    if state.get(RESULTS_READ).is_some_and(|v| !readable(v)) {
        state.remove(RESULTS_READ);
    }
    for key in ["sessions", COLLAPSED_HOSTS] {
        match state.get_mut(key) {
            Some(Value::Object(entries)) => entries.retain(|_, value| match key {
                COLLAPSED_HOSTS => value.is_boolean(),
                _ => value.is_string(),
            }),
            _ => {
                state.remove(key);
            }
        }
    }
}

impl Settings {
    /// Where the window state for the settings file `workspace` lives: the state folder for
    /// this user's own settings, and beside any other (`--config`), as `state.json` for a
    /// `workspace.json` and `<name>.state.json` for the rest.
    pub fn state_path_for(workspace: &Path) -> PathBuf {
        if workspace == Self::path() {
            return crate::platform::dirs::state().join("state.json");
        }
        let stem = workspace.file_stem().unwrap_or_default().to_string_lossy();
        if workspace
            .file_name()
            .is_some_and(|name| name == "workspace.json")
        {
            workspace.with_file_name("state.json")
        } else {
            workspace.with_file_name(format!("{stem}.state.json"))
        }
    }

    /// The window state as this process has it now.
    pub fn restore_state(&self) -> RestoreState {
        RestoreState {
            last_host: self.last_host.clone(),
            sessions: self.sessions.clone().into_iter().collect(),
            collapsed_hosts: self
                .hosts
                .iter()
                .filter(|host| host.collapsed)
                .map(|host| (host.endpoint.clone(), true))
                .collect(),
            sidebar_width: self.sidebar_width,
            sidebar_open: self.sidebar_open,
            window_size: self.window_size,
            last_workspace: self.last_workspace.clone(),
            results_read: self.results_read.clone(),
        }
    }

    /// Lays `state.json` over the values an older `workspace.json` gave, and writes nothing.
    /// `legacy` says the settings file still holds some of those.
    pub(super) fn read_state(&mut self, path: &Path, legacy: bool) -> Result<()> {
        let mut read = read_or_warn(path).map(|object| Read {
            path,
            object,
            found: BTreeSet::new(),
        });
        if let Some(read) = &mut read {
            self.overlay(read);
        }
        self.sidebar_width = self.sidebar_width.clamp(200., 360.);
        let known: HashSet<&str> = self.workspaces.iter().map(|ws| ws.id.as_str()).collect();
        if self
            .last_workspace
            .as_deref()
            .is_some_and(|id| !known.contains(id))
        {
            self.last_workspace = None;
        }
        let mut base = self.restore_state().to_object()?;
        let every = base.len();
        // With no file, the old values are the baseline: another window that writes the file
        // first keeps its own changes when this one saves.
        if let Some(read) = &read {
            base.retain(|key, _| read.found.contains(key.as_str()));
        }
        self.migrated_legacy_state = legacy && (read.is_none() || base.len() < every);
        self.state_base = SettingsBaseline(Some(base));
        Ok(())
    }

    fn overlay(&mut self, read: &mut Read) {
        if let Some(value) = read.take("last_host") {
            self.last_host = value;
        }
        if let Some(value) = read.take("sessions") {
            self.sessions = value;
        }
        if let Some(folded) = read.take::<BTreeMap<String, bool>>(COLLAPSED_HOSTS) {
            for host in &mut self.hosts {
                host.collapsed = folded.get(&host.endpoint) == Some(&true);
            }
        }
        if let Some(value) = read.take("sidebar_width") {
            self.sidebar_width = value;
        }
        if let Some(value) = read.take("sidebar_open") {
            self.sidebar_open = value;
        }
        if let Some(value) = read.take("window_size") {
            self.window_size = value;
        }
        if let Some(LastWorkspace(value)) = read.take("last_workspace") {
            self.last_workspace = value;
        }
        if let Some(value) = read.take(RESULTS_READ) {
            self.results_read = value;
        }
    }

    /// Whether the window state differs from what this process last read or wrote.
    fn restore_state_changed(&self) -> bool {
        match (&self.state_base.0, self.restore_state().to_object()) {
            (Some(base), Ok(now)) => *base != now,
            _ => true,
        }
    }

    /// Whether `workspace.json` could lose a value `state.json` does not have yet, or this
    /// window has state to write. A first launch opens the sidebar, and once there is a settings
    /// file, a missing `state.json` would mean a closed one.
    fn state_needs_saving(&self, path: &Path) -> bool {
        self.restore_state_changed()
            || (self.fresh_install && !path.exists())
            || (self.migrated_legacy_state
                && !matches!(read_object(path), Ok(Some(disk)) if holds_every_key(&disk)))
    }

    /// Writes the window state that changed in this process over what `state.json` holds now,
    /// as [`Self::save_merged`] does for the preferences, and never touches `workspace.json`.
    pub fn save_state_merged(&mut self, path: &Path) -> Result<()> {
        let next = self.restore_state().to_object()?;
        write_locked(path, || {
            let disk = match (&self.state_base.0, read_object(path)?) {
                (Some(base), Some(mut disk)) => {
                    drop_unreadable_entries(&mut disk);
                    // Whole, and before the merge, which would write only what changed here
                    // for a key the file lacks. No window ever leaves one out.
                    for (key, value) in &next {
                        if !disk.contains_key(key) {
                            disk.insert(key.clone(), value.clone());
                        }
                    }
                    merge_object(&mut disk, base, &next);
                    disk
                }
                _ => next.clone(),
            };
            Ok(serde_json::to_vec_pretty(&disk)?)
        })
        .with_context(|| format!("Unable to save {}", path.display()))?;
        self.state_base = SettingsBaseline(Some(next));
        self.migrated_legacy_state = false;
        Ok(())
    }

    /// [`Self::save_merged`] with the window state at `state_path`. The state goes first, so
    /// the old values leave `workspace.json` only once `state.json` has them; when it cannot
    /// be written and they are still needed, `workspace.json` is left as it is.
    pub fn save_merged_with_state(&mut self, path: &Path, state_path: &Path) -> Result<()> {
        let state = if self.state_needs_saving(state_path) {
            self.save_state_merged(state_path)
        } else {
            Ok(())
        };
        if state.is_err() && self.migrated_legacy_state {
            return state;
        }
        self.save_preferences_merged(path)?;
        state
    }

    /// Takes these keys' current values as already saved, for values a launch derived rather
    /// than ones the person chose. A key `state.json` did not have stays unsaved.
    pub fn rebase_state(&mut self, keys: &[&str]) -> Result<()> {
        let now = self.restore_state().to_object()?;
        if let Some(base) = &mut self.state_base.0 {
            for key in keys {
                if let (Some(old), Some(value)) = (base.get_mut(*key), now.get(*key)) {
                    *old = value.clone();
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const E1: &str = "unix:///run/rex-one.sock";
    const E2: &str = "unix:///run/rex-two.sock";

    /// A settings folder and a state folder apart, as on Linux.
    struct Folders {
        _dir: tempfile::TempDir,
        config: PathBuf,
        state: PathBuf,
    }

    impl Folders {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let config = dir.path().join("config/workspace.json");
            std::fs::create_dir(config.parent().unwrap()).unwrap();
            Self {
                state: dir.path().join("state/rex-rune/state.json"),
                config,
                _dir: dir,
            }
        }

        /// With the `workspace.json` 0.23.1 wrote, and keys no version knows.
        fn legacy() -> Self {
            let folders = Self::new();
            folders.write_config(&json!({
                "hosts": [
                    {"label": "one", "endpoint": E1, "collapsed": false, "from_later": 1},
                    {"label": "two", "endpoint": E2, "collapsed": true},
                ],
                "last_host": E2,
                "sessions": {E1: "a", E2: "b"},
                "sidebar_width": 300.0,
                "sidebar_open": true,
                "window_size": [1100.0, 750.0],
                "workspaces": [{"id": "w", "name": "Work"}],
                "last_workspace": "w",
                "ui_scale": 1.2,
                "from_the_future": {"x": 1},
            }));
            folders
        }

        fn write_config(&self, value: &Value) {
            std::fs::write(&self.config, serde_json::to_vec(value).unwrap()).unwrap();
        }

        fn write_state(&self, bytes: impl AsRef<[u8]>) {
            std::fs::create_dir_all(self.state.parent().unwrap()).unwrap();
            std::fs::write(&self.state, bytes).unwrap();
        }

        fn load(&self) -> Settings {
            Settings::load_with_state(&self.config, &self.state).unwrap()
        }

        fn config_bytes(&self) -> Vec<u8> {
            std::fs::read(&self.config).unwrap()
        }

        fn state(&self) -> Value {
            serde_json::from_slice(&std::fs::read(&self.state).unwrap()).unwrap()
        }
    }

    fn legacy_state() -> Value {
        json!({
            "last_host": E2,
            "sessions": {E1: "a", E2: "b"},
            "collapsed_hosts": {E2: true},
            "sidebar_width": 300.0,
            "sidebar_open": true,
            "window_size": [1100.0, 750.0],
            "last_workspace": "w",
            "results_read": {},
        })
    }

    fn as_json(settings: &Settings) -> Value {
        Value::Object(settings.restore_state().to_object().unwrap())
    }

    #[test]
    fn the_state_file_is_in_the_state_folder_or_beside_a_separate_settings_file() {
        assert_eq!(
            Settings::state_path_for(&Settings::path()),
            crate::platform::dirs::state().join("state.json")
        );
        for (settings, state) in [
            ("elsewhere/workspace.json", "elsewhere/state.json"),
            ("elsewhere/work.json", "elsewhere/work.state.json"),
            ("elsewhere/state.json", "elsewhere/state.state.json"),
            ("elsewhere/plain", "elsewhere/plain.state.json"),
            ("work.json", "work.state.json"),
        ] {
            assert_eq!(
                Settings::state_path_for(Path::new(settings)),
                Path::new(state)
            );
        }
    }

    #[test]
    fn an_older_files_window_state_is_used_and_no_launch_writes_either_file() {
        let folders = Folders::legacy();
        let before = folders.config_bytes();
        let mut settings = folders.load();
        assert_eq!(as_json(&settings), legacy_state());
        // What `Workspace::new` derives at launch is not a change.
        settings.sidebar_width = 299.;
        settings
            .rebase_state(&["last_host", "sidebar_width", "sidebar_open"])
            .unwrap();
        assert!(!settings.restore_state_changed());
        assert_eq!(folders.config_bytes(), before);
        assert!(!folders.state.exists());
        assert!(!folders.state.parent().unwrap().exists());
    }

    #[test]
    fn saving_window_state_migrates_all_of_it_and_leaves_the_settings_file_alone() {
        let folders = Folders::legacy();
        let before = folders.config_bytes();
        let mut settings = folders.load();
        settings.sessions.insert(E1.into(), "c".into());
        settings.save_state_merged(&folders.state).unwrap();
        let mut expected = legacy_state();
        expected["sessions"][E1] = json!("c");
        assert_eq!(folders.state(), expected);
        assert_eq!(folders.config_bytes(), before);
        // The old values are still in the settings file, and no longer win.
        assert_eq!(as_json(&folders.load()), expected);
    }

    #[test]
    fn saving_a_preference_moves_the_state_first_and_keeps_unknown_keys() {
        let folders = Folders::legacy();
        let mut settings = folders.load();
        settings.ui_scale = 1.3;
        settings
            .save_merged_with_state(&folders.config, &folders.state)
            .unwrap();
        assert_eq!(folders.state(), legacy_state());
        let saved: Value = serde_json::from_slice(&folders.config_bytes()).unwrap();
        for key in MOVED {
            assert!(saved.get(key).is_none(), "{key} left the settings file");
        }
        assert_eq!(saved["ui_scale"], 1.3);
        assert_eq!(saved["from_the_future"], json!({"x": 1}));
        assert_eq!(
            saved["hosts"],
            json!([
                {"label": "one", "endpoint": E1, "from_later": 1},
                {"label": "two", "endpoint": E2},
            ])
        );
        assert_eq!(saved["workspaces"], json!([{"id": "w", "name": "Work"}]));
        assert_eq!(as_json(&folders.load()), legacy_state());
    }

    #[test]
    fn a_state_that_cannot_be_written_never_costs_the_old_values() {
        let folders = Folders::legacy();
        let before = folders.config_bytes();
        // A file where the state folder goes.
        let blocker = folders.state.parent().unwrap().parent().unwrap();
        std::fs::write(blocker, b"in the way").unwrap();
        let mut settings = folders.load();
        settings.ui_scale = 1.3;
        settings
            .save_merged_with_state(&folders.config, &folders.state)
            .unwrap_err();
        assert_eq!(folders.config_bytes(), before);

        std::fs::remove_file(blocker).unwrap();
        settings
            .save_merged_with_state(&folders.config, &folders.state)
            .unwrap();
        assert_eq!(folders.state(), legacy_state());
        assert_eq!(folders.load().ui_scale, 1.3);
    }

    #[test]
    fn a_preference_is_saved_even_when_new_window_state_is_not() {
        let folders = Folders::new();
        folders.write_config(&json!({"ui_scale": 1.2}));
        std::fs::create_dir_all(&folders.state).unwrap();
        let mut settings = folders.load();
        settings.ui_scale = 1.3;
        settings.sidebar_open = true;
        settings
            .save_merged_with_state(&folders.config, &folders.state)
            .unwrap_err();
        assert_eq!(folders.load().ui_scale, 1.3);
    }

    #[test]
    fn a_state_that_says_nothing_is_open_does_not_bring_old_values_back() {
        let folders = Folders::legacy();
        let empty = json!({
            "last_host": null,
            "sessions": {},
            "collapsed_hosts": {},
            "sidebar_width": 236.0,
            "sidebar_open": false,
            "window_size": null,
            "last_workspace": null,
            "results_read": {},
        });
        folders.write_state(empty.to_string());
        let mut settings = folders.load();
        assert_eq!(as_json(&settings), empty);
        // And this version always says so.
        settings.save_state_merged(&folders.state).unwrap();
        assert_eq!(folders.state(), empty);
    }

    #[test]
    fn keys_a_state_file_lacks_come_from_the_settings_file_until_saved() {
        let folders = Folders::legacy();
        folders.write_state(r#"{"sidebar_open": false, "from_the_future": 7}"#);
        let mut settings = folders.load();
        let mut expected = legacy_state();
        expected["sidebar_open"] = json!(false);
        assert_eq!(as_json(&settings), expected);
        // A launch's rebase does not count a missing key as saved.
        settings
            .rebase_state(&["last_host", "sidebar_width", "sidebar_open"])
            .unwrap();
        settings.ui_scale = 1.3;
        settings
            .save_merged_with_state(&folders.config, &folders.state)
            .unwrap();
        expected["from_the_future"] = json!(7);
        assert_eq!(folders.state(), expected);
    }

    #[test]
    fn a_broken_state_file_never_stops_a_launch() {
        for broken in ["{not json", "", "[1]", "null"] {
            let folders = Folders::legacy();
            folders.write_state(broken);
            let mut settings = folders.load();
            assert_eq!(as_json(&settings), legacy_state(), "{broken:?}");
            // The old values reach a good file before the settings file loses them.
            settings.ui_scale = 1.3;
            settings
                .save_merged_with_state(&folders.config, &folders.state)
                .unwrap();
            assert_eq!(folders.state(), legacy_state(), "{broken:?}");
        }
        // One bad value costs only itself, and the next save repairs it.
        let folders = Folders::legacy();
        folders.write_state(
            json!({"sidebar_width": "wide", "sidebar_open": false, "window_size": [1.0]})
                .to_string(),
        );
        let mut settings = folders.load();
        let mut expected = legacy_state();
        expected["sidebar_open"] = json!(false);
        assert_eq!(as_json(&settings), expected);
        settings.save_state_merged(&folders.state).unwrap();
        assert_eq!(folders.state(), expected);
        // A folder in its place cannot be read either.
        let folders = Folders::legacy();
        std::fs::create_dir_all(&folders.state).unwrap();
        assert_eq!(as_json(&folders.load()), legacy_state());
    }

    #[test]
    fn unreadable_entries_leave_the_state_file_at_the_next_save_of_either_kind() {
        const E3: &str = "ssh://elsewhere";
        for (broken, elsewhere) in [
            (
                json!({"sessions": {"bad": 123}, "collapsed_hosts": {"bad": "yes"}}),
                false,
            ),
            // Entries beside a bad one that can be read stay.
            (
                json!({"sessions": {"bad": null, E3: "c"},
                       "collapsed_hosts": {"bad": 1, E3: true}}),
                true,
            ),
            (json!({"sessions": 5, "collapsed_hosts": [E1]}), false),
        ] {
            let mut expected = legacy_state();
            if elsewhere {
                expected["sessions"][E3] = json!("c");
                expected["collapsed_hosts"][E3] = json!(true);
            }
            for preference in [false, true] {
                let folders = Folders::legacy();
                folders.write_state(broken.to_string());
                let mut settings = folders.load();
                assert_eq!(as_json(&settings), legacy_state(), "{broken}");
                if preference {
                    settings.ui_scale = 1.3;
                    settings
                        .save_merged_with_state(&folders.config, &folders.state)
                        .unwrap();
                } else {
                    settings.save_state_merged(&folders.state).unwrap();
                }
                assert_eq!(folders.state(), expected, "{broken}");
                let again = folders.load();
                assert_eq!(
                    again.restore_state().sessions,
                    serde_json::from_value(expected["sessions"].clone()).unwrap()
                );
                assert!(!again.hosts[0].collapsed && again.hosts[1].collapsed);
            }
        }
    }

    #[test]
    fn a_partial_state_file_made_after_launch_is_filled_before_the_old_values_go() {
        for partial in ["{}", r#"{"sidebar_open": false}"#, r#"{"sessions": 5}"#] {
            for switched in [false, true] {
                let folders = Folders::legacy();
                let mut settings = folders.load();
                folders.write_state(partial);
                let mut expected = legacy_state();
                if partial.contains("sidebar_open") {
                    expected["sidebar_open"] = json!(false);
                }
                // A change to one session must not cost the others.
                if switched {
                    settings.sessions.insert(E1.into(), "c".into());
                    expected["sessions"][E1] = json!("c");
                }
                settings.ui_scale = 1.3;
                settings
                    .save_merged_with_state(&folders.config, &folders.state)
                    .unwrap();
                assert_eq!(folders.state(), expected, "{partial}");
                let saved: Value = serde_json::from_slice(&folders.config_bytes()).unwrap();
                assert!(!holds_moved(saved.as_object().unwrap()));
                assert_eq!(as_json(&folders.load()), expected, "{partial}");
            }
        }
    }

    #[test]
    fn values_are_held_to_what_this_version_can_show() {
        let folders = Folders::legacy();
        folders.write_state(
            json!({"sidebar_width": 9000.0, "last_workspace": "gone",
                   "collapsed_hosts": {E1: true, "ssh://elsewhere": true}})
            .to_string(),
        );
        let mut settings = folders.load();
        assert_eq!(settings.sidebar_width, 360.);
        assert_eq!(settings.last_workspace, None);
        assert!(settings.hosts[0].collapsed && !settings.hosts[1].collapsed);
        // A host this settings file does not list stays folded for the one that does.
        settings.hosts[0].collapsed = false;
        settings.save_state_merged(&folders.state).unwrap();
        assert_eq!(
            folders.state()["collapsed_hosts"],
            json!({"ssh://elsewhere": true})
        );
    }

    #[test]
    fn results_read_survive_a_launch_and_two_windows_keep_each_others() {
        let folders = Folders::legacy();
        let read = |settings: &mut Settings, pane: &str| {
            let host = settings.results_read.entry(E1.into()).or_default();
            host.insert(pane.into(), "10:00".into());
            settings.save_state_merged(&folders.state).unwrap();
        };
        let (mut a, mut b) = (folders.load(), folders.load());
        read(&mut a, "x");
        read(&mut b, "y");
        assert_eq!(folders.load().results_read[E1].len(), 2);
        // What this version can't read doesn't stay in the way.
        let mut broken = folders.state();
        broken["results_read"] = json!({E1: ["x"]});
        folders.write_state(broken.to_string());
        let mut c = folders.load();
        assert!(c.results_read.is_empty());
        read(&mut c, "z");
        assert_eq!(folders.state()["results_read"], json!({E1: {"z": "10:00"}}));
    }

    #[test]
    fn windows_sharing_a_state_file_keep_each_others_changes() {
        let folders = Folders::legacy();
        // Both launched before the first save made the file.
        let (mut a, mut b) = (folders.load(), folders.load());
        a.hosts[0].collapsed = true;
        a.sessions.insert(E1.into(), "from-a".into());
        a.save_state_merged(&folders.state).unwrap();
        b.hosts[1].collapsed = false;
        b.sessions.insert(E2.into(), "from-b".into());
        b.sidebar_open = false;
        b.save_state_merged(&folders.state).unwrap();
        let state = folders.state();
        assert_eq!(state["collapsed_hosts"], json!({E1: true}));
        assert_eq!(state["sessions"], json!({E1: "from-a", E2: "from-b"}));
        assert_eq!(state["sidebar_open"], false);
        // A window that changed nothing since undoes nothing.
        a.ui_scale = 1.4;
        a.save_merged_with_state(&folders.config, &folders.state)
            .unwrap();
        assert_eq!(folders.state(), state);
    }

    #[test]
    fn concurrent_state_saves_keep_every_windows_change() {
        let folders = Folders::legacy();
        let before = folders.config_bytes();
        let windows: Vec<Settings> = (0..8).map(|_| folders.load()).collect();
        std::thread::scope(|scope| {
            for (index, mut window) in windows.into_iter().enumerate() {
                let state = &folders.state;
                scope.spawn(move || {
                    window
                        .sessions
                        .insert(format!("unix:///host-{index}"), format!("s{index}"));
                    window.save_state_merged(state).unwrap();
                });
            }
        });
        let saved = folders.state();
        for index in 0..8 {
            assert_eq!(
                saved["sessions"][format!("unix:///host-{index}")],
                format!("s{index}")
            );
        }
        assert_eq!(folders.config_bytes(), before);
        let left = std::fs::read_dir(folders.state.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .count();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_font_size_converted_at_launch_keeps_the_window_state() {
        let folders = Folders::legacy();
        let mut old: Value = serde_json::from_slice(&folders.config_bytes()).unwrap();
        old["font_size"] = json!(16);
        folders.write_config(&old);
        let settings = Settings::load_for(&folders.config, &folders.state, true).unwrap();
        assert_eq!(settings.font_size, 12.);
        assert_eq!(folders.state(), legacy_state());
        assert_eq!(as_json(&folders.load()), legacy_state());
    }
}
