//! When a page is drawn: each picture that comes while it moves, a sharp one once it rests, and
//! none while nobody looks.
use super::tab::{Tab, Told};
use crate::app::question_card::picture;
use base64::{Engine, prelude::BASE64_STANDARD};
use rune::Pixels;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// A page rests once no new picture came for this long.
const REST: Duration = Duration::from_millis(70);
/// So many blurred pictures may follow a sharp one of the same page. One that moves by itself sends
/// more.
const REPEATS: u32 = 2;
/// How long a page that nobody sees rests before it stands still, because more of it may come.
const SETTLE: Duration = Duration::from_millis(500);
/// How long a page that never rests goes on when nobody sees it.
const MOST: Duration = Duration::from_secs(5);

/// What the browser and the window say about the page.
pub(super) enum Shot {
    /// One of the pictures that come as the page changes.
    Moving(String),
    /// The page at rest, at the screen's pixels.
    Still(String),
    /// Whether its files are still on their way.
    Loads(bool),
    /// Whether he sees it.
    Look(bool),
    Changed,
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    AskStill,
    Stop,
}

/// Knows what to do next, with no browser and no clock of its own.
struct Rests {
    front: bool,
    runs: bool,
    loads: bool,
    /// When the last picture came that no sharp one followed yet.
    blurred: Option<Instant>,
    /// Since when a sharp picture is on its way.
    asked: Option<Instant>,
    /// How many are, with those of the page before it changed.
    flying: u32,
    /// When a sharp picture showed the page as it is, and how many blurred ones came since.
    settled: Option<(Instant, u32)>,
    /// When something last changed.
    last: Instant,
    /// Since when it runs with nobody looking.
    since: Instant,
}

impl Rests {
    fn new(now: Instant) -> Self {
        Self {
            front: false,
            runs: true,
            loads: true,
            blurred: None,
            asked: None,
            flying: 0,
            settled: None,
            last: now,
            since: now,
        }
    }

    fn next(&self) -> Option<(Instant, Act)> {
        let latest = self.since + MOST;
        if let Some(at) = self.blurred.filter(|_| self.asked.is_none()) {
            let rest = at + REST;
            let rest = if self.front { rest } else { rest.min(latest) };
            return Some((rest, Act::AskStill));
        }
        if self.front || !self.runs {
            return None;
        }
        let stop = if self.asked.is_some() {
            latest + SETTLE
        } else if self.loads {
            latest
        } else {
            latest.min(self.last + SETTLE)
        };
        Some((stop, Act::Stop))
    }

    fn does(&mut self, act: Act, now: Instant) {
        self.blurred = None;
        match act {
            Act::AskStill => (self.asked, self.flying) = (Some(now), self.flying + 1),
            Act::Stop => (self.runs, self.asked) = (false, None),
        }
    }

    /// Another picture of a moving page came. False when it only repeats, less sharp, what
    /// shows.
    fn moved(&mut self, now: Instant, stirred: Option<Instant>) -> bool {
        (self.blurred, self.last) = (Some(now), now);
        let Some((at, since)) = &mut self.settled else {
            return true;
        };
        *since += 1;
        *since > REPEATS || stirred > Some(*at)
    }

    /// The sharp picture came. False when the page moved on since, and another one follows.
    fn stilled(&mut self, now: Instant, stirred: Option<Instant>) -> bool {
        self.flying -= 1;
        // The browser wakes a page to draw it, and one that stood still has to stop once more.
        self.runs |= self.flying == 0;
        // They come in turn, and only the last one shows the page as it is.
        let Some(asked) = self.asked.take_if(|_| self.flying == 0) else {
            return false;
        };
        if self.blurred.is_some() && stirred > Some(asked) {
            return false;
        }
        (self.settled, self.last) = (Some((now, 0)), now);
        true
    }

    /// Whether it has to run again.
    fn looks(&mut self, front: bool, now: Instant) -> bool {
        self.front = front;
        (self.last, self.since) = (now, now);
        if !front || self.runs {
            return false;
        }
        // It shows as it was, until it is drawn sharp as it is now.
        (self.runs, self.settled) = (true, self.settled.map(|_| (now, 0)));
        true
    }

    fn changed(&mut self, now: Instant) {
        (self.runs, self.settled, self.asked) = (true, None, None);
        (self.last, self.since) = (now, now);
    }
}

/// Draws the page for as long as there is one.
pub(super) fn draw(tab: &Arc<Tab>, shots: &flume::Receiver<Shot>) {
    let mut rests = Rests::new(Instant::now());
    let mut last = String::new();
    let mut shown: Option<(Pixels, [f32; 2])> = None;
    let mut spare = Vec::new();
    loop {
        let next = rests.next();
        let shot = match next {
            Some((at, _)) if at <= Instant::now() => Err(flume::RecvTimeoutError::Timeout),
            Some((at, _)) => shots.recv_deadline(at),
            None => shots
                .recv()
                .map_err(|_| flume::RecvTimeoutError::Disconnected),
        };
        let first = match (shot, next) {
            (Ok(shot), _) => shot,
            (Err(flume::RecvTimeoutError::Timeout), Some((_, act))) => {
                rests.does(act, Instant::now());
                match act {
                    Act::AskStill => tab.still(),
                    Act::Stop => tab.run(false),
                }
                continue;
            }
            _ => return,
        };
        let (now, stirred) = (Instant::now(), tab.stirred());
        let mut newest = None;
        for shot in std::iter::once(first).chain(shots.try_iter()) {
            match shot {
                Shot::Moving(data) => {
                    if rests.runs && data != last {
                        if rests.moved(now, stirred) {
                            newest = Some((data.clone(), false));
                        }
                        last = data;
                    }
                }
                Shot::Still(data) => {
                    if rests.stilled(now, stirred) {
                        newest = Some((data, true));
                    }
                }
                Shot::Loads(loads) => rests.loads = loads,
                Shot::Look(front) => {
                    if rests.looks(front, now) {
                        tab.run(true);
                    }
                }
                Shot::Changed => {
                    rests.changed(now);
                    tab.run(true);
                }
                Shot::Over => return,
            }
        }
        let Some((data, sharp)) = newest else {
            continue;
        };
        let bytes = BASE64_STANDARD.decode(data).unwrap_or_default();
        let decoded = if sharp {
            picture::rgba(&bytes, [8192; 2])
        } else {
            moving(&bytes, std::mem::take(&mut spare))
        };
        let Some((width, height, rgba)) = decoded else {
            continue;
        };
        // One from before the last resize would show stretched. Another one follows.
        let size = tab.size();
        let [wide, high] = tab.pixels(size, sharp);
        if width.abs_diff(wide) > 2 || height.abs_diff(high) > 2 {
            continue;
        }
        let size = [size.width as f32, size.height as f32];
        match &shown {
            Some((pixels, before)) if *before == size => {
                spare = pixels.replace(width, height, rgba);
            }
            _ => {
                let pixels = Pixels::from_rgba(width, height, rgba);
                shown = Some((pixels.clone(), size));
                tab.tell(Told::Drawn(pixels, size));
            }
        }
    }
}

/// A picture of the page as it moves, in the memory of an earlier one: 17 MB of new memory sixty
/// times a second makes the whole machine stutter.
fn moving(jpeg: &[u8], mut rgba: Vec<u8>) -> Option<(u32, u32, Vec<u8>)> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    rgba.resize(decoder.output_buffer_size()?, 0);
    decoder.decode_into(&mut rgba).ok()?;
    Some((width as u32, height as u32, rgba))
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
