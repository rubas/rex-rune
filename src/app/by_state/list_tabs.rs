//! In a short window, tabs stand where the headings of the list by state were, and the list
//! below them shows one of them. The headings and the folded sections took half of the height
//! there.
use super::{
    sidebar,
    terminal_list::{EDGE, Group, INSET, RADIUS, ROW},
    terminal_rows,
    terminals::Section,
    theme::*,
    workspace::Workspace,
};
use rune::{Cursor, El, TextStyle, Tx, row, text};
use std::time::Instant;

/// From this height on, in points, the list has room for its sections.
pub const TALL: f32 = 1000.;
/// The tabs' text is on one line with the project bar beside them.
const TOP: f32 = 5.;
const HEIGHT: f32 = 30.;
/// Between the list and the tabs, and between a name and its count.
const BELOW: f32 = 8.;
const COUNT_GAP: f32 = 6.;
/// The least room on each side of a tab's text.
const PAD: f32 = 3.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListTab {
    /// Pinned tasks that need the person are in here too, so nothing that waits is out of sight.
    #[default]
    NeedsYou,
    Pinned,
    Ready,
    /// Every section, with its folds, as a tall window shows them.
    All,
}

impl ListTab {
    pub const EACH: [Self; 4] = [Self::NeedsYou, Self::Pinned, Self::Ready, Self::All];

    pub fn label(self) -> &'static str {
        self.group().map_or("All", Group::label)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::NeedsYou => "terminal-tab:needs-you",
            Self::Pinned => "terminal-tab:pinned",
            Self::Ready => "terminal-tab:ready",
            Self::All => "terminal-tab:all",
        }
    }

    /// The one section that the tab lists.
    pub fn group(self) -> Option<Group> {
        match self {
            Self::NeedsYou => Some(Group::Activity(Section::NeedsYou)),
            Self::Pinned => Some(Group::Pinned),
            Self::Ready => Some(Group::Activity(Section::Ready)),
            Self::All => None,
        }
    }

    fn empty(self) -> Option<&'static str> {
        match self {
            Self::NeedsYou => Some("No agents waiting on you"),
            Self::Pinned => Some("Right-click a task to pin it"),
            Self::Ready => Some("Nothing ready right now"),
            Self::All => None,
        }
    }
}

impl Workspace {
    /// The tab that the list by state shows, in a window that is too short for its sections.
    pub fn list_tab(&self) -> Option<ListTab> {
        let short = self.viewport[1] / self.ui_scale() < TALL;
        (short && self.lists_by_state()).then_some(self.terminal_list.tab)
    }

    /// How many tasks each tab holds. Helpers belong to the task that opened them.
    fn tab_counts(&self, now: Instant) -> [usize; 4] {
        let mut counts = [0; 4];
        for (group, rows) in self.sidebar_sections(now) {
            let roots = terminal_rows::roots(&rows).into_iter().enumerate();
            for (i, _) in roots.filter(|(i, root)| i == root) {
                let waits = rows[i].terminal.section == Section::NeedsYou;
                for (tab, count) in ListTab::EACH.iter().zip(&mut counts) {
                    let lists = tab.group().is_none_or(|only| only == group)
                        || waits && *tab == ListTab::NeedsYou;
                    *count += usize::from(lists);
                }
            }
        }
        let missing = (self.settings.pinned_tabs.iter())
            .filter(|pin| self.pin_presentation(pin).1.is_some())
            .count();
        let [_, pinned, _, all] = &mut counts;
        *pinned += missing;
        *all += missing;
        counts
    }

    /// Whether every machine that answers has told what its tabs do. Until then an empty tab
    /// says nothing.
    fn knows_every_tab(&self) -> bool {
        let mut models = self.hosts.iter().map(|h| &h.model).filter(|m| m.connected);
        models.clone().next().is_some()
            && models.all(|m| !m.activity_reading && !m.activity_incomplete)
    }
}

fn style() -> TextStyle {
    medium(12.5).lh(16.).features("'tnum' 1")
}

fn wide(words: &str) -> f32 {
    rune::text::measure(words, &[], style(), None).0.ceil()
}

/// The width of each tab in `room`, all with the same space around their text, and how many show
/// their count: all, only Needs you, or none.
fn widths(counts: [usize; 4], room: f32) -> ([f32; 4], usize) {
    let mut widths = ListTab::EACH.map(|tab| wide(tab.label()));
    let numbers = counts.map(|n| wide(&n.to_string()) + COUNT_GAP);
    let left = room - widths.iter().sum::<f32>() - 8. * PAD;
    let counted = if numbers.iter().sum::<f32>() <= left {
        4
    } else {
        usize::from(numbers[0] <= left)
    };
    for (width, number) in widths.iter_mut().zip(numbers).take(counted) {
        *width += number;
    }
    let spare = (room - widths.iter().sum::<f32>()) / 4.;
    (widths.map(|width| width + spare), counted)
}

pub fn view(s: &Workspace, shown: ListTab) -> El {
    let l = list_inks();
    let counts = s.tab_counts(Instant::now());
    let (widths, counted) = widths(counts, sidebar::width(s) - 2. * INSET);
    let tabs = ListTab::EACH.into_iter().zip(counts).enumerate();
    row()
        .key("terminal-tabs")
        .role("tablist")
        .h(HEIGHT)
        .mt(TOP)
        .mb(BELOW)
        .px(INSET)
        .children(tabs.map(|(i, (tab, count))| {
            let on = tab == shown;
            let color = rgb(if on { l.ink } else { l.sec });
            let part = |words: String| {
                text(words)
                    .font(style())
                    .color(color)
                    .group_color(rgb(l.ink))
            };
            let mut cell = row()
                .key(tab.key())
                .role("tab")
                .label(format!("{} {count}", tab.label()))
                .focus_selected(on)
                .w(widths[i])
                .h_full()
                .center()
                .gap(COUNT_GAP)
                .radius(RADIUS)
                .continuous_corners()
                .hover_group_pointer()
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.show_list_tab(tab, tx);
                    tx.blur();
                })
                .child(part(tab.label().to_owned()))
                .children((i < counted).then(|| part(count.to_string())));
            if i >= counted {
                cell = cell.help(count.to_string());
            }
            if on {
                cell.fill(rgb(ink()).alpha(l.on_screen))
            } else {
                cell.cursor(Cursor::Pointer)
                    .hover(rgb(ink()).alpha(l.hover))
            }
        }))
}

/// What stands where the tasks of an empty tab would be.
pub fn nothing(s: &Workspace, tab: ListTab) -> Option<El> {
    let words = tab.empty().filter(|_| s.knows_every_tab())?;
    Some(
        row()
            .key("terminal-tab-empty")
            .h(ROW)
            .px(EDGE)
            .center_y()
            .child(
                text(words)
                    .font(ui(12.5))
                    .color(rgb(list_inks().muted))
                    .truncate(),
            ),
    )
}

impl Workspace {
    /// The rows of another tab show at once, from its first one.
    pub fn show_list_tab(&mut self, tab: ListTab, tx: &mut Tx) {
        if self.terminal_list.tab == tab {
            return;
        }
        self.terminal_list.tab = tab;
        self.relist();
        tx.instant();
        tx.scroll_to_y("sidebar-list", 0.);
    }
}
