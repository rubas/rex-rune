//! How a page looks: alone in any place, and in a frame of its own over the window when its path
//! in a terminal opened it.
use super::{COMMENT, Open, Picked, key};
use crate::app::{
    overlay::look::{self, Frame, RADIUS},
    question_card::FIELD,
    theme::*,
    workspace::Workspace,
};
use rune::{
    Color, Cursor, El, ImageFilter, Phase, PointerEvent, Tx, WheelEvent, col, el, row, text,
};
use rune_kit::{TextArea, TextAreaMetrics};

/// The comment, beside what it is on.
const NOTE: [f32; 2] = [360., 112.];

/// The page over everything else in the window. In Answer Stack it is in the frame there.
pub(in crate::app) fn view(s: &Workspace, viewport: [f32; 2]) -> Option<El> {
    if s.is_answer_stack_open() {
        return None;
    }
    let page = content(s)?;
    let name = s.page.open.as_ref()?.of.name();
    let frame = Frame::of(viewport);
    let [width, height] = frame.size;
    let scrim = el()
        .key("page-scrim")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(Color::BLACK.alpha(if palette().dark { 0.56 } else { 0.34 }))
        .preserve_focus_on_press(true)
        .on_press(|s: &mut Workspace, tx: &mut Tx| s.close_page(tx))
        .on_wheel(|_: &mut Workspace, _, _| true);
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
    let frame = el()
        .key("page")
        .role("dialog")
        .label(name.to_owned())
        .size(width, height)
        .fill(rgb(look::surface()))
        .radius(RADIUS)
        .continuous_corners()
        .box_shadow(shadow(0., 18., 60., drop_shadow(0.56)))
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Workspace| {})
        .child(
            col()
                .w_full()
                .h_full()
                .clip_rounded(RADIUS)
                .child(header)
                .child(page),
        );
    Some(
        el().key("page-overlay")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .center()
            .transition(no_presence())
            .instant_entrances()
            .instant_changes()
            .child(scrim)
            .child(frame),
    )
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
        let pick = |s: &mut Workspace| {
            if let Some(open) = &mut s.page.open {
                open.picks = false;
                open.page.pick();
            }
        };
        return surface.cursor(Cursor::Crosshair).on_press(pick);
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
            if let Some(open) = &s.page.open {
                open.page.mouse(kind, [d.x, d.y], tx.mods(), d.clicks);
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
        style: look::body(),
        padding: 14.,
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

/// The key that writes a comment on what is under the pointer, and how many wait for the answer.
pub(in crate::app) fn comments(s: &Workspace) -> Option<El> {
    if !s.page_asks() {
        return None;
    }
    let waiting = s.comments_waiting();
    let help = match waiting {
        0 => "Comment".to_owned(),
        1 => "1 comment".to_owned(),
        n => format!("{n} comments"),
    };
    let count = text(waiting.to_string())
        .font(look::body())
        .font_features([look::TABULAR])
        .color(rgb(look::tone(0.94)));
    let mark = row()
        .key("page-comments")
        .role("img")
        .label(help.clone())
        .h(36.)
        .px(8.)
        .gap(6.)
        .center_y()
        .help(format!("{help} · C"))
        .transition(no_presence())
        .child(rune::icon(&look::COMMENT, 20.).color(rgb(look::tone(0.70))))
        .children((waiting > 0).then_some(count));
    Some(mark)
}
