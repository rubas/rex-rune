# Terminals by state

Base: `d8e48756` (terminal names in every session). Checked 2026-12-05 against Rex 1.0.1
(API 31).

A third Tab position, By state, lists every terminal of every connected host in the sidebar
by what it needs, so a person with many agents across machines sees at once which ones wait
for them. Top and Sidebar don't change, and nobody gets the new list unless they pick it.

## What it shows

Sections in this order, each left out when empty: Needs you, Idle, Running, Paused, Done.
Needs you and Idle come first because those terminals wait for the person.

| Section | A terminal goes here when |
| --- | --- |
| Needs you | a program waits for input or reports an error, its progress report failed, or its bell rang out of sight |
| Running | a program reports Working or a running progress bar, or stopped doing so less than 2 s ago |
| Paused | its progress report is paused |
| Done | a program finished, whether or not it was seen |
| Idle | anything else, and every muted terminal, and every terminal while Activity in tabs is off |

Each section starts with its newest change, by the age the Activity list shows (`tab_clock`).
Terminals without an age, such as plain shells, follow in Rex's order. Done shows its newest
three, plus the terminal on screen wherever it is, and folds the rest behind Show more. The
fold is per window and not saved.

A row has two lines: the program's glyph, the terminal's name and the word its pill would
show; then the machine, the program's message and the age. Under Paused the word is only the
percentage, because the header already says Paused. The message is the deciding status
record's `msg`, else its `title`. The deciding record among equals is now the one that
began last (`Age::since`), not the one whose id sorts last, which also changes the pills'
tooltips and notification text when two reports share a state.

Under the terminals, Machines lists every host with how many terminals it lists, a + that
starts a session there, and Retry while it is offline. An offline host's terminals are left
out, because what it said before it dropped is old news. The list reads every host's layouts,
collapsed or not, since it has no host groups to collapse.

## Decisions

- **Stored beside `vertical_tabs`.** `tabs_by_state` only means something with
  `vertical_tabs` on, and is written only when true. A client from before this ignores the
  unknown key and shows the Sidebar position, so going back to an older build loses nothing.
  `Settings::tab_position` reads the pair as one `TabPosition`.
- **The word stays on line 1, at the right.** The first mock had it on line 2; the brief
  moved it next to the name, where the pill puts it.
- **Paused is bright.** A paused transfer usually waits for the person.
- **The 2 s hold** is `TabTime::stopped`: `track_activity_times_at` records when a tab's
  programs stop running and clears it when they run again. `Section::of` checks trouble and
  questions before the hold, so a run that stops to ask moves to Needs you at once.
  `poll_terminal_list` wakes the app when a hold ends and once a minute for the ages, and only
  while the list shows.
- **Quiet greys per palette.** `Palette::muted_on_rail` is `MUTED`, brightened toward `INK`
  only as far as 4.5:1 on the selected row's fill needs. `Palette::quiet` moves it up to 10%
  toward the sidebar, and `quiet_icon` up to 34%, while text keeps 4.5:1 and glyphs 3:1 on the
  sidebar and on a hovered row. Quiet rows are never the selected one, since the row on screen
  is always bright.
- **The rows are not drag handles,** because the list orders itself. The tab menu's move rows
  say Move left and Move right, the order the toolbar shows when the sidebar closes.
- **Settings.** Three 120 pt segments as DESIGN.md asks. The row (`setting_wide`) moves the
  control under its words when they would get less than 160 pt, and in a 640 pt window the
  control narrows to the row (347 pt), where 120 pt segments can't fit.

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

- `terminals_tests.rs`: the section order and newest-first order across two hosts, the Done
  fold with the terminal on screen, muted and Activity off going to Idle, offline hosts left
  out, the 2 s hold and its wakes, the view (headers in order, the words, line 2, Show more,
  machine counts, a row opening its terminal on its own host, the + creating a session, Retry
  for an offline host), and collapsed hosts still read. The event-order property test now also
  checks every terminal's section and the list's order after any interleaving of reports.
- `settings_tests.rs`: the By state segment picks the position and opens the sidebar;
  `tab_position_settings_draw` checks the labels are whole and the control ends on Pane
  density's edge at 1024x700 and 640x480.
- `command_tests.rs`: List tabs by state and List tabs by session name the change they make.
- Captures `terminal_list_draw` and `tab_position_settings_draw`, run individually with
  `REX_TEST_SNAP_DIR`.
- An aarch64 release build against four real hosts, read-only: the app attached only to a
  scratch server, and the real hosts were listed with remote control and prompts off, so
  the client only read their layouts, statuses, titles and processes. Measured from the
  pixels of the 2x capture: glyph centres at 35.5 pt, names, line 2 and the find field's
  words at 51.5 to 52, ages and counts ending at 237 to 238, cap top 11.5, baselines 21 and
  38 from the row's top, the same as the mock it follows. The machine + centres at 234, as
  does the panel header's.

## Gaps

- The find field still finds sessions; the switcher it opens has no terminal search.
- A machine's + creates a session, since Rex has no terminal outside a session.
