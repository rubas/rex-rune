//! The sidebar that lists terminals by state.
use super::*;
use crate::app::{
    list_tabs,
    terminal_list::{Group, OPEN_ROW, SECTION_GAP, at_foot},
    terminals::Section,
};
use rune::{GrowthSpec, ScrollPos};

/// The height of the Back to button with the space around it.
const BACK: f32 = 42.;
const FADE: f32 = 16.;

/// Rebuild only when the selected row crosses an edge of the visible strip.
/// Center inside that strip so neither sticky section can cover the target.
pub(super) fn return_to_task(
    cx: &Cx<Workspace>,
    key: &str,
    name: &str,
    top: f32,
    bottom: f32,
) -> Option<El> {
    let origin = cx.layout_with("sidebar-list", |r| r[1])?;
    let above = cx.window_layout_with(key, move |r| {
        let center = r[1] + r[3] / 2. - origin;
        if center < top {
            Some(true)
        } else if center > bottom {
            Some(false)
        } else {
            None
        }
    })??;
    let center = cx.layout_with(key, |r| r[1] + r[3] / 2.)? - origin;
    let offset = (center - (top + bottom) / 2.).max(0.);
    let l = list_inks();
    let label = format!("Back to {name}");
    let button = row()
        .key("return-to-task")
        .h(30.)
        .radius(8.)
        .pl(4.5)
        .pr(8.)
        .gap(6.)
        .center_y()
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .fill(rgb(l.rail))
        .border(1., rgb(l.guide))
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .wheel_scrolls("sidebar-list")
        .on_press(move |_: &mut Workspace, tx: &mut Tx| tx.scroll_to_y("sidebar-list", offset))
        .child(
            glyph(if above { &STEP_UP } else { &STEP_DOWN }, 16., rgb(l.sec))
                .group_color(rgb(l.ink)),
        )
        .child(
            text(label)
                .font(medium(12.))
                .color(rgb(l.ink))
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    Some(
        col()
            .pin(
                Some(0.),
                Some(if above { top } else { bottom - BACK }),
                Some(0.),
                None,
            )
            .h(BACK)
            // The fixed header already leaves a gap below its last row.
            .pt(if above && top > 0. { 0. } else { 6. })
            .px(crate::app::terminal_list::INSET)
            .fill(rgb(l.rail))
            .wheel_scrolls("sidebar-list")
            .preserve_focus_on_press(true)
            .on_press(|_: &mut Workspace| {})
            .child(button),
    )
}

/// What stays put at the two ends of the list, and only while a whole row of the other
/// sections stays clear between them.
pub(in crate::app) struct Ends {
    top: Group,
    above: f32,
    below: f32,
    /// The first section that stays put at the foot.
    pub foot_from: usize,
    overflow: bool,
    /// The room that the sections leave, above the foot.
    extra: f32,
}

impl Ends {
    pub fn of(sections: &[(Group, f32)], room: f32) -> Self {
        let height = sections.iter().map(|(_, h)| h).sum::<f32>()
            + SECTION_GAP * sections.len().saturating_sub(1) as f32;
        let overflow = room > 0. && height > room + 0.5;
        let top = if sections.first().is_some_and(|(g, _)| *g == Group::Pinned) {
            Group::Pinned
        } else {
            Group::Activity(Section::NeedsYou)
        };
        let clear = |taken: f32| overflow && room - taken >= OPEN_ROW + BACK + FADE;
        let above = sections
            .iter()
            .find(|(g, _)| *g == top)
            .map(|(_, h)| h + SECTION_GAP)
            .filter(|h| clear(*h))
            .unwrap_or_default();
        // From the end: Snoozed whenever it fits, and those above it up to half of the room, so
        // a long open Running scrolls with the rest.
        let mut below = 0.;
        let mut foot_from = sections.len();
        for (i, (section, h)) in sections.iter().enumerate().rev() {
            let snoozed = *section == Group::Activity(Section::Snoozed);
            let height = below + h + SECTION_GAP;
            if !at_foot(*section) || !clear(above + height) || !snoozed && height > room / 2. {
                break;
            }
            below = height;
            foot_from = i;
        }
        Self {
            top,
            above,
            below,
            foot_from,
            overflow,
            extra: (room - height).max(0.),
        }
    }
}

/// Leave Running, Watching and Snoozed at the foot.
pub(super) fn panel(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    use crate::app::terminal_list::{key, list};
    const SOLID: f32 = 4.;
    const CLEAR: f32 = 10.;
    const FOLD: rune::Spring = rune::Spring::new(0.18, 0.);
    let tab = s.list_tab();
    let sections = list(s, std::time::Instant::now(), cx);
    let l = list_inks();
    let width = width(s);
    let room = cx
        .layout_size("sidebar-body")
        .map_or(0., |[_, height]| height);
    let heights: Vec<_> = sections.iter().map(|d| (d.section, d.height)).collect();
    let Ends {
        top,
        above,
        below,
        foot_from,
        overflow,
        extra,
    } = Ends::of(&heights, room);
    // The first part keeps its gap whether or not it stays put, so that a fold that ends the
    // overflow moves nothing.
    let leads = sections.len() > 1 && sections[0].section == top;
    let mut content = col()
        .key("sidebar-content")
        .growth(GrowthSpec::default())
        .instant_entrances();
    let mut back = None;
    let foot_starts = sections.iter().position(|d| at_foot(d.section));
    let mut under = below;
    for (i, d) in sections.into_iter().enumerate() {
        let head = above > 0. && d.section == top;
        let foot = i >= foot_from;
        if overflow
            && !head
            && !foot
            && let Some((key, name)) = &d.current
        {
            back = return_to_task(cx, key, name, above, room - below - FADE);
        }
        let mut slot = col()
            .key(format!("terminal-slot:{}", key(d.section)))
            .fold_glide(FOLD)
            .fold_feather(0.);
        if head || foot {
            slot = slot
                .preserve_focus_on_press(true)
                .on_press(|_: &mut Workspace| {})
                .child(
                    el().key("cover")
                        .transition(crate::app::theme::no_presence())
                        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                        .fill(rgb(l.rail))
                        .inert(),
                );
        }
        if head {
            slot = slot.sticky_top(0.).child(
                el().key("sidebar-fade-top")
                    .pin(Some(0.), None, Some(0.), Some(-FADE))
                    .h(FADE)
                    .gradient(rgb(l.rail), rgb(l.rail).alpha(0.))
                    .stuck_reveal(FADE)
                    .inert(),
            );
        } else if foot {
            under -= d.height + SECTION_GAP;
            slot = slot.sticky_bottom(under).pt(SECTION_GAP);
            if i == foot_from {
                slot = slot.mt(FADE);
            }
        } else {
            let mut gap = if i == 0 || (i == 1 && leads) {
                0.
            } else {
                SECTION_GAP
            };
            if foot_starts == Some(i) {
                gap += extra;
            }
            slot = slot.pt(gap);
        }
        if i == 0 && leads {
            slot = slot.pb(SECTION_GAP);
        }
        content = content.child(slot.child(d.el));
    }
    if let Some(tab) = tab
        && heights.is_empty()
    {
        content = content.children(list_tabs::nothing(s, tab));
    }
    if overflow && below == 0. {
        content = content.pb(FADE);
    }
    let mut list = col()
        .key("sidebar-list")
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(content);
    let mut body = col().key("sidebar-body").grow(1.).min_h(0.);
    // Fade out the scrolling rows above the foot.
    if overflow && room > 2. * CLEAR {
        let fade = col()
            .pin(Some(0.), Some(room - below - FADE), Some(0.), None)
            .h(FADE)
            .child(
                el().key("sidebar-fade")
                    .h(FADE - SOLID)
                    .gradient(rgb(l.rail).alpha(0.), rgb(l.rail))
                    .inert(),
            )
            // Where nothing of a row shows, a press is the fade's own, as between the rows of
            // a part that stays put.
            .child(
                el().key("sidebar-fade-floor")
                    .h(SOLID)
                    .fill(rgb(l.rail))
                    .preserve_focus_on_press(true)
                    .on_press(|_: &mut Workspace| {})
                    .wheel_scrolls("sidebar-list")
                    .a11y_hidden(),
            );
        let thumb = s.sidebar_fx.thumb.clone();
        let x = width - 3.;
        let shown = room - above - below;
        let track = shown - 2. * CLEAR;
        list = list.on_scroll_offset(move |p: ScrollPos| {
            let content = shown + p.max[1];
            let h = (track * shown / content.max(1.)).round().min(track);
            let y = track * p.offset[1] / content.max(1.);
            thumb.set([x, above + CLEAR + y, 2., h]);
        });
        body = body.child(list).child(fade).child(
            el().absolute(0., 0.)
                .size(2., 16.)
                .radius(1.)
                .fill(rgb(l.thumb))
                .live_rect(&s.sidebar_fx.thumb)
                .inert(),
        );
    } else {
        body = body.child(list);
    }
    if let Some(back) = back {
        body = body.child(back);
    }
    let body = crate::app::still::watch(body);
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .pt(if tab.is_some() { 0. } else { 10. })
        .pb(10.)
        .children(tab.map(|tab| list_tabs::view(s, tab)))
        .child(body)
        .child(crate::app::projects::server_buttons(s))
}
