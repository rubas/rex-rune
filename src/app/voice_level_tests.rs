use super::*;

#[test]
fn silence_shows_after_two_seconds_and_a_sound_ends_it_at_once() {
    let mut level = Level::start();
    let at = |ms| level.since + Duration::from_millis(ms);
    let [start, two, opens, late, sound, again] = [0, 2000, 3500, 5000, 5100, 7100].map(at);
    level.push_at(f32::NEG_INFINITY, start);
    assert_eq!(level.hears(start), Hears::Sound);
    // Nothing at all arrives, or only digital silence.
    level.push_at(-90.3, two);
    assert_eq!(level.hears(two), Hears::NothingYet);
    assert_eq!(level.hears(opens), Hears::Nothing);
    assert_eq!(level.hears(late), Hears::Nothing);
    level.push_at(-60., sound);
    assert_eq!(level.hears(sound), Hears::Sound);
    // In the middle of a note there is no microphone to wait for.
    assert_eq!(level.hears(again), Hears::Nothing);
    assert_eq!(level.bars, [None, None, Some(0.)]);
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
