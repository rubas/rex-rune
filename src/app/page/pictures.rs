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

/// A page rests once no new picture came for this long.
const REST: Duration = Duration::from_millis(70);
/// How long after a sharp picture the browser may send a blurred one of the same page. A page that
/// nobody sees has to rest as long before it stands still, because more of it may come.
const SETTLE: Duration = Duration::from_millis(500);
/// How long a page that never rests goes on when nobody sees it.
const MOST: Duration = Duration::from_secs(5);

/// What the browser and the window say about the page.
pub(super) enum Shot {
    /// One of the pictures that come as the page changes, with its size in points.
    Moving(String, [f32; 2]),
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
    /// When a sharp picture showed the page as it is.
    settled: Option<Instant>,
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
            Act::AskStill => self.asked = Some(now),
            Act::Stop => (self.runs, self.asked) = (false, None),
        }
    }

    /// Another picture of a moving page came. False when it only repeats, less sharp, what
    /// shows.
    fn moved(&mut self, now: Instant, stirred: Option<Instant>) -> bool {
        (self.blurred, self.last) = (Some(now), now);
        let repeats = |at: Instant| now < at + SETTLE && stirred < Some(at);
        !self.settled.is_some_and(repeats)
    }

    /// The sharp picture came. False when the page moved on since, and another one follows.
    fn stilled(&mut self, now: Instant, stirred: Option<Instant>) -> bool {
        let Some(asked) = self.asked.take() else {
            return false;
        };
        if self.blurred.is_some() && stirred > Some(asked) {
            return false;
        }
        (self.settled, self.last) = (Some(now), now);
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
        (self.runs, self.settled) = (true, self.settled.map(|_| now));
        true
    }

    fn changed(&mut self, now: Instant) {
        (self.runs, self.settled, self.asked) = (true, None, None);
        (self.last, self.since) = (now, now);
    }
}

enum Newest {
    Moving([f32; 2]),
    Still(String),
}

/// Draws the page for as long as there is one.
pub(super) fn draw(tab: &Arc<Tab>, shots: &flume::Receiver<Shot>) {
    let mut rests = Rests::new(Instant::now());
    let (mut last, mut still) = (String::new(), [0.; 2]);
    let mut shown: Option<(Pixels, [f32; 2])> = None;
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
                    Act::AskStill => {
                        let size = tab.size();
                        still = [size.width as f32, size.height as f32];
                        tab.still();
                    }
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
                Shot::Moving(data, size) => {
                    if rests.runs && data != last {
                        last = data;
                        if rests.moved(now, stirred) {
                            newest = Some(Newest::Moving(size));
                        }
                    }
                }
                Shot::Still(data) => {
                    if rests.stilled(now, stirred) {
                        newest = Some(Newest::Still(data));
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
        let (data, size) = match &newest {
            Some(Newest::Moving(size)) => (&last, *size),
            Some(Newest::Still(data)) => (data, still),
            None => continue,
        };
        let bytes = BASE64_STANDARD.decode(data).unwrap_or_default();
        let Some((width, height, rgba)) = picture::rgba(&bytes, [8192; 2]) else {
            continue;
        };
        match &shown {
            Some((pixels, before)) if *before == size => {
                pixels.set_shared(width, height, rgba.into());
            }
            _ => {
                let pixels = Pixels::from_shared(width, height, rgba.into());
                shown = Some((pixels.clone(), size));
                tab.tell(Told::Drawn(pixels, size));
            }
        }
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
