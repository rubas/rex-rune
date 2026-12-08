//! The sidebar's list by state (By state tab position): every terminal of every connected
//! host in sections, Needs you, Done, Idle, Paused, Running and Background, each newest change
//! first ([`terminal_rows`](super::terminal_rows) arranges them). Needs you has no header: its
//! terminals sit in a card at the top. Every other section has a header that folds it to the
//! terminal on screen, and Running and Background start folded. Background holds the terminals
//! of the hosts' background sessions; one of them that needs the person sits in Needs you. Under
//! the list, pinned, the machines with a count and a plus each. The list orders itself, so its
//! rows are not drag handles. Ctrl K finds terminals, and Ctrl 1 to 9 go to the rows the list
//! numbers.
//!
//! Every row follows the list's type standard: two text styles, the title (13/18) and the small
//! style (11/16), both at one weight, in two colours, ink for the titles of Needs you and Done
//! and the grey for the rest. Each string shows in full, but what a terminal says, which shows
//! two lines at most.
use super::{
    activity_list::{Presentation, elapsed},
    list_text::balanced,
    lucide::{self, SIZE},
    matching,
    notify::NoteTarget,
    panel::{Entry, Intent, PanelKind},
    tabs::{TabAction, target_ring},
    terminal_rows::{self, Group, Helpers, arrange, order},
    terminals::{Listed, Section, Terminal},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use super::{navigation::Visit, workspace::HostId};
use rex_rune::connection::{HostCommand, activity::TerminalProgress};
use rune::{
    Cursor, El, InlineBox, InlineIcon, Link, LinkPaint, PointerButton, Span, TextStyle, Tx, col,
    el, rich, row, text,
};
use std::{borrow::Cow, collections::HashSet, time::Instant};

/// The list's columns in points from the sidebar's edges: a terminal's box stands 6 in from
/// both, its text 6 inside that, so text starts 12 from the left edge and ends 12 from the
/// right, where the jump numbers, the chevrons and the pluses end too. A repository's rows, and
/// a delegate under its agent, step 12 in.
const BOX: f32 = 6.;
const TEXT: f32 = 12.;
const STEP: f32 = 12.;
/// The sidebar's inset: the list's card stands this far in from the window's edge.
pub const INSET: f32 = 5.;
/// A terminal's lines: its title on 18 pt lines, then what it says on 16 pt lines 2 under it,
/// 4 inside its box at the top and the foot.
const PAD: f32 = 4.;
const TITLE_LINE: f32 = 18.;
const SMALL_LINE: f32 = 16.;
const SAID_TOP: f32 = 2.;
/// What a terminal says shows this many lines at most, the first after its machine's icon.
const SAID_LINES: usize = 2;
const MACHINE_ICON: f32 = 12.;
const MACHINE_ICON_GAP: f32 = 4.;
/// The jump number's column, 8 after its title.
const JUMP: f32 = 16.;
const JUMP_GAP: f32 = 8.;
/// Inter's ascent and descent in ems: a line's baseline stands half its height and half their
/// difference times the size below its top.
const ASCENT: f32 = 0.96875;
const DESCENT: f32 = 0.2421875;
/// A section's header is 28 tall; above every one but the first, 24 of air and a hairline 7
/// over it. A repository's label is one small line.
pub const HEADER: f32 = 28.;
pub const SECTION_GAP: f32 = 24.;
pub const HEADER_TOP: f32 = 7.;
/// A section's first repository label sits 2 under its header and every next group 16 under
/// the one before. A row's fill, hovered or on screen, keeps 4 clear of a header or a label over
/// it: a section's first row stands 4 under its header, and a repository's first row 4 under
/// its label, whichever row is on screen.
const FIRST_GROUP: f32 = 2.;
const GROUP_GAP: f32 = 16.;
const FILL_CLEAR: f32 = 4.;
/// A repository's guide runs down its rows' left, from 3 under their top to 4 over their foot.
const GUIDE_TOP: f32 = 3.;
const GUIDE_BOTTOM: f32 = 4.;
/// Needs you's card: ink at 6% with a 2 pt amber edge down its left.
const EDGE: f32 = 2.;
/// The machines: 28 pt rows 2 apart, 8 under their hairline; each machine's icon 8 down, on
/// its name's cap band.
const MACHINE: f32 = 28.;
const MACHINE_GAP: f32 = 2.;
pub const MACHINES_PAD: f32 = 8.;
const MACHINE_ICON_TOP: f32 = 8.;
const RADIUS: f32 = 6.;

/// The list's two text styles.
fn title_style() -> TextStyle {
    ui(13.).lh(TITLE_LINE)
}
fn small_style() -> TextStyle {
    ui(11.).lh(SMALL_LINE)
}

/// Where a line of `size` set `line` tall has its baseline, from its top.
fn baseline(size: f32, line: f32) -> f32 {
    (line + (ASCENT - DESCENT) * size) / 2.
}

/// `INK` laid over the sidebar at `a`: a hovered row, the row on screen, the card.
fn ink_fill(a: f32) -> rune::Color {
    rgb(ink()).alpha(a)
}

pub fn key(section: Section) -> &'static str {
    match section {
        Section::NeedsYou => "needs-you",
        Section::Idle => "idle",
        Section::Running => "running",
        Section::Background => "background",
        Section::Paused => "paused",
        Section::Done => "done",
    }
}

/// A one-point line across the sidebar: over each section but the first, at the dock and above
/// the machines. On a classic palette's card it spans the card.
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

/// A section drawn: its column, its height, and the height of its tallest row or its header.
pub struct Drawn {
    pub section: Section,
    pub el: El,
    pub height: f32,
    pub tallest: f32,
}

/// The list by state: its sections, and the machines the sidebar pins under them. The rows of
/// the open sections, the card's first, take the numbers 1 to 9 that Ctrl and the digit go to.
pub fn list(s: &Workspace, now: Instant) -> (Vec<Drawn>, El) {
    let width = s.sidebar.width();
    let listed = s.terminals_by_state(now);
    let mut counts = vec![0; s.hosts.len()];
    for listed in listed.iter().flat_map(|(_, rows)| rows) {
        counts[listed.host] += 1;
    }
    let mut numbers = 1..=JUMPS;
    let sections = s
        .arrange(listed)
        .into_iter()
        .map(|a| section(s, &a, width, &mut numbers))
        .collect();
    let machines = col().key("machines").child(hairline()).child(
        col().pt(MACHINES_PAD).gap(MACHINE_GAP).children(
            counts
                .into_iter()
                .enumerate()
                .map(|(index, count)| machine_row(s, index, count)),
        ),
    );
    (sections, machines)
}

/// How many rows take a number: one for each digit Ctrl goes to.
const JUMPS: usize = 9;

fn section(
    s: &Workspace,
    a: &Arranged,
    width: f32,
    numbers: &mut std::ops::RangeInclusive<usize>,
) -> Drawn {
    let open = unfolded(s, a.section);
    let numbered = open != Some(false);
    let card = a.section == Section::NeedsYou;
    let mut body = col();
    let mut height = 0.;
    let mut tallest: f32 = if card { 0. } else { HEADER };
    for (g, group) in a.groups.iter().enumerate() {
        let named = group.label.as_deref();
        // Where a group starts depends on its place alone, never on the row on screen, so
        // selecting a row moves no other.
        let gap = match (card, g, named) {
            (true, ..) => 0.,
            (false, 0, Some(_)) => FIRST_GROUP,
            (false, 0, None) => FILL_CLEAR,
            (false, _, _) => GROUP_GAP,
        };
        let mut rows = col();
        let mut rows_height = 0.;
        for entry in &group.entries {
            let listed = &a.rows[entry.index];
            let t = &listed.terminal;
            let on_screen = s.tab_in_front(listed.host, &t.session, &t.window);
            let number = numbered.then(|| numbers.next()).flatten();
            let place = Place {
                section: a.section,
                step: STEP
                    * (f32::from(u8::from(named.is_some())) + f32::from(u8::from(entry.delegate))),
                indent: if named.is_some() { STEP } else { 0. },
                number,
                on_screen,
            };
            let (row, h) = terminal_row(s, listed, entry, &place, width);
            tallest = tallest.max(h);
            rows = rows.child(row);
            rows_height += h;
        }
        let mut group_el = col().mt(gap).transition(rune::Transition::identity());
        height += gap;
        if let Some(name) = named {
            height += SMALL_LINE + FILL_CLEAR;
            group_el = group_el
                .child(group_label(a.section, name).mb(FILL_CLEAR))
                .child(
                    rows.child(
                        el().pin(
                            Some(TEXT - INSET),
                            Some(GUIDE_TOP),
                            None,
                            Some(GUIDE_BOTTOM),
                        )
                        .w(1.)
                        .fill(rgb(list_inks().line))
                        .inert(),
                    ),
                );
        } else {
            group_el = group_el.child(rows);
        }
        height += rows_height;
        body = body.child(group_el);
    }
    // What a fold or a click changes inside a section lands at once: its rows never cross or
    // fade over each other, and only the section's height glides.
    let column = col()
        .key(format!("terminal-section:{}", key(a.section)))
        .instant_changes();
    let (el, height) = if card {
        let l = list_inks();
        (
            column.child(
                body.key("terminal-card")
                    .mx(BOX - INSET)
                    .radius(RADIUS)
                    .clip_rounded(RADIUS)
                    .fill(ink_fill(LIST_CARD))
                    .child(
                        el().pin(Some(0.), Some(0.), None, Some(0.))
                            .w(EDGE)
                            .fill(rgb(l.amber))
                            .inert(),
                    ),
            ),
            height,
        )
    } else {
        (
            column.child(header(a.section, open)).child(body),
            HEADER + height,
        )
    };
    Drawn {
        section: a.section,
        el,
        height,
        tallest,
    }
}

/// Whether a section is open: every one but Needs you folds, to the terminal on screen.
pub(super) fn unfolded(s: &Workspace, section: Section) -> Option<bool> {
    let set = &s.settings;
    match section {
        Section::NeedsYou => None,
        Section::Done => Some(!set.done_folded),
        Section::Idle => Some(!set.idle_folded),
        Section::Paused => Some(!set.paused_folded),
        Section::Running => Some(set.running_unfolded),
        Section::Background => Some(set.background_unfolded),
    }
}

/// Folds an open section, or opens a folded one; the choice is saved with the window's
/// settings.
fn fold(settings: &mut rex_rune::settings::Settings, section: Section) {
    let flag = match section {
        Section::NeedsYou => return,
        Section::Done => &mut settings.done_folded,
        Section::Idle => &mut settings.idle_folded,
        Section::Paused => &mut settings.paused_folded,
        Section::Running => &mut settings.running_unfolded,
        Section::Background => &mut settings.background_unfolded,
    };
    *flag = !*flag;
}

/// A section's header: its name in the small style and the grey, and a chevron on the right
/// edge, pointing right while it is folded and down while it is open. Pressed, it folds or
/// opens, and stays where it is: nothing above it moves, and the rows under it open or close
/// with one short change of height.
fn header(section: Section, unfolded: Option<bool>) -> El {
    let grey = rgb(list_inks().grey);
    let key = format!("terminal-section-header:{}", key(section));
    let open = unfolded == Some(true);
    let name = section.label().to_lowercase();
    let action = if open {
        format!("Hide {name} terminals")
    } else {
        format!("Show {name} terminals")
    };
    row()
        .key(key.clone())
        .h(HEADER)
        .mx(BOX - INSET)
        .px(TEXT - BOX)
        .gap(TEXT - BOX)
        .center_y()
        .role("button")
        .label(action)
        .radius(RADIUS)
        .hover(ink_fill(LIST_HOVER))
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            fold(&mut s.settings, section);
            s.save();
            s.relist();
            tx.blur();
            tx.keep_on_screen(key.clone());
        })
        .child(
            text(section.label().to_owned())
                .font(small_style())
                .color(grey)
                .truncate()
                .grow(1.),
        )
        .child(glyph(
            if open {
                &lucide::UNFOLDED
            } else {
                &lucide::FOLDED
            },
            SIZE,
            grey,
        ))
}

/// A repository's label over its terminals, in the small style and the grey on the text's
/// left edge.
fn group_label(section: Section, name: &str) -> El {
    col()
        .key(format!("terminal-repo:{}:{name}", key(section)))
        .h(SMALL_LINE)
        .justify_end()
        .px(TEXT - INSET)
        .child(
            text(name.to_owned())
                .font(small_style())
                .color(rgb(list_inks().grey))
                .truncate(),
        )
}

/// Where a terminal's row sits: its section, how far its text steps in and its box with it,
/// its jump number, and whether it is the terminal on screen.
struct Place {
    section: Section,
    step: f32,
    indent: f32,
    number: Option<usize>,
    on_screen: bool,
}

/// What a terminal says on its row: the first line of its program's message (the question of
/// one that waits for the person), else its machine's name.
fn says(t: &Terminal, machine: &str) -> String {
    t.message
        .as_deref()
        .and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or(machine)
        .to_owned()
}

/// The words of `text` that start with a hyphen, as a command's flags do: a line breaks before
/// one, never after its hyphens.
fn flags(text: &str) -> Vec<std::ops::Range<usize>> {
    text.split_whitespace()
        .filter(|w| w.starts_with('-'))
        .map(|w| {
            let start = w.as_ptr() as usize - text.as_ptr() as usize;
            start..start + w.len()
        })
        .collect()
}

/// A terminal: its title, the count of its folded delegates after it, and its jump number on
/// the right edge; under them, on two lines at most, what it says, after its machine's icon.
/// The titles of Needs you and Done, and the title on screen, are in ink; everything else in
/// the grey. The row on screen has `INK`'s fill.
fn terminal_row(
    s: &Workspace,
    listed: &Listed,
    entry: &terminal_rows::Entry,
    place: &Place,
    width: f32,
) -> (El, f32) {
    let Listed { host, terminal: t } = listed;
    let host = *host;
    let l = list_inks();
    let grey = rgb(l.grey);
    let inked = place.on_screen || matches!(place.section, Section::NeedsYou | Section::Done);
    let config = &s.settings.hosts[host];
    let machine = config.label.as_str();
    // The text's room: the box less its padding and its step in.
    let room = width - 2. * TEXT - place.step;
    let title_room = room - place.number.map_or(0., |_| JUMP_GAP + JUMP);
    let count = match entry.helpers {
        Helpers::None => None,
        Helpers::Folded(n) | Helpers::More(n) | Helpers::Open(n) => Some(n),
    };
    let mut title = t.name.clone();
    let mut spans = Vec::new();
    let link = count.map(|n| {
        let start = title.len();
        title.push_str(&format!(" +{n}"));
        spans.push(Span {
            size: Some(11.),
            color: Some(grey),
            ..Span::new(start, title.len())
        });
        start + 1..title.len()
    });
    let muted = t.muted.then_some(MACHINE_ICON_GAP + MACHINE_ICON);
    let (title_at, title_lines) = balanced(
        &title,
        &spans,
        title_style(),
        title_room - muted.unwrap_or(0.),
    );
    let said = says(t, machine);
    let said_lines =
        if MACHINE_ICON + MACHINE_ICON_GAP + rune::text::measure(&said, &[], small_style(), None).0
            <= room
        {
            1
        } else {
            SAID_LINES
        };
    let height =
        2. * PAD + TITLE_LINE * title_lines as f32 + SAID_TOP + SMALL_LINE * said_lines as f32;
    let label = [
        Some(t.name.as_str()),
        t.facts.repo.as_deref(),
        Some(machine),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let id = format!("{host}:{}", t.window);
    let (session, window) = (t.session.clone(), t.window.clone());
    let (rename_session, rename_window) = (session.clone(), window.clone());
    let (menu_session, menu_window) = (session.clone(), window.clone());
    let mut name = rich(title, spans)
        .key(format!("terminal-name:{id}"))
        .font(title_style())
        .color(rgb(if inked { l.ink } else { l.grey }))
        .wrap_anywhere()
        .max_w(title_at + muted.unwrap_or(0.));
    if let (Some(range), Some(n)) = (link, count) {
        name = delegates_link(name, listed, range, n, entry.helpers, grey);
    }
    if let Some(room) = muted {
        let at = t.name.len();
        name = name.inline(
            at,
            InlineBox::new(room, TITLE_LINE),
            el().key(format!("tab-muted:{}", t.window))
                .help("Muted: no activity word or notifications from this tab")
                .pl(MACHINE_ICON_GAP)
                .center_y()
                .child(glyph(&BELL_OFF, MACHINE_ICON, grey)),
        );
    }
    // The title keeps its even lines; the number stays on the right edge.
    let mut first = row()
        .gap(JUMP_GAP)
        .child(col().grow(1.).shrink().min_w(0.).child(name));
    if let Some(n) = place.number {
        first = first.child(
            text(n.to_string())
                .key(format!("terminal-jump:{id}"))
                .font(small_style().features("'tnum' 1"))
                .color(grey)
                .w(JUMP)
                .align(rune::Align::End)
                // On the title's first baseline.
                .mt(baseline(13., TITLE_LINE) - baseline(11., SMALL_LINE)),
        );
    }
    let flags = flags(&said);
    let content = text(said)
        .key(format!("terminal-said:{id}"))
        .no_wrap_ranges(flags)
        .font(small_style())
        .color(grey)
        .wrap_anywhere()
        .max_lines(SAID_LINES)
        .inline_icon(
            0,
            InlineIcon::glyph(lucide::machine(config.icon.as_deref()))
                .size(MACHINE_ICON)
                .gap(MACHINE_ICON_GAP)
                .color(grey),
        )
        .mt(SAID_TOP);
    let mut row = col()
        .key(format!("terminal:{host}:{}:{}", t.session, t.window))
        .role("tab")
        .focus_selected(place.on_screen)
        .label(if t.muted {
            format!("{label} · Muted")
        } else {
            label
        })
        .h(height)
        .ml(if place.section == Section::NeedsYou {
            0.
        } else {
            BOX - INSET + place.indent
        })
        .mr(if place.section == Section::NeedsYou {
            0.
        } else {
            BOX - INSET
        })
        .py(PAD)
        .pl(TEXT - BOX + place.step - place.indent)
        .pr(TEXT - BOX)
        .radius(RADIUS)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .pointer_buttons([PointerButton::Middle])
        .transition(rune::Transition::identity())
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
        .child(first)
        .child(content);
    row = if place.on_screen {
        row.fill(ink_fill(l.on_screen))
    } else {
        row.hover(ink_fill(LIST_HOVER)).hover_group_pointer()
    };
    if s.tab_targeted(host, &t.window) {
        row = row.child(target_ring(&t.window, RADIUS));
    }
    (row, height)
}

/// The count of an agent's folded delegates after its title, which lists them under it; once
/// open, it folds them again. Hovered or focused, it only underlines.
fn delegates_link(
    name: El,
    listed: &Listed,
    range: std::ops::Range<usize>,
    count: usize,
    helpers: Helpers,
    grey: rune::Color,
) -> El {
    let them = if count == 1 {
        "the terminal"
    } else {
        "the terminals"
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
    name.link(
        Link::new(range, "delegates")
            .role("button")
            .label(action.clone())
            .help(action)
            .hover(LinkPaint::new().underline(grey)),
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

/// A machine, in the small style and the grey: its icon from its settings and its name, as a
/// row's content line starts, how many terminals it has, and a plus for a new session there on
/// the right edge; Retry in the count's and the plus's place while it is offline.
fn machine_row(s: &Workspace, index: usize, count: usize) -> El {
    let l = list_inks();
    let grey = rgb(l.grey);
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let icon = lucide::machine(config.icon.as_deref());
    let row = row()
        .key(format!("machine:{index}"))
        .h(MACHINE)
        .mx(BOX - INSET)
        .pl(TEXT - BOX + MACHINE_ICON + MACHINE_ICON_GAP)
        .pr(if connected {
            TEXT - BOX + SIZE + JUMP_GAP
        } else {
            TEXT - BOX
        })
        .gap(JUMP_GAP)
        .center_y()
        .radius(RADIUS)
        .hover(ink_fill(LIST_HOVER))
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(glyph(icon, MACHINE_ICON, grey).absolute(TEXT - BOX, MACHINE_ICON_TOP))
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
                        .font(small_style())
                        .color(grey)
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
                .font(small_style().features("'tnum' 1"))
                .color(grey),
        )
        .child(
            el().key(format!("machine-new-session:{index}"))
                .role("button")
                .label(help.clone())
                .help(help)
                // The plus ends its ink on the right edge, its box the row's height.
                .pin(None, Some(0.), Some(0.), Some(0.))
                .w(2. * (TEXT - BOX) + SIZE)
                .center()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.create_session(index, None, tx);
                    tx.blur();
                })
                .child(glyph(&lucide::PLUS, SIZE, grey)),
        )
    } else {
        let status = s.hosts[index].model.status.clone();
        row.child(
            text("Retry")
                .key(format!("retry-host:{index}"))
                .role("button")
                .label(format!("Retry connection to {}", config.label))
                .help(status)
                .font(small_style())
                .color(grey)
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

    /// A section's rows in the order the list shows them.
    fn rows_of<'a>(&'a self, a: &'a Arranged) -> impl Iterator<Item = Row> + 'a {
        order(&a.groups).map(|e| {
            let l = &a.rows[e.index];
            Row {
                host: self.hosts[l.host].id,
                session: l.terminal.session.clone(),
                window: l.terminal.window.clone(),
            }
        })
    }

    /// The list's rows in the order it shows them; folded helpers are not among them.
    pub(super) fn shown_rows(&self, now: Instant) -> Vec<Row> {
        self.arrange(self.terminals_by_state(now))
            .iter()
            .flat_map(|a| self.rows_of(a))
            .collect()
    }

    /// The rows the list numbers, in its order: the open sections' rows, the card's first, up
    /// to [`JUMPS`]. A folded section's terminal on screen takes no number.
    pub(super) fn numbered_rows(&self, now: Instant) -> Vec<Row> {
        self.arrange(self.terminals_by_state(now))
            .iter()
            .filter(|a| unfolded(self, a.section) != Some(false))
            .flat_map(|a| self.rows_of(a))
            .take(JUMPS)
            .collect()
    }

    /// `client.terminal.goto`: the screen goes to the row the list by state numbers `number`.
    /// Elsewhere, and past the last number, it does nothing.
    pub fn goto_terminal(&mut self, number: usize, tx: &mut Tx) {
        if !self.terminal_list() {
            return;
        }
        let Some(row) = number
            .checked_sub(1)
            .and_then(|i| self.numbered_rows(Instant::now()).into_iter().nth(i))
        else {
            return;
        };
        if let Some(index) = self.host_index(row.host) {
            self.select_window(index, row.session, row.window, tx);
        }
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
