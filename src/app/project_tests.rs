//! Project launches, with the same multi-host tabs as the sidebar tests.
use super::*;
use crate::app::tests::pane_verb_tests::{Camera, studio};
use rex_rune::connection::{
    keymap::Snapshot,
    projects::{self, Agent, Catalog, Request, Target},
};
use rexrs::api::client::{InspectResponseAction, KeymapResponse};

fn projects() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = drawn_terminals();
    ws.settings.project_host = Some("build-server".into());
    ws.settings.pinned_projects = vec!["team/editor".into(), "studio/tools".into()];
    for (host, config) in ws.hosts.iter_mut().zip(&mut ws.settings.hosts) {
        config.session_directory = Some("/repos".into());
        let reply = KeymapResponse {
            actions: vec![InspectResponseAction::new(projects::ACTION).kind("lua")],
            ..Default::default()
        };
        host.model.keymap = Some(std::sync::Arc::new(Snapshot {
            generation: ws.keymap_generation,
            resolved: rex_rune::keymap::Resolved::from_server(
                &reply,
                &ws.settings.shortcut_file.overrides,
            ),
            reply,
        }));
    }
    for (h, block, name, repo, branch) in [
        (0, "s-0-0", "Keyboard shortcuts", "team/editor", "next-tab"),
        (
            1,
            "s-1-0",
            "Sidebar spacing",
            "team/editor",
            "sidebar-spacing",
        ),
        (1, "other-1-0", "Search index", "team/search", "file-search"),
        (0, "other-1-0", "Menu labels", "team/tools", "labels"),
        (0, "third-1-0", "Archive", "team/editor", "archived"),
    ] {
        report(
            &mut ws,
            h,
            block,
            process(
                "codex",
                &format!("/repos/{repo}/.claude/worktrees/{branch}"),
            ),
        );
        report(&mut ws, h, block, title(name));
    }
    (ws, rx)
}

fn request(rx: &flume::Receiver<HostCommand>) -> Request {
    rx.try_iter()
        .find_map(|cmd| match cmd {
            HostCommand::Project { request, .. } => Some(*request),
            _ => None,
        })
        .expect("project request")
}

fn reply(rx: &flume::Receiver<HostCommand>) {
    let Request::List(reply) = request(rx) else {
        panic!("a catalog, not a launch")
    };
    reply
        .send(Ok(Catalog {
            projects: [
                "team/editor",
                "studio/tools",
                "team/tools",
                "team/search",
                "studio/kernel",
                "team/releases",
                "tools/media",
                "studio/docs",
                "examples/editor-kit",
                "studio/site",
                "team/workspace",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            agents: vec![Agent::Codex, Agent::Claude, Agent::Agy],
            without_project: true,
        }))
        .unwrap();
}

fn click_server(rt: &mut Runtime<Workspace>, index: usize) {
    let id = rt.state.hosts[index].id;
    click(rt, &format!("open-projects:{}", id.0));
    settle(rt);
}

#[test]
fn a_sidebar_icon_limits_projects_and_agents_to_one_server() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    click_server(&mut rt, 0);
    assert_eq!(element_text(&rt, "project-host"), ["laptop"]);
    let Request::List(list) = request(&rx[0]) else {
        panic!()
    };
    list.send(Ok(Catalog {
        projects: vec!["team/editor".into()],
        agents: vec![Agent::Codex],
        without_project: false,
    }))
    .unwrap();
    reply(&rx[1]);
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    settle(&mut rt);
    assert_eq!(keys(&rt, "project:"), ["project:team/editor"]);
    assert_eq!(keys(&rt, "agent:").len(), 1);
    // Switch back from a project found only on the second server.
    let switch = |rt: &mut Runtime<Workspace>, index: usize| {
        click(rt, "project-host");
        let id = rt.state.hosts[index].id;
        click(rt, &format!("project-server:{}", id.0));
        settle(rt);
    };
    switch(&mut rt, 1);
    click(&mut rt, "project:team/search");
    switch(&mut rt, 0);
    assert_eq!(keys(&rt, "agent:").len(), 1);

    switch(&mut rt, 1);
    click(&mut rt, "project:team/search");
    click(&mut rt, "project-task");
    rt.ime(rune::Ime::Commit("Refresh the index".into()));
    switch(&mut rt, 0);
    assert_eq!(
        element_text(&rt, "project-empty"),
        ["Choose a project on this server"]
    );
    press(&mut rt, Key::Enter);
    assert!(
        !rx[0]
            .try_iter()
            .any(|c| matches!(c, HostCommand::Project { .. }))
    );
    click(&mut rt, "project:team/editor");
    press(&mut rt, Key::Enter);
    let Request::Start { target, task, .. } = request(&rx[0]) else {
        panic!()
    };
    assert_eq!(task, "Refresh the index");
    assert_eq!(target, Target::Project("team/editor".into()));
    assert!(
        !rx[1]
            .try_iter()
            .any(|c| matches!(c, HostCommand::Project { .. }))
    );
}

fn ready(rt: &mut Runtime<Workspace>, rx: &[flume::Receiver<HostCommand>]) {
    settle(rt);
    rt.update(|s, _| s.open_projects());
    assert!(
        matches!(
            rt.state.panel.as_ref().map(|p| &p.kind),
            Some(PanelKind::Projects(_))
        ),
        "Open project did not open the browser"
    );
    rx.iter().for_each(reply);
    rt.update(|s, tx| {
        assert!(s.poll_projects(tx));
    });
    settle(rt);
}

// The list may arrive before or after the shortcut. Neither the other
// server nor a refresh should block Enter on a ready destination.
#[test]
fn enter_opens_an_empty_agent_without_waiting_for_unrelated_servers() {
    for warm in [true, false] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, (800., 600.));
        rt.update(|s, tx| {
            s.poll_projects(tx);
        });
        if !warm {
            rt.update(|s, _| s.open_projects());
        }
        reply(&rx[1]);
        rt.update(|s, tx| {
            s.poll_projects(tx);
        });
        if warm {
            rt.update(|s, _| s.open_projects());
        }
        settle(&mut rt);
        rt.ime(rune::Ime::Commit("editor".into()));
        settle(&mut rt);
        assert!(has(&rt, "project:team/editor"));
        assert!(!keys(&rt, "agent:").is_empty());
        if warm {
            let Request::List(refresh) = request(&rx[1]) else {
                panic!()
            };
            refresh.send(Err("Refresh failed".into())).unwrap();
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
            settle(&mut rt);
            assert!(has(&rt, "project:team/editor"));
        }
        press(&mut rt, Key::Enter);
        let Request::Start { target, task, .. } = request(&rx[1]) else {
            panic!("Enter must start the highlighted project on its chosen host")
        };
        assert_eq!(target, Target::Project("team/editor".into()));
        assert!(task.is_empty());
        reply(&rx[0]);
    }
}

#[test]
fn clicking_a_search_result_resumes_the_exact_window_on_its_host() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (800., 600.));
    ready(&mut rt, &rx);
    assert_eq!(
        keys(&rt, "agent:").len(),
        2,
        "the background tab is not a candidate"
    );
    rt.ime(rune::Ime::Commit("sidebar-spacing".into()));
    settle(&mut rt);
    assert_eq!(keys(&rt, "project:"), ["project:team/editor"]);
    let first = &keys(&rt, "agent:")[0];
    click(&mut rt, first);
    assert!(rt.state.panel.is_none());
    assert_eq!(rt.state.active, 1);
    let destination = rx[1].try_iter().find_map(|cmd| match cmd {
        HostCommand::Navigate {
            session, window, ..
        } => Some((session, window)),
        _ => None,
    });
    assert_eq!(destination, Some(("s".to_owned(), Some(window_id("s", 1)))));
}

#[test]
fn pasting_in_project_search_and_task_waits_for_enter() {
    for shift in [false, true] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, (800., 600.));
        ready(&mut rt, &rx);
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        let paste = |rt: &mut Runtime<Workspace>, value| {
            clipboard.set_text(value);
            rt.key(KeyEvent {
                key: Key::Command('v'),
                mods: Mods {
                    cmd: true,
                    shift,
                    ..Default::default()
                },
            });
            settle(rt);
        };
        paste(&mut rt, "team/search");
        assert_eq!(keys(&rt, "project:"), ["project:team/search"]);
        press(&mut rt, Key::Tab);
        paste(&mut rt, "\nReview  'café'\r\nand the\nsearch index\r\n");
        assert_eq!(
            rt.state.panel.as_ref().unwrap().inputs[1].text,
            "Review  'café' and the search index"
        );
        assert!(rt.state.project_launch.is_none());
    }
}

#[test]
fn new_task_prefers_the_configured_host_and_preserves_the_text_on_failure() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (640., 480.));
    ready(&mut rt, &rx);
    press(&mut rt, Key::Tab);
    assert!(
        focused(&rt)
            .as_deref()
            .unwrap_or("")
            .contains("project-task"),
        "{:?}",
        focused(&rt)
    );
    press(&mut rt, Key::Tab);
    assert!(focused(&rt).unwrap().ends_with("/project-host"));
    press(&mut rt, Key::Enter);
    let current = format!("project-server:{}", rt.state.hosts[1].id.0);
    assert!(
        focused(&rt).unwrap().ends_with(&current),
        "{:?} should keep {current}",
        focused(&rt)
    );
    press(&mut rt, Key::Enter);
    click(&mut rt, "project-task");
    let task = "A fix for 'quoted' text";
    rt.ime(rune::Ime::Commit(task.into()));
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Enter);
    let Request::Start {
        target: Target::Project(project),
        agent,
        task: prompt,
        reply,
    } = request(&rx[1])
    else {
        panic!()
    };
    assert_eq!(project, "team/editor");
    assert_eq!(prompt, task);
    assert_eq!(agent, Agent::Codex);
    assert!(
        rx.iter()
            .flat_map(|q| q.try_iter())
            .all(|cmd| !matches!(cmd, HostCommand::Project { .. }))
    );
    reply.send(Err("Fetch failed".into())).unwrap();
    rt.update(|s, tx| {
        assert!(s.poll_projects(tx));
    });
    let panel = rt.state.panel.as_ref().unwrap();
    assert_eq!(panel.error.as_deref(), Some("Fetch failed"));
    assert_eq!(panel.inputs[1].text, task);
}

/// The selection must not follow row zero while a second host loads.
#[test]
fn catalog_order_never_redirects_a_task_or_replays_a_launch() {
    for (first, general) in [(0, false), (1, false), (0, true), (1, true)] {
        for (warm, reconnect) in [(true, true), (true, false), (false, true), (false, false)] {
            let (mut ws, rx) = projects();
            ws.settings.pinned_projects = vec!["team/search".into()];
            let mut rt = runtime_at(ws, (800., 600.));
            // A warm catalog must follow the same ordering rules as a cold one.
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
            if !warm {
                rt.update(|s, _| s.open_projects());
            }
            let Request::List(list) = request(&rx[first]) else {
                panic!()
            };
            list.send(Ok(Catalog {
                projects: vec!["team/editor".into()],
                agents: vec![Agent::Codex],
                without_project: true,
            }))
            .unwrap();
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
            if warm {
                rt.update(|s, _| s.open_projects());
            }
            settle(&mut rt);
            let expected = if general {
                press(&mut rt, Key::Up);
                settle(&mut rt);
                assert!(!has(&rt, "project-pin"));
                Target::NoProject
            } else {
                Target::Project("team/editor".into())
            };
            press(&mut rt, Key::Tab);
            assert!(
                focused(&rt)
                    .as_deref()
                    .is_some_and(|f| f.contains("project-task")),
                "{:?}",
                focused(&rt)
            );
            rt.ime(rune::Ime::Commit("Fix the cursor".into()));
            reply(&rx[1 - first]);
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
            settle(&mut rt);
            if warm {
                reply(&rx[first]);
                rt.update(|s, tx| {
                    s.poll_projects(tx);
                });
                settle(&mut rt);
            }
            press(&mut rt, Key::Enter);
            let Request::Start {
                target,
                task,
                reply,
                ..
            } = request(&rx[1])
            else {
                panic!()
            };
            assert_eq!(
                target, expected,
                "first {first}, warm {warm}, reconnect {reconnect}"
            );
            assert_eq!(task, "Fix the cursor");
            if reconnect {
                rt.update(|s, _| s.hosts[1].model.connection_epoch += 1);
            }
            reply
                .send(Ok(projects::Opened {
                    session_id: "new".into(),
                    window_id: "tab".into(),
                    warning: Some("Check the lock".into()),
                }))
                .unwrap();
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
            assert!(rt.state.panel.is_some());
            assert_eq!(rt.state.navigation.pending.is_none(), reconnect);
            assert_eq!(rt.state.active, usize::from(!reconnect));
            if !reconnect {
                rt.update(|s, tx| {
                    let id = s.navigation.pending.as_ref().unwrap().id;
                    s.observe_navigation();
                    s.follow_screen(tx);
                    assert_eq!(
                        s.navigation.pending.as_ref().map(|p| p.id),
                        Some(id),
                        "stale sidebar redirected the launch"
                    );
                    s.poll_projects(tx);
                    assert!(s.panel.is_some());
                    s.hosts[1].model.navigation_result = Some((id, false));
                    s.observe_navigation();
                    s.poll_projects(tx);
                });
                assert!(rt.state.panel.is_none());
                assert!(rt.state.project_launch.is_none());
            }
            assert_eq!(
                rt.state.notices.iter().any(|n| n.text == "Check the lock"),
                !reconnect
            );
            for q in &rx {
                for command in q.try_iter() {
                    if let HostCommand::Project { request, .. } = command {
                        assert!(matches!(*request, Request::List(_)));
                    }
                }
            }
        }
    }
}

#[test]
fn no_project_lists_agents_and_only_starts_on_a_server_that_offers_it() {
    let (mut ws, rx) = projects();
    ws.hosts[0].model.sessions[0].label = projects::NO_PROJECT.into();
    ws.open_projects();
    let mut rt = runtime_at(ws, (800., 600.));
    for (i, queue) in rx.iter().enumerate() {
        let Request::List(list) = request(queue) else {
            panic!()
        };
        list.send(Ok(Catalog {
            projects: Vec::new(),
            agents: vec![Agent::Codex],
            without_project: i == 0,
        }))
        .unwrap();
    }
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    settle(&mut rt);
    assert_eq!(keys(&rt, "project:"), ["project:No project"]);
    assert!(!keys(&rt, "agent:").is_empty());
    assert!(has(&rt, "project-error"));
    click(&mut rt, "project:No project");
    assert!(focused(&rt).is_some_and(|id| id.contains("project-task")));
    press(&mut rt, Key::Enter);
    assert!(
        rx.iter()
            .flat_map(|q| q.try_iter())
            .all(|cmd| !matches!(cmd, HostCommand::Project { .. }))
    );
    click(&mut rt, "project-host");
    let host = format!("project-server:{}", rt.state.hosts[0].id.0);
    click(&mut rt, &host);
    click(&mut rt, "project-start");
    let Request::Start { target, task, .. } = request(&rx[0]) else {
        panic!()
    };
    assert_eq!(target, Target::NoProject);
    assert!(task.is_empty());
}

#[test]
fn a_disconnected_default_cannot_send_a_draft_to_another_host() {
    let (mut ws, rx) = projects();
    ws.hosts[1].model.connected = false;
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    click_server(&mut rt, 1);
    reply(&rx[0]);
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    settle(&mut rt);
    press(&mut rt, Key::Tab);
    rt.ime(rune::Ime::Commit("New task".into()));
    press(&mut rt, Key::Enter);
    assert!(
        rx.iter()
            .flat_map(|q| q.try_iter())
            .all(|cmd| !matches!(cmd, HostCommand::Project { .. }))
    );
    click(&mut rt, "project-host");
    let choice = format!("project-server:{}", rt.state.hosts[0].id.0);
    click(&mut rt, &choice);
    click(&mut rt, "project-start");
    let Request::Start {
        target: Target::Project(project),
        task,
        ..
    } = request(&rx[0])
    else {
        panic!()
    };
    assert_eq!(project, "team/editor");
    assert_eq!(task, "New task");
}

#[test]
fn duplicate_names_keep_their_owner_when_pinned_and_started() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (800., 600.));
    ready(&mut rt, &rx);
    rt.ime(rune::Ime::Commit("tools".into()));
    settle(&mut rt);
    click(&mut rt, "project:team/tools");
    assert_eq!(keys(&rt, "agent:").len(), 1);
    click(&mut rt, "project-pin");
    assert!(
        rt.state
            .settings
            .pinned_projects
            .contains(&"team/tools".into())
    );
    click(&mut rt, "project:studio/tools");
    assert!(keys(&rt, "agent:").is_empty());
    click(&mut rt, "project-start");
    let Request::Start {
        target: Target::Project(project),
        ..
    } = request(&rx[1])
    else {
        panic!()
    };
    assert_eq!(project, "studio/tools");
}

#[test]
fn project_browser_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    for (size, light) in [((1120., 720.), false), ((640., 480.), true)] {
        let (mut ws, rx) = projects();
        if light {
            ws.chrome.palette = crate::app::theme::palette_of(
                &rex_rune::chrome_theme::ChromeTheme::from_id("catppuccin_latte"),
            );
        }
        ws.viewport = [size.0, size.1];
        let mut rt = studio(ws, size, Env::new(!light, 1.), true);
        ready(&mut rt, &rx);
        camera.snap(&mut rt, if light { "projects-small" } else { "projects" });
        click(&mut rt, "project-host");
        settle(&mut rt);
        camera.snap(&mut rt, if light { "servers-small" } else { "servers" });
        rt.update(|s, tx| s.close_panel(tx));
        settle(&mut rt);
        click_server(&mut rt, 1);
        camera.snap(
            &mut rt,
            if light {
                "server-projects-small"
            } else {
                "server-projects"
            },
        );
        click(&mut rt, "project-start");
        settle(&mut rt);
        camera.snap(&mut rt, if light { "starting-small" } else { "starting" });
    }
}

#[test]
fn shift_tab_and_arrows_reach_the_other_agent_without_starting_a_task() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (800., 600.));
    ready(&mut rt, &rx);
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    let first = focused(&rt).expect("first agent");
    assert!(first.contains("agent:"), "{first}");
    press(&mut rt, Key::Down);
    let next = focused(&rt).expect("next agent");
    assert!(
        next.contains("agent:") && next != first,
        "{first} to {next}"
    );
    press(&mut rt, Key::Enter);
    assert!(rt.state.panel.is_none());
    assert!(
        rx.iter()
            .flat_map(|r| r.try_iter())
            .all(|cmd| !matches!(cmd, HostCommand::Project { .. }))
    );
}

#[test]
fn closing_the_project_browser_does_not_lose_the_launch_or_steal_focus_when_it_finishes() {
    for success in [true, false] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, (800., 600.));
        ready(&mut rt, &rx);
        click(&mut rt, "project:team/search");
        press(&mut rt, Key::Tab);
        rt.ime(rune::Ime::Commit("Rebuild the index".into()));
        press(&mut rt, Key::Enter);
        let Request::Start { reply, .. } = request(&rx[1]) else {
            panic!()
        };
        press(&mut rt, Key::Escape);
        assert!(rt.state.panel.is_none());
        click_server(&mut rt, 1);
        assert!(rt.state.panel.is_none(), "a launch is still in progress");
        let outcome = if success {
            Ok(projects::Opened {
                session_id: "new".into(),
                window_id: "tab".into(),
                warning: Some("Check the lock".into()),
            })
        } else {
            Err("Fetch failed".into())
        };
        reply.send(outcome).unwrap();
        rt.update(|s, tx| {
            assert!(s.poll_projects(tx));
        });
        assert_eq!(rt.state.active, 0);
        let message = if success {
            "Check the lock"
        } else {
            "team/search · Fetch failed"
        };
        assert!(rt.state.notices.iter().any(|n| n.text == message));
        assert!(rx.iter().flat_map(|q| q.try_iter()).all(|cmd| !matches!(
            cmd,
            HostCommand::Navigate { .. } | HostCommand::Project { .. }
        )));
        if !success {
            // Another server must not take over the failed launch or discard its text.
            click_server(&mut rt, 0);
            assert_eq!(element_text(&rt, "project-host"), ["laptop"]);
            assert!(rt.state.panel.as_ref().unwrap().inputs[1].text.is_empty());
            self::reply(&rx[0]);
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
            press(&mut rt, Key::Escape);
        }
        click_server(&mut rt, 1);
        let draft = &rt.state.panel.as_ref().unwrap().inputs[1].text;
        if success {
            assert!(draft.is_empty());
        } else {
            assert_eq!(draft, "Rebuild the index");
            self::reply(&rx[1]);
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
            settle(&mut rt);
            click(&mut rt, "project-start");
            let Request::Start {
                target: Target::Project(project),
                task,
                ..
            } = request(&rx[1])
            else {
                panic!()
            };
            assert_eq!(project, "team/search");
            assert_eq!(task, "Rebuild the index");
        }
    }
}

#[test]
fn starting_an_agent_hands_the_keyboard_only_to_its_live_terminal() {
    for stream_first in [false, true] {
        for (mac, workspace) in [(false, false), (true, false), (false, true)] {
            let (mut ws, rx) = projects();
            ws.settings.project_host = None;
            ws.option_choice = mac;
            ws.settings.experimental.multi_server_workspaces = workspace;
            let (old, previous) = flume::unbounded();
            live_terminal(&mut ws, "s-0-0", &old);
            let mut rt = runtime_at(ws, (800., 600.));
            if workspace {
                rt.update(|s, tx| {
                    s.hosts[0]
                        .model
                        .views
                        .get_mut("s")
                        .unwrap()
                        .windows
                        .truncate(1);
                    s.split_workspace(rex_rune::slots::SplitAxis::Horizontal, tx);
                    s.focus_slot(s.slots.leaves[0].id, tx);
                });
                assert!(rt.state.slots.has_siblings());
            }
            ready(&mut rt, &rx);
            rt.poll = Some(crate::app::poll);
            press(&mut rt, Key::Enter);
            assert!(has(&rt, "project-starting"));
            let Request::Start { reply, .. } = request(&rx[0]) else {
                panic!()
            };
            let window = window_id("s", 1);
            reply
                .send(Ok(projects::Opened {
                    session_id: "s".into(),
                    window_id: window.clone(),
                    warning: None,
                }))
                .unwrap();
            settle(&mut rt);
            assert!(
                rt.state.panel.is_some(),
                "workspace closed the picker early"
            );
            let id = rt.state.navigation.pending.as_ref().unwrap().id;
            rt.update(|s, tx| {
                s.observe_navigation();
                s.follow_screen(tx);
            });
            let (new, started) = flume::unbounded();
            for stream in [stream_first, !stream_first] {
                press(&mut rt, Key::Text("x".into()));
                assert!(sent_keys(&previous).is_empty(), "typed into the old agent");
                assert!(rt.state.panel.is_some());
                rt.update(|s, tx| {
                    if stream {
                        live_terminal(s, "s-1-0", &new);
                    } else {
                        let model = &mut s.hosts[0].model;
                        let layout = model.views.get_mut("s").unwrap();
                        *layout = serde_json::from_value(view("s")).unwrap();
                        layout.active_window_id = Some(window.clone());
                        model.navigation_result = Some((id, true));
                        s.settle_slot_navigation(0, tx);
                        s.observe_navigation();
                    }
                });
                rt.frame(1. / 60.);
            }
            assert!(rt.state.panel.is_none());
            assert_eq!(rt.state.slots.has_siblings(), workspace);
            if mac {
                assert_eq!(
                    focused(&rt).as_deref(),
                    Some(crate::app::input::TERMINAL_FOCUS)
                );
            }
            press(&mut rt, Key::Text("a".into()));
            assert_eq!(sent_keys(&started).len(), 1);
            assert!(sent_keys(&previous).is_empty());
        }
    }
}
