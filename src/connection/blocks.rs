//! Blocks of creators other than Rex's own terminal: Lua plugins, Rex's file browser and its
//! file viewer. API 47 and newer servers list the kinds of UI a block presents. One that lists
//! `terminal` streams a terminal and answers a terminal's methods under its own creator's name,
//! so its pane is drawn, sized, themed, read and typed into as a terminal is. It isn't one
//! otherwise: no program runs in it, so nothing asks for its status, process, ports or resume
//! records, and nothing it reports counts as an agent's work or question.
use super::{HostModel, Shared, activity::TERMINAL, session, shell_dir_of};
use crate::transport::Client;
use serde_json::{Value, json};
use std::{borrow::Cow, time::Duration};

pub mod kinds;

pub const FILE_BROWSER: &str = "com.superlogical.fs.browser";
pub const FILE_VIEWER: &str = "com.superlogical.viewer.file";
const TERMINAL_UI: &str = "terminal";
pub(super) const RESIZE: &str = "com.superlogical.terminal.resize";

/// Whether a pane for this block shows a terminal. Before API 47 only the creator can tell.
pub fn draws_terminal(block: &session::LayerBlock) -> bool {
    if block.ui.is_empty() {
        is_terminal(block)
    } else {
        block.ui.iter().any(|kind| kind == TERMINAL_UI)
    }
}

/// Whether `block` can be asked for anything now. Rex holds a call to a block that is starting and
/// refuses one to a block that is down. The host's worker waits for the answer to several of them
/// and takes a slow one for a dead connection, so a slow start would cost every pane of the host.
pub fn takes_calls(block: &session::LayerBlock) -> bool {
    block.availability.is_none()
}

/// Whether its pane keeps a terminal. A block that is down may list no UI until it is back.
pub(super) fn keeps_terminal(block: &session::LayerBlock) -> bool {
    draws_terminal(block) || (!takes_calls(block) && block.ui.is_empty())
}

/// Whether Rex's terminal made this block, so a program with a status, a process and a folder
/// runs in it.
pub fn is_terminal(block: &session::LayerBlock) -> bool {
    block.creator_name.as_deref() == Some(TERMINAL)
}

/// Whether another creator made it. Nothing says so of a block without a creator.
pub fn is_foreign(block: &session::LayerBlock) -> bool {
    let creator = block.creator_name.as_deref();
    creator.is_some_and(|creator| creator != TERMINAL)
}

pub fn all(view: &session::ViewResponse) -> impl Iterator<Item = &session::LayerBlock> + '_ {
    let layers = view.windows.iter().flat_map(|w| &w.layers);
    layers.flat_map(|l| &l.blocks)
}

/// The panes of a view that show a terminal, whoever made them.
pub(super) fn drawn(view: &session::ViewResponse) -> impl Iterator<Item = String> + '_ {
    let blocks = all(view).filter(|b| keeps_terminal(b));
    blocks.filter_map(|b| b.block_id.clone())
}

/// Those of them that Rex's terminal didn't make and that answer now.
pub(super) fn others(view: &session::ViewResponse) -> impl Iterator<Item = String> + '_ {
    let blocks = all(view).filter(|b| is_tool(b) && takes_calls(b));
    blocks.filter_map(|b| b.block_id.clone())
}

/// The blocks whose plugin is back in `new`. What was asked of them meanwhile failed, and a
/// restarted one knows nothing of what it was told before.
pub(super) fn recovered<'a>(
    old: &'a session::ViewResponse,
    new: &'a session::ViewResponse,
) -> impl Iterator<Item = &'a str> {
    let down: Vec<_> = all(old).filter(|b| !takes_calls(b)).collect();
    let up = all(new).filter(|b| takes_calls(b));
    up.filter_map(|b| b.block_id.as_deref())
        .filter(move |id| down.iter().any(|b| b.block_id.as_deref() == Some(id)))
}

/// A terminal method's name on a block of `creator`: the server refuses another creator's.
pub(super) fn method_of(creator: Option<&str>, method: &'static str) -> Cow<'static, str> {
    match (creator, method.strip_prefix(TERMINAL)) {
        (Some(creator), Some(name)) if creator != TERMINAL => format!("{creator}{name}").into(),
        _ => method.into(),
    }
}

/// Whether Rex's file browser, its viewer or a plugin draws this pane: no program runs in it.
pub fn is_tool(block: &session::LayerBlock) -> bool {
    keeps_terminal(block) && is_foreign(block)
}

/// Start the block of `layout` in `dir`, under the option its flavor takes for that. A plugin's
/// options are its own, so it gets none.
pub(super) fn start_in(layout: &mut Value, dir: &str) {
    let option = match layout["block"]["flavor"].as_str() {
        Some(FILE_BROWSER) => "working_dir",
        Some(FILE_VIEWER) => "path",
        Some(flavor) if flavor.rsplit_once('.').is_some_and(|f| f.0 == TERMINAL) => {
            return crate::layout::with_cwd(layout, dir);
        }
        _ => return,
    };
    layout["block"]["options"][option] = json!(dir);
}

/// The folder a new pane opened from `block` starts in: its shell's, or the one a file browser
/// shows.
pub(super) async fn dir_of(
    control: &mut Client,
    shared: &Shared,
    session: &str,
    block: &str,
) -> Option<String> {
    if shared.model.lock().expect("host model").holds_calls(block) {
        return None;
    }
    let method = shared.member_on(block, "pwd");
    if method == "com.superlogical.terminal.pwd" {
        return shell_dir_of(control, session, block).await;
    }
    let args = json!({"session_id":session,"block_id":block,"args":{}});
    let reply = tokio::time::timeout(Duration::from_secs(1), control.call_raw(&method, args));
    folder(reply.await.ok()?.ok()?["pwd"].as_str()?)
}

/// The path of a `file://host/path` URL: the server's own, whatever host it names.
pub(super) fn folder(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok().filter(|u| u.scheme() == "file")?;
    // Not `to_file_path`, which takes only a path of this client's own system.
    let path = percent_encoding::percent_decode_str(url.path());
    path.decode_utf8().ok().map(Cow::into_owned)
}

/// The reports taken from a block of another creator. Its bell, progress and program status
/// would sort its tab as an agent's.
pub(super) fn takes_report(payload: &Value) -> bool {
    payload["creator_name"] == TERMINAL
        || matches!(
            payload["name"].as_str(),
            Some("title_changed" | "desktop_notification")
        )
}

impl HostModel {
    pub fn block(&self, block: &str) -> Option<&session::LayerBlock> {
        let blocks = &mut self.views.values().flat_map(all);
        blocks.find(|b| b.block_id.as_deref() == Some(block))
    }

    /// Whether `block` is starting or down.
    pub(super) fn holds_calls(&self, block: &str) -> bool {
        self.block(block).is_some_and(|block| !takes_calls(block))
    }

    fn creator_of(&self, block: &str) -> Option<&str> {
        self.block(block)?.creator_name.as_deref()
    }
}

impl Shared {
    /// The name `method` of Rex's terminal has on `block`.
    pub(super) fn method_on(&self, block: &str, method: &'static str) -> Cow<'static, str> {
        method_of(
            self.model.lock().expect("host model").creator_of(block),
            method,
        )
    }

    /// The method of `block` that a terminal calls `name`.
    pub(super) fn member_on(&self, block: &str, name: &str) -> String {
        let m = self.model.lock().expect("host model");
        format!("{}.{name}", m.creator_of(block).unwrap_or(TERMINAL))
    }
}
