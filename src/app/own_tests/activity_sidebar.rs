//! Our tests beside those of `activity_sidebar_tests.rs`.
use super::*;

/// Activity stands where our list by state was, so what only that list shows does nothing.
#[test]
fn activity_keeps_the_hidden_list_by_state_out_of_keys_menus_and_closes() {
    let (ws, rx) = sample();
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    let label = |rt: &Runtime<Workspace>, key: &str| {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key));
        e.unwrap().label
    };
    assert_eq!(
        label(&rt, "session-search").as_deref(),
        Some("Find a terminal")
    );
    let target = rt.state.tab_target(0, "s", "idle").unwrap();
    let menu: Vec<_> = rt
        .state
        .tab_entries(&target)
        .into_iter()
        .map(|e| e.label)
        .collect();
    assert_eq!(menu, ["Rename…", "Close…"]);

    // The numbers and the neighbours belong to rows nobody sees.
    rt.update(|s, tx| {
        s.follow_screen(tx);
        s.goto_terminal(1, tx);
        s.goto_terminal(2, tx);
    });
    assert!(rt.state.navigation.pending.is_none());
    rt.update(|s, tx| {
        let view = s.hosts[0].model.views.get_mut("s").unwrap();
        view.windows
            .retain(|w| w.window_id.as_deref() != Some("front"));
        view.active_window_id = None;
        s.follow_screen(tx);
    });
    assert!(rt.state.navigation.pending.is_none());
    assert!(quiet(&rx[0]));
}

/// The rows stay known under Activity, for a close right after the list returns.
#[test]
fn a_close_right_after_activity_goes_to_the_next_row_of_the_list_by_state() {
    let (mut ws, _rx) = sample();
    let mut tx = rune::Tx::default();
    ws.follow_screen(&mut tx);
    ws.toggle_sidebar_activity(&mut tx);
    ws.terminal_list.tab = crate::app::list_tabs::ListTab::All;
    let rows = ws.shown_rows(Instant::now());
    let place = rows.iter().position(|r| r.window == "front").unwrap();
    let next = rows.get(place + 1).unwrap_or(&rows[place - 1]).clone();
    assert_ne!(next, rows[0]);
    let view = ws.hosts[0].model.views.get_mut("s").unwrap();
    view.windows
        .retain(|w| w.window_id.as_deref() != Some("front"));
    view.active_window_id = None;
    ws.follow_screen(&mut tx);
    let visit = &ws.navigation.pending.as_ref().unwrap().visit;
    assert_eq!(visit.window.as_ref(), Some(&next.window));
}

/// A split chosen in Activity wins over the text match whose tab is still on its way.
#[test]
fn a_split_click_ends_a_pending_text_match() {
    let (ws, _rx) = with_split(3);
    let host = ws.hosts[0].id;
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    rt.update(|s, tx| {
        s.show_text_match(
            crate::app::terminal_search::TextTarget {
                tab: crate::app::notify::NoteTarget {
                    host,
                    session: "s".into(),
                    window: Some("done".into()),
                },
                block: "done".into(),
                needle: "error".into(),
            },
            tx,
        )
    });
    assert!(rt.state.pending_find.is_some());
    let split = key(&rt.state, "split");
    click(&mut rt, &split);
    assert!(rt.state.navigation.awaiting_pane());
    assert!(rt.state.pending_find.is_none());
}

/// What a program says about itself beside its status, such as its repository, is no
/// report of its own in any state.
#[test]
fn facts_neither_list_a_pane_in_activity_nor_change_its_state() {
    let (mut ws, _rx) = sample();
    let activity = &mut ws.hosts[0].model.activity;
    for (block, id, state) in [
        ("front", "rex-rune/repo", ProgramState::Done),
        ("build", "rex-rune/opener", ProgramState::Error),
    ] {
        let mut fact = activity["done"][""].clone();
        fact.state = state;
        activity
            .entry(block.into())
            .or_default()
            .insert(id.into(), fact);
    }
    ws.track_activity(0);
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    assert!(!has(&rt, &key(&rt.state, "front")));
    assert!(!has(&rt, "activity-section:Error"));
    assert!(rect(&rt, "activity-section:Working")[1] < rect(&rt, &key(&rt.state, "build"))[1]);
}
