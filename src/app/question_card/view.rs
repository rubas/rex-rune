//! How a question looks in Answer Stack, below the terminal, the pictures or the page.
use super::{
    FIELD,
    flow::{self, Asked, Card, Status},
};
use crate::app::{
    overlay::look::{self, action},
    spoken,
    theme::*,
    workspace::{HostId, Workspace},
};
use rex_rune::{
    connection::questions::{Choice, Question, Refused},
    keymap::command_key,
};
use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, col, row, text};
use rune_kit::{TextArea, TextAreaMetrics};
use std::hash::{DefaultHasher, Hash, Hasher};

/// What is asked, with the choices: it scrolls in a low window, and the reply stays below it.
pub(super) const ASKED: &str = "question-asked";
const COMMENTS_GO_ALONG: &str = "We'll send your comments with your answer.";
/// Between two choices side by side.
const PAIR_GAP: f32 = 8.;
/// Beside a question that has a page or pictures: room for both of the terminal's actions, so the
/// question wraps the same in every view.
const ACTIONS: f32 = 368.;
/// A choice of one line.
const LABEL: f32 = 48.;
/// Around a choice's number and words, and between them.
const INSET: f32 = 12.;
/// Around the text of the reply.
const REPLY: f32 = 11.;
/// The height of its lines.
const LINE: f32 = 26.;
/// What a long reply leaves of a low bar, so that what is asked still shows above it.
const ABOVE_REPLY: f32 = 170.;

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
        .child(reply(s, card, &status, height).mt(before_reply))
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
    // Over the page or the pictures themselves, the header counts them.
    let covered = s.page.is_shown() || s.shows_pictures();
    let comments = s.comments_waiting() > 0 && !covered;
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
            choices.map(|(i, choice)| option(line * columns + i, choice, live, counts).w(each)),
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

fn option(at: usize, choice: &Choice, live: bool, counts: bool) -> El {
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
    option.child(label)
}

fn terminal_caps() -> &'static str {
    if command_key() { "⌘ ↵" } else { "Ctrl ↵" }
}

pub(in crate::app) fn page_caps() -> &'static str {
    if command_key() { "⌘ R" } else { "Ctrl R" }
}

/// The reply has no box of its own, and its text stands on the grid.
fn reply(s: &Workspace, card: &Card, status: &Option<Status>, height: f32) -> El {
    let mut kit = palette().kit().clone();
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: TextStyle::new(17., 500.).lh(LINE),
        padding: REPLY,
    });
    // It grows with a pasted text or Shift+Enter, and the whole of it goes as one answer.
    let most = ((height - ABOVE_REPLY) / LINE).clamp(1., 8.) as usize;
    let field = TextArea::new(&card.reply)
        .plain()
        .auto_grow(1, most)
        .placeholder(
            if s.records() && !s.page.has_keyboard() && !s.types_in_answer_stack() {
                spoken::STOP
            } else if s.reply_is_spoken() {
                "Type a reply or press Enter to send your voice note"
            } else if s.comments_waiting() > 0 {
                "Type a reply or press Enter to send your comments"
            } else {
                match (
                    card.asked.question.choices.is_empty(),
                    s.reply_offers_voice(),
                ) {
                    (true, true) => "Type a reply or press Space to record",
                    (true, false) => "Type a reply",
                    (false, true) => "Or type a reply. Press Space to record.",
                    (false, false) => "Or type a reply",
                }
            },
        )
        .label("Reply")
        .read_only(*status == Some(Status::Sending))
        .on_edit(|s: &mut Workspace| s.question_card.flow.reply_mut())
        .on_key(super::reply_key)
        // A click into it takes the keyboard from Answer Stack's terminal or a field of the page.
        .on_focus_change(|s: &mut Workspace, focused, _: &mut Tx| {
            if focused {
                s.page.blur();
                s.leave_spot();
                s.type_in_answer_stack(false);
            }
        })
        .width(None)
        .build(&kit)
        .key(FIELD)
        .grow(1.)
        .mx(-REPLY);
    row()
        .w_full()
        .gap(16.)
        .child(field)
        .children(spoken::beside_reply(s).map(|row| row.h(LINE + 2. * REPLY)))
}
