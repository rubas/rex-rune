//! A host that offers the project_agent action can name its projects and start an
//! agent without a shell or even an existing session. Neither request is replayed.
use super::{Client, Shared, actions::TIMEOUT};
use rexrs::api::{
    Method,
    client::{Action, ActionResponse},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

pub const ACTION: &str = "project_agent";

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
        project: String,
        agent: Agent,
        task: String,
        reply: flume::Sender<Reply<Opened>>,
    },
}

impl Request {
    fn args(&self) -> Value {
        match self {
            Self::List(_) => json!({"op":"list"}),
            Self::Start {
                project,
                agent,
                task,
                ..
            } => {
                let mut args = json!({"op":"start", "project":project, "agent":agent});
                if !task.is_empty() {
                    args["task"] = json!(task);
                }
                args
            }
        }
    }

    pub(super) fn finish(self, result: Reply<Value>) {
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
    }
}

/// These actions target no tab or pane. A fetch for a new worktree can take
/// seconds, during which the connection must keep carrying terminal input.
pub(super) async fn send(
    control: &mut Client,
    shared: &Shared,
    epoch: u64,
    request: Request,
) -> rexrs::Result<()> {
    if shared.model.lock().expect("host model").connection_epoch != epoch {
        request.finish(Err("The connection changed. Reopen the project.".into()));
        shared.wake.notify();
        return Ok(());
    }
    let action = Action::new(ACTION).origin("palette").args(request.args());
    let wait = control.transport().detach(Action::NAME, action).await?;
    let wake = shared.wake.clone();
    tokio::spawn(async move {
        let result = match tokio::time::timeout(TIMEOUT, wait).await {
            Ok(Ok(text)) => crate::transport::detached_result::<ActionResponse>(&text)
                .map(|reply| reply.result.unwrap_or(Value::Null))
                .map_err(|e| match e.api() {
                    Some(error) => error.message().trim_start_matches("fatal: ").to_string(),
                    None => e.to_string(),
                }),
            _ => Err("No reply from the server. Check open agents before trying again.".into()),
        };
        request.finish(result);
        wake.notify();
    });
    Ok(())
}
