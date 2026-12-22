//! How a page looks: it fills the overlay, and one slim bar below it has the question and its
//! choices.
use super::{COMMENT, Open, Picked, key};
use crate::app::{
    keycaps::keycap,
    question_card::{Asked, status_line},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use rune::{Cursor, El, ImageFilter, Phase, PointerEvent, Tx, WheelEvent, col, el, row, text};
use rune_kit::{TextArea, TextAreaMetrics};

const BAR: f32 = 56.;
/// A choice, and every other thing to press in the bar.
const PRESS: f32 = 36.;
/// The comment, beside what it is on.
const NOTE: [f32; 2] = [360., 112.];

/// The page over everything else in the window.
pub(in crate::app) fn view(s: &Workspace, viewport: [f32; 2]) -> Vec<El> {
    let Some(open) = &s.page.open else {
        return Vec::new();
    };
    let large = viewport[0] >= 1600. && viewport[1] >= 1000.;
    let margin = if large { [48., 40.] } else { [20., 20.] };
    let [w, h] = [0, 1].map(|i| (viewport[i] - 2. * margin[i]).max(1.).round());
    let asked = s.question_card.asked().filter(|_| s.page_asks());
    let place = [w, (h - BAR).max(1.)];
    let away = el()
        .key("page-away")
        .absolute(0., 0.)
        .size(viewport[0], viewport[1])
        .fill(rgb(ground()).alpha(0.6))
        .preserve_focus_on_press(true)
        .on_press(|s: &mut Workspace, tx: &mut Tx| s.close_page(tx));
    let frame = col()
        .key("page")
        .role("dialog")
        .label(
            asked
                .map_or(open.of.name(), |asked| &asked.question.text)
                .to_owned(),
        )
        .absolute(margin[0], margin[1])
        .size(w, h)
        .radius(14.)
        .continuous_corners()
        .clip_rounded(14.)
        .fill(rgb(popover()))
        .preserve_focus_on_press(true)
        .motion(STILL)
        .transition(no_presence())
        .children(content(s, place))
        .child(bar(s, open, asked, w));
    // The page is clipped to its corners, and a shadow would be too.
    let shade = el()
        .key("page-shade")
        .absolute(margin[0], margin[1])
        .size(w, h)
        .radius(14.)
        .continuous_corners()
        .fill(rgb(popover()))
        .box_shadow(shadow(0., 18., 60., drop_shadow(0.56)))
        .motion(STILL)
        .transition(no_presence());
    vec![away, shade, frame]
}

/// The page alone at the size of any place, with the comment that is written on it. The browser
/// lays it out for that size.
pub(in crate::app) fn content(s: &Workspace, place: [f32; 2]) -> Option<El> {
    let open = s.page.open.as_ref()?;
    let page = el().size(place[0], place[1]).child(surface(open, place));
    Some(match &open.picked {
        Some(picked) => page.children(comment(s, picked, place)),
        None => page,
    })
}

/// The page's picture, which hands it the pointer.
fn surface(open: &Open, place: [f32; 2]) -> El {
    let writing = open.picked.is_some();
    let surface = el()
        .key("page-surface")
        .absolute(0., 0.)
        .size(place[0], place[1])
        .on_layout_tx(move |s: &mut Workspace, _, tx| s.page_sized(place, tx))
        .preserve_focus_on_press(true);
    let surface = if open.shown {
        surface
            .pixels(&open.browser.pixels)
            .image_filter(ImageFilter::Linear)
    } else {
        surface
    };
    // What a comment is on stays where it is until the comment is written.
    if writing {
        return surface.on_press(|s: &mut Workspace, tx: &mut Tx| s.stop_comment(tx));
    }
    surface
        .cursor(open.cursor)
        .on_pointer_move_local(|s: &mut Workspace, p: PointerEvent, tx: &mut Tx| {
            tx.live_only();
            if let Some(open) = s.page.open.as_ref().filter(|_| !p.pressing) {
                open.browser.mouse("mouseMoved", [p.x, p.y], tx.mods(), 0);
            }
        })
        .on_wheel(|s: &mut Workspace, e: WheelEvent, tx| {
            tx.live_only();
            if let Some(open) = &s.page.open {
                open.browser.wheel([e.x, e.y], [e.dx, e.dy], e.mods);
            }
            true
        })
        .on_drag(|s: &mut Workspace, d, tx: &mut Tx| {
            tx.live_only();
            let kind = match d.phase {
                Phase::Down => "mousePressed",
                Phase::Move => "mouseDragged",
                Phase::Up => "mouseReleased",
            };
            if let Some(open) = &s.page.open {
                open.browser.mouse(kind, [d.x, d.y], tx.mods(), d.clicks);
            }
        })
}

/// The browser's name for the pointer over its page as ours.
pub(super) fn cursor(name: &str) -> Cursor {
    match name {
        "pointer" => Cursor::Pointer,
        "text" | "vertical-text" => Cursor::Text,
        "grab" => Cursor::Grab,
        "grabbing" => Cursor::Grabbing,
        "move" => Cursor::Move,
        "all-scroll" => Cursor::AllScroll,
        "not-allowed" | "no-drop" => Cursor::NotAllowed,
        "col-resize" => Cursor::ResizeColumn,
        "row-resize" => Cursor::ResizeRow,
        "e-resize" | "w-resize" | "ew-resize" => Cursor::ResizeEw,
        "n-resize" | "s-resize" | "ns-resize" => Cursor::ResizeNs,
        "nw-resize" | "se-resize" | "nwse-resize" => Cursor::ResizeNwse,
        _ => Cursor::Default,
    }
}

/// A frame around what the comment is on, and the comment below it, or above it where there is
/// no room.
fn comment(s: &Workspace, picked: &Picked, place: [f32; 2]) -> [El; 2] {
    const AROUND: f32 = 4.;
    let [x, y, w, h] = picked.at;
    let (left, top) = ((x - AROUND).max(2.), (y - AROUND).max(2.));
    let right = (x + w + AROUND).min(place[0] - 2.).max(left + 1.);
    let bottom = (y + h + AROUND).min(place[1] - 2.).max(top + 1.);
    let ring = el()
        .key("page-comment-ring")
        .absolute(left, top)
        .size(right - left, bottom - top)
        .radius(6.)
        .border(2., rgb(accent()))
        .inert();
    let below = bottom + 8. + NOTE[1] <= place[1] - 8.;
    let at = [
        left.min(place[0] - NOTE[0] - 8.).max(8.),
        if below {
            bottom + 8.
        } else {
            top - 8. - NOTE[1]
        }
        .max(8.),
    ];
    let mut kit = palette().kit().clone();
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: ui(14.).lh(20.),
        padding: 16.,
    });
    let field = TextArea::new(&s.page.comment)
        .plain()
        .auto_grow(4, 4)
        .placeholder("Add a comment")
        .label(format!("Comment on {}", picked.quote))
        .on_edit(|s: &mut Workspace| &mut s.page.comment)
        .on_key(key)
        .width(None)
        .build(&kit)
        .key(COMMENT);
    let note = el()
        .key("page-comment-note")
        .absolute(at[0], at[1])
        .size(NOTE[0], NOTE[1])
        .radius(10.)
        .continuous_corners()
        .fill(rgb(popover()))
        .box_shadow(shadow(0., 8., 28., drop_shadow(0.5)))
        .preserve_focus_on_press(true)
        .child(field.w_full());
    [ring, note]
}

fn words(words: impl Into<String>) -> El {
    text(words.into())
        .font(medium(14.).lh(20.))
        .color(rgb(ink()))
        .truncate()
}

fn press(key: impl Into<String>, label: impl Into<String>) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(label.into())
        .h(PRESS)
        .px(12.)
        .gap(8.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .preserve_focus_on_press(true)
        .tab_index(-1)
}

fn bar(s: &Workspace, open: &Open, asked: Option<&Asked>, width: f32) -> El {
    let bar = row()
        .key("page-bar")
        .w(width)
        .h(BAR)
        .pl(20.)
        .pr(10.)
        .gap(12.)
        .center_y();
    let head = asked.map_or(open.of.name(), |asked| &asked.question.text);
    let status = s.question_card.status().filter(|_| asked.is_some());
    let head = match status {
        Some(status) => {
            let host = s.host_index(open.of.host);
            let host = host.map_or("This server", |at| s.settings.hosts[at].label.as_str());
            let (said, tone) = status_line(&status, host);
            words(said)
                .key("page-status")
                .role("status")
                .color(rgb(tone))
        }
        None => words(head).key("page-question"),
    };
    let bar = bar.child(head.grow(1.).shrink().min_w(120.));
    let close = press("page-close", "Close")
        .cursor(Cursor::Pointer)
        .hover_fill(tint(0.1))
        .press_fill(tint(0.14))
        .on_press(|s: &mut Workspace, tx: &mut Tx| s.close_page(tx))
        .child(keycap("Esc", false))
        .child(glyph(&CLOSE, 20., rgb(muted_on_popover())));
    let Some(asked) = asked else {
        return bar.child(close);
    };
    // While the page's field or a comment has the keyboard, a number is a character.
    let quiet = open.typing || open.picked.is_some();
    let live = s.question_card.answerable();
    let choices = asked
        .question
        .choices
        .iter()
        .enumerate()
        .map(|(at, choice)| {
            let n = at + 1;
            let (fill, digit) = if quiet {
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
            let choice = press(format!("page-choice:{n}"), format!("{n}. {}", choice.label))
                .shrink()
                .min_w(0.)
                .pl(8.)
                .fill(tint(0.07))
                .child(number)
                .child(words(choice.label.clone()).shrink().min_w(0.));
            if !live {
                return choice.opacity(0.5);
            }
            choice
                .cursor(Cursor::Pointer)
                .hover_fill(tint(0.13))
                .press_fill(tint(0.17))
                .on_press(move |s: &mut Workspace| s.choose_answer(n))
        });
    bar.child(row().gap(8.).shrink().min_w(0.).children(choices))
        .child(row().child(comments(s)).child(close))
}

/// How many comments wait for the answer, and the key that writes one.
pub(in crate::app) fn comments(s: &Workspace) -> El {
    let waiting = match s.comments_waiting() {
        0 => "Comment".to_owned(),
        1 => "1 comment".to_owned(),
        n => format!("{n} comments"),
    };
    press("page-comments", "Comment on what is under the pointer")
        .child(
            text(waiting)
                .font(medium(13.).lh(20.))
                .color(rgb(keycap_ink())),
        )
        .child(keycap("C", false))
}
