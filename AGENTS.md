# Contributor and agent guide

Rex Rune is a native client for Rex terminal servers, written in Rust on Rune. We ship it as an Arch package for x86_64 and aarch64 Linux, from source on macOS and as the iPhone app in `ios/` with its bridge in `ios/bridge/`. See [README.md](README.md) for what it does and how to run it, [PRODUCT.md](PRODUCT.md) for product principles and [DESIGN.md](DESIGN.md) for the design system.

## Build and test

```sh
cargo build --locked --release --bin rex-rune          # the app
cargo test --locked --all-features                      # unit and headless UI tests
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings

# Protocol-only binaries (no UI libraries needed):
cargo run --locked --no-default-features --bin rex-probe
cargo run --locked --no-default-features --bin rex-workspace-probe

# Vendored SDK tests:
cargo test --manifest-path vendor/rexrs/Cargo.toml --all-features
cargo test --locked --manifest-path vendor/rune-accesskit-atspi-common/Cargo.toml
```

On Linux hosts with many CPUs, the parallel socket tests can exhaust a soft
limit of 1,024 open files. Raise it for this run only with
`(ulimit -Sn 4096 && cargo test --locked --all-features)`.

CI pins Rust 1.99.1 through `mise.toml` (there is no `rust-toolchain.toml`, so a source build uses whatever Rust 1.99 or newer it finds), and the Clippy command above is also kept clean on the current stable Rust.

Requirements are listed in the README (Rust 1.99+, Zig 0.17.x for `ghostty-vt`, Linux graphics and input libraries, and macOS with the Xcode command-line tools). `Cargo.lock` is committed; keep `--locked` working. `.github/workflows/ci.yml` runs the Linux checks above and the private SSH install on every pull request into `terminal-sidebar`. Pushes to it and manual runs also run the release packaging tests and a macOS build with Clippy and tests.

Run `REX_TEST_SNAP_DIR` captures individually into a fresh directory. A single-colour
frame fails before PNG writing and reports the actual adapter. NVIDIA GL under private
Xvfb can produce this failure (#339). On Linux Rune tries Vulkan by default unless
`RUNE_GPU_BACKEND=gl` (or `gles`) is set. To select a working Vulkan driver on a machine
that falls back to GL, unset that override and point `VK_DRIVER_FILES` at its installed
ICD manifest. For example, this NVIDIA Vulkan command captures and measures all four
Nerd Symbols glyphs under a private Xvfb:

```sh
snap_dir=$(mktemp -d)
xvfb-run -a env -u RUNE_GPU_BACKEND \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/nvidia_icd.json REX_TEST_SNAP_DIR="$snap_dir" \
  cargo test --locked --bin rex-rune nerd_symbols_draw -- --nocapture
```

`RUNE_PRESENT_MODE` only affects native window surfaces; it has no effect on these
offscreen frames. Only a test deliberately capturing a solid frame may use
`CaptureContent::UniformAllowed`.

Some probes connect to the configured Rex server and create sessions there. Of the Python scripts in `scripts/`, `x11-smoke.py`, `rune-acceptance-x11.py` and `wayland-seat-smoke.py` require `REX_SERVER` to name a disposable server and exit without it; the rest start their own. Every script that launches the client honours `REX_BIN`. Run them only against a disposable server or socket you control, and check each script's requirements in its docstring. `floating-layers-private.py` proves the floating-layer lifecycle on its own server, Xvfb and two clients with real input, and keeps redacted receipts outside its removed run root; `floating-drag-private.py` proves pointer header drag-move, 8-way edge/corner resize, Escape cancellation without PTY leak, raise-on-grab, and quantitative two-client geometry convergence under the same isolated fixture contract. `rex-download-probe <unix endpoint> <work dir>` creates a session on the server it is given and downloads real files from it; it refuses the default per-user socket path. Scripts that select text by pointer pin `pane_padding` and `pane_header` (hidden, so a single pane's default header row does not move the grid) in their private `workspace.json` and compute positions from them (`grid_origin` in `rune-acceptance-x11.py`), so a changed default does not break them. Anything that exercises the UI against real input (`x11-smoke.py`, `rune-acceptance-x11.py`, `wayland-seat-smoke.py`) needs a built binary and the tools it names.

## CI runners

This repository is public, so every job runs on free GitHub-hosted runners: `ubuntu-24.04` for all Linux x64 CI and release jobs, `ubuntu-24.04-arm` for ARM and `macos-15` for macOS. Keep existing job names identical.

## Code layout

[docs/code-layout.md](docs/code-layout.md) says what each module does and which traps it has. It's long, so search it for the file or the feature you change, and update its entry in the same pull request.

## Our own app

Rex Rune began as a fork of `shuv1337/rex-rune`, which we call upstream. It is our own app now and we no longer merge upstream's releases. [docs/fork.md](docs/fork.md) says how we take over a single fix or feature, and describes the features that the code layout leaves out.

- We ship from `terminal-sidebar`. Branch from it and open pull requests into it.
- Give `gh` the repository with `-R rubas/rex-rune`. In a clone with an upstream remote it can pick upstream's, where we never post.
- New code goes where it belongs, in the module that owns the behaviour, with its tests beside that module's tests.
- Change or delete any file and any text as the app needs it. How upstream's copy looks doesn't matter.

## Conventions

- Match the surrounding style; run `cargo fmt` and keep clippy clean with `-D warnings`.
- Parity with the official Rex clients is the default answer to a feature question ([PRODUCT.md](PRODUCT.md)). [docs/parity-rules.md](docs/parity-rules.md) says which rules are firm, which are defaults and what is not built yet. Its four changes marked "Agreed in principle only" (opening `file:` links, Open on downloads, more remote-control verbs, client port forwarding) each need their own pull request and security review first; until then do not change that code.
- Terminal content, its colours included, and split geometry are server-owned. The client may *declare* a terminal theme through Rex's `terminal.set_theme`, which the server applies when this client owns the block or no client does, and otherwise defers until this client becomes the owner (the same rule as resize). The client never invents layout, and nothing it draws locally changes what the server or another client sees. How this client draws terminal output may be adjusted only by local display options: opt-in settings, apart from the default-background substitution in [DESIGN.md](DESIGN.md). Outside such an option, never recolour terminal output.
- Ordinary attachment must never request a server start, stop or reconfiguration, and must never create or destroy a session. A server may start through socket activation if the person previously configured it. Creation is always an explicit user action.
- Failed input is never replayed automatically; a transport failure pauses affected panes. The one exception is a reply from the iPhone app. It carries a ticket that the bridge notes on disk before it types (`ios/bridge/phone.rs`, `once`), so it can go out again on the next connection and is never typed twice.
- Default shortcuts come in two sets from one table (`keymap::defaults_on`): Control for Linux, Command for macOS. A new default goes in that table, and gets a Mac spelling only where a Mac's habit differs.
- Effective workspace shortcuts consume their keys, but every binding is removable or replaceable. Keep ordinary keys flowing through `client.key`, including releases only when their press was sent. Only explicit `pane.send_key` uses `block.event` to bypass Lua bindings.
- Remote availability is decided exhaustively in `Spec::remote()`, default deny. Consent belongs to the saved host, never the requester; replies must stay on their connection epoch. Keep the allowed-set test pinned.
- A new surface or field that takes typing from the pane has to refuse a program's clipboard read in `eligible_clipboard_read_capture` (`src/app/clipboard_read.rs`), counting only while it is drawn, and Allow must never take the keyboard.
- Two clocks, never one (#314): `Workspace::last_keypress` is any key in the main view or a terminal's search field, shortcuts included, and only the `rex.ui` prompt idle rule reads it. `Workspace::last_terminal_input` is the last input a live terminal accepted, and only the 1.5 s pause before remote navigation (`remote::TYPING`) reads it. Every send site that types into a terminal (`client.key` presses and repeats, a `pane.send_key` press, composed text, clipboard and primary pastes, Insert path and Go to directory) calls `Workspace::typed_into_terminal` once the terminal accepted the input, and a new one must too; releases, lock keys (the keyboard's or `pane.send_key`'s), pointer input and uploads do not (`remote_typing_tests.rs`).
- Terminal cells never tween: a cell shows its new state on the frame it arrives, and terminals take their final size immediately without intermediate resize requests while visible pane cards move as a unit under **Animation style** (`theme::chrome_motion`, `chrome_pair`, `pop_motion`, `fade_in`; `Off` and system reduced motion set `cx.reduced_motion(true)`). Cursor blink is built as an independent opt-in setting that stops under the system's reduced-motion setting (`cursor_blink.rs`): the cursor is there or not there in one frame, with no fade. Cursor glide, smooth scrolling and a copy flash may be added on the same terms (none of those is built yet), and a setting like that must not ease a cell's text, colour or position. Terminal elements (`term::grid`, `row_pass`, `image_el`, `term/preview.rs`) say so themselves with `.instant_changes()` and `.motion(theme::STILL)`, and `STILL` stays `Spring::NONE`, the only spring Rune lands at once. The two do different jobs: `.instant_changes()` lands layout and the insertions and removals of what the element holds, while colour tracks (`P_FILL`, `P_TEXT`, borders) still run on the element's spring, so `.motion(STILL)` is what snaps them. Entrance and exit springs belong to the element's `Transition`, not to `.motion()`. With any other spring a positionally matched child starts from its predecessor's colour, transparent included: it paints that colour on the frame terminal output commits, text eases over at least 0.1 s, and under Reduce Motion every colour change becomes a 0.18 s fade (#242; `term::tests::scrolled_rows_never_paint_a_neighbours_colours`).
- UI changes should follow [DESIGN.md](DESIGN.md). Prefer verifying them in a rendered build (for example with Rune's `-- --snap out.png`) rather than by reading code.
- Add tests for protocol and state-machine changes; headless UI tests in `src/app/tests.rs` cover focus and dialog behavior. `runtime`/`runtime_at` build a headless window; `polled_runtime`/`polled_runtime_at` also run the app's poll hook on every frame (selection reveal, notice expiry, timers), so a test never calls `app::poll` by hand. A snapshot test builds its window with `pane_verb_tests::studio`, which draws in the app's fonts (`app_fonts`) while `Camera` is on, and `Camera::snap` sizes its picture from the runtime's viewport.
- A test owns the files it makes: a fixture creates a folder of its own under `TMPDIR` (`app::scratch::Folder`, `download::tests::Temp` make each name exclusively, so a stranger's folder is never adopted, emptied or removed) and removes it when the fixture drops, so a test that fails mid-way cleans up too. Never a fixed or shared path, never a hand-written cleanup, never anything the test did not create; see [docs/test-fixtures.md](docs/test-fixtures.md).
- A `cfg` for an operating system goes in `src/platform` (library) or `src/app/platform` (app), not at a call site. Something a platform cannot do says so through that interface, so the feature is left out there instead of failing quietly. Tests that need Linux (`/proc`, the installer) live behind the same boundary; keep the macOS CI job green.
- Any change to `resources/pacman/rex-rune-update`, which runs as root, needs `scripts/test-arch-helper.py` and a security review. Never run it as root on a real machine to test it. The part of that script that boots systemd in a `--privileged` container runs only in GitHub Actions, because it takes down a workstation's desktop session. Never run a `--privileged` container or systemd as PID 1 on a machine someone uses, and never bind a host's `/dev`, `/sys`, `/run/udev` or `/run/dbus` into one. Use CI or a disposable VM.
- Keep the README's claims honest: don't document features that aren't implemented or checked.
- The client was `rex-linux` through 0.7.x, and four things keep that name so those installs still update: the product id in signed release metadata, the bridge tarballs, the `rex-linux` command, and the `[rex-linux]` package repository. Do not rename them; [docs/releases.md](docs/releases.md#the-rex-linux-bridge) says what depends on each and how to retire them.
- Outside pull requests are not accepted. Never ask a contributor to open a PR or invite one in issue replies; welcome issues (including issues pointing at fork commits or branches), harvest changes from forks following [`docs/fork-harvest-2026-11.md`](docs/fork-harvest-2026-11.md)'s approach (cherry-pick or rewrite what fits), credit the author with a `Co-authored-by:` trailer, and mention the author in [CHANGELOG.md](CHANGELOG.md).

## Vendored patches

`vendor/rune`, `vendor/rexrs`, `vendor/ghostty-vt`, `vendor/fontique` and `vendor/rune-accesskit-atspi-common` are upstream snapshots plus small, documented patches, wired in through `[patch]` in `Cargo.toml`. Rules:

- Keep each patch minimal and describe it in the vendor directory's [README](vendor/rune/README.md) or `REX-RUNE.md`. From Rune, only `rune` and `rune-accesskit-atspi-common` are vendored; its other crates and registry patches use its pinned git revision.
- [Fontique](vendor/fontique/REX-RUNE.md) is the pinned crates.io release. Its Linux catalog keeps installed families visible when fontconfig ranks another family first. Remove the path patch once the registry release used by Rune passes the root `installed_family_survives_prepend_first` test.
- [rune-accesskit-atspi-common](vendor/rune-accesskit-atspi-common/REX-RUNE.md) is Rune's internal AT-SPI crate at the pinned revision. It re-filters a clipping node's children when the node moves or resizes, so rows a scroll brings into view reach AT-SPI (#271). On a Rune bump, first run the five #271 tests on the new upstream adapter without the behavior patch. Drop the git-source override once they pass upstream; otherwise re-make the copy from Rune's `vendor/accesskit_atspi_common` and re-apply the change and its tests (`cargo test --locked --manifest-path vendor/rune-accesskit-atspi-common/Cargo.toml`).
- Do not mix unrelated edits into vendored code; changes that could go upstream should.
- Preserve upstream license files and attribution. When bumping a pinned revision, update `Cargo.toml`, the vendored copy and its README together, then re-run the tests above. Rex turns Rune's default features off and names the ones it uses, so compare upstream's default list too: a feature that becomes a default there (`x11` did) has to be added in `Cargo.toml` to keep what it carries.
- CI and release builds fetch the Ghostty archive and its Zig packages first, with retries, through `scripts/prefetch-ghostty.py` (checked by `scripts/test-prefetch-ghostty.py`), which reads the archive's URL and hash from the crate's `GHOSTTY.lock` by itself. CI caches the Zig packages. A build from a tag never restores that cache (`--fresh-cache`). After a bump of `ghostty-vt`, upload the new Zig packages as the docstring of `scripts/zig_packages.py` says.
- Remove a patch once upstream provides an equivalent.
- Regenerate rexrs types with `python3 codegen/generate.py` (from `vendor/rexrs`) rather than editing generated files by hand.
