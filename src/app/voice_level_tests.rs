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
    assert_eq!(level.wave.borrow().levels, [None, None, Some(0.)]);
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
        let now = heard + Duration::from_secs(seconds);
        level.push_at(f32::NEG_INFINITY, now);
        assert_eq!(level.hears(now), hears);
        assert!(hears.is_fine(), "no warning in place of the level");
    }
}

#[test]
fn a_recorder_that_stops_telling_is_an_alarm() {
    let mut level = Level::start();
    let last = level.since + Duration::from_secs(20);
    for (after, hears) in [(5900, Hears::Sound), (6000, Hears::Nothing)] {
        level.push_at(-20., last);
        assert_eq!(level.hears(last + Duration::from_millis(after)), hears);
    }
    // One that goes on ends it at once.
    let on = last + Duration::from_secs(9);
    level.push_at(-20., on);
    assert_eq!(level.hears(on), Hears::Sound);
}

#[test]
fn with_reduce_motion_the_level_changes_twice_a_second() {
    let mut level = Level::start();
    let now = level.since;
    let mut seen = Vec::new();
    for i in 0..3 * HOLD {
        level.push_at(if i == 3 { 0. } else { -60. }, now);
        seen.push(level.wave.borrow().held());
    }
    seen.dedup();
    assert_eq!(seen, [None, Some(1.), Some(0.)]);
}

#[test]
fn a_length_reads_as_a_clock() {
    let clock = |seconds| clock(Duration::from_secs(seconds));
    assert_eq!([clock(0), clock(7), clock(75)], ["0:00", "0:07", "1:15"]);
}

#[test]
fn the_wave_glides_while_its_levels_come_in_bursts() {
    let mut level = Level::start();
    let start = level.since;
    let at = |ms: f32| start + Duration::from_secs_f32(ms / 1000.);
    let (mut sent, mut last) = (0, 0.);
    for frame in 0..600 {
        let ms = frame as f32 * 1000. / 60.;
        // FFmpeg hands over what came in the last 43 ms.
        let come = ((ms / 43.).floor() * 43. * voice::RATE as f32 / 1000.) as usize;
        while sent < come {
            level.push_at(-30., at(ms));
            sent += 1;
        }
        let head = level.wave.borrow().head(at(ms));
        let step = head - last;
        last = head;
        assert!(step >= 0., "it never goes back");
        if frame > 60 {
            assert!((0.5..1.5).contains(&step), "frame {frame} moves by {step}");
        }
    }
    assert!(sent as f32 - last < 6., "it shows a sound within 0.1 s");
}

#[test]
fn a_quiet_voice_fills_the_wave() {
    let mut level = Level::start();
    let now = level.since;
    for peak in [-60., -32., -20., -32.] {
        level.push_at(peak, now);
    }
    let wave = level.wave.borrow();
    let [room, soft, loud, after] = [0, 1, 2, 3].map(|i| wave.levels[i].unwrap());
    assert_eq!([room, soft, loud], [0., 1., 1.]);
    assert!(after < 0.7, "{after}");
}

#[test]
fn a_click_or_a_quiet_room_is_not_speech() {
    let mut level = Level::start();
    let now = level.since;
    (0..SPOKEN * 5).for_each(|_| level.push_at(-50., now));
    (0..SPOKEN - 1).for_each(|_| level.push_at(-20., now));
    assert!(!level.spoke());
    level.push_at(-20., now);
    assert!(level.spoke());
}
