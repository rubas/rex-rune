//! Which server a new task runs on, and with which agent, model and effort. The lists come from
//! the catalogs of the servers, so nothing here knows a model by name.
use super::*;
use rex_rune::connection::projects::{Agent, Catalog, Choices, Effort, Model, Pick};
use rune::{Key, KeyEvent};

/// In the order of the menu. The first one that a server has is the preset.
const AGENTS: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Agy];

/// What differs from the preset. It counts for one task.
#[derive(Clone, Default)]
pub(super) struct Choice {
    /// None leaves it to the command.
    pub server: Option<HostId>,
    pub agent: Option<Agent>,
    pub pick: Pick,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    Server,
    Agent,
}

/// What a task runs with, as a server offers it.
pub(super) struct Offer<'a> {
    pub catalog: &'a Catalog,
    pub agent: Agent,
    /// What he chose for this agent.
    pick: Pick,
    pub models: &'a [Model],
    pub model: &'a Model,
    pub effort: Option<&'a Effort>,
}

impl PartialEq for Offer<'_> {
    fn eq(&self, other: &Self) -> bool {
        (self.agent, self.model, self.effort) == (other.agent, other.model, other.effort)
    }
}

fn named(catalog: &Catalog, agent: Agent) -> Option<&Choices> {
    catalog.choices(agent).filter(|c| c.names_models())
}

/// The agents of a server that names their models.
pub(super) fn agents(catalog: &Catalog) -> impl Iterator<Item = Agent> {
    AGENTS
        .into_iter()
        .filter(|agent| named(catalog, *agent).is_some())
}

fn offer<'a>(catalog: &'a Catalog, choice: &Choice) -> Option<Offer<'a>> {
    let chosen = choice
        .agent
        .filter(|agent| named(catalog, *agent).is_some());
    let agent = chosen.or_else(|| agents(catalog).next())?;
    let pick = if chosen == choice.agent {
        choice.pick.clone()
    } else {
        Pick::default()
    };
    Some(Offer {
        catalog,
        agent,
        models: &named(catalog, agent)?.models,
        model: catalog.model(agent, &pick)?,
        effort: catalog.effort(agent, &pick),
        pick,
    })
}

impl Offer<'_> {
    fn row(&self) -> usize {
        let row = self.models.iter().position(|m| m == self.model);
        row.unwrap_or(0)
    }

    /// The efforts of the highlighted model, and the one that it would run with.
    pub fn efforts(&self, row: usize) -> (Vec<&Effort>, Option<&Effort>) {
        let pick = Pick {
            model: self.models.get(row).map(|m| m.id.clone()),
            effort: self.pick.effort.clone(),
        };
        let efforts = self.catalog.efforts(self.agent, &pick).collect();
        (efforts, self.catalog.effort(self.agent, &pick))
    }
}

impl Workspace {
    /// The connected servers that offer projects.
    pub(super) fn task_servers(&self) -> impl Iterator<Item = usize> {
        (0..self.hosts.len()).filter(|i| self.hosts[*i].catalog().is_some())
    }

    /// The server that he chose, unless it is gone.
    pub(super) fn task_server(&self, choice: &Choice) -> Option<usize> {
        self.host_index(choice.server?)
    }

    /// Without a server, the list comes from the one that names the models of the most agents.
    pub(super) fn task_offer(&self, choice: &Choice) -> Option<Offer<'_>> {
        let catalog = match self.task_server(choice) {
            Some(i) => self.hosts[i].catalog()?,
            None => {
                let catalogs = self.hosts.iter().filter_map(|h| h.catalog());
                catalogs.rev().max_by_key(|c| agents(c).count())?
            }
        };
        offer(catalog, choice)
    }

    pub(super) fn task_of(&self, draft: &Draft) -> drops::Task {
        let chosen = self.task_offer(&draft.choice);
        let preset = chosen
            .as_ref()
            .and_then(|o| offer(o.catalog, &Choice::default()));
        let server = self.task_server(&draft.choice);
        drops::Task {
            text: draft.text.clone(),
            agent: chosen.as_ref().map(|o| o.agent),
            model: chosen.as_ref().map(|o| o.model.id.clone()),
            effort: chosen.as_ref().and_then(|o| Some(o.effort?.id.clone())),
            changed: chosen != preset,
            server: server.map(|i| self.settings.hosts[i].label.clone()),
        }
    }

    pub(super) fn open_task_menu(&mut self, menu: Option<Menu>, tx: &mut Tx) {
        let Some(c) = &self.voice_task.composer else {
            return;
        };
        let row = match menu {
            Some(Menu::Server) => {
                let server = self.task_server(&c.choice);
                let at = self.task_servers().position(|i| Some(i) == server);
                at.map_or(0, |at| at + 1)
            }
            Some(Menu::Agent) => self.task_offer(&c.choice).map_or(0, |o| o.row()),
            None => 0,
        };
        let c = self.voice_task.composer.as_mut().unwrap();
        (c.menu, c.row) = (menu, row);
        tx.scroll_into_view(view::row_key(row));
    }

    /// Esc is the way out of a menu that keeps what was chosen before.
    pub(super) fn take_task_row(&mut self) {
        let Some(c) = &self.voice_task.composer else {
            return;
        };
        match c.menu {
            Some(Menu::Server) => {
                let server = c
                    .row
                    .checked_sub(1)
                    .and_then(|n| self.task_servers().nth(n));
                let server = server.map(|i| self.hosts[i].id);
                self.voice_task.composer.as_mut().unwrap().choice.server = server;
            }
            Some(Menu::Agent) => {
                let Some(offer) = self.task_offer(&c.choice) else {
                    return;
                };
                if c.row == offer.row() {
                    return;
                }
                let pick = Pick {
                    model: offer.models.get(c.row).map(|m| m.id.clone()),
                    effort: offer.pick.effort,
                };
                let agent = offer.agent;
                let choice = &mut self.voice_task.composer.as_mut().unwrap().choice;
                (choice.agent, choice.pick) = (Some(agent), pick);
            }
            None => {}
        }
    }

    pub(super) fn click_task_row(&mut self, row: usize, tx: &mut Tx) {
        if let Some(c) = &mut self.voice_task.composer {
            c.row = row;
            self.take_task_row();
            self.open_task_menu(None, tx);
        }
    }

    pub(super) fn choose_task_agent(&mut self, agent: Agent, tx: &mut Tx) {
        if let Some(c) = &mut self.voice_task.composer {
            (c.choice.agent, c.choice.pick) = (Some(agent), Pick::default());
            self.open_task_menu(Some(Menu::Agent), tx);
        }
    }

    pub(super) fn choose_task_effort(&mut self, id: String) {
        let Some(c) = &self.voice_task.composer else {
            return;
        };
        let Some(offer) = self.task_offer(&c.choice) else {
            return;
        };
        let pick = Pick {
            model: offer.pick.model,
            effort: Some(id),
        };
        let agent = offer.agent;
        let choice = &mut self.voice_task.composer.as_mut().unwrap().choice;
        (choice.agent, choice.pick) = (Some(agent), pick);
    }

    fn step_task_row(&mut self, back: bool, tx: &mut Tx) {
        let Some(c) = &self.voice_task.composer else {
            return;
        };
        let (row, offer) = (c.row, self.task_offer(&c.choice));
        let rows = match (c.menu, &offer) {
            (Some(Menu::Agent), Some(offer)) => offer.models.len(),
            (Some(Menu::Agent), None) => return,
            _ => 1 + self.task_servers().count(),
        };
        let past = if back { row == 0 } else { row + 1 >= rows };
        let mut next = match (back, past) {
            (true, false) => row - 1,
            (false, false) => row + 1,
            (true, true) => rows - 1,
            (false, true) => 0,
        };
        if past && c.menu == Some(Menu::Agent) {
            let offer = offer.unwrap();
            let agents: Vec<_> = agents(offer.catalog).collect();
            let at = agents.iter().position(|a| *a == offer.agent).unwrap_or(0);
            let step = if back { agents.len() - 1 } else { 1 };
            let agent = agents[(at + step) % agents.len()];
            let models = named(offer.catalog, agent).map_or(0, |c| c.models.len());
            next = if back { models - 1 } else { 0 };
            self.choose_task_agent(agent, tx);
        }
        self.voice_task.composer.as_mut().unwrap().row = next;
        tx.scroll_into_view(view::row_key(next));
        tx.instant();
    }

    fn step_task_effort(&mut self, back: bool) {
        let Some(c) = &self.voice_task.composer else {
            return;
        };
        let Some(offer) = self.task_offer(&c.choice) else {
            return;
        };
        let (efforts, current) = offer.efforts(c.row);
        let at = efforts.iter().position(|e| Some(*e) == current);
        let next = at.and_then(|at| {
            if back {
                at.checked_sub(1)
            } else {
                Some(at + 1)
            }
        });
        if let Some(effort) = next.and_then(|next| efforts.get(next)) {
            let id = effort.id.clone();
            self.choose_task_effort(id);
        }
    }

    /// The keys of the menus. False for one that the text takes.
    pub(super) fn task_menu_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(c) = &self.voice_task.composer else {
            return false;
        };
        let bare = ev.mods == rune::Mods::default();
        match (&ev.key, c.menu) {
            (Key::Tab, menu) if !(ev.mods.ctrl || ev.mods.alt || ev.mods.cmd || ev.mods.logo) => {
                let agent = self.task_offer(&c.choice).map(|_| Menu::Agent);
                let server = self.task_servers().next().map(|_| Menu::Server);
                let stops: Vec<_> = [None, server, agent]
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, stop)| (i == 0 || stop.is_some()).then_some(stop))
                    .collect();
                let at = stops.iter().position(|stop| *stop == menu).unwrap_or(0);
                let step = if ev.mods.shift { stops.len() - 1 } else { 1 };
                self.take_task_row();
                self.open_task_menu(stops[(at + step) % stops.len()], tx);
            }
            (Key::Up | Key::Down, Some(_)) if bare => self.step_task_row(ev.key == Key::Up, tx),
            (Key::Left | Key::Right, Some(Menu::Agent)) if bare => {
                self.step_task_effort(ev.key == Key::Left)
            }
            (Key::Enter, Some(_)) if !ev.mods.shift => {
                if !tx.key_repeat() {
                    self.take_task_row();
                    self.open_task_menu(None, tx);
                }
            }
            (Key::Escape, Some(_)) => self.open_task_menu(None, tx),
            _ => return false,
        }
        true
    }
}
