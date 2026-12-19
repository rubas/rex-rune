//! A host that offers the project_agent action can name its projects and start an
//! agent without a shell or even an existing session. Neither request is replayed.
use super::Shared;
use crate::transport;
use rexrs::api::client::Action;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::timeout;

pub const ACTION: &str = "project_agent";
/// Repository session names always contain an owner and a slash.
pub const NO_PROJECT: &str = "No project";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Claude,
    Agy,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    #[default]
    High,
    XHigh,
    Max,
    Ultra,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Catalog {
    #[serde(deserialize_with = "list")]
    pub projects: Vec<String>,
    #[serde(deserialize_with = "list")]
    pub agents: Vec<Agent>,
    #[serde(default)]
    pub without_project: bool,
    #[serde(default)]
    pub codex_effort: bool,
}

/// A general agent is a separate server operation. A failed checkout lookup
/// must never turn into a launch in the server's default directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Project(String),
    NoProject,
}

impl Target {
    pub fn session(&self) -> &str {
        match self {
            Self::Project(path) => path,
            Self::NoProject => NO_PROJECT,
        }
    }
}

impl Catalog {
    pub fn offers(&self, target: &Target) -> bool {
        match target {
            Target::Project(path) => self.projects.contains(path),
            Target::NoProject => self.without_project,
        }
    }
}

// An empty Lua table has no keys to tell an array from a map.
fn list<'de, D: serde::Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    let value = Value::deserialize(d)?;
    if value.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(Vec::new());
    }
    serde_json::from_value(value).map_err(serde::de::Error::custom)
}

#[derive(Debug, Deserialize)]
pub struct Opened {
    pub session_id: String,
    pub window_id: String,
    pub warning: Option<String>,
}

pub type Reply<T> = Result<T, String>;

pub enum Request {
    List(flume::Sender<Reply<Catalog>>),
    Start {
        target: Target,
        agent: Agent,
        effort: Option<Effort>,
        task: String,
        reply: flume::Sender<Reply<Opened>>,
    },
}

// Rex orders actions on a socket. Use a short-lived discovery client on
// the existing endpoint so scanning the server cannot stall typing or Start.
pub(super) async fn read_catalog(
    endpoint: String,
    shared: Shared,
    reply: flume::Sender<Reply<Catalog>>,
) {
    let request = Request::List(reply);
    let open = async {
        let socket = transport::socket(&endpoint, "/api/control", "rex.control.v1").await?;
        transport::discovery_from_socket(socket, "Rex Rune (projects)").await
    };
    let mut client = match open.await {
        Ok(client) => client,
        Err(error) => return request.finish(&shared, Err(format!("{error:#}"))),
    };
    match timeout(super::actions::TIMEOUT, client.call(request.action())).await {
        Ok(Ok(response)) => request.finish(&shared, Ok(response.result.unwrap_or_default())),
        Ok(Err(error)) => request.failed(&shared, error),
        Err(_) => request.finish(&shared, Err("Loading projects timed out.".into())),
    }
    let _ = timeout(Duration::from_secs(1), client.close()).await;
}

impl Request {
    fn args(&self) -> Value {
        match self {
            Self::List(_) => json!({"op":"list"}),
            Self::Start {
                target,
                agent,
                effort,
                task,
                ..
            } => {
                let mut args = match target {
                    Target::Project(path) => json!({"op":"start", "project":path, "agent":agent}),
                    Target::NoProject => json!({"op":"start_without_project", "agent":agent}),
                };
                if let (Agent::Codex, Some(level)) = (agent, effort) {
                    args["effort"] = json!(level);
                }
                if !task.is_empty() {
                    args["task"] = json!(task);
                }
                args
            }
        }
    }

    pub(super) fn action(&self) -> Action {
        Action::new(ACTION).origin("palette").args(self.args())
    }

    pub(super) fn failed(self, shared: &Shared, error: rexrs::Error) {
        let message = match error {
            rexrs::Error::RequestTooLarge { .. } => {
                "This task is too long for the server. Shorten it and try again.".into()
            }
            rexrs::Error::Api(api) => api.message().trim_start_matches("fatal: ").to_string(),
            _ => error.to_string(),
        };
        self.finish(shared, Err(message));
    }

    pub(super) fn finish(self, shared: &Shared, result: Reply<Value>) {
        fn answer<T: DeserializeOwned>(tx: flume::Sender<Reply<T>>, result: Reply<Value>) {
            let _ = tx.send(result.and_then(|value| {
                serde_json::from_value(value)
                    .map_err(|_| "The project action returned an unexpected reply.".into())
            }));
        }
        match self {
            Self::List(reply) => answer(reply, result),
            Self::Start { reply, .. } => answer(reply, result),
        }
        shared.wake.notify();
    }
}
