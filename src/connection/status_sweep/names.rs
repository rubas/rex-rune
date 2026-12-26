//! Each terminal's title and foreground process, which name it and say what runs in which folder.
//! The sweep reads them after every status, since only a status can need the person. The selected
//! session's reads ask for them too, and a connection asks for each once, whichever is first.
use super::*;
use crate::connection::{HostModel, blocks};

const NAMES: [&str; 2] = ["title", "process"];

impl ControlState {
    /// Mark the `title` or `process` read of `block` as asked for; false when it already was.
    pub(in crate::connection) fn ask_name(&mut self, block: &str, name: &'static str) -> bool {
        self.names_asked.insert((block.into(), name))
    }

    pub(in crate::connection) fn forget_names(&mut self, block: &str) {
        self.names_asked.retain(|(asked, _)| asked != block);
    }
}

/// The first name not asked for yet, in server order. No program runs in a block of another
/// creator, so it has only a title.
pub(super) fn next(model: &HostModel, state: &ControlState) -> Option<Work> {
    model.sessions.iter().find_map(|session| {
        let id = &session.session_id;
        let view = model.views.get(id)?;
        view_blocks(view)
            .flat_map(|block| NAMES.map(|name| (block.clone(), name)))
            .chain(blocks::others(view).map(|block| (block, "title")))
            .find(|asked| !state.names_asked.contains(asked))
            .map(|(block, name)| Work::Name(id.clone(), block, name))
    })
}

/// The title of another creator's block in the open session, which its own reads leave out. It
/// doesn't wait for every status of the host.
pub(super) fn next_in_view(model: &HostModel, state: &ControlState) -> Option<Work> {
    let block = blocks::others(model.view()?)
        .find(|block| !state.names_asked.contains(&(block.clone(), "title")))?;
    Some(Work::Name(model.selected.clone()?, block, "title"))
}

impl Reader {
    /// Title or process reads out. The rest are statuses, which activity is read from.
    pub fn names_in_flight(&self) -> usize {
        let names = self.reads.iter().filter(|read| NAMES.contains(&read.name));
        names.count()
    }
}

/// Say whether the pass still has names to read, apart from the activity it reads first.
pub(in crate::connection) fn coverage(shared: &Shared, reading: bool) {
    let changed = shared.model.lock().expect("host model").names_reading != reading;
    if changed {
        shared.update(|m| m.names_reading = reading);
    }
}

/// Take a process read newer than every report of it. The first one of a pane learns what was
/// already running: a program there keeps the progress it reported, and the shell there means it
/// ended.
pub(in crate::connection) fn record_process(
    shared: &Shared,
    session: &str,
    block: &str,
    process: &Value,
) {
    shared.update_if(|m| {
        let kept = (!m.foreground.contains_key(block)
            && !m.programs.contains_key(block)
            && !activity::shell_in_foreground(process))
        .then(|| m.progress.get(block).copied())
        .flatten();
        let process = activity::parse_process(process);
        let changed = m.apply_block_event(session, block.into(), process);
        if let Some(progress) = kept {
            m.progress.insert(block.into(), progress);
        }
        changed
    });
}
