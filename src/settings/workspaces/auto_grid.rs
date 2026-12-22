//! A saved Auto Grid layout.
use super::*;

pub(super) fn default_auto_grid_cap() -> u8 {
    AutoGridCap::Four.as_u8()
}

pub fn normalize_auto_grid_cap(cap: u8) -> u8 {
    AutoGridCap::from_u8(cap)
        .unwrap_or_else(|| AutoGridCap::for_count(cap as usize))
        .as_u8()
}

impl SavedLayout {
    pub fn auto_grid_cap(&self) -> Option<AutoGridCap> {
        match self {
            Self::AutoGrid { cap, .. } => Some(
                AutoGridCap::from_u8(*cap).unwrap_or_else(|| AutoGridCap::for_count(*cap as usize)),
            ),
            Self::Split { .. } | Self::Slot(_) => None,
        }
    }
}

/// Whether `value` is a layout tree this version understands (as opposed to a future-schema
/// layout object, which `SavedSlot`'s all-default serde impl would otherwise misread as vacant).
pub(super) fn is_known_slot_value(value: &Value) -> bool {
    let Value::Object(obj) = value else {
        return false;
    };
    if obj.is_empty() {
        return true;
    }
    obj.get("endpoint").and_then(Value::as_str).is_some()
        && obj.get("session").and_then(Value::as_str).is_some()
        && obj
            .get("window")
            .is_none_or(|w| w.is_null() || w.is_string())
        && obj.get("label").is_none_or(Value::is_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn auto_grid_layouts_round_trip_and_preserve_backwards_compatibility() {
        let grid = SavedLayout::AutoGrid {
            cap: 6,
            slots: (0..6)
                .map(|i| SavedSlot {
                    endpoint: "a".into(),
                    session: format!("s{i}"),
                    window: Some("w".into()),
                    label: format!("Work {i}"),
                })
                .collect(),
        };
        let value = serde_json::to_value(&grid).unwrap();
        assert_eq!(value["cap"], 6);
        assert_eq!(value["slots"].as_array().unwrap().len(), 6);
        assert_eq!(serde_json::from_value::<SavedLayout>(value).unwrap(), grid);
        // Old 1..4 SlotTree JSON loads unchanged.
        let legacy: SavedLayout = serde_json::from_value(json!({
            "split": "right",
            "ratio": 0.5,
            "first": {"endpoint": "a", "session": "s0"},
            "second": {"endpoint": "b", "session": "s1"}
        }))
        .unwrap();
        assert!(matches!(legacy, SavedLayout::Split { .. }));
        assert_eq!(legacy.auto_grid_cap(), None);

        let endpoints: HashSet<&str> = ["a"].into();
        let cleaned = clean_layout(grid.clone(), &endpoints).unwrap();
        assert_eq!(cleaned.slots().len(), 6);
        assert_eq!(cleaned.auto_grid_cap(), Some(AutoGridCap::Six));

        let mut disk: Map<String, Value> = serde_json::from_value(json!({
            "workspaces": [
                {
                    "id": "ag",
                    "name": "Grid",
                    "layout": {
                        "cap": 4,
                        "extra": "keep",
                        "slots": [
                            {"endpoint": "a", "session": "s0", "tag": 1},
                            {"endpoint": "gone", "session": "s1"},
                            {"endpoint": "a", "session": "s2"}
                        ]
                    }
                }
            ]
        }))
        .unwrap();
        normalize_disk(&mut disk, &endpoints);
        assert_eq!(disk["workspaces"][0]["layout"]["extra"], "keep");
        assert_eq!(
            disk["workspaces"][0]["layout"]["slots"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(disk["workspaces"][0]["layout"]["slots"][0]["tag"], 1);
    }
}
