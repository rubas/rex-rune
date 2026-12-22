//! The pictures of a question's choices in Answer Stack, where its page or its terminal would be:
//! all of them, each whole and as large as fits, or one by itself.
use super::{Shot, picture::Picture, view::digits_count};
use crate::app::{
    overlay::look::{self, Frame},
    theme::*,
    workspace::Workspace,
};
use rune::{Cursor, El, Key, KeyEvent, Mods, ScrollSpec, Tx, el, row, text};

/// Above and below the pictures.
const MARGIN: f32 = 16.;
/// Between two pictures.
const GAP: f32 = 24.;
/// The line above each picture, with its number.
const LINE: f32 = look::NUMBER + 8.;
/// Room for what the keys do, right of the numbers.
const KEYS: f32 = 160.;
const STAGE: &str = "answer-stack-pictures";
const ALONE: &str = "answer-stack-picture-alone";

/// A picture and its choice.
type Pictured<'a> = (usize, &'a Picture);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Gallery {
    #[default]
    All,
    /// The picture of this choice.
    One(usize),
    /// The terminal has their place.
    Aside,
}

impl Workspace {
    /// The pictures of the question he is on, each with its choice. One that can't be read is not
    /// among them.
    fn pictured(&self) -> Vec<(usize, &Shot)> {
        let Some(asked) = self.question_card.asked() else {
            return Vec::new();
        };
        let choices = asked.question.choices.iter().enumerate();
        let shots = choices.filter_map(|(at, choice)| {
            let path = choice.picture.as_deref()?;
            Some((at, self.shot(&asked.place, &asked.question.stamp, path)?))
        });
        shots
            .filter(|(_, shot)| !matches!(shot, Shot::Missing))
            .collect()
    }

    /// Whether the pictures have the place of the terminal in Answer Stack.
    pub(in crate::app) fn shows_pictures(&self) -> bool {
        self.is_answer_stack_open()
            && !self.page.is_shown()
            && self.question_card.gallery != Gallery::Aside
            && !self.pictured().is_empty()
    }

    /// What Ctrl+R does, on the card and in Answer Stack. It goes from the page to the pictures and
    /// on to the terminal.
    pub(in crate::app) fn view_action(&self) -> Option<&'static str> {
        let page = self.page_action();
        if self.shows_pictures() {
            Some("Show terminal")
        } else if self.pictured().is_empty() || page.is_some() && !self.page.is_shown() {
            page
        } else if self.is_answer_stack_open() {
            Some("Show pictures")
        } else {
            Some("Enlarge")
        }
    }

    /// The next of them in Answer Stack. False for a pane that has its terminal alone.
    pub(in crate::app) fn switch_view(&mut self, tx: &mut Tx) -> bool {
        if self.shows_pictures() {
            self.put_pictures_aside();
            return true;
        }
        if self.pictured().is_empty() || self.page_action().is_some() && !self.page.is_shown() {
            return self.switch_page(tx);
        }
        self.put_page_aside();
        self.question_card.gallery = Gallery::All;
        self.type_in_answer_stack(false);
        self.enter_bar(tx);
        true
    }

    pub(in crate::app) fn put_pictures_aside(&mut self) {
        self.question_card.gallery = Gallery::Aside;
    }

    /// Shows this one by itself, or all of them again.
    fn look_at(&mut self, gallery: Gallery, tx: &mut Tx) {
        if self.answer_stack_takes_keys(tx) {
            self.question_card.gallery = gallery;
        }
    }

    /// From one picture by itself to the next or the one before, and around.
    fn next_picture(&mut self, forward: bool) {
        let Gallery::One(at) = self.question_card.gallery else {
            return;
        };
        let all: Vec<usize> = self.pictured().iter().map(|(at, _)| *at).collect();
        let here = all.iter().position(|other| *other == at).unwrap_or(0);
        let next = here + if forward { 1 } else { all.len() - 1 };
        self.question_card.gallery = Gallery::One(all[next % all.len()]);
    }
}

/// What a key does with the pictures. The space bar and the arrows are the reply's once it has text.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, empty: bool, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !s.shows_pictures() {
        return false;
    }
    let gallery = s.question_card.gallery;
    let first = s.pictured()[0].0;
    match (&ev.key, gallery) {
        (Key::Escape, Gallery::One(_)) => s.question_card.gallery = Gallery::All,
        (Key::Text(space), _) if empty && space == " " => {
            if !tx.key_repeat() {
                s.question_card.gallery = match gallery {
                    Gallery::One(_) => Gallery::All,
                    _ => Gallery::One(first),
                };
            }
        }
        (Key::Left | Key::Right, Gallery::One(_)) if empty => s.next_picture(ev.key == Key::Right),
        (Key::Up | Key::Down, Gallery::One(_)) if empty => {
            tx.scroll_page(ALONE, if ev.key == Key::Down { 1 } else { -1 });
        }
        _ => return false,
    }
    crate::app::input::consume_key(s, ev, tx);
    true
}

/// Where each picture stands in `room`, below a line for its number. Those beside each other are as
/// high as each other, and no picture is larger than it is. Of all numbers of lines it takes the one
/// whose smallest picture is the largest, and of two that are the same the lower one.
fn arrange(room: [f32; 2], sizes: &[[f32; 2]]) -> Vec<[f32; 4]> {
    let smallest = |places: &Vec<[f32; 4]>| {
        let areas = places.iter().map(|[_, _, w, h]| w * h);
        areas.fold(f32::INFINITY, f32::min)
    };
    (1..=sizes.len())
        .rev()
        .map(|lines| in_lines(room, sizes, lines))
        .max_by(|a, b| smallest(a).total_cmp(&smallest(b)))
        .unwrap_or_default()
}

fn in_lines(room: [f32; 2], sizes: &[[f32; 2]], lines: usize) -> Vec<[f32; 4]> {
    let gaps = |of: usize| GAP * (of - 1) as f32;
    let lines: Vec<_> = sizes.chunks(sizes.len().div_ceil(lines)).collect();
    let share = (room[1] - gaps(lines.len())) / lines.len() as f32 - LINE;
    let drawn = lines.iter().map(|line| {
        let ratios: f32 = line.iter().map(|[w, h]| w / h).sum();
        let high = ((room[0] - gaps(line.len())) / ratios).min(share).max(1.);
        let sizes = line
            .iter()
            .map(|[w, h]| [w / h * high.min(*h), high.min(*h)]);
        sizes.collect::<Vec<_>>()
    });
    let drawn: Vec<_> = drawn.collect();
    let high = |line: &[[f32; 2]]| LINE + line.iter().map(|size| size[1]).fold(0., f32::max);
    let all = drawn.iter().map(|line| high(line)).sum::<f32>() + gaps(drawn.len());
    let mut y = (room[1] - all) / 2.;
    let mut places = Vec::new();
    for line in &drawn {
        let wide = line.iter().map(|size| size[0]).sum::<f32>() + gaps(line.len());
        let mut x = (room[0] - wide) / 2.;
        for [w, h] in line {
            places.push([x, y + LINE, *w, *h]);
            x += w + GAP;
        }
        y += high(line) + GAP;
    }
    places
}

/// All of them, below what the keys do where a number would stand in its way.
fn beside_each_other(room: [f32; 2], sizes: &[[f32; 2]]) -> Vec<[f32; 4]> {
    let places = arrange(room, sizes);
    let in_the_way = |[x, y, ..]: &[f32; 4]| *y < 2. * LINE && x + look::NUMBER > room[0] - KEYS;
    if !places.iter().any(in_the_way) {
        return places;
    }
    let mut places = arrange([room[0], room[1] - LINE], sizes);
    places.iter_mut().for_each(|place| place[1] += LINE);
    places
}

/// One by itself: whole, or as wide as fits if that makes it a third larger. Then it scrolls.
fn by_itself(room: [f32; 2], size: [f32; 2]) -> [f32; 4] {
    let whole = arrange(room, &[size])[0];
    let wide = size[0].min(room[0]);
    if wide * 0.75 < whole[2] {
        return whole;
    }
    [(room[0] - wide) / 2., LINE, wide, wide * size[1] / size[0]]
}

fn scrolls(room: [f32; 2], place: [f32; 4]) -> bool {
    place[3] > room[1] - LINE + 1.
}

/// The pictures in Answer Stack, or none while its page or its terminal shows.
pub(in crate::app) fn content(s: &Workspace, frame: &Frame, px: f32) -> Option<El> {
    if !s.shows_pictures() {
        return None;
    }
    let stage = el()
        .key(STAGE)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .clip_rounded(0.)
        .fill(rgb(look::stage()));
    // The view runs again before the first frame shows, once this is known.
    let Some(size) = rune::memo::layout_size(STAGE) else {
        return Some(stage);
    };
    let [width, height] = size.map(|side| side / s.ui_scale());
    let room = [width - 2. * frame.edge, height - 2. * MARGIN].map(|side| side.max(1.));
    let shots = s.pictured();
    let ready = shots.iter().filter_map(|(at, shot)| match shot {
        Shot::Ready(picture) => Some((*at, picture)),
        _ => None,
    });
    let ready: Vec<Pictured> = ready.collect();
    // Where one stands depends on the size of all.
    if ready.len() < shots.len() {
        let waits = text("Loading pictures…")
            .key("answer-stack-pictures-wait")
            .role("status")
            .font(look::body())
            .color(rgb(look::tone_on(look::stage(), 0.75)));
        let waits = (!s.answer_stack_is_new()).then_some(waits);
        return Some(stage.center().children(waits));
    }
    let one = ready
        .iter()
        .find(|(at, _)| s.question_card.gallery == Gallery::One(*at));
    let inside = match one {
        Some(one) => alone(s, room, px, *one, ready.len() > 1),
        None => all(s, room, px, &ready),
    };
    let inside = el()
        .key("answer-stack-pictures-room")
        .absolute(frame.edge, MARGIN)
        .size(room[0], room[1])
        .children(inside);
    Some(stage.child(inside))
}

fn all(s: &Workspace, room: [f32; 2], px: f32, pictures: &[Pictured]) -> Vec<El> {
    let sizes: Vec<_> = pictures.iter().map(|(_, picture)| picture.size).collect();
    // A single one is already as large as it gets, unless it scrolls.
    let closer = sizes.len() > 1 || scrolls(room, by_itself(room, sizes[0]));
    let first = Gallery::One(pictures[0].0);
    let key = closer && s.question_card.flow.reply_is_empty();
    let key = key.then(|| {
        action(
            "answer-stack-look-closer",
            "Look closer",
            "Space",
            move |s, tx| {
                s.look_at(first, tx);
            },
        )
    });
    let places = pictures.iter().zip(beside_each_other(room, &sizes));
    places
        .flat_map(|(one, place)| {
            let place = snap(place, px);
            let press = closer.then_some(Gallery::One(one.0));
            [number(s, one.0, place), drawn(s, *one, place, press)]
        })
        .chain([keys().children(key)])
        .collect()
}

fn alone(s: &Workspace, room: [f32; 2], px: f32, one: Pictured, several: bool) -> Vec<El> {
    let empty = s.question_card.flow.reply_is_empty();
    let next = (several && empty).then(|| {
        action(
            "answer-stack-next-picture",
            "Switch pictures",
            "← →",
            |s, _| {
                s.next_picture(true);
            },
        )
    });
    let back = action(
        "answer-stack-all-pictures",
        if several { "Show all" } else { "Fit in view" },
        if empty { "Space" } else { "Esc" },
        |s, tx| s.look_at(Gallery::All, tx),
    );
    let place = snap(by_itself(room, one.1.size), px);
    let [x, _, w, h] = place;
    let picture = if scrolls(room, place) {
        let whole = drawn(s, one, [x, 0., w, h], Some(Gallery::All));
        el().key(ALONE)
            .absolute(0., LINE)
            .size(room[0], room[1] - LINE)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(el().w_full().h(h).child(whole))
    } else {
        drawn(s, one, place, Some(Gallery::All))
    };
    vec![
        number(s, one.0, place),
        picture,
        keys().children(next).child(back),
    ]
}

/// What a key does, on the stage.
fn action(
    key: &'static str,
    label: &'static str,
    caps: &str,
    on_press: impl Fn(&mut Workspace, &mut Tx) + 'static,
) -> El {
    look::action_on(look::stage(), key, label, caps, 0.75, on_press)
}

/// On the screen's pixels.
fn snap(place: [f32; 4], px: f32) -> [f32; 4] {
    place.map(|at| (at * px).round() / px)
}

/// What the keys do.
fn keys() -> El {
    row()
        .key("answer-stack-picture-keys")
        .pin(None, Some(0.), Some(0.), None)
        .gap(24.)
        .center_y()
}

fn number(s: &Workspace, at: usize, [x, y, ..]: [f32; 4]) -> El {
    el().key(format!("answer-stack-picture-number:{}", at + 1))
        .absolute(x, y - LINE)
        .child(look::number(at + 1, digits_count(s)))
}

/// A press on it shows `press`.
fn drawn(
    s: &Workspace,
    (at, picture): Pictured,
    [x, y, w, h]: [f32; 4],
    press: Option<Gallery>,
) -> El {
    let asked = s.question_card.asked();
    let choice = asked.map_or("", |asked| &asked.question.choices[at].label);
    let drawn = el()
        .key(format!("answer-stack-picture:{}", at + 1))
        .label(format!("{}. {choice}", at + 1))
        .absolute(x, y)
        .size(w, h)
        .pixels(&picture.pixels);
    let Some(gallery) = press else {
        return drawn.role("img");
    };
    drawn
        .role("button")
        .tab_index(-1)
        .preserve_focus_on_press(true)
        .cursor(if gallery == Gallery::All {
            Cursor::ZoomOut
        } else {
            Cursor::ZoomIn
        })
        .on_press(move |s: &mut Workspace, tx: &mut Tx| s.look_at(gallery, tx))
}

#[cfg(test)]
#[path = "gallery_tests.rs"]
mod tests;
