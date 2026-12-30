//! What the phone has already. It gets only what changed, and no more than it can take, so that a
//! slow network shows the newest state and not a queue of old ones.
use super::{Entry, screen::Run};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

/// How much of one kind may be on its way before the next message waits for the phone. Small
/// changes keep coming over a long way, a slow network is through with this in a quarter of a
/// second, and a busy list never holds up the open terminal.
const ROOM: usize = 8 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    List,
    Frame,
}

impl Kind {
    /// The time between two.
    fn apart(self) -> Duration {
        Duration::from_millis(match self {
            Self::List => 250,
            Self::Frame => 50,
        })
    }
}

/// When the next message may go out.
pub struct Pace {
    /// Whether the phone says what it took.
    pub sync: bool,
    count: u64,
    /// The number, the kind and the size of what it hasn't taken yet.
    on_its_way: VecDeque<(u64, Kind, usize)>,
    list: Option<Instant>,
    frame: Option<Instant>,
}

impl Pace {
    pub fn new(sync: bool) -> Self {
        Self {
            sync,
            count: 0,
            on_its_way: VecDeque::new(),
            list: None,
            frame: None,
        }
    }

    fn last(&mut self, kind: Kind) -> &mut Option<Instant> {
        match kind {
            Kind::List => &mut self.list,
            Kind::Frame => &mut self.frame,
        }
    }

    /// How long to wait, or nothing while the phone has to take an earlier one first.
    pub fn wait(&mut self, kind: Kind, now: Instant) -> Option<Duration> {
        let same = self.on_its_way.iter().filter(|(_, of, _)| *of == kind);
        if same.map(|(_, _, size)| size).sum::<usize>() >= ROOM {
            return None;
        }
        let next = self.last(kind).map(|last| last + kind.apart());
        Some(next.map_or(Duration::ZERO, |next| next.saturating_duration_since(now)))
    }

    /// The number of the next message, for a phone that says what it took.
    pub fn next(&self) -> Option<u64> {
        self.sync.then_some(self.count + 1)
    }

    pub fn sent(&mut self, kind: Kind, now: Instant, size: usize) {
        *self.last(kind) = Some(now);
        if self.sync {
            self.count += 1;
            self.on_its_way.push_back((self.count, kind, size));
        }
    }

    pub fn took(&mut self, n: u64) {
        self.on_its_way.retain(|(sent, ..)| *sent > n);
    }
}

/// The length of a tag, which stands for a task and all that we said about it. The phone keeps the
/// tags and names them on its next connection, so that it gets only what it missed.
pub const TAG: usize = 8;

pub fn tags(tasks: &[Entry]) -> Vec<String> {
    let tag = |task| {
        let hash = Sha256::digest(serde_json::to_vec(task).expect("a task"));
        URL_SAFE_NO_PAD.encode(&hash[..TAG / 4 * 3])
    };
    tasks.iter().map(tag).collect()
}

#[derive(Serialize)]
pub struct Tagged<'a> {
    #[serde(flatten)]
    task: &'a Entry,
    tag: &'a str,
}

/// The tasks whose tag the phone doesn't have.
pub fn tasks<'a>(had: &[String], now: &'a [Entry], tags: &'a [String]) -> Vec<Tagged<'a>> {
    let had: HashSet<&String> = had.iter().collect();
    let all = now.iter().zip(tags).filter(|(_, tag)| !had.contains(tag));
    all.map(|(task, tag)| Tagged { task, tag }).collect()
}

/// Rows that the phone has: where they go, where they are in its last picture and how many.
#[derive(Serialize, Debug, PartialEq, Clone, Copy)]
pub struct Same(usize, usize, usize);

/// The rows of a picture that the last one doesn't have, also not in another place, as after a
/// line of output.
pub fn rows<'a>(before: &[Vec<Run>], now: &'a [Vec<Run>]) -> (Vec<&'a Vec<Run>>, Vec<Same>) {
    let places: HashMap<_, _> = before.iter().enumerate().map(|(y, row)| (row, y)).collect();
    let (mut new, mut same) = (vec![], Vec::<Same>::new());
    for (y, row) in now.iter().enumerate() {
        if let Some(Same(at, from, count)) = same.last_mut()
            && *at + *count == y
            && before.get(*from + *count) == Some(row)
        {
            *count += 1;
        } else if before.get(y) == Some(row) {
            same.push(Same(y, y, 1));
        } else if let Some(from) = places.get(row) {
            same.push(Same(y, *from, 1));
        } else {
            new.push(row);
        }
    }
    (new, same)
}

#[test]
fn the_phone_can_put_every_picture_together() {
    let row = |n: u32| vec![Run::plain(&n.to_string())];
    // Small numbers, so that rows repeat, move, come and go.
    let mut seed = 7u32;
    let mut random = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % below
    };
    let mut before = vec![];
    for _ in 0..2_000 {
        let now: Vec<Vec<Run>> = (0..random(9)).map(|_| row(random(6))).collect();
        let (new, same) = rows(&before, &now);
        let mut made = vec![None; now.len()];
        for Same(at, from, count) in same {
            for i in 0..count {
                assert!(made[at + i].replace(before[from + i].clone()).is_none());
            }
        }
        let mut new = new.into_iter();
        for row in &mut made {
            if row.is_none() {
                *row = new.next().cloned();
            }
        }
        assert_eq!(new.next(), None);
        assert_eq!(
            made.into_iter().map(Option::unwrap).collect::<Vec<_>>(),
            now
        );
        before = now;
    }
}

#[test]
fn a_line_of_output_sends_one_row() {
    let row = |n: usize| vec![Run::plain(&n.to_string())];
    let before: Vec<_> = (0..40).map(row).collect();
    let now: Vec<_> = (1..41).map(row).collect();
    assert_eq!(rows(&before, &now), (vec![&now[39]], vec![Same(0, 1, 39)]));
}

#[test]
fn nothing_more_goes_out_until_the_phone_took_it() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut pace = Pace::new(true);
    assert_eq!(pace.wait(Kind::Frame, at(0)), Some(Duration::ZERO));
    assert_eq!(pace.next(), Some(1));
    pace.sent(Kind::Frame, at(0), ROOM - 1);
    assert_eq!(
        pace.wait(Kind::Frame, at(20)),
        Some(Duration::from_millis(30))
    );
    assert_eq!(pace.wait(Kind::List, at(20)), Some(Duration::ZERO));
    assert_eq!(pace.next(), Some(2));
    pace.sent(Kind::List, at(50), 1);
    pace.sent(Kind::Frame, at(50), 1);
    assert_eq!(pace.wait(Kind::Frame, at(9_000)), None);
    assert_eq!(pace.wait(Kind::List, at(9_000)), Some(Duration::ZERO));
    pace.took(1);
    assert_eq!(pace.wait(Kind::Frame, at(9_000)), Some(Duration::ZERO));
    assert_eq!(
        pace.wait(Kind::List, at(100)),
        Some(Duration::from_millis(200))
    );

    // An app that says nothing gets as much as before, only not faster than it can show it.
    let mut pace = Pace::new(false);
    for ms in [0, 50, 100] {
        assert_eq!(pace.wait(Kind::Frame, at(ms)), Some(Duration::ZERO));
        assert_eq!(pace.next(), None);
        pace.sent(Kind::Frame, at(ms), ROOM);
    }
}
