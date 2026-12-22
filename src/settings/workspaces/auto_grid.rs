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

/// The grid's slots as a tree, for code that walks one.
pub(super) fn tree(
    slots: &[SavedSlot],
    start: u64,
    out: &mut Vec<(SlotId, SavedSlot)>,
) -> SlotTree {
    if slots.is_empty() {
        let id = SlotId(start + out.len() as u64);
        out.push((id, SavedSlot::default()));
        return SlotTree::Leaf(id);
    }
    let mut iter = slots.iter().map(|slot| {
        let id = SlotId(start + out.len() as u64);
        out.push((id, slot.clone()));
        id
    });
    let first = iter.next().expect("non-empty slots");
    let mut tree = SlotTree::Leaf(first);
    for id in iter {
        tree = SlotTree::Split {
            id: id.0,
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(tree),
            second: Box::new(SlotTree::Leaf(id)),
        };
    }
    tree
}

pub(super) fn append(cap: u8, mut slots: Vec<SavedSlot>, slot: SavedSlot) -> SavedLayout {
    slots.push(slot);
    let cap = normalize_auto_grid_cap(cap).max(AutoGridCap::for_count(slots.len()).as_u8());
    SavedLayout::AutoGrid { cap, slots }
}

pub(super) fn clean(
    cap: u8,
    slots: Vec<SavedSlot>,
    endpoints: &HashSet<&str>,
    seen: &mut HashSet<(String, String, Option<String>)>,
    count: &mut usize,
) -> Option<SavedLayout> {
    let cap = normalize_auto_grid_cap(cap);
    let mut kept = Vec::new();
    for slot in slots {
        if *count >= MAX_SLOTS {
            break;
        }
        if slot.is_vacant() {
            *count += 1;
            kept.push(SavedSlot::default());
        } else if endpoints.contains(slot.endpoint.as_str()) && seen.insert(slot.target()) {
            *count += 1;
            kept.push(slot);
        }
    }
    (!kept.is_empty()).then_some(SavedLayout::AutoGrid { cap, slots: kept })
}

pub(super) fn is_known(obj: &serde_json::Map<String, Value>) -> bool {
    let cap_ok = obj.get("cap").is_none_or(|c| c.as_u64().is_some());
    cap_ok
        && obj
            .get("slots")
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().all(is_known_slot_value))
}

pub(super) fn clean_value(
    mut obj: serde_json::Map<String, Value>,
    slots: Vec<Value>,
    endpoints: &HashSet<&str>,
    seen: &mut HashSet<(String, String, Option<String>)>,
    count: &mut usize,
    bound: &mut usize,
) -> Option<Value> {
    if let Some(cap) = obj.get("cap").and_then(Value::as_u64) {
        let norm = normalize_auto_grid_cap(cap.min(u8::MAX as u64) as u8);
        obj.insert("cap".into(), Value::from(norm));
    }
    let mut kept = Vec::new();
    for item in slots {
        if *count >= MAX_SLOTS {
            break;
        }
        if let Some(cleaned) = clean_layout_value(item, endpoints, seen, count, bound) {
            kept.push(cleaned);
        }
    }
    if kept.is_empty() {
        return None;
    }
    obj.insert("slots".into(), Value::Array(kept));
    Some(Value::Object(obj))
}

/// Whether `value` is a saved slot this version understands.
fn is_known_slot_value(value: &Value) -> bool {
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
