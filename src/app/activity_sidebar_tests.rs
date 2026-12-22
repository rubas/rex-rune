use super::activity_list_tests::fixture;
use super::pane_verb_tests::{Camera, framed_terminal, rect, studio};
use super::*;
use crate::app::sidebar::Filter;
use rex_rune::{
    connection::activity::{BlockedKind, ProgramState, time::Age},
    settings::{ActivityView, TabPosition},
};
use std::time::{Duration, Instant};

fn sample() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = fixture();
    ws.sidebar.set_width(304.);
    ws.hosts.truncate(1);
    ws.settings.hosts.truncate(1);
    ws.settings.hosts[0].label = "Laptop".into();
    let m = &mut ws.hosts[0].model;
    m.activity_reading = false;
    m.sessions.truncate(2);
    m.sessions[0].label = "rex-rune".into();
    m.sessions[1].label = "atlas".into();
    m.activity.remove("front");
    let now = Instant::now();
    for (id, name, app, minutes) in [
        ("front", "Shell", "zsh", 0),
        ("blocked", "Restore split layouts", "codex", 1),
        ("error", "Review auth changes", "opencode", 2),
        ("done", "Refine tab spacing", "claude", 7),
        ("idle", "Update release notes", "claude", 0),
        ("build", "Keyboard tests", "codex", 5),
    ] {
        let w = m
            .views
            .values_mut()
            .flat_map(|v| &mut v.windows)
            .find(|w| w.window_id.as_deref() == Some(id))
            .unwrap();
        w.label = Some(name.into());
        if let Some(records) = m.activity.get_mut(id) {
            let r = records.get_mut("").unwrap();
            r.age = Some(Age::live(now - Duration::from_secs(minutes * 60)));
            r.app = Some(app.into());
            if id == "error" {
                r.state = ProgramState::Done;
            } else if id == "blocked" {
                r.kind = Some(BlockedKind::Question);
            }
        }
    }
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.interface.sidebar_activity = true;
    ws.track_activity(0);
    (ws, rx)
}

fn key(ws: &Workspace, block: &str) -> String {
    format!(
        "activity-pane:{}:{}:{block}",
        ws.hosts[0].id.0, ws.hosts[0].model.activity_epoch
    )
}

/// Nothing beyond the layouts that our list by state reads ahead for its rows.
fn quiet(rx: &flume::Receiver<HostCommand>) -> bool {
    rx.try_iter()
        .all(|c| matches!(c, HostCommand::PrefetchViews(_)))
}

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..55 {
        rt.frame(1. / 60.);
    }
}

fn choose_filter(rt: &mut Runtime<Workspace>, label: &str) {
    click(rt, "sidebar-host-filter");
    settle(rt);
    let entries = rt.state.entries();
    let index = entries.iter().position(|e| e.label == label).unwrap();
    click(rt, &format!("entry:{index}"));
    settle(rt);
    assert!(rt.state.panel.is_none());
}

#[test]
fn activity_and_the_list_by_state_swap_while_leaving_top_and_pane_geometry_unchanged() {
    let (mut ws, rx) = sample();
    let (sender, sent) = flume::unbounded();
    let _term = framed_terminal(&mut ws, "front", &sender, b"$ cargo test\r\nok");
    let mut rt = runtime_at(ws, (1024., 740.));
    settle(&mut rt);

    let eye = rect(&rt, "sidebar-activity-eye");
    let search = rect(&rt, "session-search");
    let filter = rect(&rt, "sidebar-host-filter");
    let pane_before = rect(&rt, "pane:front");
    let grid_before = rect(&rt, "grid:front");

    // The eye goes back to our list by state, which has neither an eye nor a filter:
    // Commands and `client.sidebar.activity.toggle` open Activity again.
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert!(!rt.state.settings.interface.sidebar_activity);
    assert!(rt.state.by_state());
    assert!(!has(&rt, "sidebar-activity-eye"));
    assert!(!has(&rt, "sidebar-host-filter"));
    assert!(!has(&rt, "sidebar-heading"));
    assert!(has(&rt, "terminal:0:s:front"));
    assert_eq!(rect(&rt, "pane:front"), pane_before);
    assert_eq!(rect(&rt, "grid:front"), grid_before);

    rt.update(|s, tx| {
        crate::app::actions::run(
            s,
            crate::app::actions::SIDEBAR_ACTIVITY_TOGGLE,
            &serde_json::Value::Null,
            tx,
        );
    });
    settle(&mut rt);
    let button = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-activity-eye"))
        .unwrap();
    assert_eq!(button.help.as_deref(), Some("Show All Tabs"));
    assert_eq!(button.label.as_deref(), Some("Show All Tabs"));
    assert_eq!(element_text(&rt, "sidebar-heading"), ["Activity"]);
    assert!(has(&rt, "new-session"));
    assert!(!has(&rt, "terminal:0:s:front"));
    assert_eq!(rect(&rt, "sidebar-activity-eye"), eye);
    assert_eq!(rect(&rt, "session-search"), search);
    assert_eq!(rect(&rt, "sidebar-host-filter"), filter);
    assert_eq!(rect(&rt, "pane:front"), pane_before);
    assert_eq!(rect(&rt, "grid:front"), grid_before);

    // Switching to Priority vs Session and hiding idle panes never moves the terminal grid.
    choose_filter(&mut rt, "Group by Session");
    assert_eq!(rect(&rt, "pane:front"), pane_before);
    assert_eq!(rect(&rt, "grid:front"), grid_before);
    choose_filter(&mut rt, "Show Idle Tabs");
    assert_eq!(rect(&rt, "pane:front"), pane_before);
    assert_eq!(rect(&rt, "grid:front"), grid_before);
    choose_filter(&mut rt, "Group by Priority");
    assert_eq!(rect(&rt, "pane:front"), pane_before);
    assert_eq!(rect(&rt, "grid:front"), grid_before);

    assert!(quiet(&rx[0]));
    assert!(sent.is_empty());

    // Default Top mode keeps the session tree with no eye or single-host filter button.
    rt.update(|ws, _| ws.set_tab_position(TabPosition::Top));
    settle(&mut rt);
    assert!(!has(&rt, "sidebar-activity-eye"));
    assert!(!has(&rt, "sidebar-host-filter"));
    assert!(has(&rt, "new-session"));
}

#[test]
fn activity_can_hide_idle_tabs_which_stay_searchable_and_listed_by_state() {
    let (mut ws, rx) = sample();
    ws.settings.interface.sidebar_activity = false;
    // A profile from a build whose list by state could hide idle tabs: ours lists every tab.
    ws.settings.interface.hide_idle_tabs = true;
    let tab = |sid: &str, id: &str| format!("terminal:0:{sid}:{id}");
    let mut rt = runtime_at(ws, (1120., 720.));
    settle(&mut rt);
    assert!(has(&rt, &tab("s", "front")));
    assert!(has(&rt, &tab("s", "idle")));
    assert!(has(&rt, &tab("s", "error")));
    assert!(has(&rt, &tab("other", "build")));

    // Switch to Activity: its own Show Idle Tabs is still on, so `idle` (claude Idle) shows,
    // while quiet shell `front` (no status record) is omitted from Activity but searchable.
    rt.update(|s, tx| s.toggle_sidebar_activity(tx));
    settle(&mut rt);
    assert!(!has(&rt, &key(&rt.state, "front")));
    assert!(has(&rt, &key(&rt.state, "idle")));
    assert!(has(&rt, &key(&rt.state, "build")));

    // Uncheck Show Idle Tabs in Activity: `idle` hides from Activity, Done/Working/Blocked stay,
    // and Find a terminal still searches both `front` and `idle`.
    choose_filter(&mut rt, "Show Idle Tabs");
    assert!(!has(&rt, &key(&rt.state, "idle")));
    assert!(has(&rt, &key(&rt.state, "done")));
    assert!(has(&rt, &key(&rt.state, "build")));
    assert!(has(&rt, &key(&rt.state, "blocked")));

    click(&mut rt, "session-search");
    settle(&mut rt);
    assert_eq!(rt.state.entries().len(), 6);
    assert_eq!(rt.state.terminal_entries("rex-rune").len(), 1);
    assert_eq!(rt.state.terminal_entries("Update release notes").len(), 1);
    press(&mut rt, Key::Escape);
    settle(&mut rt);

    assert!(quiet(&rx[0]));
}

#[test]
fn priority_and_session_groupings_order_panes_without_status_dots_or_requests() {
    let (mut ws, rx) = sample();
    ws.hosts[0]
        .model
        .activity
        .get_mut("error")
        .unwrap()
        .get_mut("")
        .unwrap()
        .state = ProgramState::Error;
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);

    // Priority order matches DESIGN.md: Needs you, Error, Done, Working, Idle.
    let mut previous = 0.;
    for (section, block) in [
        ("Needs you", "blocked"),
        ("Error", "error"),
        ("Done", "done"),
        ("Working", "build"),
        ("Idle", "idle"),
    ] {
        let header = rect(&rt, &format!("activity-section:{section}"))[1];
        let row = rect(&rt, &key(&rt.state, block))[1];
        assert!(previous < header && header < row, "{section}");
        previous = row;
    }

    // Trouble and unread completions use words, never status dots.
    assert_eq!(
        element_text(&rt, &format!("{}:word", key(&rt.state, "blocked"))),
        ["Question"]
    );
    assert_eq!(
        element_text(&rt, &format!("{}:word", key(&rt.state, "error"))),
        ["Error"]
    );
    assert_eq!(
        element_text(&rt, &format!("{}:word", key(&rt.state, "done"))),
        ["Done"]
    );
    assert!(!has(&rt, &format!("{}:unread", key(&rt.state, "done"))));

    // Group by Session keeps server session order (`s` before `other`), omits redundant
    // session·host on each row, and shows state words inline.
    choose_filter(&mut rt, "Group by Session");
    assert_eq!(
        rt.state.settings.interface.activity_grouping,
        ActivityView::Session
    );
    let host = rt.state.hosts[0].id.0;
    let first = rect(&rt, &format!("activity-session:{host}:s"))[1];
    let second = rect(&rt, &format!("activity-session:{host}:other"))[1];
    assert!(first < second);
    let blocked = element_text(&rt, &key(&rt.state, "blocked"));
    assert!(blocked.iter().any(|t| t == "Question"));
    assert!(!blocked.iter().any(|t| t.contains("rex-rune")));

    let saved = relaunch(&rt.state);
    assert_eq!(
        saved.settings.interface.activity_grouping,
        ActivityView::Session
    );
    assert!(quiet(&rx[0]));
}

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

#[test]
fn activity_menu_keeps_idle_last_for_one_or_many_hosts() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.interface.sidebar_activity = true;
    let mut rt = runtime_at(ws, (1000., 740.));
    for hosts in [2, 1] {
        rt.update(|ws, tx| {
            ws.hosts.truncate(hosts);
            ws.settings.hosts.truncate(hosts);
            ws.open_host_filter(tx);
        });
        settle(&mut rt);
        let entries = rt.state.entries();
        let [.., priority, session, idle] = entries.as_slice() else {
            panic!("missing filter options")
        };
        assert!(matches!(
            priority.action,
            Intent::SidebarFilter(Filter::GroupActivity(ActivityView::Priority))
        ));
        assert!(matches!(
            session.action,
            Intent::SidebarFilter(Filter::GroupActivity(ActivityView::Session))
        ));
        assert!(matches!(
            idle.action,
            Intent::SidebarFilter(Filter::ShowIdleActivity)
        ));
        assert_eq!(priority.label, "Group by Priority");
        assert_eq!(session.label, "Group by Session");
        assert_eq!(idle.label, "Show Idle Tabs");
        assert!(idle.current && priority.current && !session.current);
        assert_eq!(priority.section, session.section);
        assert_ne!(session.section, idle.section);
        press(&mut rt, Key::Escape);
        settle(&mut rt);
    }
}

#[test]
fn space_toggles_show_idle_tabs_without_closing_the_filter_menu() {
    let (ws, _rx) = sample();
    let mut rt = runtime_at(ws, (1000., 740.));
    settle(&mut rt);
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    let i = rt
        .state
        .entries()
        .iter()
        .position(|e| matches!(e.action, Intent::SidebarFilter(Filter::ShowIdleActivity)))
        .unwrap();
    rt.update(|ws, _| {
        let panel = ws.panel.as_mut().unwrap();
        panel.selected = i;
        panel.row = None;
    });
    assert!(!rt.state.settings.interface.hide_idle_activity);
    press(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.settings.interface.hide_idle_activity);
    assert!(rt.state.panel.is_some());
    assert_eq!(rt.state.panel.as_ref().unwrap().selected, i);
}

pub(super) fn with_split(window: usize) -> (Workspace, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = sample();
    let m = &mut ws.hosts[0].model;
    let layer = &mut m.views.get_mut("s").unwrap().windows[window].layers[0];
    let mut split = layer.blocks[0].clone();
    split.block_id = Some("split".into());
    layer.blocks.push(split);
    m.activity
        .insert("split".into(), m.activity["done"].clone());
    ws.track_activity(0);
    (ws, rx.into_iter().next().unwrap())
}

pub(super) fn select_split() -> (Runtime<Workspace>, flume::Receiver<HostCommand>, u64) {
    let (ws, rx) = with_split(0);
    let k = key(&ws, "split");
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    assert!(has(&rt, &format!("{k}:word")));
    click(&mut rt, &k);
    let id = rt.state.navigation.pending.as_ref().unwrap().id;
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, HostCommand::FocusActivityPane(_)))
    );
    (rt, rx, id)
}

fn confirm_focus(ws: &mut Workspace) {
    let focus = ws.navigation.pane_focus.as_ref().unwrap();
    ws.hosts[0].model.pane_focus_result = Some((focus.id, true));
    ws.observe_navigation();
}

#[test]
fn split_panes_get_separate_rows_and_visiting_one_acknowledges_only_that_split() {
    let (ws, _rx) = with_split(3);
    let mut rt = runtime_at(ws, (1200., 900.));
    settle(&mut rt);
    let split = key(&rt.state, "split");
    let original = key(&rt.state, "done");
    assert_eq!(element_text(&rt, &format!("{original}:word")), ["Done"]);
    assert_eq!(element_text(&rt, &format!("{split}:word")), ["Done"]);

    click(&mut rt, &split);
    for focused in ["done", "split"] {
        rt.update(|s, _| {
            let m = &mut s.hosts[0].model;
            if let Some(p) = &s.navigation.pending {
                m.navigation_result = Some((p.id, true));
            }
            let v = m.views.get_mut("s").unwrap();
            v.active_window_id = Some("done".into());
            v.windows[3].focused_block_id = Some(focused.into());
            if focused == "split" {
                confirm_focus(s);
            } else {
                s.observe_navigation();
            }
            s.track_activity(0);
        });
        settle(&mut rt);
        // The sibling split remains unread Done in ACCENT; the visited split clears once focused.
        assert!(has(&rt, &format!("{original}:word")));
        assert_eq!(has(&rt, &format!("{split}:word")), focused != "split");
    }
}

#[test]
fn split_click_never_types_into_the_old_pane_while_waiting_for_focus() {
    use rex_rune::connection::Command;
    let (mut rt, _rx, id) = select_split();
    let (send, received) = flume::unbounded();
    let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
    let _split = framed_terminal(&mut rt.state, "split", &send, b"new");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|_, tx| tx.copy("paste".to_owned()));
    let typed = || {
        received
            .try_iter()
            .filter_map(|c| match c {
                HostCommand::Terminal {
                    block,
                    command: Command::Key(_) | Command::Paste(_),
                    ..
                } => Some(block),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for acknowledged in [false, true] {
        if acknowledged {
            rt.update(|s, _| {
                s.hosts[0].model.navigation_result = Some((id, true));
                s.observe_navigation();
            });
        }
        press(&mut rt, Key::Text("x".into()));
        rt.update(|s, tx| {
            crate::app::input::on_ime(s, &rune::Ime::Commit("abc".into()), tx);
            s.paste_clipboard(tx);
        });
        settle(&mut rt);
        assert_eq!(
            typed(),
            Vec::<String>::new(),
            "tab acknowledged {acknowledged}"
        );
    }
    rt.update(|s, _| {
        s.hosts[0].model.views.get_mut("s").unwrap().windows[0].focused_block_id =
            Some("split".into());
        confirm_focus(s);
    });
    settle(&mut rt);
    assert!(typed().is_empty());
    press(&mut rt, Key::Text("y".into()));
    assert_eq!(typed(), ["split"]);
}

#[test]
fn split_release_goes_back_to_the_pane_that_received_the_press() {
    for confirmed in [false, true] {
        let (ws, _rx) = with_split(0);
        let mut rt = runtime_at(ws, (1200., 900.));
        let (send, received) = flume::unbounded();
        let _front = framed_terminal(&mut rt.state, "front", &send, b"old");
        let _split = framed_terminal(&mut rt.state, "split", &send, b"new");
        settle(&mut rt);
        let k = key(&rt.state, "split");
        let event = KeyEvent {
            key: Key::Text("x".into()),
            mods: Mods::default(),
        };
        rt.key(event.clone());
        rt.frame(1. / 60.);
        assert_eq!(sent_keys(&received).len(), 1);
        click(&mut rt, &k);
        if confirmed {
            rt.update(|ws, _| {
                let id = ws.navigation.pending.as_ref().unwrap().id;
                let model = &mut ws.hosts[0].model;
                model.navigation_result = Some((id, true));
                model.views.get_mut("s").unwrap().windows[0].focused_block_id =
                    Some("split".into());
                ws.observe_navigation();
            });
        }
        rt.key_up(event);
        rt.frame(1. / 60.);
        let releases = received
            .try_iter()
            .filter_map(|c| match c {
                HostCommand::Terminal {
                    block,
                    command: rex_rune::connection::Command::Key(_),
                    ..
                } => Some(block),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(releases, ["front"]);
    }
}

#[test]
fn split_wait_does_not_target_the_old_layout_or_offer_to_close_the_whole_tab() {
    use crate::app::actions;
    for action in [
        "client.close",
        "client.tab.close",
        "client.tab.close_others",
        "session.close",
        "pane.balance",
        "pane.move.right",
    ] {
        let (mut rt, rx, id) = select_split();
        for acknowledged in [false, true] {
            rt.update(|s, tx| {
                if acknowledged {
                    s.hosts[0].model.navigation_result = Some((id, true));
                    s.observe_navigation();
                }
                assert!(
                    actions::run(s, action, &serde_json::Value::Null, tx),
                    "{action}"
                );
            });
            assert!(rt.state.panel.is_none(), "{action}");
            for command in rx.try_iter() {
                assert!(
                    !matches!(
                        command,
                        HostCommand::Request { .. } | HostCommand::Close { .. }
                    ),
                    "{action}"
                );
            }
            assert!(
                rt.state
                    .commands()
                    .iter()
                    .all(|c| c.id != "tab.close" || !c.entry.enabled)
            );
        }
    }
}

#[test]
fn split_wait_survives_timeout_and_superseding_navigation_until_worker_finishes() {
    for outcome in ["failed", "timeout", "reconnect", "superseded"] {
        let (mut rt, rx, id) = select_split();
        rt.update(|ws, tx| {
            ws.hosts[0].model.navigation_result = Some((id, outcome != "failed"));
            ws.observe_navigation();
            if outcome != "failed" {
                assert!(ws.input_block().is_none());
                assert_eq!(ws.focused_block().as_deref(), Some("front"));
                // A program ending cannot acknowledge the focus request.
                ws.hosts[0].model.activity.remove("split");
                ws.observe_navigation();
                assert!(ws.input_block().is_none());
            }
            match outcome {
                "timeout" => {
                    assert!(ws.poll_navigation(Instant::now() + Duration::from_secs(6), tx))
                }
                "reconnect" => {
                    ws.hosts[0].model.connection_epoch += 1;
                    ws.observe_navigation();
                }
                "superseded" => ws.select_window(0, "s".into(), "idle".into(), tx),
                _ => {}
            }
            if matches!(outcome, "timeout" | "superseded") {
                assert!(ws.input_block().is_none());
                let focus = ws.navigation.pane_focus.as_ref().unwrap();
                ws.hosts[0].model.pane_focus_result = Some((focus.id, false));
                if let Some(visit) = &ws.navigation.pending {
                    ws.hosts[0].model.navigation_result = Some((visit.id, false));
                }
                ws.observe_navigation();
            }
            assert_eq!(ws.input_block().as_deref(), Some("front"));
            assert_eq!(ws.focused_block().as_deref(), Some("front"));
        });
        assert_eq!(
            rx.try_iter()
                .filter(|c| matches!(c, HostCommand::FocusActivityPane(_)))
                .count(),
            usize::from(outcome != "failed")
        );
    }
}

#[test]
fn workspace_slot_split_click_focuses_existing_or_cross_session_slot() {
    let (mut ws, rx) = with_split(0);
    ws.settings.experimental.multi_server_workspaces = true;
    let mut rt = runtime_at(ws, (1200., 900.));
    rt.update(|s, tx| s.split_workspace(rex_rune::slots::SplitAxis::Horizontal, tx));
    rt.update(|s, _| {
        let m = &mut s.hosts[0].model;
        m.activity
            .insert("front".into(), m.activity["done"].clone());
        s.track_activity(0);
    });
    settle(&mut rt);
    assert!(rt.state.slots.has_siblings());

    let k = key(&rt.state, "split");
    let other = format!("{}:word", key(&rt.state, "front"));
    assert!(has(&rt, &other));
    rx.try_iter().count();

    click(&mut rt, &k);
    settle(&mut rt);
    assert_eq!(rt.state.slots.focused, rex_rune::slots::SlotId(0));
    assert!(rt.state.input_block().is_none());
    assert_eq!(rt.state.focused_block().as_deref(), Some("front"));
    assert!(
        !rx.try_iter()
            .any(|c| matches!(c, HostCommand::Navigate { .. }))
    );
    rt.update(|ws, _| {
        ws.hosts[0].model.views.get_mut("s").unwrap().windows[0].focused_block_id =
            Some("split".into());
        confirm_focus(ws);
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert!(has(&rt, &other));
    assert!(!has(&rt, &format!("{k}:word")));
    assert_eq!(rt.state.input_block().as_deref(), Some("split"));
    assert_eq!(rt.state.focused_block().as_deref(), Some("split"));

    // A matching line asked for the other split. The one that still looks focused asks again.
    rt.update(|s, tx| {
        let tab = crate::app::notify::NoteTarget {
            host: s.hosts[0].id,
            session: "s".into(),
            window: Some("front".into()),
        };
        s.pending_find = Some(crate::app::terminal_search::PendingFind::new(
            tab,
            "front".into(),
            None,
        ));
        s.poll_pending_find(Instant::now(), tx);
    });
    rx.try_iter().count();
    click(&mut rt, &k);
    assert!(
        rx.try_iter()
            .any(|c| matches!(c, HostCommand::FocusActivityPane(focus) if focus.block == "split"))
    );
    assert!(rt.state.input_block().is_none());
}

#[test]
fn activity_prefers_report_then_pane_label_then_terminal_title_and_renames_tab_cleanly() {
    let (mut ws, rx) = with_split(1);
    ws.settings.interface.keep_tabs_in_toolbar = true;
    let m = &mut ws.hosts[0].model;
    let windows = &mut m.views.get_mut("s").unwrap().windows;
    windows[1].layers[0].blocks[0].label = Some("Review".into());
    windows[1].layers[0].blocks[1].label = Some("Tests".into());
    windows[2].label = None;
    m.titles
        .insert("error".into(), ("Terminal title".into(), None));
    windows[3].label = Some("Design".into());
    m.titles.insert("done".into(), ("Old title".into(), None));
    m.activity
        .get_mut("done")
        .unwrap()
        .get_mut("")
        .unwrap()
        .title = Some("Refine\ntab\u{202e} spacing".into());

    let mut rt = runtime_at(ws, (1500., 900.));
    settle(&mut rt);
    assert_eq!(
        element_text(&rt, &format!("{}:name", key(&rt.state, "error"))),
        ["Terminal title"]
    );
    assert_eq!(
        element_text(&rt, &format!("{}:name", key(&rt.state, "done"))),
        ["Refine tab spacing"]
    );
    assert!(
        element_text(&rt, &key(&rt.state, "done"))
            .iter()
            .any(|t| t.contains("Design · rex-rune"))
    );
    assert_eq!(
        element_text(&rt, &format!("{}:name", key(&rt.state, "blocked"))),
        ["Review"]
    );
    assert_eq!(
        element_text(&rt, &format!("{}:name", key(&rt.state, "split"))),
        ["Tests"]
    );

    // Right-click menu on a background session's Activity row renames its tab without switching.
    let build = key(&rt.state, "build");
    secondary_click(&mut rt, &build);
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Window)
    ));
    press(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.panel.as_ref().unwrap().inputs[0].text,
        "Keyboard tests"
    );
    press(&mut rt, Key::Text("Build".into()));
    press(&mut rt, Key::Enter);
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "session.set_window_label");
    assert_eq!(
        sent[0].2,
        serde_json::json!({"session_id": "other", "window_id": "build", "label": "Build"})
    );
    assert_eq!(rt.state.model().selected.as_deref(), Some("s"));
}

#[test]
fn eye_and_new_session_fit_above_search_and_filter_at_640_with_keep_tabs_in_toolbar() {
    let (mut ws, _rx) = sample();
    let (sender, _sent) = flume::unbounded();
    let _term = framed_terminal(&mut ws, "front", &sender, b"$ echo ok\r\nok");
    ws.viewport = [640., 480.];
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let pane_without_toolbar_tabs = rect(&rt, "pane:front");
    let grid_without_toolbar_tabs = rect(&rt, "grid:front");

    for keep_tabs in [false, true] {
        rt.update(|s, _| s.settings.interface.keep_tabs_in_toolbar = keep_tabs);
        settle(&mut rt);
        assert_eq!(has(&rt, "tab-track"), keep_tabs);
        assert_eq!(rect(&rt, "pane:front"), pane_without_toolbar_tabs);
        assert_eq!(rect(&rt, "grid:front"), grid_without_toolbar_tabs);

        let [x, y, w, h] = rect(&rt, "session-search");
        let [ex, ey, ew, eh] = rect(&rt, "sidebar-activity-eye");
        let [fx, fy, fw, fh] = rect(&rt, "sidebar-host-filter");
        let [px, py, pw, ph] = rect(&rt, "new-session");
        assert!(x >= 0. && w > 0. && x + w <= fx && fx + fw <= 200.);
        assert!(ex >= 0. && ew > 0. && ex + ew <= px && px + pw <= 200.);
        assert!(ey + eh <= y && (ey + eh / 2. - py - ph / 2.).abs() < 1.);
        assert!((y + h / 2. - fy - fh / 2.).abs() < 1.);
    }
}

#[test]
fn unlisted_background_session_stays_one_stop_on_ctrl_tab() {
    // Only Activity leaves tabs out. The list by state shows every tab, and each is a stop.
    for direction in [1, -1] {
        let (mut ws, rx) = sample();
        let m = &mut ws.hosts[0].model;
        m.activity.remove("build");
        m.background_views.insert("other".into());
        m.views.get_mut("s").unwrap().active_window_id =
            Some(if direction > 0 { "idle" } else { "front" }.into());
        let other = m.views.get_mut("other").unwrap();
        let mut second = other.windows[0].clone();
        second.window_id = Some("actually-active".into());
        second.focused_block_id = Some("second-block".into());
        second.layers[0].blocks[0].block_id = Some("second-block".into());
        other.windows.push(second);
        other.active_window_id = Some("actually-active".into());

        let mut rt = runtime_at(ws, (1000., 740.));
        settle(&mut rt);
        assert!(!has(&rt, &key(&rt.state, "build")));
        rt.update(|ws, tx| {
            ws.cycle_tab(direction, tx);
            ws.poll_navigation(Instant::now() + Duration::from_secs(1), tx);
        });
        let visit = rx[0].try_iter().find_map(|command| match command {
            HostCommand::Navigate {
                session, window, ..
            } => Some((session, window)),
            _ => None,
        });
        assert_eq!(visit, Some(("other".into(), None)));
    }
}

#[test]
fn reported_age_and_offline_retry_render_cleanly_in_activity() {
    let (mut ws, rx) = sample();
    let k = key(&ws, "build");
    let r = ws.hosts[0]
        .model
        .activity
        .get_mut("build")
        .unwrap()
        .get_mut("")
        .unwrap();
    r.live = false;
    r.age = Some(Age {
        observed: Instant::now(),
        initial: Duration::from_secs(240),
        reported: true,
    });
    let mut rt = runtime_at(ws, (1120., 720.));
    settle(&mut rt);
    let labels = element_text(&rt, &k);
    assert!(
        labels.iter().any(|text| text == "reported 4m"),
        "read-back row shows {labels:?}"
    );

    rt.update(|s, _| s.hosts[0].model.connected = false);
    settle(&mut rt);
    assert!(has(&rt, "terminal-coverage"));
    assert!(!has(&rt, "activity-empty"));
    click(&mut rt, "retry-host:0");
    assert!(
        rx[0]
            .try_iter()
            .any(|c| matches!(c, HostCommand::Reconnect))
    );
}

#[test]
fn active_row_follows_regroup_when_visible_and_respects_manual_scroll() {
    use super::header_fading_tests::element;
    let (mut ws, _rx) = sample();
    let k = key(&ws, "front");
    let m = &mut ws.hosts[0].model;
    m.activity
        .insert("front".into(), m.activity["build"].clone());
    for i in 0..22 {
        let id = format!("extra-{i}");
        let mut w = m.views["s"].windows[0].clone();
        w.window_id = Some(id.clone());
        w.layers[0].blocks[0].block_id = Some(id.clone());
        w.focused_block_id = Some(id.clone());
        m.views.get_mut("s").unwrap().windows.push(w);
        m.activity.insert(id, m.activity["idle"].clone());
    }
    ws.track_activity(0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let before = element(&rt, &k);
    assert!(before.visible[3] > 0., "initial reveal failed");
    rt.update(|ws, _| {
        let record = ws.hosts[0]
            .model
            .activity
            .get_mut("front")
            .unwrap()
            .get_mut("")
            .unwrap();
        record.state = ProgramState::Blocked;
        record.age = Some(Age::live(Instant::now()));
        ws.track_activity(0);
    });
    settle(&mut rt);
    let after = element(&rt, &k);
    assert!(after.visible[3] > 0., "active row stayed in view");

    rt.update(|_, tx| tx.scroll_to("sidebar-list", 0., 540.));
    settle(&mut rt);
    assert_eq!(element(&rt, &k).visible[3], 0.);
    rt.update(|ws, _| {
        ws.hosts[0]
            .model
            .activity
            .get_mut("front")
            .unwrap()
            .get_mut("")
            .unwrap()
            .state = ProgramState::Working;
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert_eq!(element(&rt, &k).visible[3], 0., "manual scroll was undone");
}

#[test]
fn second_reporter_on_already_seen_pane_marks_done_again_without_read_back_noise() {
    let (mut ws, _rx) = sample();
    let word = format!("{}:word", key(&ws, "done"));
    for active in ["done", "front"] {
        ws.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .active_window_id = Some(active.into());
        ws.track_activity(0);
    }
    let mut rt = runtime_at(ws, (1000., 740.));
    settle(&mut rt);
    assert!(!has(&rt, &word));
    rt.update(|ws, _| {
        let records = ws.hosts[0].model.activity.get_mut("done").unwrap();
        let mut next = records[""].clone();
        next.app = Some("codex".into());
        next.age = Some(Age::live(Instant::now()));
        records.insert("second".into(), next);
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert_eq!(element_text(&rt, &word), ["Done"]);
    rt.update(|ws, _| {
        let records = ws.hosts[0].model.activity.get_mut("done").unwrap();
        records.remove("second");
        let mut snapshot = records[""].clone();
        snapshot.live = false;
        records.insert("snapshot".into(), snapshot);
        ws.track_activity(0);
    });
    settle(&mut rt);
    assert!(!has(&rt, &word), "read-back must not re-latch unread Done");
}

#[test]
fn split_wait_keeps_merged_title_row_and_local_echo_while_gating_primary_paste_and_bare_mods() {
    use rex_rune::connection::Command;
    use rex_rune::settings::terminal::LocalEcho;
    use rune::{PhysicalInput, PhysicalKeyCode};

    let (mut ws, _rx) = sample();
    ws.unified_title = true;
    ws.settings.terminal.primary_selection = true;
    crate::app::select_copy::memory::set("primary-secret".into());
    let (send, received) = flume::unbounded();
    let _front = framed_terminal(&mut ws, "front", &send, b"$ echo ok\r\n$ ");
    let mut rt = polled_runtime_at(ws, (1024., 700.));
    rt.set_chrome_insets(super::title_row_tests::lights(76.));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    received.try_iter().count();

    assert!(has(&rt, "title-name") && has(&rt, "pane-actions:front"));

    // 1. Clicking an Activity row on another tab keeps the unified title row merged while
    // `awaiting_pane()` holds, without un-merging and re-merging `title-name` / `pane-actions`.
    let blocked = key(&rt.state, "blocked");
    click(&mut rt, &blocked);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(rt.state.navigation.awaiting_pane());
    assert_eq!(rt.state.focused_block().as_deref(), Some("front"));
    assert!(rt.state.input_block().is_none());
    assert!(has(&rt, "title-name") && has(&rt, "pane-actions:front"));

    // Bare modifier press produces no "Waiting for pane focus" notice.
    rt.state.notices.clear();
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::ShiftLeft,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Text(String::new()),
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        },
        None,
    );
    rt.frame(1. / 60.);
    assert!(rt.state.notices.is_empty());

    // Real character key and PRIMARY paste are both blocked and announce the wait.
    press(&mut rt, Key::Text("z".into()));
    assert!(
        rt.state
            .notices
            .iter()
            .any(|n| n.text.contains("Waiting for pane focus"))
    );
    rt.state.notices.clear();
    rt.update(|s, _| s.paste_primary("front"));
    if crate::app::platform::selection::AVAILABLE {
        assert!(
            rt.state
                .notices
                .iter()
                .any(|n| n.text.contains("Waiting for pane focus"))
        );
    }
    let leaked: Vec<_> = received
        .try_iter()
        .filter_map(|c| match c {
            HostCommand::Terminal {
                block,
                command: Command::Key(_) | Command::Paste(_),
                ..
            } => Some(block),
            _ => None,
        })
        .collect();
    assert!(leaked.is_empty(), "leaked input: {leaked:?}");

    // 2. While `pane_focus` is pending on a split tab, `app::poll` keeps `local_echo` on
    // `focused_block()` instead of wiping it while `input_block()` is None.
    let (mut split_ws, _split_rx) = with_split(0);
    let mut terminal = framed_terminal(&mut split_ws, "front", &send, b"$         \r\x1b[2C");
    split_ws.set_local_echo(LocalEcho::Always);
    {
        let mut renderer = rex_rune::terminal::Renderer::new().unwrap();
        let t = split_ws.active_terminal_mut().unwrap();
        t.echo_test_latency = Some(90);
        t.echo_test_clock = Some(Instant::now());
        let mut push_frame = |t: &mut crate::app::term::Term, out: &[u8]| {
            terminal.vt_write(out);
            let mut f = renderer.frame(&terminal).unwrap();
            f.viewport_active = true;
            f.output_position = t.frame.as_ref().map_or(1, |prev| prev.output_position + 1);
            t.connection.model.lock().unwrap().frame = Some(std::sync::Arc::new(f));
            t.refresh();
        };
        push_frame(t, b"");
        assert!(t.try_send(Command::Key(
            serde_json::json!({"key": "key_a", "text": "a", "action": "press"})
        )));
        push_frame(t, b"a");
        assert!(t.try_send(Command::Key(
            serde_json::json!({"key": "key_b", "text": "b", "action": "press"})
        )));
    }
    let mut split_rt = polled_runtime_at(split_ws, (1024., 700.));
    for _ in 0..4 {
        split_rt.frame(1. / 60.);
    }
    assert!(has(&split_rt, "gfront/local-echo"));
    split_rt.update(|s, _| {
        let split_target = s
            .activity_processes()
            .into_iter()
            .find(|p| p.target.block == "split")
            .unwrap()
            .target;
        s.focus_activity_pane(split_target);
    });
    for _ in 0..4 {
        split_rt.frame(1. / 60.);
    }
    assert!(split_rt.state.navigation.awaiting_pane());
    assert!(split_rt.state.input_block().is_none());
    assert_eq!(split_rt.state.focused_block().as_deref(), Some("front"));
    assert!(has(&split_rt, "gfront/local-echo"));
}

#[test]
fn navigating_elsewhere_before_focus_confirms_does_not_warn() {
    let (mut rt, _rx, id) = select_split();
    rt.update(|ws, tx| {
        ws.hosts[0].model.navigation_result = Some((id, true));
        ws.observe_navigation();
        let focus_id = ws.navigation.pane_focus.as_ref().unwrap().id;

        // Person navigates away to `idle` before `pane_focus` finishes.
        ws.select_window(0, "s".into(), "idle".into(), tx);
        let next_nav = ws.navigation.pending.as_ref().unwrap().id;
        ws.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .active_window_id = Some("idle".into());
        ws.hosts[0].model.navigation_result = Some((next_nav, true));
        ws.observe_navigation();
        ws.notices.clear();

        // Worker confirms the earlier split focus: no bogus warning since focus moved on.
        ws.hosts[0].model.pane_focus_result = Some((focus_id, true));
        ws.observe_navigation();
        assert!(ws.navigation.pane_focus.is_none());
        assert!(
            !ws.notices
                .iter()
                .any(|n| n.text.contains("Could not confirm pane focus")),
            "{:?}",
            ws.notices.iter().map(|n| &n.text).collect::<Vec<_>>()
        );
    });
}

#[test]
fn activity_filter_button_keeps_the_host_filter_summary() {
    use rex_rune::settings::HostFilter;
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.interface.sidebar_activity = true;
    let ep0 = ws.settings.hosts[0].endpoint.clone();
    let mut rt = runtime_at(ws, (1024., 700.));

    for (filter, expected) in [
        (HostFilter::All, "Filter activity"),
        (HostFilter::Online, "Filter activity · Online Hosts"),
        (
            HostFilter::Selected([ep0].into()),
            "Filter activity · 1 selected",
        ),
    ] {
        rt.update(|s, _| s.settings.sidebar_host_filter = filter);
        settle(&mut rt);
        let button = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("sidebar-host-filter"))
            .unwrap();
        assert_eq!(button.label.as_deref(), Some(expected));
        assert_eq!(button.help.as_deref(), Some(expected));
    }
}

#[test]
#[ignore = "run individually with REX_TEST_SNAP_DIR"]
fn activity_sidebar_draw() {
    let mut camera = Camera::new().expect("REX_TEST_SNAP_DIR");
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let (mut ws, _rx) = sample();
    ws.settings.interface.keep_tabs_in_toolbar = true;
    let m = &mut ws.hosts[0].model;
    m.views.get_mut("s").unwrap().windows[1].label = Some("Sidebar".into());
    m.titles
        .insert("blocked".into(), ("Restore split layouts".into(), None));
    let size = (1120., 720.);
    ws.viewport = [size.0, size.1];
    let sender = ws.hosts[0].connection.commands.clone();
    let _terminal = framed_terminal(
        &mut ws,
        "front",
        &sender,
        b"$ cargo test --locked terminals_tests\r\n\r\ntest result: ok. 19 passed\r\n$ ",
    );
    let mut rt = studio(ws, size, Env::new(true, 1.), true);
    rt.on_key = Some(crate::app::input::on_window_key);
    settle(&mut rt);
    camera.snap(&mut rt, "activity-priority-with-toolbar");
    choose_filter(&mut rt, "Group by Session");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "activity-session-with-toolbar");
    choose_filter(&mut rt, "Group by Priority");
    click(&mut rt, "sidebar-host-filter");
    settle(&mut rt);
    camera.snap(&mut rt, "activity-filter");
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    click(&mut rt, "sidebar-activity-eye");
    rt.pointer_move(2., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "all-tabs-with-toolbar");
}
