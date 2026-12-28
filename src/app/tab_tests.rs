//! Tab management: the tab menu on toolbar pills and sidebar rows, moving a tab within its
//! session's order, muting it on this client, closing the others and its default title.
use super::*;
use crate::app::{actions, tabs::TabAction};
use rex_rune::connection::activity::{DesktopNotice, ProgramState::*};
use serde_json::{Value, json};

fn tab(id: &str, label: &str) -> Value {
    json!({"window_id": id, "label": label, "focused_block_id": format!("block:{id}"),
        "layers": [{"kind": "tiled", "layout": {"block_id": format!("block:{id}")},
            "blocks": [{"block_id": format!("block:{id}")}]}]})
}

/// Host 0 connected on session "s" with one-pane tabs "a", "b" and "c" (labels "one", "two"
/// and "three"), showing `active`.
fn three_tabs(active: &str) -> (Workspace, flume::Receiver<HostCommand>) {
    let mut ws = workspace();
    let rx = capture_host(&mut ws, 0);
    let model = &mut ws.hosts[0].model;
    model.connected = true;
    model.sessions = vec![session("s")];
    model.selected = Some("s".into());
    model.views.insert(
        "s".into(),
        serde_json::from_value(json!({
            "revision": 1, "session_id": "s", "active_window_id": active,
            "windows": [tab("a", "one"), tab("b", "two"), tab("c", "three")]
        }))
        .expect("a view"),
    );
    (ws, rx)
}

fn order(ws: &Workspace, session: &str) -> Vec<String> {
    ws.hosts[0].model.views[session]
        .windows
        .iter()
        .filter_map(|w| w.window_id.clone())
        .collect()
}

/// What the server does with `session.move_window`: place the window just before another,
/// or at the end.
fn server_moves(ws: &mut Workspace, payload: &Value) {
    let windows = &mut ws.hosts[0]
        .model
        .views
        .get_mut(payload["session_id"].as_str().unwrap())
        .unwrap()
        .windows;
    let id = |w: &rexrs::api::session::Window| w.window_id.clone().unwrap();
    let from = windows
        .iter()
        .position(|w| id(w) == payload["window_id"])
        .expect("the window to move");
    let moved = windows.remove(from);
    let to = match payload["before_window_id"].as_str() {
        Some(before) => windows
            .iter()
            .position(|w| id(w) == before)
            .expect("the window to go before"),
        None => windows.len(),
    };
    windows.insert(to, moved);
}

fn labels(ws: &Workspace) -> Vec<(String, bool)> {
    ws.entries()
        .into_iter()
        .map(|e| (e.label, e.enabled))
        .collect()
}

fn choose(rt: &mut Runtime<Workspace>, label: &str) {
    let entry = rt
        .state
        .entries()
        .into_iter()
        .find(|e| e.label == label)
        .unwrap_or_else(|| panic!("no {label}"));
    assert!(entry.enabled, "{label} is disabled");
    rt.update(|s, tx| s.perform(entry.action.clone(), tx));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
}

#[test]
fn window_focus_loss_dismisses_context_menus_and_returns_keys_to_the_terminal() {
    let (mut ws, host) = three_tabs("a");
    let (sender, pty) = flume::unbounded();
    super::pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = runtime(ws);
    rt.window_focus(true);
    for key in ["tab:b", "identity", "grid:block:a"] {
        secondary_click(&mut rt, key);
        assert!(has(&rt, "menu-surface"), "{key}");
        press(&mut rt, Key::Down);
        rt.window_focus(false);
        rt.frame(1. / 60.);
        assert!(rt.state.panel.is_none(), "{key}");
        rt.window_focus(true);
        rt.frame(1. / 60.);
        assert!(!has(&rt, "menu-surface"), "{key}");
        assert!(!has(&rt, "tab-target:b"));
        assert!(!rt.state.tab_muted(0, "b"));
        assert!(requests(&host).is_empty());
        assert!(sent_keys(&pty).is_empty());
        press(&mut rt, Key::Enter);
        let keys = sent_keys(&pty);
        assert_eq!(keys.len(), 1, "{key}");
        assert_eq!(keys[0]["key"], "enter", "{key}");
        assert_eq!(keys[0]["action"], "press", "{key}");
    }
}

#[test]
fn window_focus_loss_keeps_a_rename_draft_confirmation_and_settings() {
    let (ws, host) = three_tabs("a");
    let mut rt = runtime(ws);
    rt.window_focus(true);
    let switch_apps = |rt: &mut Runtime<Workspace>| {
        rt.window_focus(false);
        rt.frame(1. / 60.);
        rt.window_focus(true);
        rt.frame(1. / 60.);
    };

    secondary_click(&mut rt, "tab:b");
    choose(&mut rt, "Rename…");
    press(&mut rt, Key::Text("x".into()));
    switch_apps(&mut rt);
    press(&mut rt, Key::Text("y".into()));
    assert_eq!(rt.state.panel.as_ref().unwrap().inputs[0].text, "xy");
    press(&mut rt, Key::Escape);

    secondary_click(&mut rt, "tab:b");
    choose(&mut rt, "Close…");
    switch_apps(&mut rt);
    assert!(matches!(
        rt.state.panel.as_ref().unwrap().kind,
        PanelKind::Confirm { .. }
    ));
    press(&mut rt, Key::Escape);
    assert!(requests(&host).is_empty());

    rt.update(|s, tx| s.perform(Intent::Settings, tx));
    switch_apps(&mut rt);
    assert!(matches!(
        rt.state.panel.as_ref().unwrap().kind,
        PanelKind::Settings
    ));
}

/// A menu from the keyboard closes the same way; one opened in a window that was not in
/// front stays through the click that brings the window forward.
#[test]
fn a_keyboard_menu_closes_on_focus_loss_and_a_menu_in_a_background_window_survives_the_raise() {
    let (mut ws, host) = three_tabs("a");
    let (sender, pty) = flume::unbounded();
    super::pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = runtime(ws);
    rt.window_focus(true);
    rt.update(|s, tx| {
        actions::run(s, "pane.actions", &Value::Null, tx);
    });
    rt.frame(1. / 60.);
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Pane)
    ));
    rt.window_focus(false);
    rt.frame(1. / 60.);
    assert!(rt.state.panel.is_none());

    // Still in the background: the right-click opens the menu, and neither a second report
    // of the same state nor the focus the click brings closes it.
    secondary_click(&mut rt, "tab:b");
    assert!(has(&rt, "menu-surface") && has(&rt, "tab-target:b"));
    rt.window_focus(false);
    rt.frame(1. / 60.);
    assert!(has(&rt, "menu-surface"));
    rt.window_focus(true);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(has(&rt, "menu-surface") && has(&rt, "tab-target:b"));
    assert!(sent_keys(&pty).is_empty());
    // The menu has the keys until it is answered.
    press(&mut rt, Key::Escape);
    assert!(rt.state.panel.is_none());
    assert!(sent_keys(&pty).is_empty());
    press(&mut rt, Key::Enter);
    assert_eq!(sent_keys(&pty).len(), 1);
    assert!(requests(&host).is_empty());
}

/// Closing a menu this way puts back what was there before it: a key mode keeps its name, and
/// the find bar keeps the keyboard.
#[test]
fn a_menu_closed_by_focus_loss_leaves_the_key_mode_as_it_was() {
    use rune::PhysicalKeyCode as Code;
    let (mut ws, host) = three_tabs("a");
    super::key_mode_tests::with_modes(&mut ws, false);
    let (sender, pty) = flume::unbounded();
    super::pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = runtime(ws);
    rt.window_focus(true);
    super::key_mode_tests::ctrl(&mut rt, Code::KeyR, 'r');
    rt.frame(1. / 60.);
    assert_eq!(rt.state.key_mode(), Some("resize"));
    secondary_click(&mut rt, "tab:b");
    assert!(has(&rt, "menu-surface"));
    assert_eq!(rt.state.key_mode(), Some("resize"));
    rt.window_focus(false);
    rt.frame(1. / 60.);
    rt.window_focus(true);
    rt.frame(1. / 60.);
    assert!(rt.state.panel.is_none());
    assert_eq!(rt.state.key_mode(), Some("resize"));
    press(&mut rt, Key::Text("q".into()));
    assert_eq!(
        rt.state.key_mode(),
        None,
        "the mode's own key still ends it"
    );
    assert!(sent_keys(&pty).is_empty());
    assert!(requests(&host).is_empty());
}

#[test]
fn a_menu_closed_by_focus_loss_leaves_the_keyboard_in_the_find_bar() {
    let (mut ws, host) = three_tabs("a");
    let (sender, pty) = flume::unbounded();
    super::pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = runtime(ws);
    rt.window_focus(true);
    ctrl_shift(&mut rt, 'f');
    let field = focused(&rt).expect("the find field");
    assert!(field.contains("search-field:block:a"));
    secondary_click(&mut rt, "tab:b");
    assert!(has(&rt, "menu-surface"));
    let during = focused(&rt);
    rt.window_focus(false);
    rt.frame(1. / 60.);
    rt.window_focus(true);
    rt.frame(1. / 60.);
    assert!(rt.state.panel.is_none());
    assert_eq!(focused(&rt), during);
    assert_eq!(during.as_ref(), Some(&field));
    press(&mut rt, Key::Text("x".into()));
    assert!(sent_keys(&pty).is_empty(), "the find bar took the letter");
    assert!(requests(&host).is_empty());
}

/// #375: a menu opened by right-clicking a tab, a session row, a host row or a pane leaves the
/// keyboard in the find bar. It is on top, so the first Escape closes it and the find bar keeps
/// its text and the keyboard; only the next Escape closes the find bar.
#[test]
fn escape_closes_a_right_click_menu_before_the_find_bar() {
    let (mut ws, host) = three_tabs("a");
    ws.sidebar.toggle();
    let (sender, pty) = flume::unbounded();
    super::pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = runtime(ws);
    rt.window_focus(true);
    rt.frame(1. / 60.);
    let key = rt.state.term_key("block:a");
    let query = |rt: &Runtime<Workspace>| {
        rt.state.terminals[&key]
            .search
            .as_ref()
            .map(|field| field.text.clone())
    };
    ctrl_shift(&mut rt, 'f');
    for c in ["n", "e"] {
        press(&mut rt, Key::Text(c.into()));
    }
    let field = focused(&rt).expect("the find field");
    assert!(field.contains("search-field:block:a"), "{field}");
    assert_eq!(query(&rt).as_deref(), Some("ne"));
    type Is = fn(&PanelKind) -> bool;
    let menus: [(&str, Is); 4] = [
        ("tab:b", |k| matches!(k, PanelKind::Window)),
        ("session:0:s", |k| matches!(k, PanelKind::Session)),
        ("host:0", |k| matches!(k, PanelKind::Host(0))),
        ("grid:block:a", |k| matches!(k, PanelKind::Pane)),
    ];
    for (target, is) in menus {
        secondary_click(&mut rt, target);
        assert!(
            rt.state.panel.as_ref().is_some_and(|p| is(&p.kind)),
            "right-clicking {target} opens its menu"
        );
        assert!(has(&rt, "menu-surface"), "{target}");
        assert_eq!(focused(&rt).as_ref(), Some(&field), "{target}");

        press(&mut rt, Key::Escape);
        assert!(rt.state.panel.is_none(), "Escape closes the {target} menu");
        assert_eq!(query(&rt).as_deref(), Some("ne"), "{target}");
        assert!(has(&rt, "search:block:a"), "the find bar stays: {target}");
        assert_eq!(
            focused(&rt).as_ref(),
            Some(&field),
            "the find bar keeps the keyboard: {target}"
        );
    }
    // Still the find bar's: a letter goes into its field, not to the program.
    press(&mut rt, Key::Text("w".into()));
    assert_eq!(query(&rt).as_deref(), Some("new"));

    press(&mut rt, Key::Escape);
    assert_eq!(query(&rt), None, "the second Escape closes the find bar");
    assert!(!has(&rt, "search:block:a"));
    assert_eq!(focused(&rt), None, "the terminal has the keyboard again");
    assert!(sent_keys(&pty).is_empty(), "no Escape reached the program");
    assert!(requests(&host).is_empty());
}

/// #375: a held Escape closes the right-click menu and nothing under it; its repeats do not go
/// on to close the find bar.
#[test]
fn a_held_escape_closes_only_the_right_click_menu() {
    use rune::{PhysicalInput, PhysicalKeyCode as Code};
    let (mut ws, host) = three_tabs("a");
    let (sender, pty) = flume::unbounded();
    super::pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = runtime(ws);
    rt.window_focus(true);
    rt.frame(1. / 60.);
    ctrl_shift(&mut rt, 'f');
    press(&mut rt, Key::Text("n".into()));
    let field = focused(&rt).expect("the find field");
    secondary_click(&mut rt, "tab:b");
    assert!(rt.state.panel.as_ref().is_some_and(|p| p.is_context_menu()));
    let escape = |rt: &mut Runtime<Workspace>, pressed: bool, repeat: bool| {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: Code::Escape,
                mods: Mods::default(),
                pressed,
                repeat,
                text: None,
                consumed_mods: Mods::default(),
            },
            KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            },
            None,
        );
        rt.frame(1. / 60.);
    };
    escape(&mut rt, true, false);
    assert!(rt.state.panel.is_none());
    for _ in 0..3 {
        escape(&mut rt, true, true);
    }
    escape(&mut rt, false, false);
    assert!(
        has(&rt, "search:block:a"),
        "the repeats left the find bar open"
    );
    assert_eq!(focused(&rt).as_ref(), Some(&field));

    // A fresh press is a second Escape.
    escape(&mut rt, true, false);
    escape(&mut rt, false, false);
    assert!(!has(&rt, "search:block:a"));
    assert!(sent_keys(&pty).is_empty());
    assert!(requests(&host).is_empty());
}

#[test]
fn a_tab_without_snooze_offers_only_rename_and_close() {
    let (ws, rx) = three_tabs("a");
    let mut rt = runtime(ws);
    secondary_click(&mut rt, "tab:b");
    let panel = rt.state.panel.as_ref().expect("a tab menu");
    assert!(matches!(panel.kind, PanelKind::Window));
    assert_eq!(panel.title, "two");
    assert_eq!(
        labels(&rt.state),
        ["Rename…", "Close…"].map(|l| (l.to_owned(), true))
    );
    assert!(has(&rt, "tab-target:b"));
    // A second right-click changes the target without first dismissing the menu.
    secondary_click(&mut rt, "tab:a");
    assert!(has(&rt, "tab-target:a"));
    assert!(!has(&rt, "tab-target:b"));
    assert_eq!(rt.state.panel.as_ref().unwrap().title, "one");
    press(&mut rt, Key::Escape);
    assert!(rt.state.panel.is_none());
    assert!(!has(&rt, "tab-target:a"));
    assert!(requests(&rx).is_empty());

    // The local mute command still works on an offline tab.
    rt.update(|s, _| s.hosts[0].model.connected = false);
    rt.frame(1. / 60.);
    secondary_click(&mut rt, "tab:a");
    assert_eq!(rt.state.panel.as_ref().unwrap().title, "one · Offline");
    assert!(labels(&rt.state).iter().all(|(_, enabled)| !enabled));
    press(&mut rt, Key::Escape);
    rt.update(|s, _| s.picker(false));
    choose(&mut rt, "Mute tab");
    assert!(rt.state.tab_muted(0, "a"));
    rt.update(|s, _| s.picker(false));
    choose(&mut rt, "Unmute tab");
    assert!(!rt.state.tab_muted(0, "a"));
    // So does its link, which only Commands offers.
    rt.update(|s, _| s.picker(false));
    choose(&mut rt, "Copy tab link");
    assert!(
        rt.state
            .notices
            .iter()
            .any(|n| n.text == "Copied tab link to clipboard.")
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn moving_a_tab_asks_the_server_for_its_new_place_in_the_order() {
    let (mut ws, rx) = three_tabs("b");
    let mut tx = rune::Tx::default();
    let mut step = |ws: &mut Workspace, id: &str, action: TabAction| {
        let target = ws.current_tab(id).expect("a tab");
        ws.perform(Intent::Window(target, action), &mut tx);
        let sent = requests(&rx);
        for (method, session, payload) in &sent {
            assert_eq!(
                (method.as_str(), session.as_str()),
                ("session.move_window", "s")
            );
            server_moves(ws, payload);
        }
        sent.into_iter().map(|r| r.2).collect::<Vec<_>>()
    };
    // Left goes before the tab on its left.
    let sent = step(&mut ws, "b", TabAction::MoveLeft);
    assert_eq!(
        sent,
        [json!({"session_id":"s","window_id":"b","before_window_id":"a"})]
    );
    assert_eq!(order(&ws, "s"), ["b", "a", "c"]);
    // Right goes before the tab after its right neighbour.
    let sent = step(&mut ws, "b", TabAction::MoveRight);
    assert_eq!(
        sent,
        [json!({"session_id":"s","window_id":"b","before_window_id":"c"})]
    );
    assert_eq!(order(&ws, "s"), ["a", "b", "c"]);
    // Right from the next-to-last place names no tab: to the end.
    let sent = step(&mut ws, "b", TabAction::MoveRight);
    assert_eq!(sent, [json!({"session_id":"s","window_id":"b"})]);
    assert_eq!(order(&ws, "s"), ["a", "c", "b"]);
    // At the ends nothing is asked.
    assert!(step(&mut ws, "b", TabAction::MoveRight).is_empty());
    assert!(step(&mut ws, "a", TabAction::MoveLeft).is_empty());
    assert_eq!(order(&ws, "s"), ["a", "c", "b"]);
    // The order, focus and active tab stay the server's: nothing else was sent.
    assert_eq!(
        ws.model().view().unwrap().active_window_id.as_deref(),
        Some("b")
    );
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn ctrl_shift_page_keys_move_the_tab_on_screen() {
    let (ws, rx) = three_tabs("b");
    let mut rt = runtime(ws);
    for (key, expected) in [
        (
            Key::PageUp,
            json!({"session_id":"s","window_id":"b","before_window_id":"a"}),
        ),
        (Key::PageDown, json!({"session_id":"s","window_id":"b"})),
    ] {
        rt.key(KeyEvent {
            key,
            mods: Mods {
                ctrl: true,
                shift: true,
                ..Mods::default()
            },
        });
        rt.frame(1. / 60.);
        let sent = requests(&rx);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].0, "session.move_window");
        assert_eq!(sent[0].2, expected);
    }
    // The named action takes a direction and nothing else.
    let spec = actions::find("client.tab.move").unwrap();
    assert!(spec.accepts(&json!({"direction":"left"})));
    for bad in [
        Value::Null,
        json!({}),
        json!({"direction":"up"}),
        json!({"direction":"left","window_id":"a"}),
    ] {
        assert!(!spec.accepts(&bad), "{bad}");
    }
    for name in ["client.tab.move", "client.tab.close_others"] {
        assert!(
            matches!(
                actions::find(name).unwrap().remote(),
                actions::Remote::Never(_)
            ),
            "{name} is never remote"
        );
    }
    assert_eq!(
        actions::find("client.tab.mute").unwrap().remote(),
        actions::Remote::TabState
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn a_muted_tab_shows_no_word_and_sends_no_notification() {
    let (ws, _rx) = three_tabs("a");
    let mut rt = runtime(ws);
    rt.update(|s, _| s.track_activity(0));
    let mute = |rt: &mut Runtime<Workspace>| {
        rt.update(|s, tx| {
            let target = s.current_tab("b").unwrap();
            s.perform(Intent::Window(target, TabAction::Mute), tx);
        });
        rt.frame(1. / 60.);
    };
    mute(&mut rt);
    assert!(rt.state.tab_muted(0, "b") && !rt.state.tab_muted(0, "c"));
    assert!(has(&rt, "tab-muted:b") && !has(&rt, "tab-muted:c"));

    // Trouble in the muted tab and in another one.
    rt.update(|s, _| {
        set_activity(s, "block:b", &[("", record(Blocked, true))]);
        set_activity(s, "block:c", &[("", record(Blocked, true))]);
    });
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(!has(&rt, "tab-word:b"), "a muted tab shows no word");
    assert!(has(&rt, "tab-word:c"), "other tabs keep theirs");
    let notified: Vec<_> = rt
        .state
        .outbox
        .iter()
        .map(|n| n.target.as_ref().unwrap().window.clone().unwrap())
        .collect();
    assert_eq!(notified, ["c"], "only the other tab notified");

    // What a muted tab's program asks to say is not passed on either.
    let notice = |block: &str| DesktopNotice {
        session: "s".into(),
        block: block.into(),
        title: String::new(),
        body: "Build finished".into(),
    };
    rt.update(|s, _| s.deliver_program_notices(0, vec![notice("block:b"), notice("block:c")]));
    assert_eq!(rt.state.outbox.len(), 2);
    assert_eq!(
        rt.state.outbox[1]
            .target
            .as_ref()
            .unwrap()
            .window
            .as_deref(),
        Some("c")
    );

    // Finishing while muted latches nothing to show later; a bell neither.
    rt.update(|s, _| {
        set_activity(s, "block:b", &[]);
        s.ring_bells(0, vec![("s".into(), "block:b".into())]);
    });
    assert_eq!(rt.state.outbox.len(), 2);

    mute(&mut rt);
    assert!(!rt.state.tab_muted(0, "b"));
    assert!(!has(&rt, "tab-muted:b"));
    assert!(
        !has(&rt, "tab-word:b"),
        "what happened while muted is not news afterwards"
    );
    rt.update(|s, _| set_activity(s, "block:b", &[("", record(Error, true))]));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(has(&rt, "tab-word:b"));
    assert_eq!(rt.state.outbox.len(), 3);
    assert_eq!(
        rt.state.outbox[2]
            .target
            .as_ref()
            .unwrap()
            .window
            .as_deref(),
        Some("b")
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn muted_tabs_are_saved_until_they_close_and_old_settings_still_load() {
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert!(old.muted_tabs.is_empty());
    assert!(
        !serde_json::to_string(&old).unwrap().contains("muted_tabs"),
        "nothing is written until a tab is muted"
    );

    let (mut ws, _rx) = three_tabs("a");
    let mut tx = rune::Tx::default();
    for id in ["b", "c"] {
        let target = ws.current_tab(id).unwrap();
        ws.perform(Intent::Window(target, TabAction::Mute), &mut tx);
    }
    let again = relaunch(&ws);
    assert!(again.tab_muted(0, "b") && again.tab_muted(0, "c") && !again.tab_muted(0, "a"));

    // A view that no longer lists the tab means it closed; an unloaded view says nothing.
    let view = ws.hosts[0].model.views.remove("s").unwrap();
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_muted(0, "b") && ws.tab_muted(0, "c"));
    ws.hosts[0].model.views.insert("s".into(), view);
    ws.hosts[0]
        .model
        .views
        .get_mut("s")
        .unwrap()
        .windows
        .retain(|w| w.window_id.as_deref() != Some("b"));
    ws.sync_tabs(0, &mut tx);
    assert!(!ws.tab_muted(0, "b") && ws.tab_muted(0, "c"));
    let saved = Settings::load(&ws.settings_path).unwrap();
    assert_eq!(saved.muted_tabs.len(), 1);
    assert_eq!(saved.muted_tabs[0].window, "c");
    assert_eq!(saved.muted_tabs[0].session, "s");
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn a_muted_tab_is_forgotten_when_its_session_ends() {
    let (mut ws, _rx) = three_tabs("a");
    let mut tx = rune::Tx::default();
    let target = ws.current_tab("b").unwrap();
    ws.perform(Intent::Window(target, TabAction::Mute), &mut tx);

    // Offline, the host's list says nothing: a reconnect must not wipe what was muted.
    let (sessions, view) = {
        let model = &mut ws.hosts[0].model;
        model.connected = false;
        (
            std::mem::take(&mut model.sessions),
            model.views.remove("s").unwrap(),
        )
    };
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_muted(0, "b"));

    // Connected with the session still listed and its view not loaded: still nothing.
    ws.hosts[0].model.connected = true;
    ws.hosts[0].model.sessions = sessions;
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_muted(0, "b"));

    // The session ended, which drops its view with it, so only the list can say so.
    drop(view);
    ws.hosts[0].model.sessions.clear();
    ws.sync_tabs(0, &mut tx);
    assert!(!ws.tab_muted(0, "b"));
    assert!(ws.settings.muted_tabs.is_empty());
    assert!(
        Settings::load(&ws.settings_path)
            .unwrap()
            .muted_tabs
            .is_empty()
    );
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn close_other_tabs_asks_once_and_closes_only_the_tabs_it_named() {
    let (mut ws, rx) = three_tabs("b");
    ws.picker(false);
    let mut rt = runtime(ws);
    choose(&mut rt, "Close other tabs…");
    let panel = rt.state.panel.as_ref().expect("a confirmation");
    assert_eq!(panel.title, "Close 2 other tabs?");
    let PanelKind::Confirm { description, .. } = &panel.kind else {
        panic!("not a confirmation");
    };
    assert_eq!(
        description,
        "Ends every program in the 2 other tabs of s-label on test-0; two stays open. Closing the app itself leaves programs running."
    );
    assert!(has(&rt, "tab-target:b"), "the tab that stays is outlined");
    assert!(
        focused(&rt).is_some_and(|path| path.ends_with("cancel-close")),
        "Keep running is the default"
    );
    assert!(requests(&rx).is_empty(), "nothing closes before the answer");

    // Meanwhile one named tab closes and a new one opens: only the other named tab closes.
    rt.update(|s, _| {
        let windows = &mut s.hosts[0].model.views.get_mut("s").unwrap().windows;
        windows.retain(|w| w.window_id.as_deref() != Some("a"));
        windows.push(serde_json::from_value(tab("d", "four")).unwrap());
    });
    click(&mut rt, "confirm-close");
    assert!(rt.state.panel.is_none());
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.close_window");
    assert_eq!(sent[0].2, json!({"session_id":"s","window_id":"c"}));

    // Keep running closes nothing; the named action asks about the tab on screen.
    rt.update(|s, tx| {
        s.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .active_window_id = Some("d".into());
        assert!(actions::run(s, "client.tab.close_others", &Value::Null, tx));
    });
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert_eq!(
        rt.state.panel.as_ref().unwrap().title,
        "Close 2 other tabs?"
    );
    press(&mut rt, Key::Enter);
    assert!(rt.state.panel.is_none());
    assert!(requests(&rx).is_empty());

    // One other tab reads as one; a lone tab is not asked about at all.
    rt.update(|s, tx| {
        s.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .windows
            .truncate(2);
        let target = s.current_tab("b").unwrap();
        s.perform(Intent::Window(target, TabAction::CloseOthers), tx);
    });
    assert_eq!(
        rt.state.panel.as_ref().unwrap().title,
        "Close the other tab?"
    );
    rt.update(|s, tx| {
        s.close_panel(tx);
        s.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .windows
            .truncate(1);
        let target = s.current_tab("b").unwrap();
        s.perform(Intent::Window(target, TabAction::CloseOthers), tx);
    });
    assert!(rt.state.panel.is_none());
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn never_closes_the_tab_menu_target_and_still_asks_for_an_uncached_tab() {
    let (mut ws, rx) = three_tabs("a");
    ws.settings.interface.close_confirm = rex_rune::settings::interface::CloseConfirm::Never;
    let mut rt = runtime(ws);
    secondary_click(&mut rt, "tab:b");
    choose(&mut rt, "Close…");
    assert!(rt.state.panel.is_none());
    assert_eq!(
        requests(&rx),
        [(
            "session.close_window".into(),
            "s".into(),
            json!({"session_id":"s","window_id":"b"})
        )]
    );

    rt.update(|s, _| {
        s.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .active_window_id = Some("b".into());
        s.picker(false);
    });
    choose(&mut rt, "Close other tabs…");
    assert!(rt.state.panel.is_none());
    assert_eq!(
        requests(&rx),
        ["a", "c"].map(|id| (
            "session.close_window".into(),
            "s".into(),
            json!({"session_id":"s","window_id":id})
        ))
    );

    rt.update(|s, tx| s.perform(Intent::CloseWindow("uncached".into()), tx));
    assert!(matches!(
        &rt.state.panel.as_ref().unwrap().kind,
        PanelKind::Confirm { method, payload, .. }
            if method == "session.close_window" && payload == &json!({"window_id":"uncached"})
    ));
    assert!(rx.is_empty());
}

#[test]
fn closing_a_tab_names_it_and_a_tab_that_closed_leaves_its_panel() {
    let (ws, rx) = three_tabs("a");
    let mut rt = runtime(ws);
    secondary_click(&mut rt, "tab:c");
    choose(&mut rt, "Close…");
    let panel = rt.state.panel.as_ref().expect("a confirmation");
    assert_eq!(panel.title, "Close three?");
    assert!(
        matches!(&panel.kind, PanelKind::Confirm { method, payload, description }
            if method == "session.close_window" && payload["window_id"] == "c"
                && description.contains("on test-0"))
    );
    // The tab closes elsewhere while the question is open.
    rt.update(|s, tx| {
        s.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .windows
            .retain(|w| w.window_id.as_deref() != Some("c"));
        s.sync_tabs(0, tx);
    });
    assert!(rt.state.panel.is_none());
    assert!(
        rt.state
            .notices
            .iter()
            .any(|n| n.text == "That tab is no longer available.")
    );
    assert!(requests(&rx).is_empty());
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn a_named_tab_can_go_back_to_its_default_title() {
    let (ws, rx) = three_tabs("a");
    let mut rt = runtime(ws);
    secondary_click(&mut rt, "tab:b");
    choose(&mut rt, "Rename…");
    let panel = rt.state.panel.as_ref().expect("the rename form");
    assert!(matches!(&panel.kind, PanelKind::Form(Form::RenameWindow(id)) if id == "b"));
    assert_eq!(panel.inputs[0].text, "two");
    assert!(has(&rt, "default-title"));
    click(&mut rt, "default-title");
    assert!(rt.state.panel.is_none());
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.set_window_label");
    assert_eq!(
        sent[0].2,
        json!({"session_id":"s","window_id":"b","label":""}),
        "an empty label restores the server's default"
    );

    // A tab that already shows its program's title has nothing to go back to: neither the
    // label this client gives new tabs nor the server's own default.
    for label in [
        rex_rune::connection::DEFAULT_TAB_LABEL.to_owned(),
        "Window 9dcd0a4c".to_owned(),
    ] {
        rt.update(|s, tx| {
            let window = &mut s.hosts[0].model.views.get_mut("s").unwrap().windows[1];
            window.window_id = Some("window:01a1aa89-4009-757a-a7b9-1ce89dcd0a4c".into());
            window.label = Some(label.clone());
            s.perform(Intent::RenameWindow(window_id(s, 1)), tx);
        });
        for _ in 0..4 {
            rt.frame(1. / 60.);
        }
        assert!(matches!(
            rt.state.panel.as_ref().unwrap().kind,
            PanelKind::Form(Form::RenameWindow(_))
        ));
        assert!(!has(&rt, "default-title"), "{label}");
        press(&mut rt, Key::Escape);
    }

    // Saving a name still names the tab.
    rt.update(|s, tx| s.perform(Intent::RenameWindow("a".into()), tx));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    rt.update(|s, _| s.edit_input(0).text = " build ".into());
    click(&mut rt, "save-form");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].2,
        json!({"session_id":"s","window_id":"a","label":"build"})
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

fn window_id(ws: &Workspace, index: usize) -> String {
    ws.hosts[0].model.views["s"].windows[index]
        .window_id
        .clone()
        .unwrap()
}

#[test]
fn the_rename_form_opens_with_the_tabs_whole_name_selected() {
    let (ws, rx) = three_tabs("a");
    let mut rt = runtime(ws);
    secondary_click(&mut rt, "tab:b");
    choose(&mut rt, "Rename…");
    // Settle a few frames: the runtime syncs the field's focus each commit, and the selection
    // must survive that.
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    let name = rt.state.panel.as_ref().expect("the rename form").inputs[0].clone();
    assert_eq!(name.text, "two");
    assert_eq!(
        (name.anchor, name.focus),
        (0, 3),
        "the whole name is selected, so typing replaces it"
    );

    // The first key typed replaces the name rather than appending to it.
    press(&mut rt, Key::Text("x".into()));
    let edited = rt.state.panel.as_ref().unwrap().inputs[0].clone();
    assert_eq!(edited.text, "x", "typing over the selection replaces it");
    assert_eq!((edited.anchor, edited.focus), (1, 1), "the caret follows");

    click(&mut rt, "save-form");
    let sent = requests(&rx);
    assert_eq!(
        sent[0].2,
        json!({"session_id":"s","window_id":"b","label":"x"})
    );
}

/// Run by itself with REX_TEST_SNAP_DIR to see the form as it opens; REX_M28_MINIMUM=1
/// selects 640×480 instead of 1024×700.
#[test]
fn rename_tab_selected_draw() {
    let Some(mut camera) = super::pane_verb_tests::Camera::new() else {
        return;
    };
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let (ws, _rx) = three_tabs("b");
    let size = if std::env::var_os("REX_M28_MINIMUM").is_some() {
        (640., 480.)
    } else {
        (1024., 700.)
    };
    let mut rt = Runtime::with_text(
        ws,
        view,
        size,
        Env::new(true, 1.),
        rune::text::TextSystem::new(fonts.files, fonts.families),
    );
    rt.on_key = Some(crate::app::input::on_key);
    for _ in 0..8 {
        rt.frame(1. / 60.);
    }
    // The tab on screen, as Commands and a double-click open it: at 640 pt its pill can be
    // scrolled out of the strip.
    rt.update(|s, tx| s.perform(Intent::RenameWindow("b".into()), tx));
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    camera.snap(&mut rt, "rename-tab-selected");
}

#[test]
fn sidebar_tab_rows_open_the_same_menu_for_their_own_session() {
    let (ws, rx) = sidebar_tabs_workspace();
    let mut rt = runtime(ws);
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    requests(&rx);
    let row = "sidebar-tab:0:other:other-second";
    secondary_click(&mut rt, row);
    let panel = rt.state.panel.as_ref().expect("a tab menu");
    assert!(matches!(panel.kind, PanelKind::Window));
    assert_eq!(panel.title, "other-label · dev");
    assert_eq!(
        labels(&rt.state),
        ["Rename…", "Close…"].map(|l| (l.to_owned(), true))
    );
    assert!(has(&rt, "tab-target:other-second"));
    assert!(
        rt.state.entries().iter().all(|e| e.detail.is_empty()),
        "shortcuts act on the session on screen, so another session's tab shows none"
    );

    // Every action names the row's session, not the one on screen.
    choose(&mut rt, "Rename…");
    rt.update(|s, _| s.edit_input(0).text = "logs".into());
    click(&mut rt, "save-form");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].2,
        json!({"session_id":"other","window_id":"other-second","label":"logs"})
    );

    secondary_click(&mut rt, row);
    choose(&mut rt, "Close…");
    assert_eq!(rt.state.panel.as_ref().unwrap().title, "Close dev?");
    click(&mut rt, "confirm-close");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.close_window");
    assert_eq!(
        sent[0].2,
        json!({"session_id":"other","window_id":"other-second"})
    );

    assert_eq!(
        rt.state.model().selected.as_deref(),
        Some("s"),
        "none of it switched sessions"
    );

    // A middle-click asks to close the row's tab; a double-click renames it.
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("sidebar-tab:0:other:other-first"))
        .unwrap()
        .rect;
    let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
    rt.button_down(x, y, rune::PointerButton::Middle);
    rt.button_up(x, y, rune::PointerButton::Middle);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    let panel = rt.state.panel.as_ref().expect("a close confirmation");
    assert!(
        matches!(&panel.kind, PanelKind::Confirm { method, payload, .. }
            if method == "session.close_window" && payload["window_id"] == "other-first")
    );
    assert_eq!(
        panel.tab.as_ref().map(|t| t.session.as_str()),
        Some("other")
    );
    assert!(requests(&rx).is_empty(), "a middle-click doesn't switch");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn commands_lists_the_tab_actions_for_the_tab_on_screen() {
    let (mut ws, rx) = three_tabs("c");
    ws.picker(false);
    let rows = labels(&ws);
    for (label, enabled) in [
        ("Mute tab", true),
        ("Move tab left", true),
        ("Move tab right", false),
        ("Close other tabs…", true),
    ] {
        assert!(
            rows.contains(&(label.to_owned(), enabled)),
            "{label}: {rows:?}"
        );
    }
    let action = ws
        .entries()
        .into_iter()
        .find(|e| e.label == "Move tab left")
        .unwrap()
        .action;
    ws.perform(action, &mut rune::Tx::default());
    assert!(ws.panel.is_none());
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].2,
        json!({"session_id":"s","window_id":"c","before_window_id":"b"})
    );
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn a_host_with_no_session_on_screen_draws_no_tab_track() {
    // No session chosen: an empty track would be a sliver of chip beside the identity.
    let mut rt = runtime(workspace());
    assert!(!has(&rt, "tab-track"));
    assert!(has(&rt, "identity"));
    std::fs::remove_file(&rt.state.settings_path).ok();

    let (ws, _rx) = three_tabs("a");
    rt = runtime(ws);
    assert!(has(&rt, "tab-track") && has(&rt, "tab:a"));
    // The session's view goes (its session ended): the track goes with its tabs.
    rt.update(|s, _| {
        s.hosts[0].model.views.clear();
    });
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(!has(&rt, "tab-track"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_sidebar_footer_counts_one_session_in_the_singular() {
    let count = |rt: &Runtime<Workspace>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-session-count"))
            .and_then(|e| e.text)
            .expect("the footer's count")
    };
    let (mut ws, _rx) = three_tabs("a");
    ws.sidebar.toggle();
    let mut rt = runtime(ws);
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    assert_eq!(count(&rt), "1 session");
    rt.update(|s, _| s.hosts[0].model.sessions.push(session("t")));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert_eq!(count(&rt), "2 sessions");
    rt.update(|s, _| s.hosts[0].model.sessions.clear());
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert_eq!(count(&rt), "0 sessions");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn mute_tab_schema_local_targeting_and_shortcuts_titles() {
    let spec = actions::find("client.tab.mute").expect("client.tab.mute");
    let max_id = "w".repeat(128);
    let over_id = "w".repeat(129);
    let unicode_ok = "é".repeat(128);
    let unicode_over = "é".repeat(129);
    for good in [
        Value::Null,
        json!({}),
        json!({"muted": true}),
        json!({"muted": false}),
        json!({"window_id": "a"}),
        json!({"window_id": "a", "muted": true}),
        json!({"window_id": "a", "session_id": "s"}),
        json!({"window_id": "a", "session_id": "s", "muted": false}),
        json!({"window_id": max_id, "session_id": max_id, "muted": true}),
        json!({"window_id": unicode_ok, "muted": true}),
    ] {
        assert!(spec.accepts(&good), "expected valid: {good}");
    }
    for bad in [
        json!(true),
        json!("a"),
        json!([]),
        json!({"extra": true}),
        json!({"window_id": "a", "extra": 1}),
        json!({"session_id": "s"}),
        json!({"session_id": "s", "muted": true}),
        json!({"window_id": ""}),
        json!({"window_id": "   "}),
        json!({"window_id": over_id}),
        json!({"window_id": unicode_over}),
        json!({"window_id": 123}),
        json!({"window_id": "a", "session_id": ""}),
        json!({"window_id": "a", "session_id": "  \t "}),
        json!({"window_id": "a", "session_id": over_id}),
        json!({"window_id": "a", "session_id": 42}),
        json!({"muted": "true"}),
        json!({"muted": null}),
    ] {
        assert!(!spec.accepts(&bad), "expected invalid: {bad}");
    }

    let (mut ws, _rx) = three_tabs("a");
    let mut tx = rune::Tx::default();
    // Explicit set on active tab.
    assert!(actions::run(
        &mut ws,
        "client.tab.mute",
        &json!({"muted": true}),
        &mut tx
    ));
    assert!(ws.tab_muted(0, "a"));
    // Repeating muted: true is a no-op (no toggle).
    assert!(actions::run(
        &mut ws,
        "client.tab.mute",
        &json!({"muted": true}),
        &mut tx
    ));
    assert!(ws.tab_muted(0, "a"));
    assert!(actions::run(
        &mut ws,
        "client.tab.mute",
        &json!({"muted": false}),
        &mut tx
    ));
    assert!(!ws.tab_muted(0, "a"));

    // Targeted toggle by window_id without muted leaves active tab untouched.
    assert!(actions::run(
        &mut ws,
        "client.tab.mute",
        &json!({"window_id": "c"}),
        &mut tx
    ));
    assert!(ws.tab_muted(0, "c") && !ws.tab_muted(0, "a"));
    assert!(actions::run(
        &mut ws,
        "client.tab.mute",
        &json!({"window_id": "c"}),
        &mut tx
    ));
    assert!(!ws.tab_muted(0, "c"));

    // Targeted explicit set with session_id.
    assert!(actions::run(
        &mut ws,
        "client.tab.mute",
        &json!({"window_id": "b", "session_id": "s", "muted": true}),
        &mut tx
    ));
    assert!(ws.tab_muted(0, "b"));

    // Settings -> Shortcuts keeps a single default row when unbound, and uses "Mute tab" /
    // "Unmute tab" titles for explicit boolean bindings.
    let default_rows: Vec<_> = ws
        .shortcut_rows()
        .into_iter()
        .filter(|r| r.action == "client.tab.mute")
        .collect();
    assert_eq!(default_rows.len(), 1);
    assert_eq!(default_rows[0].title, "Mute or unmute tab");
    assert!(default_rows[0].recordable);

    ws.settings.shortcut_file.overrides = rex_rune::keymap::Overrides::parse(&json!([
        {"keys": "ctrl+alt+m", "action": "client.tab.mute", "args": {"muted": true}},
        {"keys": "ctrl+alt+u", "action": "client.tab.mute", "args": {"muted": false}}
    ]));
    ws.local_keymap = actions::resolve(&ws.settings.shortcut_file.overrides);
    ws.keymap_generation += 1;
    let bound_titles: Vec<String> = ws
        .shortcut_rows()
        .into_iter()
        .filter(|r| r.action == "client.tab.mute")
        .map(|r| r.title)
        .collect();
    assert!(bound_titles.contains(&"Mute or unmute tab".to_owned()));
    assert!(bound_titles.contains(&"Mute tab".to_owned()));
    assert!(bound_titles.contains(&"Unmute tab".to_owned()));
}

#[test]
fn muted_limit_is_enforced_per_host_endpoint_without_cross_host_eviction() {
    let mut ws = workspace_hosts(2);
    for host in &mut ws.hosts {
        host.model.connected = true;
        host.model.sessions = vec![session("s")];
        host.model.selected = Some("s".into());
    }
    let host0_tabs: Vec<Value> = (0..5)
        .map(|i| tab(&format!("h0-{i}"), &format!("h0-{i}")))
        .collect();
    let host1_tabs: Vec<Value> = (0..260)
        .map(|i| tab(&format!("h1-{i}"), &format!("h1-{i}")))
        .collect();
    ws.hosts[0].model.views.insert(
        "s".into(),
        serde_json::from_value(json!({"revision": 1, "session_id": "s", "windows": host0_tabs}))
            .unwrap(),
    );
    ws.hosts[1].model.views.insert(
        "s".into(),
        serde_json::from_value(json!({"revision": 1, "session_id": "s", "windows": host1_tabs}))
            .unwrap(),
    );
    for i in 0..5 {
        let target = ws.tab_target(0, "s", &format!("h0-{i}")).unwrap();
        assert!(ws.set_tab_muted(&target, true));
    }
    for i in 0..260 {
        let target = ws.tab_target(1, "s", &format!("h1-{i}")).unwrap();
        assert!(ws.set_tab_muted(&target, true));
    }
    // Host 0 keeps every single muted tab.
    for i in 0..5 {
        assert!(
            ws.tab_muted(0, &format!("h0-{i}")),
            "host 0 tab {i} evicted"
        );
    }
    // Host 1 is capped at 256, evicting only its oldest 4 (h1-0..h1-3).
    for i in 0..4 {
        assert!(!ws.tab_muted(1, &format!("h1-{i}")));
    }
    for i in 4..260 {
        assert!(ws.tab_muted(1, &format!("h1-{i}")));
    }
}

#[test]
fn muting_closes_active_tab_notification_without_starting_worker_when_unnotified() {
    let (mut ws, _rx) = three_tabs("a");
    ws.track_activity(0);

    // Muting a tab that never notified sends no Seen command and leaves notifier unstarted.
    let target_c = ws.current_tab("c").unwrap();
    assert!(ws.set_tab_muted(&target_c, true));
    assert!(ws.notifier.is_none());
    assert!(ws.notification_outbox.commands.is_empty());
    assert!(ws.notification_outbox.closed.is_empty());

    // Tab b notifies while out of view; muting b closes that notification.
    set_activity(&mut ws, "block:b", &[("", record(Blocked, true))]);
    assert_eq!(ws.outbox.len(), 1);
    assert_eq!(ws.notification_outbox.sent.len(), 1);
    let sent_id = ws.notification_outbox.sent[0].2;
    assert!(ws.notification_outbox.closed.is_empty());
    let target_b = ws.current_tab("b").unwrap();
    assert!(ws.set_tab_muted(&target_b, true));
    assert_eq!(ws.notification_outbox.closed, [sent_id]);
    assert!(ws.notification_outbox.commands.iter().any(|c| matches!(
        c,
        crate::app::notify::Command::Seen(t) if t.window.as_deref() == Some("b")
    )));
    assert!(ws.notifier.is_none());
}

#[test]
fn muted_background_tab_survives_sync_and_relaunch_and_prunes_when_closed_or_ended() {
    let (mut ws, _rx) = three_tabs("a");
    ws.hosts[0].model.sessions.push(session("bg"));
    ws.hosts[0].model.views.insert(
        "bg".into(),
        serde_json::from_value(json!({
            "revision": 1,
            "session_id": "bg",
            "active_window_id": "bg-1",
            "windows": [tab("bg-1", "bg-one"), tab("bg-2", "bg-two")]
        }))
        .unwrap(),
    );
    ws.hosts[0].model.background_views.insert("bg".into());
    ws.settings.hosts[0].remote_control = true;

    let mut tx = rune::Tx::default();
    let target1 = ws.tab_target(0, "bg", "bg-1").unwrap();
    let target2 = ws.tab_target(0, "bg", "bg-2").unwrap();
    assert!(ws.set_tab_muted(&target1, true));
    assert!(ws.set_tab_muted(&target2, true));

    // Survives sync_tabs while open in background_views and survives disk relaunch.
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_muted(0, "bg-1") && ws.tab_muted(0, "bg-2"));
    let again = relaunch(&ws);
    assert!(again.tab_muted(0, "bg-1") && again.tab_muted(0, "bg-2"));

    // Closing bg-1 in the background view prunes only bg-1.
    ws.hosts[0]
        .model
        .views
        .get_mut("bg")
        .unwrap()
        .windows
        .retain(|w| w.window_id.as_deref() != Some("bg-1"));
    ws.sync_tabs(0, &mut tx);
    assert!(!ws.tab_muted(0, "bg-1") && ws.tab_muted(0, "bg-2"));

    // Ending session bg prunes bg-2 cleanly.
    ws.hosts[0].model.sessions.retain(|s| s.session_id != "bg");
    ws.hosts[0].model.views.remove("bg");
    ws.hosts[0].model.background_views.remove("bg");
    ws.sync_tabs(0, &mut tx);
    assert!(!ws.tab_muted(0, "bg-2"));
    assert!(
        Settings::load(&ws.settings_path)
            .unwrap()
            .muted_tabs
            .is_empty()
    );
}

#[test]
fn new_tab_cwd_setting_controls_tabs_while_splits_keep_inheriting() {
    use rex_rune::settings::terminal::NewTabCwd;

    let raw_requests = |rx: &flume::Receiver<HostCommand>| -> Vec<(String, String, Option<String>, serde_json::Value)> {
        rx.try_iter()
            .filter_map(|c| match c {
                HostCommand::Request { method, payload } => Some((
                    method,
                    payload["session_id"].as_str()?.to_owned(),
                    None,
                    payload,
                )),
                HostCommand::NewTerminal {
                    method,
                    payload,
                    cwd_from,
                } => Some((
                    method,
                    payload["session_id"].as_str()?.to_owned(),
                    Some(cwd_from),
                    payload,
                )),
                _ => None,
            })
            .collect()
    };

    // 1. Default Inherit mode preserves focused-pane cwd_from across all entry points.
    let (ws, rx) = three_tabs("b");
    let mut rt = runtime(ws);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }

    rt.update(|s, tx| {
        assert!(crate::app::actions::run(
            s,
            "client.tab.new",
            &Value::Null,
            tx
        ));
    });
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].2.as_deref(), Some("block:b"));
    assert!(sent[0].3["layout"]["block"]["options"].get("cwd").is_none());

    click(&mut rt, "new-tab");
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].2.as_deref(), Some("block:b"));

    // 2. Home mode omits cwd and cwd_from for client.tab.new and toolbar +,
    //    while pane splits still inherit cwd_from.
    rt.update(|s, tx| {
        s.settings.terminal.new_tab_cwd = NewTabCwd::Home;
        assert!(crate::app::actions::run(
            s,
            "client.tab.new",
            &Value::Null,
            tx
        ));
    });
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].2, None, "Home mode does not query source block");
    assert!(
        sent[0].3["layout"]["block"].get("options").is_none()
            || sent[0].3["layout"]["block"]["options"].get("cwd").is_none()
    );

    click(&mut rt, "new-tab");
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].2, None, "toolbar + follows Home mode");
    assert!(
        sent[0].3["layout"]["block"].get("options").is_none()
            || sent[0].3["layout"]["block"]["options"].get("cwd").is_none()
    );

    rt.update(|s, tx| {
        s.perform(Intent::Split(crate::app::splits::SplitWay::Right), tx);
    });
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_split");
    assert_eq!(
        sent[0].2.as_deref(),
        Some("block:b"),
        "splits keep inheriting cwd"
    );

    // 3. Custom mode sets layout.block.options.cwd for new tabs, handles blank/whitespace safely,
    //    and leaves splits inheriting.
    rt.update(|s, tx| {
        s.settings.terminal.new_tab_cwd = NewTabCwd::Custom;
        s.settings.terminal.new_tab_cwd_path = "  /srv/project  ".into();
        assert!(crate::app::actions::run(
            s,
            "client.tab.new",
            &Value::Null,
            tx
        ));
    });
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].2, None);
    assert_eq!(
        sent[0].3["layout"]["block"]["options"]["cwd"],
        "/srv/project"
    );

    click(&mut rt, "new-tab");
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].3["layout"]["block"]["options"]["cwd"],
        "/srv/project"
    );

    // Empty / whitespace custom path omits cwd cleanly (no broken payload).
    rt.update(|s, tx| {
        s.settings.terminal.new_tab_cwd_path = "   ".into();
        assert!(crate::app::actions::run(
            s,
            "client.tab.new",
            &Value::Null,
            tx
        ));
    });
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].2, None);
    assert!(
        sent[0].3["layout"]["block"].get("options").is_none()
            || sent[0].3["layout"]["block"]["options"].get("cwd").is_none()
    );

    rt.update(|s, tx| {
        s.perform(Intent::Split(crate::app::splits::SplitWay::Down), tx);
    });
    let sent = raw_requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.new_split");
    assert_eq!(
        sent[0].2.as_deref(),
        Some("block:b"),
        "splits ignore Custom tab cwd"
    );

    // 4. Optional cwd arg on client.tab.new overrides every setting mode.
    for mode in [NewTabCwd::Inherit, NewTabCwd::Home, NewTabCwd::Custom] {
        rt.update(|s, tx| {
            s.settings.terminal.new_tab_cwd = mode;
            s.settings.terminal.new_tab_cwd_path = "/srv/configured".into();
            assert!(crate::app::actions::run(
                s,
                "client.tab.new",
                &json!({"cwd": "/opt/override"}),
                tx
            ));
        });
        let sent = raw_requests(&rx);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "session.new_window");
        assert_eq!(sent[0].2, None);
        assert_eq!(
            sent[0].3["layout"]["block"]["options"]["cwd"],
            "/opt/override"
        );
    }
}
