//! The sidebar's list by state (By state tab position): every terminal of every connected
//! host in sections, Needs you, Done, Idle, Paused, Running and Background, each newest change
//! first ([`terminal_rows`](super::terminal_rows) arranges them). Running and Background fold
//! to the terminal on screen. Background holds the terminals of the hosts' background
//! sessions; one of them that needs the person sits in Needs you, tagged Background. Under the
//! list, pinned, the machines with a count and a plus each. The list orders itself, so its rows
//! are not drag handles. Ctrl K finds terminals.
//!
//! Every row follows the list's type standard: three text roles (title 13/18 at 450, or 560
//! while it waits; label 11/14 at 560; meta 11/14 at 450), each string in full, a 16 pt icon on
//! one column and the text on the next.
use super::{
    activity_list::{Presentation, elapsed},
    list_text::{Detail, balanced, detail},
    lucide::{self, SIZE},
    matching,
    notify::NoteTarget,
    panel::{Entry, Intent, PanelKind},
    tabs::{TabAction, muted_mark, target_ring},
    terminal_rows::{self, Group, Helpers, arrange, order},
    terminals::{Listed, Section, Terminal},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use super::{navigation::Visit, workspace::HostId};
use rex_rune::{
    connection::{HostCommand, activity::TerminalProgress},
    ports::HostLocality,
};
use rune::{Cursor, El, Link, LinkPaint, PointerButton, TextStyle, Tx, col, el, row, text};
use std::{borrow::Cow, collections::HashSet, time::Instant};

/// The list's columns in points from the sidebar's edges: a terminal's box stands 6 in from
/// both, its icon at 12 and its text at 36, ending 12 from the right edge. A delegate shown
/// under its agent steps in 24, its icon on its agent's text edge.
const BOX: f32 = 6.;
const ICON: f32 = 12.;
const TEXT: f32 = 36.;
const END: f32 = 12.;
const STEP: f32 = 24.;
/// The sidebar's inset: the list's card stands this far in from the window's edge.
pub const INSET: f32 = 5.;
/// Rows: 6 above and below a terminal's lines, its icon 7 down so it centres on its first
/// line; a section's header 28 tall, a repository's label 20 with its text at the foot.
const PAD: f32 = 6.;
const ICON_TOP: f32 = 7.;
const LINE: f32 = 18.;
const META_LINE: f32 = 14.;
const HEADER: f32 = 28.;
const LABEL: f32 = 20.;
/// Rows stand 2 apart, a group 12 below the one before and a section 24; the row on screen
/// right under a header or a label 8, so its fill keeps the air an unselected title has.
const ROW_GAP: f32 = 2.;
const GROUP_GAP: f32 = 12.;
pub const SECTION_GAP: f32 = 24.;
const ON_SCREEN_GAP: f32 = 8.;
/// How far a row's ink stands inside its box: a terminal's text and a header's icon 6, a
/// label's text and the row on screen's fill none.
const INK_INSET: f32 = 6.;
/// The machines: 30 pt rows, 8 under their hairline.
const MACHINE: f32 = 30.;
const MACHINES_TOP: f32 = 8.;
const RADIUS: f32 = 6.;

/// The type standard's roles.
fn title_role(waits: bool) -> TextStyle {
    TextStyle::new(13., if waits { 560. } else { 450. }).lh(LINE)
}
fn label_role() -> TextStyle {
    medium(11.).lh(META_LINE)
}
fn meta_role() -> TextStyle {
    ui(11.).lh(META_LINE)
}

/// `INK` laid over the sidebar at `a`: a hovered row, the row on screen.
fn ink_fill(a: f32) -> rune::Color {
    rgb(ink()).alpha(a)
}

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

/// A one-point line across the sidebar, at an edge of a scrolling list and above the machines.
/// On a classic palette's card it spans the card.
pub fn hairline() -> El {
    let p = palette();
    let bleed = if p.sidebar == p.ground { 0. } else { INSET };
    el().h(1.)
        .ml(-bleed)
        .mr(-INSET)
        .fill(rgb(list_inks().line))
        .inert()
}

/// A section as the list shows it: the terminals it lists, and how ([`arrange`]).
pub(super) struct Arranged {
    pub section: Section,
    pub rows: Vec<Listed>,
    pub groups: Vec<Group>,
}

/// A section drawn: its column and its height, and where each of its rows ends from its top
/// with how far its ink stands inside that, so a scroll view can end on a whole row whose ink
/// stays clear of its edge.
pub struct Drawn {
    pub section: Section,
    pub el: El,
    pub height: f32,
    pub ends: Vec<(f32, f32)>,
    /// Its last row is the one on screen, whose fill is its own edge.
    pub ends_on_fill: bool,
}

/// The list by state: its sections, and the machines the sidebar pins under them.
pub fn list(s: &Workspace, now: Instant) -> (Vec<Drawn>, El) {
    let width = s.sidebar.width();
    let listed = s.terminals_by_state(now);
    let mut counts = vec![0; s.hosts.len()];
    for listed in listed.iter().flat_map(|(_, rows)| rows) {
        counts[listed.host] += 1;
    }
    let sections = s
        .arrange(listed)
        .into_iter()
        .map(|a| section(s, &a, width))
        .collect();
    let machines = col().key("machines").child(hairline()).child(
        col().pt(MACHINES_TOP).gap(ROW_GAP).children(
            counts
                .into_iter()
                .enumerate()
                .map(|(index, count)| machine_row(s, index, count)),
        ),
    );
    (sections, machines)
}

fn section(s: &Workspace, a: &Arranged, width: f32) -> Drawn {
    let mut column = col()
        .key(format!("terminal-section:{}", key(a.section)))
        .child(header(a.section, unfolded(s, a.section)));
    let mut y = HEADER;
    let mut ends = vec![(y, INK_INSET)];
    let mut ends_on_fill = false;
    for (g, group) in a.groups.iter().enumerate() {
        let mut gap = if g == 0 { ROW_GAP } else { GROUP_GAP };
        if let Some(label) = &group.label {
            column = column.child(group_label(a.section, label).mt(gap));
            y += gap + LABEL;
            ends.push((y, 0.));
            gap = ROW_GAP;
        }
        for (k, entry) in group.entries.iter().enumerate() {
            let listed = &a.rows[entry.index];
            let t = &listed.terminal;
            let on_screen = s.tab_in_front(listed.host, &t.session, &t.window);
            if on_screen && k == 0 {
                gap = ON_SCREEN_GAP;
            }
            let (row, height) = terminal_row(s, listed, a.section, entry, on_screen, width);
            column = column.child(row.mt(gap));
            y += gap + height;
            ends.push((y, if on_screen { 0. } else { INK_INSET }));
            ends_on_fill = on_screen;
            gap = ROW_GAP;
        }
    }
    Drawn {
        section: a.section,
        el: column,
        height: y,
        ends,
        ends_on_fill,
    }
}

/// Whether a section that folds, Running or Background, is open; `None` for the others.
pub(super) fn unfolded(s: &Workspace, section: Section) -> Option<bool> {
    match section {
        Section::Running => Some(s.settings.running_unfolded),
        Section::Background => Some(s.settings.background_unfolded),
        _ => None,
    }
}

/// A section's header: its state's icon in its state's colour and its name, in sentence case.
/// Needs you's name is amber. A section that folds, Running or Background, is a button with a
/// chevron on the machines' plus column, pointing right while it is folded and down while it
/// is open; the choice is saved with the window's settings.
fn header(section: Section, unfolded: Option<bool>) -> El {
    let l = list_inks();
    let (icon, tone) = match section {
        Section::NeedsYou => (&lucide::WAITS, l.waits),
        Section::Done => (&lucide::DONE, tone(l.done)),
        Section::Idle => (&lucide::IDLE, l.rest),
        Section::Paused => (&lucide::PAUSED, l.rest),
        Section::Running => (&lucide::RUNS, l.runs),
        Section::Background => (&lucide::BACKGROUND, l.rest),
    };
    let name = if section == Section::NeedsYou {
        l.amber
    } else {
        l.soft
    };
    let key = format!("terminal-section-header:{}", key(section));
    let head = row()
        .key(key.clone())
        .h(HEADER)
        .mx(BOX - INSET)
        .pl(ICON - BOX)
        .pr(END - BOX)
        .gap(TEXT - ICON - SIZE)
        .center_y()
        .child(if unfolded.is_some() {
            glyph(icon, SIZE, rgb(tone.rail)).group_color(rgb(tone.hover))
        } else {
            glyph(icon, SIZE, rgb(tone.rail))
        })
        .child(
            text(section.label().to_owned())
                .font(label_role())
                .color(rgb(name))
                .truncate()
                .grow(1.),
        );
    let Some(unfolded) = unfolded else {
        return head;
    };
    let name = section.label().to_lowercase();
    let action = if unfolded {
        format!("Hide {name} terminals")
    } else {
        format!("Show {name} terminals")
    };
    head.role("button")
        .label(action)
        .radius(RADIUS)
        .hover(ink_fill(LIST_HOVER))
        .hover_group_pointer()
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
                tx.scroll_center_in("sidebar-list", key.clone());
            }
        })
        .child(glyph(
            if unfolded {
                &lucide::UNFOLDED
            } else {
                &lucide::FOLDED
            },
            SIZE,
            rgb(l.quiet),
        ))
}

/// One colour everywhere: an icon no fill under it pushes.
fn tone(c: u32) -> Tone {
    Tone {
        rail: c,
        hover: c,
        on_screen: c,
    }
}

/// A repository's label over its terminals, its text at the row's foot on the text column.
fn group_label(section: Section, name: &str) -> El {
    col()
        .key(format!("terminal-repo:{}:{name}", key(section)))
        .h(LABEL)
        .justify_end()
        .pl(TEXT - INSET)
        .pr(END - INSET)
        .child(
            text(name.to_owned())
                .font(label_role())
                .color(rgb(list_inks().soft))
                .truncate(),
        )
}

/// What a terminal runs, by its icon: Claude Code's asterisk, agy's sparkle, Codex's hexagon,
/// and a shell's prompt for anything else.
fn agent_icon(t: &Terminal) -> &'static rune::Icon {
    match t.program.icon().slug {
        "claude-code" => &lucide::CLAUDE,
        "antigravity" => &lucide::AGY,
        "codex" => &lucide::CODEX,
        _ => &lucide::SHELL,
    }
}

/// A terminal: its agent's icon, its title in full in even lines, under Needs you its
/// question, and its detail line: the model its agent runs on, or its program, its machine,
/// its delegates and its repository where no label names it. The icon is amber while it
/// waits, blue while it runs, and quiet otherwise. Waiting titles and the one on screen are
/// in strong ink, the others soft; the row on screen has `INK`'s fill.
fn terminal_row(
    s: &Workspace,
    listed: &Listed,
    section: Section,
    entry: &terminal_rows::Entry,
    active: bool,
    width: f32,
) -> (El, f32) {
    let Listed { host, terminal: t } = listed;
    let host = *host;
    let l = list_inks();
    let waits = section == Section::NeedsYou;
    let (title_ink, question_ink, meta_ink) = match (active, waits) {
        (true, true) => (
            l.waiting_on_screen,
            l.question_on_screen,
            l.detail_on_screen,
        ),
        (true, false) => (l.strong_on_screen, l.question_on_screen, l.detail_on_screen),
        (false, true) => (l.strong, l.soft, l.quiet),
        (false, false) => (l.soft, l.soft, l.quiet),
    };
    let icon_tone = match section {
        Section::NeedsYou => l.waits,
        Section::Running => l.runs,
        _ => l.rest,
    };
    let step = if entry.delegate { STEP } else { 0. };
    // A muted terminal keeps room for its mark at the title's end.
    let mark = if t.muted { SIZE + 4. } else { 0. };
    let room = width - TEXT - END - step - mark;
    let machine = &s.settings.hosts[host].label;
    // The model its agent runs on, else the program in front by its own name (a login shell's
    // leading dash dropped), else a shell's.
    let runs_on = t
        .facts
        .model
        .clone()
        .or_else(|| {
            let name = t.program.name.as_deref()?.trim_start_matches('-');
            (!name.is_empty()).then(|| name.to_owned())
        })
        .unwrap_or_else(|| "shell".to_owned());
    let (said, link) = detail(Detail {
        background: t.background && section != Section::Background,
        runs_on: &runs_on,
        machine,
        delegates: entry.helpers,
        repo: entry.repo.as_deref(),
    });
    let id = format!("{host}:{}", t.window);
    let (title_at, title_lines) = balanced(&t.name, title_role(waits), room);
    let question = waits
        .then(|| t.message.as_deref().and_then(|m| m.lines().next()))
        .flatten()
        .map(|q| (q, balanced(q, title_role(false), room)));
    let meta_lines = (rune::text::measure_with(
        &said,
        &[],
        meta_role(),
        Some(room),
        rune::text::RichLayoutOptions::new().wrap_anywhere(),
    )
    .1 / META_LINE)
        .round()
        .max(1.);
    let lines = title_lines + question.as_ref().map_or(0, |(_, (_, n))| *n);
    let height = 2. * PAD + LINE * lines as f32 + META_LINE * meta_lines;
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
    let icon = glyph(
        agent_icon(t),
        SIZE,
        rgb(if active {
            icon_tone.on_screen
        } else {
            icon_tone.rail
        }),
    )
    .absolute(ICON - BOX + step, ICON_TOP);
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
        .mx(BOX - INSET)
        .py(PAD)
        .pl(TEXT - BOX + step)
        .pr(END - BOX + mark)
        .radius(RADIUS)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .pointer_buttons([PointerButton::Middle])
        .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            if tx.button() == PointerButton::Middle {
                close_tab(s, host, &session, &window, tx);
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
        .child(if active {
            icon
        } else {
            icon.group_color(rgb(icon_tone.hover))
        })
        .child(
            text(t.name.clone())
                .key(format!("terminal-name:{id}"))
                .font(title_role(waits))
                .color(rgb(title_ink))
                .wrap_anywhere()
                .max_w(title_at),
        );
    if let Some((question, (at, _))) = question {
        row = row.child(
            text(question.to_owned())
                .key(format!("terminal-question:{id}"))
                .font(title_role(false))
                .color(rgb(question_ink))
                .wrap_anywhere()
                .max_w(at),
        );
    }
    let mut meta = text(said)
        .key(format!("terminal-detail:{id}"))
        .font(meta_role())
        .color(rgb(meta_ink))
        .wrap_anywhere();
    if let Some(range) = link {
        meta = delegates_link(meta, listed, range, entry.helpers, meta_ink);
    }
    row = row.child(meta);
    if t.muted {
        row = row.child(
            muted_mark(&t.window)
                .pin(None, Some(PAD + 2.), Some(END - BOX), None)
                .size(SIZE, SIZE)
                .center(),
        );
    }
    row = if active {
        row.fill(ink_fill(l.on_screen))
    } else {
        row.hover(ink_fill(LIST_HOVER)).hover_group_pointer()
    };
    if s.tab_targeted(host, &t.window) {
        row = row.child(target_ring(&t.window, RADIUS));
    }
    (row, height)
}

/// The count of an agent's delegates on its detail line, which lists them under it; once
/// open, it folds them again.
fn delegates_link(
    meta: El,
    listed: &Listed,
    range: std::ops::Range<usize>,
    helpers: Helpers,
    tone: u32,
) -> El {
    let them = match helpers {
        Helpers::Folded(1) | Helpers::Open(1) | Helpers::More(1) => "the terminal",
        _ => "the terminals",
    };
    let action = if matches!(helpers, Helpers::Open(_)) {
        format!("Fold {them} it opened")
    } else {
        format!("Show {them} it opened")
    };
    let (session, window) = (
        listed.terminal.session.clone(),
        listed.terminal.window.clone(),
    );
    let host = listed.host;
    meta.link(
        Link::new(range, "delegates")
            .role("button")
            .label(action.clone())
            .help(action)
            .hover(LinkPaint::new().underline(rgb(tone))),
    )
    .on_link(move |s: &mut Workspace, _, tx| {
        // A middle click closes the terminal, as anywhere else on its row.
        if tx.button() == PointerButton::Middle {
            close_tab(s, host, &session, &window, tx);
            return;
        }
        let id = (s.hosts[host].id, window.clone());
        if !s.helpers_open.remove(&id) {
            s.helpers_open.insert(id);
        }
        s.relist();
    })
}

/// Closes a terminal's tab, behind the same confirmation as Close tab: a middle click on its
/// row.
fn close_tab(s: &mut Workspace, host: usize, session: &str, window: &str, tx: &mut Tx) {
    if let Some(target) = s.tab_target(host, session, window) {
        s.perform(Intent::Window(target, TabAction::Close), tx);
    }
}

/// A machine: its icon (a monitor for this one, on a local socket, a server for the others),
/// its name, how many terminals it has, and a plus for a new session there on the column of
/// Running's chevron; Retry in the plus's place while it is offline.
fn machine_row(s: &Workspace, index: usize, count: usize) -> El {
    let l = list_inks();
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let icon = if HostLocality::from_endpoint(&config.endpoint) == HostLocality::Local {
        &lucide::MONITOR
    } else {
        &lucide::SERVER
    };
    let row = row()
        .key(format!("machine:{index}"))
        .h(MACHINE)
        .mx(BOX - INSET)
        .pl(TEXT - BOX)
        .pr(if connected { TEXT - BOX } else { END - BOX })
        .gap(TEXT - ICON - SIZE)
        .center_y()
        .radius(RADIUS)
        .hover(ink_fill(LIST_HOVER))
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(glyph(icon, SIZE, rgb(l.quiet)).absolute(ICON - BOX, ICON_TOP))
        .child(
            row()
                .key(format!("machine-label:{index}"))
                .role("button")
                .label(config.label.clone())
                .grow(1.)
                .shrink()
                .h_full()
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.activate_host(index, tx);
                    tx.blur();
                })
                .child(
                    text(config.label.clone())
                        .font(title_role(false))
                        .color(rgb(if connected { l.soft } else { l.quiet }))
                        .truncate()
                        .grow(1.)
                        .shrink(),
                ),
        );
    if connected {
        let help = format!("New session on {}", config.label);
        row.child(
            text(count.to_string())
                .key(format!("machine-count:{index}"))
                .label(format!(
                    "{count} terminal{}",
                    if count == 1 { "" } else { "s" }
                ))
                .font(meta_role().features("'tnum' 1"))
                .color(rgb(l.quiet)),
        )
        .child(
            el().key(format!("machine-new-session:{index}"))
                .role("button")
                .label(help.clone())
                .help(help)
                // The plus on the column of Running's chevron, its box the row's height.
                .pin(None, Some(0.), Some(0.), Some(0.))
                .w(2. * (END - BOX) + SIZE)
                .center()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.create_session(index, None, tx);
                    tx.blur();
                })
                .child(glyph(&lucide::PLUS, SIZE, rgb(l.quiet))),
        )
    } else {
        let status = s.hosts[index].model.status.clone();
        row.child(
            text("Retry")
                .key(format!("retry-host:{index}"))
                .role("button")
                .label(format!("Retry connection to {}", config.label))
                .help(status)
                .font(label_role())
                .color(rgb(accent()))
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
                let groups = arrange(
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
                    groups,
                }
            })
            .collect()
    }

    /// The list's rows in the order it shows them; folded helpers are not among them.
    pub(super) fn shown_rows(&self, now: Instant) -> Vec<Row> {
        self.arrange(self.terminals_by_state(now))
            .into_iter()
            .flat_map(|a| {
                order(&a.groups)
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
