//! The sidebar's list by state (By state tab position): every terminal of every connected
//! host in sections, Needs you, Done, Idle, Paused, Running and Background, each newest change
//! first and two lines a terminal. Running and Background fold to the terminal on screen.
//! Background holds the terminals of the hosts' background sessions; one of them that needs the
//! person sits in Needs you, tagged Background. Under the list, pinned, the machines with a
//! count and a plus each. The list orders itself, so its rows are not drag handles. Its find
//! field finds terminals.
use super::{
    activity_list::{Presentation, elapsed},
    matching,
    notify::NoteTarget,
    panel::{Entry, Intent, PanelKind},
    tabs::{TabAction, muted_mark, target_ring},
    terminals::{Listed, Section, Terminal},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use super::{navigation::Visit, workspace::HostId};
use rex_rune::connection::{HostCommand, activity::TerminalProgress};
use rune::{Cursor, El, PointerButton, Span, Tx, col, el, row, text};
use std::{borrow::Cow, ops::Range, time::Instant};

/// Rows in points: a terminal's two lines sit 17 pt apart, baseline to baseline, and 27.5 pt
/// run from its last baseline to the next title's capitals.
const HEADER_ROW: f32 = 28.;
const TERMINAL_ROW: f32 = 50.;
const TERMINAL_GAP: f32 = 4.;
const MACHINE_ROW: f32 = 28.;
const MACHINE_GAP: f32 = 2.;
const GROUP_GAP: f32 = 12.;
/// Line 1's box, a point taller than its text so both baselines land 17 pt apart.
const LINE_1: f32 = 16.;
/// A machine's glyph slot, and the gap after it and between a row's parts.
const SLOT: f32 = 15.;
const SLOT_GAP: f32 = 8.;

fn key(section: Section) -> &'static str {
    match section {
        Section::NeedsYou => "needs-you",
        Section::Idle => "idle",
        Section::Running => "running",
        Section::Paused => "paused",
        Section::Done => "done",
        Section::Background => "background",
    }
}

/// The terminals in their sections, with their height for the sidebar's overflow cues; and the
/// machines, which the sidebar pins under them.
pub fn list(s: &Workspace, now: Instant) -> (El, f32, El) {
    let mut list = col().key("sidebar-content").px(8.);
    let mut height = 0.;
    let mut counts = vec![0; s.hosts.len()];
    for (section, rows) in s.terminals_by_state(now) {
        for listed in &rows {
            counts[listed.host] += 1;
        }
        let header_key = format!("terminal-section-header:{}", key(section));
        let mut group = col()
            .key(format!("terminal-section:{}", key(section)))
            .gap(TERMINAL_GAP)
            .child(match unfolded(s, section) {
                Some(open) => fold_header(header_key, section, open),
                None => header(header_key, section.label()),
            });
        height += HEADER_ROW;
        for listed in rows.iter().filter(|l| s.row_shown(section, l)) {
            group = group.child(terminal_row(s, listed, section));
            height += TERMINAL_GAP + TERMINAL_ROW;
        }
        list = list.child(group.pb(GROUP_GAP));
        height += GROUP_GAP;
    }
    let mut machines = col()
        .key("machines")
        .px(8.)
        // The last machine sits as far from the panel's foot as Add host does elsewhere.
        .pb(6.)
        .gap(MACHINE_GAP)
        .child(header("machines-header".into(), "Machines"));
    for (index, count) in counts.into_iter().enumerate() {
        machines = machines.child(machine_row(s, index, count));
    }
    (list, height, machines)
}

/// A section's name in the sidebar's group label style.
fn header(key: String, label: &str) -> El {
    header_row(key).child(group_label(label).grow(1.).shrink())
}

/// Whether a section that folds, Running or Background, is open; `None` for the others.
fn unfolded(s: &Workspace, section: Section) -> Option<bool> {
    match section {
        Section::Running => Some(s.settings.running_unfolded),
        Section::Background => Some(s.settings.background_unfolded),
        _ => None,
    }
}

/// The header of a section that folds: a button with a chevron after its name that says
/// which. The choice is saved with the window's settings.
fn fold_header(key: String, section: Section, unfolded: bool) -> El {
    let name = section.label().to_lowercase();
    let action = if unfolded {
        format!("Hide {name} terminals")
    } else {
        format!("Show {name} terminals")
    };
    header_row(key)
        .role("button")
        .label(action)
        .radius(8.)
        .continuous_corners()
        .hover(tint(0.05))
        // Under the pointer the name and chevron take the ink, which reads on the hovered fill
        // in every palette.
        .hover_group()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            let open = if section == Section::Background {
                &mut s.settings.background_unfolded
            } else {
                &mut s.settings.running_unfolded
            };
            *open = !*open;
            s.save();
            tx.blur();
        })
        .child(
            row()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .center_y()
                // No gap: the glyph's own side bearing sets it 6 pt from the capitals.
                .child(
                    group_label(section.label())
                        .shrink()
                        .group_color(rgb(ink())),
                )
                .child(
                    glyph(if unfolded { &CHEVRON } else { &RIGHT }, 13., rgb(muted()))
                        .group_color(rgb(ink())),
                ),
        )
}

fn header_row(key: String) -> El {
    row()
        .key(key)
        .h(HEADER_ROW)
        // Capitals sit high in a box that keeps room for descenders: this centres them.
        .pt(1.)
        .px(10.)
        .gap(SLOT_GAP)
        .center_y()
}

fn group_label(label: &str) -> El {
    text(label.to_owned())
        .font(label_caps())
        .text_case(rune::TextCase::Uppercase)
        .color(rgb(muted()))
        .truncate()
}

/// A terminal in two lines: its name, with the word its tab shows on the right; then its
/// machine and what its program says. No glyph and no age: the section, the word and the tone
/// say the state, and the section orders by the age. Needs you, Done and Idle rows are
/// bright; the others are quiet, their word too; the terminal on screen is bright on the
/// selected tab's fill.
fn terminal_row(s: &Workspace, listed: &Listed, section: Section) -> El {
    let Listed { host, terminal: t } = listed;
    let host = *host;
    let active = s.tab_in_front(host, &t.session, &t.window);
    let lit = active || section.bright();
    let (title, line) = if lit {
        (ink(), muted_on_rail())
    } else {
        (quiet(), quiet())
    };
    let id = format!("{host}:{}", t.window);
    let mut first = row().h(LINE_1).gap(SLOT_GAP).center_y().child(
        text(t.name.clone())
            .key(format!("terminal-name:{id}"))
            .font(if active { medium(12.5) } else { ui(12.5) })
            .color(rgb(title))
            .truncate()
            .help_when_truncated(t.name.clone())
            .grow(1.)
            .min_w(0.),
    );
    if let Some((word, tone)) = &word_under(section, t) {
        first = first.child(
            text(word.to_string())
                .key(format!("terminal-word:{id}"))
                .font(medium(10.5))
                .color(rgb(if lit { *tone } else { quiet() })),
        );
    }
    if t.muted {
        first = first.child(muted_mark(&t.window));
    }
    let machine = &s.settings.hosts[host].label;
    let (said, tag) = said(machine, t, section);
    let second = row().h(13.).center_y().child(
        text(said.clone())
            .key(format!("terminal-line2:{id}"))
            .font(ui(11.))
            .color(rgb(line))
            // Quiet only off the row on screen, whose fill quiet text misses 4.5:1 on.
            .spans(
                tag.filter(|_| !active)
                    .map(|r| Span::new(r.start, r.end).color(rgb(quiet())))
                    .into_iter()
                    .collect::<Vec<_>>(),
            )
            .truncate()
            .help_when_truncated(said)
            .grow(1.)
            .min_w(0.),
    );
    let label = [
        Some(t.name.as_str()),
        Some(machine.as_str()),
        t.folder.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let (session, window) = (t.session.clone(), t.window.clone());
    let (rename_session, rename_window) = (session.clone(), window.clone());
    let (menu_session, menu_window) = (session.clone(), window.clone());
    let mut row = col()
        .key(format!("terminal:{host}:{}:{}", t.session, t.window))
        .role("tab")
        .focus_selected(active)
        .label(if t.muted {
            format!("{label} · Muted")
        } else {
            label
        })
        .h(TERMINAL_ROW)
        .px(10.)
        .pt(9.)
        .gap(3.)
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .pointer_buttons([PointerButton::Middle])
        .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            // Middle-click closes, behind the same confirmation as Close tab.
            if tx.button() == PointerButton::Middle {
                if let Some(target) = s.tab_target(host, &session, &window) {
                    s.perform(Intent::Window(target, TabAction::Close), tx);
                }
            } else {
                s.select_window(host, session.clone(), window.clone(), tx);
                tx.blur();
            }
        })
        .on_double_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            if let Some(target) = s.tab_target(host, &rename_session, &rename_window) {
                s.perform(Intent::Window(target, TabAction::Rename), tx);
            }
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.tab_menu(host, &menu_session, &menu_window, (p.x, p.y))
        })
        .child(first)
        .child(second);
    row = if active {
        row.fill(tint(0.11))
            .border_gradient(1., tint(0.15), tint(0.04))
    } else {
        row.hover(tint(0.05))
    };
    if s.tab_targeted(host, &t.window) {
        row = row.child(target_ring(&t.window, 8.));
    }
    row
}

/// A machine: its kind and name, how many terminals it has, and a plus for a new session
/// there; Retry in the plus's place while it is offline.
fn machine_row(s: &Workspace, index: usize, count: usize) -> El {
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let (tone, icon_tone) = if connected && count > 0 {
        (muted(), muted())
    } else {
        (quiet(), quiet_icon())
    };
    let mut row = row()
        .key(format!("machine:{index}"))
        .h(MACHINE_ROW)
        .pl(10.)
        // The + lines up under the panel header's +.
        .pr(3.)
        .gap(4.)
        .center_y()
        .radius(8.)
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(
            row()
                .key(format!("machine-label:{index}"))
                .role("button")
                .label(config.label.clone())
                .grow(1.)
                .shrink()
                .h_full()
                .gap(SLOT_GAP)
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.activate_host(index, tx);
                    tx.blur();
                })
                .child(el().size(SLOT, SLOT).center().child(glyph(
                    s.host_icon(index),
                    13.,
                    rgb(icon_tone),
                )))
                // The name's capitals centre on its icon, as a terminal's title does.
                .child(
                    text(config.label.clone())
                        .font(ui(12.5))
                        .color(rgb(tone))
                        .truncate()
                        .pt(2.)
                        .grow(1.)
                        .shrink(),
                ),
        );
    if connected && count > 0 {
        row = row.child(
            text(count.to_string())
                .key(format!("machine-count:{index}"))
                .label(format!(
                    "{count} terminal{}",
                    if count == 1 { "" } else { "s" }
                ))
                .font(medium(10.5))
                .color(rgb(quiet()))
                // On the name's baseline.
                .pt(1.),
        );
    }
    if connected {
        let help = format!("New session on {}", config.label);
        row.child(
            el().key(format!("machine-new-session:{index}"))
                .role("button")
                .label(help.clone())
                .help(help)
                .size(22., 22.)
                .center()
                .radius(6.)
                .hover(tint(0.06))
                .press(tint(0.1))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.create_session(index, None, tx);
                    tx.blur();
                })
                .child(glyph(&PLUS, 13., rgb(muted()))),
        )
    } else {
        let status = s.hosts[index].model.status.clone();
        row.child(
            text("Retry")
                .key(format!("retry-host:{index}"))
                .role("button")
                .label(format!("Retry connection to {}", config.label))
                .help(status)
                .font(medium(11.5))
                .color(rgb(accent()))
                .px(6.)
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.send(index, HostCommand::Reconnect);
                    tx.blur();
                }),
        )
    }
}

/// A terminal's second line: its machine; Background, quiet, for a background terminal that
/// sits in another section; then the first line of its program's message, which can run to
/// several lines and whose first says what it is about. Returns the line and its tag's bytes.
fn said(machine: &str, t: &Terminal, section: Section) -> (String, Option<Range<usize>>) {
    let mut line = machine.to_owned();
    let mut tag = None;
    if t.background && section != Section::Background {
        // One quiet unit with the dot before it, so it reads as part of the place.
        let start = line.len();
        line.push_str(" · ");
        line.push_str(Section::Background.label());
        tag = Some(start..line.len());
    }
    if let Some(message) = t.message.as_deref().and_then(|m| m.lines().next()) {
        line.push_str(" · ");
        line.push_str(message);
    }
    (line, tag)
}

/// The word a terminal shows under its section: under Paused, only how far along it got.
fn word_under(section: Section, t: &Terminal) -> Option<(Cow<'static, str>, u32)> {
    match (section, t.progress) {
        (Section::Paused, Some(TerminalProgress::Paused(n))) => {
            n.map(|n| (format!("{n}%").into(), warning()))
        }
        _ => t.word.clone(),
    }
}

impl Workspace {
    /// `session.switch` (Ctrl K): where the sidebar lists terminals by state it finds a
    /// terminal, as the list's find field does; elsewhere it switches session.
    pub fn switch_or_find(&mut self) {
        if self.terminal_list() {
            self.find_terminals();
        } else {
            self.picker(true);
        }
    }

    /// The session button's help: its key only while that key switches session.
    pub fn switch_session_help(&self) -> String {
        if self.terminal_list() {
            "Switch session".into()
        } else {
            self.shortcut_help("Switch session", "session.switch")
        }
    }

    /// The list's find field: every terminal it lists, Running's folded ones too, under the
    /// same sections and in the same order, opening on the terminal on screen.
    pub fn find_terminals(&mut self) {
        self.open_panel(
            PanelKind::Terminals,
            "Find a terminal",
            &[("", "Filter terminals…", "")],
        );
        let on_screen = self.entries().iter().position(|e| match &e.action {
            Intent::ActivityTab(t) => self.host_index(t.host).is_some_and(|host| {
                t.window
                    .as_deref()
                    .is_some_and(|window| self.tab_in_front(host, &t.session, window))
            }),
            _ => false,
        });
        self.select_row(on_screen.unwrap_or(0));
        self.panel.as_mut().unwrap().reveal = true;
    }

    /// The find field's rows, drawn as Activity rows: a terminal matches by its title, its
    /// machine or its program's message.
    pub fn terminal_entries(&self, query: &str) -> Vec<Entry> {
        let now = Instant::now();
        let rows = self
            .terminals_by_state(now)
            .into_iter()
            .flat_map(|(section, rows)| rows.into_iter().map(move |listed| (section, listed)))
            .filter_map(|(section, Listed { host, terminal: t })| {
                let (place, _) = said(&self.settings.hosts[host].label, &t, section);
                let (word, tone) = word_under(section, &t).unzip();
                let id = self.hosts[host].id;
                let mut entry = Entry::new(
                    t.name,
                    word.unwrap_or_default(),
                    section.label(),
                    Intent::ActivityTab(NoteTarget {
                        host: id,
                        session: t.session,
                        window: Some(t.window.clone()),
                    }),
                );
                let key = matching::label_or_fields(query, &mut entry, &place)?;
                entry.id = Some(format!("terminal:{}:{}", id.0, t.window).into());
                entry.activity = Some(Presentation {
                    icon: t.program.icon(),
                    place,
                    tone: tone.unwrap_or_else(muted),
                    elapsed: t.age.map(|age| elapsed(age, t.state.timed(), now)),
                });
                Some((entry, key))
            })
            .collect();
        matching::rank_in_groups(rows)
    }
}

/// A row of the list by state: a host's tab, and the session that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub host: HostId,
    pub session: String,
    pub window: String,
}

impl Row {
    /// The terminal `visit` takes the screen to, when it names one.
    pub(super) fn aimed(visit: &Visit) -> Option<Self> {
        Some(Row {
            host: visit.host,
            session: visit.session.clone(),
            window: visit.window.clone()?,
        })
    }
}

/// The terminal on screen in the list by state, or the one a navigation is taking the screen
/// to, with the list's rows as they last stood around it.
#[derive(Clone, Debug)]
pub struct ScreenTerminal {
    pub at: Row,
    pub rows: Vec<Row>,
}

impl ScreenTerminal {
    /// Where the screen goes when this terminal closes, as a browser's does when its tab
    /// closes: the row below it in the list, else the row above, of those `rows` still lists;
    /// else the list's first row.
    fn next(&self, rows: &[Row]) -> Option<Row> {
        let still = |old: &Row| {
            rows.iter()
                .find(|r| r.host == old.host && r.window == old.window)
        };
        let here = self.rows.iter().position(|r| r == &self.at);
        let (above, below) = match here {
            Some(i) => (&self.rows[..i], &self.rows[i + 1..]),
            None => (&[][..], &[][..]),
        };
        below
            .iter()
            .chain(above.iter().rev())
            .find_map(still)
            .or(rows.first())
            .cloned()
    }
}

impl Workspace {
    /// Whether the list shows `listed` under `section`: every row, except that a folded
    /// section shows only the terminal on screen, so the list never loses it.
    fn row_shown(&self, section: Section, listed: &Listed) -> bool {
        unfolded(self, section) != Some(false)
            || self.tab_in_front(
                listed.host,
                &listed.terminal.session,
                &listed.terminal.window,
            )
    }

    /// `row`'s tab in another session of its host, where a move took it.
    fn moved_to(&self, row: &Row) -> Option<Row> {
        let model = &self.hosts[self.host_index(row.host)?].model;
        let (session, _) = model.views.iter().find(|(session, view)| {
            **session != row.session
                && view
                    .windows
                    .iter()
                    .any(|w| w.window_id.as_deref() == Some(row.window.as_str()))
        })?;
        Some(Row {
            host: row.host,
            session: session.clone(),
            window: row.window.clone(),
        })
    }

    /// Where the screen goes when `at` leaves its place in the list: the row below it, else
    /// the row above.
    pub(super) fn row_after(&self, at: &Row) -> Option<Row> {
        let rows = self.shown_rows(Instant::now());
        let i = rows.iter().position(|r| r == at)?;
        rows.get(i + 1)
            .or_else(|| rows.get(i.checked_sub(1)?))
            .cloned()
    }

    /// The list's rows in the order it shows them.
    pub(super) fn shown_rows(&self, now: Instant) -> Vec<Row> {
        self.terminals_by_state(now)
            .into_iter()
            .flat_map(|(section, rows)| {
                rows.into_iter()
                    .filter(move |l| self.row_shown(section, l))
                    .map(|l| Row {
                        host: self.hosts[l.host].id,
                        session: l.terminal.session,
                        window: l.terminal.window,
                    })
            })
            .collect()
    }

    /// The terminal on screen: the active host's tab in its selected session.
    pub(super) fn row_on_screen(&self) -> Option<Row> {
        let model = self.model();
        let session = model.selected.as_ref().filter(|_| model.connected)?;
        Some(Row {
            host: self.hosts[self.active].id,
            session: session.clone(),
            window: model.active_window_id(session)?.to_owned(),
        })
    }

    /// Whether its host says `row`'s tab is gone: the host was removed, or it is connected and
    /// lists the tab in no session, with the tab's session gone or its layout read. An offline
    /// host, or a layout not read yet, can't say. A tab that moved to another session is there.
    fn row_closed(&self, row: &Row) -> bool {
        let Some(index) = self.host_index(row.host) else {
            return true;
        };
        let model = &self.hosts[index].model;
        let listed = model.views.values().any(|view| {
            view.windows
                .iter()
                .any(|w| w.window_id.as_deref() == Some(row.window.as_str()))
        });
        model.connected
            && !listed
            && (model.views.contains_key(&row.session)
                || !model.sessions.iter().any(|s| s.session_id == row.session))
    }

    /// The person picked what the screen shows: `at`, or nothing yet. A close passes the screen
    /// on from there.
    pub(super) fn aim_screen(&mut self, at: Option<Row>) {
        self.screen_terminal = at.map(|at| ScreenTerminal {
            at,
            rows: self.listed_rows(),
        });
    }

    /// The list's rows while the sidebar lists terminals by state; none otherwise.
    fn listed_rows(&self) -> Vec<Row> {
        if self.terminal_list() {
            self.shown_rows(Instant::now())
        } else {
            Vec::new()
        }
    }

    /// After a host's update. In the list by state, when the person's terminal has closed, by
    /// them, another client or its program, the screen goes to the row below it, else the row
    /// above ([`ScreenTerminal::next`]), wherever that terminal runs, and never rests on the
    /// empty session it leaves. Sessions stay as they are: this closes nothing. Top and Sidebar
    /// only keep track, so switching to By state starts from the terminal on screen.
    pub(super) fn follow_screen(&mut self, tx: &mut Tx) {
        let rows = self.listed_rows();
        // A navigation under way aimed the screen at its terminal.
        let aim = match &self.navigation.pending {
            Some(p) => Row::aimed(&p.visit),
            None => self.row_on_screen(),
        };
        if self.terminal_list()
            && let Some(last) = &self.screen_terminal
            && aim.as_ref() != Some(&last.at)
        {
            let next = self
                .row_closed(&last.at)
                .then(|| last.next(&rows))
                .flatten();
            match next {
                Some(next) if aim.as_ref() != Some(&next) => {
                    if let Some(index) = self.host_index(next.host) {
                        // The navigation aims the screen at it.
                        self.select_window(index, next.session, next.window, tx);
                        return;
                    }
                }
                // Nothing on screen: the person's terminal stays theirs until its host says
                // it closed and the list has a row to go to, or lists it in another session,
                // where it follows it. A navigation refused because its terminal closed can
                // arrive before the layout that shows the close.
                None if aim.is_none() => {
                    if let Some(moved) = self.moved_to(&last.at)
                        && let Some(index) = self.host_index(moved.host)
                    {
                        self.select_window(index, moved.session, moved.window, tx);
                    }
                    return;
                }
                _ => {}
            }
        }
        self.screen_terminal = aim.map(|at| ScreenTerminal { at, rows });
    }
}
