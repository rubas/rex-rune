//! The sidebar's list by state (By state tab position): every terminal of every connected
//! host in sections, Needs you, Done, Idle, Paused, Running and Background, each newest change
//! first and a line a terminal ([`terminal_rows`](super::terminal_rows) arranges them).
//! Running and Background fold to the terminal on screen. Background holds the terminals of the
//! hosts' background sessions; one of them that needs the person sits in Needs you, tagged
//! Background. Under the list, pinned, the machines with a count and a plus each. The list
//! orders itself, so its rows are not drag handles. Ctrl K finds terminals.
use super::{
    activity_list::{Presentation, elapsed},
    matching,
    notify::NoteTarget,
    panel::{Entry, Intent, PanelKind},
    tabs::{TabAction, muted_mark, target_ring},
    terminal_rows::{self, Helpers, Part, arrange, order},
    terminals::{Listed, Section, Terminal},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use super::{navigation::Visit, workspace::HostId};
use rex_rune::connection::{HostCommand, activity::TerminalProgress};
use rune::{Cursor, El, PointerButton, TextStyle, Tx, col, el, row, text};
use std::{borrow::Cow, collections::HashSet, time::Instant};

/// The list's geometry in points. A terminal is a 24 pt row, 2 pt from the next, with its
/// title's baseline 17 pt below its top; a question adds 16 pt lines under it. Text starts
/// 10 pt into a row, and each step in (under a repository's name, under an agent) is 12 pt.
const ROW: f32 = 24.;
const ROW_GAP: f32 = 2.;
const SECTION_GAP: f32 = 16.;
const PAD: f32 = 10.;
const STEP: f32 = 12.;
const DETAIL_GAP: f32 = 8.;
/// The most of a row its model and machine take.
const DETAIL_SHARE: f32 = 0.6;
/// From a title to the repository or count after it.
const AFTER_TITLE: f32 = 6.;
const QUESTION_LINE: f32 = 16.;
/// A repository's name: a 16 pt row with its baseline at 13, 14 pt under the row before it
/// (7 under its section's name) and 10 over the row after its group.
const REPO_LABEL: f32 = 16.;
const REPO_ABOVE: f32 = 12.;
const REPO_FIRST: f32 = 5.;
const REPO_AFTER_REPO: f32 = 4.;
const REPO_BELOW: f32 = 8.;
/// The sidebar's inset and the list's gutters, as wide and as narrow (under 240 pt).
pub const INSET: f32 = 5.;
const GUTTER: f32 = 8.;
const NARROW_GUTTER: f32 = 3.;
const NARROW: f32 = 240.;
/// A row's trailing control: centred 14 pt in from the row's end.
const END_BOX: f32 = 22.;

fn key(section: Section) -> &'static str {
    match section {
        Section::NeedsYou => "needs-you",
        Section::Idle => "idle",
        Section::Running => "running",
        Section::Background => "background",
        Section::Paused => "paused",
        Section::Done => "done",
    }
}

/// The list's gutter at the sidebar's width.
pub fn gutter(width: f32) -> f32 {
    if width < NARROW {
        NARROW_GUTTER
    } else {
        GUTTER
    }
}

/// A section as the list shows it: the terminals it lists, and how ([`arrange`]).
pub(super) struct Arranged {
    pub section: Section,
    pub rows: Vec<Listed>,
    pub parts: Vec<Part>,
}

/// A section drawn: its column, its height with the gap under it, and where each of its lines
/// ends, from its top, so a scroll view can end on a whole line.
pub struct Drawn {
    pub section: Section,
    pub el: El,
    pub height: f32,
    pub ends: Vec<f32>,
}

/// The list by state: its sections, and the machines the sidebar pins under them.
pub fn list(s: &Workspace, now: Instant) -> (Vec<Drawn>, El) {
    let width = s.sidebar.width();
    let inner = width - 2. * INSET - 2. * gutter(width);
    let listed = s.terminals_by_state(now);
    let mut counts = vec![0; s.hosts.len()];
    for listed in listed.iter().flat_map(|(_, rows)| rows) {
        counts[listed.host] += 1;
    }
    // The machine most terminals run on goes unnamed on the rows; the rows name the others.
    let main = (0..counts.len()).rev().max_by_key(|&h| counts[h]);
    let sections = s
        .arrange(listed)
        .into_iter()
        .map(|a| section(s, &a, main, inner))
        .collect();
    let mut machines = col()
        .key("machines")
        .px(gutter(width))
        .pb(8.)
        .gap(ROW_GAP)
        .child(header("machines-header".into(), "Machines", quiet()));
    for (index, count) in counts.into_iter().enumerate() {
        machines = machines.child(machine_row(s, index, count));
    }
    (sections, machines)
}

fn section(s: &Workspace, a: &Arranged, main: Option<usize>, inner: f32) -> Drawn {
    let header_key = format!("terminal-section-header:{}", key(a.section));
    let mut group = col()
        .key(format!("terminal-section:{}", key(a.section)))
        .gap(ROW_GAP)
        .pb(SECTION_GAP)
        .child(match a.section {
            Section::Running | Section::Background => {
                fold_header(header_key, a.section, unfolded(s, a.section) == Some(true))
            }
            Section::NeedsYou => header(header_key, a.section.label(), warning_on_rail()),
            _ => header(header_key, a.section.label(), quiet()),
        });
    let mut y = ROW;
    let mut ends = vec![y];
    let last = a.parts.len().saturating_sub(1);
    for (i, part) in a.parts.iter().enumerate() {
        y += ROW_GAP;
        match part {
            Part::Alone(entries) => {
                for (k, entry) in entries.iter().enumerate() {
                    if k > 0 {
                        y += ROW_GAP;
                    }
                    let (row, height) =
                        terminal_row(s, &a.rows[entry.index], a.section, entry, main, inner);
                    group = group.child(row);
                    y += height;
                    ends.push(y);
                }
            }
            Part::Repo { name, entries } => {
                let above = match i.checked_sub(1).map(|p| &a.parts[p]) {
                    None => REPO_FIRST,
                    Some(Part::Repo { .. }) => REPO_AFTER_REPO,
                    Some(Part::Alone(_)) => REPO_ABOVE,
                };
                let below = if i == last { 0. } else { REPO_BELOW };
                let mut repo = col()
                    .key(format!("terminal-repo:{}:{name}", key(a.section)))
                    .gap(ROW_GAP)
                    .mt(above)
                    .mb(below)
                    .child(repo_label(name));
                y += above + REPO_LABEL;
                ends.push(y);
                for entry in entries {
                    let (row, height) =
                        terminal_row(s, &a.rows[entry.index], a.section, entry, main, inner);
                    repo = repo.child(row);
                    y += ROW_GAP + height;
                    ends.push(y);
                }
                y += below;
                group = group.child(repo);
            }
        }
    }
    Drawn {
        section: a.section,
        el: group,
        height: y + SECTION_GAP,
        ends,
    }
}

/// A section's name in small capitals, on the rows' text edge.
fn header(key: String, label: &str, tone: u32) -> El {
    header_row(key).child(
        text(label.to_owned())
            .font(section_caps())
            .text_case(rune::TextCase::Uppercase)
            .color(rgb(tone))
            .truncate()
            .grow(1.),
    )
}

/// Whether a section that folds, Running or Background, is open; `None` for the others.
pub(super) fn unfolded(s: &Workspace, section: Section) -> Option<bool> {
    match section {
        Section::Running => Some(s.settings.running_unfolded),
        Section::Background => Some(s.settings.background_unfolded),
        _ => None,
    }
}

/// The header of a section that folds, Running or Background: a button with a chevron at the
/// row's end that points right while it is folded and down while it is open. The choice is
/// saved with the window's settings.
fn fold_header(key: String, section: Section, unfolded: bool) -> El {
    let name = section.label().to_lowercase();
    let action = if unfolded {
        format!("Hide {name} terminals")
    } else {
        format!("Show {name} terminals")
    };
    let reveal = key.clone();
    header(key, section.label(), quiet())
        .role("button")
        .label(action)
        .radius(8.)
        .continuous_corners()
        .hover(tint(0.05))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            let open = if section == Section::Background {
                &mut s.settings.background_unfolded
            } else {
                &mut s.settings.running_unfolded
            };
            *open = !*open;
            let opened = *open;
            s.save();
            s.relist();
            tx.blur();
            // Opened from its pinned place, it joins the scrolling sections at their end: its
            // header comes to the middle, with its first rows under it, or the list's end
            // shows when the section is shorter than that.
            if opened {
                tx.scroll_center_in("sidebar-list", reveal.clone());
            }
        })
        .child(end_box(glyph(
            if unfolded { &DOWN } else { &RIGHT },
            14.,
            rgb(muted_on_rail()),
        )))
}

fn header_row(key: String) -> El {
    row()
        .key(key)
        .h(ROW)
        // Capitals sit high in a box that keeps room for descenders: a point lower puts a
        // label as close to its first row as two rows are.
        .pt(2.)
        .px(PAD)
        .gap(DETAIL_GAP)
        .center_y()
}

/// A row's trailing control box, centred on the rows' trailing axis.
fn end_box(child: El) -> El {
    el().size(END_BOX, END_BOX)
        .mr(3. - PAD)
        .center()
        .child(child)
}

/// A repository's name over its terminals.
fn repo_label(name: &str) -> El {
    row().h(REPO_LABEL).px(PAD).pt(2.).center_y().child(
        text(name.to_owned())
            .font(medium(11.))
            .color(rgb(quiet()))
            .truncate()
            .grow(1.),
    )
}

/// A terminal in one line: its title, with its repository or its folded helpers after it, and
/// at the row's end the model its agent runs on and the machine, unless that is the main one
/// (`main`) or the title names it. Under Needs you, its question follows in up to two lines.
/// Waiting titles and the one on screen are in `INK`, medium; the others a step softer. The
/// row on screen has the selected tab's fill.
fn terminal_row(
    s: &Workspace,
    listed: &Listed,
    section: Section,
    entry: &terminal_rows::Entry,
    main: Option<usize>,
    inner: f32,
) -> (El, f32) {
    let Listed { host, terminal: t } = listed;
    let host = *host;
    let active = s.tab_in_front(host, &t.session, &t.window);
    let strong = active || section == Section::NeedsYou;
    let (title_ink, quiet_ink) = if active {
        (ink(), muted_on_rail())
    } else if strong {
        (ink(), quiet())
    } else {
        (soft_ink(), quiet())
    };
    let title_font = if strong { medium(12.5) } else { ui(12.5) };
    let small = ui(11.);
    let width = |text: &str, style| rune::text::measure(text, &[], style, None).0;
    let machine = &s.settings.hosts[host].label;
    let named = t
        .name
        .to_lowercase()
        .contains(&format!("@{}:", machine.to_lowercase()));
    let detail = [
        // A background terminal that needs the person says where it comes from, first, so a
        // long machine name gives way before it.
        (t.background && section != Section::Background).then_some(Section::Background.label()),
        t.facts.model.as_deref(),
        (Some(host) != main && !named).then_some(machine.as_str()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let id = format!("{host}:{}", t.window);
    let room = inner - 2. * PAD - f32::from(entry.depth) * STEP;
    // A long machine name is cut before it crowds out the title.
    let detail_room = (DETAIL_SHARE * room).round();
    let line = room
        - if detail.is_empty() {
            0.
        } else {
            width(&detail, small).min(detail_room) + DETAIL_GAP
        };
    let title_width = width(&t.name, title_font);
    let count = match entry.helpers {
        Helpers::None => None,
        Helpers::Folded(n) => Some(format!("+{n}")),
        Helpers::Open(n) => Some(format!("\u{2212}{n}")),
    };
    let after = count.as_ref().map_or(0., |c| width(c, small) + AFTER_TITLE);
    // A repository shows only beside a whole title.
    let suffix = entry.suffix.as_ref().filter(|repo| {
        let w = width(repo, small);
        title_width + AFTER_TITLE + w <= line && w <= 0.4 * room
    });
    let detail_cut = (width(&detail, small) > detail_room).then(|| detail.clone());
    let hidden = title_width > line - after
        || entry.suffix.is_some() != suffix.is_some()
        || detail_cut.is_some();
    let mut head = row().grow(1.).min_w(0.).gap(AFTER_TITLE).center_y().child(
        text(t.name.clone())
            .key(format!("terminal-name:{id}"))
            .font(title_font)
            .color(rgb(title_ink))
            .truncate(),
    );
    if let Some(repo) = suffix {
        head = head.child(
            text(repo.clone())
                .key(format!("terminal-repo:{id}"))
                .font(small)
                .color(rgb(quiet_ink))
                .pt(1.),
        );
    }
    if let Some(count) = count {
        head = head.child(helpers_toggle(listed, &id, count, entry.helpers, quiet_ink));
    }
    // A point under the line's middle puts the title's baseline 17 pt below the row's top.
    let mut first = row().h(ROW).pt(2.).gap(DETAIL_GAP).center_y().child(head);
    if t.muted {
        first = first.child(muted_mark(&t.window));
    }
    if !detail.is_empty() {
        first = first.child(
            text(detail)
                .key(format!("terminal-detail:{id}"))
                .font(small)
                .color(rgb(quiet_ink))
                .truncate()
                .max_w(detail_room)
                .pt(1.),
        );
    }
    let question = (section == Section::NeedsYou)
        .then(|| t.message.as_deref().and_then(|m| m.lines().next()))
        .flatten()
        .map(|q| balanced(q, room, small));
    let height = ROW
        + question
            .as_ref()
            .map_or(0., |(_, lines)| *lines as f32 * QUESTION_LINE);
    let repo = t.facts.repo.as_deref();
    let label = [
        Some(t.name.as_str()),
        repo,
        t.facts.model.as_deref(),
        Some(machine.as_str()),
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
        .h(height)
        .pl(PAD + f32::from(entry.depth) * STEP)
        .pr(PAD)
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
        .child(first);
    if hidden {
        let parts = [Some(t.name.as_str()), repo, detail_cut.as_deref()];
        row = row.help(parts.into_iter().flatten().collect::<Vec<_>>().join(" · "));
    }
    if let Some((question, _)) = question {
        row = row.child(
            text(question)
                .key(format!("terminal-question:{id}"))
                .font(small.lh(QUESTION_LINE))
                .color(rgb(ink()))
                .wrap()
                .max_lines(2)
                // The question's first baseline sits 16 pt under the title's.
                .mt(-3.),
        );
    }
    row = if active {
        row.fill(tint(if palette().dark { 0.11 } else { 0.08 }))
    } else {
        row.hover(tint(0.05))
    };
    if s.tab_targeted(host, &t.window) {
        row = row.child(target_ring(&t.window, 8.));
    }
    (row, height)
}

/// An agent's count of the helpers folded into its row, which lists them under it; once open,
/// it folds them again.
fn helpers_toggle(listed: &Listed, id: &str, count: String, helpers: Helpers, tone: u32) -> El {
    let (n, open) = match helpers {
        Helpers::Folded(n) => (n, false),
        Helpers::Open(n) => (n, true),
        Helpers::None => (0, false),
    };
    let them = if n == 1 {
        "the terminal"
    } else {
        "the terminals"
    };
    let action = if open {
        format!("Fold {them} it opened")
    } else {
        format!("Show {them} it opened")
    };
    let window = listed.terminal.window.clone();
    let host = listed.host;
    text(count)
        .key(format!("terminal-helpers:{id}"))
        .role("button")
        .label(action.clone())
        .help(action)
        .font(ui(11.).features("'tnum' 1"))
        .color(rgb(tone))
        .pt(1.)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            let id = (s.hosts[host].id, window.clone());
            if !s.helpers_open.remove(&id) {
                s.helpers_open.insert(id);
            }
            s.relist();
            tx.blur();
        })
}

/// A question in at most two lines of `width`: one where it fits, else two of about equal
/// width, neither holding a single word where another break fits; a longer one is cut at the
/// end of the second. The text, with its break, and how many lines it takes.
fn balanced(question: &str, width: f32, style: TextStyle) -> (String, usize) {
    let measure = |text: &str| rune::text::measure(text, &[], style, None).0;
    if measure(question) <= width {
        return (question.to_owned(), 1);
    }
    let words = |text: &str| text.split_whitespace().count();
    let best = question
        .match_indices(' ')
        .map(|(i, _)| (question[..i].trim_end(), question[i..].trim_start()))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .map(|(a, b)| (a, b, measure(a), measure(b)))
        .filter(|&(_, _, wa, wb)| wa <= width && wb <= width)
        .min_by(|x, y| {
            let lonely = |(a, b, _, _): &(&str, &str, f32, f32)| words(a) < 2 || words(b) < 2;
            (lonely(x), x.2.max(x.3))
                .partial_cmp(&(lonely(y), y.2.max(y.3)))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    match best {
        Some((a, b, _, _)) => (format!("{a}\n{b}"), 2),
        None => (question.to_owned(), 2),
    }
}

/// A machine: its name, how many terminals it has, and a plus for a new session there; Retry
/// in the plus's place while it is offline.
fn machine_row(s: &Workspace, index: usize, count: usize) -> El {
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let tone = if connected { muted_on_rail() } else { quiet() };
    let mut row = row()
        .key(format!("machine:{index}"))
        .h(ROW)
        .px(PAD)
        .gap(DETAIL_GAP)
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
                .pt(2.)
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.activate_host(index, tx);
                    tx.blur();
                })
                .child(
                    text(config.label.clone())
                        .font(ui(12.5))
                        .color(rgb(tone))
                        .truncate()
                        .grow(1.)
                        .shrink(),
                ),
        );
    if connected {
        row = row.child(
            text(count.to_string())
                .key(format!("machine-count:{index}"))
                .label(format!(
                    "{count} terminal{}",
                    if count == 1 { "" } else { "s" }
                ))
                .font(medium(10.5).features("'tnum' 1"))
                .color(rgb(quiet()))
                // On the name's baseline, its digits 4 pt before the plus.
                .pt(3.)
                .mr(-4.),
        );
    }
    if connected {
        let help = format!("New session on {}", config.label);
        row.child(
            end_box(glyph(&PLUS, 13., rgb(muted_on_rail())))
                .key(format!("machine-new-session:{index}"))
                .role("button")
                .label(help.clone())
                .help(help)
                .radius(6.)
                .hover(tint(0.06))
                .press(tint(0.1))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.create_session(index, None, tx);
                    tx.blur();
                }),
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
                .mr(-6.)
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

/// Where a terminal is, for Ctrl K: its machine; Background, for a background terminal that
/// sits in another section; then the first line of its program's message, which can run to
/// several lines and whose first says what it is about.
fn said(machine: &str, t: &Terminal, section: Section) -> String {
    let background =
        (t.background && section != Section::Background).then_some(Section::Background.label());
    let message = t.message.as_deref().and_then(|m| m.lines().next());
    [Some(machine), background, message]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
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
    /// machine or its program's message. Under them, the lines its search found in what the
    /// terminals show ([`text_entries`](Workspace::text_entries)).
    pub fn terminal_entries(&self, query: &str) -> Vec<Entry> {
        let now = Instant::now();
        let listed: Vec<(Section, Listed)> = self
            .terminals_by_state(now)
            .into_iter()
            .flat_map(|(section, rows)| rows.into_iter().map(move |listed| (section, listed)))
            .collect();
        let rows = listed
            .iter()
            .filter_map(|(section, Listed { host, terminal: t })| {
                let (section, host) = (*section, *host);
                let place = said(&self.settings.hosts[host].label, t, section);
                let (word, tone) = word_under(section, t).unzip();
                let id = self.hosts[host].id;
                let mut entry = Entry::new(
                    t.name.clone(),
                    word.unwrap_or_default(),
                    section.label(),
                    Intent::ActivityTab(NoteTarget {
                        host: id,
                        session: t.session.clone(),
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
        let mut entries = matching::rank_in_groups(rows);
        // A terminal whose name matched gets no line of its own; one found by its machine or
        // message still does.
        let named: HashSet<(HostId, &str)> = entries
            .iter()
            .filter(|e| !e.highlights.is_empty())
            .filter_map(|e| match &e.action {
                Intent::ActivityTab(t) => Some((t.host, t.window.as_deref()?)),
                _ => None,
            })
            .collect();
        let rest = listed
            .iter()
            .map(|(_, l)| l)
            .filter(|l| !named.contains(&(self.hosts[l.host].id, l.terminal.window.as_str())));
        let lines = self.text_entries(query, rest);
        entries.extend(lines);
        entries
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

    /// Each section's shown rows of `listed` and how the list arranges them.
    fn arrange(&self, listed: Vec<(Section, Vec<Listed>)>) -> Vec<Arranged> {
        listed
            .into_iter()
            .map(|(section, rows)| {
                let rows: Vec<Listed> = rows
                    .into_iter()
                    .filter(|l| self.row_shown(section, l))
                    .collect();
                let parts = arrange(
                    &rows,
                    section != Section::NeedsYou,
                    |l| self.tab_in_front(l.host, &l.terminal.session, &l.terminal.window),
                    |l| {
                        self.helpers_open
                            .contains(&(self.hosts[l.host].id, l.terminal.window.clone()))
                    },
                );
                Arranged {
                    section,
                    rows,
                    parts,
                }
            })
            .collect()
    }

    /// The list's rows in the order it shows them; folded helpers are not among them.
    pub(super) fn shown_rows(&self, now: Instant) -> Vec<Row> {
        self.arrange(self.terminals_by_state(now))
            .into_iter()
            .flat_map(|a| {
                order(&a.parts)
                    .map(|e| {
                        let l = &a.rows[e.index];
                        Row {
                            host: self.hosts[l.host].id,
                            session: l.terminal.session.clone(),
                            window: l.terminal.window.clone(),
                        }
                    })
                    .collect::<Vec<_>>()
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

    /// The person changed what the list shows: a close passes the screen on along its rows as
    /// they stand now.
    fn relist(&mut self) {
        let rows = self.listed_rows();
        if let Some(screen) = &mut self.screen_terminal {
            screen.rows = rows;
        }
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
