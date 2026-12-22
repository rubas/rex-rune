use super::*;

const PANES: usize = 2;
const CHANGES: usize = 3;

fn comment(pane: usize, change: usize, text: &str) -> ReviewComment {
    ReviewComment {
        endpoint: "unix:///a.sock".into(),
        block: format!("block:{pane}"),
        review: "/srv/review.json".into(),
        change: format!("Change {change}"),
        text: text.into(),
    }
}

fn changes() -> Vec<Change> {
    let change = |n| {
        serde_json::json!({
            "title": format!("Change {n}"),
            "link": (n == 1).then_some("https://example.com/pull/72"),
            "after": {"picture": "/srv/a.png"},
        })
    };
    let changes = (0..CHANGES).map(|n| serde_json::from_value(change(n)).unwrap());
    changes.collect()
}

#[test]
fn comments_stand_in_the_order_of_the_changes_and_a_dropped_change_comes_last() {
    let mut comments = [
        comment(0, 9, "Where did it go?"),
        comment(0, 2, "Fine"),
        comment(0, 1, " Smaller\nplease "),
    ];
    let behind = behind(&mut comments, &changes());
    let lines = [
        "\n\nMy comments on the review:",
        "- #72 Change 1: Smaller\n  please",
        "- Change 2: Fine",
        "- Change 9: Where did it go?",
    ];
    assert_eq!(behind, lines.join("\n"));
    assert_eq!(super::behind(&mut [], &changes()), "");
}

#[derive(Debug)]
enum Event {
    Write(usize, usize),
    Blank(usize, usize),
    Send(usize),
    /// An answer on its way ends: it arrived, or it didn't, or nobody knows.
    Land(usize, bool),
    Ask(usize),
    Go(usize),
    /// The host goes away or comes back.
    Host(bool),
    Wait(u64),
}

/// A fixed-seed xorshift, so the property runs the same way every time.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn event(&mut self) -> Event {
        use Event::*;
        match self.below(16) {
            0..5 => Write(self.below(PANES), self.below(CHANGES)),
            5 => Blank(self.below(PANES), self.below(CHANGES)),
            6..9 => Send(self.below(PANES)),
            9..11 => Land(self.below(3), self.below(2) == 0),
            11 => Ask(self.below(PANES)),
            12 => Go(self.below(PANES)),
            13 => Host(self.below(3) > 0),
            _ => Wait([100, 4_000, 11_000][self.below(3)]),
        }
    }
}

/// Every comment is kept as it was last written until it arrived with one answer, or its
/// question was gone for ten seconds.
fn run(seed: u64) {
    let mut rng = Rng(seed * 0x9e37_79b9);
    let (mut kept, mut gone) = (Vec::new(), Gone::default());
    let mut now = Instant::now();
    // What he wrote last on each change, and since when each question is gone.
    let mut written: [[Option<String>; CHANGES]; PANES] = Default::default();
    let mut away: [Option<Instant>; PANES] = [None; PANES];
    let mut asked = [true; PANES];
    let mut online = true;
    let mut flying: Vec<Vec<ReviewComment>> = Vec::new();
    let mut arrived: Vec<String> = Vec::new();
    for step in 0..60 {
        let event = rng.event();
        match event {
            Event::Write(pane, change) => {
                let text = format!("{seed}.{step}");
                keep(&mut kept, comment(pane, change, &text));
                written[pane][change] = Some(text);
            }
            Event::Blank(pane, change) => {
                keep(&mut kept, comment(pane, change, " \n"));
                written[pane][change] = None;
            }
            Event::Send(pane) => {
                let on = |c: &&ReviewComment| c.block == format!("block:{pane}");
                let mut along: Vec<_> = kept.iter().filter(on).cloned().collect();
                drop_all(&mut along, flying.iter().flatten());
                let text = behind(&mut along, &changes());
                assert!(along.iter().all(|c| text.contains(&c.text)));
                flying.push(along);
            }
            Event::Land(at, yes) if at < flying.len() => {
                let held = flying.remove(at);
                if yes {
                    drop_all(&mut kept, &held);
                    for c in held {
                        for text in written.iter_mut().flatten() {
                            text.take_if(|text| *text == c.text);
                        }
                        arrived.push(c.text);
                    }
                }
            }
            Event::Land(..) => {}
            Event::Ask(pane) => asked[pane] = true,
            Event::Go(pane) => asked[pane] = false,
            Event::Host(back) => online = back,
            Event::Wait(ms) => now += Duration::from_millis(ms),
        }
        let asks = |pane: usize| !online || asked[pane];
        let block = |c: &ReviewComment| usize::from(c.block == "block:1");
        let later = gone.sweep(&mut kept, |c| asks(block(c)), now);
        for pane in 0..PANES {
            let has = written[pane].iter().any(Option::is_some);
            if asks(pane) || !has {
                away[pane] = None;
                continue;
            }
            let since = *away[pane].get_or_insert(now);
            if now - since >= GONE {
                (written[pane], away[pane]) = (Default::default(), None);
            }
        }
        let context = format!("seed {seed}, step {step}, {event:?}");
        let mut expected: Vec<&String> = written.iter().flatten().flatten().collect();
        let mut held: Vec<&String> = kept.iter().map(|c| &c.text).collect();
        expected.sort();
        held.sort();
        assert_eq!(held, expected, "{context}");
        assert_eq!(
            later.is_some(),
            away.iter().any(Option::is_some),
            "{context}"
        );
        assert!(later.is_none_or(|later| later <= GONE), "{context}");
        let mut once = arrived.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), arrived.len(), "one arrived twice: {context}");
    }
}

#[test]
fn no_order_of_events_loses_a_comment_or_sends_one_twice() {
    for seed in 1..=5_000 {
        run(seed);
    }
}
