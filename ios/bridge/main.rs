//! SSH forced command. One local connection for discovery and Ghostty frames.
//! No shell, listener, URL from the phone, implicit session creation, focus change or terminal resize.
mod projects;
mod voice;
use anyhow::{Context, Result, ensure};
use projects::{Launch, Projects};
use rex_rune::{
    connection::{
        Command, HostCommand, HostConnection, HostModel, OverlayWindows, VisibleWindow,
        activity::{ProgramState, TERMINAL, statuses},
        shut_down_hosts,
        titles::{default_title, row_name, stands_in},
        wait_for_hosts,
    },
    terminal::Frame,
    transport,
};
use rexrs::api::{
    BlockMethod,
    session::Window,
    terminal::{Input, Part},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    io::{self, BufRead, Read, Write},
    sync::Arc,
    time::Duration,
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Projects {
        epoch: u64,
    },
    Start {
        epoch: u64,
        launch: Launch,
    },
    Show {
        id: Option<String>,
    },
    Scroll {
        target: Target,
        older: bool,
    },
    Send {
        target: Target,
        text: String,
    },
    Voice {
        target: Target,
        audio: String,
        agent: u64,
    },
    Key {
        target: Target,
        key: String,
    },
}

#[derive(Deserialize, Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Target {
    id: String,
    host: u64,
    stream: u64,
}

#[derive(Serialize, PartialEq)]
struct Entry {
    id: String,
    session: String,
    window: Option<String>,
    repository: Option<String>,
    project: String,
    title: String,
    topic: String,
    state: &'static str,
    parent: Option<String>,
}

fn visible_terminals(window: &Window) -> impl Iterator<Item = &String> {
    window.layers.iter().flat_map(move |layer| {
        layer
            .blocks
            .iter()
            .filter(|block| block.creator_name.as_deref() == Some(TERMINAL))
            .filter_map(|block| block.block_id.as_ref())
            .filter(move |id| rex_rune::layout::block_visible(window, layer, id))
    })
}

fn inventory(m: &HostModel) -> Vec<Entry> {
    let mut entries = vec![];
    for s in &m.sessions {
        let Some(view) = m.views.get(&s.session_id) else {
            continue;
        };
        for w in &view.windows {
            for id in visible_terminals(w) {
                let facts = m.facts(id);
                let titled = default_title(w);
                let own = if titled {
                    m.title(id).map(str::to_owned)
                } else {
                    w.label.clone()
                };
                // A layout can arrive before an agent's name. Hold the session-name
                // fallback until a status read or the end of the discovery pass.
                if own.is_none()
                    && facts.title.is_none()
                    && m.activity_reading
                    && !m.status_read.contains(id)
                {
                    continue;
                }
                let title = row_name(own, titled, &facts, &s.label);
                let folder = m.places.get(id).and_then(|place| {
                    place.cwd.as_deref().filter(|cwd| {
                        !matches!(*cwd, "~" | "" | "/") && Some(*cwd) != place.home.as_deref()
                    })
                });
                let path = facts.repo.as_deref().or(folder).unwrap_or(&s.label);
                let root = path
                    .split_once("/.claude/worktrees/")
                    .map_or(path, |(repo, _)| repo);
                let project = root
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Terminal")
                    .to_owned();
                let record = m
                    .activity
                    .get(id)
                    .into_iter()
                    .flat_map(statuses)
                    .max_by_key(|r| r.state);
                let state = match record.map(|r| r.state).unwrap_or_default() {
                    ProgramState::Blocked | ProgramState::Error => "waiting",
                    ProgramState::Working => "running",
                    // The app has no Watching: what an agent left running still runs.
                    _ if facts.rest.is_some_and(|rest| !rest.finished) => "running",
                    ProgramState::Done | ProgramState::Idle => "ready",
                };
                let topic = [
                    record.and_then(|r| r.msg.as_deref()),
                    record.and_then(|r| r.title.as_deref()),
                    facts.title.as_deref(),
                    m.title(id)
                        .filter(|t| !stands_in(t, true, facts.model.as_deref())),
                    Some(project.as_str()),
                    m.programs.get(id).map(String::as_str),
                ]
                .into_iter()
                .flatten()
                .find(|t| *t != title)
                .unwrap_or("Shell")
                .to_owned();
                entries.push(Entry {
                    id: id.clone(),
                    session: s.session_id.clone(),
                    window: w.window_id.clone(),
                    repository: (s.label == rex_rune::connection::projects::NO_PROJECT
                        || s.label.split('/').count() == 2 && !s.label.starts_with('/'))
                    .then(|| s.label.clone()),
                    project,
                    title,
                    topic,
                    state,
                    parent: facts.opener,
                });
            }
        }
    }
    entries
}

#[derive(Serialize)]
struct Run {
    text: String,
    fg: u32,
    bg: u32,
    bold: bool,
}

fn rows(frame: &Frame) -> Vec<Vec<Run>> {
    frame
        .cells
        .iter()
        .enumerate()
        .map(|(y, cells)| {
            let mut line: Vec<Run> = Vec::new();
            for (x, c) in cells.iter().enumerate() {
                if c.spacer_tail {
                    continue;
                }
                let (fg, bg) = if frame.cursor == Some((x as u16, y as u16)) {
                    (c.bg, frame.cursor_color)
                } else {
                    (c.fg, c.bg)
                };
                if !line
                    .last()
                    .is_some_and(|r| (r.fg, r.bg, r.bold) == (fg, bg, c.style.bold))
                {
                    line.push(Run {
                        text: String::new(),
                        fg,
                        bg,
                        bold: c.style.bold,
                    });
                }
                line.last_mut()
                    .unwrap()
                    .text
                    .push_str(if c.text.is_empty() { " " } else { &c.text });
            }
            line
        })
        .collect()
}

fn emit(value: impl Serialize) -> Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, &value)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

fn frame(host: &HostConnection, id: &str) -> Option<(Target, Arc<Frame>)> {
    let m = host.model.lock().ok()?;
    let pane = m.terminals.get(id)?.model.lock().ok()?;
    if !m.connected || !pane.connected || !pane.control_connected {
        return None;
    }
    let frame = pane.frame.clone()?;
    if frame.stream_epoch != pane.stream_epoch {
        return None;
    }
    Some((
        Target {
            id: id.into(),
            host: m.connection_epoch,
            stream: pane.stream_epoch,
        },
        frame,
    ))
}

async fn send(
    endpoint: &str,
    host: &HostConnection,
    entry: &Entry,
    target: &Target,
    parts: Vec<Part>,
    voice_agent: Option<u64>,
) -> Result<()> {
    let socket = transport::socket(endpoint, "/api/control", "rex.control.v1").await?;
    let mut client = transport::discovery_from_socket(socket, "Rex Rune iOS").await?;
    let attached = client
        .call(rexrs::api::session::Attach::new(entry.session.clone()))
        .await?;
    ensure!(
        attached
            .view
            .windows
            .iter()
            .any(|window| window.window_id == entry.window
                && visible_terminals(window).any(|id| id == &entry.id)),
        "pane is no longer visible"
    );
    ensure!(
        frame(host, &entry.id).is_some_and(|(live, _)| &live == target),
        "stale pane"
    );
    if let Some(pid) = voice_agent {
        ensure!(voice::agent(host, &entry.id) == Some(pid), "agent changed");
    }
    let reply = client
        .call(Input::new(parts).on(&entry.session, &entry.id))
        .await?;
    ensure!(reply.bytes_written > 0, "no input queued");
    Ok(())
}

fn read_requests(out: flume::Sender<Request>) -> Result<()> {
    let mut input = io::stdin().lock();
    loop {
        let mut bytes = vec![];
        input
            .by_ref()
            .take(8 * 1024 * 1024)
            .read_until(b'\n', &mut bytes)?;
        if bytes.is_empty() {
            return Ok(());
        }
        ensure!(bytes.last() == Some(&b'\n'), "invalid line");
        out.send(serde_json::from_slice(&bytes)?)
            .map_err(|_| anyhow::anyhow!("closed"))?;
    }
}

fn main() -> Result<()> {
    let endpoint = transport::local_endpoint();
    ensure!(endpoint.starts_with("unix://"), "requires local socket");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let host = HostConnection::spawn_headless(endpoint.clone(), "iOS".into());
    // Discover server actions without registering any client shortcuts.
    host.commands.try_send(HostCommand::Keymap(Box::new(
        rex_rune::connection::keymap::Declaration {
            generation: 0,
            request: rexrs::api::client::Keymap::new().server_actions("all"),
            overrides: Default::default(),
        },
    )))?;
    let (tx, rx) = flume::bounded(1);
    std::thread::spawn(move || {
        let _ = read_requests(tx);
    });
    let mut showing: Option<String> = None;
    let mut displayed_agent = None;
    let mut displayed: Option<(Target, Arc<Frame>)> = None;
    let mut entries = Vec::new();
    let mut connected = None;
    let mut overlay = None;
    let mut refresh = true;
    let mut projects = Projects::Empty;
    let mut project_epoch = None;
    loop {
        if refresh {
            let (online, complete, tasks, connecting, epoch) = {
                let m = host.model.lock().expect("host");
                let complete = !m.activity_reading
                    && (m.activity_incomplete
                        || m.sessions
                            .iter()
                            .all(|s| m.views.contains_key(&s.session_id)));
                (
                    m.connected,
                    complete,
                    inventory(&m),
                    m.status == "Connecting…",
                    m.offers_lua_action(rex_rune::connection::projects::ACTION)
                        .then_some(m.connection_epoch),
                )
            };
            if !connecting
                && (connected != Some((online, complete))
                    || entries != tasks
                    || epoch != project_epoch)
            {
                emit(
                    json!({"online":online, "complete":complete, "tasks":tasks,"projects":epoch}),
                )?;
                entries = tasks;
                connected = Some((online, complete));
            }
            if project_epoch != epoch {
                projects = Projects::Empty;
                project_epoch = epoch;
            }
            if let Some(epoch) = epoch {
                projects.poll(epoch)?;
            }
        }
        let pane = showing.as_ref().and_then(|id| {
            host.model
                .lock()
                .ok()?
                .terminals
                .get(id)
                .map(|p| p.wake.clone())
        });
        let current = showing
            .as_ref()
            .and_then(|id| entries.iter().find(|e| &e.id == id));
        let wanted = current.map(|e| VisibleWindow {
            session: e.session.clone(),
            window: e.window.clone(),
        });
        if overlay != wanted {
            let windows = OverlayWindows {
                shown: wanted.clone(),
                next: None,
            };
            host.commands
                .send(HostCommand::OverlayWindows(windows))
                .ok()
                .context("worker stopped")?;
            overlay = wanted;
        }
        let live = current.and_then(|e| frame(&host, &e.id));
        let agent = current.and_then(|e| voice::agent(&host, &e.id));
        match (&displayed, &live) {
            (Some((old, f)), Some((new, g)))
                if old == new && agent == displayed_agent && Arc::ptr_eq(f, g) => {}
            (_, Some((target, frame))) => emit(
                json!({"target":target,"voice":agent,"rows":rows(frame),"bg":frame.bg,"cursor": frame.cursor_at, "cols": frame.cols}),
            )?,
            (Some(_), None) => emit(json!({"paused":true}))?,
            (None, None) => {}
        }
        displayed = live;
        displayed_agent = agent;
        enum Event {
            Host,
            Pane,
            Message(Result<Request, flume::RecvError>),
        }
        let select = flume::Selector::new()
            .recv(&rx, Event::Message)
            .recv(&host.wake, |_| Event::Host);
        let event = if let Some(ch) = &pane {
            select.recv(ch, |_| Event::Pane).wait()
        } else {
            select.wait()
        };
        refresh = matches!(event, Event::Host);
        let Event::Message(req) = event else { continue };
        let Ok(req) = req else { break };
        let mut voice_agent = None;
        let (target, parts) = match req {
            Request::Projects { epoch } => {
                if project_epoch == Some(epoch) {
                    projects.list(&host, epoch)?;
                } else {
                    emit(json!({"catalog":epoch}))?;
                }
                continue;
            }
            Request::Start { epoch, launch } => {
                if project_epoch == Some(epoch) {
                    projects.start(&host, epoch, launch)?;
                } else {
                    emit(json!({"start":launch.id,"result":"rejected"}))?;
                }
                continue;
            }
            Request::Show { id } => {
                let target = id
                    .as_ref()
                    .and_then(|i| entries.iter().find(|e| &e.id == i));
                showing = target.map(|e| e.id.clone());
                displayed = None;
                continue;
            }
            Request::Scroll { target, older } => {
                if let Some((live, screen)) = &displayed
                    && *live == target
                    && let Some(connection) =
                        host.model.lock().expect("host").terminals.get(&target.id)
                {
                    let lines = screen.cells.len() as isize;
                    connection.commands.try_send(Command::Scroll(if older {
                        -lines
                    } else {
                        lines
                    }))?;
                }
                continue;
            }
            Request::Send { target, text } => {
                ensure!(!text.is_empty(), "empty input");
                (
                    target,
                    vec![Part::new().paste(text), Part::new().key("enter")],
                )
            }
            Request::Voice {
                target,
                audio,
                agent,
            } => {
                if displayed.as_ref().is_some_and(|(live, _)| *live == target)
                    && displayed_agent == Some(agent)
                    && let Ok(parts) = voice::message(&audio)
                {
                    voice_agent = Some(agent);
                    (target, parts)
                } else {
                    emit(json!({"accepted":false,"id":target.id}))?;
                    continue;
                }
            }
            Request::Key { target, key } => {
                ensure!(
                    matches!(
                        key.as_str(),
                        "enter"
                            | "escape"
                            | "tab"
                            | "backspace"
                            | "arrow_up"
                            | "arrow_down"
                            | "arrow_left"
                            | "arrow_right"
                            | "ctrl+c"
                    ),
                    "unsupported key"
                );
                (target, vec![Part::new().key(key)])
            }
        };
        let accepted = current.filter(|e| e.id == target.id).is_some_and(|entry| {
            runtime.block_on(async {
                matches!(
                    tokio::time::timeout(
                        Duration::from_secs(8),
                        send(&endpoint, &host, entry, &target, parts, voice_agent)
                    )
                    .await,
                    Ok(Ok(()))
                )
            })
        });
        emit(json!({"accepted":accepted,"id":target.id}))?;
    }
    shut_down_hosts();
    wait_for_hosts(Duration::from_secs(2));
    Ok(())
}

#[test]
fn agent_rows_wait_for_the_name_and_preserve_renames() {
    use rex_rune::connection::{activity::StatusRecord, titles::Place};
    use rexrs::api::session::Session;
    let mut model = HostModel {
        activity_reading: true,
        sessions: vec![Session {
            session_id: "s".into(),
            label: "Session".into(),
        }],
        ..Default::default()
    };
    let view = serde_json::from_value(json!({
        "revision": 1,
        "windows": [{
            "window_id": "window:12345678",
            "label": "Window 12345678",
            "layers": [{"kind": "tiled", "blocks": [{"block_id": "b", "creator_name": TERMINAL}]}]
        }]
    }))
    .unwrap();
    model.views.insert("s".into(), view);
    assert!(inventory(&model).is_empty());

    model.places.insert(
        "b".into(),
        Place {
            cwd: Some("/work/atlas/.claude/worktrees/wt-20260101-1234".into()),
            ..Default::default()
        },
    );
    model.activity.entry("b".into()).or_default().insert(
        "rex-rune/title".into(),
        StatusRecord {
            title: Some("Review project search".into()),
            ..Default::default()
        },
    );
    model.titles.insert(
        "b".into(),
        (
            "dev@host: ~/atlas/.claude/worktrees/wt-20260101-1234".into(),
            None,
        ),
    );
    let rows = inventory(&model);
    assert_eq!(rows[0].title, "Review project search");
    assert_eq!(rows[0].project, "atlas");
    assert_eq!(rows[0].topic, "atlas");

    model.views.get_mut("s").unwrap().windows[0].label = Some("Window 87654321".into());
    let rows = inventory(&model);
    assert_eq!(rows[0].title, "Window 87654321");
    assert_eq!(rows[0].topic, "Review project search");
}
