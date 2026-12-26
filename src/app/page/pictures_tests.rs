use super::*;
use std::collections::VecDeque;

const MS: Duration = Duration::from_millis(1);

fn started() -> (Rests, Instant) {
    let now = Instant::now();
    (Rests::new(now), now)
}

#[test]
fn a_page_loaded_ahead_is_drawn_sharp_and_then_stands_still() {
    let (mut page, t) = started();
    assert!(page.moved(t + 100 * MS, None));
    let (at, act) = page.next().unwrap();
    assert_eq!((at, act), (t + 100 * MS + REST, Act::AskStill));
    page.does(act, at);
    assert!(page.stilled(at + 40 * MS, None));
    // An image still comes. It is drawn sharp at once.
    assert_eq!(page.next(), Some((t + MOST, Act::Stop)));
    assert!(!page.moved(at + 90 * MS, None));
    page.loads = false;
    let (at, act) = page.next().unwrap();
    assert_eq!(act, Act::AskStill);
    page.does(act, at);
    assert!(page.stilled(at + 40 * MS, None));
    let (at, act) = page.next().unwrap();
    assert_eq!((at, act), (page.last + SETTLE, Act::Stop));
    page.does(act, at);
    assert_eq!(page.next(), None);
}

#[test]
fn a_page_shows_as_he_left_it_until_it_is_sharp_again() {
    let (mut page, t) = started();
    page.settled = Some((t, 0));
    page.does(Act::Stop, t);
    let t = t + 60_000 * MS;
    assert!(page.looks(true, t));
    // The browser sends the page again, less sharp.
    assert!(!page.moved(t + 20 * MS, None));
    assert_eq!(page.next(), Some((t + 20 * MS + REST, Act::AskStill)));
    // His wheel shows at once.
    assert!(page.moved(t + 40 * MS, Some(t + 30 * MS)));
    assert!(!page.looks(false, t + 50 * MS), "it still runs");
}

#[test]
fn a_page_that_moves_by_itself_shows_and_a_late_repeat_does_not() {
    let (mut page, t) = started();
    let rests = |page: &mut Rests, at: Instant| {
        page.does(Act::AskStill, at);
        assert!(page.stilled(at + 40 * MS, None));
    };
    assert!(page.moved(t, None));
    rests(&mut page, t + 70 * MS);
    // A slow machine sends it again long after.
    for after in [900, 2_000, 9_000] {
        assert!(!page.moved(t + after * MS, None), "{after} ms");
        rests(&mut page, t + (after + 70) * MS);
    }
    let t = t + 60_000 * MS;
    let shows: Vec<bool> = (0..5).map(|n| page.moved(t + n * 16 * MS, None)).collect();
    assert_eq!(shows, [false, false, true, true, true]);
}

/// Whatever comes in any order: a page nobody sees soon stands still, and one he sees ends sharp,
/// with a picture of the page as it is.
#[test]
fn no_page_runs_on_unseen_and_none_stays_blurred() {
    for seed in 1..=400_u64 {
        let mut state = seed * 0x9e37_79b9;
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let (mut page, mut now) = started();
        let mut stirred = None;
        // When the stills that are on their way arrive, and which page each one shows.
        let mut comes: VecDeque<(Instant, u32)> = VecDeque::new();
        let mut shows = 0;
        // Whether its pictures come as it moves, and whether it does.
        let (mut casts, mut awake) = (true, true);
        let comes_at = |now: Instant, before: Option<&(Instant, u32)>, below: u64| {
            let at = now + (40 + below as u32) * MS;
            before.map_or(at, |(before, _)| at.max(*before))
        };
        for _ in 0..80 {
            match below(7) {
                0 => {
                    let runs = page.looks(below(2) == 0, now);
                    (casts, awake) = (casts || runs, awake || runs);
                }
                1 => {
                    page.changed(now);
                    shows += 1;
                    (casts, awake) = (true, true);
                }
                2 => page.loads = below(2) == 0,
                3 => stirred = Some(now),
                _ if casts => _ = page.moved(now, stirred),
                _ => {}
            }
            let until = now + below(400) as u32 * MS;
            loop {
                let next = page.next().filter(|(at, _)| *at <= until);
                let still = comes.front().copied().filter(|(at, _)| *at <= until);
                match (next, still) {
                    (Some((at, act)), still) if still.is_none_or(|(still, _)| at < still) => {
                        now = now.max(at);
                        page.does(act, now);
                        if act == Act::AskStill {
                            comes.push_back((comes_at(now, comes.back(), below(300)), shows));
                        } else {
                            (casts, awake) = (false, false);
                        }
                    }
                    (_, Some((at, shown))) => {
                        now = now.max(at);
                        comes.pop_front();
                        awake = true;
                        if page.stilled(now, stirred) {
                            assert_eq!(shown, shows, "seed {seed}: an earlier page counts");
                        }
                    }
                    _ => break,
                }
            }
            now = until;
        }
        // Nothing comes any more, or a page that never rests goes on.
        let restless = below(2) == 0;
        let end = now + MOST + 3 * SETTLE;
        while now < end {
            now += 16 * MS;
            if restless && !page.front && casts {
                page.moved(now, stirred);
            }
            if comes.pop_front_if(|(at, _)| *at <= now).is_some() {
                awake = true;
                page.stilled(now, stirred);
            }
            if let Some((_, act)) = page.next().filter(|(at, _)| *at <= now) {
                page.does(act, now);
                if act == Act::AskStill {
                    comes.push_back((comes_at(now, comes.back(), 0), shows));
                } else {
                    (casts, awake) = (false, false);
                }
            }
        }
        assert!(page.front || !awake, "seed {seed}: runs on unseen");
        assert!(page.blurred.is_none(), "seed {seed}: stays blurred");
        let sharp = page.settled.is_some() || page.last < end - MOST;
        assert!(sharp || restless || !page.front, "seed {seed}: never sharp");
    }
}
