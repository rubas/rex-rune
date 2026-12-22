//! Our tests beside those of `bindings_integration_tests.rs`.
use super::*;

fn navigation_sessions(rx: &flume::Receiver<HostCommand>) -> Vec<String> {
    rx.try_iter()
        .filter_map(|c| match c {
            HostCommand::Navigate { session, .. } => Some(session),
            _ => None,
        })
        .collect()
}

fn across_sessions(active: &str) -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = tabbed_workspace(active);
    ws.hosts[0]
        .model
        .sessions
        .extend([session("other"), session("last")]);
    let size = (1024., 700.);
    let mut rt = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        on_key: Some(crate::app::input::on_window_key),
        ..AppSpec::new("Rex", size, placeholder, view)
    })
    .init(move || ws)
    .on_modifiers(crate::app::terminal_list::modifiers)
    .headless_runtime(size, Env::new(true, 1.));
    rt.frame(0.);
    (rt, rx)
}

#[test]
fn control_tab_dispatches_only_the_last_step_on_control_release() {
    for (start, backwards, target) in [("split", false, "last"), ("single", true, "other")] {
        let (mut rt, rx) = across_sessions(start);
        let mut tab = ctrl(Key::Tab);
        tab.mods.shift = backwards;
        key(&mut rt, Code::Tab, tab.clone(), true, false);
        key(&mut rt, Code::Tab, tab.clone(), true, true);
        if !backwards {
            key(&mut rt, Code::Tab, tab, false, false);
        }
        // Let go of Shift without letting go of Control.
        rt.physical_input(PhysicalInput::Modifiers(ctrl(Key::Tab).mods));
        rt.frame(0.);
        assert!(navigation_sessions(&rx).is_empty());
        let pending = rt.state.navigation.pending.as_ref().unwrap();
        let at = pending.dispatch_at.unwrap();

        rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
        rt.frame(0.);
        assert_eq!(navigation_sessions(&rx), [target]);
        if backwards {
            let released = KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            };
            key(&mut rt, Code::Tab, released, false, false);
        }
        rt.update(|s, tx| assert!(!s.poll_navigation(at, tx)));
        assert!(navigation_sessions(&rx).is_empty());
    }
}

#[test]
fn control_release_ignores_cancelled_and_unrelated_steps() {
    for replace in [false, true] {
        let (mut rt, rx) = across_sessions("split");
        key(&mut rt, Code::Tab, ctrl(Key::Tab), true, false);
        rt.update(|s, tx| {
            assert!(s.navigation.pending.is_some());
            s.navigation.cancel();
            if replace {
                s.cycle_tab(1, tx);
            }
        });
        rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
        rt.frame(0.);
        assert!(navigation_sessions(&rx).is_empty());
        assert_eq!(rt.state.navigation.pending.is_some(), replace);
    }
}

#[test]
fn plain_terminal_keys_wait_for_output_to_rebuild_the_view() {
    let (mut ws, _host) = tabbed_workspace("single");
    let (sender, sent) = flume::unbounded();
    pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = polled_runtime(ws);
    rt.check_live_only(false);
    // Let the initial tab reveal finish before counting key-triggered rebuilds.
    for _ in 0..8 {
        rt.frame(1. / 60.);
    }
    let x = Key::Text("x".into());
    let before = rt.present_view_commits();
    hold(&mut rt, Code::KeyX, &x);
    assert_eq!(sent_keys(&sent).len(), 3);
    assert_eq!(rt.present_view_commits(), before);

    // A failed send has to show the notice without any output to wake us.
    drop(sent);
    key(&mut rt, Code::KeyX, plain(x), true, false);
    assert!(
        element_text(&rt, "toasts")
            .iter()
            .any(|text| text.starts_with("Input not sent"))
    );
}

/// Ctrl and a digit go to a row the list by state numbers; without that list they are the
/// terminal's.
#[test]
fn ctrl_and_a_digit_reach_the_terminal_unless_the_list_by_state_shows() {
    let (mut ws, _rx) = tabbed_workspace("single");
    let (sender, sent) = flume::unbounded();
    live_terminal(&mut ws, "block:a", &sender);
    let mut rt = runtime(ws);
    let tap = |rt: &mut Runtime<Workspace>| {
        for down in [true, false] {
            key(rt, Code::Digit1, ctrl(Key::Command('1')), down, false);
        }
    };
    assert!(!rt.state.by_state());
    tap(&mut rt);
    let keys = sent_keys(&sent);
    assert_eq!(keys.len(), 2, "{keys:?}");
    for (payload, edge) in keys.iter().zip(["press", "release"]) {
        assert_eq!(payload["action"], edge);
        assert_eq!(payload["mods"], "ctrl");
    }
    rt.update(|s, _| s.set_tab_position(rex_rune::settings::TabPosition::ByState));
    assert!(rt.state.by_state());
    tap(&mut rt);
    assert!(sent_keys(&sent).is_empty());
    std::fs::remove_file(&rt.state.settings_path).ok();
}
