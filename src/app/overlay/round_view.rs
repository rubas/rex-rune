//! Answer Stack's frame, the same for every pane: who waits and where the round is above, the
//! pane's live terminal or its page in the middle, and below it the bar that answers
//! ([`question_card::bar`]). While only the terminal can answer there is no bar.
use super::{
    look::{self, Frame, RADIUS},
    *,
};
use crate::app::{
    activity::agent_name,
    keycaps, page, project_icons,
    question_card::{self, Place},
    term::{Metrics, Term},
};
use rex_rune::terminal::Cell;

/// Above the terminal's rows, and below the last one.
pub(super) const PADDING: [f32; 2] = [14., 20.];
/// Skip and Close, with the longest shortcut they have by default.
const SLOT: f32 = 112.;
/// The least room to the right of a terminal.
const EDGE: f32 = 24.;

/// Beside the terminal: its first column stands on the grid, and a wide pane may leave it on the
/// right before its type gets smaller.
pub(super) fn terminal_sides(frame: &Frame) -> [f32; 2] {
    [frame.side(), frame.side().min(EDGE)]
}

/// The grid of a pane at its own size, in smaller type when `room` is too narrow for it.
pub(super) fn fitted(s: &Workspace, t: &Term, room: f32) -> Metrics {
    let m = s.metrics();
    let cols = t.frame.as_ref().map_or(1, |f| f.cols.max(1));
    let need = f32::from(cols) * m.cell.0;
    if room <= 0. || need <= room + 0.5 {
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

pub(super) fn view(s: &Workspace, round: &Round, viewport: [f32; 2], px: f32) -> El {
    let frame = Frame::of(viewport);
    let [width, height] = frame.size;
    let who = Who::of(s, round.front());
    let bar = question_card::bar(s, frame.grid, height * 0.6);
    let page = page::content(s);
    let inner = col()
        .w_full()
        .h_full()
        .clip_rounded(RADIUS)
        .child(header(s, round, &who, &frame))
        .child(page.unwrap_or_else(|| {
            terminal_body(s, &round.target(), px, width, Some(terminal_sides(&frame)))
        }))
        .children(bar.map(|bar| bar.mx(frame.side()).my(20.)));
    el().key("answer-stack")
        .role("dialog")
        .label(who.name)
        .size(width, height)
        .fill(rgb(look::surface()))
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
        let tab = find_terminal(s, host, &pane.session, &pane.window, Instant::now());
        let agent = model
            .window_in(&pane.session, Some(&pane.window))
            .and_then(|tab| {
                agent_name(model, &pane.session, tab, &pane.block, s.generated_titles())
            });
        if let Some(name) = agent.or_else(|| Some(tab.as_ref()?.name.clone())) {
            who.name = name;
        }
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

fn header(s: &Workspace, round: &Round, who: &Who, frame: &Frame) -> El {
    let typing = s.types_in_answer_stack() || s.page.has_keyboard();
    // The bar's own keys are the terminal's or the page's while that has the keyboard.
    let chord = |action| keycaps::spell(&s.shortcut_chords(action, &serde_json::Value::Null));
    let (back, skip, close) = match (typing, command_key()) {
        (true, cmd) => (
            chord(ANSWER_STACK_PREV),
            chord(ANSWER_STACK_TOGGLE),
            if cmd { "⇧ Esc" } else { "Shift Esc" },
        ),
        (false, true) => ("⇧ Tab".into(), "Tab".into(), "Esc"),
        (false, false) => ("Shift Tab".into(), "Tab".into(), "Esc"),
    };
    let open = if command_key() {
        "⇧ ⌘ ↵"
    } else {
        "Ctrl Shift ↵"
    };
    let quiet = |words: &str| {
        text(words.to_owned())
            .font(look::body())
            .color(rgb(look::tone(0.75)))
            .truncate()
    };
    let machine = who.machine.as_ref().map(|(icon, label)| {
        row()
            .gap(6.)
            .center_y()
            .child(glyph(icon, 16., rgb(look::tone(0.75))))
            .child(quiet(label))
    });
    // What has no room beside the name wraps below it, out of sight.
    let names = row()
        .flex_wrap()
        .gap(12.)
        .h(22.)
        .clip_rounded(0.)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .child(
            text(who.name.clone())
                .key("answer-stack-name")
                .font(look::title())
                .color(rgb(ink()))
                .truncate()
                .shrink()
                .min_w(0.),
        )
        .children(
            (frame.grid >= look::NARROW).then(|| quiet(&who.project).key("answer-stack-project")),
        )
        .children(machine);
    let inset = project_icons::task_mark_inset(s, &who.project);
    let mark = project_icons::task_mark(s, &who.project, 24. + 2. * inset).mx(-inset);

    let (at, all) = round.position();
    let many = all > 1;
    let back = many.then(|| {
        look::icon_action("answer-stack-back", &look::BACK, "Back", &back, |s, tx| {
            s.answer_stack_step(-1, tx);
        })
    });
    let count = many.then(|| {
        text(format!("{at} of {all}"))
            .key("answer-stack-at")
            .font(look::body())
            .font_features([look::TABULAR])
            .color(rgb(look::tone(0.94)))
    });
    // A dialog's shortcuts are longer. Room for them keeps everything in its place.
    let slot = |action: El| match frame.grid >= look::NARROW {
        true => action.min_w(SLOT).justify_end(),
        false => action,
    };
    let skip = many.then(|| {
        slot(look::action(
            "answer-stack-skip",
            "Skip",
            &skip,
            0.94,
            |s, tx| {
                s.answer_stack_step(1, tx);
            },
        ))
    });
    // Without a bar the way back from a page is here.
    let page = s.page_action().filter(|_| !s.question_card.is_open());
    let page = page.map(|label| {
        let caps = question_card::page_caps();
        look::action("answer-stack-page", label, caps, 0.75, |s, tx| {
            s.switch_page(tx);
        })
    });
    let tab = look::icon_action(
        "answer-stack-tab",
        &look::OPEN,
        "Open tab",
        open,
        |s, tx| {
            s.promote_overlay(tx);
        },
    );
    let close = slot(look::action(
        "answer-stack-close",
        "Close",
        close,
        0.94,
        |s, tx| {
            s.close_overlay(tx);
        },
    ));
    row()
        .key("answer-stack-header")
        .w_full()
        .h(frame.header)
        .px(frame.side())
        .gap(24.)
        .center_y()
        .child(
            row()
                .gap(12.)
                .center_y()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .child(mark)
                .child(names),
        )
        .child(
            row()
                .gap(4.)
                .center_y()
                .children(page::comments(s))
                .child(tab),
        )
        .children(many.then(|| row().gap(4.).center_y().children(back).children(count)))
        .child(
            row()
                .gap(16.)
                .center_y()
                .children(page)
                .children(skip)
                .child(close),
        )
}
