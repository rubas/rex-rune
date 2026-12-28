//! What Find a terminal (Ctrl K) finds in what terminals show, besides their names: once a
//! search reaches [`MIN_QUERY`] characters, each connected host reads the text of every
//! terminal the list holds (`connection::texts`, once for the list's life), and the terminals
//! whose text holds the search follow the ones whose names match, a line each under
//! [`GROUP`]: the terminal's name, then its newest line with the search in it, marked. They
//! arrive as each host answers. Enter on one opens the terminal and its find bar on the search,
//! which scrolls to the match.
use super::{
    notify::NoteTarget,
    panel::{Entry, Intent, Panel, PanelKind},
    program_icons::ProgramIcon,
    terminal_list::Row,
    terminals::Listed,
    theme::*,
    widgets::{highlight, program_glyph},
    workspace::{HostId, Workspace},
};
use rex_rune::{
    connection::{Command, HostCommand, blocks},
    terminal_text::Line,
};
use rune::{Cursor, El, TextEdit, TextHighlight, Tx, row, text};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

pub(super) mod topics;

/// A search reads what terminals show from this many characters on: one letter is in nearly
/// every terminal, and its lines would only push the names apart.
pub const MIN_QUERY: usize = 2;
/// The heading the matching lines are listed under, after the names.
pub const GROUP: &str = "Matching lines";
/// A matching line's row: one line, as tall as a command's.
pub const ROW: f32 = 30.;
/// What the list says while some terminals are still being read.
pub const READING: &str = "Reading what the terminals show…";
/// How long a pane to focus waits for its terminal to come on screen.
const FIND_WAIT: Duration = Duration::from_secs(10);

/// A matching line, as its row draws it.
#[derive(Clone)]
pub struct TextMatch {
    pub line: Line,
    pub icon: &'static ProgramIcon,
}

/// Where Enter on a matching line goes: its terminal, the pane the line is in, and the search.
#[derive(Clone, Debug, PartialEq)]
pub struct TextTarget {
    pub tab: NoteTarget,
    pub block: String,
    pub needle: String,
}

/// The reads a Find a terminal list asked its hosts for: its search's id, and on each host the
/// panes asked for on its current connection (`HostModel::activity_epoch`).
#[derive(Clone, Debug)]
pub struct TextReads {
    pub id: u64,
    asked: HashMap<HostId, (u64, HashSet<String>)>,
}

/// The pane to focus once the terminal a matching line or Next waiting agent opened is on
/// screen, and the find bar to open there for a matching line.
pub struct PendingFind {
    tab: NoteTarget,
    block: String,
    needle: Option<String>,
    focus: Focus,
    deadline: Instant,
}

enum Focus {
    Arriving,
    Requested,
    /// A later pane choice won. Wait for both replies, even if the requested
    /// pane still looks focused or both views arrive in one UI update.
    Replaced {
        id: u64,
        epoch: u64,
    },
}

impl PendingFind {
    /// Focus `block` of `tab` once it is on screen, and open its find bar on `needle` if any.
    pub fn new(tab: NoteTarget, block: String, needle: Option<String>) -> Self {
        Self {
            tab,
            block,
            needle,
            focus: Focus::Arriving,
            deadline: Instant::now() + FIND_WAIT,
        }
    }

    /// It already asked `block` of `tab` to take the focus, and opens no find bar.
    pub fn asked_focus(&self, tab: &NoteTarget, block: &str) -> bool {
        matches!(self.focus, Focus::Requested)
            && self.needle.is_none()
            && &self.tab == tab
            && self.block == block
    }
}

/// What a search found in each text it read, for the search typed last.
#[derive(Default)]
pub struct Memo {
    needle: String,
    lines: HashMap<u64, Option<Line>>,
}

impl Workspace {
    /// Read what the list's terminals show, once its search is long enough: each pane once,
    /// and again on a host that connected anew.
    pub(super) fn read_terminal_texts(&mut self) {
        if !self
            .panel
            .as_ref()
            .is_some_and(|p| matches!(p.kind, PanelKind::Terminals))
            || self.query().chars().count() < MIN_QUERY
        {
            return;
        }
        let mut reads = match self.panel.as_mut().and_then(|p| p.text_reads.take()) {
            Some(reads) => reads,
            None => {
                self.text_serial += 1;
                TextReads {
                    id: self.text_serial,
                    asked: HashMap::new(),
                }
            }
        };
        // A text reply wakes the host too. Walk the actual layout once instead of
        // rebuilding, sorting and looking up every terminal just to find new panes.
        for host in 0..self.hosts.len() {
            let machine = &self.hosts[host];
            let model = &machine.model;
            if !model.connected {
                continue;
            }
            let (epoch, asked) = reads.asked.entry(machine.id).or_default();
            if *epoch != model.activity_epoch {
                *epoch = model.activity_epoch;
                asked.clear();
            }
            let mut blocks = Vec::new();
            for session in &model.sessions {
                let Some(view) = model.views.get(&session.session_id) else {
                    continue;
                };
                for block in view
                    .windows
                    .iter()
                    .filter(|w| w.window_id.is_some())
                    .flat_map(|w| &w.layers)
                    .flat_map(|l| &l.blocks)
                    .filter(|b| blocks::draws_terminal(b) && blocks::takes_calls(b))
                    .filter_map(|b| b.block_id.as_ref())
                {
                    if !asked.contains(block) {
                        asked.insert(block.clone());
                        blocks.push((session.session_id.clone(), block.clone()));
                    }
                }
            }
            if !blocks.is_empty() {
                self.send(
                    host,
                    HostCommand::ReadTexts {
                        id: reads.id,
                        blocks,
                    },
                );
            }
        }
        self.panel.as_mut().unwrap().text_reads = Some(reads);
    }

    /// The id of the list's search of what its terminals show, once it asked for reads.
    fn text_reads_id(&self) -> Option<u64> {
        Some(self.panel.as_ref()?.text_reads.as_ref()?.id)
    }

    /// A list that read what terminals show is gone: its reads stop and what they found goes.
    pub(super) fn stop_text_reads(&mut self, panel: &Panel) {
        if panel.text_reads.is_none() {
            return;
        }
        for host in 0..self.hosts.len() {
            self.send(host, HostCommand::StopTexts);
        }
        *self.text_memo.borrow_mut() = Memo::default();
    }

    /// The matching lines of `listed` for `query`, a row per terminal, in the list's order.
    pub(super) fn text_entries<'a>(
        &self,
        query: &str,
        listed: impl Iterator<Item = &'a Listed>,
    ) -> Vec<Entry> {
        let Some(id) = self.text_reads_id() else {
            return Vec::new();
        };
        if query.chars().count() < MIN_QUERY {
            return Vec::new();
        }
        let mut memo = self.text_memo.borrow_mut();
        if memo.needle != query {
            // A literal miss stays a miss while typing more of the same query.
            // Recheck hits for a newer line and backspacing for shorter matches.
            if query.starts_with(&memo.needle) {
                memo.lines.retain(|_, line| line.is_none());
            } else {
                memo.lines.clear();
            }
            memo.needle = query.to_owned();
        }
        let mut entries = Vec::new();
        for Listed { host, terminal: t } in listed {
            let model = &self.hosts[*host].model;
            if model.texts.id != id {
                continue;
            }
            let found = t.blocks.iter().find_map(|block| {
                let text = model.texts.read.get(block)?;
                let line = memo
                    .lines
                    .entry(text.serial)
                    .or_insert_with(|| text.find(query))
                    .clone()?;
                Some((block.clone(), line))
            });
            let Some((block, line)) = found else {
                continue;
            };
            let host_id = self.hosts[*host].id;
            let tab = NoteTarget {
                host: host_id,
                session: t.session.clone(),
                window: Some(t.window.clone()),
            };
            let mut entry = Entry::new(
                t.name.clone(),
                "",
                GROUP,
                Intent::TerminalText(TextTarget {
                    tab,
                    block,
                    needle: query.to_owned(),
                }),
            );
            entry.id = Some(format!("text:{}:{}", host_id.0, t.window).into());
            entry.text_match = Some(TextMatch {
                line,
                icon: t.program.icon(),
            });
            entries.push(entry);
        }
        entries
    }

    /// What the list says under its rows about the terminals it searches: that some are still
    /// being read, or how many couldn't be. Nothing once every one was read.
    pub(super) fn text_coverage(&self) -> Option<String> {
        let id = self.text_reads_id()?;
        if self.query().chars().count() < MIN_QUERY {
            return None;
        }
        let texts = self
            .hosts
            .iter()
            .map(|h| &h.model)
            .filter(|m| m.connected && m.texts.id == id)
            .map(|m| &m.texts);
        let (reading, failed) = texts.fold((0, 0), |(r, f), t| {
            (r + t.reading.len(), f + t.failed.len())
        });
        match (reading, failed) {
            (0, 0) => None,
            (0, 1) => Some("1 terminal couldn't be read.".into()),
            (0, n) => Some(format!("{n} terminals couldn't be read.")),
            _ => Some(READING.into()),
        }
    }

    /// Whether some of the terminals the list searches are still being read.
    pub(super) fn text_reading(&self) -> bool {
        let Some(id) = self.text_reads_id() else {
            return false;
        };
        self.hosts.iter().any(|h| {
            h.model.connected && h.model.texts.id == id && !h.model.texts.reading.is_empty()
        })
    }

    /// Enter on a matching line: its terminal, then its find bar on the search.
    pub(super) fn show_text_match(&mut self, target: TextTarget, tx: &mut Tx) {
        self.choose_activity(target.tab.clone(), tx);
        self.pending_find = Some(PendingFind::new(
            target.tab,
            target.block,
            Some(target.needle),
        ));
    }

    /// A click, hover or shortcut takes precedence over an automatic focus.
    /// While its request is in flight, even clicking the pane that still looks
    /// focused must send a correction. The worker handles both in order.
    pub(super) fn pane_choice_sent(&mut self) {
        let Some(pending) = &mut self.pending_find else {
            return;
        };
        let host = &self.hosts[self.active];
        if matches!(pending.focus, Focus::Arriving) || host.id != pending.tab.host {
            self.pending_find = None;
            return;
        }
        let id = self.navigation.next_id();
        pending.focus = Focus::Replaced {
            id,
            epoch: host.model.connection_epoch,
        };
        self.send(self.active, HostCommand::FocusSettled(id));
    }

    /// Focus the pane a matching line or Next waiting agent asked for once its terminal is on
    /// screen, and for a matching line open its find bar on the search, at the newest match. A
    /// move elsewhere first, or the deadline, drops it.
    pub fn poll_pending_find(&mut self, now: Instant, tx: &mut Tx) -> bool {
        let Some(pending) = &self.pending_find else {
            return false;
        };
        let tab = &pending.tab;
        let ours = |row: &Row| row.host == tab.host && Some(&row.window) == tab.window.as_ref();
        let arrived = match &self.navigation.pending {
            Some(on_the_way) => Row::aimed(&on_the_way.visit).filter(ours).map(|_| false),
            None => self.row_on_screen().filter(ours).map(|_| true),
        };
        let Some(arrived) = arrived.filter(|_| now < pending.deadline && self.panel.is_none())
        else {
            self.pending_find = None;
            return false;
        };
        tx.wake_after(pending.deadline - now);
        if !arrived {
            return false;
        }
        if let Focus::Replaced { id, epoch } = pending.focus {
            let model = self.model();
            if !model.connected || model.connection_epoch != epoch || model.focus_settled == id {
                self.pending_find = None;
            }
            return false;
        }
        let (host, block) = (tab.host, pending.block.clone());
        if self.model().focused() != Some(block.as_str()) {
            // The pane may have closed while its tab was opening, or before
            // the focus reply. The rest of the tab is ready for input.
            if !self
                .model()
                .window()
                .is_some_and(|w| super::activity::blocks(w).any(|b| b == block))
            {
                self.pending_find = None;
                return false;
            }
            if matches!(pending.focus, Focus::Arriving) {
                // This is the automatic request itself, not a later pane choice.
                let find = self.pending_find.take();
                self.request("session.focus_block", json!({"block_id": block}));
                self.pending_find = find.map(|find| PendingFind {
                    focus: Focus::Requested,
                    ..find
                });
            }
            return false;
        }
        let Some(needle) = pending.needle.clone() else {
            self.pending_find = None;
            return true;
        };
        let Some(term) = self.terminals.get_mut(&(host, block)) else {
            return false;
        };
        self.pending_find = None;
        term.clear_local_echo();
        let mut edit = TextEdit::new(needle.as_str());
        edit.focused = true;
        term.search = Some(edit);
        // A search already open on this text keeps the match it is on: start it over, so it
        // selects the newest, the line the row showed.
        term.send(Command::Search(String::new()));
        term.send(Command::Search(needle));
        true
    }
}

/// A matching line's row: the program's glyph and the terminal's name, as the rows above have
/// them, then the line in the terminal's font, each match in it marked as the find bar marks
/// one. `key` is the row's list key ([`super::panel::Panel::entry_key`]).
pub fn text_row(
    entry: &Entry,
    found: &TextMatch,
    index: usize,
    key: String,
    surface: &str,
    selected: bool,
    on_press: impl Fn(&mut Workspace, &mut Tx) + 'static,
) -> El {
    let accent = rgb(accent());
    let marks = found.line.marks.iter().map(|range| {
        TextHighlight::new(range.clone(), accent.alpha(SEARCH_MATCH))
            .ring(accent.alpha(SEARCH_OUTLINE), 1.)
            .radius(SEARCH_RADIUS)
            .pad(1.)
            .color(rgb(ink()))
    });
    let name = text(entry.label.clone())
        .font(if selected { medium(13.) } else { ui(13.) })
        .color(rgb(ink()))
        .truncate()
        .shrink()
        .min_w(0.)
        .max_w(NAME_SHARE);
    let line = text(found.line.text.clone())
        .font(mono(12.))
        .color(if selected {
            rgb(ink()).alpha(0.75)
        } else {
            rgb(muted())
        })
        .text_highlights(marks)
        .truncate()
        .grow(1.)
        .shrink()
        .min_w(0.);
    row()
        .key(key)
        .role("menuitem")
        .label(format!("{}, {}", entry.label, found.line.text))
        .help_when_truncated(format!("{} · {}", entry.label, found.line.text))
        .w_full()
        .h(ROW)
        .px(9.)
        .gap(8.)
        .center_y()
        .child(if selected {
            highlight(&format!("sel:{surface}"), 7., false)
        } else {
            rune::el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        })
        .cursor(Cursor::Pointer)
        .on_pointer_move_local(move |s: &mut Workspace, p, tx| {
            // As the finder's other rows: the pointer selects this row by its identity, so
            // Enter runs it and a host wake follows it.
            if !p.pressing
                && !p.touch()
                && !s.rearrange.holding()
                && s.panel.as_ref().is_some_and(|p| p.selected != index)
            {
                s.select_row(index);
            } else {
                tx.live_only();
            }
        })
        .on_press(on_press)
        .child(program_glyph(found.icon, 15., rgb(muted())))
        .child(name)
        .child(line)
}

/// The most of a matching line's row the terminal's name takes, so the line keeps room.
const NAME_SHARE: f32 = 160.;
