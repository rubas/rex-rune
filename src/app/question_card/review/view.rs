//! How a review looks: the change with its picture on the left, and on the right what the whole
//! is about, the changes and the choices, which stay in view.
use super::{COMMENT, File, Review};
use crate::app::{
    keycaps::keycap,
    question_card::{
        Shot,
        flow::Asked,
        view::{COMMENTS_GO_ALONG, status_line},
    },
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use rex_rune::connection::questions::{Choice, review as file};
use rune::{Cursor, El, Icon, ImageFilter, Phase, Pixels, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Canvas, TextArea, TextAreaMetrics};

/// The mount that stays in view around a picture.
const MOUNT: f32 = 16.;
/// Two lines of text.
const ROW: f32 = 40.;
/// The narrowest column for a change beside the choices, in a window high enough to stack them
/// and in a lower one.
const NARROW: [f32; 2] = [620., 440.];

/// The most of the height that the choices take.
const DECISION: f32 = 0.65;

/// The sizes that differ between a large window and a small one.
struct Room {
    margin: [f32; 2],
    padding: f32,
    gap: f32,
    side: f32,
    /// Between the parts of the left column.
    step: f32,
    facts: f32,
    comment: f32,
}

const LARGE: Room = Room {
    margin: [48., 40.],
    padding: 24.,
    gap: 32.,
    side: 400.,
    step: 12.,
    facts: 104.,
    comment: 520.,
};
const SMALL: Room = Room {
    margin: [20., 20.],
    padding: 20.,
    gap: 24.,
    side: 376.,
    step: 8.,
    facts: 88.,
    comment: 360.,
};

static BUBBLE: Icon = Icon {
    name: "rex-review-comment",
    view: 20.,
    body: r#"<path d="M5.5 3.5h9A2.5 2.5 0 0 1 17 6v5.5a2.5 2.5 0 0 1-2.5 2.5H9.8L6 17.2V14h-.5A2.5 2.5 0 0 1 3 11.5V6a2.5 2.5 0 0 1 2.5-2.5Z" fill="currentColor"/>"#,
};

/// The review of the card's question, over everything else in the window.
pub(in crate::app) fn view(s: &Workspace, viewport: [f32; 2]) -> Vec<El> {
    let Some((card, review)) = s.question_card.flow.card().zip(s.review()) else {
        return Vec::new();
    };
    let (File::Ready(file), Some(now)) = (&review.file, review.change()) else {
        return Vec::new();
    };
    if s.question_card.reviews.full {
        return vec![full(s, review, now, viewport)];
    }
    let large = viewport[0] >= 1600. && viewport[1] >= 1000.;
    let room = if large { LARGE } else { SMALL };
    let [w, h] = [0, 1].map(|i| (viewport[i] - 2. * room.margin[i]).max(1.));
    let [inner, height] = [w, h].map(|side| (side - 2. * room.padding).max(1.));
    let main = inner - room.gap - room.side;
    // Too narrow for two columns: the change scrolls above the choices.
    let narrow = main < NARROW[usize::from(viewport[1] < 900.)];
    let away = el()
        .key("review-away")
        .absolute(0., 0.)
        .size(viewport[0], viewport[1])
        .fill(rgb(ground()).alpha(0.6))
        .preserve_focus_on_press(true)
        .on_press(|s: &mut Workspace, tx: &mut Tx| s.close_review(tx));
    let frame = if narrow { col() } else { row() }
        .key("review")
        .role("dialog")
        .label(card.asked.question.text.clone())
        .absolute(room.margin[0], room.margin[1])
        .size(w, h)
        .px(room.padding)
        .py(room.padding)
        .gap(room.gap)
        .radius(14.)
        .continuous_corners()
        .fill(rgb(popover()))
        .box_shadow(shadow(0., 18., 60., drop_shadow(0.56)))
        .preserve_focus_on_press(true)
        .motion(STILL)
        .transition(no_presence())
        .on_press(|s: &mut Workspace, tx: &mut Tx| s.stop_comment(tx));
    // Long choices scroll, and leave the change in view.
    let choices = decision(s, &card.asked, &file.choices).max_h(DECISION * height);
    let frame = if narrow {
        frame
            .child(change(s, review, now, inner, None, &room))
            .child(choices)
    } else {
        frame
            .child(change(s, review, now, main, Some(height), &room))
            .child(aside(s, review, file, &room).child(choices))
    };
    vec![away, frame]
}

/// Ends where the column does.
fn close() -> El {
    button("review-close", "Close", |s, tx| s.close_review(tx))
        .size(ROW, ROW)
        .mr(-15.)
        .child(glyph(&CLOSE, 20., rgb(muted_on_popover())))
}

fn body(words: impl Into<String>) -> El {
    text(words.into())
        .font(ui(13.5).lh(20.))
        .color(rgb(keycap_ink()))
        .wrap()
}

fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    act: fn(&mut Workspace, &mut Tx),
) -> El {
    el().key(key.into())
        .role("button")
        .label(label.into())
        .center()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .hover_fill(tint(0.1))
        .press_fill(tint(0.14))
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(act)
}

/// The change that shows. Its picture takes the height that the rest leaves, or with no height
/// one that suits its width.
fn change(
    s: &Workspace,
    review: &Review,
    change: &file::Change,
    width: f32,
    height: Option<f32>,
    room: &Room,
) -> El {
    let mut heading = row().h(ROW).w_full().gap(12.).center_y().child(
        text(change.title.clone())
            .key("review-heading")
            .font(strong(22.).lh(28.))
            .color(rgb(ink()))
            .truncate()
            .shrink()
            .min_w(0.),
    );
    if let Some(number) = change.number() {
        heading = heading.child(
            text(number)
                .key("review-link")
                .role("link")
                .font(ui(22.).lh(28.))
                .color(rgb(muted_on_popover()))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press(|s: &mut Workspace| {
                    let link = s.review().and_then(|r| r.change()?.link.clone());
                    if let Some(link) = link {
                        s.open_link(link);
                    }
                }),
        );
    }
    let step = |label: &'static str, icon, there: bool, act: fn(&mut Workspace, &mut Tx)| {
        let mut step = button(label, label, act)
            .size(ROW, ROW)
            .fill(tint(0.07))
            .child(glyph(icon, 20., rgb(ink())));
        if !there {
            step = step.opacity(0.3).inert();
        }
        step
    };
    let last = review.at + 1 == review.changes().len();
    let steps = row()
        .gap(8.)
        .child(step("Previous change", &LEFT, review.at > 0, |s, tx| {
            s.step_change(false, tx);
        }))
        .child(step("Next change", &RIGHT, !last, |s, tx| {
            s.step_change(true, tx);
        }))
        .children(height.is_none().then(close));
    let told = width - 24. - room.comment;
    let beside = told >= 280.;
    let (below, below_height) = if beside {
        let height = facts_height(change, told).max(room.facts);
        let facts = facts(change).w(told).h(height);
        let comment = comment(s, [room.comment, height]);
        (row().gap(24.).child(facts).child(comment), height)
    } else {
        const LINES: f32 = 64.;
        let height = facts_height(change, width);
        let facts = facts(change).w(width).h(height);
        let comment = comment(s, [width, LINES]);
        let gap = if height > 0. { 12. } else { 0. };
        (
            col().gap(gap).child(facts).child(comment),
            height + gap + LINES,
        )
    };
    let rest = 2. * ROW + 3. * room.step + below_height;
    let picture_height = height.map_or(0.56 * width, |height| (height - rest).max(200.));
    let column = col()
        // Each change starts at its top.
        .key(format!("review-column:{}", review.at))
        .w(width)
        .gap(room.step)
        // A low window has no room for all of it.
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(heading.child(el().grow(1.)).child(steps))
        .child(picture(review, change, [width, picture_height]))
        .child(sides(review, change))
        .child(below.w_full());
    match height {
        Some(height) => column.h(height),
        None => column.grow(1.).shrink().min_h(0.),
    }
}

/// The side that shows, or in place of its picture the words for one that isn't there, and the
/// scale of both sides in this place: with one for both, a flip moves nothing.
fn shown<'a>(
    review: &'a Review,
    change: &file::Change,
    place: [f32; 2],
) -> Result<Option<(&'a Pixels, f32)>, String> {
    let shot = |side: &file::Side| review.pictures.get(&side.picture);
    let sides = [change.before.as_ref(), Some(&change.after)];
    let sizes = sides.into_iter().flatten().filter_map(|side| {
        let Some(Shot::Ready(pixels)) = shot(side) else {
            return None;
        };
        Some(scale(size(pixels), place))
    });
    let scale = sizes.fold(f32::INFINITY, f32::min);
    let Some(side) = review.side() else {
        return Ok(None);
    };
    match shot(side) {
        Some(Shot::Ready(pixels)) => Ok(Some((pixels, scale))),
        Some(Shot::Missing) => Err(format!(
            "We couldn't load the picture {}.",
            file::name(&side.picture)
        )),
        _ => Ok(None),
    }
}

fn missing(words: String) -> El {
    body(words).key("review-no-picture").color(rgb(ink()))
}

fn filter(scale: f32) -> ImageFilter {
    if scale > 1. {
        ImageFilter::Nearest
    } else {
        ImageFilter::Linear
    }
}

/// The picture on its mount.
fn picture(review: &Review, change: &file::Change, [w, h]: [f32; 2]) -> El {
    let mount = el()
        .key("review-mount")
        .size(w, h)
        .radius(10.)
        .continuous_corners()
        .fill(tint(0.16));
    let (pixels, scale) = match shown(review, change, [w - 2. * MOUNT, h - 2. * MOUNT]) {
        Ok(Some(shown)) => shown,
        Ok(None) => return mount,
        Err(words) => return mount.center().child(missing(words)),
    };
    let [pw, ph] = size(pixels).map(|side| (side * scale).round());
    mount.child(
        el().key("review-picture")
            .role("button")
            .label("Show the picture at full size")
            .absolute(((w - pw) / 2.).floor(), ((h - ph) / 2.).floor())
            .size(pw, ph)
            .pixels(pixels)
            .image_filter(filter(scale))
            .cursor(Cursor::Pointer)
            .on_drag(|s: &mut Workspace, d, tx| {
                if d.phase == Phase::Up && !d.cancelled() && d.dx.hypot(d.dy) < 4. {
                    s.open_full([d.x / d.w, d.y / d.h], tx);
                }
            }),
    )
}

/// The picture alone over the whole window, a point for each of its pixels or more. A drag and
/// the wheel move it, and a click goes back. A flip keeps the place.
fn full(s: &Workspace, review: &Review, change: &file::Change, [w, h]: [f32; 2]) -> El {
    const BAR: f32 = 56.;
    let place = [w, (h - BAR).max(1.)];
    let frame = col()
        .key("review-full")
        .role("dialog")
        .label(change.title.clone())
        .absolute(0., 0.)
        .size(w, h)
        .fill(rgb(popover()))
        .preserve_focus_on_press(true)
        .motion(STILL)
        .transition(no_presence());
    let mount = el().w_full().grow(1.).min_h(0.).fill(tint(0.16));
    let mount = match shown(review, change, place) {
        Ok(Some((pixels, scale))) => {
            // Never smaller than its own size here, however large it is.
            let grown = size(pixels).map(|side| side * scale.max(1.));
            let zoom = &s.question_card.reviews.zoom;
            let image = el()
                .key("review-full-picture")
                .pixels(pixels)
                .image_filter(filter(scale.max(1.) * zoom.scale()));
            let canvas = Canvas::new(
                |s: &mut Workspace| &mut s.question_card.reviews.zoom,
                grown,
                image,
            );
            let pane = canvas
                .key("review-canvas")
                .min_scale(0.1)
                .build(zoom, place);
            mount.child(
                pane.size(place[0], place[1])
                    .on_drag(|s: &mut Workspace, d, tx| {
                        let zoom = &mut s.question_card.reviews.zoom;
                        let moved = zoom.panning();
                        zoom.handle_drag(d, tx);
                        if d.phase == Phase::Up && !d.cancelled() && !moved {
                            s.question_card.reviews.full = false;
                        }
                    }),
            )
        }
        Ok(None) => mount,
        Err(words) => mount.center().child(missing(words)),
    };
    let back = button("review-back", "Back to the review", |s, _| {
        s.question_card.reviews.full = false;
    });
    frame.child(mount).child(
        row()
            .w_full()
            .h(BAR)
            .px(24.)
            .gap(24.)
            .center_y()
            .child(sides(review, change).shrink().min_w(0.))
            .child(
                back.h(36.).px(12.).mr(-12.).child(
                    row()
                        .gap(8.)
                        .center_y()
                        .child(text("Back").font(medium(13.).lh(20.)).color(rgb(ink())))
                        .child(keycap("Esc", false)),
                ),
            ),
    )
}

pub(super) fn size(pixels: &Pixels) -> [f32; 2] {
    let (w, h) = pixels.size();
    [w.max(1) as f32, h.max(1) as f32]
}

/// A large picture shrinks to its place, and one that fits twice shows at twice its size, which
/// keeps its pixels whole.
fn scale(size: [f32; 2], place: [f32; 2]) -> f32 {
    let fit = (place[0] / size[0]).min(place[1] / size[1]).max(0.01);
    if fit >= 2. { 2. } else { fit.min(1.) }
}

/// Which side shows, and what it says. After comes last and shows first.
fn sides(review: &Review, change: &file::Change) -> El {
    let before = review.before && change.before.is_some();
    let side = |label: &'static str, on: bool, act| {
        let mut side = button(label, label, act).size(76., 36.).child(
            text(label).font(medium(13.).lh(20.)).color(rgb(if on {
                ink()
            } else {
                muted_on_popover()
            })),
        );
        if on {
            side = side.fill(tint(0.14));
        }
        side
    };
    // Both on one surface, which starts where the picture does.
    let mut control = row()
        .key("review-sides")
        .radius(8.)
        .continuous_corners()
        .fill(tint(0.07));
    if change.before.is_some() {
        control = control.child(side("Before", before, |s, _| s.show_before(true)));
    }
    control = control.child(side("After", !before, |s, _| s.show_before(false)));
    let flips = change
        .before
        .is_some()
        .then(|| keycap("Space", false).key("review-flip"));
    let words = review.side().map_or("", |side| side.text.as_str());
    row()
        .w_full()
        .h(ROW)
        .gap(12.)
        .center_y()
        .child(control)
        .children(flips)
        .child(
            body(words)
                .key("review-caption")
                .max_lines(2)
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
}

const FACT_ICON: f32 = 16.;
const FACT_GAP: f32 = 6.;

/// What the facts take, so that the picture gets the rest.
fn facts_height(change: &file::Change, width: f32) -> f32 {
    let words = change.proof.iter().chain(&change.risk);
    let room = width - FACT_ICON - 10.;
    let lines = words.map(|w| rune::text::measure(w, &[], ui(13.5).lh(20.), Some(room)).1);
    (lines.map(|line| line + FACT_GAP).sum::<f32>() - FACT_GAP).max(0.)
}

fn facts(change: &file::Change) -> El {
    let fact = |icon, tone, words: &String| {
        row()
            .w_full()
            .gap(10.)
            // On the first line's capitals, also when it wraps.
            .child(
                el().h(20.)
                    .center()
                    .child(glyph(icon, FACT_ICON, rgb(tone))),
            )
            .child(
                body(words.as_str())
                    .color(rgb(ink()))
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            )
    };
    let proof = change.proof.iter().map(|w| fact(&CHECK, palette().live, w));
    let risk = change.risk.iter().map(|w| fact(&WAITING, warning(), w));
    col()
        .key("review-facts")
        .gap(FACT_GAP)
        .children(proof.chain(risk))
}

fn comment(s: &Workspace, [w, h]: [f32; 2]) -> El {
    let reviews = &s.question_card.reviews;
    let (edit, writing) = (&reviews.comment, reviews.writing);
    let p = palette();
    let well = if p.dark && p.ground != p.popover {
        p.ground
    } else {
        p.card_inset
    };
    let lines = ((h - 24.) / 20.) as usize;
    let mut kit = p.kit().clone();
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: ui(14.).lh(20.),
        padding: 12.,
    });
    let field = TextArea::new(edit)
        .plain()
        .auto_grow(lines, lines)
        .placeholder("Add a comment")
        .label("Comment")
        .on_edit(|s: &mut Workspace| &mut s.question_card.reviews.comment)
        .on_key(crate::app::question_card::key)
        .width(None)
        .build(&kit)
        .key(COMMENT);
    let mut well = el()
        .key("review-comment-well")
        .size(w, h)
        .radius(10.)
        .continuous_corners()
        .fill(rgb(well))
        // A press in it starts a comment as its key does.
        .on_focus_within_change(|s: &mut Workspace, within, _: &mut Tx| {
            s.question_card.reviews.writing |= within;
        })
        .child(field.w_full());
    if edit.text.is_empty() && !writing {
        let cap = el().pin(None, Some(13.), Some(12.), None).inert();
        well = well.child(cap.child(keycap("C", false)));
    }
    well
}

fn aside(s: &Workspace, review: &Review, file: &file::Review, room: &Room) -> El {
    let comments: Vec<_> = s.comments_on(&review.of).collect();
    let head = row()
        .w_full()
        .gap(8.)
        .child(
            text(file.title.clone())
                .key("review-title")
                .font(strong(18.).lh(24.))
                .color(rgb(ink()))
                .wrap()
                // Its capitals on the centre of the heading's and the cross.
                .pt(9.)
                .pb(7.)
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
        .child(close());
    let rows = file.changes.iter().enumerate().map(|(at, change)| {
        let shown = at == review.at;
        let mut item = row()
            .key(format!("review-change:{at}"))
            .role("button")
            .label(change.title.clone())
            .w_full()
            .h(48.)
            .px(12.)
            .gap(12.)
            .center_y()
            .radius(8.)
            .continuous_corners()
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(move |s: &mut Workspace, tx: &mut Tx| s.go_to_change(at, tx))
            .child(
                text(change.title.clone())
                    .font(medium(14.).lh(20.))
                    .color(rgb(if shown { ink() } else { keycap_ink() }))
                    .wrap()
                    .max_lines(2)
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            );
        item = if shown {
            item.fill(tint(0.1))
        } else {
            item.hover_fill(tint(0.06))
        };
        if comments.iter().any(|c| c.change == change.title) {
            item = item.child(glyph(&BUBBLE, 16., rgb(ink())));
        }
        item
    });
    col()
        .w(room.side)
        .child(head)
        .child(body(file.summary.as_str()).key("review-summary").mt(4.))
        .child(
            col()
                .key("review-changes")
                .w_full()
                .mt(12.)
                .shrink()
                .min_h(0.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(rows),
        )
        .children((!comments.is_empty()).then(|| {
            // Beside the marks it explains, where nothing has to move for it.
            text(COMMENTS_GO_ALONG)
                .key("review-note")
                .font(ui(13.5).lh(20.))
                .color(rgb(muted_on_popover()))
                .wrap()
                .px(12.)
                .mt(12.)
        }))
        .child(el().grow(1.).min_h(24.))
}

fn decision(s: &Workspace, asked: &Asked, outcomes: &[file::Outcome]) -> El {
    let question = &asked.question;
    let status = s.question_card.flow.status();
    let live = s.question_card.flow.answerable() && s.review_current();
    let writing = s.question_card.reviews.writing;
    let mut words = col().w_full().gap(4.).child(
        text(question.text.clone())
            .key("review-question")
            .font(strong(18.).lh(24.))
            .color(rgb(ink()))
            .wrap(),
    );
    if let Some(why) = &question.why {
        words = words.child(body(why.as_str()));
    }
    let choices = question.choices.iter().enumerate().map(|(at, choice)| {
        let outcome = outcomes.iter().find(|o| o.label == choice.label);
        option(at + 1, choice, outcome, live, writing)
    });
    let host = s
        .host_index(asked.place.host)
        .map_or("This server", |host| s.settings.hosts[host].label.as_str());
    let status = status.map(|status| status_line(&status, host));
    // Long choices scroll, and what became of an answer stays in view below them.
    let scrolls = col()
        .key("review-choices")
        .w_full()
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(words)
        .child(
            col()
                .w_full()
                .mt(12.)
                .gap(8.)
                .opacity(if live { 1. } else { 0.5 })
                .children(choices),
        );
    col()
        .key("review-decision")
        .w_full()
        .child(scrolls)
        .children(status.map(|(words, tone)| {
            body(words)
                .key("review-status")
                .role("status")
                .color(rgb(tone))
                .mt(12.)
        }))
}

/// A choice and what it does. While a comment is written its number is a character like any
/// other, so the box goes quiet.
fn option(
    n: usize,
    choice: &Choice,
    outcome: Option<&file::Outcome>,
    live: bool,
    writing: bool,
) -> El {
    let (fill, digit) = if writing {
        (tint(0.12), rgb(keycap_ink()))
    } else {
        (rgb(ink()), rgb(popover()))
    };
    let number = el()
        .size(20., 20.)
        .center()
        .radius(5.)
        .continuous_corners()
        .fill(fill)
        .child(text(n.to_string()).font(medium(12.).lh(20.)).color(digit));
    let mut label = row().w_full().gap(8.).child(
        text(choice.label.clone())
            .font(medium(14.).lh(20.))
            .color(rgb(ink()))
            .wrap()
            .shrink()
            .min_w(0.),
    );
    if outcome.is_some_and(|o| o.pick) {
        label = label.child(
            text("Our pick")
                .font(medium(13.).lh(20.))
                .color(rgb(palette().live)),
        );
    }
    let mut words = col().gap(2.).grow(1.).shrink().min_w(0.).child(label);
    if let Some(outcome) = outcome.filter(|o| !o.text.is_empty()) {
        words = words.child(body(outcome.text.as_str()));
    }
    let option = row()
        .key(format!("review-choice:{n}"))
        .role("button")
        .label(format!("{n}. {}", choice.label))
        .w_full()
        .px(12.)
        .py(14.)
        .gap(12.)
        .radius(10.)
        .continuous_corners()
        .fill(tint(0.07))
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .child(number)
        .child(words);
    if !live {
        return option;
    }
    option
        .cursor(Cursor::Pointer)
        .hover_fill(tint(0.13))
        .press_fill(tint(0.17))
        .on_press(move |s: &mut Workspace| s.choose_answer(n))
}
