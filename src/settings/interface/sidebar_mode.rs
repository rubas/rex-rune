//! By state or Focus in the sidebar.
use super::*;

/// Whether the docked sidebar shows the status-first Focus Rail or the classic host tree.
/// Unknown future values safely keep the classic minimal tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarMode {
    Focus,
    #[default]
    #[serde(other)]
    Minimal,
}

impl SidebarMode {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use serde_json::json;

    #[test]
    fn sidebar_mode_defaults_unknown_partial_and_disk_roundtrip() {
        for value in [
            json!({}),
            json!({"interface": {}}),
            json!({"interface": {"sidebar_mode": "minimal"}}),
            json!({"interface": {"sidebar_mode": "future_mode"}}),
            json!({"interface": {"sidebar_mode": "Focus"}}),
        ] {
            let settings: Settings = serde_json::from_value(value).unwrap();
            assert_eq!(settings.interface.sidebar_mode, SidebarMode::Minimal);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        for (mode, serialized) in [
            (SidebarMode::Focus, Some("focus")),
            (SidebarMode::Minimal, None),
        ] {
            let mut settings = Settings::default();
            settings.interface.sidebar_mode = mode;
            settings.save(&path).unwrap();
            assert_eq!(Settings::load(&path).unwrap().interface, settings.interface);
            let disk: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                disk["interface"]
                    .get("sidebar_mode")
                    .and_then(|v| v.as_str()),
                serialized
            );
        }
    }
}
