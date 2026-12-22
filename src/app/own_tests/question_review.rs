//! The review of a question in the window: its keys, its comments, and what stays when its file
//! or a picture is missing. The order of events is `question_card/review/comments_tests.rs`.
use super::*;
use rex_rune::connection::questions::Refused;
use std::{collections::HashMap, time::Instant};

const FILE: &str = "/srv/review/review.json";

fn review() -> Vec<u8> {
    let file = serde_json::json!({
        "title": "Two changes",
        "changes": [
            {
                "title": "Pay with one tap",
                "link": "https://example.com/pull/72",
                "before": {"picture": "before.png", "text": "Three steps."},
                "after": {"picture": "after.png", "text": "One step."},
                "proof": ["12 tests pass."],
                "risk": ["Nobody has paid with it yet."],
            },
            {"title": "The total shows tax", "after": {"picture": "total.png", "text": "With tax."}},
        ],
        "question": "Which way?",
        "choices": [{"label": "Left", "text": "Goes left.", "pick": true}, {"label": "Right"}],
    });
    file.to_string().into_bytes()
}

fn picture(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 40]));
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// The pane "build" asks with a review behind its question, and its host has these files.
struct Asker {
    rt: Runtime<Workspace>,
    hosts: Vec<flume::Receiver<HostCommand>>,
    files: HashMap<String, Vec<u8>>,
    answers: Vec<Answer>,
}

impl Asker {
    fn new(size: (f32, f32), saved: Vec<rex_rune::settings::ReviewComment>) -> Self {
        let app = rune::App::new(AppSpec {
            fonts: rune_theme_opencode::FONTS,
            families: crate::app::fonts::TEST_FAMILIES,
            on_key: Some(crate::app::input::on_window_key),
            poll: Some(crate::app::poll),
            ..AppSpec::new("Rex", size, placeholder, view)
        });
        let (mut ws, hosts) = asker();
        names_review(&mut ws);
        ws.settings.review_comments = saved;
        ws.handle = app.handle();
        let mut rt = app
            .init(move || ws)
            .headless_runtime(size, Env::new(true, 1.));
        wake(&mut rt, |_| {});
        let files = [
            (FILE, review()),
            ("/srv/review/before.png", picture(300, 200)),
            ("/srv/review/after.png", picture(300, 200)),
            ("/srv/review/total.png", picture(300, 200)),
        ];
        Self {
            rt,
            hosts,
            files: files.map(|(path, bytes)| (path.into(), bytes)).into(),
            answers: Vec::new(),
        }
    }

    /// Runs the window, with the host sending its files, until this holds.
    fn until(&mut self, what: &str, holds: impl Fn(&Runtime<Workspace>) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !holds(&self.rt) {
            assert!(Instant::now() < end, "never came: {what}");
            self.serve();
            std::thread::sleep(Duration::from_millis(1));
        }
        settle(&mut self.rt);
        self.serve();
    }

    fn serve(&mut self) {
        for command in self.hosts[1].try_iter() {
            let HostCommand::Question(request) = command else {
                continue;
            };
            match *request {
                Request::Answer(answer) => self.answers.push(answer),
                Request::Picture(file) => {
                    let bytes = self.files.get(&file.path).cloned();
                    let _ = file.reply.send(bytes.ok_or(anyhow::anyhow!("not found")));
                }
            }
        }
        self.rt.frame(1. / 60.);
    }

    /// Opens the card and then its review, past the moment in which it takes no answer.
    fn open(&mut self) {
        open(&mut self.rt);
        assert!(has(&self.rt, CARD));
        self.ctrl_r();
        self.until("the review", |rt| has(rt, "review"));
        self.until("its picture", |rt| has(rt, "review-picture"));
        assert!(!has(&self.rt, CARD), "the review takes the card's place");
    }

    fn ctrl_r(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Command('r'),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        self.serve();
    }

    fn key(&mut self, key: &str) {
        let key = match key {
            "enter" => Key::Enter,
            "escape" => Key::Escape,
            "right" => Key::Right,
            "left" => Key::Left,
            text => Key::Text(text.into()),
        };
        press(&mut self.rt, key);
        self.serve();
    }

    /// Writes a comment on the change that shows, and leaves the field.
    fn comment(&mut self, text: &str) {
        self.key("c");
        write(&mut self.rt, text);
        self.key("escape");
    }

    fn says(&self, key: &str) -> Option<String> {
        let shown = self.rt.elements().into_iter();
        let mut shown = shown.filter(|e| !e.exiting && e.key.as_deref() == Some(key));
        shown.next()?.text
    }

    fn saved(&self) -> Vec<&str> {
        let comments = self.rt.state.settings.review_comments.iter();
        comments.map(|c| c.text.as_str()).collect()
    }

    /// The answers since the last look.
    fn sent(&mut self) -> Vec<Answer> {
        self.serve();
        std::mem::take(&mut self.answers)
    }
}

fn names_review(ws: &mut Workspace) {
    let record = StatusRecord {
        msg: Some(FILE.into()),
        ..record(ProgramState::Idle)
    };
    let records = ws.hosts[1].model.activity.get_mut("build").unwrap();
    records.insert("mark/review".into(), record);
}

const BOTH: &str = "2. Right\n\nMy comments on the review:\n\
    - #72 Pay with one tap: 1 smaller c\n\
    - The total shows tax: Fine";

#[test]
fn one_answer_takes_every_comment_along_once() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    asker.comment("1 smaller c");
    assert_eq!(asker.sent().len(), 0, "a digit in a comment picks nothing");
    asker.key("right");
    asker.comment("Fine");
    assert!(has(&asker.rt, "review"), "Escape only left the comment");
    asker.key("2");
    asker.key("1");
    let sent = asker.sent();
    assert_eq!(sent.len(), 1, "an answer goes out once");
    assert_eq!((&*sent[0].block, &*sent[0].text), ("build", BOTH));
    // Nothing was typed there, so all of it goes out with the next answer.
    sent[0].reply.send(Sent::No(Refused::Disconnected)).unwrap();
    settle(&mut asker.rt);
    assert_eq!(asker.saved(), ["1 smaller c", "Fine"]);
    asker.key("2");
    let sent = asker.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, BOTH);
    sent[0].reply.send(Sent::Yes).unwrap();
    settle(&mut asker.rt);
    assert!(asker.saved().is_empty());
    assert!(!has(&asker.rt, "review"), "it was the last question");
}

#[test]
fn an_answer_that_may_have_arrived_is_not_sent_again_and_keeps_its_comments() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    asker.comment("Fine");
    asker.key("1");
    asker.sent()[0].reply.send(Sent::Unknown).unwrap();
    settle(&mut asker.rt);
    asker.key("1");
    assert_eq!(asker.sent().len(), 0);
    assert_eq!(asker.saved(), ["Fine"]);
}

#[test]
fn what_he_writes_while_the_answer_is_on_its_way_stays() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    asker.comment("Fine");
    asker.key("1");
    let sent = asker.sent();
    asker.comment(" but late");
    sent[0].reply.send(Sent::Yes).unwrap();
    settle(&mut asker.rt);
    assert_eq!(asker.saved(), ["Fine but late"]);
}

/// The program asks anew before the first answer is known to have arrived.
#[test]
fn a_comment_on_its_way_does_not_go_out_with_the_next_answer_too() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    asker.comment("Fine");
    asker.key("1");
    let first = asker.sent();
    wake(&mut asker.rt, |s| {
        asks(s, 1, "build", "Which way now?", &["Left", "Right"]);
        names_review(s);
    });
    asker.key("escape");
    asker.key("escape");
    asker.open();
    asker.key("right");
    asker.comment("This too");
    past_the_first_moment();
    asker.key("2");
    let second = asker.sent();
    let too = "2. Right\n\nMy comments on the review:\n- The total shows tax: This too";
    assert_eq!(second[0].text, too);
    first[0].reply.send(Sent::Yes).unwrap();
    settle(&mut asker.rt);
    assert_eq!(asker.saved(), ["This too"]);
}

#[test]
fn space_flips_the_picture_enter_enlarges_it_and_all_three_type_in_a_comment() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    let caption = |asker: &Asker| asker.says("review-caption").unwrap();
    assert_eq!(caption(&asker), "One step.", "it starts with what is new");
    asker.key(" ");
    assert_eq!(caption(&asker), "Three steps.");
    asker.key("right");
    assert_eq!(caption(&asker), "With tax.");
    asker.key(" ");
    assert_eq!(caption(&asker), "With tax.", "it has no before");
    asker.key("right");
    assert_eq!(caption(&asker), "With tax.", "the last change");
    asker.key("left");
    assert_eq!(caption(&asker), "One step.");
    asker.key("enter");
    assert!(has(&asker.rt, "review-full"));
    asker.key(" ");
    assert_eq!(caption(&asker), "Three steps.");
    asker.key("1");
    assert_eq!(asker.sent().len(), 0, "the choices are out of sight");
    asker.key("escape");
    assert!(has(&asker.rt, "review") && !has(&asker.rt, "review-full"));
    asker.key("c");
    write(&mut asker.rt, "a 1 c");
    asker.key("left");
    write(&mut asker.rt, "2");
    assert_eq!(caption(&asker), "Three steps.");
    asker.key("enter");
    assert_eq!(asker.saved(), ["a 1 2c"]);
    assert!(
        !has(&asker.rt, "review-full"),
        "Enter only left the comment"
    );
    asker.key("escape");
    assert!(has(&asker.rt, CARD) && !has(&asker.rt, "review"));
    let note = asker.says("question-status").unwrap();
    assert_eq!(note, "We'll send your comments with your answer.");
    assert_eq!(asker.sent().len(), 0);
}

/// The press puts the keyboard into the field, and the digit may come before the next frame.
#[test]
fn a_digit_after_a_press_into_the_comment_is_typed_and_picks_nothing() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    click(&mut asker.rt, "review-comment-well");
    write(&mut asker.rt, "1");
    asker.key("2");
    write(&mut asker.rt, "3");
    assert_eq!(asker.sent().len(), 0);
    asker.key("escape");
    assert!(has(&asker.rt, "review"), "Escape only left the comment");
    assert_eq!(asker.saved(), ["123"]);
}

/// The reply field leaves the window with the card, and what had the keyboard next was a
/// button of the sidebar.
#[test]
fn no_key_reaches_what_is_behind_the_review() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    let focused = asker.rt.elements().into_iter().find(|e| e.focused);
    assert_eq!(focused.and_then(|e| e.key), None);
    for key in ["enter", "enter", "x", "9"] {
        asker.key(key);
    }
    assert!(asker.rt.state.panel.is_none());
    assert_eq!(asker.sent().len(), 0);
    assert!(has(&asker.rt, "review"));
}

#[test]
fn a_missing_or_broken_file_leaves_a_card_that_says_so_and_answers() {
    for broken in [None, Some(review()[..100].to_vec())] {
        let mut asker = Asker::new((1280., 800.), Vec::new());
        match &broken {
            Some(bytes) => asker.files.insert(FILE.into(), bytes.clone()),
            None => asker.files.remove(FILE),
        };
        open(&mut asker.rt);
        asker.until("why", |rt| has(rt, "question-status"));
        let why = asker.says("question-status").unwrap();
        let said = match broken {
            Some(_) => "review.json has a mistake in line 1. You can still answer.",
            None => "We couldn't read review.json on test-1. You can still answer.",
        };
        assert_eq!(why, said);
        asker.ctrl_r();
        asker.until("why once more", |rt| has(rt, "question-status"));
        assert!(has(&asker.rt, CARD) && !has(&asker.rt, "review"));
        asker.files.insert(FILE.into(), review());
        asker.ctrl_r();
        asker.until("the repaired review", |rt| has(rt, "review"));
        asker.key("escape");
        asker.key("1");
        assert_eq!(asker.sent()[0].text, "1. Left");
    }
}

#[test]
fn a_missing_picture_is_named_in_its_place_and_the_review_still_answers() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.files.remove("/srv/review/after.png");
    open(&mut asker.rt);
    asker.ctrl_r();
    asker.until("the note", |rt| has(rt, "review-no-picture"));
    let note = asker.says("review-no-picture").unwrap();
    assert_eq!(note, "We couldn't load the picture after.png.");
    asker.key("enter");
    assert!(
        !has(&asker.rt, "review-full"),
        "there is nothing to enlarge"
    );
    asker.key(" ");
    assert!(has(&asker.rt, "review-picture"), "the other one is there");
    asker.key("2");
    assert_eq!(asker.sent()[0].text, "2. Right");
}

#[test]
fn comments_survive_a_restart_and_go_with_their_question() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    asker.key("c");
    let typed = Instant::now();
    write(&mut asker.rt, "Fine");
    let later = |s| Instant::now() + Duration::from_secs(s);
    let path = asker.rt.state.settings_path.clone();
    let saved = || {
        Settings::load(&path)
            .map(|s| s.review_comments)
            .unwrap_or_default()
    };
    let at_once = !saved().is_empty();
    assert!(
        !at_once || typed.elapsed() > Duration::from_secs(1),
        "not with each letter"
    );
    asker.rt.update(|s, tx| s.keep_comments(later(1), tx));
    assert_eq!(saved().len(), 1, "although he still writes");

    write(&mut asker.rt, " too");
    asker.rt.update(|s, _| s.save_comment());
    assert_eq!(saved()[0].text, "Fine too", "he quits at once");

    let mut asker = Asker::new((1280., 800.), saved());
    asker.open();
    let mark = StatusRecord {
        msg: Some(FILE.into()),
        ..record(ProgramState::Idle)
    };
    let pass = |asker: &mut Asker| {
        for s in [0, 11] {
            asker.rt.update(|ws, tx| ws.keep_comments(later(s), tx));
        }
    };
    // Its host is away, still reads its panes, couldn't read one, or a dialog hides the question.
    wake(&mut asker.rt, |s| s.hosts[1].model.connected = false);
    pass(&mut asker);
    wake(&mut asker.rt, |s| {
        s.hosts[1].model.connected = true;
        s.hosts[1].model.activity_reading = true;
        s.hosts[1].model.activity.clear();
    });
    pass(&mut asker);
    wake(&mut asker.rt, |s| {
        s.hosts[1].model.activity_reading = false;
        s.hosts[1].model.activity_incomplete = true;
    });
    pass(&mut asker);
    assert_eq!(asker.saved(), ["Fine too"]);
    // The other pane still couldn't be read, which says nothing about this one.
    wake(&mut asker.rt, |s| {
        s.hosts[1].model.status_read.insert("build".into());
        let records = [("mark/review".into(), mark)].into();
        s.hosts[1].model.activity.insert("build".into(), records);
    });
    pass(&mut asker);
    assert_eq!(asker.saved(), ["Fine too"]);
    wake(&mut asker.rt, |s| s.hosts[1].model.activity.clear());
    assert_eq!(asker.saved(), ["Fine too"], "it may ask again in a moment");
    pass(&mut asker);
    assert!(asker.saved().is_empty());
}

#[test]
fn every_window_shows_the_choices_beside_or_below_the_change() {
    for size in [
        (640., 480.),
        (700., 1000.),
        (960., 1080.),
        (1280., 720.),
        (1920., 1200.),
    ] {
        let mut asker = Asker::new(size, Vec::new());
        asker.open();
        let [x, y, w, h] = rect(&asker.rt, "review");
        for n in 1..=2 {
            let choice = rect(&asker.rt, &format!("review-choice:{n}"));
            assert!(choice[0] >= x && choice[0] + choice[2] <= x + w, "{size:?}");
            assert!(choice[1] >= y && choice[1] + choice[3] <= y + h, "{size:?}");
        }
        let (change, decision) = (
            rect(&asker.rt, "review-column:0"),
            rect(&asker.rt, "review-decision"),
        );
        let beside = change[0] + change[2] <= decision[0];
        assert!(beside || change[1] + change[3] <= decision[1], "{size:?}");
        let (facts, comment) = (
            rect(&asker.rt, "review-facts"),
            rect(&asker.rt, "review-comment-well"),
        );
        let beside = facts[0] + facts[2] <= comment[0];
        assert!(beside || facts[1] + facts[3] <= comment[1], "{size:?}");
    }
}

#[test]
fn in_a_low_window_the_comment_comes_into_view_for_writing() {
    let mut asker = Asker::new((640., 480.), Vec::new());
    asker.open();
    let below = |asker: &Asker| {
        let [comment, choices] = ["review-comment-well", "review-decision"];
        let [comment, choices] = [comment, choices].map(|key| rect(&asker.rt, key));
        comment[1] + comment[3] - choices[1]
    };
    assert!(below(&asker) > 0., "the test needs a column that scrolls");
    asker.key("c");
    settle(&mut asker.rt);
    assert!(below(&asker) <= 0., "{}", below(&asker));
}

#[test]
fn long_choices_scroll_and_leave_the_change_in_view() {
    for size in [(640., 480.), (1280., 720.)] {
        let mut asker = Asker::new(size, Vec::new());
        let mut long: serde_json::Value = serde_json::from_slice(&review()).unwrap();
        long["choices"] = [1, 2, 3, 4]
            .map(|n| serde_json::json!({"label": format!("Way {n}"), "text": "so far ".repeat(57)}))
            .to_vec()
            .into();
        asker
            .files
            .insert(FILE.into(), long.to_string().into_bytes());
        wake(&mut asker.rt, |s| {
            asks(
                s,
                1,
                "build",
                "Which way?",
                &["Way 1", "Way 2", "Way 3", "Way 4"],
            );
            names_review(s);
        });
        asker.open();
        let [_, top, _, height] = rect(&asker.rt, "review");
        let [_, y, _, h] = rect(&asker.rt, "review-decision");
        assert!(y >= top && y + h <= top + height, "{size:?} {y} {h}");
        let [_, y, _, h] = rect(&asker.rt, "review-column:0");
        assert!(h >= 100. && y + h <= top + height, "{size:?} {y} {h}");
        asker.key("4");
        let sent = asker.sent();
        assert_eq!(sent[0].text, "4. Way 4");
        sent[0].reply.send(Sent::Unknown).unwrap();
        asker.until("the warning", |rt| has(rt, "review-status"));
        let [_, y, _, h] = rect(&asker.rt, "review-status");
        assert!(y + h <= top + height, "it shows without a scroll: {size:?}");
        let choices = rect(&asker.rt, "review-choices");
        assert!(choices[1] + choices[3] <= y, "{size:?}");
    }
}

/// The file may be another one by then, and he answers what he read.
#[test]
fn a_review_asked_again_takes_no_answer_until_its_new_file_shows() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    asker.open();
    let mut newer: serde_json::Value = serde_json::from_slice(&review()).unwrap();
    newer["changes"] = serde_json::json!([newer["changes"][1]]);
    asker
        .files
        .insert(FILE.into(), newer.to_string().into_bytes());
    wake(&mut asker.rt, |s| {
        asks(s, 1, "build", "Which way now?", &["Left", "Right"]);
        names_review(s);
    });
    past_the_first_moment();
    assert!(has(&asker.rt, "review"), "it stays, also under a comment");
    press(&mut asker.rt, Key::Text("1".into()));
    assert!(asker.sent().is_empty(), "he hasn't seen the new one");
    asker.until("the new file", |rt| {
        has(rt, "review") && !has(rt, "review-flip")
    });
    press(&mut asker.rt, Key::Text("1".into()));
    assert!(asker.sent().is_empty(), "a key meant for the old one");
    past_the_first_moment();
    asker.key("1");
    assert_eq!(asker.sent()[0].text, "1. Left");
}

/// He steps through faster than a slow host sends.
#[test]
fn a_picture_on_its_way_is_not_read_again() {
    let mut asker = Asker::new((1280., 800.), Vec::new());
    let change = |n: usize| {
        let after = serde_json::json!({"picture": format!("{n}.png")});
        serde_json::json!({"title": format!("Change {n}"), "after": after})
    };
    let mut many: serde_json::Value = serde_json::from_slice(&review()).unwrap();
    many["changes"] = (0..8).map(change).collect::<Vec<_>>().into();
    asker
        .files
        .insert(FILE.into(), many.to_string().into_bytes());
    for n in 0..8 {
        let path = format!("/srv/review/{n}.png");
        asker.files.insert(path, picture(30, 20));
    }
    asker.open();
    for key in [Key::Right, Key::Left, Key::Right] {
        for _ in 0..7 {
            press(&mut asker.rt, key.clone());
        }
    }
    let reads = |asker: &Asker| -> Vec<_> {
        let commands = asker.hosts[1].try_iter();
        let read = commands.filter_map(|command| match command {
            HostCommand::Question(request) => match *request {
                Request::Picture(file) => Some(file),
                Request::Answer(_) => None,
            },
            _ => None,
        });
        read.collect()
    };
    let asked = reads(&asker);
    let mut paths: Vec<_> = asked.iter().map(|file| file.path.clone()).collect();
    paths.sort();
    let all = paths.len();
    paths.dedup();
    assert_eq!(paths.len(), all, "each only once");
    for file in asked {
        let _ = file.reply.send(Ok(picture(30, 20)));
    }
    asker.until("the last picture", |rt| has(rt, "review-picture"));
    for _ in 0..4 {
        press(&mut asker.rt, Key::Left);
    }
    assert!(!reads(&asker).is_empty(), "it doesn't keep them all");
}
