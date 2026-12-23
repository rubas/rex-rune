//! Comments on the pictures of a question's choices: a click says where, and a pin stays there.
use super::{Of, Workspace, view};
use crate::app::{
    overlay::look::{self, TABULAR},
    theme::*,
};
use rune::{Cursor, El, TextStyle, Tx, el, text};

/// The side of a pin.
const PIN: f32 = 26.;

/// The spot that the comment is on.
pub(super) struct Spot {
    pub of: Of,
    pub quote: String,
    /// From the picture's top left, and its size, in its own pixels.
    pub at: [u32; 4],
}

impl Workspace {
    /// Begins a comment at this share of the picture's width and height.
    pub(in crate::app) fn point_at(
        &mut self,
        path: &str,
        share: [f32; 2],
        size: [f32; 2],
        tx: &mut Tx,
    ) {
        let Some(asked) = self.question_card.asked() else {
            return;
        };
        let of = Of {
            host: asked.place.host,
            block: asked.place.block.clone(),
            path: path.to_owned(),
        };
        let [x, y] = [0, 1].map(|i| (share[i].clamp(0., 1.) * size[i]).round() as u32);
        self.comment_at(of, [x, y, size[0] as u32, size[1] as u32], tx);
    }

    fn comment_at(&mut self, of: Of, at: [u32; 4], tx: &mut Tx) {
        self.stop_comment(tx);
        // What he types next is for the comment, not for the reply.
        tx.blur();
        self.page.points = false;
        let quote = format!("x {}, y {}", at[0], at[1]);
        self.page.spot = Some(Spot { of, quote, at });
        self.show_comment();
    }

    /// Keeps the comment on a spot, and takes it off the picture.
    pub(in crate::app) fn leave_spot(&mut self) {
        self.save_comment();
        self.page.spot = None;
        self.page.points = false;
    }

    pub(in crate::app) fn points_at_pictures(&self) -> bool {
        self.page.points
    }

    /// The next click on a picture comments, or no longer.
    pub(in crate::app) fn point_at_pictures(&mut self) {
        let points = !self.page.points;
        self.leave_spot();
        self.page.points = points;
    }
}

/// The pins on the picture at `place`, and the comment that is written, within `room`.
pub(in crate::app) fn pins(s: &Workspace, path: &str, place: [f32; 4], room: [f32; 2]) -> Vec<El> {
    let Some(asked) = s.question_card.asked() else {
        return Vec::new();
    };
    let of = Of {
        host: asked.place.host,
        block: asked.place.block.clone(),
        path: path.to_owned(),
    };
    let on = |[x, y, w, h]: [u32; 4]| {
        let share = [x as f32 / w as f32, y as f32 / h as f32];
        [
            place[0] + share[0] * place[2],
            place[1] + share[1] * place[3],
        ]
    };
    let written = s.page.spot.as_ref().filter(|spot| spot.of == of);
    // Numbered through all pictures, in the order in which the program reads them.
    let all = s.parts_for(asked).into_iter().filter(|c| c.spot.is_some());
    let mut kept: Vec<_> = all.enumerate().map(|(n, c)| (n + 1, c)).collect();
    let next = kept.len() + 1;
    kept.retain(|(_, c)| c.page == path);
    let new = written.filter(|spot| !kept.iter().any(|(_, c)| c.quote == spot.quote));
    let pins = kept.iter().filter_map(|(n, c)| {
        let (at, of) = (c.spot?, of.clone());
        Some(
            pin(*n, on(at)).on_press(move |s: &mut Workspace, tx: &mut Tx| {
                s.comment_at(of.clone(), at, tx);
            }),
        )
    });
    let new = new.map(|spot| pin(next, on(spot.at)));
    let note = written.map(|spot| {
        let [x, y] = on(spot.at);
        let around = [x - PIN / 2., y - PIN / 2., x + PIN / 2., y + PIN / 2.];
        view::note(s, &spot.quote, around, room)
    });
    pins.chain(new).chain(note).collect()
}

fn pin(n: usize, [x, y]: [f32; 2]) -> El {
    el().key(format!("picture-pin:{n}"))
        .role("button")
        .label(format!("Comment {n}"))
        .absolute((x - PIN / 2.).round(), (y - PIN / 2.).round())
        .size(PIN, PIN)
        .center()
        .radius(PIN / 2.)
        .fill(rgb(accent()))
        .border(2., rgb(look::surface()))
        .box_shadow(shadow(0., 2., 8., drop_shadow(0.5)))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .child(
            text(n.to_string())
                .font(TextStyle::new(12.25, 640.).lh(18.))
                .font_features([TABULAR])
                .color(rgb(on_accent())),
        )
}
