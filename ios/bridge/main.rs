//! SSH forced command. One local connection for discovery and Ghostty frames.
//! No shell, listener, URL from the phone, implicit session creation or focus change. Only the
//! terminal that the phone shows takes its size, and gets its own back.
mod close;
mod drop;
mod fit;
mod note;
mod phone;
mod projects;
mod screen;
mod sync;
mod upload;
use anyhow::{Context, Result, ensure};
use close::{Closes, Pane};
use fit::Fit;
use note::Files;
use phone::{Heard, Phone};
use projects::{Launch, Projects};
use rex_rune::{
    connection::{
        HostCommand, HostConnection, HostModel, OverlayWindows, VisibleWindow,
        activity::{Left, ProgramState, TERMINAL, TerminalProgress, asks_beside_work, statuses},
        agents::agent_in,
        questions::{self, Answer, Question, Refused, Sent},
        shut_down_hosts,
        titles::{default_title, row_name, stands_in, without_spinner},
        wait_for_hosts,
    },
    platform::dirs,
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
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use sync::{Kind, Pace};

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
        cols: Option<u16>,
        rows: Option<u16>,
    },
    Scroll {
        target: Target,
        older: Option<bool>,
        lines: Option<i32>,
    },
    Send {
        /// The picture he saw, or only its terminal when the phone sends it again.
        target: Option<Target>,
        id: Option<String>,
        agent: Option<bool>,
        #[serde(default)]
        text: String,
        files: Option<Files>,
        /// The same when the phone sends it again.
        ticket: Option<String>,
    },
    /// Of a file that a later message names.
    Part(upload::Part),
    /// Needs no open terminal.
    Answer {
        id: String,
        question: Asked,
        #[serde(default)]
        text: String,
        files: Option<Files>,
        ticket: Option<String>,
    },
    Read {
        path: String,
        file: String,
        /// Where a file of a page has to be.
        folder: Option<String>,
    },
    Key {
        target: Target,
        key: String,
    },
    /// A task, and the subtasks that he saw under it.
    Close {
        ids: Vec<String>,
        /// The same when the phone sends it again.
        ticket: String,
    },
    /// Takes the close with this ticket back.
    Reopen {
        ticket: String,
    },
    /// Whether we are still there.
    Ping,
    /// The phone has the message with this number and all before it.
    Took {
        n: u64,
    },
}

#[derive(Deserialize, Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Target {
    id: String,
    host: u64,
    stream: u64,
}

/// The question on the phone, so that an answer never reaches a later one.
#[derive(Deserialize)]
struct Asked {
    record: String,
    stamp: Option<String>,
    text: String,
    choices: Vec<String>,
}

impl Asked {
    fn is(&self, open: &Question) -> bool {
        (&self.record, &self.stamp, &self.text) == (&open.record, &open.stamp, &open.text)
            && self
                .choices
                .iter()
                .eq(open.choices.iter().map(|c| &c.label))
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<Wait>,
    /// Whether it works, also while a question of it is open.
    works: bool,
    /// It goes on working beside what it asks.
    beside: bool,
    /// It only waits for something outside.
    watching: bool,
    /// Its progress bar is paused.
    paused: bool,
    /// When its result came, for as long as nothing newer goes on there. Empty when the server
    /// doesn't say. The phone knows whether he opened the task since then.
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<String>,
    /// What its agent left running when its turn ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<&'static str>,
    /// When its state was reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<String>,
    /// An agent reads what he sends, not a shell.
    agent: bool,
    /// The agent can take a voice note.
    voice: bool,
    /// He started it by voice.
    spoken: bool,
    /// He started it from his iPhone or his watch.
    phone: bool,
}

/// What the list of the phone shows.
#[derive(PartialEq)]
struct List {
    online: bool,
    complete: bool,
    tasks: Vec<Entry>,
    /// The catalog of projects that it may ask for.
    projects: Option<u64>,
}

#[derive(Serialize, PartialEq)]
struct Wait {
    record: String,
    stamp: Option<String>,
    text: String,
    why: Option<String>,
    page: Option<String>,
    choices: Vec<String>,
}

impl From<Question> for Wait {
    fn from(question: Question) -> Self {
        Self {
            record: question.record,
            stamp: question.stamp,
            text: question.text,
            why: question.why,
            page: question.page,
            choices: question.choices.into_iter().map(|c| c.label).collect(),
        }
    }
}

/// Without the fraction, which not every date parser takes.
fn whole_seconds(stamp: &str) -> Option<String> {
    let (seconds, rest) = stamp.split_at_checked(19)?;
    let zone = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    Some(format!("{seconds}{zone}"))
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
                    m.title(id)
                        .map(|t| without_spinner(t).unwrap_or(t).to_owned())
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
                let records = m.activity.get(id);
                let record = records
                    .into_iter()
                    .flat_map(statuses)
                    // The newest of several questions speaks, so that it wakes a snoozed task.
                    .max_by_key(|r| (r.state, r.stamp.as_deref()));
                let progress = m.progress.get(id);
                let paused = matches!(progress, Some(TerminalProgress::Paused(_)));
                let finished = facts.rest.is_some_and(|rest| rest.finished);
                let left = facts.rest.and_then(|rest| rest.left);
                let (state, watching) = match record.map(|r| r.state).unwrap_or_default() {
                    ProgramState::Blocked | ProgramState::Error => ("waiting", false),
                    _ if paused => ("ready", false),
                    ProgramState::Working => ("running", false),
                    _ if progress.is_some_and(|p| p.running()) => ("running", false),
                    // The phone places a result by itself, as only it knows whether he saw it.
                    _ if finished => ("ready", false),
                    _ => match left {
                        Some(Left::Working) => ("running", false),
                        Some(Left::Watching) => ("running", true),
                        None => ("ready", false),
                    },
                };
                // Without a record of its own, the agent says in what it left that it has a result.
                let result = if state == "ready" {
                    record
                        .filter(|r| r.state == ProgramState::Done)
                        .or_else(|| m.result(id))
                        .map(|r| r.stamp.clone().unwrap_or_default())
                } else {
                    None
                };
                // A result that comes while the agent goes on watching has no record of its own.
                let since = result
                    .as_deref()
                    .or_else(|| record.and_then(|r| r.stamp.as_deref()))
                    .and_then(whole_seconds);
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
                    spoken: facts.voice,
                    phone: facts.phone,
                    question: records.and_then(questions::question).map(Wait::from),
                    works: records
                        .into_iter()
                        .flat_map(statuses)
                        .any(|r| r.state == ProgramState::Working),
                    beside: records.is_some_and(asks_beside_work),
                    watching,
                    paused,
                    left: left.map(|left| match left {
                        Left::Working => "working",
                        Left::Watching => "watching",
                    }),
                    result,
                    since,
                    agent: agent_in(m, id).is_some(),
                    voice: note::voice(m, id).is_some(),
                });
            }
        }
    }
    entries
}

fn emit(value: impl Serialize) -> Result<()> {
    emit_sized(value).map(drop)
}

/// The same, and how many bytes it took.
fn emit_sized(value: impl Serialize) -> Result<usize> {
    let mut line = serde_json::to_vec(&value)?;
    line.push(b'\n');
    let count = line.len();
    match OUT.get() {
        Some(out) => out.send(line).ok().context("closed")?,
        None => write(&line)?,
    }
    Ok(count)
}

/// A connection that takes nothing holds only this thread. The rest goes on, so that a new
/// connection can take over and the terminal gets its size back.
static OUT: OnceLock<flume::Sender<Vec<u8>>> = OnceLock::new();

/// Says so when nobody takes it anymore.
fn write_beside(phone: &Phone) -> flume::Receiver<io::Error> {
    // A phone with a name says what it took, and gets no more until then. An older app has to wait.
    let (tx, rx) = match phone.device {
        Some(_) => flume::unbounded::<Vec<u8>>(),
        None => flume::bounded(1),
    };
    let (gone, hears) = flume::bounded(1);
    std::thread::spawn(move || {
        if let Err(error) = rx.iter().try_for_each(|line| write(&line)) {
            let _ = gone.send(error);
        }
    });
    let _ = OUT.set(tx);
    hears
}

fn write(line: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(line)?;
    out.flush()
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
    target: Option<&Target>,
    parts: Vec<Part>,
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
        target.is_none_or(|target| frame(host, &entry.id).is_some_and(|(live, _)| &live == target)),
        "stale pane"
    );
    let reply = client
        .call(Input::new(parts).on(&entry.session, &entry.id))
        .await?;
    ensure!(reply.bytes_written > 0, "no input queued");
    Ok(())
}

/// Types the answer once, while the pane still asks this question.
fn answer(host: &HostConnection, entry: &Entry, asked: &Asked, text: String) -> Sent {
    let open = {
        let m = host.model.lock().expect("host");
        m.activity.get(&entry.id).and_then(questions::question)
    };
    let Some(question) = open.filter(|open| asked.is(open)) else {
        return Sent::No(Refused::Closed);
    };
    let (reply, sent) = flume::bounded(1);
    let request = questions::Request::Answer(Answer {
        session: entry.session.clone(),
        block: entry.id.clone(),
        question,
        text,
        reply,
    });
    if host
        .commands
        .try_send(HostCommand::Question(Box::new(request)))
        .is_err()
    {
        return Sent::No(Refused::Disconnected);
    }
    sent.recv_timeout(Duration::from_secs(10))
        .unwrap_or(Sent::Unknown)
}

/// The next line from the phone, or nothing once it hung up.
fn line<T: serde::de::DeserializeOwned>(input: &mut impl BufRead) -> Result<Option<T>> {
    let mut bytes = vec![];
    input.take(8 * 1024 * 1024).read_until(b'\n', &mut bytes)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    ensure!(bytes.last() == Some(&b'\n'), "invalid line");
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn read_requests(out: flume::Sender<Box<Request>>, heard: Arc<Mutex<Instant>>) -> Result<()> {
    let mut input = BufReader::new(Heard(io::stdin(), heard));
    while let Some(request) = line(&mut input)? {
        out.send(Box::new(request))
            .map_err(|_| anyhow::anyhow!("closed"))?;
    }
    Ok(())
}

fn main() -> Result<()> {
    if drop::asked() {
        phone::clean(&upload::folder());
        let mut input = io::stdin().lock();
        while let Some(message) = line(&mut input)? {
            match message {
                drop::Message::Part(part) => part.take(&upload::folder())?,
                drop::Message::Drop(drop) => {
                    return drop.take(&rex_rune::drops::folder(), &drop::config());
                }
            }
        }
        return Ok(());
    }
    let phone = Phone::asked();
    let replaced = phone::replaced()?;
    let gone = write_beside(&phone);
    let place = match &phone.device {
        Some(device) => Some(phone::take_place(&dirs::runtime().join("phones"), device)?),
        None => None,
    };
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
    let mut fit = Fit::default();
    let served = serve(
        &host, &endpoint, &runtime, &mut fit, &phone, &replaced, &gone,
    );
    fit.leave(&host)?;
    // From here on its next connection may have the terminal.
    std::mem::drop(place);
    shut_down_hosts();
    wait_for_hosts(Duration::from_secs(2));
    served
}

/// Until the phone hangs up, or can't be written to anymore.
fn serve(
    host: &HostConnection,
    endpoint: &str,
    runtime: &tokio::runtime::Runtime,
    fit: &mut Fit,
    phone: &Phone,
    replaced: &flume::Receiver<()>,
    gone: &flume::Receiver<io::Error>,
) -> Result<()> {
    let (tx, rx) = flume::bounded(1);
    let heard = Arc::new(Mutex::new(Instant::now()));
    let hears = heard.clone();
    std::thread::spawn(move || {
        let _ = read_requests(tx, hears);
    });
    let tickets = dirs::state().join("tickets");
    let closes = Closes {
        endpoint,
        runtime,
        folder: dirs::runtime().join("closed"),
    };
    phone::clean(&tickets);
    phone::clean(&closes.folder);
    phone::clean(&upload::folder());
    let mut showing: Option<String> = None;
    let mut displayed: Option<(Target, Arc<Frame>)> = None;
    let mut pace = Pace::new(phone.sync);
    let mut rows = vec![];
    let mut list: Option<Arc<List>> = None;
    let mut told: Option<Arc<List>> = None;
    let mut tags = phone.tasks.clone();
    let mut started = None;
    let mut overlay = None;
    let mut refresh = true;
    let mut projects = Projects::Empty;
    let mut project_epoch = None;
    loop {
        // When something may go out that has to wait now.
        let mut later: Option<Duration> = None;
        // Older apps never say that they are still there.
        let quiet = match &phone.device {
            Some(_) => {
                let silent = heard.lock().expect("heard").elapsed();
                let Some(left) = phone::QUIET.checked_sub(silent) else {
                    break;
                };
                Some(left)
            }
            None => None,
        };
        if refresh {
            let (now, connecting) = {
                let m = host.model.lock().expect("host");
                let complete = !m.activity_reading
                    && !m.names_reading
                    && (m.activity_incomplete
                        || m.sessions
                            .iter()
                            .all(|s| m.views.contains_key(&s.session_id)));
                let now = List {
                    online: m.connected,
                    complete,
                    tasks: inventory(&m),
                    projects: m
                        .offers_lua_action(rex_rune::connection::projects::ACTION)
                        .then_some(m.connection_epoch),
                };
                (now, m.status == "Connecting…")
            };
            if project_epoch != now.projects {
                projects = Projects::Empty;
                project_epoch = now.projects;
            }
            if !connecting {
                list = Some(Arc::new(now));
            }
        }
        if let Some(list) = &list
            && told.as_ref() != Some(list)
        {
            let now = Instant::now();
            let mut message = json!({"api":6, "online":list.online, "complete":list.complete,
                "projects":list.projects, "drops":drop::config().exists()});
            match pace.wait(Kind::List, now) {
                // Until we know them all, the phone keeps the tasks from its last connection. It
                // hears only that we are here.
                _ if told.is_none() && !(list.online && list.complete) => {
                    message["complete"] = json!(false);
                    message["tasks"] = json!([]);
                    if started.as_ref() != Some(&message) {
                        emit(&message)?;
                        started = Some(message);
                    }
                }
                Some(Duration::ZERO) => {
                    if let Some(n) = pace.next() {
                        let next = sync::tags(&list.tasks);
                        let ids = || list.tasks.iter().map(|task| &task.id);
                        let same = match &told {
                            Some(told) => told.tasks.iter().map(|task| &task.id).eq(ids()),
                            None => tags == next,
                        };
                        message["n"] = json!(n);
                        message["tasks"] = json!(sync::tasks(&tags, &list.tasks, &next));
                        message["order"] = json!((!same).then(|| ids().collect::<Vec<_>>()));
                        tags = next;
                    } else {
                        message["tasks"] = json!(list.tasks);
                    }
                    pace.sent(Kind::List, now, emit_sized(message)?);
                    told = Some(list.clone());
                }
                wait => later = wait,
            }
        }
        if refresh && let Some(epoch) = project_epoch {
            projects.poll(epoch)?;
        }
        let entries = list.as_ref().map_or(&[][..], |list| &list.tasks);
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
        let live = current.and_then(|e| frame(host, &e.id));
        if let (Some(entry), Some((_, frame))) = (current, &live) {
            fit.apply(host, entry, (frame.cols, frame.rows))?;
        }
        // The program draws again for the new width. The old picture would only flash by.
        let wait = live
            .as_ref()
            .and_then(|(_, frame)| fit.wait((frame.cols, frame.rows)));
        if wait.is_none() {
            match (&displayed, &live) {
                (Some((old, f)), Some((new, g))) if old == new && Arc::ptr_eq(f, g) => {}
                (_, Some((target, frame))) => {
                    let now = Instant::now();
                    match pace.wait(Kind::Frame, now) {
                        Some(Duration::ZERO) => {
                            let place = {
                                let m = host.model.lock().expect("host");
                                m.places.get(&target.id).cloned().unwrap_or_default()
                            };
                            let mut message = json!({"target":target, "bg":frame.bg,
                                "cursor":frame.cursor_at, "cols":frame.cols});
                            let next = screen::rows(frame, &place);
                            if let Some(n) = pace.next() {
                                let (new, same) = sync::rows(&rows, &next);
                                message["n"] = json!(n);
                                message["rows"] = json!(new);
                                message["same"] = json!(same);
                                rows = next;
                            } else {
                                message["rows"] = json!(next);
                            }
                            pace.sent(Kind::Frame, now, emit_sized(message)?);
                            displayed = live;
                        }
                        // Only the newest goes out then.
                        wait => later = later.into_iter().chain(wait).min(),
                    }
                }
                (Some(_), None) => {
                    emit(json!({"paused":true}))?;
                    displayed = None;
                }
                (None, None) => {}
            }
        }
        enum Event {
            Host,
            Pane,
            Replaced,
            Gone(io::Error),
            Message(Result<Box<Request>, flume::RecvError>),
        }
        let select = flume::Selector::new()
            .recv(&rx, Event::Message)
            .recv(replaced, |_| Event::Replaced)
            .recv(gone, |e| e.map_or(Event::Replaced, Event::Gone))
            .recv(&host.wake, |_| Event::Host);
        let select = match &pane {
            Some(ch) => select.recv(ch, |_| Event::Pane),
            None => select,
        };
        let event = match later.into_iter().chain(wait).chain(quiet).min() {
            Some(wait) => select.wait_timeout(wait).unwrap_or(Event::Pane),
            None => select.wait(),
        };
        match event {
            Event::Replaced => break,
            Event::Gone(error) => return Err(error.into()),
            _ => {}
        }
        refresh = matches!(event, Event::Host);
        let Event::Message(req) = event else { continue };
        let Ok(req) = req else { break };
        let types = |entry: Option<&Entry>, target: Option<&Target>, parts| {
            entry.is_some_and(|entry| {
                runtime.block_on(async {
                    let typed = send(endpoint, host, entry, target, parts);
                    matches!(
                        tokio::time::timeout(Duration::from_secs(8), typed).await,
                        Ok(Ok(()))
                    )
                })
            })
        };
        match *req {
            Request::Took { n } => pace.took(n),
            Request::Part(part) => part.take(&upload::folder())?,
            Request::Ping => emit(json!({"pong":true}))?,
            Request::Projects { epoch } => {
                if project_epoch == Some(epoch) {
                    projects.list(host, epoch)?;
                } else {
                    emit(json!({"catalog":epoch}))?;
                }
            }
            Request::Start { epoch, launch } => {
                if project_epoch == Some(epoch) {
                    projects.start(host, epoch, launch)?;
                } else {
                    emit(json!({"start":launch.id,"result":"rejected"}))?;
                }
            }
            Request::Show { id, cols, rows } => {
                let size = cols.zip(rows);
                if size.is_none() || id != showing {
                    fit.restore(host)?;
                }
                fit.want(size.filter(|_| id.is_some()));
                // The phone knows it from its last connection, maybe before we have the list.
                showing = id;
                displayed = None;
            }
            Request::Scroll {
                target,
                older,
                lines,
            } => {
                // The program may have changed since the picture that the phone has.
                if displayed.as_ref().is_some_and(|(seen, _)| *seen == target)
                    && let Some((live, frame)) = frame(host, &target.id)
                    && live == target
                {
                    let page = i32::from(frame.rows);
                    let lines = lines.or(older.map(|older| if older { -page } else { page }));
                    screen::scroll(host, &target.id, &frame, lines.unwrap_or(0))?;
                }
            }
            Request::Read { path, file, folder } => {
                emit(json!({"file":file,"bytes":screen::read(&path, folder.as_deref())}))?;
            }
            Request::Answer {
                id,
                question,
                text,
                files,
                ticket,
            } => {
                let reply = phone::once(&tickets, ticket.as_deref(), &id, || {
                    let sent = match (
                        entries.iter().find(|e| e.id == id),
                        note::message(host, &id, text, files),
                    ) {
                        (Some(entry), Ok(text)) => answer(host, entry, &question, text),
                        (None, _) => Sent::No(Refused::Closed),
                        (_, Err(_)) => Sent::No(Refused::Disconnected),
                    };
                    json!({"accepted":sent == Sent::Yes,"id":id,
                        "changed":sent == Sent::No(Refused::Closed)})
                });
                emit(reply?)?;
            }
            Request::Send {
                target,
                id,
                agent,
                text,
                files,
                ticket,
            } => {
                let id = target.as_ref().map(|t| t.id.clone()).or(id);
                let id = id.context("no terminal")?;
                let reply = phone::once(&tickets, ticket.as_deref(), &id, || {
                    let entry = match &target {
                        Some(_) => current.filter(|e| e.id == id),
                        // He saw it on an earlier connection.
                        None => entries.iter().find(|e| e.id == id),
                    };
                    // An agent that ended since then left a shell, which would run his words.
                    let entry = entry.filter(|e| match agent {
                        Some(agent) => e.agent == agent,
                        None => target.is_some(),
                    });
                    let accepted = entry.is_some()
                        && note::message(host, &id, text, files).is_ok_and(|text| {
                            let parts = vec![Part::new().paste(text), Part::new().key("enter")];
                            types(entry, target.as_ref(), parts)
                        });
                    json!({"accepted":accepted,"id":id})
                });
                emit(reply?)?;
            }
            Request::Close { ids, ticket } => {
                let done = phone::once(&tickets, Some(&ticket), "", || {
                    let find = |id: &str| {
                        let entry = entries.iter().find(|e| e.id == id)?;
                        Some(Pane {
                            session: entry.session.clone(),
                            block: entry.id.clone(),
                        })
                    };
                    let panes = close::panes(&ids, find);
                    json!({"accepted":panes.is_some_and(|panes| closes.close(&ticket, panes))})
                })?["accepted"]
                    == true;
                if !done {
                    // It may have closed some of them, also on a connection that ended meanwhile.
                    closes.reopen(&ticket);
                }
                emit(json!({"closed":done,"ticket":ticket}))?;
            }
            Request::Reopen { ticket } => {
                // A close that never came here can't come later either.
                let closed = phone::once(
                    &tickets,
                    Some(&ticket),
                    "",
                    || json!({"accepted":false}),
                )?["accepted"]
                    == true;
                let done = closes.reopen(&ticket) || !closed && !closes.began(&ticket);
                emit(json!({"reopened":done,"ticket":ticket}))?;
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
                let entry = current.filter(|e| e.id == target.id);
                let accepted = types(entry, Some(&target), vec![Part::new().key(key)]);
                emit(json!({"accepted":accepted,"id":target.id}))?;
            }
        }
    }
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

#[test]
fn a_question_beside_work_and_a_result_say_so() {
    use rex_rune::connection::activity::{BlockedKind, StatusRecord};
    use rexrs::api::session::Session;
    let mut model = HostModel {
        sessions: vec![Session {
            session_id: "s".into(),
            label: "Session".into(),
        }],
        ..Default::default()
    };
    let view = serde_json::from_value(json!({"revision": 1, "windows": [{
        "window_id": "w", "label": "Task",
        "layers": [{"kind": "tiled", "blocks": [{"block_id": "b", "creator_name": TERMINAL}]}]
    }]}))
    .unwrap();
    model.views.insert("s".into(), view);
    model.foreground.insert("b".into(), vec![7]);
    let record = |state, title: &str, stamp: &str| StatusRecord {
        state,
        kind: (state == ProgramState::Blocked).then_some(BlockedKind::Question),
        title: Some(title.into()),
        stamp: Some(stamp.into()),
        owner: Some(7),
        ..Default::default()
    };
    let mut entry = |records: &[(&str, StatusRecord)], progress: Option<TerminalProgress>| {
        let records = records.iter().map(|(id, r)| ((*id).to_owned(), r.clone()));
        model.activity.insert("b".into(), records.collect());
        model.progress = progress.map(|p| ("b".to_owned(), p)).into_iter().collect();
        inventory(&model).remove(0)
    };
    let none = None;
    let asks = ("ask", record(ProgramState::Blocked, "Ship?", "2"));
    let works = ("", record(ProgramState::Working, "", "1"));
    let done = ("", record(ProgramState::Done, "Shipped", "3"));
    let rest = |left| ("rex-rune/rest", record(ProgramState::Idle, left, "4"));

    // An older app doesn't know "beside" and keeps every question under Needs you.
    let found = entry(&[asks.clone(), works.clone()], none);
    assert_eq!((found.state, found.beside), ("waiting", true));
    // A permission that comes later, in a record that sorts before the question's.
    let allow = record(ProgramState::Blocked, "Allow?", "2026-12-30T10:00:00Z");
    let found = entry(&[("", allow), asks.clone()], none);
    assert_eq!(found.since.as_deref(), Some("2026-12-30T10:00:00Z"));
    let found = entry(&[asks, done.clone()], none);
    assert_eq!((found.state, found.beside), ("waiting", false));
    assert_eq!(found.result, None, "the question comes first");

    let found = entry(&[], none);
    assert_eq!((found.state, found.result), ("ready", None), "a shell");
    let found = entry(std::slice::from_ref(&done), none);
    assert_eq!((found.state, found.result.as_deref()), ("ready", Some("3")));
    for (records, stamp) in [
        (vec![done, rest("finished watching")], "3"),
        (vec![works.clone(), rest("finished watching")], "4"),
    ] {
        let found = entry(&records, none);
        assert_eq!((found.state, found.left), ("ready", Some("watching")));
        assert_eq!(found.result.as_deref(), Some(stamp));
    }
    let late = record(
        ProgramState::Idle,
        "finished watching",
        "2026-12-30T10:00:00Z",
    );
    let found = entry(&[works.clone(), ("rex-rune/rest", late)], none);
    assert_eq!(found.since.as_deref(), Some("2026-12-30T10:00:00Z"));
    let found = entry(&[works.clone(), rest("watching")], none);
    assert_eq!((found.state, found.watching), ("running", true));
    assert_eq!(found.result, None);

    let found = entry(&[works], Some(TerminalProgress::Paused(None)));
    assert_eq!((found.state, found.paused), ("ready", true));
    let found = entry(&[], Some(TerminalProgress::Indeterminate));
    assert_eq!(found.state, "running", "a program with only a progress bar");
}
