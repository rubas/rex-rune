//! A host that offers the project_agent action can name its projects and start an
//! agent without a shell or even an existing session. Neither request is replayed.
use super::Shared;
use rexrs::api::client::Action;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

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

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Catalog {
    #[serde(deserialize_with = "list")]
    pub projects: Vec<String>,
    #[serde(deserialize_with = "list")]
    pub agents: Vec<Agent>,
    #[serde(default)]
    pub without_project: bool,
}

/// A general agent is a separate server operation. A failed checkout lookup
/// must never turn into a launch in the server's default directory.
#[derive(Clone, Debug, PartialEq, Eq)]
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
        task: String,
        reply: flume::Sender<Reply<Opened>>,
    },
}

// Rex orders actions on a socket. Use a short-lived discovery client on
// the existing endpoint so scanning the server cannot stall typing or Start.
pub(super) async fn read_catalog(
    endpoint: &str,
    shared: &Shared,
    reply: flume::Sender<Reply<Catalog>>,
) {
    let request = Request::List(reply);
    let read = async {
        let socket = crate::transport::socket(endpoint, "/api/control", "rex.control.v1").await?;
        let mut client =
            crate::transport::discovery_from_socket(socket, "Rex Rune (projects)").await?;
        let response = client.call(request.action()).await?;
        Ok::<_, anyhow::Error>(response.result.unwrap_or_default())
    };
    let result = match tokio::time::timeout(super::actions::TIMEOUT, read).await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => Err("Loading projects timed out.".into()),
    };
    request.finish(shared, result);
}

impl Request {
    fn args(&self) -> Value {
        match self {
            Self::List(_) => json!({"op":"list"}),
            Self::Start {
                target,
                agent,
                task,
                ..
            } => {
                let mut args = match target {
                    Target::Project(path) => json!({"op":"start", "project":path, "agent":agent}),
                    Target::NoProject => json!({"op":"start_without_project", "agent":agent}),
                };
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
