//! The card that brings a closed tab, pane or session back, and its Escape.
use super::*;
use crate::app::tabs::TabAction;
use rex_rune::settings::interface::{CloseConfirm, UndoClose};
use std::time::Duration;

struct Rig {
    rt: Runtime<Workspace>,
    hosts: Vec<flume::Receiver<HostCommand>>,
    pty: flume::Receiver<HostCommand>,
}

/// The `dev` tab on screen with a live terminal, closing without a question.
fn rig(count: usize) -> Rig {
    let (mut ws, first) = with_tabs(workspace_hosts(count), "split");
    let mut hosts = vec![first];
    hosts.extend((1..count).map(|i| capture_host(&mut ws, i)));
    ws.settings.interface.close_confirm = CloseConfirm::Never;
    for host in &mut ws.hosts {
        host.model.connected = true;
        host.model.protocol.api_revision = Some(37);
        host.model.connection_epoch = 7;
        host.model.attached.insert("s".into());
    }
    let (sender, pty) = flume::unbounded();
    live_terminal(&mut ws, "block:b", &sender);
    Rig {
        rt: polled_runtime(ws),
        hosts,
        pty,
    }
}

impl Rig {
    fn tab(&mut self, action: TabAction) {
        self.rt.update(move |s, tx| {
            let target = s.current_tab("split").unwrap();
            s.perform(Intent::Window(target, action), tx);
        });
        self.rt.frame(1. / 60.);
    }

    fn says(&self) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("toast-closed"))
            .and_then(|e| e.label)
    }

    /// How many closes host `index` was asked to bring back since the last look.
    fn undone(&self, index: usize) -> usize {
        self.hosts[index]
            .try_iter()
            .filter(|c| matches!(c, HostCommand::UndoClose { epoch: 7 }))
            .count()
    }

    fn typed(&self) -> usize {
        sent_keys(&self.pty).len()
    }

    fn age(&mut self, by: f32) {
        self.rt
            .update(move |s, _| s.closes.age(Duration::from_secs_f32(by)));
        self.rt.frame(1. / 60.);
    }
}

#[test]
fn escape_brings_a_closed_tab_back_once_and_then_belongs_to_the_terminal() {
    let mut rig = rig(1);
    press(&mut rig.rt, Key::Escape);
    assert_eq!((rig.undone(0), rig.typed()), (0, 1), "nothing was closed");

    rig.tab(TabAction::Close);
    assert_eq!(rig.says().as_deref(), Some("Closed dev"));
    press(&mut rig.rt, Key::Escape);
    assert_eq!((rig.undone(0), rig.typed()), (1, 0));
    assert_eq!(rig.says(), None);
    press(&mut rig.rt, Key::Escape);
    assert_eq!((rig.undone(0), rig.typed()), (0, 1));
}

#[test]
fn typing_gives_escape_back_to_the_terminal_and_the_button_still_works() {
    let mut rig = rig(1);
    rig.tab(TabAction::Close);
    press(&mut rig.rt, Key::Text("a".into()));
    press(&mut rig.rt, Key::Escape);
    assert_eq!((rig.undone(0), rig.typed()), (0, 2));
    click(&mut rig.rt, "undo-close");
    assert_eq!((rig.undone(0), rig.typed()), (1, 0));
    assert_eq!(rig.says(), None);
}

#[test]
fn the_card_counts_five_seconds_down_and_undo_close_works_after_it() {
    let mut rig = rig(1);
    rig.tab(TabAction::Close);
    for left in ["5", "4", "3", "2", "1"] {
        assert!(
            rig.rt
                .elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(left))
        );
        rig.age(1.);
    }
    assert_eq!(rig.says(), None);
    press(&mut rig.rt, Key::Escape);
    assert_eq!((rig.undone(0), rig.typed()), (0, 1));
    rig.rt.update(|s, tx| s.undo_close(tx));
    assert_eq!(rig.undone(0), 1);
}

#[test]
fn the_last_moment_still_counts_as_a_second() {
    use crate::app::undo_close::seconds_left;
    let almost = Duration::from_secs(5) - Duration::from_micros(500);
    assert_eq!(seconds_left(Duration::ZERO), Some(5));
    assert_eq!(seconds_left(almost), Some(1));
    assert_eq!(seconds_left(Duration::from_secs(5)), None);
}

#[test]
fn one_escape_brings_back_every_tab_of_close_other_tabs() {
    let mut rig = rig(1);
    rig.rt.update(|s, _| {
        let view = s.hosts[0].model.views.get_mut("s").unwrap();
        let mut third = view.windows[0].clone();
        third.window_id = Some("third".into());
        view.windows.push(third);
    });
    rig.tab(TabAction::CloseOthers);
    assert_eq!(rig.says().as_deref(), Some("Closed 2 tabs"));
    press(&mut rig.rt, Key::Escape);
    assert_eq!(rig.undone(0), 2);
}

#[test]
fn undo_returns_to_the_host_of_the_close() {
    let mut rig = rig(2);
    rig.tab(TabAction::Close);
    rig.rt.update(|s, tx| s.activate_host(1, tx));
    rig.rt.frame(1. / 60.);
    press(&mut rig.rt, Key::Escape);
    assert_eq!((rig.undone(0), rig.undone(1)), (1, 0));
    assert_eq!(rig.rt.state.active, 0);
}

#[test]
fn a_popup_keeps_its_own_escape() {
    let mut rig = rig(1);
    rig.tab(TabAction::Close);
    rig.rt.update(|s, _| s.picker(true));
    rig.rt.frame(1. / 60.);
    press(&mut rig.rt, Key::Escape);
    assert!(rig.rt.state.panel.is_none());
    assert_eq!(rig.undone(0), 0);
    press(&mut rig.rt, Key::Escape);
    assert_eq!(rig.undone(0), 1);
}

#[test]
fn nothing_is_offered_when_rex_holds_nothing_for_this_connection() {
    let mut off = rig(1);
    off.rt
        .update(|s, _| s.settings.interface.undo_close = UndoClose::Off);
    off.tab(TabAction::Close);
    assert_eq!(off.says(), None);

    let mut unopened = rig(1);
    unopened.rt.update(|s, _| s.hosts[0].model.attached.clear());
    unopened.tab(TabAction::Close);
    assert_eq!(unopened.says(), None);

    let mut again = rig(1);
    again.tab(TabAction::Close);
    assert!(again.says().is_some());
    again
        .rt
        .update(|s, _| s.hosts[0].model.connection_epoch = 8);
    again.rt.frame(1. / 60.);
    assert_eq!(again.says(), None);
    press(&mut again.rt, Key::Escape);
    assert_eq!((again.undone(0), again.typed()), (0, 1));
}

/// `REX_TEST_SNAP_DIR=/tmp/shots cargo test undo_close_draw -- --ignored`
#[test]
#[ignore = "real-font capture"]
fn undo_close_draw() {
    let mut camera = pane_verb_tests::Camera::new().expect("REX_TEST_SNAP_DIR");
    for (name, label, typed, size, chrome) in [
        ("undo-close", "Fix payment", false, (1024., 640.), "s2-dark"),
        (
            "undo-close-long",
            "Omacvm: Resize iPhone window by default and keep it",
            false,
            (640., 480.),
            "s2-dark",
        ),
        (
            "undo-close-typed",
            "Fleet: Tune instructions",
            true,
            (1024., 640.),
            "catppuccin_latte",
        ),
    ] {
        let (mut ws, _host) = tabbed_workspace("split");
        ws.settings.interface.close_confirm = CloseConfirm::Never;
        let chrome = rex_rune::chrome_theme::ChromeTheme::from_id(chrome);
        ws.chrome.palette = crate::app::theme::palette_of(&chrome);
        let model = &mut ws.hosts[0].model;
        model.protocol.api_revision = Some(37);
        model.attached.insert("s".into());
        model.views.get_mut("s").unwrap().windows[1].label = Some(label.into());
        let (sender, _pty) = flume::unbounded();
        let _b = pane_verb_tests::framed_terminal(&mut ws, "block:b", &sender, b"$ ");
        let _c = pane_verb_tests::framed_terminal(&mut ws, "block:c", &sender, b"$ ");
        ws.perform(
            Intent::CloseWindow("split".into()),
            &mut rune::Tx::default(),
        );
        if typed {
            ws.closes.typed();
        }
        let mut rt = pane_verb_tests::studio(ws, size, Env::new(true, 2.), true);
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        camera.snap(&mut rt, name);
    }
}
