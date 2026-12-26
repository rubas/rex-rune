//! Our tests beside those of `appearance_tests.rs`.
use super::*;

/// Omarchy themes as its theme-set hook writes them: appearance, ground, ink and accent.
/// Tokyo Night and Kanagawa are dark, Catppuccin Latte and Rosé Pine Dawn light.
const OMARCHY: [(&str, u32, u32, u32); 4] = [
    ("dark", 0x1a1b26, 0xa9b1d6, 0x7aa2f7),
    ("dark", 0x1f1f28, 0xdcd7ba, 0x7e9cd8),
    ("light", 0xeff1f5, 0x4c4f69, 0x1e66f5),
    ("light", 0xfaf4ed, 0x575279, 0x56949f),
];

const MIDNIGHT_GROUND: u32 = 0x001528;

fn omarchy(index: usize) -> String {
    let (appearance, ground, ink, accent) = OMARCHY[index];
    format!(
        "name = \"Omarchy\"\nappearance = \"{appearance}\"\nground = \"#{ground:06x}\"\n\
         ink = \"#{ink:06x}\"\naccent = \"#{accent:06x}\"\nsidebar = \"#{ground:06x}\"\n\n\
         [terminal]\nbackground = \"#{ground:06x}\"\nforeground = \"#{ink:06x}\"\n\
         ansi = [\"#{ground:06x}\", \"#{accent:06x}\"]\n"
    )
}

/// Writes theme `index` as the hook does: in full beside the file, then renamed over it.
fn replace(dir: &std::path::Path, index: usize) {
    let tmp = dir.join(".omarchy.tmp");
    fs::write(&tmp, omarchy(index)).unwrap();
    fs::rename(&tmp, dir.join("omarchy.toml")).unwrap();
}

/// The settings of a window that shows `custom:omarchy` and whose terminals follow it, with
/// an empty themes folder. Launch it with `relaunch_owning`.
fn omarchy_seed() -> (Workspace, std::path::PathBuf) {
    let mut seed = workspace();
    seed.settings.chrome_theme = ChromeTheme::from_id("custom:omarchy");
    seed.settings.terminal_theme = TerminalThemeChoice::FollowChrome;
    seed.settings.save(&seed.settings_path).unwrap();
    let dir = themes_dir_for(&seed.settings_path);
    fs::create_dir(&dir).unwrap();
    (seed, dir)
}

/// Runs frames, so the poll hook takes the folder's changes, until `shows` holds.
fn frames_until(rt: &mut Runtime<Workspace>, shows: impl Fn(&Workspace) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !shows(&rt.state) {
        assert!(
            std::time::Instant::now() < deadline,
            "the window kept its theme"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        rt.frame(1. / 60.);
    }
}

#[test]
fn a_theme_file_written_while_the_window_runs_recolours_chrome_and_terminals() {
    let (mut seed, dir) = omarchy_seed();
    replace(&dir, 0);
    let mut ws = relaunch_owning(&mut seed);
    drop(seed);
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime(ws);
    assert_eq!(rt.state.chrome.palette.ground, OMARCHY[0].1);
    // Dark to dark, dark to light, light to dark.
    for index in [1, 2, 0] {
        replace(&dir, index);
        let (appearance, ground, ..) = OMARCHY[index];
        frames_until(&mut rt, |s| s.chrome.palette.ground == ground);
        assert_eq!(palette().ground, ground);
        assert_eq!(palette().dark, appearance == "dark");
        let declared = theme_messages(&rx);
        assert_eq!(
            declared.len(),
            1,
            "one declaration per switch: {declared:?}"
        );
        assert_eq!(declared[0]["background"], format!("#{ground:06x}"));
        assert_eq!(declared[0]["scheme"], appearance);
    }
    // Reading the themes is no change of its own, or each read would start the next.
    std::thread::sleep(std::time::Duration::from_millis(200));
    rt.state.chrome.watch.mark();
    rt.frame(1. / 60.);
    assert!(!rt.state.chrome.watch.take());
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(
        !rt.state.chrome.watch.take(),
        "a read marked the folder changed"
    );
    assert_eq!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .chrome_theme
            .id(),
        "custom:omarchy"
    );
}

#[test]
fn a_theme_written_while_the_window_starts_is_not_missed() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let (mut seed, dir) = omarchy_seed();
    replace(&dir, 0);
    let started = Arc::new(AtomicBool::new(false));
    let writer = std::thread::spawn({
        let (dir, started) = (dir.clone(), started.clone());
        move || {
            // Writes before, during and just after the launch, one a millisecond.
            let mut last = 0;
            while !started.load(Ordering::Acquire) {
                last = (last + 1) % OMARCHY.len();
                replace(&dir, last);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            last
        }
    });
    let ws = relaunch_owning(&mut seed);
    started.store(true, Ordering::Release);
    let last = writer.join().unwrap();
    drop(seed);
    let mut rt = polled_runtime(ws);
    frames_until(&mut rt, |s| s.chrome.palette.ground == OMARCHY[last].1);
}

/// What the theme file holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Disk {
    Missing,
    Complete(usize),
    /// Theme `usize` cut off in the middle of a colour, as a writer that writes in place
    /// leaves it until it finishes.
    Partial(usize),
}

/// A fixed-seed xorshift, so the property runs the same way every time.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn the_last_complete_theme_wins_in_every_order() {
    const RUNS: u64 = 48;
    const STEPS: usize = 32;
    let ground = |shown: Option<usize>| shown.map_or(MIDNIGHT_GROUND, |index| OMARCHY[index].1);
    for run in 0..RUNS {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d ^ (run + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let (seed, dir) = omarchy_seed();
        let file = dir.join("omarchy.toml");
        let start_at = rng.below(STEPS / 2);
        let mut seed = Some(seed);
        let mut window: Option<(Runtime<Workspace>, flume::Receiver<HostCommand>)> = None;
        let (mut disk, mut last_complete) = (Disk::Missing, None);
        // A change no watch has reported yet, and the watch's mark.
        let (mut pending, mut marked) = (false, false);
        let mut shown = None;
        let mut history = Vec::new();
        for step in 0..=STEPS {
            if step == start_at {
                let mut ws = relaunch_owning(seed.as_mut().unwrap());
                seed = None;
                ws.chrome.watch = crate::app::appearance::ThemeWatch::default();
                let rx = capture_host(&mut ws, 0);
                window = Some((polled_runtime(ws), rx));
                // The first read took every change before it.
                (pending, marked) = (false, false);
                shown = match disk {
                    Disk::Complete(index) => Some(index),
                    _ => None,
                };
                history.push("start".to_owned());
                let (rt, _) = window.as_ref().unwrap();
                assert_eq!(
                    rt.state.chrome.palette.ground,
                    ground(shown),
                    "run {run}: {history:?}"
                );
            }
            // 0 replaces the file, 1 writes part of it in place and 2 finishes that, 3 lets
            // the window hear of the change and 4 runs a frame. The last step finishes the
            // file and does both.
            let action = if step == STEPS { 5 } else { rng.below(5) };
            let theme = rng.below(OMARCHY.len());
            if action == 0 {
                replace(&dir, theme);
                (disk, last_complete, pending) = (Disk::Complete(theme), Some(theme), true);
            } else if action == 1 {
                let text = omarchy(theme);
                let colours: Vec<_> = text.match_indices("\"#").map(|(at, _)| at).collect();
                let cut = colours[rng.below(colours.len())] + 2 + rng.below(6);
                fs::write(&file, &text[..cut]).unwrap();
                (disk, pending) = (Disk::Partial(theme), true);
            } else if (action == 2 || action == 5)
                && let Disk::Partial(theme) = disk
            {
                fs::write(&file, omarchy(theme)).unwrap();
                (disk, last_complete, pending) = (Disk::Complete(theme), Some(theme), true);
            }
            if (action == 3 || action == 5) && pending {
                // Before the window starts, no watch hears the change; its first read does.
                if let Some((rt, _)) = &window {
                    rt.state.chrome.watch.mark();
                    marked = true;
                }
                pending = false;
            }
            history.push(format!("{action}:{theme} {disk:?}"));
            if (action == 4 || action == 5)
                && let Some((rt, rx)) = &mut window
            {
                rt.frame(1. / 60.);
                let before = shown;
                if std::mem::take(&mut marked)
                    && let Disk::Complete(index) = disk
                {
                    shown = Some(index);
                }
                let context = format!("run {run}: {history:?}");
                assert_eq!(rt.state.chrome.palette.ground, ground(shown), "{context}");
                assert_eq!(palette().ground, ground(shown), "{context}");
                let declared = theme_messages(rx);
                if ground(before) == ground(shown) {
                    assert!(declared.is_empty(), "{context}: {declared:?}");
                } else {
                    assert_eq!(declared.len(), 1, "{context}: {declared:?}");
                    assert_eq!(
                        declared[0]["background"],
                        format!("#{:06x}", ground(shown)),
                        "{context}"
                    );
                }
            }
        }
        assert_eq!(shown, last_complete, "run {run}: {history:?}");
    }
}
