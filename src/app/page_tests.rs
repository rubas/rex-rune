use super::*;

fn page(n: u64) -> Of {
    Of {
        host: HostId(1),
        block: format!("block:{n}"),
        path: "/srv/page.html".into(),
    }
}

#[test]
fn a_page_waits_ready_only_while_its_question_is_new() {
    let asked = "2026-12-22T10:00:00Z";
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1797933600);
    let after = |seconds| stays_ready(asked, at + Duration::from_secs(seconds));
    assert_eq!(after(0), Some(READY));
    assert_eq!(after(14 * 60), Some(Duration::from_secs(60)));
    assert_eq!(after(15 * 60), None);
    assert_eq!(after(3 * 24 * 3600), None);
    assert_eq!(stays_ready("soon", at), None);
}

#[test]
fn the_last_pages_he_was_on_stay_and_so_does_the_next_one() {
    let left = |kept: &[u64], next: Option<u64>, asked: &[u64]| {
        let mut kept: Vec<Of> = kept.iter().copied().map(page).collect();
        let asks = |of: &Of| asked.iter().any(|n| page(*n) == *of);
        let_go(&mut kept, |of| of, next.map(page).as_ref(), asks);
        kept
    };
    let pages = |all: &[u64]| -> Vec<Of> { all.iter().copied().map(page).collect() };
    // The question of the second is answered.
    assert_eq!(left(&[1, 2, 3], Some(3), &[1, 3]), pages(&[1, 3]));
    // The first is the oldest, and he gets back to it next.
    let six = [1, 2, 3, 4, 5, 6];
    assert_eq!(left(&six, Some(1), &six), pages(&[1, 4, 5, 6]));
    assert_eq!(left(&six, None, &six), pages(&[3, 4, 5, 6]));
    // Answer Stack is closed.
    assert_eq!(left(&[1, 2, 3], Some(2), &[]), pages(&[2]));
    assert_eq!(left(&[1, 2, 3], None, &[]), pages(&[]));
}
