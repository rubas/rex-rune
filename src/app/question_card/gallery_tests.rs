use super::*;

const SCREEN: [f32; 2] = [1440., 900.];
const PHONE: [f32; 2] = [390., 844.];
/// About what a window of 1920 x 1200 leaves for them.
const ROOM: [f32; 2] = [1392., 800.];

/// How many stand on each line.
fn lines(places: &[[f32; 4]]) -> Vec<usize> {
    let mut lines: Vec<(f32, usize)> = Vec::new();
    for [_, y, ..] in places {
        match lines.last_mut().filter(|line| line.0 == *y) {
            Some(line) => line.1 += 1,
            None => lines.push((*y, 1)),
        }
    }
    lines.into_iter().map(|line| line.1).collect()
}

#[test]
fn pictures_stand_where_they_are_largest() {
    let on = |sizes: &[[f32; 2]]| lines(&beside_each_other(ROOM, sizes));
    assert_eq!(on(&[SCREEN; 2]), [2]);
    assert_eq!(on(&[PHONE; 2]), [2]);
    assert_eq!(
        on(&[[1200., 280.]; 2]),
        [1, 1],
        "wide ones above each other"
    );
    assert_eq!(on(&[SCREEN; 3]), [2, 1]);
    assert_eq!(on(&[SCREEN; 4]), [2, 2]);
    assert_eq!(on(&[PHONE; 4]), [4]);
    assert_eq!(on(&[[60., 60.]; 4]), [4], "none is drawn larger than it is");
    let icon = beside_each_other(ROOM, &[SCREEN, [320., 200.]]);
    assert_eq!(lines(&icon), [2]);
    assert!(
        (icon[0][2] - 1048.).abs() < 1.,
        "a small one leaves its room: {icon:?}"
    );
    let two = beside_each_other(ROOM, &[SCREEN; 2]);
    assert!(two[0][2] > 680., "three times the card's 226: {two:?}");
}

/// Whatever their sizes, each picture is whole, inside the room and clear of the others, of their
/// numbers and of what the keys do.
#[test]
fn no_picture_is_cut_or_covers_another() {
    let mut seed = 7_u32;
    let mut next = |from: f32, to: f32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        from + (seed >> 8) as f32 / (1 << 24) as f32 * (to - from)
    };
    let apart = |a: [f32; 4], b: [f32; 4]| {
        let beside = |i: usize| a[i] + a[i + 2] <= b[i] + 0.01 || b[i] + b[i + 2] <= a[i] + 0.01;
        beside(0) || beside(1)
    };
    for case in 0..20_000 {
        let room = [next(560., 1400.), next(330., 1100.)];
        let count = 1 + case % 4;
        let sizes: Vec<_> = (0..count)
            .map(|_| {
                let ratio = next(-1.6, 1.6).exp();
                let high = next(24., 3000.);
                [high * ratio, high]
            })
            .collect();
        let places = beside_each_other(room, &sizes);
        assert_eq!(places.len(), count);
        let mut taken = vec![[room[0] - KEYS, 0., KEYS, look::NUMBER]];
        for ([x, y, w, h], size) in places.iter().zip(&sizes) {
            assert!(
                *x >= -0.01 && *y >= LINE - 0.01,
                "{case}: {places:?} in {room:?}"
            );
            assert!(
                x + w <= room[0] + 0.01 && y + h <= room[1] + 0.01,
                "{case}: {places:?}"
            );
            assert!(
                (w / h - size[0] / size[1]).abs() < 0.01 * w / h,
                "{case}: whole"
            );
            assert!(*w <= size[0] + 0.01, "{case}: no larger than it is");
            taken.push([*x, *y, *w, *h]);
            taken.push([*x, y - LINE, look::NUMBER, look::NUMBER]);
        }
        for (i, a) in taken.iter().enumerate() {
            for b in &taken[..i] {
                assert!(apart(*a, *b), "{case}: {a:?} and {b:?} in {room:?}");
            }
        }
    }
}

#[test]
fn one_by_itself_is_larger_or_whole() {
    let small = [1004., 414.];
    // It would only gain a little, and lose its end.
    assert!(!scrolls(ROOM, by_itself(ROOM, PHONE)));
    assert!(!scrolls(ROOM, by_itself(ROOM, SCREEN)));
    assert_eq!(by_itself(small, PHONE)[2], 390.);
    assert_eq!(by_itself(small, SCREEN)[2], 1004.);
    assert_eq!(by_itself(ROOM, [1440., 4200.])[2], 1392.);
    assert!(scrolls(ROOM, by_itself(ROOM, [1440., 4200.])));
    assert_eq!(by_itself(ROOM, [300., 200.])[2..], [300., 200.]);
}
