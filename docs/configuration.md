# Configuration and settings

## Command-line options

```sh
rex-rune --new work
rex-rune --session work
rex-rune --endpoint https://my-host.example.ts.net --session work
rex-rune --endpoint ssh://me@my-host.example.ts.net --session work
rex-rune --session work --font 'JetBrainsMono Nerd Font' --font-size 15
rex-rune 'rex://session?host=ssh://me%40my-host.example.ts.net&session=session:01234567-89ab-cdef-0123-456789abcde1&tab=window:3'
```

| Option | Meaning |
| --- | --- |
| `--endpoint <URL>` | Override the active host with `unix:///absolute/path.sock`, `https://…`, `http://…`, `wss://…`, `ws://…` or `ssh://[user@]host[:port][/socket]` (see [Hosts](hosts.md)). This flag takes precedence over `REX_SERVER`. Without either override, Rex Rune uses the last active saved host, even with `--session` or `--new`. |
| `--session <LABEL\|ID>` | Select a session by exact label or ID. Missing or ambiguous names never pick an arbitrary session. |
| `--new <LABEL>` | Explicitly create a persistent session (conflicts with `--session`). Ordinary attachment never creates or destroys sessions. |
| `--block <ID>` | Initially focus this terminal block. |
| `-e, --exec <COMMAND> [ARGS]…` | Create a session on the active host whose terminal runs `COMMAND` with `ARGS` instead of an interactive shell, in the login environment of the host's shell. `-eCOMMAND`, `-e=COMMAND` and `--exec=COMMAND` work too. It must come last: every argument after it, `--` and words starting with `-` included, belongs to the command, so `--exec` cannot be combined with Rune's own flags (after `--`). The arguments must be valid UTF-8. Without `--hold` or `--keep-session`, Rex closes the terminal and its tab when the command exits, except a command that fails within about 250 ms, which Rex keeps open so its error can be read and keeps that window and session open. Closing the running tab or pane by hand before the command exits also leaves the disposable session empty. Rex Rune then closes that session automatically once its launched block is gone and the session has no blocks or windows left, through the normal close path; it closes only that empty, windowless session, so nothing is lost, and asks for no undo hold. A session made with `--new` is persistent, and a session with another tab, block or detached block is left open. The Rex Rune window stays open. Rex's own `--exec` and `--hold` terminal exit behavior was checked against Rex 1.0.2-snapshot.3043 (API 37) and an older snapshot that negotiates API 21; Rex Rune's auto-close path is covered by mock-server and headless UI tests. |
| `--dir <DIR>` | Create a session whose terminal starts in `DIR`. `DIR` names a folder on the server's machine; a relative `DIR` is taken from the folder Rex Rune was started in, and Rex starts in the home folder when `DIR` does not exist there. |
| `--title <TITLE>` | Create a session labelled `TITLE`, with `TITLE` as its first tab's name. With `--new`, `--new` names the session and `--title` the tab. Control characters become spaces and a title longer than 128 characters is cut short. Without `--title` the tab is named Shell, so it shows its program's terminal title. |
| `--hold` | With `--exec`, keep the terminal open after the command exits. Without `--exec` it does nothing, since a shell stays open anyway. |
| `--keep-session` | With `--exec`, keep the session after the command exits instead of closing it automatically when it has no blocks or windows left. Without `--exec` it does nothing. |
| `--app-id <APP>` | The app id (Wayland) or window class (X11) the window carries, instead of `dev.shuv.rex-rune`. One that is empty, has control characters or is longer than 255 bytes is ignored with a warning on stderr. macOS ignores it. |
| `--font <FAMILY>` | Override the saved terminal family for this launch. Fonts are resolved through the system's font list (fontconfig on Linux, Core Text on macOS); an unavailable primary family uses the platform's monospaced font (SF Mono, else Menlo, on macOS) or else bundled IBM Plex Mono, and reports it on stderr. |
| `--font-fallback <FAMILY>` | Override the saved fallback list for this launch. Repeat for an ordered list. System script/symbol fallbacks remain available. |
| `--font-size <PT>` | Override the saved terminal size (8–48 pt; default 9 pt off macOS, 12 pt on macOS, 12 logical px either way). |
| `--background-opacity <0.0..=1.0>` | Override the saved background opacity for this launch on Linux (0.0 fully transparent, 1.0 opaque; values outside the range are clamped). Changing Background opacity in Settings ends the override. |
| `--config <PATH>` | Use a separate workspace preferences file. |
| `--window-size <WxH>` | Override the saved startup size (default: the last non-maximized size, else `1440x900`); tiling compositors may override it. |
| `--check-update` | Verify the latest signed release manifest, print channel-specific upgrade guidance, and exit without starting the UI. |
| `URL` | Open a `rex://session` link: a session, or one of its tabs, on a saved host (see [Session links](session-links.md)). On Linux a Rex Rune window already open for the same settings file on the same display takes it; otherwise a new window opens. Conflicts with `--endpoint`, `--session`, `--block`, `--new`, `--exec`, `--dir`, `--title`, `--hold`, `--keep-session` and `--check-update`. A link Rex Rune cannot read exits with status 2 and says why, without repeating the link. |

On first run, the default host uses a nonblank `REX_SERVER` if set, otherwise
`unix://$XDG_RUNTIME_DIR/rex/server.sock` (or `unix:///run/user/<uid>/rex/server.sock`
when `XDG_RUNTIME_DIR` is unset). On macOS the socket is at
`unix://$HOME/Library/Application Support/rex/server.sock`.

When Rex Rune starts for the first time without a `workspace.json`, it opens like this:

- The sidebar is open and lists tabs by state ("By state").
- The toolbar only shows when the pointer rests at the top edge ("On hover").
- With the sidebar open, tabs are in the sidebar rather than the toolbar. When the toolbar shows them, for example with the sidebar closed, they share its whole width.
- Panes are Compact with 14 pt of padding, capping each terminal at 88 columns.
- The terminal font is 9 pt (12 pt on macOS).
- Header names fade on inactive panes and on every pane in an inactive window.
- Program icons in the active pane are in colour.
- Closing a tab, pane or session never asks first. Undo close can usually bring it back within a minute, though not for a tab in a session you haven't opened in this window or anything on a server too old to support it.
- Notices show at the bottom right.
- Desktop notifications and the automatic update check are off.

You can change each part in Settings. The first change you make in Settings saves all of it to `workspace.json`. An existing `workspace.json` keeps what it says, while the defaults named in the rest of this guide apply to any key it leaves out.

`--exec`, `--dir`, `--title`, `--hold` and `--keep-session` conflict with `--session` and `--block`.
Any of `--new`, `--exec`, `--dir` or `--title` creates exactly one session on
first connect, never again on a reconnect or a restart after an update, and
opens it instead of the saved session or multi-server workspace. A session made
by `--exec`, `--dir` or `--title` without `--new` is not remembered as the
host's session, so the next plain launch, and other windows, keep reopening the
one they would have. A session made by `--exec` without `--hold`,
`--keep-session` or `--new` is disposable: when its launched command exits and
the session has zero blocks and zero windows, Rex Rune closes that session once
through the normal close path; it closes only that empty, windowless session,
so nothing is lost, and it asks for no undo hold. It never closes a session on
a reconnect, and any remaining tab, block or detached block keeps it open. No
other session is auto-closed.

Without an endpoint override, a plain launch also restores the active host's
saved session. If there is no saved session, it selects the first listed session.
Rune's own developer flags go after `--` (for example `-- --snap out.png`).
`REX_FRAME_STATS=1` prints per-frame CPU percentiles.

## Files and preferences

Preferences are stored as JSON in `$XDG_CONFIG_HOME/rex-rune/workspace.json`
(default `~/.config/rex-rune/workspace.json`; on macOS
`~/Library/Application Support/rex-rune/workspace.json`). The file holds:

- saved hosts (label, endpoint, optional default shell and their other choices, an optional
  `session_directory` that new sessions on the host start their first terminal in, and an
  optional `icon` for the list by state: `laptop`, `monitor`, `server` or `cloud`,
  a hard drive otherwise). `pause_retries` is `true` on an `ssh://` host that connects only
  when you press Retry, for hardware keys that need a touch, and is omitted otherwise; see
  [Pause automatic retries](hosts.md#pause-automatic-retries);
- tab position (`vertical_tabs`, with `tabs_by_state` for By state; a client that predates
  By state reads that as Sidebar), the sections By state folds (`needs_you_folded`,
  `ready_folded`) or opens (`running_open`, `watching_open`), pane density (`pane_density`: `"compact"` or
  `"comfortable"`, the default), pane headers (`pane_header`: `"auto"`, the
  default, `"always"`, `"on_hover"` or `"hidden"`; an unknown value is Auto),
  horizontal pane padding (`pane_padding`: 0–32 pt, default 8 pt) and optional
  vertical padding (`interface.pane_padding_vertical`; absent follows the legacy
  horizontal value on all four sides);
- terminal font family (`font_family`), ordered fallback families
  (`font_fallbacks`), font size (`font_size`, in points; `font_size_unit` is
  `"pt"` once it is, and a size without it, saved off macOS by an older
  version in logical pixels, is converted once at launch by 72/96 to the
  nearest half point), the manual chrome palette (`chrome_theme`:
  a [built-in, custom or Ghostty palette ID](#themes), with `"midnight"` as the
  default and fallback), and the optional system appearance switch
  (`match_system_appearance`) and `light_chrome_theme` and `dark_chrome_theme`
  slots. The terminal theme
  (`terminal_theme`: `"follow_server"`,
  `"builtin_default"` for Rex's own colours, `"follow_chrome"`, or
  `"named:rex/<id>"` for a paired terminal theme, or `"named:<name>"` for a
  Ghostty theme's file name), the optional light and dark pair that follows the
  system (`match_system_terminal_theme`, written as `true` only when on, with
  `light_terminal_theme` and `dark_terminal_theme`, each one of the same values
  and written only once chosen; see [Themes](#themes)), whether you have picked a
  terminal theme yourself (`terminal_theme_chosen`) and whether this client has
  ever declared one (`terminal_theme_declared`);
- interface zoom (`ui_scale`), font smoothing (`interface.font_smoothing`:
  `"hinted"`, omitted at the default; see below), the
  animation style (`interface.animation`:
  `"snappy"`, `"natural"` or `"off"`, omitted at the default `"snappy"`), the
  background opacity (`interface.background_opacity`, 0.0 to 1.0, omitted at the
  default 1.0, and `interface.background_opacity_cells`, written as `true` only
  when on; see below), background blur (`interface.background_blur`, a whole
  percentage from 0 to 200, omitted at the default 0; see below), the corner notices appear in (`notice_position`),
  and the prompt cool-down (`prompt_cancel_cooldown`, on by default and omitted
  when on). Set it to `false` or turn off **Prompt cool-down** in Settings →
  Interface → Prompts to skip the 10-second per-host wait after cancelling a
  script prompt;
- whether this computer's Rex config also applies to sessions on other hosts
  (`local_rex_config`, off by default and omitted when off; see
  [Shortcuts](shortcuts.md#this-computers-rex-config-in-every-session));
- the activity and notification choices (`notifications`), the Activity popup's
  last view (`activity_view`: `"session"` or `"priority"`, the default, omitted
  when saved), the tabs muted (`muted_tabs`), highlighted (`highlighted_tabs`),
  snoozed (`snoozed_tabs`) or moved to Watching (`watched_tabs`) on this client, automatic update
  checks (`updates.check`, default `true`), automatic installation for eligible
  install.sh installs (`updates.install_automatically`, default `false`), the
  optional SSH agent socket (`ssh.agent`, omitted when System default), and
  whether agents may name sessions (`agent_session_naming`).

### Window state

What a launch puts back on screen is kept apart from the preferences, in
`$XDG_STATE_HOME/rex-rune/state.json` (default
`~/.local/state/rex-rune/state.json`; on macOS
`~/Library/Application Support/rex-rune/state.json`):

- the last host (`last_host`) and the last session on each host (`sessions`);
- the hosts folded in the sidebar (`collapsed_hosts`), whether the sidebar is
  open (`sidebar_open`) and its width (`sidebar_width`);
- the last non-maximized window size in points (`window_size`, saved after
  resizing settles for one second);
- the open multi-server workspace (`last_workspace`);
- when the last result came that you read in each pane (`results_read`, by host).

So `workspace.json` can be kept under version control: switching sessions or
hosts, folding a host, moving the sidebar and resizing the window leave it alone,
and it changes only when a preference or a saved list (hosts, pinned or muted
tabs, workspaces, recent paths) does. Deleting `state.json` only forgets where
you were.

With `--config <path>` the window state goes beside that file: `state.json` for a
file named `workspace.json`, otherwise `<name>.state.json` (`work.state.json` for
`work.json`). Leave it and the `.lock` files out of version control.

Versions before this one kept these values in `workspace.json`. They are read from
there until `state.json` exists, and the next time a preference is saved they are
written to `state.json` and then removed from `workspace.json`, once. An older
version started after that opens as on a first launch, with every preference kept.

Update check state and dismissed versions are stored in
`$XDG_STATE_HOME/rex-rune/update.json` (on macOS,
`~/Library/Application Support/rex-rune/update.json`). Use `--config <path>` to
keep a separate workspace. Shortcut overrides live in `shortcuts.json` and are
described in [Configuring shortcuts](shortcuts.md#configuring-shortcuts).

### Usage log

Rex Rune can tell your own [OpenTelemetry](https://opentelemetry.io) collector what you do in
it, so that you can see later what you use. It is off and sends nothing unless
`usage.json` beside `workspace.json` names the collector:

```json
{ "endpoint": "http://127.0.0.1:4318" }
```

Rex Rune reads the file when it starts and posts to `/v1/logs` there. The endpoint must be
`https`, or `http` on this computer. While the collector doesn't answer, the last 5000 events
wait in memory. An event never holds the name of a tab, a project or a machine, a path or any
text. An action or a model that you added to Rex yourself goes out under its name.

| Event | What it says |
| --- | --- |
| `rex_rune.start` | The app started |
| `rex_rune.action` | The `action`, and `how`: `key` for its shortcut, `command` for Enter in a list such as Commands, or `pointer` |
| `rex_rune.tab` | Another tab came on screen, and the one before was there for `duration_ms` |
| `rex_rune.question` | A pane left Answer Stack after `duration_ms`. `left` is `choice`, `reply`, `skip`, `back`, `tab`, `close` or, when it stopped waiting, `gone`. Also its number of `choices` and `pictures`, whether it had a `page`, how many `views` you changed, how many `comments` and `voice_notes` went along, and its place `at` `of` the round |
| `rex_rune.project` | A task started from the project browser: the `agent`, `model`, `effort`, how many `letters` you wrote, how many `voice_notes` went along, whether `another` came after it and how long the browser was open |
| `rex_rune.focus` | The window had the keyboard for `duration_ms` |

## Settings

Settings (the gear button in the toolbar, `Ctrl ,`, or Settings… in Commands) has
these pages:

- **Server**: facts last reported by the active host, running duration while
  connected, confirmed **Stop server…**, credential-free address copy and **Pair**
  beside an available Tailscale HTTPS address; [scope and
  evidence](parity-2026-11/M3.3-server-settings.md).
- **Interface**: chrome theme, zoom, font smoothing, rounded window corners, background
  opacity, background blur, app icon, toolbar visibility, pane density, pane headers, active-pane outline, header fading, animation style, sidebar, tab position, tab icon
  count, tab fill, close confirmation, download folder and notice corner.
- **Terminal**: font picker, style, size, Advanced font settings and ordered
  fallbacks, pane padding, theme, cursor, selection, sequence hints, each host's
  default shell, new tab working directory, generated titles and clipboard read
  permissions.
- **Shortcuts**, **Integrations** (Rex's skill and hooks for coding agents on this
  machine), **Notifications** (activity in tabs, desktop notifications, optional
  sounds and which program changes notify), **Remote Hosts** (saved hosts,
  shared host list, SSH agent picker on Linux/macOS and client label),
  **Updates**, **About** and **Experimental** (multi-server workspaces).

Search Settings lists matching pages and individual controls. Select a control
to scroll to it. A picker or confirmation leaves the page visible underneath.
Escape returns to Settings without accepting the change. In **Remote Hosts**,
**Add host…** is beside the Hosts heading, above the first saved host.

A host's name, endpoint and default shell can also be edited from its sidebar
header's right-click menu, from Edit host… in Commands, or from an offline
session's menu. Removing a host only stops this client connecting to it; its
sessions keep running on the server. A changed endpoint connects to that server as
a new host. How hosts are added is described in [Hosts and connections](hosts.md).

To change the order of hosts, drag a host's header in the sidebar (in By state its
icon in the footer, in Activity its row under **Machines**), or choose **Move up** or **Move down** in its
right-click menu. **Move host … up** and **Move host … down** in Commands move the
host on screen. Escape cancels a drag. Offline and shared hosts move like any
other. The order is that of `hosts` in `workspace.json`: it is saved on this
computer, never sent to a server or to Rex's shared host list, and reading that
list keeps it. Everything that lists hosts or steps through their sessions follows
it. While the sidebar's filter hides some hosts, a move passes only the hosts you
can see it pass, and the hidden ones keep their order among the rest. Other Rex
Rune windows that are already open keep showing their own order until they restart,
without undoing the saved one.

**About** shows the app icon, version, installation method, build commit and date,
and the selectable settings file path. For a connected host it also shows the
Rex server's version, the negotiated API revision and the range of revisions
the server supports. The server's version comes from one read-only
`server.version` request on each connection (its status arrives with the
session list). Nothing is attached,
created or changed, and a server that doesn't answer is shown as not reported
rather than guessed. **Copy version info** copies the client version, commit,
build date, build channel (`official` or `source`), OS and architecture,
and the server version and API revisions. **Copy debug info** adds the install
channel, display server, desktop, interface theme and zoom, terminal font, and for
each saved host its kind (Unix socket, HTTPS, SSH), connection state, API revision
and server version. Both are in Commands too, and neither contains a host name,
address, session name, client id or credential. Open the repository, this
version’s release notes, the MIT license or the issue tracker from the same page.
Source archives without Git show `unknown` for build metadata.

**Stop server…** in Settings → Server and Commands (`host.stop_server`, unbound
and local-only) is offered only over `unix://` or `ssh://`. **Stop server ends
every program in the server’s sessions**, disconnects other clients, and Rex Rune
will not start it again. The confirmation names the host and the last reported
session count, with **Cancel** as the default. It sends one `server.stop` without
`if_idle`; failures are shown and never retried, and ordinary reconnect only
attaches. **Running for** uses the reported start time and this client’s clock
(`now`, whole `m`, `h`, `d`), refreshes locally once a minute on this page only,
and disappears while disconnected or when the time is unusable. [Checks and
limits](parity-2026-11/M3.3-server-controls.md).

**Pair device…** in Commands (unbound by default) opens the same local-only dialog
as Server → Pair. It shows a black-on-white QR code and, under it, exactly what the
code holds: the sanitized, last-reported HTTPS address (a bare origin without its
trailing slash, as Rex for macOS's code is), only while that host is connected and
reports HTTPS available. The other device must be able to reach that address, for
example on the same Tailscale network; this is not a reachability check, token
exchange or server setting. Addresses over 213 bytes remain visible as text
without a code. The encoder and 1×/2× headless dialog captures are checked with
independent tools, not an actual phone or Rex accepting a host on another device.
[Verification and limits](parity-2026-11/M3.3-pair-device.md).

**Search Settings** finds pages and labelled settings by name, helper or section
(for example `padding` or `download folder`). Up/Down selects a result; Enter or a
click opens it, scrolling to and briefly marking a matching row. Typing on the
section list starts a search too. Back/Forward, `Alt Left/Right` and mouse
Back/Forward revisit Settings pages at their previous scroll positions; they do
not navigate the workspace behind the dialog. `Alt Left/Right` are fixed Settings
navigation keys while the dialog has focus, not remappable workspace actions.
Escape clears the active search before closing. The separate Shortcuts filter
still searches actions and key chords; Search Settings links to that page rather
than filtering its actions. Search and history start fresh each time Settings
opens.

**Prefer generated titles** (Settings → Terminal → Titles, local
`generated_titles`, default off including files written before the setting
existed) shows the foreground program and directory (`vim - ~/rex`) on unnamed
tabs and panes instead of shell-set titles. A program-set title still wins, and
user renames always win. It changes display only: no label, title, output,
ownership or layout change, and no server request. See [generated
titles](parity-2026-11/generated-titles.md).

## Interface

**Ask before closing** in Interface → Closing (`interface.close_confirm`) applies
to panes, tabs, sessions and floating layers, including Close other panes/tabs.
**Always** keeps the existing confirmations and still closes
a verified-empty session without asking. **Never** (`"never"`) closes the
captured target without asking. **If a program is running** (`"if_program"`) is
a best-effort check: a pane, tab or session closes without asking only when the
host is connected on API 33 or later and every pane the close ends is known from
the session's opened view, shows its own shell in the foreground, has had its
program status read and reports nothing working or waiting for you. Anything else,
a floating layer included, asks as **Always** does. Rex reports what runs in a pane
after the fact and has no close-only-if-idle request, so a program started just
before the close can still end with it; a close that skipped its question asks Rex
to hold it for 600 seconds (`undoable_for_secs`, the server's maximum) instead of
60, so **Undo close** in Commands brings it back for up to 10 minutes (leaving the
session frees held closes sooner). It is also bound to the connection it was checked
on, and asks for a session this connection has not attached. Uncached tabs and
close actions returned by a server still require confirmation when offered. Closes without undo are
permanent. Closing the app leaves server programs running. The default is
omitted from the settings file, and unknown values fall back to **Always**.

**Undo Close time limit**, in the same card (`interface.undo_close`), says how
long Rex keeps a closed pane, tab or session, with its programs still running,
for **Undo close** in Commands: **Off** (`"off"`), **30 seconds** (`"30s"`),
**1 minute** (the default, left out of the settings file), **2 minutes** (`"2m"`)
or **5 minutes** (`"5m"`). An unknown value reads as 1 minute. With **Off**,
closed programs end right away and Undo close is unavailable unless Rex may
still hold an earlier close. Choosing the time needs Rex Server API 33 or later
(Rex 1.0.2-preview.1 or newer), which is sent `undoable_for_secs`; an API 20 to
32 server holds a close for its own minute unless the limit is **Off**, when
nothing asks it to hold the close. A close that skipped its question under **If
a program is running** is held for 10 minutes whatever this limit, because Undo
close is what makes skipping the question safe.

After any of these closes a card stays for five seconds. Escape or **Undo** on it brings
the pane, tab or session back with its programs still running, also when the screen has
moved on to another host. One undo takes back everything that Close other tabs or Close
other panes closed. Once you type in a terminal, Escape goes to it again and only the
button works. A close that Rex doesn't hold gets no card, as with the limit **Off** or in
a session that this window never opened.

**App icon** in Settings → Interface offers Rex, Bright, Twilight, Vibe, Shell
and Spookie. Rex, the icon of the official Rex app, is the default. The choice
changes the artwork in About, first launch and empty panes immediately. New
windows request the same artwork. Rex Rune saves the name in lowercase under
`interface.app_icon` and omits that field when you choose Rex.

On Linux, choosing an icon also updates the standard per-user Rex Rune
launcher and saves the chosen SVG in the user's scalable `hicolor` icons.
It changes only the launcher's main `Icon` entry. Unmarked per-user
launchers are updated in place, while per-user symlinks, custom icon names
and launches with `--app-id`, `--config` or `REX_CONFIG_DIR` are left alone.
On a package install whose launcher lives in `$XDG_DATA_DIRS`, a saved
non-default icon creates a marked per-user override from the system
launcher, refreshed when you change icons and at startup so package updates
stay visible. Choosing Rex removes that marked override, so the package's own
icon shows. KDE Plasma is notified to reload its icon
theme through `org.kde.KIconLoader.iconChanged(0)`. Some desktops cache
icons or use the launcher for the taskbar and window switcher. If an update
replaces a per-user launcher, select the same icon again to reapply it.

**Animation style** in **Settings → Interface → Animation** controls pane zoom,
restore, sidebar movement, popovers, highlights and the floating toolbar.
**Snappy** responds quickly. **Natural** eases in more gradually. **Off** stops
movement and keeps brief fades.
The desktop's reduced-motion preference takes priority. The pane moves with
its text, border and controls while the terminal takes its final size once, and
terminal output appears as soon as it arrives. When you switch tabs within a
session, the highlight moves between tabs in the toolbar or sidebar, including
pinned toolbar tabs. Settings and new controls fade in place. Cursor blinking
has its own setting under **Terminal**.

Settings stores this choice locally as `interface.animation` (`"snappy"`,
`"natural"` or `"off"`). The default, **Snappy**, is omitted when saving and
used for missing or unknown values.

**Toolbar visibility** in Interface settings (`interface.toolbar`) offers **Always
show** (`"always"`, the default and fallback for unknown values), **Show on
hover** (`"on_hover"`) and **Hidden** (`"hidden"`). The latter two give the
toolbar's 52 pt row to the terminal area. Show on hover floats it after resting on
the top 8 pt for 80 ms and hides it 320 ms after leaving; floating never moves or
resizes terminal content. **Reveal toolbar** (`Ctrl Alt Shift T`,
`client.toolbar.toggle`, also in Commands and searchable Shortcuts) pins it over
the terminals until run again, without saving or changing server layout. It cannot
be invoked remotely. Downloads and pending-sequence chips float when the toolbar
is absent, with the same narrow-window priority as before. Settings (`Ctrl ,`) and
Commands (`Ctrl Shift P`, including Close app) remain keyboard recovery paths;
close a panel with Escape first. Your window manager's configured Move and Close
keys still work with no titlebar visible. Bindings remain removable/rebindable.
[M2.7 scope and checks](plans/m2.7-toolbar-visibility.md).

**Hide toolbar buttons** in Interface → Toolbar removes the sidebar toggle,
session selector, Commands, New tab and Settings buttons. Tabs, their scroll
arrows, status chips, drag space and the window's own buttons stay available.
The experimental workspace menu keeps its own button when available. Use
Commands or your shortcuts to run the same actions. This applies whenever the
toolbar is visible, including on hover and in the macOS title row. The switch
is off by default and is saved locally as `interface.hide_toolbar_buttons: true`
only when on.

**Settings → Interface → Appearance → Font smoothing** chooses how the window's
text is drawn, in the chrome and in every terminal:

- **Default** is Rune's own rendering for the platform.
- **Hinted** fits the heights of each letter to whole pixels and places letters
  on whole pixels, as Chromium draws text on Linux. Fonts drawn with hinting in
  mind (Input, for one) keep sharp stems this way, at fractional display scales
  such as 150% above all.

A change is drawn at once in the open window, with no restart. Only how glyphs
are drawn changes: the terminal grid, its sizes and what a server is told stay
as they were. Another open window keeps its rendering until it is reopened. Rex
saves `interface.font_smoothing: "hinted"` locally only for Hinted; a missing
value, or one this version does not know, is Default.

Rune's own `--font-smoothing <mode>` flag (after `--`, for example
`rex-rune -- --font-smoothing hinted`) still takes precedence at launch without
replacing the saved choice, until Font smoothing is chosen in Settings, which
is then what the window draws; the row says so while the flag applies. A launch
with any of Rune's flags takes no `rex://` session links from later launches,
so prefer the setting to the flag.

On macOS, Default follows the system's font smoothing preference
(`AppleFontSmoothing`), also after a switch to Hinted and back. A launch with
`--font-smoothing` is the exception: Rune stops reading that preference for the
whole run, so Default chosen in Settings during it draws smoothed text even
where the preference turns smoothing off. Launch again without the flag to have
the preference followed.

On Linux, **Settings → Interface → Appearance → Rounded window corners**
uses a continuous 12 pt curve on all four corners of a floating window, so
the window agrees with the rounded panes inside it. The corners stay square
when the window is maximized, full screen or reported as tiled by the window
manager, as sway reports its tiles. A tiling compositor that does not report
tiling gets rounded tiles. The desktop has to show what is
behind the corners: every Wayland compositor does. On X11 the corners are
rounded only while a compositing manager runs (Rex asks again each time the
window comes forward) and only with a graphics driver that offers a
transparent X11 surface; otherwise the window stays square in its own colour.
The switch is off by default and is not offered on macOS, which
shapes its own windows. Rex saves `interface.rounded_window_corners: true`
locally only when you turn it on.

On Linux, **Settings → Interface → Appearance → Background opacity** lets the
desktop show through the window's background, as Ghostty's
`background-opacity` does: 100% (opaque, the default) down to 0% in 5% steps,
and any value from 0.0 to 1.0 in `interface.background_opacity`. The toolbar's
empty space, the sidebar and each pane's background take it; text, the cursor,
selections, buttons, popups, dialogs and floating layers stay opaque. Cells a
program gives a background colour stay opaque too unless **Background opacity
for coloured cells** is on (Ghostty's `background-opacity-cells`, saved as
`interface.background_opacity_cells: true`); inverse video always stays opaque.
It needs the same transparent window as rounded corners: on X11 without a
compositing manager, or with a driver that offers no transparent surface, the
background is drawn opaque and the saved value is kept. Nothing about it is
sent to the server, and the terminal theme this client declares is unchanged.
`--background-opacity` overrides the saved value for one launch.

On Linux, **Background blur** (after **Background opacity for coloured cells**,
shown while Background opacity is below 100%) asks the desktop to blur what is
behind the window, so text in a window underneath does not show through sharply.
Wayland's blur protocols (`ext-background-effect-v1` and KDE's `org_kde_kwin_blur`)
carry the window's shape and nothing else, so on Linux the setting is a switch and
the desktop sets the strength. Turning it on saves
`interface.background_blur: 100`; turning it off removes the key. The value is a
percentage from 0 to 200, the range of the official Rex client for macOS, and any
value above 0 reads as on; a hand-edited 150 is kept until you use the switch.
Where the desktop offers no blur the switch is dimmed with the reason, the saved
value is kept and the background stays see-through. While the setting is off Rex
asks for nothing, so a desktop that blurs translucent windows by its own rules
keeps doing so. Blur follows the window's rounded corners. Nothing about it is
sent to the server. `RUNE_SYSTEM_MATERIAL=off` in the environment also stops the
request.

| Desktop | What happens |
| --- | --- |
| KDE Plasma (Wayland) | Blurs on request. Strength and noise are KDE's: System Settings → Desktop Effects → Blur. If that effect is off, the switch is dimmed. Checked on KWin 6.8.4. |
| Hyprland 0.56 and later | Blurs on request with `decoration.blur` from your Hyprland config. Hyprland also blurs translucent windows that ask for nothing, so with the setting off Rex is still blurred unless a rule says otherwise: `hl.window_rule({ match = { class = "^dev\\.shuv\\.rex-rune$" }, no_blur = true })`. That rule also stops the blur Rex asks for. With `decoration.blur.enabled` off nothing is blurred, though the switch stays available. Hyprland marks every window tiled, so Rex's window is square there. Checked on Hyprland 0.57.2. |
| labwc, sway, X11 | No blur protocol: the switch is dimmed. Checked on labwc 0.20.3. |
| GNOME 51 and later, niri 26.04 and later, COSMIC 1.11 and later | Offer the protocol, so the switch should work. Not checked yet. |

**Window buttons** on Linux follow the desktop's button layout; there is no setting
in Rex. The toolbar ends in Close alone by default. Where the desktop's Settings
portal answers GNOME's `org.gnome.desktop.wm.preferences` `button-layout` (GNOME
Tweaks' Titlebar Buttons, or `gsettings set org.gnome.desktop.wm.preferences
button-layout 'appmenu:minimize,maximize,close'`), the toolbar draws the buttons it
names at the end it names, on X11 and Wayland, and follows a change without a
restart. A button the window system rules out is left out, so a tiling compositor
keeps Close alone. KDE Plasma's own layout is not read. The buttons belong to the
toolbar: with the toolbar hidden they are hidden too, and Close app stays in
Commands. A double click on the toolbar's empty space maximizes or restores the
window. [Decision, checks and limits](window-buttons.md).

In Interface settings, **Pane density → Compact** removes borders, shadows,
rounded corners, gaps and outer margins from tiled panes and hides headers
unless Pane headers says otherwise. Floating panes keep a rim and shadow.
Drag a separator to resize a split or double-click it to request equal halves.
Reconnect controls float over a
pane that has no header. Pane actions remain on right-click or `Ctrl Shift Space`;
per-pane activity words and progress bars sit in the header, so they show only
where there is one, and tab activity remains. **Comfortable** is the default and
keeps pane cards. A single, unzoomed pane stays edge to edge in either mode, unless
Pane headers is Always; in Comfortable it has its header row across the top (8 pt
down while the toolbar is hidden or shown on hover, clear of the edge that reveals
it).

**Active pane outline** in Interface offers Auto (the existing density-following
default), On and Off. Auto outlines Comfortable cards and keeps an outline on
floating panes in both densities. On also outlines the focused Compact pane
in a split. A single edge-to-edge tiled pane has no outline. This changes only chrome, never terminal colours or opacity. Saved as
`interface.highlight_active_pane`: absent/null for Auto, `true` for On, `false`
for Off. Padding controls in Terminal edit one axis without changing the other;
their first use pins vertical padding so subsequent horizontal edits are
independent. Old files keep their uniform-padding semantics until then. Only
already-owned panes report changed sizes; preferences never claim ownership or
change the server's splits. See [partial M2.7 scope and
evidence](parity-2026-11/M2.7-panes.md).

**Fade inactive pane headers** and **Fade headers in inactive windows** in
Interface → Panes are both off by default. The first fades names and available
buttons on panes without the keyboard; the second fades them on every pane while
the native window is unfocused. They combine without extra dimming and apply only
where a header is already visible. Losing window focus always quiets the
buttons and removes the focus outline. With fading off, the name and program
icon keep their usual colours. Hover restores the name and available icons.
Disabled icons keep their existing cue. Activity words, progress, exceptions, the
Zoomed chip and terminal content are unchanged. Saved as
`interface.fade_inactive_pane_headers` and
`interface.fade_pane_headers_in_inactive_window`; no server request is sent by
either preference. Native focus-in still has the existing visible-pane ownership
behavior. See [header-fading checks and
limits](parity-2026-11/M2.7-header-fading.md).

**Fade inactive panes** and **Focus follows mouse**, in the same card, are off by
default too. Fade inactive panes dims the terminal of every pane except the
focused pane of the tab on screen, with a veil of the terminal's own background
colour (40% on a dark background, 8% on a light one), and fades that pane's
header name and available buttons the way header fading does. It is drawn over
the terminal, never into it: no colour the terminal draws changes, nothing is
resized, and the veil appears and leaves at once. Activity words, progress and
exceptions stay at full strength. A tab's only pane and a pane zoomed over the
whole tab never fade. Focus follows mouse focuses a pane once the pointer has
moved into it and stayed there for 120 ms, with the same request as a click on
it. It does nothing while a mouse button is held, while a popup, dialog or
script prompt is open, in copy mode, while the find bar is open, in a window
without focus, for touch, or for a pane that only appeared under a resting
pointer (after a tab switch, a split or a close): keyboard focus moves stay
where they were put until the pointer crosses into another pane. Saved as
`interface.fade_inactive_panes` and `interface.focus_follows_mouse`, each
written only when on. See [pane fading and focus follows mouse decisions and
limits](parity-2026-11/M2.7-pane-fade-focus.md).

A pane header shows its program icon, name and activity. Click **Zoomed** to
restore the other panes. The focused pane shows Split right, Split down,
Float pane, Zoom or Restore, and Close. On a floating pane, the same button
returns the pane to tiles. Float is dimmed on the last tiled pane so other
panes can return beside it. Hover another header to show its buttons without
moving the name or terminal. Below 224 pt the header omits the floating
action. Below 200 pt it keeps Zoom and Close. The pane menu still offers
split and floating actions. Zoom is dimmed when there is only one
pane, as is Close in a dedicated header on the last pane of a session.
The pane menu and Commands still offer Close. The usual **Ask before closing**
preference applies.

**Pane headers** (`pane_header`) has four choices.

- **Auto** (`"auto"`, default) shows headers in Comfortable density and omits
  them in Compact. A lone tiled pane in a connected workspace slot at least
  480 pt wide shares the slot header. Its split buttons, activity, progress
  and Retry remain available. **Close pane** ends the pane, while **Close slot**
  leaves the server's panes running. Narrower slots keep the separate row.
- **Always** (`"always"`) gives each pane a header in either density.
- **On hover** (`"on_hover"`) floats a header over the top edge without
  moving the grid. A tap near the top reaches the terminal first, then
  reveals the headers. Tap a visible header's name to hide them. Dragging to
  select text does not reveal a header.
- **Hidden** (`"hidden"`) hides headers.

**Reveal pane headers** in Commands (`client.pane_headers.toggle`) temporarily
shows all the buttons and floats any missing headers. Run it again to undo it.
On hover and Hidden also offer this in the pane menu. A narrow pane keeps
Zoom and Close in place by moving Retry below the header while input is paused.
During copy mode, the header also shows **Copy** when space allows. A narrow toolbar uses **Copy V**, **Copy L**
and **Copy B** for character, line and block selections.

The program icon uses the same mapping and cached metadata as the tab. It
appears before the name at 13 pt in a 15 pt slot with an 8 pt gap. It follows
Show tab icons (`interface.tab_icon_count`, where 0 hides it) and Use colour for
tab icons, and fades with the name where header fading is on, coming back under
the pointer. A header too narrow to hold it beside its name and the buttons, the
activity word, the `Zoomed` chip and the reconnecting strip it draws keeps its name
and buttons instead, so the glyph never pushes Close out of its pane or Retry over
the buttons. Header rows are 26 pt on workspace tiles and 28 pt on single-server
and floating panes. Showing or hiding the icon leaves the grid unchanged. See [checks and captures](parity-2026-11/pane-header-icon.md).

In Interface → Sidebar and tabs, **Tab position → Sidebar** lists each session's tabs under
it in the sidebar, with their program icon, label and activity word, and takes the
tab strip out of the toolbar while the sidebar is open unless **Keep tabs in toolbar**
(`interface.keep_tabs_in_toolbar`, off by default and omitted when `false`) is turned on;
closing the sidebar always brings the strip back without changing the setting. Choosing
Sidebar opens the sidebar. Clicking a tab selects its session and window, and Commands and the keyboard
shortcuts then act on it as usual. To list the tabs of sessions this client hasn't
attached, it reads their layouts with read-only `session.view` requests, one at a
time, for expanded hosts while the sidebar shows tabs; it never attaches them or
opens their terminals, and a failed read is retried after 1, 5 and then every 30
seconds. **Top** keeps tabs in the toolbar.

**Tab position → By state** opens the sidebar and lists every terminal of every
connected machine under **Pinned**, **Needs you**, **Ready**, **Running**,
**Watching** or **Snoozed**. Background tabs follow the same rules. Empty
sections disappear. **Running** and **Watching** start folded to one line each
with a count. Rex remembers if you open them. The current tab stays visible.

**Needs you** holds agents with an open question, even if they or their
subagents are still working. The oldest question comes first. An agent that
asks again after an answer goes to the end. Errors and bells come after the
questions. A request for a permission or a sign-in goes to **Needs you** too.
When an agent asks something, a pinned tab stays under **Pinned**. An amber dot
marks it there. Answer Stack goes through all open questions from the top of the
sidebar to the bottom, so **Pinned** comes first, then **Needs you**.

**Pinned** puts tasks with an open question or error first, then stopped ones
and then tasks still running or only waiting for something outside. Paused work
and finished tasks, even once read, count as stopped. Each of the three keeps
its pinned order. A yellow dot after the name marks the first two. Hover it to
see "Needs you", "New result" or "Not running". Muted tabs get no dot.

**Ready** puts results you haven't read yet, paused work and tabs whose activity
is muted first, then results you've read and shells where nothing runs. Each
part has the newest first. A dot marks a new result until you open that tab. A
result you just opened stays among the new ones until another tab is on screen.
If something still runs beside a result you've read, the tab goes to **Running**
or **Watching** instead. Rex Rune remembers which results you read across
restarts, so one that arrived while it was closed shows as new.

**Tools** sits right after **Ready**, with **Running**, **Watching** and
**Snoozed** at the bottom. When the list is too long for the window, those
bottom sections stay in sight if they fit. Running and Watching stay put only
while the bottom sections are no taller than half the list. Otherwise they
scroll with the rest. A tab's helpers always stay under it. A tab whose agent is
done counts as running while one of its helpers still works. When a helper waits
for you, the tab and all its helpers move to **Needs you**. The waiting helper
shows right under the tab with an amber dot and the first line of its question,
even while the others are folded. Once you answer, the tab goes back to its own
section with its helpers.

A brief gap between jobs keeps a terminal in Running for two seconds.
The icon on the right identifies the machine. Hover for its name. In Running,
the list hides a program's leading dot spinner so the title stays still.
Use **Commands → Move to Background** to move the current tab to the
machine’s background session. **Move back** brings it out again.
**Highlight in the sidebar** in the rename form marks the tab’s row. **Find a terminal**
(`session.switch`, Ctrl K or Cmd K) matches a terminal's
name, machine or message, and from two characters on also the lines its terminal
shows. At the top of the list, Recent holds up to five terminals you last looked
at, newest first, without the one on screen or duplicates below. It starts empty
on each launch and keeps matching recent terminals on top while you search. The
first nine rows are numbered, so while the search field is empty, press 1 to 9 to
open that terminal or Enter for the one you saw last. Ctrl 1 to 9 or Cmd 1 to 9
opens a numbered row at any time, including during a search when digits go into
the field.

In **By state**, right-click a ready tab or one with a question and
choose **1h**, **2h**, **4h**, **8h** or **Tomorrow 09:00** (local time). For a
day, a week or **Until new activity**, hover over the tab and click its clock.
**Commands → Snooze tab…** opens the full list for the current tab. The timer
survives a restart. **Until new activity** brings the tab back when Rex reports
work or a new result. Plain terminal output leaves it snoozed. When you snooze a
question, that same question doesn't come back before the chosen time. A new
question, an error or an unseen bell from the tab or one of its helpers always
ends either snooze early unless you've muted the alert.

**Snoozed** starts open at the bottom of the sidebar. While it's folded, the
heading shows how many tabs are inside. The second line shows
when the tab will wake. Click **Wake now** to bring it back without switching
tabs. If you fold the section, you can still find the tab with **Find a
terminal**.

The tab menu and **Commands** also offer **Wake now**.
Snoozing leaves the tab open and keeps your notification settings.

An agent moves to **Watching** on its own when it finishes its turn and is
only waiting for something like a chat message or a check on a pull request.
If all that's left running is a dev server, the tab goes to **Ready**.
To move a running tab to **Watching** yourself, right-click it and choose
**Move to Watching** or use **Commands → Move to Watching**. **Move out of
Watching** brings it back. Pinned tabs stay under **Pinned**.

A question or an error moves a tab from **Running** or **Watching** to
**Needs you**. A new result moves it to **Ready**. Once you answer the
question or read the result, the tab goes back if something is still running.

Click a server icon at the bottom of By state to open its projects. It
turns red when offline. Hover for its name. In any layout, **Open project**
(Ctrl Shift O or Cmd Shift O on macOS) searches projects only, by name or
owner, on connected servers offering `project_agent`. Open running agents
from the sidebar or **Find a terminal**. Enter starts a new agent in the
selected project, even if one is already there.
Tab moves to the task. Enter starts there too, Shift Enter adds a line and
Ctrl Enter (Cmd Enter) starts in the background and leaves the field ready.

One line under the task has the server, model and effort. Tab reaches each
and Enter opens it. The model button stands for the agent too, shows its
icon and lists models for installed Codex, Claude Code and Antigravity
agents. Type to search by model or agent. Up and Down move. Left and Right
switch agents while the search is empty. Enter picks and Escape closes.
The effort list shows only what that model takes. A model without effort
levels has no effort button. From the search or the task, Alt S, Alt A,
Alt M and Alt L step to the next server, agent, model and effort without
opening a list. On macOS, use Ctrl S, Ctrl G, Ctrl M and Ctrl L. Add Shift
to go back. The server names models and efforts, so new ones appear without
updating Rex Rune. Older servers offer agents without a model choice.

The client asks each connected server for its project list when it offers
the action. Opening the browser refreshes the lists in view over a short-lived
connection so typing and launches can continue. If a refresh fails, you
can keep using the last list until that server disconnects.

While you write a task, the client asks the server over that same kind of
short-lived connection to get the project ready so it starts faster. The
new tab opens at once. Any checkout the server makes runs in the tab.

If a server offers **No project**, click it below the project list or
press Up from the first project with an empty search. Press Enter to start.
New agents start in the server's work directory without creating a checkout
or branch.

Set `project_host` in `workspace.json` to a saved host label to choose the
default for new projects. When unset, it follows the active host. Each
project remembers the server you last used, while every new task starts on
Claude Code with the server's default model and effort. If that server
doesn't have Claude Code, the chooser falls back to Codex and then
Antigravity. Picking another agent, model or effort counts only for that
task, though an unfinished draft keeps its choices after a restart. If you
pick a model before typing anything, it carries over when you switch to
another project. Opening the chooser from a server icon keeps that server
selected. If a server is unavailable, the task waits for you to choose
another one.

Choose a server marked **Will clone** to start your agent on a server
that doesn't have the project yet. Your project stays selected even if you
opened the list from a server icon. The new tab shows Git's progress. If
the clone fails, press Enter there to try again. In the `project_agent`
list reply, the server with the checkout maps each `owner/repo` to its
HTTPS or SSH clone address in `origins`. The chosen server must return
`clone: true`. We pass the address as `origin` in the `start` call.

Set `voice_notes: true` in the `project_agent` list reply if your action
accepts `op: "voice_note"` with a recording ID in `note` and base64-encoded
MP3 data in `data`. We send long recordings in parts, in order, with the
same ID and expect the file's `path` on the server in every reply.

The chooser saves unfinished tasks when you change projects, close it or quit.
Draft text and launch choices stay in `workspace.json.projects/history.json`
beside your settings. The five most recent unpinned projects appear below
your pins. The pin beside the project name saves its full `owner/repo`
in `pinned_projects`, shared across hosts.

**Commands → Show activity in sidebar** (`client.sidebar.activity.toggle`) swaps
the list for **Activity**, with one row per reporting pane from cached status and
no extra polling. Click the eye beside **+** to go back. Your choice is
remembered (`interface.sidebar_activity`, omitted when `false`). The filter menu
groups the rows by **Priority** (`Needs you`, `Error`, `Done`, `Working`,
`Idle`; default) or **Session** (`interface.activity_grouping`, omitted when
`priority`), picks a machine and ends with **Show Idle Tabs**
(`interface.hide_idle_activity`, omitted when `false`). Press Space there to
toggle a row without closing the menu. Clicking an **Activity** row selects its tab and,
when the target split is not already focused, sends one `session.focus_block`
request followed by one confirming view read (`session.attach` when already
attached, or read-only `session.view`), pausing keyboard input and paste until
the server confirms focus on the split.

The machine filter and **Show Idle Tabs** change **Activity** only. The list by
state always shows every connected machine and every tab, so
`interface.hide_idle_tabs` has no effect there. **Find a terminal** searches
everything in both views. You can also set up [search by topic](#search-by-topic) to find terminals by what they are about.

Closing the sidebar brings back the toolbar tabs and session search. Commands
offers **List tabs by state**, **List tabs by session** and **Show activity in sidebar** / **Show all tabs in sidebar**. By state saves `vertical_tabs: true` and `tabs_by_state: true`,
so older clients show Sidebar. The second key is absent for Top and Sidebar.
See [behavior and checks](parity-2026-11/terminals-by-state.md).

**Wrap tab navigation** in Settings → Interface → Sidebar and tabs is off by
default (`interface.wrap_tab_navigation`, omitted from `workspace.json` when off).
When on, Next tab (`client.tab.next`) goes from the last tab to the first, and
Previous tab (`client.tab.previous`) goes from the first tab to the last. Both
stay within the current session and do nothing when it has fewer than two tabs.
Next tab across sessions (`client.tab.next_global`) is unchanged.

**Number tabs** in Interface → Sidebar and tabs is off by default
(`interface.tab_numbers`; the key is written only while it is `true`). When on,
each tab shows its position before its icons, in the toolbar and in sidebar tab
rows. It is the number `client.tab.goto` takes, counting from 1 in the session's
tab order, so a tab that moves takes the number of its new place. Sidebar rows
keep one column for the session's widest number, so icons and names stay in line
past nine tabs; with **Tabs fill available space** a pill's floor includes the
number. Local chrome only: no terminal is resized and nothing is sent.

**Show tab icons** in Interface → Sidebar and tabs saves a count from 0 to 5
(`interface.tab_icon_count`, default 1), with a small live preview. Zero removes
icons and their spacing; additional icons show distinct existing program glyphs
from cached pane metadata, focused pane first, then server pane order. Toolbar and
sidebar tabs share the choice, and a pane header draws its own pane's one glyph
while the count is above zero. **Use colour for tab icons** chooses Always, Active
pane (only its first representative glyph in the tab on screen), Active tab, or
Never. The local `interface.tab_icon_color` defaults to `"never"`, including
absent and unknown values; other stored values are `"always"`, `"active_pane"` and
`"active_tab"`. Only existing glyphs are tinted by default; labels, status and terminal
output stay unchanged. **Full-colour tab icons** (`interface.tab_icon_tiles`,
off by default and omitted when `false`) swaps coloured icons from tinted
monochrome glyphs to each program's full-colour tile (matching session tiles in
the sidebar and switcher) whenever **Use colour for tab icons** applies. Always
colours every header's icon; Active pane and Active tab colour it only while its
pane has the keyboard. The inert active/inactive preview uses the same renderer. Shell-theme styling is not built yet. See [count
checks](parity-2026-11/M2.8-tab-icons.md) and [colour checks and
limits](parity-2026-11/M2.8-tab-icon-colours.md).

**Tabs fill available space** in Interface → Sidebar and tabs is off by default
(`interface.tabs_fill_available_space`). When enabled, toolbar tabs share the
available track width, retaining overflow scrolling and at least 48 pt of window
drag space. Sidebar rows keep their layout; the saved choice applies whenever tabs
return to the toolbar. See [partial M2.8 checks and
limits](parity-2026-11/M2.8-tab-fill.md).

## Themes

Settings → Interface → Appearance offers **35 dark and 15 light** built-in chrome palettes:
**S2Code Dark** (`s2-dark`), the four classics (Midnight, Rosé Pine, Rosé Pine Moon
and Gruvbox Dark), all four Catppuccin flavours and 41 Rex macOS palettes. Search
by name, ID, appearance (`dark` or `light`), or source (`desktop`, `custom` or `ghostty`).
The swatches show the canvas and accent. The
[built-in catalogue](../src/chrome_theme/catalog.rs) lists each chrome ID,
terminal ID and display name in that order. Midnight is the default.
Choosing a palette applies it immediately. Each built-in pairs with a terminal
theme whose background is the chrome's ground. Until you pick a terminal theme yourself,
choosing a palette for the active appearance moves the terminal theme from Follow server to **Follow
chrome**, which declares the palette's paired theme to the server as below; a
terminal theme you picked is left alone.

**Match system appearance** is off by default. Turn it on to choose separate
**Light theme** and **Dark theme** palettes. The first time, your current theme
is copied into the matching slot; the defaults are Merino Light and Midnight.
The app switches to the corresponding slot when the operating system changes
appearance, including the paired terminal colours if you use **Follow chrome**.
Turning the switch off returns to your manual **Theme** without forgetting either slot.

**Custom themes.** Put files in `themes/` beside your `workspace.json`, usually
`~/.config/rex-rune/themes/` on Linux. `REX_CONFIG_DIR` changes the default
configuration folder; `--config <path>` uses the `themes/` folder beside that
specific settings file. Reopen the picker after adding files; an edit to the
theme in use shows by itself (see **Live reload** below). The picker shows a
desktop theme first where there is one, then custom files, and installed Ghostty
themes last. Ghostty files listed in the **Ghostty** group do not need to be
copied to the custom folder.

For example, save `after-hours.toml`:

```toml
name = "After Hours"
appearance = "dark"
ground = "#161d28"
ink = "#e6ebf2"
accent = "#97baff"

[terminal]
cursor = "#97baff"
palette.4 = "#97baff"
```

- `.toml` supports quoted strings, `#` comments, and optional `[terminal]`
  colours. Set `ansi = ["#000000", "#ff8080"]` (which can span several lines)
  or use indexed `palette.0 = "#000000"` entries.
- `.json` uses the same chrome keys and an optional `"terminal"` object. That
  object can contain `"ansi": ["#000000", "#ff8080"]` or
  `"palette": {"4": "#97baff"}`. Indexed entries take precedence over the array.
- Ghostty `key = value` files, including extensionless files, `.ghostty` and
  `.conf`, derive chrome from their existing terminal colours.
- `.itermcolors` reads iTerm2 XML plists with RGB background, foreground, cursor,
  selection and ANSI colours.

The chrome keys are optional. `appearance` is `light` or `dark`; without it,
the background determines the appearance. In addition to `ground`, `ink` and
`accent`, you can set `card`, `sidebar`, `popover`, `muted`, `accent2`, `live`,
`warning`, `danger`, `on_accent`, `terminal_selection`, `border_subtle`,
`border_strong` and `surface_raised`. Unset colours are derived in OKLab,
and chrome colours are adjusted as needed for contrast. The optional terminal
keys are `background`, `foreground`, `cursor`, `cursor_text`,
`selection_background`, `selection_foreground`, `ansi` and `palette`. The
paired terminal keeps its supplied colours; a custom file without terminal
background or foreground uses the derived `ground` and `ink`.

A custom file is saved as `custom:<filename-stem>` (for example,
`custom:after-hours`) and uses `name` as its label if supplied. If two readable
themes have the same stem, the first filename in sort order wins. Invalid
files and files over 256 KiB are skipped; symlinks to readable regular files
are allowed. A direct Ghostty choice is saved as `ghostty:<filename>`.
Missing imports fall back to Midnight without erasing the saved ID.

**Live reload.** While a custom, Ghostty or desktop theme is the one being drawn, an
edit to its file shows in the window without a restart or reopening the picker. A
change in `themes/` shows at once if the folder existed when the app started. Any
other theme file is read again once a second. An edit to the target of a file in
`themes/` that links elsewhere applies when you reopen the picker. With **Follow chrome**, the new terminal colours are declared
to every connected server in the same step. If the file is missing, unreadable, too
large or holds no colours, as it can be for a moment while it is being replaced, the
window keeps the colours it had and takes the new ones when a readable file is back.
Nothing is read while a built-in theme is drawn, and only a change in `themes/` is
read while the window is not on screen (hidden, minimised, or fully covered where the
system reports it); any other file is read as soon as the window shows again. The
themes of the other appearance slots are read once they are drawn. A file that is new
still needs the picker reopened to be listed. A Ghostty file named directly as the terminal theme (`named:<filename>`)
is read when it is chosen and at launch, not live.

**Desktop theme.** On Linux, where the desktop keeps its current colours in a Ghostty
file, the picker lists it first under **Desktop**. It is saved as `desktop:<name>`
(`desktop:Omarchy`), and Rex Rune follows the desktop's theme changes through the
live reload above. Omarchy is the only desktop known so far, at
`~/.local/state/omarchy/current/theme/ghostty.conf`. The chrome is derived from the
file's terminal colours like any Ghostty theme, so its accent comes from the theme's
blue and can differ from the desktop's own accent.

A new install (no settings file yet) on such a desktop starts with the desktop theme,
or with a theme of its name in `themes/` such as `omarchy.toml` if there is one,
in the manual, light and dark slots and with **Follow chrome** for terminals, so its
colours are declared to servers as they are after choosing a palette in the picker.
None of that is a choice, so it creates no settings file, and neither does a server
taking the colours: the first thing you change in Settings saves it all, with the note
that a theme was declared, which is what lets **Follow server** reset terminals later.
Settings that already exist are never changed; choose the theme under **Desktop** to
follow it. On another computer, or once the file is gone, a saved `desktop:<name>`
draws Midnight and stays saved.

Terminal themes (Settings → Terminal → Theme). **Follow server**, the default,
declares nothing and shows whatever colours the server has, as long as this client
has never declared a theme. **Rex default colours**, **Follow chrome** (the chrome
palette's paired theme), any of the 50 built-ins, or a Ghostty theme file can
be declared. To pin a built-in independently of the chrome, use `named:rex/<id>`,
for example `named:rex/catppuccin_latte` or `named:rex/merino-light`. The ID is
the chrome ID except for `rose_pine`, `rose_pine_moon` and `gruvbox_dark`, whose
terminal IDs use hyphens instead of underscores. Themes are sent to the server
with Rex's `set_theme`, which the server applies to panes this client owns or
nobody owns; while another client owns a pane, the server keeps that client's
colours and applies ours when this client takes the pane. New tabs and splits are
created with the theme. Both pickers read Ghostty themes from
`$XDG_CONFIG_HOME/ghostty/themes` (default `~/.config/ghostty/themes`), then
`$GHOSTTY_RESOURCES_DIR/themes`, then `ghostty/themes` under each
`$XDG_DATA_DIRS` entry, and on macOS also from `/Applications/Ghostty.app`.
The first readable theme with a name wins. Selection and cursor-text
colours from a theme are drawn by this client. Rex keeps this client's last theme
for each pane across launches and applies it whenever this client owns the pane,
so once this client has declared any theme (remembered as
`terminal_theme_declared`, never cleared automatically), Follow server sends one
empty `set_theme`, Rex's own colours, to each pane this client owns or nobody owns:
once per pane per connection, when its stream starts, when this client takes it,
and again after a reconnect. A server without `set_theme` is reported once and the
choice is kept for other hosts.

**Light and dark terminal themes.** To switch terminal themes with the system
apart from the interface, choose **Match system appearance** in the Theme list
(under **System**). The card then shows a **Light theme** and a **Dark theme**,
each chosen from the same list: **Follow server**, **Rex default colours**,
**Follow chrome**, a built-in or a Ghostty theme file. When the operating system
changes appearance, the theme of the new appearance is declared to every
connected server, once, whether or not the interface matches the system and
whatever palette it draws. A theme chosen for the appearance in effect is
declared at once; one chosen for the other appearance is saved and declared when
the system switches to it. Until you choose a slot it uses the theme you had, so
turning the pair on changes no colours. Choosing any other Theme goes back to one
theme and keeps both slots for the next time.

A slot set to **Follow chrome** declares the pair of the palette drawn in that
appearance, and follows a palette you choose and the [live reload](#themes) of a
custom, Ghostty or desktop theme file while it is the slot in effect; a slot
that names a theme is not changed by either. A slot set to **Follow server**
resets panes to Rex's colours under the rule above. A named Ghostty file is read
when it is chosen, at launch and each time the system switches to its slot. If
the file cannot be read then, a notice says so, terminals show the server's
colours, and the slot keeps its choice. At launch nothing is declared until the
system has reported its appearance, so terminals never flash the other
appearance's theme; a desktop that states no preference uses the light slot, as
the interface does. On Linux that report is the desktop's own answer (the
Settings portal's, or what stands in for a desktop without one): the window may
draw before a slow portal has answered, and terminals then keep the server's
colours for that moment instead of being declared a dark theme first. The same
holds for **Follow chrome** while Interface → **Match system appearance** is on.

In `workspace.json` the pair is `match_system_terminal_theme` (`true` when on,
omitted otherwise) with `light_terminal_theme` and `dark_terminal_theme`, which
take the values of `terminal_theme` and are written only once chosen:

```json
{
  "terminal_theme": "named:rex/midnight",
  "match_system_terminal_theme": true,
  "light_terminal_theme": "named:rex/merino-light",
  "dark_terminal_theme": "named:Catppuccin Mocha"
}
```

`terminal_theme` stays the one theme used while the pair is off, and what a slot
without a key declares, so a file from before the pair existed behaves as it did
and an older Rex Rune reading a newer file uses `terminal_theme`. A slot holding
a value this version does not know, or anything that is not text, reads as not
chosen, and `match_system_terminal_theme` holding anything but `true` reads as
off; neither stops the file from loading, and a save that does not change that
key leaves it as it was.

Under the same **Colours** card, **Keep program
backgrounds** (`terminal.keep_program_background`, off by default) keeps a
pane's own OSC 11 default background instead of substituting the chrome or
declared theme's background.

## Terminal display, selection and fonts

Headed cards include steady typography, cursor and selection previews. Cursor
style chooses Block, Bar or Underline as the local default; explicit program
requests win unless **Force style** is on. **Blink speed** is Off by default;
Slow, Normal and Fast blink the cursor of the pane with the keyboard once every
1.6, 1.2 or 0.8 seconds (half on, half off), and Custom adds a **Blink cycle**
field of 400 to 10,000 ms. The cursor is drawn at once when you type, when it
moves and when its row changes. A program that asks for a steady cursor
(DECSCUSR 2, 4 or 6) keeps it unless **Force style** is on. Hollow cursors, copy
mode's cursor and hidden cursors never blink, and nothing blinks in an unfocused
or covered window or while the system asks for reduced motion. Rex saves `terminal.cursor_blink`
(`slow`, `normal`, `fast` or `custom`) only when it is not Off, and
`terminal.cursor_blink_ms` only when it is not 1200. **Scroll speed** (Settings → Terminal → Scrolling,
`terminal.scroll_multiplier`, default 1 and omitted at the default) scales terminal
mouse-wheel and touchpad scrolling from 0.25× to 5×. On every platform a notched
mouse wheel moves 3 lines per notch at 1×, independent of font size and OS wheel-line
settings; precise touchpad deltas keep scaling with the cell height and interface
zoom and follow the multiplier. Local history, copy mode, alternate-screen arrow
scrolling and mouse-report forwarding all use it, and mouse-report or alternate-screen
forwarding caps each wheel event at 8 lines. On Linux, Shift+wheel stays
local and scrolls vertically; macOS converts Shift+wheel to horizontal before Rune
receives it. Fractional remainders stay within one destination, and whole notches after
fractional high-resolution ticks are recovered. Sidebar, Settings and popup scrolling
keep Rune's own wheel step.

**Max width** (Settings → Terminal → Reading width, `terminal.max_columns`, Off by
default and omitted when Off, 40 to 240 columns in steps of 4, starting at 100) draws
a wider pane's terminal as a centred column of that many columns. A narrower pane is
unchanged. The program is resized to the column, so other clients see that size while
this one has the focus. A wider size from another client takes the room that the pane
has. The margins still select, scroll and take focus. **Full width** in a pane's menu
or in Commands (`pane.full_width`) lifts the limit for that pane until the app closes.

**Copy on
selection** and **Primary selection** work as described in [Terminal, search,
selection and clipboard](terminal.md#selection-and-local-history); both default off.
**Shift+middle-click paste** (`terminal.shift_middle_click_paste`, off by default and
saved only when on) appears under Primary selection while that is on, and lets
Shift+middle-click paste the primary selection into a program that tracks the
mouse. Turning Primary selection off disables it but keeps the choice.
**Clipboard read access** (Settings → Terminal → Permissions,
`terminal.clipboard_read`, default `"deny"` and omitted from `workspace.json` at
the default; other values `"ask"` and `"allow"`, with unknown values falling
back to `"deny"`) controls whether live programs in the focused, owned terminal
pane may read the clipboard over OSC 52 ([Clipboard
(OSC 52)](terminal.md#clipboard-osc-52)). Selection
foreground/background each offer Theme, Cell foreground and Cell background; equal
cell-derived colours use the cell's other colour for legibility. Rounded corners
are opt-in, preserving existing square selections. **Show key sequence hints**
controls both toolbar and floating chips without changing key dispatch. On macOS,
**Option key** chooses whether Option, or only the left or right one, acts as Alt
or types characters ([Shortcuts on
macOS](shortcuts.md#shortcuts-on-macos)). These preferences are saved under
`terminal`; existing top-level font keys and the default-off `generated_titles`
preference are unchanged.
Nothing changes ordinary output colours, server layout or ownership. The
settings-file path is in About. See [M2.5 evidence and
limits](parity-2026-11/M2.5.md).

**Fonts:** in Terminal settings, **Terminal font → Choose…** opens an anchored
searchable picker, with **Monospaced | All fonts**, a current check and a sample of
the highlighted requested face (missing glyphs can fall back). List rows keep the
UI font; the selected-family sample requests that family's face, so opening the
picker does not load every installed font. The catalog of installed families
(fontconfig's on Linux, Core Text's on macOS) is read once per launch, on a thread
of its own; without fontconfig on Linux the bundled families remain available.
Monospaced excludes proportional and mixed-spacing families; installed dual-width
CJK families count as fixed-pitch. **Font weight** lists the weights the family
terminals are drawn in has (every hundred where the platform does not list
them). **Advanced font settings** has line height (−20% to +100%), character
spacing (−3 to +12 points, or −30% to +100%), **Italic** for ordinary text,
**Bold weight**, program bold/italic rendering, and an ordered fallback list with
Add, Move up/down and Remove. Bold weight is Automatic or one of the family's
weights: Automatic draws text a program marks bold 300 heavier than ordinary
text, at the family's nearest heavier weight (the heavier of two equally near),
and asks for the 300 more itself where the family has nothing heavier. Fallback
fonts use the same weights where they have them. Switch between **pt**
and **%** beside the spacing value. Tab switches between monospaced and all
families while the picker is open. The subpage participates in Settings search
and Back/Forward history. A family, fallback, size, weight, line height or
spacing change is drawn at once in every terminal of the window, without
reopening the client; another open window keeps its fonts until it is reopened.
The initial family is `JetBrainsMono Nerd Font`. An unavailable family uses SF
Mono, else Menlo, on macOS and bundled
IBM Plex Mono on Linux, keeping the saved choice for when it is installed. Missing glyphs come from the named fallbacks in order,
then bundled IBM Plex Mono, then the bundled Symbols Nerd Font, then automatic
system fallbacks for other scripts and symbols; an empty fallback list uses only
the latter three. The symbols font draws Powerline and Nerd Font icons in a prompt
when the terminal font has none; its wide icons (a folder, say) extend into the
next cell, as in a Nerd Font, so prompts leave a space after them, and Powerline
separators are a little shorter than the row. The launch font stack resolves only
the families you name. Font files are memory-mapped rather than
copied. Linux discovery of the automatic fallbacks includes fontconfig's fonts.
Fallback faces supply missing glyphs
without changing the primary font's grid metrics; install a suitable CJK font,
such as Noto Sans CJK, for Chinese, Japanese and Korean. `--font` and
`--font-fallback` take precedence over saved family choices at launch without
replacing them, until a family is chosen or the fallback list is changed in
Settings, which is then what the window draws; remove those flags from launchers
when you want Settings to control the family from the start. Help under the card
names a launch override and the stand-in for a family that isn't installed.
Family, style and metric preferences apply live to the grid, previews, sprites,
cursor, selection, find and mouse coordinates; only owned panes send new sizes,
with no ownership claim or split-layout change. Defaults preserve the existing
metrics and output. New values live under `terminal.font`; `font_family`,
`font_size` and `font_fallbacks` stay top-level. `terminal.font.style` still holds
`regular`, `italic`, `bold` or `bold_italic` and means what it did; a weight other
than Regular (400) or Bold (700) is saved beside it as `terminal.font.weight`, and
a chosen bold weight as `terminal.font.bold_weight`. Both keys are written only
when set, and an older client reading the file keeps the style. See [M2.6 checks and
limits](parity-2026-11/M2.6.md) and [font weights and live font
changes](parity-2026-11/font-weights.md).

A host's default shell (empty means the server user's login shell) is used for
every new session, tab and split this client creates on that host. Pane splits
always start in the source pane's shell directory on that server: a split uses
the focused pane, or the pane named by its menu. The client asks the server for
the shell's process directory, so no OSC 7 or local path lookup is needed; a
foreground editor's directory is not used. If the read is unavailable or takes
over one second, creation uses the server's default directory. Rex falls back to
its home directory if the inherited directory no longer exists. New sessions keep
their existing default.

**New tab working directory** (Settings → Terminal → Tabs,
`terminal.new_tab_cwd`) chooses where new tabs created from `client.tab.new`,
Commands, the toolbar `+` button, slot menus and tab menus start:

- **Inherit focused pane** (`"inherit"`, the default and omitted from
  `workspace.json`): inherits the source pane's shell directory on the server, as
  pane splits do.
- **Home directory (~)** (`"home"`): omits `cwd` from `session.new_window` so the
  server starts the new tab in the server user's home directory on both local
  and remote hosts.
- **Custom directory** (`"custom"`): starts in the absolute path saved under
  `terminal.new_tab_cwd_path` on the tab's host (edited in the **Custom
  directory** field). Rex Server does not expand `~/…` in `options.cwd`, and
  Rex Rune never expands `~` against the local `$HOME` (choose **Home directory
  (~)** for the server user's home directory). A blank or whitespace-only path
  omits `cwd` so the server starts in its home directory, and Rex falls back to
  its home directory if the path does not exist on that host.

A `client.tab.new` keybinding can also pass `{"cwd": "/path/on/host"}` in
`shortcuts.json` to override the setting for that shortcut (using an absolute
path on that host, since Rex Server does not expand `~/…` there).

## Integrations, notifications and sounds

Settings → Integrations installs, updates or removes Rex's skill and session hooks
for Claude Code, Codex, OpenCode, Pi, Antigravity and OMP on this machine with the
local `rex skill` command. Antigravity (`agy`) needs Rex 1.1.0-preview.1 or newer;
an older `rex` does not list it in `rex skill status`, so its row is not shown and
the other agents work as before. Antigravity writes its skill to the shared
`~/.agents/skills/rex` directory used by Codex, OpenCode, Pi and OMP (OMP through
Pi), and its session-start hook to `~/.gemini/config/hooks.json`; Rex reports its
unsupported UserPromptSubmit hook as skipped, which the preview omits. OMP does not
have a Rex session hook. `rex skill` has no OMP agent yet, so until it does, OMP's
row changes Pi's skill: installing or removing it for one does the same for the
other. Each agent's row shows its state as a chip
(Installed, Update available, Not installed, Not found, Conflict or Unreadable)
beside the actions that state allows, and a skill several agents share is noted
once under the list. **Check again** refreshes the list. Every change is
previewed with a dry run first, showing the operations, paths and agents
affected by that shared skill. "Let agents name sessions" is passed to
every setup explicitly.

Settings → Notifications holds the activity-in-tabs switch, per-kind desktop
notification switches, the mute rules and optional sounds. If the sound check
fails, **Unavailable** appears and **Play** is disabled. The sounds switch stays
usable. Reopen Notifications to check again. The desktop-service section checks
the platform's notification service on page open and offers **Send test
notification**. See [notification quality](parity-2026-11/M3.4-notification-quality.md).
On macOS it reports the bundle and permission state in macOS's own words; see
[the M11 record](parity-2026-11/M11-macos-notifications.md). Optional sounds are
described in [sounds](parity-2026-11/M3.4-sounds.md).

## Activity

Open **Show activity…** from Commands or click the toolbar's activity chip when
it is visible. Choose **Show activity by priority…** or **Show activity by
session…**, or press Tab while filtering the list, to switch views without
losing the filter or selected tab. The plain command and chip use the remembered
view. Filter by tab, session, host or state, then choose a row to show that tab.
Opening the list does not mark tabs seen; muted tabs are omitted.

An age such as `4m` measures a state this client watched begin. **`reported 4m`**
means the baseline report arrived four minutes ago, not that the state began
then. The state may be older. Unknown ages are omitted; only visible activity views
refresh their elapsed labels, and those ages pause while the computer sleeps.
See [elapsed-time meaning](parity-2026-11/M3.2-elapsed-time.md).

The chip counts known, unmuted, out-of-sight tabs that need you or have errors.
**An absent chip is not an all-clear:** muted or hidden activity and events this
client never received remain unknown or undisplayed. Read failures and coverage
in progress appear in the list. Sidebar and switcher session rows show their
most pressing activity word. See [view ordering](parity-2026-11/M3.2-activity-by-session.md),
[chip display rules](parity-2026-11/M3.2-activity-chip.md),
[background coverage](parity-2026-11/M3.2-status-sweep.md) and
[session words](parity-2026-11/M3.2-session-words.md).

### Search by topic

Find a terminal (Ctrl K in By state) searches names and terminal text. With search by topic on, it also shows terminals under Related that fit your search by what they are about. It is off and runs nothing unless `topic-search.json` beside `workspace.json` names a command:

```json
{ "command": ["my-topic-search"] }
```

`command` is a program with its arguments, started directly without a shell. It can be `ssh` to another machine. Rex Rune reads `topic-search.json` when it starts. To turn it off, remove the file and restart Rex Rune.

We don't include a search program or a service. You write or pick the command yourself. Every search sends it the titles of all open terminals and the last message of each. What it does with your terminal names and messages is up to that command.

From three letters on, once you stop typing for 150 ms, we send the command one line of JSON on standard input:

```json
{"search":"plan for snow","terminals":[{"id":"…","blocks":["…"],"title":"Cabin","repo":"home/cabin","machine":"laptop","message":"The roof is ordered."}]}
```

`blocks` holds the Rex block IDs of the panes. `message` is the last message Rex Rune knows and may be missing.

The command answers with JSON on standard output:

```json
{"terminals":[{"id":"…","score":0.8,"reason":"Get the cabin ready for winter."}],"note":"…"}
```

Return `id` unchanged. `score` is any number. Higher is better and we show the best five. `reason` is optional. We show it on the second line of the row with the words of the search marked. `note` is optional too. It adds one short line under the list, such as a limit that was reached.

Rex Rune runs one search command at a time. A newer search stops the one before. We stop a run after 5 seconds. If the command fails, the list says "Topic search failed." and the rest of the search keeps working. Errors go to Rex Rune's standard error.

### Answer Stack

Press Ctrl Shift J (Shift Cmd J on macOS) or the chip to answer everything under Needs you,
on every connected host. It starts with the tab on screen if that one waits. Answer Stack fills the window with one waiting pane at a time. It
shows the pictures of the choices, the [page](#pages) or the live terminal. If the pane asks a
question, the question, its choices and the reply stand below. An answer or a skip shows the next one. A skipped pane keeps its number and comes
back after the last. When nothing waits anymore, you are back where you were.

| Key | What it does |
| --- | --- |
| 1 to 4 | Send that choice |
| Any letter | Start a reply. Enter sends it and Shift Enter adds a line |
| Tab / Shift Tab | Skip to the next pane / go back to the one before |
| Ctrl Enter (Cmd Enter on macOS) | Type in the terminal, and go back to the question |
| Ctrl R (Cmd R on macOS) | Cycle through the choice pictures, the page and the terminal |
| Ctrl K (Cmd K on macOS) | [Comment](#pages) on what you click next in a picture or the page |
| Ctrl Shift M | Record a [voice note](#voice-notes), and end it. Linux only |
| Ctrl Shift Enter (Shift Cmd Enter on macOS) | Open the pane's tab |
| Esc | Close Answer Stack and keep what you typed |

A program that waits on something else, such as a permission dialog, shows its terminal alone
and gets every key, also Tab and Esc. There Ctrl Shift J skips, Ctrl Shift K goes back and
Shift Esc closes.

When choices have pictures, Answer Stack shows each one whole in the middle, as large as fits.
Press the right or left arrow or click a picture to open it by itself at up to its own size. It shows whole if that is
large enough. A picture that would stay small, like a long web page or a phone screenshot in a
low window, fills the width instead and scrolls with the wheel or Up and Down. The left and
right arrows switch pictures. Press Esc to go back to all of them. If the question also has a
page, the pictures show first. Ctrl R, or Cmd R on macOS, goes on to the page and then to the
terminal. The next question's pictures load ahead.

In Answer Stack, click a picture shown alone to comment at that spot. With several pictures, click one to enlarge it. To comment directly, press Ctrl K (Cmd K on macOS) or click the header's speech bubble, then click any picture. Esc cancels. Enter saves your comment. Click its numbered pin to reopen it. We append comments with file paths and pixel coordinates to replies and choices (1 to 4). Press Enter with an empty reply to send comments alone.

A pane takes no key in its first 0.3 seconds, so a key meant for one never answers the next.
Answer Stack shows a pane at the size its own tab gave it. It draws a very wide one in smaller
type and never resizes the program.

### Voice notes

On Linux, press Space in an empty reply or comment in Answer Stack to start recording. You don't need to hold it down. Once you've typed something, Space types a space. You can also press Ctrl Shift M or click the microphone beside your reply or in a picture or page comment. We record with FFmpeg using the default PulseAudio input.

Press Space, Enter or Ctrl Shift M to stop and keep the recording. Recording continues when you switch windows. Esc discards it. Click the duration to remove it. You can type too. Pressing 1 to 4 while recording stops and sends the note with your choice.

Space only records when you see a microphone. Otherwise it still scrolls a web page in the question.

We upload the MP3 to the machine your agent runs on. The recording stays there.

By default, only Codex with Astra and Antigravity (`agy`) with a Gemini model (Neon or Helium) accept voice notes. They listen directly to the recording.

For other agents, put `voice.json` beside `workspace.json` and restart Rex Rune.

```json
{ "note": "This is my voice note. Run my-transcriber on the file, then follow it." }
```

We add your note after the path to the MP3. Use it to tell your agent how to transcribe the recording.

You can set `recorder` to the name or path of a program that Rex Rune starts in place of `ffmpeg` with the same arguments. A script can mute your music first. Rex Rune stops the process it started, so your script must end with `exec ffmpeg "$@"`. The recording goes through standard output, so send the output of all other commands to `/dev/null`. We read the microphone level from FFmpeg's standard error, so don't redirect it. The `note` key is still required.

```json
{
  "note": "This is my voice note. Run my-transcriber on the file, then follow it.",
  "recorder": "my-recorder"
}
```

Press Ctrl Shift M in an agent's terminal to record a voice note. Recording continues when you switch tabs, windows or apps. Press Ctrl Shift M again in any Rex Rune tab to stop and send the note to the original agent. Esc only cancels in the original tab. If we can't send the note, we keep it until you send it to another agent or close the notice.

While you record, a small pill sits on the line you type in and shows a red dot, a live microphone wave and the time. If we can't find the agent's prompt, the pill sits at the bottom of the pane. It stays at the bottom of the window when you switch tabs. The wave moves smoothly and adjusts to how loud you speak. After 6 seconds with no sound at the start or no level updates, the pill turns amber and says "We can’t hear you. Check your microphone." If recording fails, we show a notice that stays until you close it or record again. Answer Stack and Open project show the same live microphone level beside the field.

In **Open project** on Linux, press Space in the empty task field to
record. You can also press the voice note shortcut (Ctrl Shift M by
default) from anywhere in the dialog or click the microphone, even after
you've typed part of the task. Stopping the recording starts the agent
right away with your voice note and any text you typed. Space, Enter,
the shortcut and the microphone button all stop it. Esc discards the
recording. We send each MP3 with the same instructions as in Answer
Stack. If the agent can't start, the recording stays with the project so
you can press Enter to try again. Switching to another project stops the
recording and keeps it with the first project without starting an agent.
Closing the dialog keeps unsent recordings too. Restarting Rex Rune
clears them.

Restarting clears unsent recordings from memory but keeps written comments.

### New task

On Linux, press Ctrl Alt M or click the round microphone in the bottom right corner of the window. A card opens over the dimmed window and starts listening right away, so you can speak or type. Press Enter, click Send or press Ctrl Alt M again to send. Shift Enter makes a new line and Esc discards everything. A click beside the card does nothing. If you press Ctrl Alt M again before you've said or typed anything, the card closes and Open project opens instead.

The first letter you type ends the recording. If you had already said something, the recording stays and goes along with your text, shown with its length and a × to remove it. Click the microphone button there to record again and replace it.

You can also add PNG, JPEG or WebP pictures by pasting with Ctrl V (or Ctrl Shift V) in the field or dropping files onto the card. Each picture appears as a small thumbnail below the text with a × to remove it. Pasting a picture keeps the recording going, so you can talk about a screenshot. Copied text still pastes as text and ends the recording just like typing. Pictures go along with your text and recording, though you can send a picture on its own too.

You don't choose a project. Your own command gets the task, works out where it belongs and starts the agents. If you want, you can choose the server and the agent along with its model and effort, picking from Claude Code, Codex or Antigravity. It starts on "Auto server", which leaves the server to your command. For the agent, it starts on Claude Code at the server's default model and effort. Any change counts for that one task. Press Tab to open the list of servers and Tab again for the agents. Use the arrow keys to move in them and Enter to pick a row. The lists come from the connected servers that offer projects, the same ones as in Open project. Without one of those servers, the lists don't show.

When the sidebar is in By state, the task shows up under Needs you, Ready, Running or Watching like any other task. In the other views it appears as a normal terminal.

New task is on only if `drop.json` beside `workspace.json` names your command. Rex Rune reads the file when it starts. Without it, there is no microphone in the corner and the shortcut opens Open project.

```json
{ "command": ["/usr/bin/my-task"] }
```

We start the command directly without a shell and pass one more argument, a folder. The folder always holds `task.json`. If you spoke, it holds `note.mp3` too. Any pictures go in an `images` folder inside it, named `1.png`, `2.jpg` and so on in the order you added them. Your command should return quickly with exit code 0 once it has the task and do the slow work afterwards. If it fails, we keep the task and clicking the microphone sends it again. After you send a task, we show the notice "Got your note. Sorting it out…". It goes away after 90 seconds or as soon as a program in a new tab's terminal reports the `rex-rune/voice` status record with any value.

```json
{
  "text": "Fix the retry loop in the upload worker",
  "agent": "claude",
  "model": "sonnet",
  "effort": "high",
  "changed": true,
  "server": "devbox"
}
```

Each field in `task.json` is left out when there is nothing to say.

- `text` is what you typed.
- `agent` is `claude`, `codex` or `agy`.
- `model` and `effort` are the IDs named by the server's `project_agent` list.
- `changed` is `true` if you changed the agent, model or effort yourself, so your command can tell your choice from our default.
- `server` is the server's name in Rex Rune, left out with Auto server.

Tasks go into `~/.local/state/rex-rune/drops`, one folder each. We don't delete them after sending.

The iPhone app's bridge uses the same `drop.json` on a server. There the folder holds only the recording, as `note.m4a`, without a `task.json`. Like every voice note, recording needs Linux and FFmpeg. It also uses the `recorder` set in `voice.json`.

### Questions

When an agent asks a question, the tab's row under Needs you shows it. So does the pane's row
in Activity and the session's row while the toolbar has the tabs. Press the row to go to its
terminal. The speech bubble that shows while the pointer is on a row under Needs you opens the
question in [Answer Stack](#answer-stack). So does Ctrl Shift J once the tab is on screen.
After an answer the next waiting pane shows. A question never opens by itself.

Only a coding agent running in the foreground of its pane can ask with a question card: Claude
Code, Codex, OpenCode, Pi, Antigravity (`agy`) and OMP. A shell runs whatever is typed into it
and can show text someone else wrote, so an answer sent there could run as a command. If
anything else reports a question, such as a shell or a script, Rex Rune shows the pane under
Needs you with its terminal alone so you answer there. The same goes for an agent inside an
`ssh` connection started in a pane, because `ssh` is the program in the foreground. Add that
machine as a [host](hosts.md) in Rex Rune to get question cards for agents on it. The iPhone
app and [voice notes](#voice-notes) follow the same rule and go only to an agent.

Right before it sends an answer, Rex Rune checks that the agent in the pane still asks the same
question and is waiting for input. An agent that only runs one task and has no prompt, like
`codex exec`, gets no answer because the shell behind it would run the text. Instead, you get a
notice that nothing was sent. On Windows and older Rex servers, Rex Rune can't tell whether a
program is waiting for input, so it sends the answer anyway. If the connection drops on the
way, a notice says that the answer may not have arrived. Rex Rune never sends it again by
itself, so check the terminal. It says the same when the agent still asks ten seconds after
your answer. An agent that is working can take longer, so Rex Rune waits until it stops.

An agent asks from one of its hooks with OSC 7501 status records of its pane. Because an agent
reads its hook's normal output, the hook has to write the records directly to `/dev/tty`.
Choose any `<id>` that isn't empty.

| Record | State | Holds |
| --- | --- | --- |
| `<id>` | `blocked`, kind `question` | The question in `msg` |
| `<id>/why` | `idle` | The reason in `msg` |
| `<id>/1` to `<id>/4` | `idle` | A choice's label in `title` and, if it has one, the absolute path of its picture in `msg` |
| `<id>/page` | `idle` | The absolute path of a [web page](#pages) in `msg` |

Report the question last, so its choices are there when it shows. The answer arrives in the
pane as one paste with Enter, such as `1. Staging`. Run in an agent's hook, this asks which
way to go.

```sh
b64() { printf %s "$1" | base64 | tr -d '\n'; }
printf '\033]7501;state=idle:id=deploy/1:title=%s\033\\' "$(b64 Staging)" >/dev/tty
printf '\033]7501;state=idle:id=deploy/2:title=%s\033\\' "$(b64 Production)" >/dev/tty
printf '\033]7501;state=blocked:kind=question:id=deploy:msg=%s\033\\' "$(b64 'Deploy where?')" >/dev/tty
```

Pictures can be PNG, JPEG or WebP files of up to 8 MiB on the agent's host. A choice whose
picture can't be read shows its label alone. All text shows as plain text. A pane with a
second blocked record shows only its terminal, because its dialog could take the typed answer.

### Pages

A question can bring a web page, such as a report or a prototype to click through. Answer
Stack shows the page where the terminal would be, with the question and its choices below. You
can click, scroll, select and type in the page. What you type goes to the reply unless you
click into a field of the page.

| Key | What it does |
| --- | --- |
| 1 to 4 | Send that choice with your comments |
| Any letter | Start a reply, as without a page |
| Ctrl K (Cmd K on macOS) | Comment on the selected text, or else on what is under the pointer. Otherwise it comments on what you click next, as the speech bubble in the header does. Esc cancels |
| PageUp / PageDown | Scroll the page. While the reply is empty the arrows, Home and End do too, and so does Space unless it [records](#voice-notes) |
| Tab / Shift Tab | Next / previous pane that waits |
| Ctrl R (Cmd R on macOS) | Show the terminal, then the pictures if there are any, and the page again as you left it |
| Esc | Leave the field you type in, or else close Answer Stack |

A page that no question names opens with a Ctrl click (Cmd click on macOS) on its path in a
terminal, which can be a [short one](#short-paths). There Ctrl R loads it again, and Esc
closes it.

Your comments go out behind your answer in the same message. Until then Rex Rune keeps them in `workspace.json`, so a restart loses none. It drops
them when the question is gone.

Rex Rune reads the page from the program's host through Rex, so nothing is uploaded. The
page can load images, styles, fonts, scripts and pages in a frame from its own folder and
the folders in it, except hidden ones. A file doesn't load if it's a symbolic link or in a
subfolder that is one, so copy it into the page's folder. The page file itself can be a
symbolic link. Each file can be up to 8 MiB. Everything else is refused, the internet
included. Scripts can't fetch files, not even from the page's own folder. So data has to be
in the page itself or in a script file it loads. A page in a frame can't read the outer
page, be read by it or store anything. Web links open in your browser and mail links in your
mail app. They open only when you click them, one link per click. Links for other apps do
nothing.

Rex Rune draws the page with Chrome, Chromium, Edge or Brave, so one of them has to be
installed where Rex Rune runs. With `chrome-headless-shell` in your `PATH` it takes that one,
which needs about half the memory. The browser has no window. It starts with an empty
profile, which is deleted when the browser ends.

So that the page is there when you open Answer Stack, the browser starts when a question
names one and keeps it ready for 15 minutes. That takes about 210 MB with
`chrome-headless-shell` and 400 MB with Chrome. While you go through Answer Stack, the page
after the current one loads ahead and the last ones stay as you left them. The browser ends
when no page is ready or open.

### Short paths

Ctrl click (Cmd click on macOS) in a terminal opens short file paths as well as full paths. Hold
Ctrl over one to see the whole path in a tooltip before you click. On macOS, only `.html` and
`.htm` web pages open this way. Other files open on Linux only.

| Text in the terminal | Where it leads |
| --- | --- |
| `~/report.html` | The home folder on the pane's machine |
| `docs/report.html`, `../notes.md`, `src/main.rs:12`, `Write(docs/report.html)` | The folder the pane's program is in now |
| `report.html`, `shot.png` | The same folder. Without a slash, only web pages, pictures, videos, sound and PDFs are links |

A path from the program's folder needs a file extension because most words with a slash aren't
files. If it touches the edge of the pane, it isn't a link when it could have started on the
row above or when text continues on the next row. It could be part of a longer path.

An agent can work in a different folder from where it started. Then a path it prints can lead
to the wrong place, so check the tooltip.
