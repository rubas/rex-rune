//! The sidebar's list by state (By state tab position): every terminal of every connected
//! host in sections, Needs you, Done, Idle, Paused, Running and Background, each newest change
//! first ([`terminal_rows`](super::terminal_rows) arranges them). Needs you has no header and no
//! box: its terminals lead the list by ink and weight alone, over one line across the sidebar.
//! Every other section has a header that folds it to the terminal on screen, and Running and
//! Background start folded; space alone parts them. Background holds the terminals of the
//! hosts' background sessions; one of them that needs the person sits in Needs you. Under the
//! list, pinned, the machines with a count and a plus each. The list orders itself, so its rows
//! are not drag handles. Ctrl K finds terminals, and Ctrl 1 to 9 go to the rows the list
//! numbers.
//!
//! Every row follows the list's type standard: two sizes, the title (13/17) and the small style
//! (11/15, 11/14 for a name on its own line), in Inter at 450, 560 and 620, and the inks of
//! [`ListInks`]. What waits leads in amber at 620, Done and Idle's titles sit in ink at 560, and
//! the quiet sections (Paused, Running, Background) at 450 in muted. The row on screen and the
//! row under the pointer lift to the present inks; weights stay, so nothing rewraps. Text keeps
//! to three left edges, 12, 24 and 36: the outer level, a repository's terminals, and a
//! delegate inside a repository. Each string shows in full, but what a terminal says, which
//! shows two lines at most, and only when it says something.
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
/// machine) ends 6 in from the right edge and its text 6 inside that, so text ends 12 from the
/// right, where the jump numbers, the chevrons and the pluses end too. On the left, text keeps
/// to three edges, 12 apart: 12 for the outer level, 24 for a repository's terminals, 36 for a
/// delegate inside a repository. A terminal's box starts 6 left of its text, so its fill stays
/// clear of the guide it hangs from.
const BOX: f32 = 6.;
const TEXT: f32 = 12.;
const STEP: f32 = 12.;
/// The sidebar's inset: the list's card stands this far in from the window's edge.
pub const INSET: f32 = 5.;
/// A terminal's lines: its title on 17 pt lines, then what it says, if anything, on 15 pt lines
/// 2 under it, 4 inside its box at the top and the foot.
const PAD: f32 = 4.;
const TITLE_LINE: f32 = 17.;
const SMALL_LINE: f32 = 15.;
const SAID_TOP: f32 = 2.;
/// What a terminal says shows this many lines at most, the full width under its title.
const SAID_LINES: usize = 2;
/// A name on a line of its own: a section's, a repository's.
const NAME_LINE: f32 = 14.;
/// The first line's right end: the machine's icon in a column of its own, 10 after the title
/// and 6 before the jump number's column, which every row keeps, numbered or not, so every
/// icon stands on one axis.
const ICON: f32 = 11.;
const ICON_BEFORE: f32 = 10.;
const ICON_AFTER: f32 = 6.;
const JUMP: f32 = 7.;
/// The icon's top under the title line's: halfway between the title's capitals and the
/// number's beside a number, on the title's capitals alone without one.
const ICON_TOP_NUMBERED: f32 = 3.65;
const ICON_TOP: f32 = 3.;
/// A muted tab's bell after its title.
const MUTED_GAP: f32 = 5.;
/// Inter's ascent and descent in ems: a line's baseline stands half its height
/// and half their difference times the size below its top.
const ASCENT: f32 = 0.96875;
const DESCENT: f32 = 0.2421875;
/// A section's header: its name on one small line, 4 inside its box above and below, so its
/// fill under the pointer keeps 4 around the name. Sections stand 28 apart, name to text, with
/// no line between them.
const HEADER: f32 = NAME_LINE + 2. * PAD;
pub const SECTION_GAP: f32 = 28. - 2. * PAD;
/// Text to text: a header's name to its first repository 10, to a loose terminal 8; a
/// repository's name to its first terminal 7, and its terminals 8 apart; repositories 16 apart,
/// the loose terminals 18 after the last and 14 apart. In boxes, less the rows' padding.
const FIRST_REPO: f32 = 10. - PAD;
const UNDER_REPO: f32 = 7. - PAD;
const REPO_GAP: f32 = 16. - PAD;
const AFTER_REPOS: f32 = 18. - 2. * PAD;
const LOOSE_GAP: f32 = 14. - 2. * PAD;
/// What waits: 12 apart, text to text, and 14 over the line under it. The list's first row
/// stands 8 under the sidebar's top.
const WAIT_GAP: f32 = 12. - 2. * PAD;
const UNDER_WAITING: f32 = 14. - PAD;
const WAITING_TOP: f32 = 8. - PAD;
/// A repository's guide runs from its first terminal's capitals to its last line's baseline;
/// a delegate's from 3 under its agent's box, under its last line, to its own last baseline.
const GUIDE_TOP: f32 = NAME_LINE + UNDER_REPO + PAD + 4.;
const HELPER_GUIDE_TOP: f32 = -3.;
/// The machines: 18 pt rows, each a small line 1.5 inside its box, its icon 2 down and its name
/// 4 after it; the list's count and plus on the right edge, 10 apart. 6 above and under them.
const MACHINE: f32 = SMALL_LINE + 3.;
const MACHINE_ICON_TOP: f32 = 1.5 + 2.;
const MACHINE_NAME: f32 = 4.;
const MACHINE_GAP: f32 = 10.;
pub const MACHINES_PAD: f32 = 6.;
const RADIUS: f32 = 6.;
/// A highlighted row's amber bar, inside its fill: in from the fill's edge, clear of its text,
/// its rounded corners and the top and bottom of its padding.
const BAR: f32 = 2.5;
const BAR_AT: f32 = 1.;
const BAR_END: f32 = RADIUS;

/// The list's two sizes: the title at 13/17 and the small style at 11/15.
fn title_style(weight: f32) -> TextStyle {
    TextStyle::new(13., weight).lh(TITLE_LINE)
}
fn small_style(weight: f32) -> TextStyle {
    TextStyle::new(11., weight).lh(SMALL_LINE)
}
/// Inter's three weights: 450 for content, names and the quiet tier, 560 for Done and Idle's
/// titles and the numbers of what waits, 620 for what waits and the section names.
const REGULAR: f32 = 450.;
const MEDIUM: f32 = 560.;
const SEMIBOLD: f32 = 620.;

/// Where a line of `size` set `line` tall has its baseline, from its top.
fn baseline(size: f32, line: f32) -> f32 {
    (line + (ASCENT - DESCENT) * size) / 2.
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

/// A one-point line across the sidebar: under what waits, at an edge rows scroll under and over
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
/// the open sections, what waits first, take the numbers 1 to 9 that Ctrl and the digit go to.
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
    let l = list_inks();
    let mut body = col();
    let mut height = 0.;
    let mut tallest: f32 = if waiting { 0. } else { HEADER };
    // Where every row starts depends on its place alone, never on the row on screen, so
    // selecting a row moves no other.
    let mut first = true;
    for (g, group) in a.groups.iter().enumerate() {
        // What waits is one run of rows, without repositories (`terminal_rows::arrange`).
        let named = group.label.as_deref();
        let gap = match (waiting, g, named) {
            (true, ..) => 0.,
            (false, 0, Some(_)) => FIRST_REPO,
            (false, 0, None) => 0.,
            (false, _, Some(_)) => REPO_GAP,
            (false, _, None) => AFTER_REPOS,
        };
        let mut group_el = col().mt(gap).transition(rune::Transition::identity());
        height += gap;
        if let Some(name) = named {
            group_el = group_el.child(repo_name(a.section, name).mb(UNDER_REPO));
            height += NAME_LINE + UNDER_REPO;
        }
        let mut last_silent = false;
        for (k, entry) in group.entries.iter().enumerate() {
            let listed = &a.rows[entry.index];
            let t = &listed.terminal;
            let on_screen = s.lights(listed.host, &t.session, &t.window);
            let number = numbered.then(|| numbers.next()).flatten();
            let place = Place {
                section: a.section,
                level: u8::from(named.is_some()) + u8::from(entry.delegate),
                number,
                on_screen,
            };
            let (row, h, silent) = terminal_row(s, listed, entry, &place, width);
            tallest = tallest.max(h);
            // A repository's terminals and a delegate under its agent stand close; what waits
            // and the loose terminals further apart.
            let above = match (waiting, named, k, entry.delegate) {
                (true, ..) if first => 0.,
                (true, ..) => WAIT_GAP,
                (false, _, 0, _) | (false, Some(_), ..) | (false, None, _, true) => 0.,
                (false, None, ..) => LOOSE_GAP,
            };
            group_el = group_el.child(row.mt(above));
            height += above + h;
            first = false;
            last_silent = silent;
        }
        if named.is_some() {
            // From the first terminal's capitals to the last line's baseline, under the name's
            // first letter.
            group_el = group_el.child(
                el().pin(
                    Some(TEXT - INSET),
                    Some(GUIDE_TOP),
                    None,
                    Some(last_baseline(last_silent)),
                )
                .w(1.)
                .fill(rgb(l.guide))
                .inert(),
            );
        }
        body = body.child(group_el);
    }
    // What a fold or a click changes inside a section lands at once: its rows never cross or
    // fade over each other, and only the section's height glides.
    let column = col()
        .key(format!("terminal-section:{}", key(a.section)))
        .instant_changes();
    let (el, height) = if waiting {
        // The line under what waits, across the sidebar.
        (
            column
                .pt(WAITING_TOP)
                .child(body.key("terminal-waiting"))
                .child(hairline().key("waiting-line").mt(UNDER_WAITING)),
            WAITING_TOP + height + UNDER_WAITING + 1.,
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

/// How far over a row's foot its last baseline stands: its title's when it says nothing, else
/// the last line of what it says.
fn last_baseline(silent: bool) -> f32 {
    PAD + if silent {
        TITLE_LINE - baseline(13., TITLE_LINE)
    } else {
        SMALL_LINE - baseline(11., SMALL_LINE)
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
/// in `sec` and the quiet sections' in muted, in ink under the pointer; and a chevron on the
/// right edge, pointing right while it is folded and down while it is open. Pressed, it folds
/// or opens, and stays where it is: nothing above it moves, and the rows under it open or close
/// with one short change of height.
fn header(section: Section, unfolded: Option<bool>) -> El {
    let l = list_inks();
    let rest = if quiet(section) { l.muted } else { l.sec };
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
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            fold(&mut s.settings, section);
            s.save();
            s.relist();
            tx.blur();
            tx.keep_on_screen(key.clone());
        })
        .child(
            text(section.label().to_owned())
                .font(
                    TextStyle::new(11., SEMIBOLD)
                        .lh(NAME_LINE)
                        .tracking(0.02 * 11.),
                )
                .color(rgb(rest))
                .group_color(rgb(l.ink))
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
                rgb(l.sec),
            )
            .group_color(rgb(l.grey)),
        )
}

/// A repository's name over its terminals, bare, in the small style on its own line, in
/// `label`, or muted in a quiet section, on the outer text edge.
fn repo_name(section: Section, name: &str) -> El {
    let l = list_inks();
    col()
        .key(format!("terminal-repo:{}:{name}", key(section)))
        .h(NAME_LINE)
        .mx(BOX - INSET)
        .px(TEXT - BOX)
        .child(
            text(name.to_owned())
                .font(TextStyle::new(11., REGULAR).lh(NAME_LINE))
                .color(rgb(if quiet(section) { l.muted } else { l.label }))
                .truncate(),
        )
}

/// Where a terminal's row sits: its section, how many levels its text steps in (in a
/// repository, and as a delegate), its jump number, and whether it is the terminal on screen.
struct Place {
    section: Section,
    level: u8,
    number: Option<usize>,
    on_screen: bool,
}

/// What a terminal says on its row: the first line of its program's message (the question of
/// one that waits for the person), if it says anything.
fn says(t: &Terminal) -> Option<&str> {
    t.message
        .as_deref()
        .and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()))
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
/// says and its jump number; and its count of delegates, a span of its title, which the pointer
/// can't lift. What waits keeps its own: titles and numbers in amber, questions in `ask`.
struct Inks {
    title: (u32, u32),
    said: (u32, u32),
    count: u32,
    jump: (u32, u32),
    weight: f32,
    jump_weight: f32,
}

fn inks(section: Section, on_screen: bool, highlighted: bool) -> Inks {
    let l = list_inks();
    let h = l.highlighted;
    // A highlighted row stands lifted, in the inks of the row on screen held on its fills.
    let (ink, ask, grey, amber_on) = if highlighted {
        (h.ink, h.ask, h.grey, h.amber)
    } else {
        (l.ink, l.ask, l.grey, l.amber_on)
    };
    let on_screen = on_screen || highlighted;
    let lift = |rest: u32, lit: u32| if on_screen { (lit, lit) } else { (rest, lit) };
    let count = if on_screen { grey } else { l.count };
    match section {
        Section::NeedsYou => {
            let amber = if on_screen { amber_on } else { l.amber };
            Inks {
                title: (amber, amber),
                said: (ask, ask),
                count,
                jump: (amber, amber),
                weight: SEMIBOLD,
                jump_weight: MEDIUM,
            }
        }
        Section::Done | Section::Idle => Inks {
            title: (ink, ink),
            said: (grey, grey),
            count,
            jump: lift(l.muted, grey),
            weight: MEDIUM,
            jump_weight: REGULAR,
        },
        Section::Paused | Section::Running | Section::Background => Inks {
            title: lift(l.muted, ink),
            said: lift(l.muted, grey),
            count,
            jump: lift(l.muted, grey),
            weight: REGULAR,
            jump_weight: REGULAR,
        },
    }
}

/// A terminal: its title and the count of its folded delegates after it; on the right edge its
/// machine's icon and its jump number, each in a column of its own; under them, the full width
/// and on two lines at most, what it says, if anything: a terminal with nothing to say is one
/// line. Its box starts 6 left of its text and ends 6 in from the right edge; the row on
/// screen has `INK`'s fill. Returns the row, its height, and whether it says nothing.
fn terminal_row(
    s: &Workspace,
    listed: &Listed,
    entry: &terminal_rows::Entry,
    place: &Place,
    width: f32,
) -> (El, f32, bool) {
    let Listed { host, terminal: t } = listed;
    let host = *host;
    let l = list_inks();
    let config = &s.settings.hosts[host];
    let machine = config.label.as_str();
    let said = says(t);
    // A highlighted row stands in the inks of the row on screen, on its own fill, where its
    // icons take the grey.
    let c = inks(place.section, place.on_screen, t.highlighted);
    let icon = if t.highlighted {
        l.highlighted.grey
    } else {
        l.muted
    };
    let title_style = title_style(c.weight);
    // The text's room: the box less its padding and its step in.
    let step = STEP * f32::from(place.level);
    let room = width - 2. * TEXT - step;
    let title_room = room - (ICON_BEFORE + ICON + ICON_AFTER + JUMP);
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
            color: Some(rgb(c.count)),
            ..Span::new(start, title.len())
        });
        start + 1..title.len()
    });
    let muted = t.muted.then_some(MUTED_GAP + ICON);
    let (title_at, title_lines) = balanced(
        &title,
        &spans,
        title_style,
        title_room - muted.unwrap_or(0.),
    );
    let said_lines = said.map_or(0, |said| {
        if rune::text::measure(said, &[], small_style(REGULAR), None).0 <= room {
            1
        } else {
            SAID_LINES
        }
    });
    let height = 2. * PAD
        + TITLE_LINE * title_lines as f32
        + if said_lines > 0 {
            SAID_TOP + SMALL_LINE * said_lines as f32
        } else {
            0.
        };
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
        name = delegates_link(name, listed, range, n, entry.helpers, rgb(l.grey));
    }
    if let Some(room) = muted {
        let at = t.name.len();
        name = name.inline(
            at,
            InlineBox::new(room, TITLE_LINE),
            el().key(format!("tab-muted:{}", t.window))
                .help("Muted: no activity word or notifications from this tab")
                .pl(MUTED_GAP)
                .center_y()
                .child(glyph(&BELL_OFF, ICON, rgb(icon))),
        );
    }
    // The title keeps its even lines; the icon and the number stay on the right edge, the
    // number's column held when the row has none.
    let jump = match place.number {
        Some(n) => text(n.to_string())
            .key(format!("terminal-jump:{id}"))
            .font(small_style(c.jump_weight).features("'tnum' 1"))
            .color(rgb(c.jump.0))
            .group_color(rgb(c.jump.1))
            .w(JUMP)
            .align(rune::Align::End)
            // On the title's first baseline.
            .mt(baseline(13., TITLE_LINE) - baseline(11., SMALL_LINE)),
        None => el().w(JUMP),
    };
    let first = row()
        .items_start()
        .child(col().grow(1.).shrink().min_w(0.).child(name))
        .child(
            glyph(lucide::machine(config.icon.as_deref()), ICON, rgb(icon))
                .key(format!("terminal-machine:{id}"))
                .help(machine.to_owned())
                .ml(ICON_BEFORE)
                .mr(ICON_AFTER)
                .mt(if place.number.is_some() {
                    ICON_TOP_NUMBERED
                } else {
                    ICON_TOP
                }),
        )
        .child(jump);
    let mut row = col()
        .key(format!("terminal:{host}:{}:{}", t.session, t.window))
        .role("tab")
        .focus_selected(place.on_screen)
        .label(match (t.highlighted, t.muted) {
            (true, true) => format!("{label} · Highlighted · Muted"),
            (true, false) => format!("{label} · Highlighted"),
            (false, true) => format!("{label} · Muted"),
            (false, false) => label,
        })
        .h(height)
        .ml(BOX - INSET + step)
        .mr(BOX - INSET)
        .py(PAD)
        .px(TEXT - BOX)
        .radius(RADIUS)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .pointer_buttons([PointerButton::Middle])
        .transition(rune::Transition::identity())
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            if tx.button() == PointerButton::Middle {
                close_tab(s, host, &session, &window, tx);
            } else {
                s.select_window(host, session.clone(), window.clone(), tx);
                tx.blur();
            }
        })
        .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
            if let Some(target) = s.tab_target(host, &rename_session, &rename_window) {
                s.perform(Intent::Window(target, TabAction::Rename), tx);
            }
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.tab_menu(host, &menu_session, &menu_window, (p.x, p.y))
        })
        .child(first);
    if let Some(said) = said {
        row = row.child(
            text(said.to_owned())
                .key(format!("terminal-said:{id}"))
                .no_wrap_ranges(flags(said))
                .font(small_style(REGULAR))
                .color(rgb(c.said.0))
                .group_color(rgb(c.said.1))
                .wrap_anywhere()
                .max_lines(SAID_LINES)
                .mt(SAID_TOP),
        );
    }
    // The row on screen keeps its fill under the pointer. Every row stays a hover group, so a
    // row that comes on screen or leaves it under the pointer keeps the pointer's lift while
    // its fill and inks spring, instead of dropping to rest for a frame. A highlighted row
    // keeps `ACCENT`'s fill, a step stronger under the pointer and on screen.
    let (rest, lift) = match (t.highlighted, place.on_screen) {
        (true, true) => (Some(rgb(l.highlighted.on)), rgb(l.highlighted.on)),
        (true, false) => (Some(rgb(l.highlighted.fill)), rgb(l.highlighted.hover)),
        (false, true) => (Some(ink_fill(l.on_screen)), ink_fill(l.on_screen)),
        (false, false) => (None, ink_fill(l.hover)),
    };
    if let Some(rest) = rest {
        row = row.fill(rest);
    }
    row = row.hover_fill(lift).hover_group_pointer();
    // The amber bar tells a highlight from the row on screen at a glance.
    if t.highlighted {
        row = row.child(
            el().key(format!("terminal-highlight:{id}"))
                .pin(Some(BAR_AT), Some(BAR_END), None, Some(BAR_END))
                .w(BAR)
                .radius(BAR / 2.)
                .fill(rgb(l.highlighted.amber))
                .inert(),
        );
    }
    if entry.delegate {
        // A delegate hangs on a guide 12 left of its text, outside its fill: from under its
        // agent's last line to its own last baseline.
        row = row.child(
            el().pin(
                Some(-BOX),
                Some(HELPER_GUIDE_TOP),
                None,
                Some(last_baseline(said.is_none())),
            )
            .w(1.)
            .fill(rgb(l.guide))
            .inert(),
        );
    }
    if s.tab_targeted(host, &t.window) {
        row = row.child(target_ring(&t.window, RADIUS));
    }
    (row, height, said.is_none())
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

/// A machine, compact, in the small style and muted, in the grey under the pointer: its icon
/// from its settings and its name, how many terminals it has, and a plus for a new session
/// there on the right edge; Retry in the count's and the plus's place while it is offline.
fn machine_row(s: &Workspace, index: usize, count: usize) -> El {
    let l = list_inks();
    let (rest, lit) = (rgb(l.muted), rgb(l.grey));
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let icon = lucide::machine(config.icon.as_deref());
    let row = row()
        .key(format!("machine:{index}"))
        .h(MACHINE)
        .mx(BOX - INSET)
        .pl(TEXT - BOX + ICON + MACHINE_NAME)
        .pr(if connected {
            TEXT - BOX + SIZE + MACHINE_GAP
        } else {
            TEXT - BOX
        })
        .gap(MACHINE_GAP)
        .center_y()
        .radius(RADIUS)
        .hover(ink_fill(l.hover))
        .hover_group_pointer()
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(
            glyph(icon, ICON, rest)
                .group_color(lit)
                .absolute(TEXT - BOX, MACHINE_ICON_TOP),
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
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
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
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.create_session(index, None, tx);
                    tx.blur();
                })
                .child(glyph(&lucide::PLUS, SIZE, rgb(l.sec)).group_color(lit)),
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
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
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
                    .is_some_and(|window| self.lights(host, &t.session, window))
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
    /// Whether the list lights `host`'s tab `window` in `session` as the terminal on screen.
    /// Outside a workspace, while a navigation is on its way, that is the terminal in front
    /// when it set off: one to another host makes that host active before it answers, still
    /// on the tab it showed last, and the list never lights or lists that tab meanwhile.
    fn lights(&self, host: usize, session: &str, window: &str) -> bool {
        match &self.navigation.pending {
            Some(p) if !self.slots.in_workspace() => p.from.as_ref().is_some_and(|from| {
                from.host == self.hosts[host].id && from.session == session && from.window == window
            }),
            _ => self.tab_in_front(host, session, window),
        }
    }

    /// Whether the list shows `listed` under `section`: every row, except that a folded
    /// section shows only the terminal it lights, so the list never loses it.
    fn row_shown(&self, section: Section, listed: &Listed) -> bool {
        unfolded(self, section) != Some(false)
            || self.lights(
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
                    |l| self.lights(l.host, &l.terminal.session, &l.terminal.window),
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

    /// The terminal on screen: the focused workspace slot's tab, or outside a workspace the
    /// active host's tab in its selected session.
    pub(super) fn row_on_screen(&self) -> Option<Row> {
        if self.slots.in_workspace() {
            let cx = self.slot_ctx(Some(self.slots.focused))?;
            let window = cx.window.and_then(|w| w.window_id.as_deref())?;
            return Some(Row {
                host: cx.host_id,
                session: cx.session.filter(|_| cx.model.connected)?.to_owned(),
                window: window.to_owned(),
            });
        }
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
