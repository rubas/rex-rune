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
//! style (11/15), in Inter at 450, 560 and 620, and the inks of [`ListInks`]. Weight leads
//! before ink: what waits and the section names at 620, Done and Idle's titles and the folder
//! names at 560, the quiet sections (Paused, Running, Background) and every line of content at
//! 450. The row on screen and the row under the pointer lift to the present inks; weights stay,
//! so nothing rewraps. Each string shows in full, but what a terminal says, which shows two
//! lines at most.
use super::{
    activity_list::{Presentation, elapsed},
    list_text::balanced,
    lucide::{self, SIZE},
    matching,
    notify::NoteTarget,
    panel::{Entry, Intent, PanelKind},
    tabs::{TabAction, target_ring},
    terminal_rows::{self, Helpers, arrange, order},
    terminals::{Listed, Section, Terminal},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use super::{navigation::Visit, workspace::HostId};
use rex_rune::connection::{HostCommand, activity::TerminalProgress};
use rune::{
    Color, Cursor, El, InlineBox, Link, LinkPaint, PointerButton, Span, TextStyle, Tx, col, el,
    rich, row, text,
};
use std::{borrow::Cow, collections::HashSet, time::Instant};

/// The list's columns in points from the sidebar's edges: every box (a terminal, a header, a
/// folder, a machine) stands 6 in from both, its text 6 inside that, so text starts 12 from the
/// left edge and ends 12 from the right, where the jump numbers, the chevrons and the pluses end
/// too. Only the text steps in, 16 a level: a folder's terminals, and a delegate under its
/// agent, so a box's fill always spans the same width.
const BOX: f32 = 6.;
const TEXT: f32 = 12.;
const STEP: f32 = 16.;
/// The sidebar's inset: the list's card stands this far in from the window's edge.
pub const INSET: f32 = 5.;
/// A terminal's lines: its title on 18 pt lines, then what it says on 15 pt lines 2 under it,
/// 4 inside its box at the top and the foot.
const PAD: f32 = 4.;
const TITLE_LINE: f32 = 18.;
const SMALL_LINE: f32 = 15.;
const SAID_TOP: f32 = 2.;
/// What a terminal says shows this many lines at most, after its machine's icon in a column of
/// its own, so a second line starts under the first word.
const SAID_LINES: usize = 2;
/// An icon beside small text (a machine, a folder) and the room after it: the text after one
/// starts on the 16 step.
const ICON: f32 = 11.;
const ICON_GAP: f32 = 5.;
/// The jump number's column, 12 after its title.
const JUMP: f32 = 16.;
const JUMP_GAP: f32 = 12.;
/// Inter's ascent, descent and capital height in ems: a line's baseline stands half its height
/// and half the difference of the first two times the size below its top.
const ASCENT: f32 = 0.96875;
const DESCENT: f32 = 0.2421875;
const CAP: f32 = 0.7275;
/// A section's header: its name on one small line, 2 inside its box. Sections stand 28 apart,
/// with no line between them.
pub const HEADER: f32 = 19.;
pub const SECTION_GAP: f32 = 28.;
/// Under a header its first group starts 4 down, every next group 12 under the one before, and
/// in a group each terminal 2 under the one above, a delegate right under its agent. With the
/// boxes' padding that leaves 10 between a header and its first row, 10 between two terminals,
/// 8 under an agent and 20 between groups.
const FIRST_GROUP: f32 = 4.;
const GROUP_GAP: f32 = 12.;
const ROW_GAP: f32 = 2.;
/// A folder's row: its name on one small line, 4 inside its box at the top and 2 at the foot.
const FOLDER: f32 = 21.;
const FOLDER_TOP: f32 = 4.;
/// What waits: one rounded block of amber, 4 inside it at the top and the foot. Its rows stand 4
/// in from its sides with a fill of half its radius, so the fill is concentric with it and their
/// text keeps the 12 edge; they pad 6 above and below, and a line parts two of them.
const BLOCK_RADIUS: f32 = 8.;
const BLOCK_PAD: f32 = 4.;
const WAIT_INSET: f32 = 4.;
const WAIT_PAD: f32 = 6.;
const WAIT_RADIUS: f32 = 4.;
/// The machines: 23 pt rows, each a small line 4 inside its box.
const MACHINE: f32 = 23.;
pub const MACHINES_PAD: f32 = 8.;
const RADIUS: f32 = 6.;

/// The list's two text styles: the title at 13/18 and the small style at 11/15.
fn title_style(weight: f32) -> TextStyle {
    TextStyle::new(13., weight).lh(TITLE_LINE)
}
fn small_style(weight: f32) -> TextStyle {
    TextStyle::new(11., weight).lh(SMALL_LINE)
}
/// Inter's three weights: 450 for content and the quiet tier, 560 for Done and Idle's titles,
/// folders and the numbers of what waits, 620 for what waits and the section names.
const REGULAR: f32 = 450.;
const MEDIUM: f32 = 560.;
const SEMIBOLD: f32 = 620.;

/// Where a line of `size` set `line` tall has its baseline, from its top.
fn baseline(size: f32, line: f32) -> f32 {
    (line + (ASCENT - DESCENT) * size) / 2.
}

/// How far down a small line an icon beside it sits, centred on the line's capitals.
fn icon_top() -> f32 {
    baseline(11., SMALL_LINE) - CAP * 11. / 2. - ICON / 2.
}

/// `INK` laid over the sidebar at `a`: a hovered row, the row on screen.
fn ink_fill(a: f32) -> Color {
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

/// The quiet sections, whose rows and names sit in muted until the pointer or the screen is
/// on them.
fn quiet(section: Section) -> bool {
    matches!(
        section,
        Section::Paused | Section::Running | Section::Background
    )
}

/// A one-point line across the sidebar, at an edge rows scroll under and over the machines. On a
/// classic palette's card it spans the card.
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
    pub groups: Vec<terminal_rows::Group>,
}

/// A section drawn: its column, its height, and the height of its tallest row or its header.
pub struct Drawn {
    pub section: Section,
    pub el: El,
    pub height: f32,
    pub tallest: f32,
}

/// The list by state: its sections, and the machines the sidebar pins under them. The rows of
/// the open sections, the block's first, take the numbers 1 to 9 that Ctrl and the digit go to.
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
        col().pt(MACHINES_PAD).children(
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
    let waiting = a.section == Section::NeedsYou;
    let mut body = col();
    let mut height = 0.;
    let mut tallest: f32 = if waiting { 0. } else { HEADER };
    // Where every row starts depends on its place alone, never on the row on screen, so
    // selecting a row moves no other.
    let mut first = true;
    let mut above_on_screen = false;
    for (g, group) in a.groups.iter().enumerate() {
        // The block lists what waits as one run of rows, without folders.
        let named = group.label.as_deref().filter(|_| !waiting);
        let gap = match (waiting, g) {
            (true, _) => 0.,
            (false, 0) => FIRST_GROUP,
            (false, _) => GROUP_GAP,
        };
        let mut group_el = col().mt(gap).transition(rune::Transition::identity());
        height += gap;
        if let Some(name) = named {
            group_el = group_el.child(folder_row(a.section, name));
            height += FOLDER;
        }
        for (k, entry) in group.entries.iter().enumerate() {
            let listed = &a.rows[entry.index];
            let t = &listed.terminal;
            let on_screen = s.tab_in_front(listed.host, &t.session, &t.window);
            let number = numbered.then(|| numbers.next()).flatten();
            let place = Place {
                section: a.section,
                level: u8::from(named.is_some()) + u8::from(entry.delegate),
                named: named.is_some(),
                number,
                on_screen,
                // The line steps aside for the fill of the row on screen.
                parted: waiting && !first && !on_screen && !above_on_screen,
            };
            let (row, h) = terminal_row(s, listed, entry, &place, width);
            tallest = tallest.max(h);
            // A delegate hangs right under its agent; in the block every row after the first
            // has the gap its line sits in.
            let above = match (waiting, k, entry.delegate) {
                (true, ..) if first => 0.,
                (true, ..) => ROW_GAP,
                (false, 0, _) | (false, _, true) => 0.,
                (false, ..) => ROW_GAP,
            };
            group_el = group_el.child(row.mt(above));
            height += above + h;
            first = false;
            above_on_screen = on_screen;
        }
        body = body.child(group_el);
    }
    // What a fold or a click changes inside a section lands at once: its rows never cross or
    // fade over each other, and only the section's height glides.
    let column = col()
        .key(format!("terminal-section:{}", key(a.section)))
        .instant_changes();
    let (el, height) = if waiting {
        let l = list_inks();
        (
            column.child(
                body.key("terminal-card")
                    .mx(BOX - INSET)
                    .py(BLOCK_PAD)
                    .radius(BLOCK_RADIUS)
                    .fill(rgb(l.wait)),
            ),
            height + 2. * BLOCK_PAD,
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

/// A section's header: its name in the small style at 620, tracked out a hair, Done and Idle's
/// in `sec` and the quiet sections' in muted, each a step brighter under the pointer; and a
/// chevron on the right edge, pointing right while it is folded and down while it is open.
/// Pressed, it folds or opens, and stays where it is: nothing above it moves, and the rows under
/// it open or close with one short change of height.
fn header(section: Section, unfolded: Option<bool>) -> El {
    let l = list_inks();
    let (rest, lit) = if quiet(section) {
        (l.muted, l.label)
    } else {
        (l.sec, l.ink)
    };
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
        .hover(ink_fill(l.hover))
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
                .font(small_style(SEMIBOLD).tracking(0.02 * 11.))
                .color(rgb(rest))
                .group_color(rgb(lit))
                .truncate()
                .grow(1.),
        )
        .child(
            glyph(
                if open {
                    &lucide::UNFOLDED
                } else {
                    &lucide::FOLDED
                },
                SIZE,
                rgb(l.muted),
            )
            .group_color(rgb(l.grey)),
        )
}

/// A repository's folder over its terminals: a folder and its name in the small style at 560,
/// in `label`, or muted in a quiet section; its terminals start under the name's first letter.
fn folder_row(section: Section, name: &str) -> El {
    let l = list_inks();
    row()
        .key(format!("terminal-repo:{}:{name}", key(section)))
        .h(FOLDER)
        .mx(BOX - INSET)
        .px(TEXT - BOX)
        .pt(FOLDER_TOP)
        .gap(ICON_GAP)
        .items_start()
        .child(glyph(&lucide::FOLDER, ICON, rgb(l.muted)).mt(icon_top()))
        .child(
            text(name.to_owned())
                .font(small_style(MEDIUM))
                .color(rgb(if quiet(section) { l.muted } else { l.label }))
                .truncate()
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
}

/// Where a terminal's row sits: its section, how many levels its text steps in (under a
/// folder, and as a delegate), whether a folder names its group, its jump number, whether it
/// is the terminal on screen, and whether a line parts it from the row above in the block.
struct Place {
    section: Section,
    level: u8,
    named: bool,
    number: Option<usize>,
    on_screen: bool,
    parted: bool,
}

/// What a terminal says on its row: the first line of its program's message (the question of
/// one that waits for the person), else its machine's name; and whether it is that name.
fn says<'a>(t: &'a Terminal, machine: &'a str) -> (&'a str, bool) {
    t.message
        .as_deref()
        .and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()))
        .map_or((machine, true), |said| (said, false))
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

/// A row's inks, at rest and where the pointer or the screen lifts them: its title, what it
/// says, its counts and jump number. In the block what waits keeps its own: titles in ink,
/// questions in `ask`, numbers in amber.
struct Inks {
    title: (u32, u32),
    said: (u32, u32),
    count: (u32, u32),
    jump: (u32, u32),
    weight: f32,
}

fn inks(section: Section, silent: bool, on_screen: bool) -> Inks {
    let l = list_inks();
    let lift = |rest: u32, lit: u32| if on_screen { (lit, lit) } else { (rest, lit) };
    let said_lit = if silent { l.label } else { l.grey };
    match section {
        Section::NeedsYou => Inks {
            title: (l.ink, l.ink),
            said: (l.ask, l.ask),
            count: (l.grey, l.grey),
            jump: (l.amber, l.amber),
            weight: SEMIBOLD,
        },
        Section::Done | Section::Idle => Inks {
            title: (l.ink, l.ink),
            said: lift(if silent { l.muted } else { l.grey }, said_lit),
            count: lift(l.muted, l.grey),
            jump: lift(l.muted, l.grey),
            weight: MEDIUM,
        },
        Section::Paused | Section::Running | Section::Background => Inks {
            title: lift(l.muted, l.ink),
            said: lift(l.muted, said_lit),
            count: lift(l.muted, l.grey),
            jump: lift(l.muted, l.grey),
            weight: REGULAR,
        },
    }
}

/// A terminal: its title, the count of its folded delegates after it, and its jump number on
/// the right edge; under them, on two lines at most, what it says, after its machine's icon.
/// Its box spans the sidebar less 6 at each side whatever its level; only its text steps in.
/// The row on screen has `INK`'s fill; in the block, the same at a smaller share.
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
    let waiting = place.section == Section::NeedsYou;
    let config = &s.settings.hosts[host];
    let machine = config.label.as_str();
    let (said, silent) = says(t, machine);
    let c = inks(place.section, silent, place.on_screen);
    let title_style = title_style(c.weight);
    // The text's room: the box less its padding and its step in.
    let step = STEP * f32::from(place.level);
    let room = width - 2. * TEXT - step;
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
            weight: Some(REGULAR),
            color: Some(rgb(c.count.0)),
            ..Span::new(start, title.len())
        });
        start + 1..title.len()
    });
    let muted = t.muted.then_some(ICON_GAP + ICON);
    let (title_at, title_lines) = balanced(
        &title,
        &spans,
        title_style,
        title_room - muted.unwrap_or(0.),
    );
    let said_room = room - ICON - ICON_GAP;
    let said_lines = if rune::text::measure(said, &[], small_style(REGULAR), None).0 <= said_room {
        1
    } else {
        SAID_LINES
    };
    let pad = if waiting { WAIT_PAD } else { PAD };
    let height =
        2. * pad + TITLE_LINE * title_lines as f32 + SAID_TOP + SMALL_LINE * said_lines as f32;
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
        .font(title_style)
        .color(rgb(c.title.0))
        .group_color(rgb(c.title.1))
        .wrap_anywhere()
        .max_w(title_at + muted.unwrap_or(0.));
    if let (Some(range), Some(n)) = (link, count) {
        name = delegates_link(name, listed, range, n, entry.helpers, rgb(c.count.1));
    }
    if let Some(room) = muted {
        let at = t.name.len();
        name = name.inline(
            at,
            InlineBox::new(room, TITLE_LINE),
            el().key(format!("tab-muted:{}", t.window))
                .help("Muted: no activity word or notifications from this tab")
                .pl(ICON_GAP)
                .center_y()
                .child(glyph(&BELL_OFF, ICON, rgb(l.muted))),
        );
    }
    // The title keeps its even lines; the number stays on the right edge.
    let mut first = row()
        .gap(JUMP_GAP)
        .child(col().grow(1.).shrink().min_w(0.).child(name));
    if let Some(n) = place.number {
        let weight = if waiting { MEDIUM } else { REGULAR };
        first = first.child(
            text(n.to_string())
                .key(format!("terminal-jump:{id}"))
                .font(small_style(weight).features("'tnum' 1"))
                .color(rgb(c.jump.0))
                .group_color(rgb(c.jump.1))
                .w(JUMP)
                .align(rune::Align::End)
                // On the title's first baseline.
                .mt(baseline(13., TITLE_LINE) - baseline(11., SMALL_LINE)),
        );
    }
    let flags = flags(said);
    // The machine's icon in a column of its own, so a second line hangs under the first word.
    let content = row()
        .mt(SAID_TOP)
        .gap(ICON_GAP)
        .items_start()
        .child(
            glyph(lucide::machine(config.icon.as_deref()), ICON, rgb(l.muted))
                .key(format!("terminal-machine:{id}"))
                .mt(icon_top()),
        )
        .child(
            text(said.to_owned())
                .key(format!("terminal-said:{id}"))
                .no_wrap_ranges(flags)
                .font(small_style(REGULAR))
                .color(rgb(c.said.0))
                .group_color(rgb(c.said.1))
                .wrap_anywhere()
                .max_lines(SAID_LINES)
                .grow(1.)
                .shrink()
                .min_w(0.),
        );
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
    let (radius, on, hover) = if waiting {
        row = row.mx(WAIT_INSET).px(TEXT - BOX - WAIT_INSET).py(WAIT_PAD);
        (WAIT_RADIUS, l.wait_on, l.wait_hover)
    } else {
        row = row
            .mx(BOX - INSET)
            .py(PAD)
            .pl(TEXT - BOX + step)
            .pr(TEXT - BOX);
        (RADIUS, l.on_screen, l.hover)
    };
    row = row.radius(radius);
    row = if place.on_screen {
        row.fill(ink_fill(on))
    } else {
        row.hover(ink_fill(hover)).hover_group_pointer()
    };
    if place.parted {
        // Halfway down the gap over it, on the text's column; under the pointer it gives way
        // to the fill.
        row = row.child(
            el().pin(
                Some(TEXT - BOX - WAIT_INSET),
                Some(-1.5),
                Some(TEXT - BOX - WAIT_INSET),
                None,
            )
            .h(1.)
            .fill(rgb(l.wait_line))
            .group_opacity(1., 0.)
            .inert(),
        );
    }
    if entry.delegate {
        // A delegate hangs from its agent's text edge on a line as tall as its own text.
        let agent = TEXT - BOX + if place.named { STEP } else { 0. };
        row = row.child(
            el().pin(Some(agent), Some(PAD), None, Some(PAD))
                .w(1.)
                .fill(rgb(l.helper_line))
                .inert(),
        );
    }
    if s.tab_targeted(host, &t.window) {
        row = row.child(target_ring(&t.window, radius));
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
    ink: Color,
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
            .hover(LinkPaint::new().underline(ink)),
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

/// A machine, in the small style and muted, a step brighter under the pointer: its icon from
/// its settings and its name, as a row's content line starts, how many terminals it has, and a
/// plus for a new session there on the right edge; Retry in the count's and the plus's place
/// while it is offline.
fn machine_row(s: &Workspace, index: usize, count: usize) -> El {
    let l = list_inks();
    let (rest, lit) = (rgb(l.muted), rgb(l.grey));
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let icon = lucide::machine(config.icon.as_deref());
    let line = (MACHINE - SMALL_LINE) / 2.;
    let row = row()
        .key(format!("machine:{index}"))
        .h(MACHINE)
        .mx(BOX - INSET)
        .pl(TEXT - BOX + ICON + ICON_GAP)
        .pr(if connected {
            TEXT - BOX + SIZE + 8.
        } else {
            TEXT - BOX
        })
        .gap(8.)
        .center_y()
        .radius(RADIUS)
        .hover(ink_fill(l.hover))
        .hover_group_pointer()
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(
            glyph(icon, ICON, rest)
                .group_color(lit)
                .absolute(TEXT - BOX, line + icon_top()),
        )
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
                        .font(small_style(REGULAR))
                        .color(rest)
                        .group_color(lit)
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
                .font(small_style(REGULAR).features("'tnum' 1"))
                .color(rest)
                .group_color(lit),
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
                .child(glyph(&lucide::PLUS, SIZE, rest).group_color(lit)),
        )
    } else {
        let status = s.hosts[index].model.status.clone();
        row.child(
            text("Retry")
                .key(format!("retry-host:{index}"))
                .role("button")
                .label(format!("Retry connection to {}", config.label))
                .help(status)
                .font(small_style(REGULAR))
                .color(rest)
                .group_color(lit)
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
