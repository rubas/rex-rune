//! A host that offers the project_agent action can name its projects and start an
//! agent without a shell or even an existing session. Neither request is replayed.
use super::{Client, Shared};
use base64::Engine as _;
use rexrs::api::client::Action;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::time::timeout;

pub const ACTION: &str = "project_agent";
/// Repository session names always contain an owner and a slash.
pub const NO_PROJECT: &str = "No project";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Claude,
    Agy,
}

impl Agent {
    /// In the order of preference. A new task starts on the first one that its server has.
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Agy];

    pub fn program(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Agy => "agy",
        }
    }
}

/// A level of effort as the server names it. The catalog lists them from low to high.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Effort {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    #[serde(default, deserialize_with = "list")]
    pub efforts: Vec<String>,
}

/// What an agent accepts, and what it uses when nobody chose.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Choices {
    pub model: String,
    pub effort: String,
    #[serde(deserialize_with = "list")]
    pub models: Vec<Model>,
}

impl Choices {
    /// A server that takes only an effort offers one model without a name.
    pub fn names_models(&self) -> bool {
        self.models.iter().any(|m| !m.name.is_empty())
    }
}

/// What a task runs with. `None` follows the server's default.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pick {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(from = "Listed")]
pub struct Catalog {
    pub projects: Vec<String>,
    pub agents: Vec<Agent>,
    pub without_project: bool,
    /// The server can fetch a project while its task is being written.
    pub prepare: bool,
    /// Where the checkouts of its projects came from, for a server that has none.
    pub origins: BTreeMap<String, String>,
    /// A start with an address clones a project that the server lacks.
    pub clone: bool,
    /// The server keeps voice notes for the agent of a later start.
    pub voice_notes: bool,
    /// The server can mark a task that comes from his iPhone.
    pub phone: bool,
    pub efforts: Vec<Effort>,
    pub choices: BTreeMap<Agent, Choices>,
}

#[derive(Deserialize)]
struct Listed {
    #[serde(deserialize_with = "list")]
    projects: Vec<String>,
    #[serde(deserialize_with = "list")]
    agents: Vec<Agent>,
    #[serde(default)]
    without_project: bool,
    #[serde(default)]
    codex_effort: bool,
    #[serde(default)]
    prepare: bool,
    #[serde(default)]
    origins: BTreeMap<String, String>,
    #[serde(default)]
    clone: bool,
    #[serde(default)]
    voice_notes: bool,
    #[serde(default)]
    phone: bool,
    #[serde(default, deserialize_with = "list")]
    efforts: Vec<Effort>,
    #[serde(default)]
    choices: BTreeMap<Agent, Choices>,
}

impl From<Listed> for Catalog {
    fn from(l: Listed) -> Self {
        let mut catalog = Self {
            projects: l.projects,
            agents: l.agents,
            without_project: l.without_project,
            prepare: l.prepare,
            origins: l.origins,
            clone: l.clone,
            voice_notes: l.voice_notes,
            phone: l.phone,
            efforts: l.efforts,
            choices: l.choices,
        };
        // A server from before the choices takes these efforts for Codex.
        if l.codex_effort && !catalog.choices.contains_key(&Agent::Codex) {
            if catalog.efforts.is_empty() {
                catalog.efforts = [
                    ("low", "Low"),
                    ("medium", "Medium"),
                    ("high", "High"),
                    ("xhigh", "Extra high"),
                    ("max", "Max"),
                    ("ultra", "Ultra"),
                ]
                .map(|(id, name)| Effort {
                    id: id.into(),
                    name: name.into(),
                })
                .into();
            }
            let model = Model {
                id: String::new(),
                name: String::new(),
                efforts: catalog.efforts.iter().map(|e| e.id.clone()).collect(),
            };
            catalog.choices.insert(
                Agent::Codex,
                Choices {
                    model: String::new(),
                    effort: "high".into(),
                    models: vec![model],
                },
            );
        }
        catalog
    }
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

    /// The agent's choices, unless it isn't installed.
    pub fn choices(&self, agent: Agent) -> Option<&Choices> {
        self.choices
            .get(&agent)
            .filter(|c| self.agents.contains(&agent) && !c.models.is_empty())
    }

    /// The picked model, or the default where this server doesn't offer it.
    pub fn model(&self, agent: Agent, pick: &Pick) -> Option<&Model> {
        let choices = self.choices(agent)?;
        let named = |id: &str| choices.models.iter().find(|m| m.id == id);
        pick.model
            .as_deref()
            .and_then(named)
            .or_else(|| named(&choices.model))
            .or(choices.models.first())
    }

    /// The efforts of the picked model, from low to high.
    pub fn efforts(&self, agent: Agent, pick: &Pick) -> impl Iterator<Item = &Effort> {
        let model = self.model(agent, pick);
        self.efforts
            .iter()
            .filter(move |e| model.is_some_and(|m| m.efforts.contains(&e.id)))
    }

    /// The picked effort. A model without that level gets its next lower one, so the pick
    /// returns with a model that has it.
    pub fn effort(&self, agent: Agent, pick: &Pick) -> Option<&Effort> {
        let level = |id: &String| self.efforts.iter().position(|e| &e.id == id);
        let wanted = pick
            .effort
            .as_ref()
            .and_then(level)
            .or_else(|| level(&self.choices(agent)?.effort))?;
        self.efforts(agent, pick)
            .take_while(|e| level(&e.id) <= Some(wanted))
            .last()
            .or_else(|| self.efforts(agent, pick).next())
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
    /// Fetch the project ahead of a launch. The launch fetches itself when this fails.
    Prepare(String),
    /// Recordings for the agent of a later start, whose task names their files.
    VoiceNotes {
        sounds: Vec<Arc<[u8]>>,
        reply: flume::Sender<Reply<Vec<String>>>,
    },
    Start {
        target: Target,
        /// Where a server without the project clones it from.
        origin: Option<String>,
        agent: Agent,
        /// Only what differs from the server's default.
        model: Option<String>,
        effort: Option<String>,
        task: String,
        /// Whether it comes from his iPhone. Only for a server that can mark it.
        phone: bool,
        reply: flume::Sender<Reply<Opened>>,
    },
}

// Rex orders actions on a socket. Use a short-lived discovery client on
// the existing endpoint so a scan or a fetch cannot stall typing or Start.
pub(super) async fn aside(endpoint: String, shared: Shared, request: Request) {
    let mut client = match super::discovery(&shared, &endpoint, "Rex Rune (projects)").await {
        Ok(client) => client,
        Err(error) => return request.finish(&shared, Err(format!("{error:#}"))),
    };
    let result = match &request {
        Request::VoiceNotes { sounds, .. } => upload(&mut client, sounds).await,
        _ => call(&mut client, request.args(), "Loading projects timed out.").await,
    };
    request.finish(&shared, result);
    let _ = timeout(Duration::from_secs(1), client.close()).await;
}

async fn call(client: &mut Client, args: Value, late: &str) -> Reply<Value> {
    match timeout(super::actions::TIMEOUT, client.call(action(args))).await {
        Ok(Ok(response)) => Ok(response.result.unwrap_or_default()),
        Ok(Err(error)) => Err(message(error)),
        Err(_) => Err(late.into()),
    }
}

/// Sends each recording in parts under an ID of its own, and gives the paths of their files.
async fn upload(client: &mut Client, sounds: &[Arc<[u8]>]) -> Reply<Value> {
    // Base64 adds a third.
    let part = client.welcome().limits.max_message_bytes / 2;
    let mut paths = Vec::new();
    for sound in sounds {
        let note = crate::upload::new_uuid().map_err(|e| e.to_string())?;
        let mut path = Value::Null;
        for part in sound.chunks(part) {
            let data = base64::engine::general_purpose::STANDARD.encode(part);
            let args = json!({"op":"voice_note", "note":note, "data":data});
            path = call(client, args, "Sending your voice note timed out.").await?["path"].take();
        }
        paths.push(path);
    }
    Ok(paths.into())
}

fn action(args: Value) -> Action {
    Action::new(ACTION).origin("palette").args(args)
}

fn message(error: rexrs::Error) -> String {
    match error {
        rexrs::Error::RequestTooLarge { .. } => {
            "This task is too long for the server. Shorten it and try again.".into()
        }
        rexrs::Error::Api(api) => api.message().trim_start_matches("fatal: ").to_string(),
        _ => error.to_string(),
    }
}

impl Request {
    /// A read uses its own socket. A launch waits for ordered input.
    pub(super) fn aside(&self) -> bool {
        !matches!(self, Self::Start { .. })
    }

    fn args(&self) -> Value {
        match self {
            Self::List(_) => json!({"op":"list"}),
            Self::Prepare(path) => json!({"op":"prepare", "project":path}),
            Self::VoiceNotes { .. } => unreachable!("sent in parts"),
            Self::Start {
                target,
                origin,
                agent,
                model,
                effort,
                task,
                phone,
                ..
            } => {
                let mut args = match target {
                    Target::Project(path) => json!({"op":"start", "project":path, "agent":agent}),
                    Target::NoProject => json!({"op":"start_without_project", "agent":agent}),
                };
                if let Some(origin) = origin {
                    args["origin"] = json!(origin);
                }
                if let Some(model) = model {
                    args["model"] = json!(model);
                }
                if let Some(effort) = effort {
                    args["effort"] = json!(effort);
                }
                if !task.is_empty() {
                    args["task"] = json!(task);
                }
                if *phone {
                    args["phone"] = json!(true);
                }
                args
            }
        }
    }

    pub(super) fn action(&self) -> Action {
        action(self.args())
    }

    pub(super) fn failed(self, shared: &Shared, error: rexrs::Error) {
        self.finish(shared, Err(message(error)));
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
            Self::Prepare(path) => {
                if let Err(error) = result {
                    log::debug!("{path} was not fetched ahead: {error}");
                }
                return;
            }
            Self::VoiceNotes { reply, .. } => answer(reply, result),
            Self::Start { reply, .. } => answer(reply, result),
        }
        shared.wake.notify();
    }
}
