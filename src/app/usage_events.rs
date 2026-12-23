//! What [`rex_rune::usage_log`] is told about the window. An event never says which tab, project
//! or program it was.
use super::{commands::Run, navigation::Visit, panel::Intent, workspace::Workspace};
use rex_rune::usage_log::{millis, variant};
use rune::Tx;
use std::time::Instant;

/// The tab on screen, and since when.
#[derive(Default)]
pub struct Shown(Option<(Visit, Instant)>);

impl Workspace {
    /// A row, a menu or a button. A shortcut is noted where its key arrives, and what an agent does
    /// here isn't noted.
    pub(super) fn log_intent(&self, action: &Intent, tx: &Tx) {
        let log = &self.usage_log;
        if !log.is_on() || log.quiet || self.remote_dispatch.is_some() {
            return;
        }
        let name = match action {
            Intent::ClientAction(name, _) => (*name).to_owned(),
            Intent::Command(Run::ServerAction(name) | Run::HomeAction(name)) => name.clone(),
            Intent::Pane(_, what) => format!("pane.{}", variant(what)),
            Intent::Session(_, what) => format!("session.{}", variant(what)),
            Intent::Window(_, what) => format!("tab.{}", variant(what)),
            Intent::Layer(_, what) => format!("layer.{}", variant(what)),
            other => variant(other),
        };
        let key = tx.physical_key().is_some();
        log.action(&name, if key { "command" } else { "pointer" });
    }

    /// Another tab came on screen: how long the one before was there.
    pub(super) fn log_visit(&mut self, visit: &Visit) {
        if !self.usage_log.is_on() || self.shown.0.as_ref().is_some_and(|(v, _)| v == visit) {
            return;
        }
        if let Some((_, since)) = self.shown.0.replace((visit.clone(), Instant::now())) {
            self.usage_log
                .note("rex_rune.tab", [("duration_ms", millis(since))]);
        }
    }
}
