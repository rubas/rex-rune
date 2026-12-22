//! Wire additions in Rex 1.1.0-preview.1 and preview.2: what a block presents, and when it can't.
use rexrs::api::{block_creator, session};
use serde_json::json;

#[test]
fn generated_for_revision_64() {
    assert_eq!(rexrs::api::API_REVISION, 64);
}

#[test]
fn a_block_can_list_its_ui_and_why_it_is_unavailable() {
    let block: session::LayerBlock = serde_json::from_value(json!({
        "block_id": "block:a", "creator_name": "demo.notes", "flavor": "demo.notes.list",
        "ui": ["terminal"], "host": "local", "drop": ["file"],
        "availability": {"state": "unavailable", "reason": "plugin_failed",
            "message": "the plugin failed to start", "retry_at": "2026-12-22T10:00:00Z"}
    }))
    .unwrap();
    assert_eq!(block.ui, ["terminal"]);
    assert_eq!(block.availability.unwrap().reason, "plugin_failed");
}

#[test]
fn a_block_of_an_older_server_or_without_ui_lists_none() {
    for block in [
        json!({"block_id": "block:a", "creator_name": "com.superlogical.terminal"}),
        json!({"block_id": "block:a", "creator_name": "com.superlogical.fs", "ui": null}),
    ] {
        let block: session::LayerBlock = serde_json::from_value(block).unwrap();
        assert!(block.ui.is_empty() && block.availability.is_none());
    }
}

#[test]
fn a_plugin_creator_lists_its_flavors() {
    let list: block_creator::ListResponse = serde_json::from_value(json!({"creators": [
        {"name": "demo.notes", "title": "Notes", "description": "", "plugin": "demo", "api": {},
         "flavors": [{"name": "list", "flavor": "demo.notes.list", "title": "Notes",
            "description": "", "ui": ["terminal"], "options_schema": true}]}
    ]}))
    .unwrap();
    let notes = &list.creators[0];
    assert_eq!(notes.plugin.as_deref(), Some("demo"));
    assert_eq!(notes.flavors[0].ui, ["terminal"]);
    assert_eq!(notes.flavors[0].options_schema, Some(true.into()));
}
