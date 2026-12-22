//! The kinds of block a server can make (`block_creator.list`): what a pane without a title is
//! called, and which panes Commands offers to open. Read once a connection is up and again when
//! the server says the list changed; a refusal or a timeout leaves what is known.
use super::{FILE_BROWSER, TERMINAL, TERMINAL_UI, is_foreign};
use crate::connection::{HostModel, Shared, perform::sanitize_text, titles::directory};
use crate::transport::Client;
use rexrs::api::{Method, block_creator};
use serde_json::{Value, json};
use std::{borrow::Cow, time::Duration};
use tokio::{sync::oneshot, time::Instant};

/// The first API that lists what a block draws.
pub const MIN_API_REVISION: u32 = 47;
pub(in crate::connection) const CHANGED: &str = "block_creators_changed";
const TIMEOUT: Duration = Duration::from_secs(8);
const TITLE_MAX: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    pub flavor: String,
    pub title: String,
    pub description: String,
    /// It draws a terminal, isn't Rex's own terminal, and can be opened now without options.
    pub opens: bool,
}

fn kinds(list: block_creator::ListResponse) -> Vec<Kind> {
    let mut kinds = Vec::new();
    for creator in list.creators {
        let ready = creator.name != TERMINAL && creator.availability.is_none();
        for flavor in creator.flavors {
            let title = sanitize_text(&flavor.title, TITLE_MAX);
            let asks = flavor.options_schema.as_ref().is_some_and(|schema| {
                let required = schema["required"].as_array();
                required.is_some_and(|names| !names.is_empty())
            });
            kinds.push(Kind {
                opens: ready && !asks && flavor.ui.iter().any(|kind| kind == TERMINAL_UI),
                title: if title.is_empty() {
                    sanitize_text(&flavor.name, TITLE_MAX)
                } else {
                    title
                },
                description: sanitize_text(&flavor.description, 200),
                flavor: flavor.flavor,
            });
        }
    }
    kinds
}

fn parse(text: &str) -> Option<Vec<Kind>> {
    let mut reply: Value = serde_json::from_str(text).ok()?;
    serde_json::from_value(reply["payload"].take())
        .ok()
        .map(kinds)
}

/// One connection's reader.
#[derive(Default)]
pub struct Reader(Option<(oneshot::Receiver<String>, Instant)>);

impl Reader {
    /// Send the read without waiting. It replaces one still out, which may miss the change. A
    /// server that went back to an older Rex can't make what it listed before.
    pub(in crate::connection) async fn start(
        &mut self,
        control: &mut Client,
        shared: &Shared,
    ) -> rexrs::Result<()> {
        if control.welcome().api_revision < MIN_API_REVISION {
            shared.update(|m| m.kinds.clear());
            return Ok(());
        }
        let method = block_creator::List::NAME;
        let reply = control.transport().detach(method, json!({})).await?;
        self.0 = Some((reply, Instant::now() + TIMEOUT));
        Ok(())
    }

    pub fn in_flight(&self) -> bool {
        self.0.is_some()
    }

    pub async fn finished(&mut self) -> Option<Vec<Kind>> {
        let Some((reply, deadline)) = &mut self.0 else {
            return std::future::pending().await;
        };
        let text = tokio::time::timeout_at(*deadline, reply).await;
        self.0 = None;
        parse(&text.ok()?.ok()?)
    }
}

pub(in crate::connection) fn record(shared: &Shared, kinds: Option<Vec<Kind>>) {
    if let Some(kinds) = kinds {
        shared.update(|m| m.kinds = kinds);
    }
}

impl HostModel {
    /// What a block that isn't a terminal calls itself, else its kind. A file browser's title is
    /// a path, shown short as a shell's folder is.
    pub fn tool_title(&self, block: &str) -> Option<Cow<'_, str>> {
        // Asked for every tab on every draw. A pane with a process is a terminal.
        if self.places.contains_key(block) {
            return None;
        }
        let made = self.block(block).filter(|b| is_foreign(b))?;
        let flavor = made.flavor.as_deref()?;
        let Some(title) = self.title(block) else {
            let kind = self.kinds.iter().find(|k| k.flavor == flavor)?;
            return Some(kind.title.as_str().into());
        };
        if flavor != FILE_BROWSER {
            return Some(title.into());
        }
        let home = self.places.values().find_map(|p| p.home.as_deref());
        Some(directory(title, home).into())
    }
}
