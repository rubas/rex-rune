use super::*;

#[test]
fn silence_from_the_start_shows_after_two_seconds_and_a_sound_ends_it_at_once() {
    let mut level = Level::start();
    let at = |ms| level.since + Duration::from_millis(ms);
    let [start, two, almost, opens, sound] = [0, 2000, 5900, 6000, 6100].map(at);
    level.push_at(f32::NEG_INFINITY, start);
    assert_eq!(level.hears(start), Hears::Sound);
    // Nothing at all arrives, or only digital silence.
    level.push_at(-90.3, two);
    assert_eq!(level.hears(two), Hears::NothingYet);
    assert_eq!(level.hears(almost), Hears::NothingYet);
    assert_eq!(level.hears(opens), Hears::Nothing);
    level.push_at(-60., sound);
    assert_eq!(level.hears(sound), Hears::Sound);
    assert_eq!(level.bars, [None, None, Some(0.)]);
}

#[test]
fn a_pause_is_never_an_alarm() {
    let mut level = Level::start();
    let start = level.since;
    // A microphone with a noise gate: a second of sound, then four of digital silence.
    for i in 0..15 * 60 {
        let now = start + Duration::from_secs(i) / 15;
        let speaks = i / 15 % 5 == 0;
        level.push_at(if speaks { -20. } else { f32::NEG_INFINITY }, now);
        assert_eq!(level.hears(now), Hears::Sound);
    }
    let heard = level.heard.unwrap();
    for (seconds, hears) in [
        (14, Hears::Sound),
        (15, Hears::NothingNow),
        (600, Hears::NothingNow),
    ] {
        assert_eq!(level.hears(heard + Duration::from_secs(seconds)), hears);
    }
}

#[test]
fn with_reduce_motion_the_level_changes_twice_a_second() {
    let mut level = Level::start();
    let now = level.since;
    let mut seen = Vec::new();
    for i in 0..3 * HOLD {
        level.push_at(if i == 3 { 0. } else { -60. }, now);
        seen.push(level.held());
    }
    seen.dedup();
    assert_eq!(seen, [None, Some(1.), Some(0.)]);
}

#[test]
fn a_length_reads_as_a_clock() {
    let clock = |seconds| clock(Duration::from_secs(seconds));
    assert_eq!([clock(0), clock(7), clock(75)], ["0:00", "0:07", "1:15"]);
}
