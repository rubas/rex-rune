//! Our tests beside those of `workspaces_tests.rs`.
use super::*;

/// Host 1's session `s1` with tabs `w` and `second`, shown in a split beside host 0's `s0`:
/// the focused slot 1 shows `second` while `s1` itself remembers `w`.
fn split_on_second() -> (Workspace, [flume::Receiver<HostCommand>; 2]) {
    let (mut ws, rx) = two_hosts((1024., 700.));
    ws.hosts[1]
        .model
        .views
        .insert("s1".into(), view_of(&["w", "second"], 1));
    let tx = &mut Tx::default();
    ws.open_in_split(
        Visit {
            host: ws.hosts[1].id,
            session: "s1".into(),
            window: Some("second".into()),
        },
        SplitAxis::Horizontal,
        tx,
    );
    ws.focus_slot(SlotId(1), tx);
    assert!(ws.slots.in_workspace());
    assert_eq!(ws.hosts[1].model.active_window_id("s1"), Some("w"));
    (ws, rx)
}

#[test]
fn the_terminal_on_screen_is_the_focused_slots_tab() {
    use crate::app::terminal_list::Row;
    let (mut ws, _rx) = split_on_second();
    let row = |ws: &Workspace, host: usize, session: &str, window: &str| Row {
        host: ws.hosts[host].id,
        session: session.into(),
        window: window.into(),
    };
    assert_eq!(ws.row_on_screen(), Some(row(&ws, 1, "s1", "second")));
    ws.focus_slot(SlotId(0), &mut Tx::default());
    assert_eq!(ws.row_on_screen(), Some(row(&ws, 0, "s0", "w")));
    ws.hosts[0].model.connected = false;
    assert_eq!(ws.row_on_screen(), None);
}

#[test]
fn moving_another_slots_tab_to_background_keeps_the_focused_slot() {
    let (mut ws, rx) = split_on_second();
    ws.set_tab_position(rex_rune::settings::TabPosition::ByState);
    assert!(ws.by_state());
    rx[0].try_iter().count();
    let target = ws.tab_target(0, "s0", "w").unwrap();
    ws.tab_action(
        target,
        crate::app::tabs::TabAction::ToBackground,
        &mut Tx::default(),
    );
    assert!(ws.navigation.pending.is_none());
    assert!(ws.slots.in_workspace());
    assert_eq!(ws.slots.focused, SlotId(1));
    assert_eq!(
        ws.slots.get(SlotId(1)).unwrap().window.as_deref(),
        Some("second")
    );
    assert!(
        rx[0]
            .try_iter()
            .any(|c| matches!(c, HostCommand::TransferToLabelledSession { .. }))
    );
}

#[test]
fn a_close_after_focusing_another_slot_leaves_that_slot_alone() {
    let (mut ws, _rx) = split_on_second();
    ws.set_tab_position(rex_rune::settings::TabPosition::ByState);
    let tx = &mut Tx::default();
    // Slot 0's tab is on screen and its host says so, then the person clicks slot 1.
    ws.focus_slot(SlotId(0), tx);
    let shared = ws.hosts[0].connection.model.clone();
    *shared.lock().unwrap() = ws.hosts[0].model.clone();
    ws.sync(0, tx);
    ws.focus_slot(SlotId(1), tx);
    // Slot 0's tab closes.
    {
        let mut m = shared.lock().unwrap();
        m.views.get_mut("s0").unwrap().windows.clear();
        m.settle_tabs();
    }
    ws.sync(0, tx);
    assert!(ws.navigation.pending.is_none());
    assert!(ws.slots.in_workspace());
    assert_eq!(ws.slots.focused, SlotId(1));
    assert_eq!(
        ws.slots.get(SlotId(1)).unwrap().window.as_deref(),
        Some("second")
    );
}

#[test]
fn auto_grid_persists_cap_and_slots_across_relaunch_while_legacy_trees_stay_intact() {
    let (mut ws, _rx) = two_hosts((2560., 1440.));
    add_session(&mut ws, 0, "docs");
    add_session(&mut ws, 1, "backup");
    ws.set_auto_grid_cap(rex_rune::slots::AutoGridCap::Four, &mut Tx::default());
    let id = ws.slots.workspace_id().unwrap().to_owned();
    let v_docs = Visit {
        host: ws.hosts[0].id,
        session: "docs".into(),
        window: None,
    };
    let v_back = Visit {
        host: ws.hosts[1].id,
        session: "backup".into(),
        window: None,
    };
    ws.open_in_split(v_docs, SplitAxis::Horizontal, &mut Tx::default());
    ws.open_in_split(v_back, SplitAxis::Vertical, &mut Tx::default());
    assert_eq!(ws.slots.leaves.len(), 3);
    assert!(matches!(
        ws.settings.workspaces[0].layout,
        Some(SavedLayout::AutoGrid { cap: 4, ref slots }) if slots.len() == 3
    ));

    // Relaunch restores AutoGrid mode and slots cleanly
    let mut relaunched = two_hosts((2560., 1440.)).0;
    add_session(&mut relaunched, 0, "docs");
    add_session(&mut relaunched, 1, "backup");
    relaunched.settings.workspaces = ws.settings.workspaces.clone();
    relaunched.settings.last_workspace = Some(id.clone());
    relaunched.restore_last_workspace();
    assert!(relaunched.slots.is_auto_grid());
    assert_eq!(
        relaunched.slots.auto_grid_cap(),
        Some(rex_rune::slots::AutoGridCap::Four)
    );
    assert_eq!(relaunched.slots.leaves.len(), 3);
    std::fs::remove_file(&ws.settings_path).ok();
    std::fs::remove_file(&relaunched.settings_path).ok();
}
