//! Project launches, with the same multi-host tabs as the sidebar tests.
use super::*;
use crate::app::tests::pane_verb_tests::{Camera, rect, studio};
use rex_rune::connection::{
    keymap::Snapshot,
    projects::{self, Agent, Catalog, Request, Target},
};
use rexrs::api::client::{InspectResponseAction, KeymapResponse};
use serde_json::json;

#[cfg(target_os = "linux")]
#[path = "own_tests/project_voice.rs"]
mod voice_tests;

pub(super) fn projects() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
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
        (0, "s-0-0", "Live preview", "team/editor", "live-preview"),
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

/// What a server offers. An older one names no models and takes an effort only for Codex.
pub(super) fn catalog(paths: &[&str], agents: &[Agent], models: bool) -> Catalog {
    let mut reply = json!({"projects": paths, "agents": agents, "codex_effort": true});
    if models {
        let all = ["low", "medium", "high", "xhigh", "max", "ultra"];
        let names = ["Low", "Medium", "High", "Extra high", "Max", "Ultra"];
        reply["efforts"] = all
            .iter()
            .zip(names)
            .map(|(id, name)| json!({"id": id, "name": name}))
            .collect();
        // As many as the agents name today.
        let models = |list: &[(&str, &str, usize)]| -> serde_json::Value {
            list.iter()
                .map(|(id, name, n)| json!({"id": id, "name": name, "efforts": all[..*n]}))
                .collect()
        };
        reply["choices"] = json!({
            "codex": {"model": "gpt-6.3-astra", "effort": "high", "models": models(&[
                ("gpt-6.3-astra", "GPT-6.3 Astra", 6),
                ("gpt-6.2-astra", "GPT-6.2 Astra", 6),
                ("gpt-6.2-sol", "GPT-6.2 Sol", 6),
                ("gpt-6.1-terra", "GPT-6.1 Terra", 6),
                ("gpt-6.1-sol", "GPT-6.1 Sol", 6),
                ("gpt-6-astra", "GPT-6 Astra", 6),
                ("gpt-6-sol", "GPT-6 Sol", 6),
                ("gpt-6-luna", "GPT-6 Luna", 5),
                ("gpt-5.6-sol", "GPT-5.6 Sol", 6),
                ("gpt-5.6-terra", "GPT-5.6 Terra", 6),
                ("gpt-5.6-luna", "GPT-5.6 Luna", 5),
            ])},
            "claude": {"model": "opus", "effort": "high", "models": models(&[
                ("opus", "Opus", 5),
                ("fable", "Fable", 5),
                ("sonnet", "Sonnet", 5),
                ("haiku", "Haiku", 5),
            ])},
            "agy": {"model": "gemini-4-neon", "effort": "high", "models": models(&[
                ("gemini-4-neon", "Gemini Neon", 4),
                ("gemini-4-carbon", "Gemini Carbon", 3),
                ("gemini-helium", "Gemini Helium", 4),
                ("gemini-4-hydrogen", "Gemini Hydrogen", 4),
                ("gemini-pro-orchestrator-neon", "Orchestrator (Neon)", 0),
                ("gemini-pro-orchestrator", "Orchestrator (Carbon)", 0),
                ("claude-opus-5-5", "Claude Opus 5.5", 3),
                ("claude-sonnet-5-5", "Claude Sonnet 5.5", 3),
            ])},
        });
    }
    serde_json::from_value(reply).unwrap()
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
    let paths = [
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
    ];
    reply
        .send(Ok(Catalog {
            without_project: true,
            ..catalog(&paths, &[Agent::Codex, Agent::Claude, Agent::Agy], true)
        }))
        .unwrap();
}

fn click_server(rt: &mut Runtime<Workspace>, index: usize) {
    let id = rt.state.hosts[index].id;
    click(rt, &format!("open-projects:{}", id.0));
    settle(rt);
}

fn scoped_projects() -> (Runtime<Workspace>, Vec<flume::Receiver<HostCommand>>) {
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
        ..Default::default()
    }))
    .unwrap();
    reply(&rx[1]);
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    settle(&mut rt);
    assert_eq!(keys(&rt, "project:"), ["project:team/editor"]);
    assert!(!has(&rt, "project-effort"));
    (rt, rx)
}

fn switch_server(rt: &mut Runtime<Workspace>, index: usize) {
    click(rt, "project-host");
    let id = rt.state.hosts[index].id;
    click(rt, &format!("project-server:{}", id.0));
    settle(rt);
}

/// Opens the model list and takes the first match.
fn choose_model(rt: &mut Runtime<Workspace>, search: &str) {
    click(rt, "project-model");
    rt.ime(rune::Ime::Commit(search.into()));
    settle(rt);
    press(rt, Key::Enter);
}

#[test]
fn typing_after_a_server_cycle_pins_the_new_project() {
    let (mut rt, _rx) = scoped_projects();
    switch_server(&mut rt, 1);
    click(&mut rt, "project:team/search");
    click(&mut rt, "project-task");
    rt.key(KeyEvent {
        key: Key::Text("s".into()),
        mods: Mods {
            alt: !rex_rune::keymap::command_key(),
            ctrl: rex_rune::keymap::command_key(),
            ..Default::default()
        },
    });
    settle(&mut rt);
    assert_eq!(element_text(&rt, "project-host"), ["laptop"]);
    // Cycling the server kept focus. No new focus event pins this draft.
    rt.ime(rune::Ime::Commit("Keep this".into()));
    settle(&mut rt);
    assert_eq!(rt.state.panel.as_ref().unwrap().inputs[1].text, "Keep this");
    rt.update(|s, tx| {
        s.hosts[0].model.connected = false;
        s.poll_projects(tx);
    });
    assert_eq!(rt.state.panel.as_ref().unwrap().inputs[1].text, "Keep this");
}

#[test]
fn a_sidebar_icon_limits_projects_to_one_server() {
    let (mut rt, rx) = scoped_projects();
    // Switch back from a project found only on the second server.
    switch_server(&mut rt, 1);
    click(&mut rt, "project:team/search");
    switch_server(&mut rt, 0);
    assert_eq!(keys(&rt, "project:"), ["project:team/editor"]);

    switch_server(&mut rt, 1);
    click(&mut rt, "project:team/search");
    click(&mut rt, "project-task");
    rt.ime(rune::Ime::Commit("Refresh the index".into()));
    switch_server(&mut rt, 0);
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
fn pasting_in_project_search_and_task_waits_for_enter() {
    for (key, shift) in [('v', false), ('v', true), ('j', true)] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, (800., 600.));
        ready(&mut rt, &rx);
        let own = json!([{"keys": "ctrl+shift+j", "action": "pane.paste"}]);
        crate::app::tests::bindings_integration_tests::overrides(&mut rt.state, own);
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        let paste = |rt: &mut Runtime<Workspace>, value| {
            clipboard.set_text(value);
            rt.key(KeyEvent {
                key: Key::Command(key),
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
            "\nReview  'café'\nand the\nsearch index\n"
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
        model: None,
        effort: Some(effort),
        reply,
        origin: None,
        phone: false,
    } = request(&rx[1])
    else {
        panic!()
    };
    assert_eq!(effort, "high");
    assert_eq!(project, "team/editor");
    assert_eq!(prompt, task);
    assert_eq!(agent, Agent::Claude);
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
                without_project: true,
                ..catalog(&["team/editor"], &[Agent::Codex], false)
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
            // The agent runs either way, so its task never waits for another Enter.
            assert_eq!(rt.state.panel.is_none(), reconnect);
            assert!(!reconnect || rt.state.project_history.drafts.is_empty());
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
fn no_project_only_starts_on_a_server_that_offers_it() {
    let (mut ws, rx) = projects();
    ws.hosts[0].model.sessions[0].label = projects::NO_PROJECT.into();
    ws.open_projects();
    let mut rt = runtime_at(ws, (800., 600.));
    for (i, queue) in rx.iter().enumerate() {
        let Request::List(list) = request(queue) else {
            panic!()
        };
        list.send(Ok(Catalog {
            agents: vec![Agent::Codex],
            without_project: i == 0,
            ..Default::default()
        }))
        .unwrap();
    }
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    settle(&mut rt);
    assert_eq!(keys(&rt, "project:"), ["project:No project"]);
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
    // The sidebar finds running agents.
    rt.ime(rune::Ime::Commit("Menu labels".into()));
    settle(&mut rt);
    assert!(keys(&rt, "project:").is_empty());
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    rt.ime(rune::Ime::Commit("tools".into()));
    settle(&mut rt);
    click(&mut rt, "project:team/tools");
    click(&mut rt, "project-pin");
    assert!(
        rt.state
            .settings
            .pinned_projects
            .contains(&"team/tools".into())
    );
    click(&mut rt, "project:studio/tools");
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

const ORIGIN: &str = "https://example.com/team/phone.git";

/// "laptop" has team/phone, and "build-server" lacks it.
fn phone(origin: bool, clones: bool) -> [Catalog; 2] {
    let list = |paths: &[&str]| catalog(paths, &[Agent::Codex, Agent::Claude], true);
    let mut here = list(&["team/editor", "team/phone"]);
    if origin {
        here.origins = [("team/phone".into(), ORIGIN.into())].into();
    }
    let there = Catalog {
        clone: clones,
        ..list(&["team/editor"])
    };
    [here, there]
}

fn list(rt: &mut Runtime<Workspace>, rx: &[flume::Receiver<HostCommand>], catalogs: [Catalog; 2]) {
    for (rx, catalog) in rx.iter().zip(catalogs) {
        let Request::List(list) = request(rx) else {
            panic!("a catalog, not a launch")
        };
        list.send(Ok(catalog)).unwrap();
    }
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    settle(rt);
}

#[test]
fn a_server_clones_a_project_that_it_lacks_from_where_another_has_it() {
    for (origin, clones) in [(true, true), (false, true), (true, false)] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, (900., 640.));
        settle(&mut rt);
        rt.update(|s, _| s.open_projects());
        list(&mut rt, &rx, phone(origin, clones));
        assert!(!has(&rt, "project-clones"));
        click(&mut rt, "project:team/phone");
        settle(&mut rt);
        assert_eq!(element_text(&rt, "project-host"), ["build-server"]);
        click(&mut rt, "project-host");
        let id = rt.state.hosts[1].id.0;
        let status = element_text(&rt, &format!("project-server:{id}"));
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);
        let command = |rt: &mut Runtime<Workspace>| {
            rt.update(|s, _| s.open_projects());
            settle(rt);
            click(rt, "project:team/phone");
            press(rt, Key::Enter);
            rx[1].try_iter().find_map(|c| match c {
                HostCommand::Project { request, .. } => match *request {
                    Request::Start { target, origin, .. } => Some((target, origin)),
                    _ => None,
                },
                _ => None,
            })
        };
        if origin && clones {
            assert_eq!(status, ["build-server", "Will clone"]);
            let sent = command(&mut rt);
            let project = Target::Project("team/phone".into());
            assert_eq!(sent, Some((project, Some(ORIGIN.into()))));
        } else {
            assert_eq!(status, ["build-server", "No checkout"]);
            assert_eq!(command(&mut rt), None);
            assert_eq!(
                element_text(&rt, "project-error"),
                ["No checkout on build-server. Choose another server."]
            );
        }
        assert_eq!(has(&rt, "project-clones"), origin && clones);
    }
}

#[test]
fn a_checkout_that_the_server_has_is_never_cloned() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    settle(&mut rt);
    rt.update(|s, _| s.open_projects());
    let mut catalogs = phone(true, true);
    catalogs[0]
        .origins
        .insert("team/editor".into(), ORIGIN.into());
    list(&mut rt, &rx, catalogs);
    press(&mut rt, Key::Enter);
    let Request::Start { target, origin, .. } = request(&rx[1]) else {
        panic!()
    };
    assert_eq!((target.session(), origin), ("team/editor", None));
}

#[test]
fn a_project_opened_from_a_server_icon_goes_along_to_a_server_that_clones_it() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    click_server(&mut rt, 0);
    list(&mut rt, &rx, phone(true, true));
    click(&mut rt, "project:team/phone");
    click(&mut rt, "project-task");
    switch_server(&mut rt, 1);
    assert_eq!(element_text(&rt, "project-host"), ["build-server"]);
    assert!(has(&rt, "project-clones"));
    rt.ime(rune::Ime::Commit("Dim the lights".into()));
    press(&mut rt, Key::Enter);
    let Request::Start {
        target,
        origin,
        task,
        ..
    } = request(&rx[1])
    else {
        panic!()
    };
    assert_eq!(target.session(), "team/phone");
    assert_eq!(origin.as_deref(), Some(ORIGIN));
    assert_eq!(task, "Dim the lights");
    // The next project stays on the server that he chose.
    rt.update(|s, _| s.project_launch = None);
    click(&mut rt, "project:team/editor");
    assert_eq!(element_text(&rt, "project-host"), ["build-server"]);
}

#[test]
fn project_browser_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    for (size, light) in [((1120., 720.), false), ((640., 480.), true)] {
        let (mut ws, mut rx) = projects();
        let mut extra = workspace_hosts(4);
        ws.settings.hosts.extend(extra.settings.hosts.drain(2..));
        ws.hosts.extend(extra.hosts.drain(2..));
        for i in 2..4 {
            ws.hosts[i].model.connected = true;
            ws.hosts[i].model.keymap = ws.hosts[0].model.keymap.clone();
            rx.push(capture_host(&mut ws, i));
        }
        for (host, (label, icon)) in ws.settings.hosts.iter_mut().zip([
            ("laptop", "laptop"),
            ("build-server", "server"),
            ("desktop", "monitor"),
            ("cloud", "cloud"),
        ]) {
            host.label = label.into();
            host.icon = Some(icon.into());
        }
        if light {
            ws.chrome.palette = crate::app::theme::palette_of(
                &rex_rune::chrome_theme::ChromeTheme::from_id("catppuccin_latte"),
            );
        }
        for path in ["studio/docs", "team/search"] {
            ws.project_history.remember(
                std::time::SystemTime::now(),
                &rex_rune::settings::project_history::Choice {
                    target: Target::Project(path.into()),
                    endpoint: ws.settings.hosts[1].endpoint.clone(),
                },
            );
        }
        ws.viewport = [size.0, size.1];
        let mut rt = studio(ws, size, Env::new(!light, 1.), true);
        ready(&mut rt, &rx);
        camera.snap(&mut rt, if light { "projects-small" } else { "projects" });
        press(&mut rt, Key::Tab);
        rt.ime(rune::Ime::Commit("Keep the preview open while I edit. Refresh it when I save and show the latest changes without losing my place.".into()));
        settle(&mut rt);
        camera.snap(&mut rt, if light { "writing-small" } else { "writing" });
        click(&mut rt, "project-effort");
        settle(&mut rt);
        camera.snap(&mut rt, if light { "effort-small" } else { "effort" });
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
fn the_task_fills_the_pane_and_long_text_scrolls_above_the_controls() {
    for size in [(1120., 720.), (640., 480.)] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, size);
        ready(&mut rt, &rx);
        let pane = rect(&rt, "project-details");
        let task = rect(&rt, "project-task");
        let controls = rect(&rt, "project-controls");
        assert_eq!((task[0], task[2]), (pane[0], pane[2]));
        assert!(task[3] > pane[3] / 2., "{task:?} in {pane:?}");
        assert_eq!(task[1] + task[3], controls[1]);
        // The middle of the field is far below its first line.
        click(&mut rt, "project-task");
        assert!(focused(&rt).unwrap().contains("project-task"));
        rt.ime(rune::Ime::Commit("One line of a long task.\n".repeat(60)));
        settle(&mut rt);
        assert_eq!(rect(&rt, "project-task"), task);
        assert_eq!(rect(&rt, "project-controls"), controls);
        // The end of the text, where the caret is, stands at the end of the field.
        let inside = |key: &str| {
            let all = rt.elements().into_iter();
            let mut all = all.filter(|e| e.path.contains("/project-task/"));
            all.find(|e| e.key.as_deref() == Some(key)).unwrap().rect
        };
        let (view, text) = (inside("scroll"), inside("input"));
        assert!(text[3] > 2. * view[3], "{text:?} in {view:?}");
        assert_eq!(text[1] + text[3], view[1] + view[3]);
    }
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
        assert!(has(&rt, "project-task"), "can already start another task");
        self::reply(&rx[1]);
        rt.update(|s, tx| {
            s.poll_projects(tx);
        });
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
        assert!(rt.state.panel.as_ref().unwrap().inputs[1].text.is_empty());
        press(&mut rt, Key::Escape);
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
            assert!(rt.state.project_launch.is_some());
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

#[test]
fn project_shortcuts_keep_the_field_and_launch_only_on_enter() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    // Ctrl+A moves to the start of the line on Mac.
    let mac = rex_rune::keymap::command_key();
    let cycle = |rt: &mut Runtime<Workspace>, key: &str, shift| {
        let field = focused(rt);
        rt.key(KeyEvent {
            key: Key::Text(key.into()),
            mods: Mods {
                alt: !rex_rune::keymap::command_key(),
                ctrl: rex_rune::keymap::command_key(),
                shift,
                ..Default::default()
            },
        });
        settle(rt);
        assert_eq!(focused(rt), field);
        assert!(rt.state.project_launch.is_none());
    };
    rt.ime(rune::Ime::Commit("team/search".into()));
    cycle(&mut rt, "l", false);
    assert_eq!(element_text(&rt, "project-effort"), ["Extra high"]);
    cycle(&mut rt, "L", true);
    assert_eq!(element_text(&rt, "project-effort"), ["High"]);
    cycle(&mut rt, "s", false);
    assert_eq!(element_text(&rt, "project-host"), ["laptop"]);
    cycle(&mut rt, "m", false);
    assert_eq!(element_text(&rt, "project-model"), ["Fable"]);
    cycle(&mut rt, if mac { "G" } else { "A" }, true);
    assert_eq!(element_text(&rt, "project-model"), ["GPT-6.3 Astra"]);
    press(&mut rt, Key::Tab);
    rt.ime(rune::Ime::Commit("Check ".into()));
    cycle(&mut rt, if mac { "g" } else { "a" }, false);
    cycle(&mut rt, if mac { "g" } else { "a" }, false);
    cycle(&mut rt, "S", true);
    rt.ime(rune::Ime::Commit("index".into()));
    press(&mut rt, Key::Enter);
    let Request::Start {
        target,
        agent,
        task,
        ..
    } = request(&rx[1])
    else {
        panic!()
    };
    assert_eq!(target, Target::Project("team/search".into()));
    assert_eq!(agent, Agent::Agy);
    assert_eq!(task, "Check index");
    assert!(
        rx.iter()
            .flat_map(|r| r.try_iter())
            .all(|cmd| !matches!(cmd, HostCommand::Project { .. }))
    );
}

#[test]
fn a_choice_counts_for_one_task() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    let shown = |rt: &Runtime<Workspace>| {
        ["project-model", "project-effort"].map(|key| element_text(rt, key).join(" "))
    };
    let default = ["Opus", "High"];
    assert_eq!(shown(&rt), default);
    press(&mut rt, Key::Tab);
    rt.ime(rune::Ime::Commit("Check the sidebar".into()));
    choose_model(&mut rt, "6.3 astra");
    // Server, model, then effort.
    for _ in 0..3 {
        press(&mut rt, Key::Tab);
    }
    assert!(focused(&rt).unwrap().ends_with("project-effort"));
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Escape);
    assert_eq!(shown(&rt), ["GPT-6.3 Astra", "High"]);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    assert!(focused(&rt).unwrap().contains("project-task"));
    assert_eq!(shown(&rt), ["GPT-6.3 Astra", "Ultra"]);

    // Luna stops at Max. The pick stays, so a model with Ultra gets it back.
    choose_model(&mut rt, "luna");
    assert_eq!(shown(&rt), ["GPT-6 Luna", "Max"]);
    choose_model(&mut rt, "6.2 astra");
    assert_eq!(shown(&rt), ["GPT-6.2 Astra", "Ultra"]);

    // The choice waits with its unsent task, also over a restart.
    click(&mut rt, "project:team/search");
    assert_eq!(shown(&rt), default);
    click(&mut rt, "project:team/editor");
    assert_eq!(shown(&rt), ["GPT-6.2 Astra", "Ultra"]);
    press(&mut rt, Key::Escape);
    rt.state.save();
    let restored = relaunch(&rt.state).project_history.drafts.pop().unwrap();
    let (agent, pick) = restored.chosen.expect("the choice of the unsent task");
    assert_eq!(agent, Agent::Codex);
    assert_eq!(pick.model.as_deref(), Some("gpt-6.2-astra"));
    assert_eq!(pick.effort.as_deref(), Some("ultra"));
    ready(&mut rt, &rx);
    start_another(&mut rt);
    let Request::Start {
        agent: Agent::Codex,
        model: Some(model),
        effort: Some(effort),
        task,
        ..
    } = request(&rx[1])
    else {
        panic!()
    };
    assert_eq!(
        [model, effort, task],
        ["gpt-6.2-astra", "ultra", "Check the sidebar"]
    );
    settle(&mut rt);
    assert_eq!(shown(&rt), default, "the next task in the same project");
}

#[test]
fn a_choice_without_a_task_goes_along_until_the_browser_closes() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    choose_model(&mut rt, "sonnet");
    click(&mut rt, "project:team/search");
    assert_eq!(element_text(&rt, "project-model"), ["Sonnet"]);
    press(&mut rt, Key::Escape);
    rt.update(|s, _| s.open_projects());
    settle(&mut rt);
    click(&mut rt, "project:team/search");
    assert_eq!(element_text(&rt, "project-model"), ["Opus"]);
}

#[test]
fn the_model_list_finds_every_agent_from_the_keyboard() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (1024., 700.));
    ready(&mut rt, &rx);
    press(&mut rt, Key::Tab);
    rt.ime(rune::Ime::Commit("Keep the draft".into()));
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    assert_eq!(element_text(&rt, "project-host"), ["laptop"]);
    assert!(focused(&rt).unwrap().ends_with("project-model"));

    press(&mut rt, Key::Enter);
    assert!(focused(&rt).unwrap().contains("project-find-model"));
    rt.ime(rune::Ime::Commit("claude".into()));
    settle(&mut rt);
    // Antigravity runs Claude models too.
    let groups = ["project-group:Claude Code", "project-group:Antigravity"];
    assert_eq!(keys(&rt, "project-group:"), groups);
    press(&mut rt, Key::Escape);
    assert!(focused(&rt).unwrap().ends_with("project-model"));
    assert_eq!(element_text(&rt, "project-model"), ["Opus"]);

    press(&mut rt, Key::Enter);
    rt.ime(rune::Ime::Commit("claude".into()));
    settle(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(element_text(&rt, "project-model"), ["Fable"]);
    assert!(focused(&rt).unwrap().contains("project-task"));

    // Left and Right go to the default model of another agent.
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Left);
    press(&mut rt, Key::Enter);
    assert_eq!(element_text(&rt, "project-model"), ["GPT-6.3 Astra"]);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Enter);
    assert_eq!(element_text(&rt, "project-model"), ["Opus"]);

    // An orchestrator takes no effort, so the control goes.
    choose_model(&mut rt, "orchestrator");
    assert!(!has(&rt, "project-effort"));
    choose_model(&mut rt, "nothing like this");
    assert!(has(&rt, "project-options"), "a miss changes nothing");
    press(&mut rt, Key::Escape);
    choose_model(&mut rt, "opus");
    assert!(rt.state.project_launch.is_none());
    press(&mut rt, Key::Enter);
    let Request::Start {
        agent: Agent::Claude,
        model,
        task,
        ..
    } = request(&rx[0])
    else {
        panic!()
    };
    assert_eq!(model, None, "the server's own default");
    assert_eq!(task, "Keep the draft");
}

#[test]
fn a_search_from_the_end_of_the_model_list_shows_its_first_match() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (560., 420.));
    ready(&mut rt, &rx);
    choose_model(&mut rt, "orchestrator");
    click(&mut rt, "project-model");
    settle(&mut rt);
    let seen = |rt: &Runtime<Workspace>| {
        let [_, top, _, height] = rect(rt, "project-options");
        let [_, row, _, _] = rect(rt, "project-found:0");
        (top..top + height).contains(&row)
    };
    assert!(!seen(&rt), "the list opens at the current model");
    rt.ime(rune::Ime::Commit("g".into()));
    settle(&mut rt);
    assert!(seen(&rt));
}

#[test]
fn a_server_without_models_offers_its_agents() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    settle(&mut rt);
    rt.update(|s, _| s.open_projects());
    for queue in &rx {
        let Request::List(list) = request(queue) else {
            panic!()
        };
        let agents = [Agent::Codex, Agent::Claude];
        list.send(Ok(catalog(&["team/editor"], &agents, false)))
            .unwrap();
    }
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    settle(&mut rt);
    assert_eq!(element_text(&rt, "project-model"), ["Claude Code"]);
    assert!(!has(&rt, "project-effort"));
    choose_model(&mut rt, "codex");
    assert_eq!(element_text(&rt, "project-model"), ["Codex"]);
    assert_eq!(element_text(&rt, "project-effort"), ["High"]);
    press(&mut rt, Key::Enter);
    let Request::Start {
        agent: Agent::Codex,
        model: None,
        effort: Some(effort),
        ..
    } = request(&rx[1])
    else {
        panic!()
    };
    assert_eq!(effort, "high");
}

#[test]
fn dismissing_the_server_menu_keeps_a_multiline_draft() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (640., 480.));
    ready(&mut rt, &rx);
    press(&mut rt, Key::Tab);
    rt.ime(rune::Ime::Commit("Check the preview.".into()));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift: true,
            ..Default::default()
        },
    });
    rt.ime(rune::Ime::Commit("Keep the layout.".into()));
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Escape);
    assert!(focused(&rt).unwrap().ends_with("/project-host"));
    assert_eq!(element_text(&rt, "project-host"), ["build-server"]);
    assert!(!has(&rt, "project-options"));
    click(&mut rt, "project-host");
    assert!(has(&rt, "project-options"));
    click(&mut rt, "project-task");
    assert!(!has(&rt, "project-options"));
    press(&mut rt, Key::Enter);
    let Request::Start { task, .. } = request(&rx[1]) else {
        panic!()
    };
    assert_eq!(task, "Check the preview.\nKeep the layout.");
}

#[test]
fn unavailable_projects_do_not_count_towards_recent_rows() {
    let (mut ws, rx) = projects();
    for path in [
        "team/workspace",
        "missing/a",
        "missing/b",
        "missing/c",
        "missing/d",
        "missing/e",
    ] {
        ws.project_history.remember(
            std::time::SystemTime::now(),
            &rex_rune::settings::project_history::Choice {
                target: Target::Project(path.into()),
                endpoint: ws.settings.hosts[1].endpoint.clone(),
            },
        );
    }
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    assert_eq!(keys(&rt, "project:")[2], "project:team/workspace");
}

fn start_another(rt: &mut Runtime<Workspace>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    rt.frame(1. / 60.);
}

#[test]
fn start_another_accepts_the_next_task_before_the_first_reply() {
    for failed_first in [true, false] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, (900., 640.));
        ready(&mut rt, &rx);
        press(&mut rt, Key::Tab);
        rt.ime(rune::Ime::Commit("First".into()));
        start_another(&mut rt);
        let Request::Start {
            reply: first, task, ..
        } = request(&rx[1])
        else {
            panic!()
        };
        assert_eq!(task, "First");
        assert!(rt.state.panel.as_ref().unwrap().inputs[1].text.is_empty());
        assert!(focused(&rt).unwrap().contains("project-task"));
        rt.ime(rune::Ime::Commit("Second".into()));
        start_another(&mut rt);
        let Request::Start {
            reply: second,
            task,
            ..
        } = request(&rx[1])
        else {
            panic!()
        };
        assert_eq!(task, "Second");
        rt.ime(rune::Ime::Commit("Third".into()));
        for fail in [failed_first, !failed_first] {
            if fail {
                first.send(Err("Fetch failed".into())).unwrap();
            } else {
                second
                    .send(Ok(projects::Opened {
                        session_id: "s".into(),
                        window_id: "w".into(),
                        warning: None,
                    }))
                    .unwrap();
            }
            rt.update(|s, tx| {
                assert!(s.poll_projects(tx));
            });
            settle(&mut rt);
            assert_eq!(rt.state.panel.as_ref().unwrap().inputs[1].text, "Third");
            assert!(rt.state.navigation.pending.is_none());
            assert_eq!(rt.state.active, 0);
        }
        assert!(
            rt.state
                .notices
                .iter()
                .any(|n| n.text.contains("Fetch failed"))
        );
        rt.update(|s, _| s.edit_input(1).text.clear());
        press(&mut rt, Key::Escape);
        rt.update(|s, _| s.open_projects());
        assert_eq!(rt.state.panel.as_ref().unwrap().inputs[1].text, "First");
    }
}

#[test]
fn a_confirmed_start_keeps_no_draft_when_the_server_reconnected() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    press(&mut rt, Key::Tab);
    rt.ime(rune::Ime::Commit("First".into()));
    start_another(&mut rt);
    let Request::Start { reply, .. } = request(&rx[1]) else {
        panic!()
    };
    rt.update(|s, tx| {
        s.hosts[1].model.connection_epoch += 1;
        let opened = projects::Opened {
            session_id: "s".into(),
            window_id: "w".into(),
            warning: None,
        };
        reply.send(Ok(opened)).unwrap();
        s.poll_projects(tx);
    });
    assert!(rt.state.project_history.drafts.is_empty());
    let mut notices = rt.state.notices.iter();
    assert!(notices.any(|n| n.text.starts_with("The agent started.")));
}

#[test]
fn a_long_start_shows_on_the_button_by_itself() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(!has(&rt, "project-starting"));
    std::thread::sleep(Duration::from_millis(260));
    rt.update(|s, tx| assert!(s.poll_projects(tx), "nothing else asks for this frame"));
    settle(&mut rt);
    assert!(has(&rt, "project-starting"));
}

#[test]
fn project_drafts_survive_switches_and_restart_without_crossing_servers() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    click(&mut rt, "project:team/search");
    choose_model(&mut rt, "opus");
    rt.ime(rune::Ime::Commit("Use @src/app\nKeep the path".into()));
    click(&mut rt, "project:team/editor");
    assert!(rt.state.panel.as_ref().unwrap().inputs[1].text.is_empty());
    click(&mut rt, "project:team/search");
    assert_eq!(
        rt.state.panel.as_ref().unwrap().inputs[1].text,
        "Use @src/app\nKeep the path"
    );
    press(&mut rt, Key::Escape);
    click_server(&mut rt, 0);
    click(&mut rt, "project:team/search");
    assert!(rt.state.panel.as_ref().unwrap().inputs[1].text.is_empty());
    press(&mut rt, Key::Escape);
    rt.state.save();
    let mut ws = relaunch(&rt.state);
    ws.open_projects();
    let panel = ws.panel.as_ref().unwrap();
    assert_eq!(panel.inputs[1].text, "Use @src/app\nKeep the path");
}

#[test]
fn a_successful_launch_remembers_the_server_of_a_project_but_not_the_agent() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    ready(&mut rt, &rx);
    click(&mut rt, "project:studio/kernel");
    click(&mut rt, "project-host");
    let host = rt.state.hosts[0].id.0;
    click(&mut rt, &format!("project-server:{}", host));
    choose_model(&mut rt, "6.3 astra");
    start_another(&mut rt);
    let Request::Start { reply, .. } = request(&rx[0]) else {
        panic!()
    };
    reply
        .send(Ok(projects::Opened {
            session_id: "s".into(),
            window_id: "w".into(),
            warning: None,
        }))
        .unwrap();
    rt.update(|s, tx| {
        s.poll_projects(tx);
    });
    press(&mut rt, Key::Escape);
    rt.update(|s, _| s.open_projects());
    settle(&mut rt);
    assert_eq!(keys(&rt, "project:")[2], "project:studio/kernel");
    click(&mut rt, "project:studio/kernel");
    assert_eq!(element_text(&rt, "project-host"), ["laptop"]);
    assert_eq!(element_text(&rt, "project-model"), ["Opus"]);
    click(&mut rt, "project:studio/tools");
    assert_eq!(element_text(&rt, "project-host"), ["build-server"]);
    assert_eq!(element_text(&rt, "project-model"), ["Opus"]);
}

#[test]
fn a_task_typed_before_the_first_catalog_survives_both_replies() {
    let (ws, rx) = projects();
    let mut rt = runtime_at(ws, (900., 640.));
    settle(&mut rt);
    rt.update(|s, _| s.open_projects());
    settle(&mut rt);
    press(&mut rt, Key::Tab);
    assert!(
        focused(&rt).unwrap().contains("project-task"),
        "{:?}",
        focused(&rt)
    );
    rt.ime(rune::Ime::Commit("Open @src/project.rs".into()));
    rt.frame(1. / 60.);
    assert_eq!(
        rt.state.panel.as_ref().unwrap().inputs[1].text,
        "Open @src/project.rs"
    );
    for r in &rx {
        reply(r);
        rt.update(|s, tx| {
            s.poll_projects(tx);
        });
        settle(&mut rt);
        assert!(
            focused(&rt).unwrap().contains("project-task"),
            "{:?}",
            focused(&rt)
        );
        assert_eq!(
            rt.state.panel.as_ref().unwrap().inputs[1].text,
            "Open @src/project.rs"
        );
    }
    press(&mut rt, Key::Enter);
    let Request::Start { task, .. } = request(&rx[1]) else {
        panic!()
    };
    assert_eq!(task, "Open @src/project.rs");
}

#[test]
fn a_slow_reply_cannot_undo_a_later_choice() {
    for first in [0, 1] {
        let (ws, rx) = projects();
        let mut rt = runtime_at(ws, (900., 640.));
        ready(&mut rt, &rx);
        press(&mut rt, Key::Tab);
        start_another(&mut rt);
        click(&mut rt, "project-host");
        let host = rt.state.hosts[0].id.0;
        click(&mut rt, &format!("project-server:{host}"));
        start_another(&mut rt);
        for i in [first, 1 - first] {
            let Request::Start { reply, .. } = request(&rx[i]) else {
                panic!()
            };
            reply
                .send(Ok(projects::Opened {
                    session_id: "s".into(),
                    window_id: "w".into(),
                    warning: None,
                }))
                .unwrap();
            rt.update(|s, tx| {
                s.poll_projects(tx);
            });
        }
        press(&mut rt, Key::Escape);
        rt.update(|s, _| s.open_projects());
        settle(&mut rt);
        assert_eq!(element_text(&rt, "project-host"), ["laptop"]);
    }
}
