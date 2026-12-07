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
    terminals::Listed,
    theme::*,
    widgets::{highlight, program_glyph},
    workspace::Workspace,
};
use rex_rune::{
    connection::{Command, HostCommand},
    terminal_text::Line,
};
use rune::{Cursor, El, TextEdit, TextHighlight, Tx, row, text};
use serde_json::json;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// A search reads what terminals show from this many characters on: one letter is in nearly
/// every terminal, and its lines would only push the names apart.
pub const MIN_QUERY: usize = 2;
/// The heading the matching lines are listed under, after the names.
pub const GROUP: &str = "Matching lines";
/// A matching line's row: one line, as tall as a command's.
pub const ROW: f32 = 30.;
/// What the list says while some terminals are still being read.
pub const READING: &str = "Reading what the terminals show…";
/// How long a find bar waits for the terminal a match opened to come on screen.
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
    pub session: String,
    pub window: String,
    pub block: String,
    pub needle: String,
}

/// The find bar to open once the terminal a matching line opened is on screen.
pub struct PendingFind {
    target: TextTarget,
    /// The pane was asked to take focus in its tab.
    focus_asked: bool,
    deadline: Instant,
}

/// What a search found in each text it read, for the search typed last.
#[derive(Default)]
pub struct Memo {
    needle: String,
    lines: HashMap<u64, Option<Line>>,
}

impl Workspace {
    /// Start reading what the list's terminals show, once the list's search is long enough;
    /// a list reads them once.
    pub(super) fn read_terminal_texts(&mut self) {
        let Some(panel) = &self.panel else {
            return;
        };
        if !matches!(panel.kind, PanelKind::Terminals)
            || panel.text_reads.is_some()
            || self.query().chars().count() < MIN_QUERY
        {
            return;
        }
        self.text_serial += 1;
        let id = self.text_serial;
        let mut blocks = vec![Vec::new(); self.hosts.len()];
        for (_, rows) in self.terminals_by_state(Instant::now()) {
            for Listed { host, terminal } in rows {
                blocks[host].extend(
                    terminal_blocks(&self.hosts[host].model, &terminal.session, &terminal.window)
                        .map(|block| (terminal.session.clone(), block)),
                );
            }
        }
        for (host, blocks) in blocks.into_iter().enumerate() {
            if !blocks.is_empty() {
                self.send(host, HostCommand::ReadTexts { id, blocks });
            }
        }
        self.panel.as_mut().unwrap().text_reads = Some(id);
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
        let Some(id) = self.panel.as_ref().and_then(|p| p.text_reads) else {
            return Vec::new();
        };
        if query.chars().count() < MIN_QUERY {
            return Vec::new();
        }
        let mut memo = self.text_memo.borrow_mut();
        if memo.needle != query {
            memo.needle = query.to_owned();
            memo.lines.clear();
        }
        let mut entries = Vec::new();
        for Listed { host, terminal: t } in listed {
            let model = &self.hosts[*host].model;
            if model.texts.id != id {
                continue;
            }
            let found = terminal_blocks(model, &t.session, &t.window).find_map(|block| {
                let text = model.texts.read.get(&block)?;
                let line = memo
                    .lines
                    .entry(text.serial)
                    .or_insert_with(|| text.find(query))
                    .clone()?;
                Some((block, line))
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
                    session: t.session.clone(),
                    window: t.window.clone(),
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
        let id = self.panel.as_ref()?.text_reads?;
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
        let Some(id) = self.panel.as_ref().and_then(|p| p.text_reads) else {
            return false;
        };
        self.hosts.iter().any(|h| {
            h.model.connected && h.model.texts.id == id && !h.model.texts.reading.is_empty()
        })
    }

    /// Enter on a matching line: its terminal, then its find bar on the search.
    pub(super) fn show_text_match(&mut self, target: TextTarget, tx: &mut Tx) {
        self.choose_activity(target.tab.clone(), tx);
        self.pending_find = Some(PendingFind {
            target,
            focus_asked: false,
            deadline: Instant::now() + FIND_WAIT,
        });
    }

    /// Open the find bar a matching line asked for once its terminal is on screen: its pane
    /// takes the focus, and its find bar the search, at the newest match.
    pub fn poll_pending_find(&mut self, now: Instant, tx: &mut Tx) -> bool {
        let Some(pending) = &self.pending_find else {
            return false;
        };
        if now >= pending.deadline || self.panel.is_some() {
            self.pending_find = None;
            return false;
        }
        tx.wake_after(pending.deadline - now);
        let target = pending.target.clone();
        let Some(host) = self.host_index(target.tab.host) else {
            self.pending_find = None;
            return false;
        };
        let model = &self.hosts[host].model;
        if host != self.active
            || model.selected.as_deref() != Some(target.session.as_str())
            || !model.is_active_window(&target.session, &target.window)
        {
            return false;
        }
        if model.focused() != Some(target.block.as_str()) {
            if !pending.focus_asked {
                self.request("session.focus_block", json!({"block_id": target.block}));
                if let Some(pending) = &mut self.pending_find {
                    pending.focus_asked = true;
                }
            }
            return false;
        }
        let key = (target.tab.host, target.block.clone());
        let Some(term) = self.terminals.get_mut(&key) else {
            return false;
        };
        self.pending_find = None;
        term.clear_local_echo();
        let mut edit = TextEdit::new(target.needle.as_str());
        edit.focused = true;
        term.search = Some(edit);
        term.send(Command::Search(target.needle));
        true
    }
}

/// The terminal panes of `session`'s tab `window`, in layout order.
fn terminal_blocks<'a>(
    model: &'a rex_rune::connection::HostModel,
    session: &str,
    window: &'a str,
) -> impl Iterator<Item = String> + 'a {
    model
        .views
        .get(session)
        .into_iter()
        .flat_map(|view| &view.windows)
        .filter(move |w| w.window_id.as_deref() == Some(window))
        .flat_map(|w| &w.layers)
        .flat_map(|l| &l.blocks)
        .filter(|b| b.creator_name.as_deref() == Some(rex_rune::connection::activity::TERMINAL))
        .filter_map(|b| b.block_id.clone())
}

/// A matching line's row: the program's glyph and the terminal's name, as the rows above have
/// them, then the line in the terminal's font, each match in it marked as the find bar marks
/// one.
pub fn text_row(
    entry: &Entry,
    found: &TextMatch,
    index: usize,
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
        .key(format!("entry:{index}"))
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
        .on_hover(move |s: &mut Workspace| {
            // As every list row: the pointer owns the selection from here.
            if s.rearrange.holding() {
                return;
            }
            if let Some(p) = &mut s.panel {
                p.selected = index;
                p.row = None;
            }
        })
        .on_press_tx(on_press)
        .child(program_glyph(found.icon, 15., rgb(muted())))
        .child(name)
        .child(line)
}

/// The most of a matching line's row the terminal's name takes, so the line keeps room.
const NAME_SHARE: f32 = 160.;
