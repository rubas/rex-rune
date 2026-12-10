# Vendored Rune

`crates/rune` is [anomalyco/rune](https://github.com/anomalyco/rune) at
`4d37ba9ddc9264b548f79e6526b1d5c26d79b8d0` (MIT, see `LICENSE`). Its `Cargo.toml`
expands inherited package fields and dependencies, pins internal dependencies
to that revision, and drops the standalone crate's workspace lint reference.
All other Rune crates and eight of upstream's nine registry patches, `winit`
included, come from the same git revision; the ninth, `sctk-adwaita`, is left
out (see `wayland-csd-frame` below).

Rex Rune enables `accessibility`, `dbus`, `metal-backend`, `ogg-audio`, `svg`,
`tooling` and `x11`. It does not use Hunspell or Rune's default embedded faces, nor
`audio-decode`, a default upstream since `bb2342cd`, because Rex plays its
activity sounds through a system player rather than Rune's `AudioClip`.
The app supplies the OpenCode theme's fonts; this also keeps `rune-text`
from expecting sibling Rune assets in Nix's flat vendor tree. `tooling` keeps `--snap`,
`--script`, and `--tree` available in release builds. Hunspell is opt-in on
both Linux and wasm. `x11` has been a feature of its own, on by default
upstream, since `a3a375c8`; Rex names its features one by one, so without it
there would be no X11 windows, X11 window menu or X11 drag-out. Since
`4d7069f2` a Wayland window can copy and paste through its `wl_data_device`
where the compositor has no data control (GNOME). With `x11` on, as in Rex,
Rune skips the window clipboard hold whenever `DISPLAY` is set without checking
reachability (`window/host/stepping.rs`), so Rex can use the window clipboard
on Wayland without data control when `DISPLAY` is unset; a stale `DISPLAY`
skips that fallback. Since `48ebf23d`
([#3801](https://github.com/anomalyco/rune/pull/3801)) a focused copy
(`Tx::copy`, not secret and without a pending image) on Wayland sets the
selection directly through the display's shared `wl_data_device` with the
latest input serial, whether or not `DISPLAY` is set; reads, unfocused writes
and the window clipboard hold still follow the rules above. Since `fa69e1fa`
([#3435](https://github.com/anomalyco/rune/pull/3435)) upstream probes XKB
virtual modifiers forward, which works on libxkbcommon before 1.8, in both
`src/input/xkb_mods.rs` and its `winit`, so Rex patches neither any more.
Since `770553b5` ([#3986](https://github.com/anomalyco/rune/pull/3986)) the
`rune` crate loads `libxkbcommon.so.0` at run time through `xkbcommon-dl`, as
its `winit` already did, instead of linking `-lxkbcommon`; nothing in Rex links
it any more, so `libxkbcommon` is a run-time library like Wayland's (the Nix
wrapper's `LD_LIBRARY_PATH` and the `.deb`'s explicit `libxkbcommon0`
dependency carry it).
Since `d7e11676` ([#4144](https://github.com/anomalyco/rune/pull/4144))
`winit/wayland-csd-adwaita-notitle`, and with it `sctk-adwaita` and its
`tiny-skia` 0.11, comes only with Rune's `wayland-csd-frame` feature (a default
upstream, implied by `wayland-csd-title`) instead of always. Rex leaves it off:
its Linux window is borderless (`WindowOptions::borderless`,
`src/app/platform/chrome.rs`) and takes no Rune `Titlebar` there, and Rune's
overlays are undecorated, so winit creates its Wayland frame hidden and never
draws it; without the feature that hidden frame is sctk's built-in
`FallbackFrame` instead of `AdwaitaFrame`. Nothing in Rex's graph uses
`sctk-adwaita` any more, so Rex does not carry upstream's `sctk-adwaita`
registry patch: Cargo would record it as `[[patch.unused]]`, and an offline
build from a vendored tree (Nix's `importCargoLock`, `cargo vendor`) then fails
because the vendored source has no `sctk-adwaita` to resolve the patch against.
Turning `wayland-csd-frame` on means adding that patch back.
Since `4d37ba9d` the crate always depends on `procwatch` (no longer optional)
and on the new `rune-paint` and `rune-preview` crates, none of which needs a
system library. `rune-paint`'s build script reads six WGSL shaders from
`../rune/src/shaders/`, which exists in Cargo's git checkout but not in Nix's
flat vendor tree, so `nix/package.nix` copies them from this crate's
`src/shaders/` (no Rex patch touches them) into the vendored `rune-paint`'s
`shaders/`, the layout upstream's `scripts/publish-crates.sh` gives the
published crate.

To refresh the copy: replace `crates/rune` with upstream's at the new revision,
expand `workspace = true` in its `Cargo.toml` from upstream's workspace table
(internal crates become git dependencies at that revision), drop its `[lints]`
table, then re-apply the patches below. The patched tests run in an upstream
checkout with this `src/` copied over it: `cargo test -p rune --lib` filtered to
`window::present`, `present_mode`, `titlebar`, `ime_purpose`,
`platform::preferences`, `caret_blink`, `text_scale` and `cold_tests` (the
`Tx` size guard, which `Tx::system_dark` must stay within), and, for the live
text guard below, `live_latch`, `live_text`, `live_size` and `live_reflow`. Run them with the
desktop's session bus out of reach
(`DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/rex-no-bus`): upstream's
`the_desktops_layout_is_kept_and_a_new_one_is_reported` expects the default
button layout, and an earlier test in the set starts the settings portal
listener, which stores the desktop's own layout. Unsetting the variable is not
enough, since zbus then finds the bus under `/run/user/<uid>/bus`. At
`4d37ba9d` 126 of the 127 selected tests passed that way, including
`el::tx::cold_tests::default_tx_is_small_and_boxes_nothing` (400-byte ceiling;
`Tx` is 344 bytes with the patch, 336 without), and the patched crate checks for
`wasm32-unknown-unknown` with and without default features. The one failure,
`runtime::tests::row_baseline::system_text_scale_and_mixed_scripts_stay_baseline_aligned_and_secure_omits_tree_baseline`
(new with upstream [#4621](https://github.com/anomalyco/rune/pull/4621), picked
up by the `text_scale` filter), fails the same way on unpatched `4d37ba9d`:
it compares Latin and CJK baselines in the fonts installed on the machine
(`latin=33 vs cjk=30.140625` at a 1.3 text scale with Noto Sans CJK). Of the
live text filters, 77 of 79 passed with the patch and the same 77 without it;
the two `live_text_reflow_tests` failures (layout of the opt-in
`El::live_text_reflow`) are upstream's too. Checking it there
needs that upstream checkout: alone, `vendor/rune/crates/rune/Cargo.toml` has no
`[patch]` table and cannot resolve `parley_engine`. With the bus in reach on a desktop holding a
Close-only layout, that one test passed alone but failed in
the set, even with one test thread, so keep the bus out.

Rex's [#271](https://github.com/shuv1337/rex-rune/issues/271) (rows a scroll
brings into view stay missing from the accessibility tree) is still open at
`4d37ba9d`. `src/a11y/tree/scroll.rs` was reworked (f64 scroll origins,
[#4742](https://github.com/anomalyco/rune/pull/4742); the semantic host
boundary, [#4820](https://github.com/anomalyco/rune/pull/4820); packed nodes,
[#4949](https://github.com/anomalyco/rune/pull/4949)), but a scrolled-only turn
in `a11y_update` (`src/a11y/tree.rs`) still goes to `scroll::scrolled`, which
rebuilds scroll viewports, sticky nodes and long fields "without walking
regular scrolling rows" and gives each viewport its previously sent children,
so ordinary rows a scroll brings into view are still skipped.

## Local patches

- **System appearance in `Tx`:** native host events already update `Cx::system_dark`
  and wake the frame. `Tx::system_dark` gives the same snapshot to `AppSpec::poll`
  so Rex Rune can change its workspace palette and terminal declaration before
  the view commits, without starting a second platform listener. The snapshot
  lives inline in `src/el/tx.rs`; reading it needs no `TxCold` allocation
  and leaves upstream's cold request merge alone. The getter is in
  `src/el/tx/appearance.rs`, and `src/runtime/frame/latch.rs` populates it.
  Upstream [#4118](https://github.com/anomalyco/rune/pull/4118) (`9ec805c6`)
  changed only where macOS gets `Cx::system_dark`: it now reads
  `AppleInterfaceStyle` and ignores the theme echoed by a window or app
  `ColorScheme` override, as Linux already did. It adds nothing to `Tx`, so the
  patch stays as it was and the snapshot follows the decoupled value.
  Upstream [#4222](https://github.com/anomalyco/rune/pull/4222) (`e821b305`)
  adds a `keyboard_cues_latched` flag to `Tx` beside the snapshot; `Tx` stays
  360 bytes, and the patched `latch.rs` sets both in the same initializer.
  Upstream [#4315](https://github.com/anomalyco/rune/pull/4315) (`e5e151da`)
  adds a `key_on_focused` flag to `Tx`, which takes upstream's last spare
  byte: unpatched `Tx` stays 360 bytes, and the patch's `Option<bool>` now
  rounds it up to 368, still 32 bytes under the guard. The patch is unchanged.
  Upstream [#4492](https://github.com/anomalyco/rune/pull/4492) (`5c00bd24`)
  adds an `f64` `t` field to `Tx` for `Tx::t`: unpatched `Tx` grows from 360 to
  368 bytes and patched `Tx` from 368 to 376, 24 bytes under the guard. The
  patched `latch.rs` initializer is the same line, now beside upstream's new
  `t: self.t` and `refresh_tx_focus` call. Upstream
  [#4497](https://github.com/anomalyco/rune/pull/4497) (`f879114b`) gives
  Windows the decoupling #4118 gave macOS: `Cx::system_dark` there now reads
  `AppsUseLightTheme` and ignores a `ColorScheme` override, so the snapshot
  follows that value too.
  Upstream [#4650](https://github.com/anomalyco/rune/pull/4650) (`f68a6cf8`)
  boxes `Tx`'s press and drop pointer events, so unpatched `Tx` shrinks from
  368 to 336 bytes and patched `Tx` from 376 to 344, 56 bytes under the guard.
  The patch is unchanged.
- **Presentation override:** upstream [#2681](https://github.com/anomalyco/rune/pull/2681)
  chooses Mailbox when a frame-callback-paced Wayland surface advertises it,
  including paced overlays, and AutoVsync otherwise by default. Rune's
  `App::vsync(false)`, now honoured on every desktop platform, still selects
  AutoNoVsync for an absent, automatic, invalid or unsupported override.
  `RUNE_PRESENT_MODE`
  (`auto`, `fifo`, `fifo-relaxed`, `mailbox`, `immediate`) overrides that
  choice only for native top-level windows. Creation, recovery, reattachment
  and Windows CPU-to-GPU handover use the capabilities Rune already queried.
  Embedded surfaces and overlays always keep upstream policy.
  The Rex-only `src/window/present.rs` implements the override;
  `src/window/surface.rs` and the `top_level` field of upstream's shared
  `SurfaceParams` in `src/window/surface/setup.rs` scope it: native windows set
  it in `src/window/host/create/{gpu,surface}.rs` and
  `src/window/host/gpu_loss.rs`. In `src/overlay/surface.rs`, both a shared
  GPU and its replacement use the same setup with `top_level: false`.
  `src/window/win32/handover.rs` imports `surface_config_scoped`; the
  CPU-to-GPU handover in `src/window/win32/handover/thread.rs` calls it
  with `top_level = true`.
  `src/window/mod.rs` and `src/lib.rs` expose `PresentChoice` and
  `choose_present` for Rex's tests. `present_mode` and
  `present_mode_with`, and the `ALLOW_NO_VSYNC` constant they read (already
  false there), are also compiled on wasm so the platform-independent
  test API can reuse Rune's policy. Surface configuration and environment
  reads still compile only on native targets.
  Upstream [#4252](https://github.com/anomalyco/rune/pull/4252) (`5b1deb98`)
  feeds macOS `PresentDrain` lag recovery from the configured mode
  (`present_mode_tracks_fifo_drain` in `src/window/surface.rs`, true for
  `Fifo` and `AutoVsync`). It reads the mode the override already wrote into
  the surface configuration, so `RUNE_PRESENT_MODE=fifo` takes part and
  `mailbox` or `immediate` do not; the patch is unchanged.
  Upstream [#4444](https://github.com/anomalyco/rune/pull/4444) (`d1753411`)
  passes `App::wide_color` through the Windows CPU-to-GPU handover, so the
  patched call in `handover/thread.rs` now hands `surface_config_scoped` that
  `wide_color` instead of `false`, and the patched import in `handover.rs`
  keeps upstream's new `is_wide_color_config`. Upstream's lazy macOS
  `COPY_SRC` upgrade ([#4459](https://github.com/anomalyco/rune/pull/4459))
  reconfigures the existing configuration, so an overridden present mode
  survives it; the new Linux and Windows `App::ambient_fps` frame cap
  ([#4442](https://github.com/anomalyco/rune/pull/4442)) never touches the
  present mode.
  Upstream [#4710](https://github.com/anomalyco/rune/pull/4710) (`1eee23ec`)
  adds `WideColorBlend` and moves the configuration body into
  `surface_config_with_blend`, so that is now the wrapper passing
  `top_level = false` and `surface_config_scoped` takes the blend beside
  `top_level`; `surface_config_with` is upstream's own again, and the patched
  imports in `setup.rs` and `handover.rs` name `surface_config_scoped` in its
  place. Upstream [#4666](https://github.com/anomalyco/rune/pull/4666)
  (`186a1b87`) adds a second Windows handover setup, a plain HWND swap chain
  for WARP (`prepare_warp_hwnd`); it configures the same native window, so it
  also calls `surface_config_scoped` with `top_level = true`. Upstream's
  Rune-owned Wayland `xdg_popup` surfaces
  ([#4808](https://github.com/anomalyco/rune/pull/4808),
  `src/platform/wayland/popup/surface.rs`) are not top-level windows and set
  `top_level: false`, like overlays.
- **IME purpose read-back:** `Runtime::ime_purpose` reports the content purpose
  sent with the frame's `ime_area` (`El::ime_purpose`), beside the public
  `ime_area` field, so Rex's headless tests can check that the terminal caret
  advertises `ImePurpose::Terminal` and text fields keep `Normal`. Read-only;
  nothing in Rune's behaviour changes. File: `src/runtime/api/elements.rs`.
- **Optional GSettings session-bus loss ([#79](../../docs/investigations/79-session-bus-loss.md)):**
  clear GIO's exit-on-close flag before creating GSettings in the shared
  preference reader. This now covers animation, double-click interval, contrast,
  text scale, colour scheme and caret blink fallbacks. Retain one owned shared connection
  reference for the backend's deferred acquisition and release the previous reference outside
  the mutex. An unavailable or closed bus leaves the preference unavailable.
  No retries or changes to the Settings portal or notification workers. Files:
  `src/platform/preferences.rs` and its safety comments in `src/platform/text_scale.rs`
  and `src/platform/caret_blink.rs`.
  Upstream [#4441](https://github.com/anomalyco/rune/pull/4441) (`65ce6bcc`)
  adds an off-portal fallback read of GNOME's `button-layout` for Rune's own
  frame (`src/window/titlebar/linux.rs`), which goes through the same
  `with_gsettings` and so through the guard; Rex draws its own window buttons
  and still reads `button-layout` through `rune::desktop_setting`. Upstream
  [#4509](https://github.com/anomalyco/rune/pull/4509) (`942268e7`) reads
  GNOME's `overlay-scrolling` for `system_scroll_bars()` the same way
  (`src/platform/scroll_bars.rs`), so it is guarded too.
  Upstream's `leave_preferences_to_app()` skips these reads
  altogether, but with them the desktop's appearance, contrast, text scale and
  blink rate that Rex follows, so Rex does not call it and the guard stays.
- **Native titlebar interactions (partly upstream):** top-level mouse moves
  handled by Rune outside macOS still wait for travel of more than 3 pt on
  either axis. Upstream [#4439](https://github.com/anomalyco/rune/pull/4439)
  (`65d0a2bb`) adds the press's touch modality to the double-click pairing;
  touch presses are still never deferred, so the patch is unchanged. The
  patched test in `src/window/host/draw_tests.rs` checks that 3 pt emits no
  drag and 4 pt emits one. Upstream's press state machine
  now handles release, focus loss and double-click pairing. AppKit still starts
  moves on mouse-down; touch, Windows non-client hit testing and native edge
  resizing keep upstream policy. The implementation is in `src/runtime/input/titlebar.rs`
  and `Host::from_app` in `src/window/host/init.rs` (moved out of
  `src/window/host.rs` upstream).
  Bare-region window menus no longer need a patch: X11 opens on release when
  the WM supports the menu, Wayland on press while the compositor serial is valid.
- **Live text without reflow keeps off the layout store:** upstream
  [#4818](https://github.com/anomalyco/rune/pull/4818) (`7c1bc5d6`, opt-in
  `El::live_text_reflow`) made `FrameState::latch_live`
  (`src/runtime/motion/live_latch.rs`) read every live node's layout style
  (`fixed_taffy_box`) before looking at the node, though only a node that may
  reflow uses the answer. A plain `El::live_text` node can still hold a layout
  slot the store has since compacted away, and that read then panics with an
  index out of bounds in `rune-taffy`'s `LayoutStore::style`. Rex's list
  scroll hint (`ScrollFx::hint_el`) is such a node: 11 headless UI tests
  panicked this way at `4d37ba9d` (a slot of 1044 in a store of 104), and the
  app would too. The patch computes `fixed_taffy_box` only when the conditions
  `can_reflow` checks hold (`live_reflow` on, in the scene, not exiting), the
  only case in which its result is read, so a reflowing node behaves as
  upstream's. The unconditional read is still in upstream `d28732db`.
