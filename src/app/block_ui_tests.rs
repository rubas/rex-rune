//! A plugin's pane while its block is starting or down, and what only Rex's own terminals get.
use super::*;
use crate::app::panel::PaneAction;
use rexrs::api::session::Availability;

const PLUGIN: &str = "com.superlogical.fs";

fn set_block(ws: &mut Workspace, creator: &str, ui: &[&str], state: Option<&str>) {
    let view = ws.hosts[0].model.views.get_mut("s").expect("view");
    let b = &mut view.windows[0].layers[0].blocks[0];
    b.creator_name = Some(creator.into());
    b.ui = ui.iter().map(|kind| (*kind).to_owned()).collect();
    b.availability = state.map(|state| Availability {
        state: state.into(),
        reason: "plugin_crashed".into(),
        ..Default::default()
    });
}

/// A plugin's live pane alone in its tab, with what its host and its terminal are sent.
fn plugin_pane() -> (
    Workspace,
    flume::Receiver<HostCommand>,
    flume::Receiver<HostCommand>,
) {
    let (mut ws, host) = tabbed_workspace("single");
    let (sender, sent) = flume::unbounded();
    pane_verb_tests::framed_terminal(&mut ws, "block:a", &sender, b"$ prompt");
    set_block(&mut ws, PLUGIN, &["terminal"], None);
    let key = ws.term_key("block:a");
    let model = &ws.terminals[&key].connection.model;
    model.lock().unwrap().terminal_creator = false;
    (ws, host, sent)
}

#[test]
fn an_open_stream_takes_no_input_and_offers_no_retry_while_its_block_is_down() {
    for connected in [true, false] {
        for (state, says) in [
            ("starting", "Starting · input paused"),
            ("unavailable", "isn't running"),
        ] {
            let (mut ws, _host, sent) = plugin_pane();
            let key = ws.term_key("block:a");
            {
                let mut m = ws.terminals[&key].connection.model.lock().unwrap();
                m.connected = connected;
                m.unavailable = true;
            }
            set_block(&mut ws, PLUGIN, &["terminal"], Some(state));
            let mut rt = runtime(ws);
            rt.frame(1. / 60.);
            let shown = |rt: &Runtime<Workspace>| {
                let elements = rt.elements().into_iter().filter(|e| !e.exiting);
                elements
                    .filter_map(|e| e.text)
                    .collect::<Vec<_>>()
                    .join(" | ")
            };
            assert!(shown(&rt).contains(says), "{state}: {}", shown(&rt));
            assert!(!has(&rt, "strip-action:block:a"), "nothing to retry");
            rt.key(KeyEvent {
                key: Key::Text("x".into()),
                mods: Mods::default(),
            });
            rt.frame(1. / 60.);
            let typed = |c| {
                matches!(
                    c,
                    HostCommand::Terminal {
                        command: rex_rune::connection::Command::Key(_),
                        ..
                    }
                )
            };
            assert!(!sent.try_iter().any(typed), "input is paused");

            // Back: a live pane has no strip, and one without a stream has the usual one.
            rt.update(|s, tx| {
                let mut m = s.terminals[&key].connection.model.lock().unwrap();
                m.unavailable = false;
                drop(m);
                set_block(s, PLUGIN, &["terminal"], None);
                s.terminal_woke(&key, tx);
            });
            rt.frame(1. / 60.);
            assert!(!shown(&rt).contains(says), "{state}");
            assert_eq!(has(&rt, "strip-action:block:a"), !connected);
        }
    }
}

#[test]
fn only_blocks_that_can_be_drawn_and_reached_are_claimed() {
    for (ui, state) in [
        (&["graphics"][..], None),
        (&[], None),
        (&["terminal"], Some("unavailable")),
        (&["terminal"], Some("starting")),
    ] {
        let (mut ws, host) = tabbed_workspace("single");
        let claims = || {
            let claimed = host.try_iter().filter_map(|c| match c {
                HostCommand::Claim { blocks, .. } => Some(blocks),
                _ => None,
            });
            claimed.collect::<Vec<_>>()
        };
        ws.window_focused = true;
        set_block(&mut ws, PLUGIN, ui, state);
        ws.claimed.clear();
        claims();
        ws.claim_visible();
        assert!(claims().is_empty(), "{ui:?} {state:?}");

        // It is claimed as soon as it can be, in the same focus period.
        set_block(&mut ws, PLUGIN, &["terminal"], None);
        ws.claim_visible();
        assert_eq!(claims(), [["block:a"]], "{ui:?} {state:?}");
    }
}

#[test]
fn quick_preview_claims_a_plugin_only_once_it_takes_calls() {
    let (ws, host) = tabbed_workspace("single");
    let target = crate::app::overlay::Target {
        host: ws.hosts[0].id,
        session: "s".into(),
        window: ws.hosts[0].model.views["s"].windows[0]
            .window_id
            .clone()
            .expect("window"),
    };
    let mut rt = runtime(ws);
    let claimed = || {
        host.try_iter()
            .any(|c| matches!(c, HostCommand::Claim { .. }))
    };
    for (state, claims) in [(Some("starting"), false), (None, true)] {
        rt.update(|s, tx| {
            set_block(s, PLUGIN, &["terminal"], state);
            s.open_quick_preview(target.clone(), tx);
        });
        claimed();
        rt.state.claim_overlay_terminal();
        assert_eq!(claimed(), claims, "{state:?}");
    }
}

#[test]
fn a_plugin_pane_never_echoes_locally() {
    use rex_rune::settings::terminal::LocalEcho;
    let (mut ws, _host, _sent) = plugin_pane();
    let key = ws.term_key("block:a");
    for (terminal, echoes) in [(false, LocalEcho::Off), (true, LocalEcho::Always)] {
        let model = &ws.terminals[&key].connection.model;
        model.lock().unwrap().terminal_creator = terminal;
        ws.set_local_echo(LocalEcho::Always);
        assert_eq!(ws.terminals[&key].local_echo_mode(), echoes);
    }
}

#[test]
fn reconnect_is_offered_only_while_the_block_takes_calls() {
    let (mut ws, _host, _sent) = plugin_pane();
    let target = ws.target("block:a").unwrap();
    for (state, offered) in [
        (None, true),
        (Some("starting"), false),
        (Some("unavailable"), false),
    ] {
        set_block(&mut ws, PLUGIN, &["terminal"], state);
        let available = ws.pane_verb_available(&target, PaneAction::Reconnect);
        assert_eq!(available, offered, "{state:?}");
        let mut rows = ws.commands().into_iter();
        let row = rows.find(|c| c.id == "pane.reconnect").unwrap();
        assert_eq!(row.entry.enabled, offered, "{state:?}");
    }
}
