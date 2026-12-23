//! A catalog is good only for its connection epoch and one explicit launch.
use super::emit;
use anyhow::Result;
use rex_rune::connection::{
    HostCommand, HostConnection,
    projects::{Agent, Catalog, NO_PROJECT, Opened, Pick, Reply, Request, Target},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub id: String,
    project: String,
    agent: Agent,
    effort: Option<String>,
    task: String,
}

/// The app offers the efforts for Codex alone, on its default model.
fn codex_effort(catalog: &Catalog) -> bool {
    catalog.effort(Agent::Codex, &Pick::default()).is_some()
}

impl Launch {
    fn target(&self, catalog: &Catalog) -> Option<Target> {
        let target = if self.project == NO_PROJECT {
            Target::NoProject
        } else {
            Target::Project(self.project.clone())
        };
        let effort_offered = self.agent == Agent::Codex && codex_effort(catalog);
        (catalog.offers(&target)
            && catalog.agents.contains(&self.agent)
            && self.effort.is_some() == effort_offered
            && !self.task.trim().is_empty())
        .then_some(target)
    }
}

pub enum Projects {
    Empty,
    Loading(flume::Receiver<Reply<Catalog>>),
    Ready(Catalog),
    Starting(String, flume::Receiver<Reply<Opened>>),
}

fn reply<T>(channel: &flume::Receiver<Reply<T>>) -> Option<Option<T>> {
    match channel.try_recv() {
        Ok(result) => Some(result.ok()),
        Err(flume::TryRecvError::Empty) => None,
        Err(flume::TryRecvError::Disconnected) => Some(None),
    }
}

impl Projects {
    pub fn list(&mut self, host: &HostConnection, epoch: u64) -> Result<()> {
        match self {
            Self::Loading(_) => return Ok(()),
            Self::Starting(..) => return emit(json!({"catalog":epoch})),
            _ => {}
        }
        let (send, receive) = flume::bounded(1);
        host.commands.try_send(HostCommand::Project {
            epoch,
            request: Box::new(Request::List(send)),
        })?;
        *self = Self::Loading(receive);
        Ok(())
    }

    pub fn start(&mut self, host: &HostConnection, epoch: u64, launch: Launch) -> Result<()> {
        let target = match self {
            Self::Ready(catalog) => launch.target(catalog),
            _ => None,
        };
        let Some(target) = target else {
            return emit(json!({"start":launch.id,"result":"rejected"}));
        };
        let (send, receive) = flume::bounded(1);
        host.commands.try_send(HostCommand::Project {
            epoch,
            request: Box::new(Request::Start {
                origin: None,
                target,
                agent: launch.agent,
                model: None,
                effort: launch.effort,
                task: launch.task,
                reply: send,
            }),
        })?;
        *self = Self::Starting(launch.id, receive);
        Ok(())
    }

    // Project actions wake the host after delivering the result. Leave the
    // terminal and its input live while the server prepares a worktree.
    pub fn poll(&mut self, epoch: u64) -> Result<()> {
        match self {
            Self::Loading(rx) => {
                let Some(result) = reply(rx) else {
                    return Ok(());
                };
                if let Some(catalog) = result {
                    emit(json!({"catalog":epoch,"data":{
                        "projects":catalog.projects, "agents":catalog.agents,
                        "withoutProject":catalog.without_project, "codexEffort":codex_effort(&catalog)
                    }}))?;
                    *self = Self::Ready(catalog);
                } else {
                    emit(json!({"catalog":epoch}))?;
                    *self = Self::Empty;
                }
            }
            Self::Starting(id, rx) => {
                let Some(result) = reply(rx) else {
                    return Ok(());
                };
                match result {
                    Some(open) if !open.session_id.is_empty() && !open.window_id.is_empty() => {
                        emit(json!({"start":id,"result":"opened",
                            "session":open.session_id,"window":open.window_id,
                            "warning":open.warning.is_some()}))?;
                    }
                    // An action can fail after creating a window. Never echo
                    // arbitrary diagnostics or infer that retrying is safe.
                    _ => emit(json!({"start":id,"result":"unknown"}))?,
                }
                *self = Self::Empty;
            }
            _ => {}
        }
        Ok(())
    }
}
