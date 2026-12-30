//! He closes a task with its subtasks and can take it back for a minute.
//! Each close has a client of its own. The server reopens what a client closed last, so an undo
//! never reaches another close. It also takes a client back by its token, so an undo still works
//! once the bridge that closed the task is gone.
use super::*;
use rex_rune::connection::{DEFAULT_UNDO_CLOSE_SECS, UNDO_CLOSE_SECS_MIN_API_REVISION};
use rexrs::api::{block, client::UndoClose, session};
use rexrs::{ApiError, Error};
use std::{fs, future::Future};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pane {
    pub session: String,
    pub block: String,
}

/// What it takes to undo a close. The task closes first, so once it is back, so are its subtasks.
#[derive(Serialize, Deserialize)]
struct Closed {
    token: String,
    task: Pane,
}

/// The panes to close, the task's first. A subtask can be gone by now, but without the task there
/// is nothing to close.
pub fn panes(ids: &[String], find: impl Fn(&str) -> Option<Pane>) -> Option<Vec<Pane>> {
    let (task, rest) = ids.split_first()?;
    let mut panes = vec![find(task)?];
    panes.extend(rest.iter().filter_map(|id| find(id)));
    Some(panes)
}

pub struct Closes<'a> {
    pub endpoint: &'a str,
    pub runtime: &'a tokio::runtime::Runtime,
    pub folder: PathBuf,
}

impl Closes<'_> {
    pub fn close(&self, ticket: &str, panes: Vec<Pane>) -> bool {
        self.run(close(self.endpoint, &self.file(ticket), panes))
    }

    /// Doing it again changes nothing.
    pub fn reopen(&self, ticket: &str) -> bool {
        self.run(reopen(self.endpoint, &self.file(ticket)))
    }

    /// Whether the close with this ticket got as far as the server.
    pub fn began(&self, ticket: &str) -> bool {
        self.file(ticket).exists()
    }

    fn file(&self, ticket: &str) -> PathBuf {
        self.folder.join(ticket.to_lowercase())
    }

    fn run(&self, work: impl Future<Output = Result<()>>) -> bool {
        self.runtime.block_on(async {
            let done = tokio::time::timeout(Duration::from_secs(8), work).await;
            matches!(done, Ok(Ok(())))
        })
    }
}

async fn client(endpoint: &str, token: Option<&str>) -> Result<transport::Client> {
    let socket = transport::socket(endpoint, "/api/control", "rex.control.v1").await?;
    transport::resume_from_socket(socket, "Rex Rune iOS", token).await
}

/// Joins a session, which a close that can be undone needs. Returns all its blocks, also those
/// that the phone doesn't list, such as a file browser or a program in no tab.
async fn join(client: &mut transport::Client, session: &str) -> rexrs::Result<Vec<session::Block>> {
    client.call(session::Attach::new(session)).await?;
    let blocks = client.call(session::ListBlocks::new(session)).await?.blocks;
    Ok(blocks)
}

fn shows(blocks: &[session::Block], pane: &Pane) -> bool {
    let mut placed = blocks.iter().filter(|block| block.placement == "placed");
    placed.any(|block| block.block_id.as_ref() == Some(&pane.block))
}

/// Closes a pane, or says that it is gone. The server keeps a session without tabs, so the last
/// pane takes its session with it.
async fn close_pane(client: &mut transport::Client, pane: &Pane) -> rexrs::Result<bool> {
    let blocks = match join(client, &pane.session).await {
        Err(Error::Api(ApiError::SessionNotFound { .. })) => return Ok(false),
        blocks => blocks?,
    };
    // Out of its tab, the server would close it for good.
    if !shows(&blocks, pane) {
        return Ok(false);
    }
    let hold = DEFAULT_UNDO_CLOSE_SECS.into();
    if blocks.len() == 1 {
        let request = session::Destroy::new(&pane.session).undoable_for_secs(hold);
        client.call(request).await?;
    } else {
        let request = block::Close::new(&pane.session)
            .block_id(&pane.block)
            .undoable_for_secs(hold);
        client.call(request).await?;
    }
    Ok(true)
}

async fn close(endpoint: &str, file: &Path, panes: Vec<Pane>) -> Result<()> {
    let mut client = client(endpoint, None).await?;
    // An older server would end the programs at once.
    ensure!(
        client.welcome().api_revision >= UNDO_CLOSE_SECS_MIN_API_REVISION,
        "can't undo"
    );
    let token = client.welcome().client.as_ref().context("no client")?;
    let closed = Closed {
        token: token.reconnect_token.clone(),
        task: panes.first().context("no task")?.clone(),
    };
    dirs::private(file.parent().context("no folder")?)?;
    // Before the first pane closes, so that nothing stays closed that he can't get back.
    fs::write(file, serde_json::to_vec(&closed)?)?;
    // The server keeps the place only of a client that listens to something, and the sessions it
    // joins can all end here.
    client.call(session::AttachAll::new("session")).await?;
    // The task closes first and so comes back last, which gives it the focus.
    for pane in panes {
        let done = close_pane(&mut client, &pane).await?;
        ensure!(done || pane != closed.task, "the task is gone");
    }
    // The client goes without a goodbye, after which the server would end the programs at once.
    // As it is, the server keeps its place for a minute.
    Ok(())
}

async fn reopen(endpoint: &str, file: &Path) -> Result<()> {
    let closed: Closed = serde_json::from_slice(&fs::read(file)?)?;
    let mut client = client(endpoint, Some(&closed.token)).await?;
    loop {
        match client.call(UndoClose::new()).await {
            Err(Error::Api(ApiError::NotFound { .. })) => break,
            reply => reply?,
        };
    }
    let blocks = join(&mut client, &closed.task.session).await?;
    ensure!(shows(&blocks, &closed.task), "still closed");
    client.close().await?;
    Ok(())
}

#[test]
fn a_task_closes_with_the_subtasks_that_are_still_there() {
    let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    let pane = |id: &str| Pane {
        session: "s".into(),
        block: id.into(),
    };
    let find = |id: &str| (id != "gone").then(|| pane(id));
    assert_eq!(
        panes(&ids(&["task", "gone", "sub"]), find),
        Some(vec![pane("task"), pane("sub")])
    );
    assert_eq!(panes(&ids(&["gone", "sub"]), find), None);
    assert_eq!(panes(&[], find), None);
}
