//! How the question card looks and where it goes: beside the row that asks, under the chip while
//! the sidebar is closed, and inside the window at every size.
use super::{
    FIELD, Shot,
    flow::{self, Asked, Card, Status},
    picture::Picture,
};
use crate::app::{
    activity::{agent_name, naming_block, tab_name},
    activity_sidebar::pane_key,
    overlay::look::{self, action},
    sidebar,
    theme::*,
    toolbar_reveal,
    workspace::{HostId, Workspace},
};
use rex_rune::{
    connection::questions::{Choice, Question, Refused},
    keymap::command_key,
};
use rune::{
    Align, Color, Cursor, Cx, El, PixelsWrap, ScrollSpec, Side, TextStyle, Tx, col, el, row, text,
};
use rune_kit::{TextArea, TextAreaMetrics};
use std::hash::{DefaultHasher, Hash, Hasher};

/// What is asked, with the choices: it scrolls in a low window, and the reply stays below it.
pub(super) const ASKED: &str = "question-asked";
const COMMENTS_GO_ALONG: &str = "We'll send your comments with your answer.";
const WIDTH: f32 = 600.;
const PADDING: f32 = 20.;
const RADIUS: f32 = 14.;
/// Between the card and what it belongs to, and between two choices.
const GAP: f32 = 12.;
/// Between two choices side by side in the bar.
const PAIR_GAP: f32 = 8.;
/// Beside a question that has a page or pictures: room for both of the terminal's actions, so the
/// question wraps the same in every view.
const ACTIONS: f32 = 368.;
/// Between the card and the window's edges.
const MARGIN: f32 = 8.;
/// The side of the square that, turned and half under the card, points at the row.
const TIP: f32 = 14.;
const PICTURE: f32 = 226.;
/// A choice of one line.
const LABEL: f32 = 48.;
/// Around a choice's number and words, and between them.
const INSET: f32 = 12.;
/// The card without its pictures: a line of question, of reason and of labels, and the reply.
const AROUND_PICTURES: f32 = 200.;

/// The keys the row that asks may have, by the sidebar that shows it.
pub(super) fn row_keys(s: &Workspace) -> Vec<String> {
    let Some(card) = s.question_card.flow.card() else {
        return Vec::new();
    };
    let place = &card.asked.place;
    let Some(host) = s
        .host_index(place.host)
        .filter(|_| s.effective_sidebar_open())
    else {
        return Vec::new();
    };
    let tab = format!("{host}:{}:{}", place.session, place.window);
    if s.activity_sidebar() {
        let epoch = s.hosts[host].model.activity_epoch;
        vec![pane_key(place.host, epoch, &place.block)]
    } else if s.by_state() {
        vec![format!("terminal:{tab}")]
    } else if s.focus_rail_active() {
        s.settings
            .pinned_tabs
            .iter()
            .filter(|pin| pin.window == place.window && s.pin_host(pin) == Some(host))
            .map(crate::app::focus_rail::pinned_row_key)
            .chain([format!("live:{tab}")])
            .map(|key| format!("focus-row:{key}"))
            .collect()
    } else if s.settings.vertical_tabs {
        vec![format!("sidebar-tab:{tab}")]
    } else {
        vec![format!("session:{host}:{}", place.session)]
    }
}

/// The fill of the row whose question the card shows.
pub(in crate::app) fn row_fill(s: &Workspace, host: usize, window: &str) -> Option<Color> {
    let id = s.hosts[host].id;
    let asks = s.question_at(|p| p.host == id && p.window == window);
    asks.then(asking_fill)
}

/// The same for a session's row, while the toolbar has the tabs.
pub(in crate::app) fn session_fill(s: &Workspace, host: usize, session: &str) -> Option<Color> {
    let id = s.hosts[host].id;
    let asks = !s.settings.vertical_tabs && s.question_at(|p| p.host == id && p.session == session);
    asks.then(asking_fill)
}

/// The same for a pane's row in Activity.
pub(in crate::app) fn pane_fill(s: &Workspace, host: HostId, block: &str) -> Option<Color> {
    let asks = s.question_at(|p| p.host == host && p.block == block);
    asks.then(asking_fill)
}

fn asking_fill() -> Color {
    rgb(warning()).alpha(0.15)
}

enum Spot {
    /// Beside a sidebar row, this far from it.
    Row(String, f32),
    Chip,
    /// Where the card last stood beside its row or chip. The row leaves or moves once the
    /// question no longer waits in its pane, such as while its host is offline.
    Stay(Seat),
    /// Its row is not on screen: folded away, filtered or scrolled out.
    Corner(f32, f32),
}

/// Where a pane's card stood beside its row or chip, and who it said asks there.
#[derive(Clone)]
pub(super) struct Seat {
    block: String,
    at: [f32; 2],
    from: Option<String>,
}

fn anchor(s: &Workspace, cx: &Cx<Workspace>) -> Option<Spot> {
    if let Some(list) = cx.window_layout("sidebar-list") {
        let row = row_keys(s).into_iter().find_map(|key| {
            let r = cx.window_layout(&key)?;
            let middle = r[1] + r[3] / 2.;
            (middle > list[1] && middle < list[1] + list[3]).then_some((key, r[0] + r[2]))
        });
        if let Some((key, right)) = row {
            return Some(Spot::Row(
                key,
                sidebar::width(s) - right / s.ui_scale() + GAP,
            ));
        }
    }
    let chip = !s.effective_sidebar_open() && cx.window_layout("activity-chip").is_some();
    chip.then_some(Spot::Chip)
}

/// Where the terminals start.
fn left(s: &Workspace) -> f32 {
    if s.effective_sidebar_open() {
        sidebar::width(s)
    } else {
        0.
    }
}

fn spot(s: &Workspace, card: &Card, cx: &Cx<Workspace>) -> Spot {
    let left = left(s);
    let seat = s.question_card.seat.as_ref();
    let seat = seat.filter(|seat| seat.block == card.asked.place.block);
    let anchor = anchor(s, cx).filter(|_| seat.is_none() || s.question_card.flow.waiting());
    anchor
        .or_else(|| {
            let mut seat = seat?.clone();
            seat.at[0] = seat.at[0].max(left + GAP);
            Some(Spot::Stay(seat))
        })
        .unwrap_or_else(|| Spot::Corner(left + GAP, toolbar_reveal::shown_height(s) + MARGIN))
}

/// The card with the layer that takes a press beside it, and the tip that points at its row.
pub(in crate::app) fn view(s: &Workspace, viewport: [f32; 2], cx: &Cx<Workspace>) -> Vec<El> {
    let Some(card) = s.question_card.flow.card() else {
        return Vec::new();
    };
    if s.is_answer_stack_open() || s.page.is_shown() {
        return Vec::new();
    }
    let (spot, left) = (spot(s, card, cx), left(s));
    let top = toolbar_reveal::shown_height(s);
    let room = viewport[0]
        - MARGIN
        - match &spot {
            Spot::Chip => MARGIN,
            Spot::Stay(seat) => seat.at[0],
            _ => left + GAP,
        };
    let width = room.clamp(1., WIDTH);
    let height = viewport[1]
        - MARGIN
        - match &spot {
            Spot::Corner(_, y) => *y,
            Spot::Chip => top + MARGIN,
            Spot::Row(..) | Spot::Stay(_) => MARGIN,
        };
    let tip = el()
        .key("question-tip")
        .size(TIP, TIP)
        .radius(2.)
        .rotate(std::f32::consts::FRAC_PI_4)
        .fill(rgb(popover()))
        .motion(STILL)
        .transition(no_presence())
        .inert();
    // A pane's row says who asks. So does a tab's, unless it goes by another agent.
    let from = match &spot {
        Spot::Row(..) if s.activity_sidebar() => None,
        Spot::Row(row, _) => asker(s, card, !row.starts_with("session:")),
        // Its pane may be gone, and its tab go by another agent.
        Spot::Stay(seat) => seat.from.clone(),
        Spot::Chip | Spot::Corner(..) => asker(s, card, false),
    };
    let mut body = card_view(s, card, from.clone(), width, height);
    if matches!(spot, Spot::Row(..) | Spot::Chip) {
        let block = card.asked.place.block.clone();
        body = body.on_layout(move |s: &mut Workspace, r| {
            let scale = s.ui_scale();
            s.question_card.seat = Some(Seat {
                block: block.clone(),
                at: [r[0] / scale, r[1] / scale],
                from: from.clone(),
            });
        });
    }
    let mut seat_mark = None;
    let (body, tip) = match spot {
        Spot::Row(row, gap) => (
            body.anchored_fit(row.clone(), Side::Right, Align::Start, gap)
                .anchored_margin(MARGIN),
            Some(tip.anchored(row, Side::Right, Align::Center, gap - TIP / 2.)),
        ),
        Spot::Chip => (
            body.anchored_fit("activity-chip", Side::Bottom, Align::End, GAP)
                .anchored_margin(MARGIN),
            Some(tip.anchored("activity-chip", Side::Bottom, Align::Center, GAP - TIP / 2.)),
        ),
        // Fitted from a point, not placed on it: a line under the reply must not push the card
        // out of the window.
        Spot::Stay(Seat { at: [x, y], .. }) => {
            seat_mark = Some(
                el().key("question-seat")
                    .absolute(x, y)
                    .size(0., 0.)
                    .inert(),
            );
            let body = body.anchored_fit("question-seat", Side::Right, Align::Start, 0.);
            (body.anchored_margin(MARGIN), None)
        }
        Spot::Corner(x, y) => (body.absolute(x, y), None),
    };
    let away = el()
        .key("question-dismiss")
        .absolute(left, top)
        .size((viewport[0] - left).max(0.), (viewport[1] - top).max(0.))
        .preserve_focus_on_press(true)
        .on_press(|s: &mut Workspace, tx: &mut Tx| {
            s.close_question(tx);
        })
        .on_secondary_press(|s: &mut Workspace, _, tx| {
            s.close_question(tx);
        });
    [Some(away), seat_mark, Some(body), tip]
        .into_iter()
        .flatten()
        .collect()
}

/// Who asks: the agent in the pane, else its tab. Beside the tab's row, only an agent that the
/// tab does not go by.
fn asker(s: &Workspace, card: &Card, beside_tab: bool) -> Option<String> {
    let place = &card.asked.place;
    let model = &s.hosts[s.host_index(place.host)?].model;
    let tab = model.window_in(&place.session, Some(&place.window))?;
    let generated = s.generated_titles();
    let agent = agent_name(model, &place.session, tab, &place.block, generated);
    if beside_tab {
        return agent.filter(|_| naming_block(model, tab) != Some(&place.block));
    }
    Some(agent.unwrap_or_else(|| tab_name(model, tab, generated)))
}

fn card_view(s: &Workspace, card: &Card, from: Option<String>, width: f32, height: f32) -> El {
    let flow::Asked { place, question } = &card.asked;
    let mut words = words(question);
    if let Some(from) = from {
        let from = text(from)
            .key("question-from")
            .font(medium(12.5).lh(18.))
            .color(rgb(muted_on_popover()))
            .truncate();
        words = col().gap(4.).w_full().child(from).child(words);
    }
    let mut asked = col()
        .key(ASKED)
        .w_full()
        .px(PADDING)
        .pt(PADDING)
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(words);
    if !question.choices.is_empty() {
        asked = asked.child(choices(s, card, width - 2. * PADDING, height).mt(16.));
    }
    let status = s.question_card.flow.status();
    let open = action(
        "question-terminal",
        "Open terminal",
        terminal_caps(),
        0.80,
        |s, tx| {
            s.open_terminal_of_question(tx);
        },
    );
    let page = s.view_action().map(|label| {
        let caps = page_caps();
        action("question-page", label, caps, 0.80, |s, tx| {
            s.open_answer_stack(tx)
        })
    });
    let beside = row().gap(16.).center_y().children(page).child(open);
    let mut frame = col()
        // Keyed by pane: another question's card is another card, which reports its own place.
        .key(format!("question-card:{}", place.block))
        .role("dialog")
        .label(question.text.clone())
        .w(width)
        .max_h(height.max(1.))
        .radius(RADIUS)
        .continuous_corners()
        .fill(rgb(popover()))
        .box_shadow(shadow(0., 18., 60., drop_shadow(0.56)))
        .preserve_focus_on_press(true)
        .motion(STILL)
        .transition(no_presence())
        .child(asked)
        .child(
            row()
                .key("question-reply-row")
                .gap(16.)
                .center_y()
                .mx(PADDING)
                .mt(12.)
                .child(reply(card, &status))
                .child(beside),
        );
    if let Some(line) = says(s, place.host, &status) {
        frame = frame.child(line.mx(PADDING).mt(10.));
    }
    frame.pb(PADDING)
}

/// Below the terminal or the page in Answer Stack: the question, the reason, the answers side by
/// side and the reply, all as wide as each other. None while only the terminal can answer.
pub(in crate::app) fn bar(s: &Workspace, width: f32, height: f32) -> Option<El> {
    let card = s.question_card.flow.card()?;
    let flow::Asked { place, question } = &card.asked;
    let status = s.question_card.flow.status();
    let label = if s.types_in_answer_stack() {
        "Back to the question"
    } else {
        "Type in terminal"
    };
    let switch = action(
        "question-terminal",
        label,
        terminal_caps(),
        0.75,
        |s, tx| {
            s.switch_answer_stack_typing(tx);
        },
    );
    let next = s.view_action().map(|label| {
        action("question-page", label, page_caps(), 0.75, |s, tx| {
            s.switch_view(tx);
        })
    });
    let covered = s.page.is_shown() || s.shows_pictures();
    let wide = width >= look::NARROW;
    let reserved = if next.is_some() && wide { ACTIONS } else { 0. };
    let actions = row()
        .gap(16.)
        .justify_end()
        .min_w(reserved)
        .children((!covered).then_some(switch))
        .children(next);
    let head = row()
        .w_full()
        .gap(24.)
        .items_baseline()
        .child(asks(question).grow(1.).shrink().min_w(0.));
    let (head, below) = if wide {
        (head.child(actions), None)
    } else {
        (head, Some(actions))
    };
    let mut asked = col()
        .key(ASKED)
        .w_full()
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(head)
        .children(why(question).map(|why| why.mt(4.)));
    if !question.choices.is_empty() {
        asked = asked.child(lines(s, card, width).mt(16.));
    }
    let before_reply = if question.choices.is_empty() {
        16.
    } else {
        12.
    };
    let bar = col()
        .key(format!("question-bar:{}", place.block))
        .role("group")
        .label(question.text.clone())
        .w(width)
        .max_h(height.max(1.))
        .motion(STILL)
        .transition(no_presence())
        .child(asked)
        .child(open_reply(card, &status).mt(before_reply))
        .children(below.map(|actions| actions.w_full().mt(12.)))
        .children(says(s, place.host, &status).map(|line| line.mt(10.)));
    Some(bar)
}

fn asks(question: &Question) -> El {
    text(question.text.clone())
        .key("question-text")
        .font(look::headline())
        .color(rgb(ink()))
        .wrap()
        .max_lines(6)
}

fn why(question: &Question) -> Option<El> {
    let why = text(question.why.clone()?)
        .key("question-why")
        .font(look::body())
        .color(rgb(look::tone(0.80)))
        .wrap()
        .max_lines(8);
    Some(why)
}

fn words(question: &Question) -> El {
    col()
        .gap(4.)
        .w_full()
        .child(asks(question))
        .children(why(question))
}

/// What the person must know about their answer, or about the page behind the question.
fn says(s: &Workspace, host: HostId, status: &Option<Status>) -> Option<El> {
    let host = s
        .host_index(host)
        .map_or("This server", |host| s.settings.hosts[host].label.as_str());
    let status = status.as_ref().map(|status| status_line(status, host));
    let missing = s.page_failed().map(|why| {
        let words = format!("{why} You can still answer.");
        (words, warning_on_tint())
    });
    // Over the page itself, its header counts them.
    let comments = s.comments_waiting() > 0 && !s.page.is_shown();
    let comments = comments.then(|| (COMMENTS_GO_ALONG.to_owned(), muted_on_popover()));
    let (words, tone) = status.or(missing).or(comments)?;
    let line = text(words)
        .key("question-status")
        .role("status")
        .font(ui(12.5).lh(18.))
        .color(rgb(tone))
        .wrap();
    Some(line)
}

/// How many choices share a line: as many as fit with their words on one line, and never one alone
/// on the last.
fn columns(choices: &[Choice], width: f32) -> usize {
    let all = choices.len();
    let widest = match width {
        w if w >= 1100. => 4,
        w if w >= look::NARROW => 3,
        _ => 2,
    };
    let fits = |columns: usize| {
        let room = share(width, columns) - 3. * INSET - look::NUMBER;
        let one_line = |c: &Choice| look::fits(&c.label, look::title(), room);
        choices.iter().all(one_line)
    };
    (3..=all.min(widest))
        .rev()
        .find(|columns| all % columns != 1 && fits(*columns))
        .unwrap_or(all.min(2))
}

/// The width of each of so many beside each other.
fn share(width: f32, columns: usize) -> f32 {
    let gaps = PAIR_GAP * (columns - 1) as f32;
    ((width - gaps) / columns as f32).max(1.)
}

/// The choices of one question. Another question's are other elements, so a press that began
/// before it came does nothing.
fn choices_of(asked: &Asked, live: bool) -> El {
    let mut hasher = DefaultHasher::new();
    asked.hash(&mut hasher);
    col()
        .key(format!("question-choices:{:x}", hasher.finish()))
        .w_full()
        .opacity(if live { 1. } else { 0.5 })
        .transition(no_presence())
        .instant_entrances()
}

/// Whether a digit picks a choice in Answer Stack. It is the terminal's or the page's while that has
/// the keyboard, and counts a moment after the question came.
pub(super) fn digits_count(s: &Workspace) -> bool {
    let away = s.types_in_answer_stack() || s.page.has_keyboard();
    s.question_card.flow.answerable() && !away && !s.answer_stack_is_new()
}

/// The choices, as wide as each other.
fn lines(s: &Workspace, card: &Card, width: f32) -> El {
    let question = &card.asked.question;
    let live = s.question_card.flow.answerable();
    let counts = digits_count(s);
    let columns = columns(&question.choices, width);
    let each = share(width, columns);
    let lines = question.choices.chunks(columns).enumerate();
    let lines = lines.map(|(line, choices)| {
        let choices = choices.iter().enumerate();
        row().w_full().gap(PAIR_GAP).children(
            choices
                .map(|(i, choice)| option(line * columns + i, choice, None, live, counts).w(each)),
        )
    });
    choices_of(&card.asked, live).gap(PAIR_GAP).children(lines)
}

fn status_line(status: &Status, host: &str) -> (String, u32) {
    match status {
        Status::Sending => ("Sending…".into(), muted_on_popover()),
        Status::Unsure => (
            "Your answer may not have arrived. Check the terminal.".into(),
            warning_on_tint(),
        ),
        Status::Offline => (
            format!("{host} is offline. You can answer once it's back."),
            warning_on_tint(),
        ),
        Status::Closed => (
            "This question has closed. Your text is still here.".into(),
            warning_on_tint(),
        ),
        Status::Changed => (
            "The question changed while you were typing.".into(),
            warning_on_tint(),
        ),
        Status::NotSent(Refused::Server(why)) => (
            format!("Your answer wasn't sent: {why}"),
            danger_on_popover(),
        ),
        Status::NotSent(Refused::TooLong) => (
            "Your answer wasn't sent because it's too long. Make it shorter.".into(),
            danger_on_popover(),
        ),
        Status::NotSent(_) => (
            "Your answer wasn't sent. Try again.".into(),
            danger_on_popover(),
        ),
    }
}

fn choices(s: &Workspace, card: &Card, width: f32, height: f32) -> El {
    let question = &card.asked.question;
    let live = s.question_card.flow.answerable();
    // None for a choice that shows its words alone.
    let shots: Vec<Option<&Shot>> = question
        .choices
        .iter()
        .map(|choice| {
            let path = choice.picture.as_deref()?;
            s.shot(&card.asked.place, &question.stamp, path)
                .filter(|shot| !matches!(shot, Shot::Missing))
        })
        .collect();
    let pictured = shots.iter().flatten().count();
    let rows = pictured.div_ceil(2).max(1) as f32;
    let plain = (shots.len() - pictured) as f32;
    // A window too low for the pictures shows less of each before the choices scroll.
    let left = height - AROUND_PICTURES - plain * (LABEL + GAP);
    let tallest = (left / rows - LABEL - GAP).clamp(72., PICTURE);
    let half = ((width - GAP) / 2.).max(1.);
    let mut list = choices_of(&card.asked, live).gap(GAP);
    let mut at = 0;
    while at < question.choices.len() {
        if shots[at].is_none() {
            list = list.child(option(at, &question.choices[at], None, live, live).w_full());
            at += 1;
            continue;
        }
        let pair: Vec<usize> = (at..question.choices.len().min(at + 2))
            .take_while(|i| shots[*i].is_some())
            .collect();
        // A wide picture shows whole, and a tall one from its top.
        let tall = pair
            .iter()
            .map(|i| match shots[*i] {
                Some(Shot::Ready(picture)) => placed(picture, half)[1],
                _ => tallest,
            })
            .fold(48_f32, f32::max)
            .min(tallest);
        at += pair.len();
        list = list.child(row().w_full().gap(GAP).children(pair.into_iter().map(|i| {
            option(
                i,
                &question.choices[i],
                shots[i].map(|shot| (shot, [half, tall])),
                live,
                live,
            )
            .w(half)
        })));
    }
    list
}

/// A picture's size across a choice `width` wide, never drawn larger than it is.
fn placed(picture: &Picture, width: f32) -> [f32; 2] {
    let scale = (width / picture.size[0]).min(1.);
    picture.size.map(|side| side * scale)
}

fn option(
    at: usize,
    choice: &Choice,
    shot: Option<(&Shot, [f32; 2])>,
    live: bool,
    counts: bool,
) -> El {
    let n = at + 1;
    let label = row()
        .w_full()
        .min_h(LABEL)
        .px(INSET)
        .py(INSET)
        .gap(INSET)
        .child(look::number(n, counts))
        .child(
            text(choice.label.clone())
                .key(format!("question-label:{n}"))
                .font(look::title())
                .color(rgb(ink()))
                .wrap()
                .grow(1.)
                .shrink()
                .min_w(0.)
                // The number stands beside the first line.
                .mt((look::NUMBER - look::LINE) / 2.),
        );
    let mut option = col()
        .key(format!("question-choice:{n}"))
        .role("button")
        .label(format!("{n}. {}", choice.label))
        .radius(10.)
        .continuous_corners()
        .fill(look::raised(0.))
        .preserve_focus_on_press(true)
        .tab_index(-1);
    if live {
        option = option
            .cursor(Cursor::Pointer)
            .hover_fill(look::raised(0.05))
            .press_fill(look::raised(0.09))
            .on_press(move |s: &mut Workspace, tx: &mut Tx| s.choose_answer(n, tx));
    }
    if let Some((shot, [w, h])) = shot {
        let mut frame = el()
            .key(format!("question-picture:{n}"))
            .size(w, h)
            .fill(tint(0.04))
            .inert();
        if let Shot::Ready(picture) = shot {
            let [pw, ph] = placed(picture, w);
            let place = [(w - pw) / 2., ((h - ph) / 2.).max(0.), pw, ph];
            frame = frame.pixels_wrap(&picture.pixels, place, PixelsWrap::Extend);
        }
        option = option.clip_rounded(10.).child(frame);
    }
    option.child(label)
}

fn terminal_caps() -> &'static str {
    if command_key() { "⌘ ↵" } else { "Ctrl ↵" }
}

pub(in crate::app) fn page_caps() -> &'static str {
    if command_key() { "⌘ R" } else { "Ctrl R" }
}

/// The reply in Answer Stack: no box of its own, its text on the grid.
fn open_reply(card: &Card, status: &Option<Status>) -> El {
    let style = TextStyle::new(17., 500.).lh(26.);
    row()
        .w_full()
        .child(field(card, status, style, [1, 8]).mx(-FIELD_PAD))
}

/// Around the text of a reply.
const FIELD_PAD: f32 = 11.;

/// The reply on the card.
fn reply(card: &Card, status: &Option<Status>) -> El {
    row()
        .key("question-reply-well")
        .grow(1.)
        .min_w(0.)
        // The field has room of its own.
        .px(INSET - FIELD_PAD)
        .radius(10.)
        .continuous_corners()
        .fill(rgb(look::well()))
        .child(field(card, status, look::body(), [1, 5]).w_full())
}

fn field(card: &Card, status: &Option<Status>, style: TextStyle, lines: [usize; 2]) -> El {
    let mut kit = palette().kit().clone();
    kit.metrics.text_area = Some(TextAreaMetrics {
        style,
        padding: FIELD_PAD,
    });
    // It grows with a pasted text or Shift+Enter, and the whole of it goes as one answer.
    TextArea::new(&card.reply)
        .plain()
        .auto_grow(lines[0], lines[1])
        .placeholder(if card.asked.question.choices.is_empty() {
            "Type a reply"
        } else {
            "Or type a reply"
        })
        .label("Reply")
        .read_only(*status == Some(Status::Sending))
        .on_edit(|s: &mut Workspace| s.question_card.flow.reply_mut())
        .on_key(super::key)
        // A click into it takes the keyboard from Answer Stack's terminal.
        .on_focus_change(|s: &mut Workspace, focused, _: &mut Tx| {
            if focused {
                s.type_in_answer_stack(false);
            }
        })
        .width(None)
        .build(&kit)
        .key(FIELD)
        .grow(1.)
}
