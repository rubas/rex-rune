//! The project browser joins the catalogs of connected hosts with the tabs
//! the By state list already knows. Projects have paths, tabs have host and
//! window identities. Neither a display name nor a row number is a target.
use super::{
    activity::focused_block,
    matching,
    notify::NoteTarget,
    panel::PanelKind,
    terminal_list::Row,
    terminals::{Listed, Section},
    workspace::{HostId, HostState, Workspace},
};
use rex_rune::connection::{
    HostCommand, HostModel,
    projects::{self, Agent, Catalog, Opened, Reply, Request, Target},
};
use std::{collections::BTreeMap, time::Instant};

mod view;
pub use view::{button, dialog};

pub const ACTION: &str = "client.project.open";

type CatalogReply = flume::Receiver<Reply<Catalog>>;

/// Only a reply from this connection can be reused. The server checks
/// the checkout and requested agent again before opening a window.
pub(super) enum Listing {
    Loading(CatalogReply),
    Ready(Catalog, Option<CatalogReply>),
    Failed(String),
}

impl HostState {
    fn project_listing(&self) -> Option<&Listing> {
        let (epoch, listing) = self.projects.as_ref()?;
        (*epoch == self.model.connection_epoch && available(&self.model)).then_some(listing)
    }

    fn catalog(&self) -> Option<&Catalog> {
        match self.project_listing()? {
            Listing::Ready(c, _) => Some(c),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Host,
    Agent,
}

pub struct Launch {
    target: Target,
    host: HostId,
    agent: Agent,
    task: String,
    state: LaunchState,
}

enum LaunchState {
    Starting {
        epoch: u64,
        receive: flume::Receiver<Reply<Opened>>,
    },
    Opening {
        epoch: u64,
        tab: Row,
        navigation: u64,
        deadline: Instant,
    },
    Retry,
}

#[derive(Clone, Debug)]
pub struct Browser {
    selected: Option<Target>,
    host: Option<HostId>,
    agent: Agent,
    menu: Option<Menu>,
}

struct Task {
    target: NoteTarget,
    title: String,
    branch: Option<String>,
    host: String,
    section: Section,
}

struct Project {
    target: Target,
    pinned: bool,
    tasks: Vec<Task>,
    rank: matching::Key,
}

impl Project {
    fn new(target: Target, pinned: &[String]) -> Self {
        Self {
            pinned: matches!(&target, Target::Project(path) if pinned.contains(path)),
            target,
            tasks: Vec::new(),
            rank: matching::UNLIT,
        }
    }

    fn name(&self) -> &str {
        self.target.session().rsplit('/').next().unwrap()
    }
}

impl Browser {
    fn catalog<'a>(&self, s: &'a Workspace) -> Option<&'a Catalog> {
        s.hosts[s.host_index(self.host?)?].catalog()
    }

    /// The button, Return and the shortcut all check the same destination.
    /// A catalog from an earlier connection never authorizes a launch.
    fn destination(
        &self,
        s: &Workspace,
        project: Option<&Project>,
    ) -> Result<Option<usize>, String> {
        let Some(index) = self.host.and_then(|id| s.host_index(id)) else {
            return Err("Choose a server for the new agent.".into());
        };
        let host = &s.hosts[index];
        let label = &s.settings.hosts[index].label;
        if !host.model.connected {
            return Err(format!("{label} is offline. Choose a server to reconnect."));
        }
        let Some(listing) = host.project_listing() else {
            return Err(format!(
                "{label} does not offer projects. Choose another server."
            ));
        };
        if s.project_launch.is_some() {
            return Ok(None);
        }
        let catalog = match listing {
            Listing::Failed(error) => return Err(error.clone()),
            Listing::Loading(_) => return Ok(None),
            Listing::Ready(catalog, _) => catalog,
        };
        let Some(project) = project else {
            return Ok(None);
        };
        if !catalog.offers(&project.target) {
            return Err(match project.target {
                Target::Project(_) => format!("No checkout on {label}. Choose another server."),
                Target::NoProject => format!("{label} requires a project. Choose another server."),
            });
        }
        if !catalog.agents.contains(&self.agent) {
            return Err(if catalog.agents.is_empty() {
                format!("No agents installed on {label}.")
            } else {
                "Choose an available agent.".into()
            });
        }
        Ok(Some(index))
    }

    fn index(&self, projects: &[Project]) -> Option<usize> {
        match &self.selected {
            Some(id) => projects.iter().position(|p| &p.target == id),
            None => (!projects.is_empty()).then_some(0),
        }
    }

    fn selected<'a>(&self, projects: &'a [Project]) -> Option<&'a Project> {
        self.index(projects).map(|index| &projects[index])
    }
}

impl Workspace {
    fn project_rows(&self) -> Vec<Project> {
        let mut projects = BTreeMap::new();
        let pins = &self.settings.pinned_projects;
        for catalog in self.hosts.iter().filter_map(HostState::catalog) {
            if catalog.without_project {
                projects
                    .entry(projects::NO_PROJECT)
                    .or_insert_with(|| Project::new(Target::NoProject, pins));
            }
            for path in &catalog.projects {
                projects
                    .entry(path.as_str())
                    .or_insert_with(|| Project::new(Target::Project(path.clone()), pins));
            }
        }
        for (section, rows) in self.terminals_by_state(Instant::now()) {
            for Listed { host, terminal: t } in rows {
                if t.facts.opener.is_some() || t.background {
                    continue;
                }
                let machine = &self.hosts[host];
                let config = &self.settings.hosts[host];
                let Some(catalog) = machine.catalog() else {
                    continue;
                };
                let cwd = machine
                    .model
                    .window_in(&t.session, Some(&t.window))
                    .and_then(focused_block)
                    .and_then(|b| machine.model.places.get(b))
                    .and_then(|p| p.cwd.as_deref());
                let relative = cwd
                    .zip(config.session_directory.as_deref())
                    .and_then(|(cwd, root)| cwd.strip_prefix(root.trim_end_matches('/')))
                    .and_then(|dir| dir.strip_prefix('/'));
                let label = machine
                    .model
                    .sessions
                    .iter()
                    .find(|sess| sess.session_id == t.session)
                    .map(|sess| sess.label.as_str());
                let Some(path) = identify(catalog, relative, t.facts.repo.as_deref(), label) else {
                    continue;
                };
                let is_agent = t.facts.model.is_some()
                    || t.facts.repo.is_some()
                    || label == Some(path)
                    || matches!(t.program.name.as_deref(), Some("codex" | "claude" | "agy"));
                if !is_agent {
                    continue;
                }
                let branch = relative
                    .and_then(|dir| dir.strip_prefix(path))
                    .and_then(|dir| dir.strip_prefix("/.claude/worktrees/"))
                    .and_then(|dir| dir.split('/').next())
                    .filter(|b| !b.is_empty())
                    .map(str::to_owned);
                projects
                    .get_mut(path)
                    .expect("catalog project")
                    .tasks
                    .push(Task {
                        target: NoteTarget {
                            host: machine.id,
                            session: t.session,
                            window: Some(t.window),
                        },
                        title: t.name,
                        branch,
                        host: config.label.clone(),
                        section,
                    });
            }
        }
        let query = self.query();
        let mut rows: Vec<_> = projects
            .into_values()
            .filter_map(|mut p| {
                let name = matching::find(&query, p.name())
                    .or_else(|| matching::find(&query, p.target.session()));
                let rank = |t: &Task| {
                    matching::find(&query, &t.title)
                        .or_else(|| t.branch.as_ref().and_then(|b| matching::find(&query, b)))
                        .or_else(|| matching::find(&query, &t.host))
                        .map_or(matching::UNLIT, |m| m.0)
                };
                if !query.is_empty() {
                    p.tasks.sort_by_key(rank);
                }
                p.rank = name.map(|m| m.0).or_else(|| p.tasks.first().map(rank))?;
                (p.rank != matching::UNLIT).then_some(p)
            })
            .collect();
        rows.sort_by(|a, b| {
            let key = |p: &Project| {
                (
                    p.target == Target::NoProject,
                    p.rank,
                    !p.pinned,
                    p.tasks.is_empty(),
                )
            };
            key(a).cmp(&key(b)).then_with(|| a.name().cmp(b.name()))
        });
        rows
    }
}

/// The same short name can belong to different owners. A checkout or project
/// session names the owner; a bare repo report only works if it is unique.
fn identify<'a>(
    catalog: &'a Catalog,
    relative: Option<&str>,
    repo: Option<&str>,
    session: Option<&str>,
) -> Option<&'a str> {
    if catalog.without_project && session == Some(projects::NO_PROJECT) {
        return Some(projects::NO_PROJECT);
    }
    let paths = || catalog.projects.iter().map(String::as_str);
    if let Some(dir) = relative
        && let Some(path) =
            paths().find(|p| dir == *p || dir.strip_prefix(p).is_some_and(|r| r.starts_with('/')))
    {
        return Some(path);
    }
    if let Some(path) = paths().find(|p| Some(*p) == session) {
        return Some(path);
    }
    let name = repo?;
    let mut matching = paths().filter(|p| p.rsplit('/').next() == Some(name));
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}

pub(super) fn available(model: &HostModel) -> bool {
    model.connected
        && model.keymap.as_ref().is_some_and(|k| {
            k.reply
                .actions
                .iter()
                .any(|a| a.name == projects::ACTION && a.kind.as_deref() == Some("lua"))
        })
}

fn result<T>(rx: &flume::Receiver<Reply<T>>) -> Option<Reply<T>> {
    match rx.try_recv() {
        Ok(reply) => Some(reply),
        Err(flume::TryRecvError::Empty) => None,
        Err(flume::TryRecvError::Disconnected) => Some(Err(
            "The server disconnected. Check the open agents before trying again.".into(),
        )),
    }
}

impl Workspace {
    fn browser(&self) -> Option<&Browser> {
        let PanelKind::Projects(b) = &self.panel.as_ref()?.kind else {
            return None;
        };
        Some(b)
    }
    fn browser_mut(&mut self) -> Option<&mut Browser> {
        let PanelKind::Projects(b) = &mut self.panel.as_mut()?.kind else {
            return None;
        };
        Some(b)
    }

    pub fn open_projects(&mut self) {
        if let Some(launch) = &self.project_launch
            && !matches!(launch.state, LaunchState::Retry)
        {
            self.inform(match &launch.target {
                Target::Project(path) => format!("Starting an agent for {path}…"),
                Target::NoProject => "Starting an agent…".to_owned(),
            });
            return;
        }
        let host = match &self.settings.project_host {
            Some(label) => self.settings.hosts.iter().position(|h| &h.label == label),
            None => Some(self.active),
        }
        .map(|i| self.hosts[i].id);
        // Reopen a failed background launch only on request, never resubmit it.
        let retry = self.project_launch.take();
        let browser = Browser {
            selected: retry.as_ref().map(|d| d.target.clone()),
            host: retry.as_ref().map(|d| d.host).or(host),
            agent: retry.as_ref().map_or(Agent::Codex, |d| d.agent),
            menu: None,
        };
        self.open_panel(
            PanelKind::Projects(Box::new(browser)),
            "Open project",
            &[
                (
                    "Search",
                    "Find a project, agent or branch",
                    retry.as_ref().map_or("", |d| d.target.session()),
                ),
                (
                    "New task",
                    "Add a task (optional)",
                    retry.as_ref().map_or("", |d| d.task.as_str()),
                ),
            ],
        );
        self.read_projects(true);
    }

    // Fetch once when the action becomes available, then refresh on each
    // open. Keep a usable list on screen while that same server replies.
    fn read_projects(&mut self, refresh: bool) -> bool {
        let mut changed = false;
        for index in 0..self.hosts.len() {
            let host = &mut self.hosts[index];
            let epoch = host.model.connection_epoch;
            if !available(&host.model) {
                changed |= host.projects.take().is_some();
                continue;
            }
            if let Some((known, listing)) = &mut host.projects
                && *known == epoch
            {
                if let Listing::Loading(rx) | Listing::Ready(_, Some(rx)) = listing {
                    if let Some(reply) = result(rx) {
                        match (listing, reply) {
                            (slot, Ok(c)) => *slot = Listing::Ready(c, None),
                            // A failed refresh doesn't invalidate this connection's
                            // last successful list. Start still checks the checkout.
                            (Listing::Ready(_, pending), Err(_)) => *pending = None,
                            (slot, Err(e)) => *slot = Listing::Failed(e),
                        }
                        changed = true;
                    }
                    continue;
                }
                if !refresh {
                    continue;
                }
            }
            let (reply, rx) = flume::bounded(1);
            let listing = match host.projects.take() {
                Some((known, Listing::Ready(c, _))) if known == epoch => {
                    Listing::Ready(c, Some(rx))
                }
                _ => Listing::Loading(rx),
            };
            host.projects = Some((epoch, listing));
            self.send(
                index,
                HostCommand::Project {
                    epoch,
                    request: Box::new(Request::List(reply)),
                },
            );
            changed = true;
        }
        changed
    }

    pub fn poll_projects(&mut self, tx: &mut rune::Tx) -> bool {
        let changed = self.read_projects(false);
        let open = self.browser().is_some();
        // The launch reply names a tab before its view and input stream arrive.
        // Keep the modal over the previous terminal until the new one owns input.
        if let Some(LaunchState::Opening {
            epoch,
            tab,
            navigation,
            deadline,
        }) = self.project_launch.as_ref().map(|launch| &launch.state)
        {
            let model = self.model();
            let now = Instant::now();
            let current = self.hosts[self.active].id == tab.host
                && model.connected
                && model.connection_epoch == *epoch;
            let arrived = self.tab_in_front(self.active, &tab.session, &tab.window);
            let ready = arrived
                && self
                    .active_terminal()
                    .is_some_and(|term| term.status().live);
            // A stale session list can prune the pending visit before the worker replies.
            let waiting = match model.navigation_result {
                Some((id, ok)) if id == *navigation => ok && arrived,
                _ => self
                    .navigation
                    .pending
                    .as_ref()
                    .is_none_or(|p| p.id == *navigation),
            };
            if open && current && waiting && !ready && now < *deadline {
                tx.wake_after(*deadline - now);
                return changed;
            }
            self.project_launch = None;
            if open {
                self.close_panel(tx);
                if !current || !ready {
                    self.warn("The agent started. Check the sidebar to open it.");
                } else if self.option_choice {
                    tx.focus(super::input::TERMINAL_FOCUS, false);
                }
            }
            return open;
        }
        let Some(Launch {
            state: LaunchState::Starting { epoch, receive },
            host,
            ..
        }) = self.project_launch.as_ref()
        else {
            return changed && open;
        };
        let Some(reply) = result(receive) else {
            return changed && open;
        };
        let host = self.host_index(*host).filter(|&i| {
            self.hosts[i].model.connected && self.hosts[i].model.connection_epoch == *epoch
        });
        let mut launch = self.project_launch.take().unwrap();
        match (host, reply) {
            (Some(i), Ok(tab)) => {
                if open {
                    self.select_window(i, tab.session_id, tab.window_id, tx);
                    if let Some(pending) = &self.navigation.pending {
                        launch.state = LaunchState::Opening {
                            epoch: self.hosts[i].model.connection_epoch,
                            tab: Row::aimed(&pending.visit).unwrap(),
                            navigation: pending.id,
                            deadline: pending.deadline,
                        };
                        self.project_launch = Some(launch);
                    } else if self.browser().is_some() {
                        self.close_panel(tx);
                    }
                } else {
                    let label = &self.settings.hosts[i].label;
                    self.inform(match launch.target {
                        Target::Project(path) => format!("Started an agent for {path} on {label}."),
                        Target::NoProject => format!("Started an agent on {label}."),
                    });
                }
                if let Some(warning) = tab.warning {
                    self.warn(warning)
                }
            }
            (_, reply) => {
                let message = reply
                    .err()
                    .unwrap_or_else(|| "The server reconnected. Check its open agents.".into());
                if open {
                    self.panel.as_mut().unwrap().error = Some(message);
                } else {
                    self.notify(format!("{} · {message}", launch.target.session()));
                    launch.state = LaunchState::Retry;
                    self.project_launch = Some(launch);
                }
            }
        }
        true
    }

    fn pick_project(&mut self, target: Target, tx: &mut rune::Tx) {
        let Some(b) = self.browser_mut() else { return };
        b.menu = None;
        tx.scroll_into_view(format!("project:{}", target.session()));
        b.selected = Some(target);
        self.panel.as_mut().unwrap().error = None;
        tx.instant();
    }

    fn toggle_project_pin(&mut self, path: String, tx: &mut rune::Tx) {
        let pins = &mut self.settings.pinned_projects;
        if pins.contains(&path) {
            pins.retain(|p| *p != path);
        } else {
            pins.push(path.clone());
        }
        self.save();
        self.pick_project(Target::Project(path), tx);
    }

    // A delayed server reply may add a higher-ranked project. Once someone has
    // started composing, keep their draft attached to the project they saw.
    fn composing_project(&mut self) {
        let Some(b) = self.browser() else { return };
        if b.selected.is_none() {
            let target = self.project_rows().into_iter().next().map(|p| p.target);
            self.browser_mut().unwrap().selected = target;
        }
    }

    fn start_project(&mut self) {
        let Some(b) = self.browser() else { return };
        let rows = self.project_rows();
        let Some(p) = b.selected(&rows) else { return };
        let Ok(Some(index)) = b.destination(self, Some(p)) else {
            return;
        };
        let host = self.hosts[index].id;
        let epoch = self.hosts[index].model.connection_epoch;
        let agent = b.agent;
        let task = self.panel.as_ref().unwrap().inputs[1].text.clone();
        let (reply, receive) = flume::bounded(1);
        self.browser_mut().unwrap().selected = Some(p.target.clone());
        self.project_launch = Some(Launch {
            target: p.target.clone(),
            host,
            agent,
            task: task.clone(),
            state: LaunchState::Starting { epoch, receive },
        });
        self.panel.as_mut().unwrap().error = None;
        self.send(
            index,
            HostCommand::Project {
                epoch,
                request: Box::new(Request::Start {
                    target: p.target.clone(),
                    agent,
                    task,
                    reply,
                }),
            },
        );
    }
}
