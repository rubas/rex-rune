use super::*;
use serde_json::{Value, json};

const PATH: &str = "/srv/new checkout/review.json";

fn sample() -> Value {
    json!({
        "title": "New checkout",
        "summary": "People pay on one page.",
        "changes": [
            {
                "title": "Pay with one tap",
                "link": "https://example.com/pull/72",
                "before": {"picture": "before.png", "text": "Three steps."},
                "after": {"picture": "/srv/after.png", "text": "One step."},
                "proof": ["12 tests pass."],
                "risk": ["Nobody has paid with it yet."],
            },
            {"title": "The total shows tax", "after": {"picture": "total.png"}},
        ],
        "question": "Merge both?",
        "choices": [{"label": "Merge both", "text": "We deploy tonight.", "pick": true}],
    })
}

fn read(file: &Value) -> Result<Review> {
    parse(file.to_string().as_bytes(), PATH)
}

fn refused(change: impl Fn(&mut Value)) -> String {
    let mut file = sample();
    change(&mut file);
    read(&file).unwrap_err().to_string()
}

#[test]
fn a_review_keeps_its_words_and_finds_its_pictures_beside_the_file() {
    let review = read(&sample()).unwrap();
    let [first, second] = &review.changes[..] else {
        panic!("two changes")
    };
    assert_eq!(
        first.before.as_ref().unwrap().picture,
        "/srv/new checkout/before.png"
    );
    assert_eq!(first.after.picture, "/srv/after.png");
    assert_eq!(second.after.picture, "/srv/new checkout/total.png");
    assert_eq!(
        (first.number().as_deref(), second.number()),
        (Some("#72"), None)
    );
    assert!(review.choices[0].pick);
}

#[test]
fn a_mistake_in_the_file_is_said_with_its_place() {
    let cut = &sample().to_string()[..200];
    let why = parse(cut.as_bytes(), PATH).unwrap_err().to_string();
    assert_eq!(why, "review.json has a mistake in line 1.");
    assert_eq!(
        refused(|f| f["changes"] = json!([])),
        "review.json has no changes."
    );
    assert_eq!(
        refused(|f| f["changes"] = json!(vec![f["changes"][1].clone(); 25])),
        "review.json has 25 changes, and a review shows 24."
    );
    assert_eq!(
        refused(|f| f["changes"][1]["title"] = json!(" \u{200b} ")),
        "Change 2 in review.json has no title."
    );
    assert_eq!(
        refused(|f| f["changes"][1]["title"] = json!("Pay  with one tap")),
        "Two changes in review.json have the title \"Pay with one tap\"."
    );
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
}

/// Puts something else somewhere in the file, as an agent's mistake does.
fn spoil(value: &mut Value, rng: &mut Rng) {
    let other = |rng: &mut Rng| match rng.below(8) {
        0 => Value::Null,
        1 => json!(-1),
        2 => json!([]),
        3 => json!({}),
        4 => json!("../../etc/passwd"),
        5 => json!("javascript:alert(1)"),
        6 => json!("a\u{202e}b\n\u{1b}[31m".repeat(1 + rng.below(200))),
        _ => json!("é漢 ".repeat(rng.below(400))),
    };
    match value {
        Value::Object(fields) if rng.below(4) > 0 => {
            let at = rng.below(fields.len().max(1));
            if let Some((name, field)) = fields.iter_mut().nth(at) {
                if rng.below(6) > 0 {
                    return spoil(field, rng);
                }
                let name = name.clone();
                fields.remove(&name);
            }
        }
        Value::Array(items) if !items.is_empty() && rng.below(4) > 0 => {
            let at = rng.below(items.len());
            match rng.below(5) {
                0 => items.extend(vec![items[at].clone(); rng.below(30)]),
                _ => spoil(&mut items[at], rng),
            }
        }
        _ => *value = other(rng),
    }
}

/// What the view counts on, whatever the program wrote.
fn holds(review: &Review, context: &str) {
    let line = |text: &str, limit: usize| {
        assert!(text.chars().count() <= limit, "{context}: {text}");
        assert!(!text.chars().any(char::is_control), "{context}: {text:?}");
        assert!(!text.contains('\u{202e}'), "{context}: {text:?}");
    };
    assert!(
        (1..=MAX_CHANGES).contains(&review.changes.len()),
        "{context}"
    );
    line(&review.title, MAX_TITLE);
    line(&review.summary, MAX_LINE);
    for (at, change) in review.changes.iter().enumerate() {
        line(&change.title, MAX_TITLE);
        assert!(!change.title.is_empty(), "{context}");
        let twin = |other: &Change| other.title == change.title;
        assert!(!review.changes[..at].iter().any(twin), "{context}");
        let link = change.link.as_deref();
        assert!(
            link.is_none_or(|l| l.starts_with("https://")),
            "{context}: {link:?}"
        );
        for facts in [&change.proof, &change.risk] {
            assert!(facts.len() <= MAX_FACTS, "{context}");
            facts.iter().for_each(|fact| line(fact, MAX_LINE));
        }
        for side in change.before.iter().chain([&change.after]) {
            line(&side.text, MAX_LINE);
            let picture = &side.picture;
            assert!(
                picture.is_empty() || picture.starts_with('/'),
                "{context}: {picture}"
            );
            assert!(
                !picture.chars().any(char::is_control),
                "{context}: {picture:?}"
            );
        }
    }
    for choice in &review.choices {
        line(&choice.label, MAX_TITLE);
        line(&choice.text, MAX_LINE);
    }
}

#[test]
fn whatever_the_file_holds_a_review_keeps_within_its_limits_or_says_what_is_wrong() {
    let (mut fine, mut wrong) = (0, 0);
    for seed in 1..=5_000_u64 {
        let mut rng = Rng(seed * 0x9e37_79b9);
        let mut file = sample();
        for _ in 0..=rng.below(4) {
            spoil(&mut file, &mut rng);
        }
        let mut bytes = file.to_string().into_bytes();
        if rng.below(5) == 0 {
            let at = rng.below(bytes.len());
            bytes[at] = rng.below(256) as u8;
        }
        if rng.below(10) == 0 {
            bytes.truncate(rng.below(bytes.len()));
        }
        let context = format!("seed {seed}: {}", String::from_utf8_lossy(&bytes));
        match parse(&bytes, PATH) {
            Ok(review) => {
                holds(&review, &context);
                fine += 1;
            }
            Err(why) => {
                let why = why.to_string();
                assert!(
                    why.contains("review.json") && why.ends_with('.'),
                    "{context}: {why}"
                );
                wrong += 1;
            }
        }
    }
    assert!(fine > 500 && wrong > 500, "{fine} fine, {wrong} wrong");
}
