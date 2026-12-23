use super::*;

/// Where the middle of a capital stands from the middle of its line, in pixels: Rune rounds the
/// font's ascent and descent and floors the space above them.
fn off_centre(style: &TextStyle, line: f32, scale: f32) -> f32 {
    // Inter's, per em.
    let (ascent, descent, capital) = (0.96875, 0.24121, 0.72727);
    let em = style.size * scale;
    let (over, under) = ((ascent * em).round(), (descent * em).round());
    let baseline = ((line * scale - over - under) / 2.).floor() + over;
    baseline - capital * em / 2. - line * scale / 2.
}

#[test]
fn capitals_stand_in_the_middle_of_their_line() {
    for (style, line) in [(title(), 22.), (body(), 22.), (key_type(500.), 18.)] {
        for scale in [1., 2.] {
            let off = off_centre(&style, line, scale);
            assert!(off.abs() < 0.5, "{} pt at {scale}x: {off} px", style.size);
        }
    }
}

#[test]
fn a_chip_and_its_label_share_their_middle() {
    for scale in [1., 2.] {
        let [label, key] =
            [(body(), 22.), (key_type(500.), 18.)].map(|(s, line)| off_centre(&s, line, scale));
        assert!((label - key).abs() < 0.1, "at {scale}x: {label} and {key}");
    }
}

#[test]
fn the_frame_takes_what_the_window_has() {
    for (window, size, grid) in [
        ([1920., 1200.], [1904., 1184.], 1120.),
        ([2560., 1440.], [2544., 1424.], 1120.),
        ([1280., 800.], [1264., 784.], 1120.),
        ([1024., 700.], [1008., 684.], 960.),
        ([640., 480.], [624., 464.], 592.),
    ] {
        let frame = Frame::of(window);
        assert_eq!((frame.size, frame.grid), (size, grid), "{window:?}");
        assert_eq!(frame.side() * 2. + frame.grid, frame.size[0]);
    }
}
