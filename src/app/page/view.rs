//! How a page looks: alone in any place, and in a frame of its own over the window when its path
//! in a terminal opened it.
use super::{COMMENT, Open, Picked, key};
use crate::app::{
    overlay::look::{self, Frame},
    question_card::FIELD,
    spoken,
    theme::*,
    workspace::Workspace,
};
use rex_rune::keymap::command_key;
use rune::{Cursor, El, ImageFilter, Phase, PointerEvent, Tx, WheelEvent, col, el, row, text};
use rune_kit::{TextArea, TextAreaMetrics};

/// How wide the comment is, beside what it is on.
const NOTE: f32 = 360.;
/// Around its text.
const INSET: f32 = 14.;

/// The page over everything else in the window. In Answer Stack it is in the frame there.
pub(in crate::app) fn view(s: &Workspace, viewport: [f32; 2]) -> Option<El> {
    if s.is_answer_stack_open() {
        return None;
    }
    let page = content(s)?;
    let name = s.page.open.as_ref()?.of.name();
    let frame = Frame::of(viewport);
    let title = text(name.to_owned())
        .key("page-name")
        .font(look::title())
        .color(rgb(ink()))
        .truncate()
        .grow(1.)
        .shrink()
        .min_w(0.);
    let close = look::action("page-close", "Close", "Esc", 0.94, |s, tx| s.close_page(tx));
    let header = row()
        .key("page-header")
        .w_full()
        .h(frame.header)
        .px(frame.side())
        .gap(24.)
        .center_y()
        .child(title)
        .child(close);
    let inside = col().child(header).child(page);
    let frame = look::framed("page", name.to_owned(), &frame, inside);
    Some(look::over("page-overlay", Workspace::close_page, frame))
}

/// The page alone, with the comment that is written on it, or none while no page shows. It fills
/// what its column leaves, and the browser lays the page out for that size.
pub(in crate::app) fn content(s: &Workspace) -> Option<El> {
    let open = s.page.open.as_ref().filter(|open| !open.aside)?;
    let page = el()
        .key(format!("page-content:{}", open.run))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .clip_rounded(0.)
        .child(surface(open));
    Some(match &open.picked {
        Some(picked) => page.children(comment(s, picked, open.place)),
        None => page,
    })
}

/// The page's picture, which hands it the pointer.
fn surface(open: &Open) -> El {
    let surface = el()
        .key("page-surface")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .on_layout_tx(|s: &mut Workspace, r, tx| s.page_sized([r[2], r[3]], tx))
        .preserve_focus_on_press(true)
        .children(open.drawn.as_ref().map(|(pixels, [width, height])| {
            // At its own size, also while the browser draws it for another one.
            el().key("page-picture")
                .absolute(0., 0.)
                .size(*width, *height)
                .pixels(pixels)
                .image_filter(ImageFilter::Linear)
                .inert()
        }));
    // What a comment is on stays where it is until the comment is written.
    if open.picked.is_some() {
        return surface.on_press(|s: &mut Workspace, tx: &mut Tx| s.stop_comment(tx));
    }
    let surface = surface
        .on_pointer_move_local(|s: &mut Workspace, p: PointerEvent, tx: &mut Tx| {
            tx.live_only();
            if let Some(open) = s.page.open.as_ref().filter(|_| !p.pressing) {
                open.page.mouse("mouseMoved", [p.x, p.y], tx.mods(), 0);
            }
        })
        .on_wheel(|s: &mut Workspace, e: WheelEvent, tx| {
            tx.live_only();
            if let Some(open) = &s.page.open {
                open.page.wheel([e.x, e.y], [e.dx, e.dy], e.mods);
            }
            true
        });
    if open.picks {
        let surface = surface.cursor(Cursor::Crosshair);
        return surface.on_drag(|s: &mut Workspace, d, tx: &mut Tx| {
            if d.phase != Phase::Up || d.cancelled() {
                return tx.live_only();
            }
            // What he types next is for the comment, not for the reply.
            tx.blur();
            if let Some(open) = &mut s.page.open {
                open.pick(Some([d.x, d.y]));
            }
        });
    }
    surface
        .cursor(open.cursor)
        .on_drag(|s: &mut Workspace, d, tx: &mut Tx| {
            tx.live_only();
            let kind = match d.phase {
                Phase::Down => "mousePressed",
                Phase::Move => "mouseDragged",
                Phase::Up => "mouseReleased",
            };
            // A click takes the keyboard from the reply.
            if d.phase == Phase::Down && tx.focus_within(FIELD) {
                tx.blur();
            }
            if let Some(open) = &mut s.page.open {
                open.mouse(kind, [d.x, d.y], tx.mods(), d.clicks);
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
    [
        ring,
        note(s, &picked.quote, [left, top, right, bottom], place),
    ]
}

/// The comment below what it is on, or above it where there is no room.
pub(super) fn note(
    s: &Workspace,
    on: &str,
    [left, top, _, bottom]: [f32; 4],
    place: [f32; 2],
) -> El {
    // Its button stands below the words, so it never covers one.
    let speaks = spoken::beside_comment(s);
    let foot = speaks.as_ref().map_or(0., |(_, high)| *high);
    let words = &s.page.comment.text;
    let wide = NOTE - 2. * INSET;
    let tall = rune::text::measure(words, &[], look::body(), Some(wide)).1;
    let lines = (tall / look::LINE).ceil().clamp(3., 8.);
    let high = lines * look::LINE + 2. * INSET + foot;
    let lines = lines as usize;
    let below = bottom + 8. + high <= place[1] - 8.;
    let at = [
        left.min(place[0] - NOTE - 8.).max(8.),
        if below { bottom + 8. } else { top - 8. - high }.max(8.),
    ];
    let mut kit = palette().kit().clone();
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: look::body(),
        padding: INSET,
    });
    let field = TextArea::new(&s.page.comment)
        .plain()
        .auto_grow(lines, lines)
        .placeholder(if s.records() {
            spoken::STOP
        } else if s.comment_offers_voice() {
            "Comment or press Space to record"
        } else {
            "Add a comment"
        })
        .label(format!("Comment on {on}"))
        .on_edit(|s: &mut Workspace| &mut s.page.comment)
        .on_key(key)
        .width(None)
        .build(&kit)
        .key(COMMENT);
    el().key("page-comment-note")
        .absolute(at[0], at[1])
        .size(NOTE, high)
        .radius(10.)
        .continuous_corners()
        .fill(rgb(popover()))
        .box_shadow(shadow(0., 8., 28., drop_shadow(0.5)))
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Workspace| {})
        .child(field.w_full())
        .children(speaks.map(|(button, _)| {
            el().key("comment-voice-corner")
                .pin(None, None, Some(INSET), Some(4.))
                .child(button)
        }))
}

fn comment_caps() -> &'static str {
    if command_key() { "⌘ K" } else { "Ctrl K" }
}

/// Comments on what the next click in the page meets, and says how many wait for the answer.
pub(in crate::app) fn comments(s: &Workspace) -> Option<El> {
    if !s.page_asks() && !s.shows_pictures() {
        return None;
    }
    let waiting = s.comments_waiting();
    let label = match waiting {
        0 => "Comment".to_owned(),
        n => format!("Comment ({n} waiting)"),
    };
    let count = text(waiting.to_string())
        .font(look::body())
        .font_features([look::TABULAR])
        .color(rgb(look::tone(0.94)));
    let pictures = s.shows_pictures();
    let picks = if pictures {
        s.points_at_pictures()
    } else {
        s.picks_in_page()
    };
    let button = look::icon_action(
        "page-comments",
        &look::COMMENT,
        &label,
        comment_caps(),
        move |s, tx| {
            if pictures {
                s.point_at_pictures();
                s.enter_bar(tx);
            } else {
                s.pick_in_page();
            }
        },
    )
    .checked(picks)
    .children((waiting > 0).then_some(count));
    Some(match picks {
        true => button.fill(rgb(ink()).alpha(0.09)),
        false => button,
    })
}
