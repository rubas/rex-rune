use super::*;

impl Workspace {
    /// When the keys of the pane in front start to count.
    pub(in crate::app) fn answer_stack_ready(&mut self) -> &mut Instant {
        &mut self.round_mut().unwrap().ready
    }
}

fn waits(pane: &str, asks: bool) -> Waits {
    Waits {
        place: Place {
            host: HostId(0),
            session: "s".into(),
            window: format!("tab-{pane}"),
            block: pane.into(),
        },
        asks,
    }
}

fn left(panes: &str) -> Vec<Waits> {
    panes.chars().map(|c| waits(&c.to_string(), true)).collect()
}

/// Goes on with these panes still waiting, and says which one shows and as what number.
fn go(round: &mut Round, still: &str, forward: bool) -> Option<(String, usize, usize)> {
    round.meet(&left(still));
    round.at = round.next(&left(still), forward)?;
    let (at, all) = round.position();
    Some((round.front().block.clone(), at, all))
}

#[test]
fn a_skipped_pane_comes_back_after_the_last_and_every_pane_keeps_its_number() {
    let mut round = Round::new(&left("abc"), Instant::now()).unwrap();
    assert_eq!(round.position(), (1, 3));
    // He skips a, answers b, and d starts to wait meanwhile.
    assert_eq!(go(&mut round, "abc", true), Some(("b".into(), 2, 3)));
    assert_eq!(go(&mut round, "acd", true), Some(("c".into(), 3, 4)));
    assert_eq!(go(&mut round, "ad", true), Some(("d".into(), 4, 4)));
    assert_eq!(go(&mut round, "a", true), Some(("a".into(), 1, 4)));
    assert_eq!(go(&mut round, "", true), None);
}

#[test]
fn back_goes_to_the_one_before_that_still_waits() {
    let mut round = Round::new(&left("abc"), Instant::now()).unwrap();
    assert_eq!(go(&mut round, "abc", true), Some(("b".into(), 2, 3)));
    assert_eq!(go(&mut round, "ac", true), Some(("c".into(), 3, 3)));
    assert_eq!(go(&mut round, "ac", false), Some(("a".into(), 1, 3)));
}

#[test]
fn a_burst_of_keys_never_runs_on_into_the_next_pane() {
    let start = Instant::now();
    let mut round = Round::new(&left("ab"), start).unwrap();
    round.ready = start + GUARD;
    let ms = Duration::from_millis;
    // Each key comes before he paused, however long the burst is.
    for at in [10, 250, 500, 750, 1000] {
        assert!(!round.takes_keys(start + ms(at)), "{at} ms");
    }
    assert!(!round.takes_keys(start + ms(1299)));
    assert!(round.takes_keys(start + ms(1600)));
    assert!(
        round.takes_keys(start + ms(1610)),
        "and then it types normally"
    );
}
