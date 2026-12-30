//! He closes a task with its subtasks and can take it back for a minute.
//! Each close has a client of its own. The server reopens what a client closed last, so an undo
//! never reaches another close. It also takes a client back by its token, so an undo still works
//! once the bridge that closed the task is gone.
use super::*;
use rex_rune::connection::{DEFAULT_UNDO_CLOSE_SECS, UNDO_CLOSE_SECS_MIN_API_REVISION};
use rexrs::{ApiError, Error, api::block, api::client::UndoClose, api::session::Attach};
use std::{collections::BTreeSet, fs, future::Future};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pane {
    pub session: String,
    pub block: String,
}

/// What it takes to undo a close.
#[derive(Serialize, Deserialize)]
struct Closed {
    token: String,
    panes: Vec<Pane>,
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
    match token {
        Some(token) => transport::resume_from_socket(socket, "Rex Rune iOS", token).await,
        None => transport::discovery_from_socket(socket, "Rex Rune iOS").await,
    }
}

fn sessions(panes: &[Pane]) -> BTreeSet<&String> {
    panes.iter().map(|pane| &pane.session).collect()
}

async fn close(endpoint: &str, file: &Path, panes: Vec<Pane>) -> Result<()> {
    let mut client = client(endpoint, None).await?;
    // An older server would end the programs at once.
    ensure!(
        client.welcome().api_revision >= UNDO_CLOSE_SECS_MIN_API_REVISION,
        "can't undo"
    );
    let token = client.welcome().client.as_ref().context("no client")?;
    let mut closed = Closed {
        token: token.reconnect_token.clone(),
        panes: vec![],
    };
    dirs::private(file.parent().context("no folder")?)?;
    // Before the first pane closes, so that nothing stays closed that he can't get back.
    fs::write(file, serde_json::to_vec(&closed)?)?;
    for session in sessions(&panes) {
        client.call(Attach::new(session.clone())).await?;
    }
    // The task closes first and so comes back last, which gives it the focus.
    for pane in panes {
        let request = block::Close::new(pane.session.clone())
            .block_id(pane.block.clone())
            .undoable_for_secs(DEFAULT_UNDO_CLOSE_SECS.into());
        match client.call(request).await {
            Err(Error::Api(ApiError::NotFound { .. })) if !closed.panes.is_empty() => {}
            reply => {
                reply?;
                closed.panes.push(pane);
            }
        }
    }
    fs::write(file, serde_json::to_vec(&closed)?)?;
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
    let mut open = BTreeSet::new();
    for session in sessions(&closed.panes) {
        let view = client.call(Attach::new(session.clone())).await?.view;
        let layers = view.windows.into_iter().flat_map(|window| window.layers);
        open.extend(layers.flat_map(|l| l.blocks).filter_map(|b| b.block_id));
    }
    ensure!(
        closed.panes.iter().all(|pane| open.contains(&pane.block)),
        "still closed"
    );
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
