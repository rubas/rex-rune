//! A question an agent waits on at its prompt, the answer typed into its pane, and the
//! pictures its choices name.
//!
//! The question is a status record of the pane (OSC 7501): blocked on a question, under an id
//! of its own. Beneath it, idle records carry what a card can show: `<id>/why` one line on why
//! it asks, and `<id>/1` to `<id>/4` the choices, each with its label as the title and, when
//! the choice has a picture, its absolute path on that host as the message. The root record is
//! never such a question: a program reports its own dialogs there, and typed text could land in
//! one. Every text is a program's, so it is shown and sent as plain text.
//!
//! Text that a shell prints can hold such records too, and a shell would run the answer. So only
//! the agent in front of the pane asks, with records that Rex took from its process.
use super::{
    Client, Command, HostModel, Shared,
    activity::{BlockedKind, ProgramState, StatusRecord, is_fact},
    agents::agent_in,
    input, request,
};
use crate::download::{
    Config, Destination, Limits, MIN_API_REVISION, Records, name, new_ref,
    stream::{self, Job, Outcome, Stop},
};
use crate::links::is_page;
use crate::transport;
use anyhow::{Context, Result, ensure};
use rexrs::api::{
    BlockMethod, session,
    terminal::{DownloadBegin, ListDir},
};
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

/// The API revision with `terminal.input`, which types a paste and its Enter in one write.
const INPUT_MIN_API_REVISION: u32 = 35;
const INPUT: &str = "com.superlogical.terminal.input";
const INPUT_MODE: &str = "com.superlogical.terminal.input_mode";

pub const MAX_CHOICES: usize = 4;
/// The most of a program's text a card takes, in characters.
const MAX_TEXT: usize = 700;
const MAX_LABEL: usize = 200;
/// The longest picture path asked for.
const MAX_PATH: usize = 1024;
/// The largest picture file read from a host.
pub const MAX_PICTURE: u64 = 8 << 20;
/// How long a picture may take, connection included. A card never waits for it.
const PICTURE_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Choice {
    pub label: String,
    /// An absolute path on the pane's host.
    pub picture: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Question {
    /// The record that asks.
    pub record: String,
    /// When the server took the report: the same words asked again are a new question.
    pub stamp: Option<String>,
    pub text: String,
    pub why: Option<String>,
    pub choices: Vec<Choice>,
    /// The web page it names, an absolute path on the pane's host.
    pub page: Option<String>,
}

/// One line of a program's text: no control characters, no direction overrides or invisible
/// fillers, runs of white space as one space, and at most `limit` characters.
fn plain(text: &str, limit: usize) -> Option<String> {
    let words = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .map(|word| word.chars().filter(|c| !name::dropped(*c)).collect())
        .filter(|word: &String| !word.is_empty());
    let mut line = words.collect::<Vec<_>>().join(" ");
    if line.chars().count() > limit {
        line = line.chars().take(limit - 1).chain(['…']).collect();
    }
    (!line.is_empty()).then_some(line)
}

/// A path the program names, as it is or not at all: a changed path is another file.
fn picture(path: &str) -> Option<String> {
    (path.starts_with('/') && path.len() <= MAX_PATH && !path.chars().any(char::is_control))
        .then(|| path.to_owned())
}

/// The question that the agent in front of a pane asks, when an answer typed at its prompt settles
/// it. With a second blocked record the pane waits on something else too, such as a permission
/// dialog that would take the text, so its terminal has to be seen.
pub fn question(model: &HostModel, block: &str) -> Option<Question> {
    agent_in(model, block)?;
    let agent = model.foreground.get(block)?.first()?;
    let records = model.activity.get(block)?;
    let its = |r: &StatusRecord| r.owner.as_ref() == Some(agent);
    let mut blocked = records
        .iter()
        .filter(|(id, r)| !is_fact(id) && r.state == ProgramState::Blocked);
    let (id, asks) = blocked.next()?;
    if blocked.next().is_some()
        || id.is_empty()
        || asks.kind != Some(BlockedKind::Question)
        || !its(asks)
    {
        return None;
    }
    let beneath = |name: &str| {
        records
            .get(&format!("{id}/{name}"))
            .filter(|r| r.state == ProgramState::Idle && its(r))
    };
    let choices = (1..=MAX_CHOICES)
        .map_while(|n| {
            let choice = beneath(&n.to_string())?;
            Some(Choice {
                label: plain(choice.title.as_deref()?, MAX_LABEL)?,
                picture: choice.msg.as_deref().and_then(picture),
            })
        })
        .collect();
    Some(Question {
        record: id.clone(),
        stamp: asks.stamp.clone(),
        text: plain(asks.msg.as_deref().or(asks.title.as_deref())?, MAX_TEXT)?,
        why: beneath("why").and_then(|r| plain(r.msg.as_deref()?, MAX_TEXT)),
        choices,
        page: beneath("page")
            .and_then(|r| r.msg.clone())
            .filter(|path| is_page(path)),
    })
}

/// Whether a pane still names this page, or this picture of a choice, also while something else
/// hides its question.
pub fn names_file(records: &BTreeMap<String, StatusRecord>, path: &str) -> bool {
    let holds = |id: &str| {
        id.rsplit_once('/')
            .is_some_and(|(_, name)| name == "page" || name.parse::<usize>().is_ok())
    };
    records
        .iter()
        .any(|(id, r)| holds(id) && r.msg.as_deref() == Some(path))
}

/// How sending an answer ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    /// The server typed it into the pane.
    Yes,
    /// Nothing was typed, so it may be sent again.
    No(Refused),
    /// The connection failed while it was under way: it may have arrived, so it is never sent
    /// again on its own.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No agent in the pane asks this question anymore.
    Closed,
    Disconnected,
    /// The server takes no message of this size.
    TooLong,
    /// The server's own words.
    Server(String),
}

/// A request about a question. The receiver of a `reply` learns that the worker is gone by the
/// channel closing.
pub enum Request {
    /// Goes out in order with typing.
    Answer(Answer),
    /// Read on a connection of its own.
    Picture(Picture),
}

/// Type `text` and Enter into the pane that asked, once, while its agent still asks `question`.
pub struct Answer {
    pub session: String,
    pub block: String,
    pub question: Question,
    pub text: String,
    pub reply: flume::Sender<Sent>,
}

/// Read a choice's picture, at most [`MAX_PICTURE`] bytes. It is never listed among the
/// person's downloads, and nothing of it stays on this machine.
pub struct Picture {
    pub session: String,
    pub block: String,
    /// The folder that the file has to be in, with no symbolic link below it that leads out.
    pub folder: Option<String>,
    pub path: String,
    pub reply: flume::Sender<Result<Vec<u8>>>,
}

impl Request {
    /// The host is not connected: nothing was sent.
    pub(super) fn disconnected(self, shared: &Shared) {
        match self {
            Self::Answer(Answer { reply, .. }) => {
                let _ = reply.send(Sent::No(Refused::Disconnected));
            }
            Self::Picture(Picture { reply, .. }) => {
                let _ = reply.send(Err(anyhow::anyhow!("The host is not connected.")));
            }
        }
        shared.wake.notify();
    }
}

impl Answer {
    /// Sends the answer once. An `Err` means the control connection itself failed.
    pub(super) async fn send(self, control: &mut Client, shared: &Shared) -> Result<()> {
        // The worker owns this model: no report can come between the look and the write.
        let open = {
            let model = shared.model.lock().expect("host model");
            question(&model, &self.block).as_ref() == Some(&self.question)
        };
        let (sent, result) = if open {
            self.type_at_prompt(control).await
        } else {
            (Sent::No(Refused::Closed), Ok(()))
        };
        let _ = self.reply.send(sent);
        shared.wake.notify();
        result
    }

    /// An agent that only runs a task, such as `codex exec`, prints what its commands say as it
    /// came and reads no keys: the shell behind it would run the answer.
    async fn type_at_prompt(&self, control: &mut Client) -> (Sent, Result<()>) {
        let pane = json!({"session_id": self.session, "block_id": self.block, "args": {}});
        match request(control, INPUT_MODE, pane).await {
            Ok(mode) if mode["canonical"] == true => (Sent::No(Refused::Closed), Ok(())),
            // Windows and an old server can't tell.
            Err(error) if !matches!(error.downcast_ref(), Some(rexrs::Error::Api(_))) => {
                outcome(Err(error), false)
            }
            _ => self.type_in(control).await,
        }
    }

    async fn type_in(&self, control: &mut Client) -> (Sent, Result<()>) {
        let (session, block) = (self.session.as_str(), self.block.as_str());
        if control.welcome().api_revision >= INPUT_MIN_API_REVISION {
            let payload = json!({"session_id": session, "block_id": block,
                "args": {"parts": [{"paste": self.text}, {"key": "enter"}]}});
            return outcome(request(control, INPUT, payload).await, false);
        }
        // Without `terminal.input` it takes two writes. Once the text is in the pane, a second
        // answer would be typed behind it.
        let paste = input::wire_request(session, block, Command::Paste(self.text.clone()));
        let enter = json!({"action": "press", "key": "enter", "text": "", "mods": "",
            "consumed_mods": "", "unshifted_codepoint": 0, "composing": false});
        let enter = input::wire_request(session, block, Command::SendKey(enter));
        for (typed, (method, payload)) in [paste, enter].into_iter().flatten().enumerate() {
            let sent = outcome(request(control, method, payload).await, typed > 0);
            if sent.0 != Sent::Yes {
                return sent;
            }
        }
        (Sent::Yes, Ok(()))
    }
}

fn outcome(reply: Result<serde_json::Value>, typed: bool) -> (Sent, Result<()>) {
    match reply {
        Ok(_) => (Sent::Yes, Ok(())),
        Err(error) => match error.downcast_ref::<rexrs::Error>() {
            Some(rexrs::Error::Api(_)) if typed => (Sent::Unknown, Ok(())),
            Some(rexrs::Error::Api(api)) => {
                let words = crate::download::display_text(api.message());
                (Sent::No(Refused::Server(words)), Ok(()))
            }
            // Checked before the first byte leaves, so the connection is as it was.
            Some(rexrs::Error::RequestTooLarge { .. }) if !typed => {
                (Sent::No(Refused::TooLong), Ok(()))
            }
            Some(_) => (Sent::Unknown, Err(error)),
            // The timeout of `request`: the connection itself may still be fine.
            None => (Sent::Unknown, Ok(())),
        },
    }
}

impl Picture {
    /// Reads the picture on a short connection of its own, so a slow host holds up no typing.
    pub(super) async fn read(self, endpoint: String, shared: Shared) {
        let read =
            tokio::time::timeout(PICTURE_TIMEOUT, self.receive(&shared.dial, &endpoint)).await;
        let result = read.unwrap_or_else(|_| Err(anyhow::anyhow!("The picture took too long.")));
        let _ = self.reply.send(result);
    }

    /// A server opens a file only for a connection attached to the session, and the app itself
    /// joins no session the person hasn't opened. This connection takes no size or focus, and
    /// it goes as a command line client, as `rex cp` does, which `rex client ls` leaves out.
    async fn receive(&self, dial: &transport::DialContext, endpoint: &str) -> Result<Vec<u8>> {
        let mut client = transport::control_for_kind(
            dial,
            endpoint,
            None,
            &crate::settings::hostname(),
            transport::API_REVISION,
            rexrs::ClientKind::Cli,
        )
        .await?;
        ensure!(
            client.welcome().api_revision >= MIN_API_REVISION,
            "This server can't send files."
        );
        client
            .call(session::Attach::new(self.session.clone()))
            .await?;
        if let Some(folder) = &self.folder {
            self.check_links(&mut client, folder).await?;
        }
        let begin = DownloadBegin::new(new_ref()?, self.path.clone())
            .on(self.session.clone(), self.block.clone());
        let opened = client.call(begin).await?;
        let ticket = opened.ticket.context("no data ticket")?;
        let size = u64::try_from(opened.size).unwrap_or(0);
        let bytes = fetch(dial, endpoint, &ticket, size).await;
        let _ = tokio::time::timeout(Duration::from_secs(1), client.close()).await;
        bytes
    }

    /// Refuses the file when it or a folder on its way is a symbolic link, which the server
    /// would follow.
    async fn check_links(&self, client: &mut Client, folder: &str) -> Result<()> {
        let mut at = folder.to_owned();
        let below = self.path.strip_prefix(folder);
        for part in below.context("not in its folder")?.split('/') {
            let list = ListDir::new().path(at.clone()).prefix(part).files(true);
            let list = list.on(self.session.clone(), self.block.clone());
            let found = client.call(list).await?.entries;
            let entry = found.iter().find(|entry| entry.name == part);
            let entry = entry.with_context(|| format!("{at} has no {part}."))?;
            ensure!(entry.symlink != Some(true), "{part} is a symbolic link.");
            at = format!("{at}{part}/");
        }
        Ok(())
    }
}

/// The bytes behind a ticket. The server says the size first, and of a file over the limit no
/// byte is read.
async fn fetch(
    dial: &transport::DialContext,
    endpoint: &str,
    ticket: &str,
    hint: u64,
) -> Result<Vec<u8>> {
    if hint == 0 || hint > MAX_PICTURE {
        stream::release(dial, endpoint, ticket).await;
        anyhow::bail!("The picture is {hint} bytes.");
    }
    // Private to this user, and deleted with everything in it however this ends.
    let folder = crate::platform::dirs::scratch("rex-rune-picture-")?;
    // The folder's real path: a download is never saved through a symbolic link.
    let path = folder.path().canonicalize()?;
    let destination = Destination::open(&path)?;
    let config = Config {
        limits: Limits {
            growth: 0,
            stall: Duration::from_secs(8),
            ..Limits::default()
        },
        records: Records::at(path.join("records")),
        ..Config::default()
    };
    let job = Job {
        dial,
        endpoint,
        ticket,
        hint,
        name: "picture",
        destination: &destination,
        config: &config,
    };
    let bytes = match stream::receive(&job, std::future::pending::<Stop>(), |_| {}).await {
        Outcome::Saved { path, .. } => tokio::fs::read(path).await?,
        Outcome::Cancelled => anyhow::bail!("The picture was cancelled."),
        Outcome::Failed(failure) => anyhow::bail!("{failure}"),
    };
    ensure!(
        bytes.len() as u64 <= MAX_PICTURE,
        "The picture is too large."
    );
    Ok(bytes)
}
