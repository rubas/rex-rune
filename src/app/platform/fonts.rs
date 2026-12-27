//! Installed font families: from fontconfig on Linux, and from Rune's list of Core Text's
//! or DirectWrite's elsewhere.

/// The platform's own monospaced families, tried in order before bundled IBM Plex Mono.
#[cfg(target_os = "macos")]
pub const STAND_INS: &[&str] = &["SF Mono", "Menlo"];
#[cfg(windows)]
pub const STAND_INS: &[&str] = &["Cascadia Mono", "Consolas"];
#[cfg(not(any(target_os = "macos", windows)))]
pub const STAND_INS: &[&str] = &[];

pub const NOT_FOUND: &str = "No installed font family has this name";

/// Logical pixels per point of terminal font size: 4/3 at the 96 dpi reference,
/// 1 on macOS, where a point already is a logical pixel.
pub const PT_TO_PX: f32 = if cfg!(target_os = "macos") {
    1.
} else {
    96. / 72.
};

/// Core Text hides SF Mono's system family. Rune exposes it as `ui-monospace`, but
/// an installed family actually called SF Mono still takes precedence.
const SYSTEM_MONO_NAME: Option<&str> = if cfg!(target_os = "macos") {
    Some("SF Mono")
} else {
    None
};

/// fontconfig lists a family only by resolving it and opening its files, so there the app
/// reads families itself: by name for a launch, all of them on the pickers' thread.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod fontconfig;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use fontconfig as families;

/// Core Text and DirectWrite list every family without opening its files: Rune's list of
/// them answers both a name and the pickers.
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
mod families {
    pub fn named(name: &str) -> Option<(&'static str, &'static [u16])> {
        rune::text::installed_families()
            .iter()
            .find(|family| family.name().eq_ignore_ascii_case(name))
            .map(|family| (family.name(), family.weights()))
    }

    pub fn all() -> impl Iterator<Item = (&'static str, bool)> {
        rune::text::installed_families()
            .iter()
            .map(|family| (family.name(), family.monospace()))
    }
}

fn system_mono_name() -> Option<&'static str> {
    SYSTEM_MONO_NAME.filter(|name| families::named(name).is_none())
}

pub fn uses_system_mono(name: &str) -> bool {
    SYSTEM_MONO_NAME.is_some_and(|system| system.eq_ignore_ascii_case(name))
        && system_mono_name().is_some()
}

/// The canonical display name and the name Rune should use in the terminal stack.
pub fn resolve(name: &str) -> Option<(&'static str, &'static str)> {
    if let Some((family, _)) = families::named(name) {
        Some((family, family))
    } else if let Some(system) = system_mono_name().filter(|s| s.eq_ignore_ascii_case(name)) {
        Some((system, "ui-monospace"))
    } else {
        ["monospace", "sans-serif", "serif"]
            .into_iter()
            .find(|generic| generic.eq_ignore_ascii_case(name))
            .map(|generic| (generic, generic))
    }
}

/// The weights the installed family `name` has, lightest first: each static face's own,
/// and every hundred within a variable font's range. Empty when the platform does not list
/// the family (a generic one, or the system's hidden monospaced font), so its weights are
/// not known.
pub fn weights(name: &str) -> &'static [u16] {
    families::named(name).map_or(&[], |(_, weights)| weights)
}

/// Every installed family and whether it is monospaced, for the pickers. On Linux the
/// first call reads them all, which takes seconds where thousands are installed (#524):
/// the pickers' thread makes it, and a launch never does.
pub fn installed() -> impl Iterator<Item = (&'static str, bool)> {
    families::all().chain(system_mono_name().map(|name| (name, true)))
}

#[cfg(test)]
pub const USES_FONTCONFIG: bool = cfg!(target_os = "linux");

/// Fresh test processes, started before Rune or fontconfig has read any font: what this
/// process has read stays read, so a test of a first read runs in one of its own.
#[cfg(all(test, target_os = "linux"))]
mod fresh {
    use std::ffi::OsStr;

    /// Runs the test `test` again, alone, in a process with `child` set and `env` set or
    /// (None) removed, and returns what it printed once it has passed.
    pub fn rerun(test: &str, child: (&str, &str), env: &[(&str, Option<&OsStr>)]) -> String {
        let mut again = std::process::Command::new(std::env::current_exe().unwrap());
        again
            .args(["--exact", test, "--include-ignored", "--nocapture"])
            .env(child.0, child.1);
        for (name, value) in env {
            match value {
                Some(value) => again.env(name, value),
                None => again.env_remove(name),
            };
        }
        let output = again.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    }

    /// [`rerun`] with a fontconfig that lists only `fonts`, files of this checkout, under
    /// `rules`: the same families on every machine.
    pub fn rerun_with_fonts(test: &str, child: &str, fonts: &[&str], rules: &str) {
        let fixture = crate::app::scratch::Folder::new("fontconfig");
        std::fs::create_dir(fixture.join("fonts")).unwrap();
        let checkout = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for font in fonts {
            let font = checkout.join(font);
            std::fs::copy(&font, fixture.join("fonts").join(font.file_name().unwrap())).unwrap();
        }
        let config = fixture.join("fonts.conf");
        std::fs::write(
            &config,
            format!(
                r#"<fontconfig>
                <dir prefix="relative">fonts</dir>
                <cachedir prefix="xdg">fontconfig</cachedir>
                {rules}
            </fontconfig>"#
            ),
        )
        .unwrap();
        rerun(
            test,
            (child, "1"),
            &[
                ("FONTCONFIG_FILE", Some(config.as_os_str())),
                ("FONTCONFIG_PATH", Some(fixture.path().as_os_str())),
                ("FONTCONFIG_SYSROOT", None),
                ("XDG_CACHE_HOME", Some(fixture.join("cache").as_os_str())),
                ("RUNE_SYSTEM_FONTS", Some(OsStr::new("on"))),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pt_to_px_is_the_96_dpi_reference_except_on_macos() {
        #[cfg(target_os = "macos")]
        assert_eq!(PT_TO_PX, 1.);
        #[cfg(not(target_os = "macos"))]
        assert_eq!(PT_TO_PX, 4. / 3.);
    }

    #[test]
    fn missing_family_is_not_resolved_to_an_unrelated_face() {
        assert_eq!(resolve("No Such Family 7f3a"), None);
    }

    #[test]
    fn resolves_installed_families_case_insensitively() {
        if let Some((name, _)) = installed().next() {
            let upper = name.to_uppercase();
            if name.eq_ignore_ascii_case(&upper) {
                assert_eq!(resolve(&upper).map(|(name, _)| name), Some(name));
            }
        }
    }

    #[test]
    fn generic_families_are_css_keywords() {
        for name in ["monospace", "sans-serif", "serif"] {
            assert_eq!(resolve(name), Some((name, name)));
        }
    }

    #[test]
    fn weights_are_sorted_and_found_whatever_the_case_or_unknown() {
        assert!(weights("No Such Family 7f3a").is_empty());
        assert!(weights("monospace").is_empty());
        for family in rune::text::installed_families() {
            let listed = weights(&family.name().to_ascii_uppercase());
            assert!(
                !listed.is_empty() || family.weights().is_empty(),
                "{} is found whatever its case",
                family.name()
            );
            assert!(
                listed.windows(2).all(|pair| pair[0] < pair[1]),
                "{listed:?}"
            );
            assert!(listed.iter().all(|w| (1..=1000).contains(w)), "{listed:?}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn installed_family_survives_prepend_first() {
        const CHILD: &str = "REX_TEST_FONTCONFIG_PREPEND_FIRST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            assert!(installed().any(|entry| entry == ("Inter", false)));
            assert_eq!(
                resolve("ibm plex mono"),
                Some(("IBM Plex Mono", "IBM Plex Mono")),
                "prepend_first must not hide an explicitly requested installed family"
            );
            assert!(installed().any(|entry| entry == ("IBM Plex Mono", true)));
            return;
        }

        // Start a fresh process before Rune can cache the host's font catalog. The first
        // rule supplies the generic alias a system config can add to a named monospace
        // family. The second mirrors Omarchy's preference.
        fresh::rerun_with_fonts(
            "app::platform::fonts::tests::installed_family_survives_prepend_first",
            CHILD,
            &[
                "vendor/rune/crates/rune/assets/IBMPlexMono-Regular.ttf",
                "vendor/rune/crates/rune/assets/Inter-Medium.ttf",
            ],
            r#"<match target="pattern">
                    <test name="family"><string>IBM Plex Mono</string></test>
                    <edit name="family" mode="append"><string>monospace</string></edit>
                </match>
                <match target="pattern">
                    <test name="family" qual="any"><string>monospace</string></test>
                    <edit name="family" mode="prepend_first" binding="strong"><string>Inter</string></edit>
                </match>"#,
        );
    }

    /// The app reads fontconfig's families itself, so the pickers' read never holds the
    /// lock Rune's font lookups take. What it lists has to stay what Rune lists: the names
    /// Settings shows, the families a terminal picker offers, and the weights the grid's
    /// bold is chosen from. Checked on this machine's families.
    #[test]
    #[cfg(target_os = "linux")]
    fn the_families_listed_are_the_ones_rune_lists() {
        let listed = fontconfig::list(&mut fontconfig::system());
        let runes: Vec<fontconfig::Listed> = rune::text::installed_families()
            .iter()
            .map(|family| fontconfig::Listed {
                name: family.name().to_owned(),
                mono: family.monospace(),
                weights: family.weights().to_vec(),
            })
            .collect();
        assert_eq!(listed, runes);
    }

    /// Until every family has been listed, one is asked of fontconfig by name, and the
    /// answer has to be the list's, whatever the case asked for.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_family_asked_by_name_is_the_one_listed() {
        let listed = fontconfig::list(&mut fontconfig::system());
        // A collection that has resolved nothing, as a launch's.
        let mut system = fontconfig::system();
        for family in &listed {
            for asked in [family.name.clone(), family.name.to_ascii_uppercase()] {
                assert_eq!(
                    fontconfig::ask(&mut system, &asked),
                    Some((family.name.clone(), family.weights.clone())),
                    "{asked}"
                );
            }
        }
        // What is not listed is not found by name either.
        for missing in ["No Such Family 7f3a", "", " ", ".hidden"] {
            assert_eq!(fontconfig::ask(&mut system, missing), None, "{missing:?}");
        }
        assert_eq!(resolve("No Such Family 7f3a"), None);
    }

    /// #524: a launch read every installed family before its window opened, seconds where
    /// thousands are installed. It asks for its own families by name instead, and has to
    /// find what the list would have: here against three families of this checkout.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_launch_finds_its_families_by_name_without_reading_the_installed_ones() {
        use crate::app::fonts;

        const CHILD: &str = "REX_TEST_LAUNCH_BY_NAME_CHILD";
        if std::env::var_os(CHILD).is_none() {
            // Static Inter (Regular, Medium, SemiBold) and Plex are installed here under
            // the bundled names; the symbols subset is a family the app does not bundle.
            return fresh::rerun_with_fonts(
                "app::platform::fonts::tests::a_launch_finds_its_families_by_name_without_reading_the_installed_ones",
                CHILD,
                &[
                    "tests/data/scanner-symbols.ttf",
                    "vendor/rune/crates/rune/assets/IBMPlexMono-Regular.ttf",
                    "vendor/rune/crates/rune/assets/Inter-Regular.ttf",
                    "vendor/rune/crates/rune/assets/Inter-Medium.ttf",
                    "vendor/rune/crates/rune/assets/Inter-SemiBold.ttf",
                ],
                "",
            );
        }
        let unread = || !fontconfig::listed_yet() && !fonts::catalog_read_yet();
        // An installed family, in its own spelling whatever the case asked for, with its
        // own weights, ahead of the fallbacks in their order; one that is not installed is
        // skipped.
        let launched = fonts::launch(
            "noto sans SYMBOLS 2",
            &["Gone Sans".into(), "inter".into(), "monospace".into()],
        );
        assert_eq!(launched.terminal, Some("Noto Sans Symbols 2"));
        assert_eq!((launched.stand_in, launched.weights), (None, &[400][..]));
        assert_eq!(
            launched.families.1,
            "'Noto Sans Symbols 2', 'Inter', monospace, 'IBM Plex Mono', 'Symbols Nerd Font'"
        );
        // A primary family that is not installed leaves bundled IBM Plex Mono, as before.
        let missing = fonts::launch("Gone Mono", &["Noto Sans Symbols 2".into()]);
        assert_eq!((missing.terminal, missing.stand_in), (None, None));
        assert_eq!(missing.weights, fonts::PLEX_WEIGHTS);
        assert_eq!(
            missing.families.1,
            "'IBM Plex Mono', 'Noto Sans Symbols 2', 'Symbols Nerd Font'"
        );
        // The installed faces' weights, not the bundled variable font's; another name of
        // one face ("Inter Medium") is no family, as the list has none by that name.
        let asked = [
            "Noto Sans Symbols 2",
            "INTER",
            "ibm plex mono",
            "Inter Medium",
            "Gone",
        ];
        let by_name = asked.map(|name| (resolve(name), weights(name)));
        assert_eq!(by_name[1], (Some(("Inter", "Inter")), &[400, 500, 600][..]));
        assert_eq!(by_name[3], (None, &[][..]));
        assert!(unread(), "a launch read every installed family");

        // The pickers' read lists them all, and from then on the list answers the same.
        let catalog: Vec<&str> = fonts::read_installed()
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(
            catalog,
            [
                "IBM Plex Mono",
                "Inter",
                "Noto Sans Symbols 2",
                "Symbols Nerd Font"
            ]
        );
        assert!(fontconfig::listed_yet());
        let listed = asked.map(|name| (resolve(name), weights(name)));
        assert_eq!(by_name, listed);
        let again = fonts::launch("noto sans SYMBOLS 2", &["Gone Sans".into(), "inter".into()]);
        assert_eq!(
            (again.terminal, again.weights),
            (launched.terminal, launched.weights)
        );
    }

    /// A family whose fontconfig `FC_FAMILY` carries leading or trailing whitespace still
    /// resolves by its trimmed name on launch (instead of falling back to IBM Plex Mono),
    /// while secondary face aliases remain rejected.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_family_with_outer_whitespace_resolves_by_its_trimmed_name_on_launch() {
        use crate::app::fonts;

        const CHILD: &str = "REX_TEST_FONTCONFIG_TRIMMED_NAME_CHILD";
        if std::env::var_os(CHILD).is_none() {
            return fresh::rerun_with_fonts(
                "app::platform::fonts::tests::a_family_with_outer_whitespace_resolves_by_its_trimmed_name_on_launch",
                CHILD,
                &[
                    "tests/data/scanner-symbols.ttf",
                    "vendor/rune/crates/rune/assets/Inter-Medium.ttf",
                ],
                r#"<match target="scan">
                    <test name="family"><string>Noto Sans Symbols 2</string></test>
                    <edit name="family" mode="assign_replace"><string>  Noto Sans Symbols 2  </string></edit>
                </match>"#,
            );
        }

        // Confirm the isolated scan rule actually gave fontconfig the untrimmed primary name.
        let mut raw_system = fontconfig::system();
        let raw_ids: Vec<_> = raw_system.family_ids().collect();
        assert!(
            raw_ids
                .iter()
                .any(|&id| raw_system.family_name(id) == Some("  Noto Sans Symbols 2  ")),
            "scan rule must produce an untrimmed FC_FAMILY name"
        );

        let launched = fonts::launch("noto sans symbols 2", &[]);
        assert_eq!(launched.terminal, Some("Noto Sans Symbols 2"));
        assert_eq!((launched.stand_in, launched.weights), (None, &[400][..]));
        assert_eq!(
            launched.families.1,
            "'Noto Sans Symbols 2', 'IBM Plex Mono', 'Symbols Nerd Font'"
        );
        // Secondary face aliases stay rejected even with trimmed primary matching.
        assert_eq!(resolve("Inter Medium"), None);
        assert!(weights("Inter Medium").is_empty());
        assert_eq!(resolve("Inter"), Some(("Inter", "Inter")));
        assert_eq!(weights("Inter"), &[500]);
        assert!(
            !fontconfig::listed_yet() && !fonts::catalog_read_yet(),
            "launch must not read the full catalog"
        );

        let listed = fontconfig::list(&mut fontconfig::system());
        let runes: Vec<fontconfig::Listed> = rune::text::installed_families()
            .iter()
            .map(|family| fontconfig::Listed {
                name: family.name().to_owned(),
                mono: family.monospace(),
                weights: family.weights().to_vec(),
            })
            .collect();
        assert_eq!(listed, runes);
    }

    /// Two fontconfig families that collide after trimming merge their monospace flag (OR)
    /// and weights (sorted deduplicated union), matching `rune::text::installed_families()`,
    /// both on a by-name launch and in the full catalog list.
    #[test]
    #[cfg(target_os = "linux")]
    fn families_colliding_after_trimming_merge_mono_and_weights_like_rune() {
        use crate::app::fonts;

        const CHILD: &str = "REX_TEST_FONTCONFIG_TRIMMED_COLLISION_CHILD";
        if std::env::var_os(CHILD).is_none() {
            return fresh::rerun_with_fonts(
                "app::platform::fonts::tests::families_colliding_after_trimming_merge_mono_and_weights_like_rune",
                CHILD,
                &[
                    "vendor/rune/crates/rune/assets/IBMPlexMono-Regular.ttf",
                    "vendor/rune/crates/rune/assets/Inter-SemiBold.ttf",
                ],
                r#"<match target="scan">
                    <test name="family"><string>IBM Plex Mono</string></test>
                    <edit name="family" mode="assign_replace"><string>  Collided Family</string></edit>
                </match>
                <match target="scan">
                    <test name="family"><string>Inter</string></test>
                    <edit name="family" mode="assign_replace"><string>Collided Family  </string></edit>
                </match>"#,
            );
        }

        // Confirm the fixture created two distinct raw fontconfig families that collide on trim.
        let mut raw_system = fontconfig::system();
        let raw_ids: Vec<_> = raw_system.family_ids().collect();
        let mut raw_names: Vec<String> = raw_ids
            .into_iter()
            .filter_map(|id| raw_system.family_name(id).map(str::to_owned))
            .collect();
        raw_names.sort();
        assert_eq!(
            raw_names,
            ["  Collided Family", "Collided Family  "],
            "fixture must produce two distinct raw families before trimming"
        );

        // On launch before the full catalog is read, both matching IDs resolve and merge.
        let launched = fonts::launch("collided family", &[]);
        assert_eq!(launched.terminal, Some("Collided Family"));
        assert_eq!(
            (launched.stand_in, launched.weights),
            (None, &[400, 600][..])
        );
        assert!(
            !fontconfig::listed_yet() && !fonts::catalog_read_yet(),
            "launch must not read the full catalog"
        );

        // Full list merges mono (true | false = true) and weights ([400, 600]), matching Rune.
        let listed = fontconfig::list(&mut fontconfig::system());
        let expected = vec![fontconfig::Listed {
            name: "Collided Family".to_owned(),
            mono: true,
            weights: vec![400, 600],
        }];
        assert_eq!(listed, expected);
        let runes: Vec<fontconfig::Listed> = rune::text::installed_families()
            .iter()
            .map(|family| fontconfig::Listed {
                name: family.name().to_owned(),
                mono: family.monospace(),
                weights: family.weights().to_vec(),
            })
            .collect();
        assert_eq!(listed, runes);

        // The pickers' list and post-list lookups preserve the merged entry.
        let installed_list: Vec<(&str, bool)> = installed().collect();
        assert_eq!(installed_list, [("Collided Family", true)]);
        assert!(fontconfig::listed_yet());
        assert_eq!(
            resolve("COLLIDED FAMILY"),
            Some(("Collided Family", "Collided Family"))
        );
        assert_eq!(weights("COLLIDED FAMILY"), &[400, 600]);
    }

    /// What #524 measured, on this machine's fonts, each in a process of its own: reading
    /// every installed family as Rune lists them, which a launch waited for; reading them
    /// as the pickers' thread does now; and the launch itself, asking for its families by
    /// name. `REX_524_FAMILY` names the terminal family (DejaVu Sans Mono).
    #[test]
    #[ignore = "measures this machine's fonts; run alone with --ignored --nocapture"]
    #[cfg(target_os = "linux")]
    fn a_launch_by_name_is_measured_against_reading_every_installed_family() {
        use crate::app::fonts;

        const CHILD: &str = "REX_TEST_LAUNCH_LATENCY_CHILD";
        const TEST: &str = "app::platform::fonts::tests::a_launch_by_name_is_measured_against_reading_every_installed_family";
        let family = std::env::var("REX_524_FAMILY").unwrap_or("DejaVu Sans Mono".into());
        if let Some(way) = std::env::var_os(CHILD) {
            let started = std::time::Instant::now();
            let read = match way.to_str() {
                Some("rune's list") => rune::text::installed_families().len(),
                Some("the pickers' list") => fonts::read_installed().len(),
                _ => 0,
            };
            let launched = fonts::launch(&family, &[]);
            let ms = started.elapsed().as_secs_f64() * 1000.;
            println!(
                "launch {ms:.1} ms | {:?} {:?} {:?} | families read: {read}",
                launched.terminal, launched.weights, launched.families.1
            );
            return;
        }
        println!("terminal family {family:?}, three launches each way");
        let mut found = Vec::new();
        for way in ["rune's list", "the pickers' list", "by name"] {
            let mut fastest = f64::INFINITY;
            for _ in 0..3 {
                let printed = fresh::rerun(TEST, (CHILD, way), &[]);
                let line = printed.lines().find(|line| line.starts_with("launch "));
                let (ms, rest) = line.unwrap()["launch ".len()..]
                    .split_once(" ms | ")
                    .unwrap();
                let (launched, read) = rest.split_once(" | ").unwrap();
                println!("{way:>17}: {ms:>8} ms, {read}");
                fastest = fastest.min(ms.parse().unwrap());
                found.push(launched.to_owned());
            }
            println!("{way:>17}: fastest {fastest:.1} ms");
        }
        println!("found: {}", found[0]);
        assert!(found.iter().all(|f| *f == found[0]), "{found:#?}");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn core_text_lists_menlo_helvetica_and_the_system_mono_family() {
        let find = |name| installed().find(|(listed, _)| *listed == name);
        assert_eq!(find("Menlo"), Some(("Menlo", true)));
        assert_eq!(find("Helvetica"), Some(("Helvetica", false)));
        if uses_system_mono("SF Mono") {
            assert_eq!(find("SF Mono"), Some(("SF Mono", true)));
            assert_eq!(resolve("SF Mono"), Some(("SF Mono", "ui-monospace")));
        } else {
            assert_eq!(resolve("SF Mono"), Some(("SF Mono", "SF Mono")));
        }
    }

    #[test]
    #[cfg(windows)]
    fn direct_write_lists_consolas_and_arial() {
        let find = |name| installed().find(|(listed, _)| *listed == name);
        assert_eq!(find("Consolas"), Some(("Consolas", true)));
        assert_eq!(find("Arial"), Some(("Arial", false)));
        assert_eq!(resolve("consolas"), Some(("Consolas", "Consolas")));
    }
}
