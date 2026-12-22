use super::*;
use rex_rune::connection::questions::Choice;

const HOSTS: usize = 2;
const PANES: usize = 4;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn place(pane: usize) -> Place {
    Place {
        host: HostId((pane % HOSTS) as u64),
        session: "s".into(),
        window: format!("w{pane}"),
        block: format!("b{pane}"),
    }
}

fn asked(pane: usize, words: &str, stamp: u32) -> Asked {
    Asked {
        place: place(pane),
        question: Question {
            page: None,
            record: "mark".into(),
            stamp: Some(stamp.to_string()),
            text: words.into(),
            why: None,
            choices: ["Yes", "No"]
                .map(|label| Choice {
                    label: label.into(),
                    picture: None,
                })
                .into(),
        },
    }
}

fn world(open: &[Asked]) -> World {
    World {
        open: open.to_vec(),
        ..Default::default()
    }
}

fn typed(flow: &mut Flow, text: &str) {
    *flow.reply_mut() = field(text);
}

#[test]
fn an_answer_opens_the_next_question_and_the_last_one_closes_the_card() {
    let start = Instant::now();
    let (a, b) = (asked(0, "a", 1), asked(1, "b", 2));
    let both = world(&[a.clone(), b.clone()]);
    let mut flow = Flow::default();
    assert!(flow.open(&both, |_| true, start));
    let now = start + GUARD;
    let send = flow.choose(1, now).unwrap();
    assert_eq!((send.asked.clone(), send.text.as_str()), (a, "1. Yes"));
    assert_eq!(flow.status(), Some(Status::Sending));
    assert_eq!(flow.landed(send.id, Sent::Yes, &both, now), None);
    // The program has not taken the first answer yet, and it is not asked again.
    assert_eq!(flow.card().unwrap().asked, b);
    typed(&mut flow, " later ");
    let send = flow.submit(now + GUARD).unwrap();
    assert_eq!((send.asked, send.text.as_str()), (b, "later"));
    flow.landed(send.id, Sent::Yes, &both, now + GUARD);
    assert!(flow.card().is_none());
}

#[test]
fn a_key_pressed_as_the_question_appears_answers_nothing() {
    let start = Instant::now();
    let mut flow = Flow::default();
    let mut open = world(&[asked(0, "a", 1)]);
    flow.open(&open, |_| true, start);
    assert_eq!(flow.choose(1, start + GUARD - ms(1)), None);
    // Another question takes its place just before the key.
    open = world(&[asked(0, "b", 2)]);
    let now = start + GUARD;
    flow.sync(&open, now);
    assert_eq!(flow.choose(1, now), None);
    assert_eq!(
        flow.choose(1, now + GUARD).unwrap().asked.question.text,
        "b"
    );
}

#[test]
fn an_answer_that_may_have_arrived_is_never_sent_again() {
    let start = Instant::now();
    let open = world(&[asked(0, "a", 1)]);
    let mut flow = Flow::default();
    flow.open(&open, |_| true, start);
    typed(&mut flow, "go");
    let send = flow.submit(start + GUARD).unwrap();
    flow.landed(send.id, Sent::Unknown, &open, start + GUARD);
    assert_eq!(flow.status(), Some(Status::Unsure));
    assert_eq!(flow.card().unwrap().reply.text, "go");
    assert_eq!(flow.submit(start + GUARD * 2), None);
    flow.close();
    flow.open(&open, |_| true, start + GUARD * 3);
    assert_eq!(flow.submit(start + GUARD * 5), None);
}

#[test]
fn an_answer_its_program_never_took_is_left_to_the_terminal() {
    let start = Instant::now();
    let open = world(&[asked(0, "a", 1)]);
    let mut flow = Flow::default();
    flow.open(&open, |_| true, start);
    let now = start + GUARD;
    let send = flow.choose(1, now).unwrap();
    flow.landed(send.id, Sent::Yes, &open, now);
    assert!(!flow.open(&open, |_| true, now + ANSWERED - ms(1)));
    assert!(flow.open(&open, |_| true, now + ANSWERED));
    assert_eq!(flow.status(), Some(Status::Unsure));
    assert_eq!(flow.choose(1, now + ANSWERED + GUARD), None);
}

/// It takes the answer after the step it is at, which can be a build of some minutes.
#[test]
fn an_answer_waits_as_long_as_its_program_works() {
    let start = Instant::now();
    let mut open = world(&[asked(0, "a", 1)]);
    open.working = vec![open.open[0].place.clone()];
    let mut flow = Flow::default();
    flow.open(&open, |_| true, start);
    let send = flow.choose(1, start + GUARD).unwrap();
    flow.landed(send.id, Sent::Yes, &open, start + GUARD);
    assert!(!flow.open(&open, |_| true, start + ANSWERED * 30));
    open.working.clear();
    assert!(flow.open(&open, |_| true, start + ANSWERED * 30));
    assert_eq!(flow.status(), Some(Status::Unsure));
}

/// A permission dialog in the same pane hides the question until it is settled.
#[test]
fn a_question_that_comes_back_still_has_its_answer() {
    let start = Instant::now();
    let open = world(&[asked(0, "a", 1)]);
    let mut flow = Flow::default();
    flow.open(&open, |_| true, start);
    typed(&mut flow, "go");
    let send = flow.submit(start + GUARD).unwrap();
    flow.landed(send.id, Sent::Unknown, &open, start + GUARD);
    flow.sync(&world(&[]), start + ms(1000));
    flow.sync(&open, start + ms(2000));
    assert_eq!(flow.status(), Some(Status::Unsure));
    assert_eq!(flow.submit(start + ms(3000)), None);
}

/// The choices are records of their own, which a program may report again.
#[test]
fn other_choices_under_an_answered_question_are_no_new_question() {
    let start = Instant::now();
    let mut open = world(&[asked(0, "a", 1)]);
    let mut flow = Flow::default();
    flow.open(&open, |_| true, start);
    let now = start + GUARD;
    open.open[0].question.choices.truncate(1);
    flow.sync(&open, now);
    assert_eq!(flow.choose(1, now), None, "a key for the choices before");
    let send = flow.choose(1, now + GUARD).unwrap();
    flow.landed(send.id, Sent::Unknown, &open, now + GUARD);
    open.open[0].question.choices.clear();
    flow.sync(&open, now + GUARD);
    assert_eq!(flow.status(), Some(Status::Unsure));
}

#[test]
fn a_choice_that_came_too_late_is_said_although_the_card_moves_on() {
    let start = Instant::now();
    let mut flow = Flow::default();
    flow.open(&world(&[asked(0, "a", 1)]), |_| true, start);
    let now = start + GUARD;
    let send = flow.choose(1, now).unwrap();
    let next = world(&[asked(0, "b", 2)]);
    let late = Sent::No(Refused::Closed);
    let said = flow.landed(send.id, late.clone(), &next, now);
    assert_eq!(said, Some((send, late)));
    flow.sync(&next, now);
    assert_eq!(flow.card().unwrap().asked.question.text, "b");
}

#[test]
fn a_question_already_read_takes_an_answer_while_its_host_reads_the_rest() {
    let start = Instant::now();
    let mut open = world(&[asked(0, "a", 1)]);
    open.reading.push(HostId(0));
    let mut flow = Flow::default();
    flow.open(&open, |_| true, start);
    flow.sync(&open, start);
    assert_eq!(flow.status(), None);
    assert!(flow.choose(1, start + GUARD).is_some());
}

#[test]
fn a_typed_reply_outlives_its_question_and_an_empty_one_does_not() {
    let start = Instant::now();
    let open = world(&[asked(0, "a", 1)]);
    let gone = world(&[]);
    for text in ["", "half a tho"] {
        let mut flow = Flow::default();
        flow.open(&open, |_| true, start);
        typed(&mut flow, text);
        assert_eq!(flow.sync(&gone, start), Some(SETTLE));
        assert!(flow.card().is_some(), "a program that reports again");
        flow.sync(&gone, start + SETTLE);
        assert_eq!(flow.card().is_some(), !text.is_empty());
        if !text.is_empty() {
            assert_eq!(flow.status(), Some(Status::Closed));
            assert_eq!(flow.submit(start + ms(5000)), None);
        }
    }
}

#[derive(Clone, Debug)]
enum Event {
    Ask(usize, usize),
    /// The program took an answer, or its pane closed.
    Take(usize),
    /// The program starts to work, or stops.
    Work(usize),
    /// A dialog that only the terminal can answer comes over the question, or goes.
    Dialog(usize),
    Offline(usize),
    /// Connected again, with nothing of its programs read yet.
    Online(usize),
    /// What this pane last reported is read.
    Read(usize),
    /// All of the host is.
    Heard(usize),
    Wait(u64),
    Open(Option<usize>),
    /// Answer Stack comes to this pane.
    Alone(usize),
    Step(bool),
    Close,
    Type(usize),
    Choose(usize),
    Submit,
    /// One of the answers on their way comes back.
    Land(usize, usize),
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
        match self.below(36) {
            0..3 => Ask(self.below(PANES), self.below(3)),
            3..5 => Take(self.below(PANES)),
            5 => Offline(self.below(HOSTS)),
            6 => Online(self.below(HOSTS)),
            7 => Heard(self.below(HOSTS)),
            8..12 => Wait([50, 200, 300, 11_000][self.below(4)]),
            12..15 => Open([None, Some(self.below(PANES))][self.below(2)]),
            15 => Step(self.below(2) == 0),
            16 => Close,
            17..19 => Type(self.below(9)),
            19..21 => Choose(1 + self.below(3)),
            21..23 => Submit,
            23..25 => Read(self.below(PANES)),
            25..27 => Work(self.below(PANES)),
            27..29 => Dialog(self.below(PANES)),
            29..32 => Alone(self.below(PANES)),
            _ => Land(self.below(2), self.below(4)),
        }
    }
}

/// The panes and hosts as they are, beside what the card was told of them.
struct Real {
    now: Instant,
    stamp: u32,
    panes: [Option<Asked>; PANES],
    working: [bool; PANES],
    dialog: [bool; PANES],
    /// The panes whose records the app has.
    read: [bool; PANES],
    /// Online, and reading.
    hosts: [(bool, bool); HOSTS],
    flying: Vec<Send>,
    /// Answers that arrived, or may have.
    arrived: Vec<Asked>,
    /// When each that surely did.
    taken: Vec<(Asked, Instant)>,
    /// Those that arrived at a program that has worked ever since.
    queued: Vec<Asked>,
}

impl Real {
    fn world(&self) -> World {
        let hosts = |pick: fn(&(bool, bool)) -> bool| {
            let picked = self.hosts.iter().enumerate().filter(move |(_, h)| pick(h));
            picked.map(|(i, _)| HostId(i as u64)).collect()
        };
        let read = |pane: &usize| self.read[*pane];
        let open = |pane: usize| self.panes[pane].clone().filter(|_| !self.dialog[pane]);
        let waits = |pane: &usize| self.dialog[*pane] || self.panes[*pane].is_some();
        let working = (0..PANES).filter(read).filter(|pane| self.working[*pane]);
        World {
            open: (0..PANES).filter(read).filter_map(open).collect(),
            working: working.filter_map(open).map(|a| a.place).collect(),
            panes: (0..PANES).filter(read).filter(waits).map(place).collect(),
            offline: hosts(|h| !h.0),
            reading: hosts(|h| h.0 && h.1),
        }
    }
}

fn run(seed: u64) {
    let mut rng = Rng(seed);
    let mut real = Real {
        now: Instant::now(),
        stamp: 0,
        panes: Default::default(),
        working: [false; PANES],
        dialog: [false; PANES],
        read: [true; PANES],
        hosts: [(true, false); HOSTS],
        flying: Vec::new(),
        arrived: Vec::new(),
        taken: Vec::new(),
        queued: Vec::new(),
    };
    let mut flow = Flow::default();
    let mut shown: Option<(Asked, Instant)> = None;
    // The pane that Answer Stack shows.
    let mut alone = None;
    let mut trace = Vec::new();
    for _ in 0..80 {
        let event = rng.event();
        trace.push(event.clone());
        let told = || format!("seed {seed}: {trace:?}");
        let was_open = flow.card().is_some();
        let before = flow.card().map(|c| c.reply.text.clone());
        let (world, now) = (real.world(), real.now);
        let mut sent = None;
        // Whether this event may open the card, take it to another question, and drop what was
        // typed.
        let (mut opens, mut moves, mut drops) = (false, false, false);
        match event {
            Event::Ask(pane, words) => {
                real.stamp += 1;
                // A host that is connected tells of it at once.
                real.read[pane] |= real.hosts[pane % HOSTS].0;
                real.panes[pane] = Some(asked(pane, ["a", "b", "c"][words], real.stamp));
            }
            Event::Take(pane) => real.panes[pane] = None,
            Event::Work(pane) => real.working[pane] ^= true,
            Event::Dialog(pane) => real.dialog[pane] ^= true,
            Event::Offline(host) => {
                real.hosts[host] = (false, false);
                (host..PANES)
                    .step_by(HOSTS)
                    .for_each(|p| real.read[p] = false);
            }
            Event::Online(host) => {
                real.hosts[host] = (true, true);
                (host..PANES)
                    .step_by(HOSTS)
                    .for_each(|p| real.read[p] = false);
            }
            Event::Read(pane) => real.read[pane] |= real.hosts[pane % HOSTS].0,
            Event::Heard(host) if real.hosts[host].0 => {
                real.hosts[host].1 = false;
                (host..PANES)
                    .step_by(HOSTS)
                    .for_each(|p| real.read[p] = true);
            }
            Event::Heard(_) => {}
            Event::Wait(time) => real.now += ms(time),
            Event::Open(pane) => {
                (opens, moves) = (true, true);
                alone = None;
                let at = |p: &Place| {
                    pane.is_none_or(|pane| {
                        p.host == HostId((pane % HOSTS) as u64) && p.window == format!("w{pane}")
                    })
                };
                flow.open(&world, at, now);
            }
            Event::Alone(pane) => {
                (opens, moves) = (true, true);
                flow.close();
                flow.open_alone(&world, &place(pane), now);
                alone = Some(place(pane));
            }
            Event::Step(forward) => {
                moves = true;
                alone = None;
                flow.step(&world, forward, now);
            }
            Event::Close => {
                moves = true;
                flow.close();
                assert!(flow.card().is_none(), "{}", told());
            }
            // The field takes no text while an answer is on its way.
            Event::Type(n) => {
                if was_open && flow.status() != Some(Status::Sending) {
                    typed(&mut flow, &format!("reply {n}"));
                    drops = true;
                }
            }
            Event::Choose(n) => sent = flow.choose(n, now),
            Event::Submit => sent = flow.submit(now),
            Event::Land(at, how) if at < real.flying.len() => {
                let send = real.flying.remove(at);
                let outcome = [
                    Sent::Yes,
                    Sent::No(Refused::Closed),
                    Sent::No(Refused::Disconnected),
                    Sent::Unknown,
                ][how]
                    .clone();
                drops = outcome == Sent::Yes;
                moves = drops;
                if !matches!(outcome, Sent::No(_)) {
                    real.arrived.push(send.asked.clone());
                }
                if outcome == Sent::Yes {
                    real.queued.push(send.asked.clone());
                    real.taken.push((send.asked.clone(), now));
                }
                // The card keeps the note of a failure only while it keeps the question.
                let closed = outcome == Sent::No(Refused::Closed);
                let noted = !closed && flow.card().is_some_and(|c| c.asked.is(&send.asked));
                let heard = flow.landed(send.id, outcome, &world, now).is_some();
                assert_eq!(heard, !noted && !drops, "a silent failure, {}", told());
            }
            Event::Land(..) => {}
        }
        if let Some(send) = sent {
            let (on_card, since) = shown.clone().unwrap();
            assert_eq!(send.asked, on_card, "not the one on the card, {}", told());
            assert!(now >= since + GUARD, "a key from before, {}", told());
            let before = real.flying.iter().map(|f| &f.asked).chain(&real.arrived);
            let twice = before.into_iter().any(|asked| asked.is(&send.asked));
            assert!(!twice, "sent twice, {}", told());
            let host = send.asked.place.host;
            assert!(!world.offline.contains(&host), "offline, {}", told());
            assert!(!send.text.is_empty(), "{}", told());
            real.flying.push(send);
        }
        // The app follows the hosts after everything that happens.
        let (world, now) = (real.world(), real.now);
        let asks = |asked: &Asked| world.open.iter().any(|a| a.is(asked));
        real.queued
            .retain(|a| asks(a) && world.working.contains(&a.place));
        // Also before the card follows, which it does only while one is open.
        let left = flow.left(&world, now);
        let mut order = world.panes.iter();
        let in_order = left.iter().all(|w| order.any(|p| *p == w.place));
        assert!(in_order, "{left:?}, {}", told());
        for pane in &world.panes {
            let asked = world.open.iter().find(|a| a.place.same_pane(pane));
            let is = |other: &Asked| asked.is_some_and(|a| a.is(other));
            let flies = real.flying.iter().any(|f| is(&f.asked));
            let queued = real.queued.iter().any(is);
            let taken = real.taken.iter().find(|(a, _)| is(a));
            let works = world.working.contains(pane);
            let lost = taken.is_none_or(|(_, at)| now >= *at + ANSWERED && !works);
            match left.iter().find(|w| w.place == *pane) {
                Some(waits) => {
                    assert!(!flies && !queued, "answered, {}", told());
                    assert_eq!(waits.asks, asked.is_some(), "{}", told());
                }
                None => assert!(flies || !lost, "a pane that waits is left out, {}", told()),
            }
        }
        flow.sync(&world, now);
        let card = flow.card();
        assert!(
            was_open || opens || card.is_none(),
            "opened by itself, {}",
            told()
        );
        if let Some(card) = card {
            let queued = real.queued.iter().any(|a| a.is(&card.asked));
            assert!(!queued, "asked again before it was taken, {}", told());
        }
        if let (Some(pane), Some(card)) = (&alone, card) {
            assert!(card.asked.place.same_pane(pane), "ran on, {}", told());
        }
        // Its host is gone, or came back and has not read this pane yet.
        let silent = |asked: &Asked| {
            let host = asked.place.host;
            world.offline.contains(&host)
                || world.reading.contains(&host) && !world.open.iter().any(|a| a.same_pane(asked))
        };
        // Nothing is known of its question then, so the card stays as it was.
        if let Some((asked, _)) = shown.as_ref().filter(|_| !moves)
            && silent(asked)
        {
            let stays = card.is_some_and(|c| c.asked == *asked);
            assert!(stays, "left with its host, {}", told());
            let status = flow.status();
            let says = matches!(
                status,
                Some(Status::Offline | Status::Sending | Status::Unsure)
            );
            assert!(says, "{status:?} while its host is gone, {}", told());
        }
        if let Some(card) = card
            && !silent(&card.asked)
            && !flow.in_flight(&card.asked)
            && card.reply.text.is_empty()
            && !asks(&card.asked)
        {
            let since = card.missing.unwrap();
            assert!(now < since + SETTLE, "a question that is gone, {}", told());
        }
        if let Some(text) = before.filter(|text| !text.is_empty() && !drops) {
            let kept = card.is_some_and(|c| c.reply.text == text)
                || flow.drafts.iter().any(|(_, draft)| *draft == text);
            assert!(kept, "a typed reply was lost, {}", told());
        }
        shown = card.map(|card| match shown.take() {
            Some((asked, since)) if asked == card.asked => (asked, since),
            _ => (card.asked.clone(), now),
        });
    }
}

#[test]
fn no_order_of_events_answers_the_wrong_question_or_twice_or_loses_a_reply() {
    for seed in 1..=5_000_u64 {
        run(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    }
}
