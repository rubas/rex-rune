//! Answer Stack's frame, the same for every pane: who waits and where the round is above, the
//! pane's live terminal or its page in the middle, and below it the bar that answers
//! ([`question_card::bar`]). While only the terminal can answer there is no bar.
use super::*;
use crate::app::{
    activity::{agent_name, tab_name},
    keycaps, page, project_icons,
    question_card::{self, Place, action},
    term::{Metrics, Term},
};
use rex_rune::terminal::Cell;

const MARGIN: f32 = 40.;
const TIGHT_MARGIN: f32 = 12.;
pub(in crate::app) const HEADER: f32 = 52.;
/// Every line of the frame starts here: the name, the terminal's first column, the question.
pub(in crate::app) const EDGE: f32 = 28.;
pub(super) const PADDING: (f32, f32) = (EDGE, 14.);
/// The narrowest terminal area. A wider pane widens the frame, and then gets smaller type.
const COLUMNS: u16 = 100;
pub(in crate::app) const RADIUS: f32 = 14.;

/// The grid of a pane at its own size, in smaller type when `room` is too narrow for it.
pub(super) fn fitted(s: &Workspace, t: &Term, room: f32) -> Metrics {
    let m = s.metrics();
    let cols = t.frame.as_ref().map_or(1, |f| f.cols.max(1));
    let need = f32::from(cols) * m.cell.0;
    if room <= 0. || need <= room {
        return m;
    }
    let size = s.settings.font_size * crate::app::platform::fonts::PT_TO_PX * room / need;
    term::metrics_in(
        (size * 4.).floor() / 4.,
        &s.settings.terminal.font,
        s.fonts.weights,
    )
}

/// Every row of the pane, its last line with text on the bottom edge: right above the question.
pub(super) fn place_grid(grid: El, t: &Term, row: f32) -> El {
    let Some(frame) = &t.frame else {
        return grid;
    };
    let blank = |cell: &Cell| !cell.explicit_bg && cell.text.trim().is_empty();
    let last = frame.cells.iter().rposition(|row| !row.iter().all(blank));
    let cursor = frame.cursor.map(|(_, y)| usize::from(y));
    let below = frame.cells.len() - 1 - last.max(cursor).unwrap_or(0);
    grid.pin(Some(0.), None, Some(0.), Some(-(below as f32) * row))
        // Half a point more, so rounding never loses the last row.
        .h(frame.cells.len() as f32 * row + 0.5)
}

/// The part of the grid there is room for, never half a row at the top.
pub(super) fn whole_rows(s: &Workspace, room: El, grid: El, row: f32) -> El {
    let height = s.round().map_or(0., |round| round.room);
    let mut rows = el()
        .key("answer-stack-rows")
        .pin(Some(0.), None, Some(0.), Some(0.))
        .clip_rounded(0.)
        .child(grid);
    rows = if height > 0. {
        rows.h((height / row).floor() * row)
    } else {
        rows.h_full()
    };
    room.on_layout_tx(|s: &mut Workspace, r, tx| {
        if !s.has_room(r[3]) {
            tx.live_only();
        }
    })
    .child(rows)
}

impl Workspace {
    /// Takes the terminal area's height, and says whether it is new.
    fn has_room(&mut self, height: f32) -> bool {
        self.round_mut()
            .is_some_and(|round| std::mem::replace(&mut round.room, height) != height)
    }

    /// The cell an overlay draws this pane's terminal at.
    pub(super) fn overlay_cell(&self, key: &(HostId, String)) -> (f32, f32) {
        match self.terminals.get(key).filter(|t| t.lent) {
            Some(t) => fitted(self, t, t.rect[2]).cell,
            None => self.metrics().cell,
        }
    }

    /// Answer Stack draws the pane in `rect`, and its program keeps the size its own tab gave
    /// it. False when that changes what is drawn.
    pub(super) fn show_at_own_size(&mut self, key: &(HostId, String), rect: [f32; 4]) -> bool {
        let Some(t) = self.terminals.get_mut(key) else {
            return true;
        };
        let same = t.lent && t.rect[2..] == rect[2..];
        t.lent = true;
        t.rect = rect;
        same
    }
}

/// What the frame can take of the window.
pub(in crate::app) fn room(viewport: [f32; 2]) -> [f32; 2] {
    let margin = if viewport[1] < 900. {
        TIGHT_MARGIN
    } else {
        MARGIN
    };
    viewport.map(|side| (side - 2. * margin).max(1.))
}

pub(super) fn view(s: &Workspace, round: &Round, viewport: [f32; 2], px: f32) -> El {
    let pane = round.front();
    let room = room(viewport);
    let terminal = s.terminals.get(&(pane.host, pane.block.clone()));
    let cols = terminal
        .and_then(|t| t.frame.as_ref())
        .map_or(0, |f| f.cols);
    let cells = f32::from(cols.max(COLUMNS)) * s.metrics().cell.0;
    let page = page::content(s);
    // A page is made for a window, and takes all there is.
    let width = match page {
        Some(_) => room[0],
        None => (cells + 2. * EDGE).ceil().min(room[0]),
    };
    let who = Who::of(s, pane);
    let bar = question_card::bar(s, width - 2. * EDGE, room[1] / 2.);
    let inner = col()
        .w_full()
        .h_full()
        .clip_rounded(RADIUS)
        .child(header(s, round, &who))
        .child(page.unwrap_or_else(|| terminal_body(s, &round.target(), px, width)))
        .children(bar.map(|bar| bar.mx(EDGE).mt(18.).mb(20.)));
    el().key("answer-stack")
        .role("dialog")
        .label(who.name)
        .size(width, room[1])
        .fill(rgb(popover()))
        .radius(RADIUS)
        .continuous_corners()
        .box_shadow(shadow(0., 18., 60., drop_shadow(0.56)))
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Workspace| {})
        .child(inner)
}

/// The agent that waits, the project it is in and, for another machine, which one.
struct Who {
    name: String,
    project: String,
    machine: Option<(&'static rune::Icon, String)>,
}

impl Who {
    fn of(s: &Workspace, pane: &Place) -> Self {
        let mut who = Self {
            name: "Terminal".into(),
            project: String::new(),
            machine: None,
        };
        let Some(host) = s.host_index(pane.host) else {
            return who;
        };
        let config = &s.settings.hosts[host];
        let remote = HostLocality::from_endpoint(&config.endpoint) != HostLocality::Local;
        who.machine = remote.then(|| {
            let icon = machine_icons::icon(config.icon.as_deref());
            (icon, config.label.clone())
        });
        let model = &s.hosts[host].model;
        if let Some(tab) = model.window_in(&pane.session, Some(&pane.window)) {
            let generated = s.generated_titles();
            who.name = agent_name(model, &pane.session, tab, &pane.block, generated)
                .unwrap_or_else(|| tab_name(model, tab, generated));
        }
        let tab = find_terminal(s, host, &pane.session, &pane.window, Instant::now());
        let repo = model.facts(&pane.block).repo;
        let repo = repo.or_else(|| tab.as_ref()?.facts.repo.clone());
        who.project = match repo {
            Some(repo) => project_icons::basename(&repo).to_owned(),
            None => {
                let folder = tab.as_ref().and_then(|tab| tab.folder.as_deref());
                let session = s.session_label(host, &pane.session);
                project_icons::project_key(folder, &session, &who.name)
            }
        };
        who
    }
}

fn header(s: &Workspace, round: &Round, who: &Who) -> El {
    let typing = s.types_in_answer_stack() || s.page.has_keyboard();
    // The bar's own keys are the terminal's or the page's while that has the keyboard.
    let chord = |action| keycaps::spell(&s.shortcut_chords(action, &serde_json::Value::Null));
    let (back, skip, close) = if typing {
        let close = if command_key() {
            "⇧ Esc"
        } else {
            "Shift Esc"
        };
        (
            chord(ANSWER_STACK_PREV),
            chord(ANSWER_STACK_TOGGLE),
            close.into(),
        )
    } else if command_key() {
        ("⇧ Tab".into(), "Tab".into(), "Esc".to_owned())
    } else {
        ("Shift Tab".into(), "Tab".into(), "Esc".to_owned())
    };
    let open = if command_key() {
        "⇧ ⌘ ↵"
    } else {
        "Ctrl Shift ↵"
    };

    let mut left = row()
        .gap(10.)
        .center_y()
        .grow(1.)
        .shrink()
        .min_w(0.)
        // Its edge stands on the edge of the text below.
        .child(
            project_icons::task_mark(s, &who.project, 20.)
                .ml(-project_icons::task_mark_inset(s, &who.project)),
        )
        .child(
            text(who.name.clone())
                .key("answer-stack-name")
                .font(strong(15.).lh(20.))
                .color(rgb(ink()))
                .truncate()
                .shrink(),
        )
        .child(
            text(who.project.clone())
                .key("answer-stack-project")
                .font(ui(13.).lh(20.))
                .color(rgb(muted_on_popover()))
                .truncate()
                .shrink(),
        );
    if let Some((icon, label)) = &who.machine {
        left = left.child(
            row()
                .gap(5.)
                .center_y()
                .shrink()
                .child(glyph(icon, 13., rgb(muted_on_popover())))
                .child(
                    text(label.clone())
                        .font(ui(13.).lh(20.))
                        .color(rgb(muted_on_popover()))
                        .truncate(),
                ),
        );
    }
    let no_bar = !s.question_card.is_open();
    let (at, all) = round.position();
    let moves = (all > 1).then(|| {
        row()
            .gap(14.)
            .center_y()
            .child(action("answer-stack-back", "Back", &back, |s, tx| {
                s.answer_stack_step(-1, tx);
            }))
            .child(
                text(format!("{at} of {all}"))
                    .key("answer-stack-at")
                    .font(medium(13.).lh(20.))
                    .color(rgb(ink()))
                    // The buttons beside it stay in place from one pane to the next.
                    .min_w(40.)
                    .align(Align::Center),
            )
            .child(action("answer-stack-skip", "Skip", &skip, |s, tx| {
                s.answer_stack_step(1, tx);
            }))
    });
    row()
        .key("answer-stack-header")
        .w_full()
        .h(HEADER)
        .px(EDGE)
        .gap(28.)
        .center_y()
        .child(left)
        .children(moves)
        .child(
            row()
                .gap(16.)
                .center_y()
                .children(page::comments(s))
                .children(no_bar.then(|| s.page_action()).flatten().map(|label| {
                    let caps = question_card::page_caps();
                    action("answer-stack-page", label, caps, |s, tx| {
                        s.switch_page(tx);
                    })
                }))
                .child(action("answer-stack-tab", "Open tab", open, |s, tx| {
                    s.promote_overlay(tx);
                }))
                .child(action("answer-stack-close", "Close", &close, |s, tx| {
                    s.close_overlay(tx);
                })),
        )
}
