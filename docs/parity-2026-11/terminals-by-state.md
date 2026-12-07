# Terminals by state

Base: `d8e48756` (terminal names in every session). Checked 2026-12-05 against Rex 1.0.1
(API 31).

A third Tab position, By state, lists every terminal of every connected host in the sidebar
by what it needs, so a person with many agents across machines sees at once which ones wait
for them. Top and Sidebar don't change, and nobody gets the new list unless they pick it.

## What it shows

Sections in this order, each left out when empty: Needs you, Done, Idle, Paused, Running,
then [Background](#background).
What waits for the person comes first, then what finished; what runs on its own comes last.

| Section | A terminal goes here when |
| --- | --- |
| Needs you | a program waits for input or reports an error, its progress report failed, or its bell rang out of sight |
| Paused | its progress report is paused, also while its program reports Working, as the pill then says Paused |
| Running | a program reports Working or a running progress bar, or stopped doing so less than 2 s ago |
| Done | a program reports Done, or finished out of sight and the terminal hasn't been in front since |
| Idle | anything else, and every muted terminal, and every terminal while Activity in tabs is off |

Each section starts with its newest change, by its last update, the age the Activity list
shows (`tab_clock`); the row doesn't print it. Terminals without an age, such as plain
shells, follow in Rex's order. Done lists every terminal. Running is folded until its header
opens it, and folded it still shows the terminal on screen; the choice is saved as
`running_unfolded` beside the tab position. A program that clears its record when
it finishes leaves an unseen Done without an age, which sorts last; once seen, it has nothing
to report and is Idle, as its pill is.

A row has two lines, both on the row's left edge: the terminal's name and the word its pill
would show; then the machine and the program's message. It has no glyph and no age: the
section, the word and the tone say the state. Under Paused the word is only the
percentage, because the header already says Paused. The message is the deciding status
record's `msg`, else its `title`. The deciding record among equals is now the one that
began last (`Age::since`), not the one whose id sorts last, which also changes the pills'
tooltips and notification text when two reports share a state.

Under the terminals, pinned to the sidebar's foot while the list scrolls above it, Machines
lists every host with how many terminals it lists, a + that starts a session there, and
Retry while it is offline. Add host leaves the foot, as hosts are added in Settings. An
offline host's terminals are left out, because what it said before it dropped is old news.
The list reads every host's layouts, collapsed or not, since it has no host groups to
collapse.

The find field says Find a terminal, with the keys of Ctrl K, which opens it too. It opens a
list of every terminal the sidebar lists, Running's and Background's folded ones too, under
the same sections and in the same order, and starts on the terminal on screen. Its rows are
Activity rows: glyph, name and the machine with the message under it, the word and the age
on the right. Typing filters by the name, the machine or the
message as the row shows it, and choosing a row opens that terminal on its own host, as an
Activity row does. With nothing to list it says "No terminals on connected machines.", since
an offline host's terminals are left out.

When the terminal on screen closes, by the person, another client or its program, the screen
moves to the row below it, else the row above, as a browser does when a tab closes, wherever
that row runs. Rows are as the list last showed them, so folded Running's hidden rows are
skipped. The main view never shows an empty session here: with no terminal on any connected
machine it says No terminals open, with one action, New terminal, on the machine on screen.

## Decisions

- **Stored beside `vertical_tabs`.** `tabs_by_state` only means something with
  `vertical_tabs` on, and is written only when true. A client from before this ignores the
  unknown key and shows the Sidebar position, so going back to an older build loses nothing.
  `Settings::tab_position` reads the pair as one `TabPosition`.
- **The word stays on line 1, at the right.** The first mock had it on line 2; the brief
  moved it next to the name, where the pill puts it.
- **Done is bright, Paused and Running quiet.** What finished is news until the person looks
  at it; a paused or running terminal goes on without them.
- **No glyph, no age, no counts.** Each took room the names need, and the section, the word
  and the tone already say the state; the age still orders each section. Machines keeps its
  counts.
- **Muted terminals say nothing.** A muted terminal, or any while Activity in tabs is off,
  shows no word, message or age, so nothing it does moves it within Idle.
- **Ages read back on connecting** are the last report's (`Age::reported`). They order the
  section as they are; the find field's rows show them with the Activity list's words, "state
  may have begun earlier".
- **Ctrl Tab keeps the host and session order** in By state, as the list reorders itself
  while you step. It does step into the tabs of collapsed hosts, which this list shows.
- **Needs you holds errors too.** The five sections have no Error of their own, so failed
  runs and failed progress reports wait with the questions. The toolbar chip and the
  Activity list keep their narrower Needs you, so the chip can say "1 needs you" over a
  section of two.
- **The 2 s hold** is `TabTime::stopped`: `track_activity_times_at` records when a tab's
  programs stop running and clears it when they run again, pause, ask or fail, which show at
  once. `Section::of` checks trouble and
  questions before the hold, so a run that stops to ask moves to Needs you at once.
  `poll_terminal_list` wakes the app when a hold ends, and only while the list shows; the
  find field's ages redraw once a minute with the Activity list's.
- **Quiet greys per palette.** `Palette::muted_on_rail` is `MUTED`, brightened toward `INK`
  only as far as 4.5:1 on the selected row's fill needs. `Palette::quiet` moves it up to 10%
  toward the sidebar, and `quiet_icon` up to 34%, while text keeps 4.5:1 and glyphs 3:1 on the
  sidebar and on a hovered row. Quiet rows are never the selected one, since the row on screen
  is always bright.
- **Two windows, one position.** `tabs_by_state` and `vertical_tabs` merge as one value when
  windows save, so one window's Sidebar never keeps another's By state.
- **The rows are not drag handles,** because the list orders itself. The tab menu's move rows
  say Move left and Move right, the order the toolbar shows when the sidebar closes.
- **Ctrl K finds a terminal in By state.** `session.switch` opens what the find field
  opens while the list shows (`switch_or_find`), so the field shows its keys, Commands calls
  the row Find a terminal… and the empty workspace asks for a terminal. The session switcher
  stays on the toolbar's session button, whose tooltip drops the key. Settings → Shortcuts
  still names the action Switch session, its name everywhere else. Search lights only a match
  in the name; a match in the machine or the message finds the row without lighting it, as in
  Switch session.
- **A close moves the screen; it closes nothing.** Each host update checks whether the
  person's terminal (`ScreenTerminal`) left the screen and is gone from every session of its
  host, and if so navigates to the next row (`Workspace::follow_screen`). Sessions are left
  alone, empty or not, since jobs open tabs in sessions of their own, and Top and Sidebar keep
  the empty session's New tab and Close session; they only keep track of the terminal, so
  switching to By state starts from it. A terminal that moved to another session is still
  there and is not followed. What the person picks becomes their terminal at once: a
  navigation's target as it starts, the terminal a machine shows when they pick it or start
  a session there, or nothing for a session chosen in the switcher. So a pick made while the
  old terminal closes wins. While nothing is on screen, the terminal stays theirs until its
  host says it closed and the list has a row to go to: a refused navigation can arrive before
  the layout that shows the close, and at launch the other layouts are still being read.
- **Settings.** Three 120 pt segments as DESIGN.md asks. The row (`setting_wide`) moves the
  control under its words when they would get less than 160 pt, and in a 640 pt window the
  control narrows to the row (347 pt), where 120 pt segments can't fit.

## Background

A host's background work runs in its session labelled `background`: agents that a scheduled
job starts, and watchers a person sends there. Its terminals leave the sections above for
Background, the last section.

- Background folds as Running does: its header is a button with a chevron after its name,
  folded it still shows the terminal on screen, and the choice is saved as
  `background_unfolded`. Unfolded, its rows are the list's two-line rows with their words,
  quiet like Paused and Running, newest change first.
- A background terminal that needs the person (a question, an approval, a sign-in, input, an
  error, a failed progress report or an unseen bell) stays in Needs you, with "· Background"
  after its machine on line 2 in the quiet grey, so nothing that waits on the person hides. On the
  row on screen the tag takes the line's own tone, since quiet text misses 4.5:1 on that fill.
  Running, Paused, Idle and Done background terminals stay in Background.
- A tab's menu has Move to Background, after the moves within its session. It sends
  `session.transfer_window`, the transfer a drop onto a session row sends, to the host's first
  session labelled `background`. The host's worker picks that session when the move's turn
  comes (`HostCommand::TransferToLabelledSession`), and when there is none it makes one with
  `session.create` and only the label, so two moves queued before the first one's session is
  listed share it. In Background the row says Move back instead, which moves the tab to the
  session last selected on its host (`Workspace::last_sessions`, kept per window), else to the
  host's first other session. Both need API 22, as the drop does. Only By state offers them;
  Top and Sidebar keep their menus. Moving the terminal on screen, to Background or back,
  first sends the screen to the row below it, else the row above, as its close would
  (`Workspace::row_after`). In By state its old place is gone, and a host sends the source's
  layout before the destination's, so following it would look like a close for a moment.
  With no other row, the screen waits until the host lists the terminal in its new session
  and goes there (`Workspace::moved_to`).

### Decisions

- **Matched by label, exactly.** A second session labelled `background` is Background too,
  and Move to Background picks the first in Rex's order.
- **Paused stays in Background.** What needs the person is a question, an approval, a
  sign-in, input or an error; a paused progress report is none of these.
- **The tag is a word on line 2.** It reads as a place, after the machine, and keeps line 1
  for the name and the state word.
- **Move back remembers per window.** The window records the last session selected on each
  host other than a background one, starting with the one it reopens there; without one it
  picks the host's first other session, and with none, Move back is off.

## Contrast in the 50 built-in palettes

Measured by `every_palette_is_legible_and_pairs_with_its_terminal_theme` and a one-off print
of the same values. `MUTED` itself misses 4.5:1 on a hovered sidebar row in 27 palettes (as
low as 3.86 in Rosé Pine Moon), and on the selected fill in 45, which is why line 2 has its own
tone.

| Tone | On the sidebar | On a hovered row | On the selected row |
| --- | --- | --- | --- |
| Line 2 of a bright row (`muted_on_rail`) | 5.29 to 7.89 | | 4.50 to 5.76 |
| Quiet text | 4.86 to 6.46 | 4.50 to 5.64 | |
| Quiet glyph | 3.24 to 4.00 | 3.00 to 3.41 | |

Quiet is a visible step below line 2 in all 50 palettes.

## Checks

- `terminals_tests.rs`: the section order and newest-first order across two hosts, Done
  listing every terminal newest first by its last update, unseen or not, a paused bar over
  Working, muted and Activity off going to Idle with nothing to say and in Rex's order,
  offline hosts left out, the 2 s hold and its wakes, the view (headers in order and without
  counts, the words, line 2 without a glyph or an age, Running folded to the terminal on
  screen and its saved choice, the machines pinned under the list without Add host, machine
  counts, a row opening its terminal on its own host, the + creating a session, Retry for an
  offline host), collapsed hosts still read, and the find field (every terminal under
  the list's sections, starting on the one on screen, found by name, machine and message, a
  typed search and a click opening the terminal, Ctrl K and the Commands row, Sidebar keeping
  Find a session, its keys and the switcher on Ctrl K), and the finder keeping the keyboard's
  row when a hold ends. The event-order property test now also
  checks every terminal's section and the list's order after any interleaving of reports.
- `settings_tests.rs`: the By state segment picks the position and opens the sidebar;
  `tab_position_settings_draw` checks the labels are whole and the control ends on Pane
  density's edge at 1024x700 and 640x480.
- `command_tests.rs`: List tabs by state and List tabs by session name the change they make.
- `settings.rs`: `a_window_saving_its_tab_position_writes_all_of_it`, two windows that pick
  By state and then Sidebar.
- `menu_tests.rs`: the empty workspace in By state says No terminals open with New terminal
  alone, and with a terminal listed asks to choose one, with the key.
- `terminals_tests.rs`, `the_screen_follows_the_list_when_its_terminal_closes_in_any_order`:
  150 seeded runs over two hosts, in which another client closes tabs, programs exit, the
  person closes the tab on screen, picks rows and picks machines, and each host's replies
  arrive in any order between them; a close's layout can arrive after a later reply, so a
  navigation the server refused can come first. After every reply the screen is on the row below the closed terminal, else
  above, or a navigation goes there; nothing moves when their terminal didn't close; only tabs
  ever close, never a session; and once every host has answered, the screen shows a listed
  terminal whenever one is left, unless the person picked a machine with nothing on screen.
  The test counts each kind of close and fails if a run never met one. Removing the follow,
  the below-first order, the wait while nothing is on screen or the machine pick's aim each
  fails it. `top_and_sidebar_stay_on_the_session_its_last_tab_left`: in Top and Sidebar the
  screen stays on the empty session and nothing navigates.
- `navigation_tests.rs`: Ctrl Tab steps into a background session's tabs on a collapsed host
  in By state, and still not in Sidebar.
- `terminals_tests.rs` for Background: its terminals folded at the bottom unless they need
  the person, the tag, the header that folds, the terminal on screen kept, both moves from the
  menu on hosts with and without a background session, Move back's choice, the API 22 gate,
  the screen going to the next row when the terminal on screen moves either way, and
  following the only terminal out of the session on screen, and Top and Sidebar without the
  rows; `layout_drop_tests.rs`: the session made once with
  only its label for two queued moves, then both transfers, only on the captured epoch and
  API 22. The event-order property test runs with a background session on one host.
- Captures `terminal_list_draw` (the list, Background unfolded, a tab's menu, the find field
  open and filtered, and the Sidebar position) and `tab_position_settings_draw`, run
  individually with `REX_TEST_SNAP_DIR`.
- An aarch64 release build against scratch Rex servers with made-up work, measured from the
  pixels of its 2x captures: the title, the section labels, line 2, the Machines header and
  the overflow cue start at 28.5 pt, the names at 28 to 29 by letter shape; the state words,
  the find field's keys and the longest line 2 end at 237.5 to 238; the machine + and the
  panel's + centre at 234. Rows are 54 pt apart with baselines 17 pt apart, and Running's
  chevron sits 6 pt after its name, its centre within a pixel of the capitals'. The first
  version also ran against four real hosts, read-only: the app attached only to a scratch
  server, and the real hosts were listed with remote control and prompts off.

## Gaps

- A machine's + creates a session, since Rex has no terminal outside a session.
- A move, like a drop, forgets on this client what it knew only for the tab's old place: its
  mute (`sync_tabs` reads the tab gone from its session as closed) and its panes' progress
  bars, which only a new report brings back.
- Machines doesn't scroll on its own: a dozen hosts in a window near its 480 pt minimum leave
  the list little room above them. The find field still reaches every terminal.
