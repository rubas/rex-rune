//! The project chooser joins the catalogs of connected hosts. A project is its path.
//! Neither a display name nor a row number is a target.
use super::{
    matching,
    navigation::{self, Visit},
    panel::PanelKind,
    spoken::About,
    workspace::{HostId, HostState, Workspace},
};
use rex_rune::connection::{
    HostCommand, HostModel,
    projects::{self, Agent, Catalog, Effort, Model, Opened, Pick, Reply, Request, Target},
};
use rex_rune::settings::project_history::{Choice, Draft, History};
use rex_rune::usage_log::millis;
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

mod choices;
mod view;
mod voice;
pub(super) use choices::{agent_icon, agent_name};
pub(super) use view::control;
pub use view::{dialog, server_buttons};

pub const ACTION: &str = "client.project.open";
/// The field with the task.
pub(super) const TASK: &str = "project-task";

type CatalogReply = flume::Receiver<Reply<Catalog>>;

/// Only a reply from this connection can be reused. The server checks
/// the checkout and requested agent again before opening a window.
pub(super) enum Listing {
    Loading(CatalogReply),
    Ready(Arc<Catalog>, Option<CatalogReply>),
    Failed(String),
}

impl HostState {
    fn project_listing(&self) -> Option<&Listing> {
        let (epoch, listing) = self.projects.as_ref()?;
        (*epoch == self.model.connection_epoch && available(&self.model)).then_some(listing)
    }

    pub(super) fn catalog(&self) -> Option<&Arc<Catalog>> {
        match self.project_listing()? {
            Listing::Ready(c, _) => Some(c),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Host,
    Model,
    Effort,
}

/// A launch usually finishes sooner, and the chooser closes without showing that it waits.
const QUIET_START: Duration = Duration::from_millis(250);
/// Fetch a project again when its task is still being written after this time. The server
/// skips the fetch of a launch within two minutes of the last one.
const FETCH_AGAIN: Duration = Duration::from_secs(90);

pub struct Pending {
    draft: Draft,
    options: Options,
    /// The recordings that go along.
    spoken: Vec<u64>,
    host: HostId,
    epoch: u64,
    started: SystemTime,
    step: Step,
}

/// What a start says beside its project and task.
struct Options {
    agent: Agent,
    origin: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    /// What the agent does with its voice notes.
    told: String,
}

enum Step {
    /// Its voice notes go first, as the task names their files.
    Speaking(flume::Receiver<Reply<Vec<String>>>),
    Starting(flume::Receiver<Reply<Opened>>),
}

pub enum Launch {
    Starting(Box<Pending>),
    Opening {
        visit: Visit,
        epoch: u64,
        deadline: Instant,
    },
}

#[derive(Clone, Debug)]
pub struct Browser {
    selected: Option<Target>,
    editing: Option<Target>,
    restored: Option<Draft>,
    default_host: Option<HostId>,
    host: Option<HostId>,
    this_server_only: bool,
    /// What he chose for this one task.
    chosen: Option<(Agent, Pick)>,
    menu: Option<Menu>,
    /// The highlighted row while a model is searched for.
    cursor: usize,
    fetched: Option<(Target, HostId, Instant)>,
    sent: Option<Instant>,
    /// Starts once his voice note is there, and whether another task follows.
    waits: Option<bool>,
    opened: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RowInputs {
    catalogs: Vec<Arc<Catalog>>,
    pins: Vec<String>,
    recent: Vec<String>,
}

/// Reopening the chooser can reuse the unfiltered list even after a search.
/// The revision identifies this exact order of keys to Rune's virtual list.
#[derive(Default)]
pub(super) struct ProjectCache {
    inputs: Option<RowInputs>,
    full: Arc<Vec<Project>>,
    search: Option<(String, Arc<Vec<Project>>)>,
    revision: u64,
}

#[derive(Clone, Debug)]
struct Project {
    repeated: bool,
    recent: Option<usize>,
    target: Target,
    pinned: bool,
    rank: matching::Key,
}

impl Project {
    fn new(target: Target, pinned: &[String]) -> Self {
        Self {
            repeated: false,
            recent: None,
            pinned: matches!(&target, Target::Project(path) if pinned.contains(path)),
            target,
            rank: matching::UNLIT,
        }
    }

    fn name(&self) -> &str {
        self.target.session().rsplit('/').next().unwrap()
    }
}

impl Browser {
    fn includes(&self, id: HostId) -> bool {
        !self.this_server_only || self.host == Some(id)
    }

    fn catalog<'a>(&self, s: &'a Workspace) -> Option<&'a Catalog> {
        s.hosts[s.host_index(self.host?)?]
            .catalog()
            .map(Arc::as_ref)
    }

    fn agent(&self, s: &Workspace) -> Agent {
        let preset = |c: &Catalog| Agent::ALL.into_iter().find(|a| c.agents.contains(a));
        self.chosen
            .as_ref()
            .map(|(agent, _)| *agent)
            .or_else(|| preset(self.catalog(s)?))
            .unwrap_or(Agent::ALL[0])
    }

    fn pick(&self, agent: Agent) -> Pick {
        self.chosen
            .as_ref()
            .filter(|(chosen, _)| *chosen == agent)
            .map(|(_, pick)| pick.clone())
            .unwrap_or_default()
    }

    /// The model of an agent, on a server that names them.
    fn model<'a>(&self, s: &'a Workspace, agent: Agent) -> Option<&'a Model> {
        let catalog = self.catalog(s)?;
        catalog
            .choices(agent)
            .filter(|c| c.names_models())
            .and_then(|_| catalog.model(agent, &self.pick(agent)))
    }

    fn effort<'a>(&self, s: &'a Workspace, agent: Agent) -> Option<&'a Effort> {
        self.catalog(s)?.effort(agent, &self.pick(agent))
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
        if !s.can_start(catalog, &project.target) {
            return Err(match project.target {
                Target::Project(_) => format!("No checkout on {label}. Choose another server."),
                Target::NoProject => format!("{label} requires a project. Choose another server."),
            });
        }
        if !catalog.agents.contains(&self.agent(s)) {
            return Err(if catalog.agents.is_empty() {
                format!("No agents installed on {label}.")
            } else {
                "Choose an available agent.".into()
            });
        }
        if !s.task_sounds(&project.target).is_empty() {
            s.told_of_voice(self, catalog)?;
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
    /// Where a server that lacks a project would clone it from: the address that another names.
    fn clone_origin(&self, catalog: &Catalog, target: &Target) -> Option<&str> {
        let Target::Project(path) = target else {
            return None;
        };
        if !catalog.clone || catalog.offers(target) {
            return None;
        }
        let mut catalogs = self.hosts.iter().filter_map(HostState::catalog);
        catalogs
            .find_map(|c| c.origins.get(path))
            .map(String::as_str)
    }

    fn can_start(&self, catalog: &Catalog, target: &Target) -> bool {
        catalog.offers(target) || self.clone_origin(catalog, target).is_some()
    }

    fn project_rows(&self) -> Arc<Vec<Project>> {
        let browser = self.browser().unwrap();
        let catalogs = self
            .hosts
            .iter()
            .filter(|h| browser.includes(h.id))
            .filter_map(HostState::catalog)
            .cloned()
            .collect();
        // Typing a task or moving focus doesn't change the results. Compare
        // the live inputs so a server reply is visible immediately.
        let inputs = RowInputs {
            catalogs,
            pins: self.settings.pinned_projects.clone(),
            recent: self
                .project_history
                .recent
                .iter()
                .filter_map(|(_, c)| match &c.target {
                    Target::Project(path) if !self.settings.pinned_projects.contains(path) => {
                        Some(path.clone())
                    }
                    _ => None,
                })
                .collect(),
        };
        self.project_cache.borrow_mut().rows(inputs, self.query())
    }
}

impl ProjectCache {
    fn rows(&mut self, inputs: RowInputs, query: String) -> Arc<Vec<Project>> {
        if self.inputs.as_ref() != Some(&inputs) {
            self.full = Arc::new(inputs.projects());
            self.inputs = Some(inputs);
            self.search = None;
            self.revision += 1;
        }
        if query.is_empty() {
            return Arc::clone(&self.full);
        }
        if let Some((key, rows)) = &self.search
            && *key == query
        {
            return Arc::clone(rows);
        }
        let mut rows: Vec<_> = self.full.iter().filter_map(|p| p.matched(&query)).collect();
        // Ties preserve the unfiltered order, including pins and recent projects.
        rows.sort_by_key(|p| (p.target == Target::NoProject, p.rank));
        let rows = Arc::new(rows);
        self.search = Some((query, Arc::clone(&rows)));
        self.revision += 1;
        rows
    }
}

/// Lists that don't highlight matches can skip alignment for a literal prefix.
fn match_rank(query: &str, label: &str) -> Option<matching::Key> {
    if label
        .get(..query.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(query))
    {
        return Some(matching::PREFIX);
    }
    // Reject an ASCII miss before allocating the fuzzy alignment tables.
    if query.is_ascii() && label.is_ascii() {
        let mut bytes = label.bytes();
        if !query
            .bytes()
            .all(|q| bytes.any(|c| c.eq_ignore_ascii_case(&q)))
        {
            return None;
        }
    }
    matching::find(query, label).map(|(key, _)| key)
}

impl Project {
    fn matched(&self, query: &str) -> Option<Self> {
        let rank =
            match_rank(query, self.name()).or_else(|| match_rank(query, self.target.session()))?;
        Some(Self {
            rank,
            ..self.clone()
        })
    }
}

impl RowInputs {
    fn projects(&self) -> Vec<Project> {
        let mut projects = BTreeMap::new();
        let pins = &self.pins;
        for catalog in &self.catalogs {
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
        let mut rank = 0;
        for path in &self.recent {
            if let Some(p) = projects.get_mut(path.as_str()) {
                p.recent = Some(rank);
                rank += 1;
                if rank == 5 {
                    break;
                }
            }
        }
        let mut rows: Vec<_> = projects.into_values().collect();
        let mut seen = HashSet::new();
        let repeated: HashSet<_> = rows
            .iter()
            .map(Project::name)
            .filter(|name| !seen.insert(*name))
            .map(str::to_owned)
            .collect();
        for row in &mut rows {
            row.repeated = repeated.contains(row.name());
        }
        rows.sort_by(|a, b| {
            let key = |p: &Project| {
                (
                    p.target == Target::NoProject,
                    !p.pinned,
                    p.recent.unwrap_or(usize::MAX),
                )
            };
            key(a).cmp(&key(b)).then_with(|| a.name().cmp(b.name()))
        });
        rows
    }
}

pub(super) fn available(model: &HostModel) -> bool {
    model.offers_lua_action(projects::ACTION)
}

fn result<T>(rx: &flume::Receiver<Reply<T>>) -> Option<Reply<T>> {
    match rx.try_recv() {
        Ok(reply) => Some(reply),
        Err(flume::TryRecvError::Empty) => None,
        Err(flume::TryRecvError::Disconnected) => Some(Err(
            "The server disconnected. Check whether the agent started before trying again.".into(),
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
        self.open_projects_on(None);
    }

    fn open_projects_on(&mut self, requested: Option<HostId>) {
        if self.project_launch.is_some() {
            self.inform("Starting an agent…");
            return;
        }
        let default_host = requested.or_else(|| {
            match &self.settings.project_host {
                Some(label) => self.settings.hosts.iter().position(|h| &h.label == label),
                None => Some(self.active),
            }
            .map(|i| self.hosts[i].id)
        });
        let selected = self
            .project_draft(requested, None)
            .map(|d| d.choice.target.clone());
        let browser = Browser {
            selected,
            editing: None,
            restored: None,
            default_host,
            host: default_host,
            this_server_only: requested.is_some(),
            chosen: None,
            menu: None,
            cursor: 0,
            fetched: None,
            sent: None,
            waits: None,
            opened: Instant::now(),
        };
        self.open_panel(
            PanelKind::Projects(Box::new(browser)),
            "Open project",
            &[
                ("Search", "Find a project", ""),
                ("New task", "Add a task (optional)", ""),
                ("Model", "Find a model or agent", ""),
            ],
        );
        self.read_projects(true);
        self.sync_project();
    }

    fn endpoint_host(&self, endpoint: &str) -> Option<HostId> {
        self.settings
            .hosts
            .iter()
            .position(|h| h.endpoint == endpoint)
            .map(|i| self.hosts[i].id)
    }

    fn project_draft(&self, host: Option<HostId>, target: Option<&Target>) -> Option<&Draft> {
        self.project_history.drafts.iter().rev().find(|draft| {
            target.is_none_or(|t| t == &draft.choice.target)
                && self
                    .endpoint_host(&draft.choice.endpoint)
                    .is_some_and(|id| host.is_none_or(|h| h == id))
        })
    }

    fn update_history(&mut self, edit: impl Fn(&mut History)) {
        if let Err(e) = self.project_history.update(&self.settings_path, edit) {
            self.notify(format!("Couldn’t save project history: {e}"));
        }
    }

    pub(super) fn leave_projects(&mut self) {
        if self.browser().is_none() {
            return;
        }
        self.save_project_draft();
        // Dismissing the chooser gives up navigation, so another chooser
        // can open while the server finishes the previous request.
        if let Some(Launch::Starting(pending)) = self.project_launch.take() {
            self.background_projects.push(*pending);
        }
    }

    pub(super) fn save_project_draft(&mut self) {
        let Some(b) = self.browser() else { return };
        if self.project_launch.is_some() {
            return;
        }
        let Some(target) = b.editing.clone() else {
            return;
        };
        let task = &self.panel.as_ref().unwrap().inputs[1].text;
        let Some(index) = b.host.and_then(|h| self.host_index(h)) else {
            return;
        };
        // A recording has no words to save, but finds its project again.
        let next = (!task.is_empty() || self.speaks_for(&target)).then(|| Draft {
            choice: Choice {
                target,
                endpoint: self.settings.hosts[index].endpoint.clone(),
            },
            chosen: b.chosen.clone(),
            task: task.clone(),
        });
        if b.restored != next {
            let old = b.restored.clone();
            self.update_history(|h| h.replace(old.as_ref(), next.as_ref()));
            self.browser_mut().unwrap().restored = next;
        }
    }

    fn sync_project(&mut self) -> bool {
        let Some(b) = self.browser() else {
            return false;
        };
        if self.project_launch.is_some() {
            return false;
        }
        let target = b
            .selected
            .clone()
            .or_else(|| self.project_rows().first().map(|p| p.target.clone()));
        if b.editing == target {
            return false;
        }
        self.forget_start();
        let b = self.browser().unwrap();
        // Text can arrive while the first catalog is still loading.
        if b.editing.is_none() && !self.panel.as_ref().unwrap().inputs[1].text.is_empty() {
            let b = self.browser_mut().unwrap();
            b.selected = target.clone();
            b.editing = target;
            return true;
        }
        self.save_project_draft();
        let b = self.browser().unwrap();
        let explicit = b.this_server_only.then_some(b.host).flatten();
        let draft = target
            .as_ref()
            .and_then(|t| self.project_draft(explicit, Some(t)))
            .cloned();
        let choice = draft.as_ref().map(|d| &d.choice).or_else(|| {
            self.project_history
                .recent
                .iter()
                .map(|(_, c)| c)
                .find(|c| Some(&c.target) == target.as_ref())
        });
        let host = explicit.or_else(|| match choice {
            Some(c) => self.endpoint_host(&c.endpoint),
            None => b.default_host,
        });
        let b = self.browser_mut().unwrap();
        b.editing = target;
        b.host = host;
        // It stays with the task that he leaves. Without one, it goes along.
        if b.restored.is_some() || draft.is_some() {
            b.chosen = draft.as_ref().and_then(|d| d.chosen.clone());
        }
        b.restored = draft;
        if b.restored.is_some() {
            b.selected = b.editing.clone();
        }
        let text = b
            .restored
            .as_ref()
            .map(|d| d.task.clone())
            .unwrap_or_default();
        self.edit_input(1).replace_text(text);
        true
    }

    // Fetch once when the action becomes available, then refresh on each
    // open. Keep a usable list on screen while that same server replies.
    pub(super) fn read_projects(&mut self, refresh: bool) -> bool {
        let mut changed = false;
        for index in 0..self.hosts.len() {
            let refresh = refresh
                && self
                    .browser()
                    .is_none_or(|b| b.includes(self.hosts[index].id));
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
                            (slot, Ok(c)) => *slot = Listing::Ready(Arc::new(c), None),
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
            let rx = self.ask(index, epoch, Request::List);
            let host = &mut self.hosts[index];
            let listing = match host.projects.take() {
                Some((known, Listing::Ready(c, _))) if known == epoch => {
                    Listing::Ready(c, Some(rx))
                }
                _ => Listing::Loading(rx),
            };
            host.projects = Some((epoch, listing));
            changed = true;
        }
        changed
    }

    pub(super) fn opening_project(&self) -> Option<&Visit> {
        match self.project_launch.as_ref()? {
            Launch::Opening { visit, .. } => Some(visit),
            _ => None,
        }
    }

    fn finish_start(
        &mut self,
        pending: Pending,
        reply: Reply<Opened>,
        foreground: bool,
        tx: &mut rune::Tx,
    ) {
        let Pending {
            host,
            epoch,
            draft,
            spoken,
            started,
            ..
        } = pending;
        if reply.is_ok() {
            self.spoken.drop_sent(&spoken);
        }
        let index = self.host_index(host).filter(|&i| {
            self.hosts[i].model.connected
                && self.hosts[i].model.connection_epoch == epoch
                && self.settings.hosts[i].endpoint == draft.choice.endpoint
        });
        match (index, reply) {
            (Some(i), Ok(tab)) => {
                self.update_history(|h| h.remember(started, &draft.choice));
                if foreground {
                    self.observe_navigation();
                    let visit = Visit {
                        host,
                        session: tab.session_id,
                        window: Some(tab.window_id),
                    };
                    self.project_launch = Some(Launch::Opening {
                        visit: visit.clone(),
                        epoch,
                        deadline: Instant::now() + navigation::TIMEOUT,
                    });
                    self.navigate_to(visit, tx);
                } else {
                    let label = &self.settings.hosts[i].label;
                    self.inform(match draft.choice.target {
                        Target::Project(path) => format!("Started an agent for {path} on {label}."),
                        Target::NoProject => format!("Started an agent on {label}."),
                    });
                }
                if let Some(warning) = tab.warning {
                    self.warn(warning);
                }
            }
            // It runs, but the connection to it is gone. Its task must not come back as a
            // draft, or the next Enter would start it twice.
            (None, Ok(_)) => {
                self.update_history(|h| h.remember(started, &draft.choice));
                if foreground {
                    self.edit_input(1).replace_text("");
                    self.close_panel(tx);
                }
                self.warn("The agent started. Check the sidebar to open it.");
            }
            (_, Err(message)) => {
                if foreground {
                    self.panel.as_mut().unwrap().error = Some(message);
                } else {
                    self.notify(format!("{} · {message}", draft.choice.target.session()));
                    let kept = !draft.task.is_empty() || !spoken.is_empty();
                    if self.host_index(host).is_some() && kept {
                        self.update_history(|h| h.replace(None, Some(&draft)));
                    }
                }
            }
        }
    }

    // A new worktree starts from the remote's latest commit. Fetching takes most of that
    // time, so it runs while the task is being written.
    fn fetch_ahead(&mut self) {
        let Some(b) = self.browser() else { return };
        let (Some(target @ Target::Project(path)), Some(id)) = (&b.editing, b.host) else {
            return;
        };
        let begun = !self.task_text().is_empty() || self.speaks_for(target);
        if self.project_launch.is_some() || !begun {
            return;
        }
        let recent = b
            .fetched
            .as_ref()
            .is_some_and(|(t, host, at)| t == target && *host == id && at.elapsed() < FETCH_AGAIN);
        if recent
            || !b
                .catalog(self)
                .is_some_and(|c| c.prepare && c.offers(target))
        {
            return;
        }
        let (target, request) = (target.clone(), Request::Prepare(path.clone()));
        let index = self.host_index(id).unwrap();
        let epoch = self.hosts[index].model.connection_epoch;
        self.browser_mut().unwrap().fetched = Some((target, id, Instant::now()));
        self.send(
            index,
            HostCommand::Project {
                epoch,
                request: Box::new(request),
            },
        );
    }

    pub fn poll_projects(&mut self, tx: &mut rune::Tx) -> bool {
        let open = self.browser().is_some();
        let mut changed = self.read_projects(false) && open;
        self.fetch_ahead();
        // A background reply never navigates or replaces a newer draft.
        for mut pending in std::mem::take(&mut self.background_projects) {
            if let Some(reply) = self.advance(&mut pending) {
                self.finish_start(pending, reply, false, tx);
                changed = true;
            } else {
                self.background_projects.push(pending);
            }
        }
        // From here on the button shows the wait, which needs a draw of its own.
        if let Some(b) = self.browser_mut()
            && let Some(sent) = b.sent
        {
            let quiet = QUIET_START.saturating_sub(sent.elapsed());
            if quiet.is_zero() {
                b.sent = None;
                changed = true;
            } else {
                tx.wake_after(quiet);
            }
        }
        let Some(launch) = &self.project_launch else {
            // A background launch can move a different project to the top without
            // a catalog reply. Explicit choices stay put.
            if self.browser().is_some_and(|b| b.selected.is_none()) {
                changed |= self.sync_project();
            }
            return changed;
        };
        match launch {
            Launch::Starting(_) => {
                let Some(Launch::Starting(mut pending)) = self.project_launch.take() else {
                    unreachable!()
                };
                let Some(reply) = self.advance(&mut pending) else {
                    self.project_launch = Some(Launch::Starting(pending));
                    return changed;
                };
                self.finish_start(*pending, reply, open, tx);
                true
            }
            // Keep the modal over the previous terminal until the new one owns input.
            Launch::Opening {
                visit,
                deadline,
                epoch,
            } => {
                let now = Instant::now();
                let current = self.hosts[self.active].id == visit.host
                    && self.model().connected
                    && self.model().connection_epoch == *epoch;
                let arrived = self.current_visit().as_ref() == Some(visit);
                let ready = arrived
                    && self
                        .active_terminal()
                        .is_some_and(|term| term.status().live);
                let pending = self
                    .navigation
                    .pending
                    .as_ref()
                    .is_some_and(|p| &p.visit == visit);
                if open && current && (pending || arrived) && !ready && now < *deadline {
                    tx.wake_after(*deadline - now);
                    return changed;
                }
                if open {
                    self.close_panel(tx);
                    // The terminal already has the keys. A fade would only hide it.
                    tx.instant();
                    if !current || !ready {
                        self.warn("The agent started. Check the sidebar to open it.");
                    } else if self.option_choice {
                        tx.focus(super::input::TERMINAL_FOCUS, false);
                    }
                }
                self.project_launch = None;
                changed || open
            }
        }
    }

    fn pick_project(&mut self, target: Target, tx: &mut rune::Tx) {
        let Some(b) = self.browser_mut() else { return };
        b.menu = None;
        b.waits = None;
        tx.scroll_into_view(format!("project:{}", target.session()));
        b.selected = Some(target);
        // After deliberately switching to a server without this checkout,
        // choosing a replacement project carries the task to that checkout.
        let b = self.browser().unwrap();
        let left = b.editing.clone().filter(|old| {
            b.this_server_only
                && b.catalog(self).is_some_and(|c| !self.can_start(c, old))
                && (!self.task_text().is_empty() || self.speaks_for(old))
        });
        if let Some(old) = left {
            let b = self.browser_mut().unwrap();
            b.editing = b.selected.clone();
            let new = b.editing.clone().unwrap();
            self.spoken.carry(&About::Task(old), &About::Task(new));
        } else {
            self.sync_project();
        }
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
        let Some(b) = self.browser_mut() else { return };
        b.menu = None;
        b.selected = b.editing.clone();
    }

    pub(super) fn start_project(&mut self, another: bool, tx: &mut rune::Tx) {
        let Some(b) = self.browser() else { return };
        let rows = self.project_rows();
        let Some(p) = b.selected(&rows) else { return };
        if b.editing.as_ref() != Some(&p.target) {
            // Display the new result's saved choices before accepting a launch.
            self.sync_project();
            return;
        }
        let Ok(Some(index)) = b.destination(self, Some(p)) else {
            return;
        };
        if self.waits_for_recording(another) {
            return;
        }
        let Some(b) = self.browser() else { return };
        let host = self.hosts[index].id;
        let epoch = self.hosts[index].model.connection_epoch;
        let agent = b.agent(self);
        let effort = b.effort(self, agent).map(|e| e.id.clone());
        let picked = b.model(self, agent).map(|m| m.id.clone());
        // The server's own default can say more than a name, such as a context size.
        let model = picked.clone().filter(|id| {
            let choices = b.catalog(self).and_then(|c| c.choices(agent));
            choices.is_some_and(|c| c.model != *id)
        });
        let catalog = b.catalog(self).unwrap();
        let origin = self.clone_origin(catalog, &p.target).map(str::to_owned);
        let sounds = self.task_sounds(&p.target);
        let told = self.told_of_voice(b, catalog).unwrap_or_default();
        let task = self.task_text().to_owned();
        let chosen = b.chosen.clone();
        self.usage_log.note(
            "rex_rune.project",
            [
                ("agent", serde_json::json!(agent)),
                ("model", picked.into()),
                ("effort", effort.clone().into()),
                ("letters", task.chars().count().into()),
                ("voice_notes", sounds.len().into()),
                ("another", another.into()),
                ("duration_ms", millis(b.opened)),
            ],
        );
        self.browser_mut().unwrap().selected = Some(p.target.clone());
        if let Some(previous) = self.browser_mut().unwrap().restored.take() {
            self.update_history(|h| h.replace(Some(&previous), None));
        }
        let draft = Draft {
            choice: Choice {
                target: p.target.clone(),
                endpoint: self.settings.hosts[index].endpoint.clone(),
            },
            chosen,
            task,
        };
        let options = Options {
            origin,
            agent,
            model,
            effort,
            told,
        };
        let (spoken, sounds): (Vec<_>, Vec<_>) = sounds.into_iter().unzip();
        let step = if sounds.is_empty() {
            let request = |reply| options.start(&draft, draft.task.clone(), reply);
            Step::Starting(self.ask(index, epoch, request))
        } else {
            let request = |reply| Request::VoiceNotes { sounds, reply };
            Step::Speaking(self.ask(index, epoch, request))
        };
        let pending = Pending {
            draft,
            options,
            spoken,
            host,
            epoch,
            started: SystemTime::now(),
            step,
        };
        if another {
            self.background_projects.push(pending);
            self.edit_input(1).replace_text("");
            self.browser_mut().unwrap().chosen = None;
            tx.focus(TASK, true);
        } else {
            self.project_launch = Some(Launch::Starting(Box::new(pending)));
            self.browser_mut().unwrap().sent = Some(Instant::now());
        }
        self.panel.as_mut().unwrap().error = None;
    }

    fn ask<T>(
        &mut self,
        index: usize,
        epoch: u64,
        request: impl FnOnce(flume::Sender<Reply<T>>) -> Request,
    ) -> flume::Receiver<Reply<T>> {
        let (reply, receive) = flume::bounded(1);
        let request = Box::new(request(reply));
        self.send(index, HostCommand::Project { epoch, request });
        receive
    }

    /// The tab of the new agent, or why there is none. The start follows its voice notes.
    fn advance(&mut self, pending: &mut Pending) -> Option<Reply<Opened>> {
        let paths = match &pending.step {
            Step::Starting(reply) => return result(reply),
            Step::Speaking(reply) => match result(reply)? {
                Ok(paths) => paths,
                Err(error) => return Some(Err(error)),
            },
        };
        let Some(index) = self.host_index(pending.host) else {
            return Some(Err("The server is gone. No agent started.".into()));
        };
        let (draft, options) = (&pending.draft, &pending.options);
        let task = voice::task(&draft.task, &paths, &options.told);
        let request = |reply| options.start(draft, task, reply);
        pending.step = Step::Starting(self.ask(index, pending.epoch, request));
        None
    }
}

impl Options {
    fn start(&self, draft: &Draft, task: String, reply: flume::Sender<Reply<Opened>>) -> Request {
        Request::Start {
            target: draft.choice.target.clone(),
            origin: self.origin.clone(),
            agent: self.agent,
            model: self.model.clone(),
            effort: self.effort.clone(),
            task,
            phone: false,
            reply,
        }
    }
}
