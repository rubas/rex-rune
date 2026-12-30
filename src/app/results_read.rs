//! Which results the person read, kept across launches, so that one that came while the app was
//! closed or away counts as new and one read before doesn't.
use super::activity::blocks;
use rex_rune::connection::{HostModel, activity::StatusRecord};
use rexrs::api::session::Window;
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
};

/// The time of the last result read in each pane of a host.
pub(super) type Read = BTreeMap<String, String>;

pub(super) struct ResultsRead<'a> {
    read: Cow<'a, Read>,
    /// This client kept the results of this host before. What a host that is new here finished
    /// is no news.
    known: bool,
    changed: bool,
}

/// The results in the panes of `window`, and whether each stands beside work that goes on. An
/// agent that only watches also ends a turn each time a message wakes it, which is none.
fn results<'a>(
    model: &'a HostModel,
    window: &'a Window,
) -> impl Iterator<Item = (&'a str, &'a StatusRecord, bool)> {
    blocks(window).filter_map(|block| match model.result(block) {
        Some(result) => Some((block, result, true)),
        None if model.facts(block).rest.is_some_and(|rest| !rest.finished) => None,
        None => Some((block, model.done(block)?, false)),
    })
}

fn stamp(result: &StatusRecord) -> &str {
    result.stamp.as_deref().unwrap_or_default()
}

impl<'a> ResultsRead<'a> {
    pub(super) fn new(read: Option<&'a Read>) -> Self {
        Self {
            read: read.map_or_else(Default::default, Cow::Borrowed),
            known: read.is_some(),
            changed: false,
        }
    }

    /// Whether `window` has a result that was never read. On a host that is new here only the
    /// change of the tab's state tells, except beside work, where the agent goes on reporting
    /// that it works.
    pub(super) fn is_unread(&self, model: &HostModel, window: &Window) -> bool {
        results(model, window).any(|(block, result, beside_work)| {
            (self.known || beside_work && result.live)
                && self.read.get(block).map(String::as_str) != Some(stamp(result))
        })
    }

    pub(super) fn read(&mut self, model: &HostModel, window: &Window) {
        for (block, result, _) in results(model, window) {
            let stamp = stamp(result);
            if self.read.get(block).map(String::as_str) != Some(stamp) {
                self.read
                    .to_mut()
                    .insert(block.to_owned(), stamp.to_owned());
                self.changed = true;
            }
        }
    }

    /// What to keep, if it changed. Once every tab of the host was read, the results of closed
    /// panes go, and a host that is new here starts with all but the `unread` ones as read.
    pub(super) fn settle(
        mut self,
        model: &HostModel,
        unread: impl Fn(&str) -> bool,
    ) -> Option<Read> {
        let complete = model.connected
            && !model.activity_reading
            && !model.activity_incomplete
            && !model.names_reading
            && (model.sessions.iter()).all(|s| model.views.contains_key(&s.session_id));
        let windows = || model.views.values().flat_map(|view| &view.windows);
        if complete && !self.known {
            for window in windows() {
                if !(window.window_id.as_deref()).is_some_and(&unread) {
                    self.read(model, window);
                }
            }
            return Some(self.read.into_owned());
        }
        if complete && self.changed {
            let open: HashSet<&str> = windows().flat_map(blocks).collect();
            self.read
                .to_mut()
                .retain(|block, _| open.contains(block.as_str()));
        }
        (self.known && self.changed).then(|| self.read.into_owned())
    }
}
