# Terminals by state

Choose **By state** under Tab position to see the tabs of all connected machines.
Each tab gets one row. The machine icon on the right shows its name on hover.
Hold Ctrl (Command on macOS)
to see the first nine jump keys there. Press a digit while holding the key to switch tabs.

## What it shows

| Section | What goes here |
| --- | --- |
| Needs you | Questions, errors, failed progress reports and unseen bells, even from Background |
| Ready | Shells, paused work and finished runs. A check marks a new result until you read it. |
| Running | Active work in a quieter colour, without a program title's leading dot spinner. A short pause between updates keeps the tab in place for two seconds. |
| Background | Other tabs from a session named `background` on their own machine |

The newest change comes first within each section. Shells without a timestamp stay in server
order. Muting activity keeps a tab in Ready or Background. An empty section disappears.
Select a heading to fold it. Background starts folded at the foot of the sidebar. All
sections keep the tab on screen visible. In a short window the whole list can scroll.

A chevron beside a tab opens or folds its helpers. The opener is a pane ID on the same
machine. Helpers in another section show their parent's name beside their own. A helper
that needs attention gets its own row even when its parent is folded. Select the cross
on a helper to close its tab. Middle click, double click and the tab menu also work here.

## What programs tell it

The model, the repository, the opener and the agent's own title aren't things Rex knows. A
program reports them as OSC 7501 records with ids under `rex-rune/`, `state=idle` and the
value in `title`: `rex-rune/model`, `rex-rune/repo`, `rex-rune/opener` (the opener
pane's `REX_BLOCK`) and `rex-rune/title`. Each report replaces the last, so a model switched
in the middle of a conversation, or a title an agent renames, shows at once.

`HostModel` keeps them with the other records, so Rex's ordering of reports and reads
covers them too, and `activity::statuses` leaves them out of every status reader: they
decide no state, age, word or notification. Rex keeps a record after its program exits,
with the program that was in front when it arrived as its `owner`. `Facts::of` drops a
fact whose owner is no longer in the pane's foreground chain (`HostModel::foreground`), so
a shell left behind by an agent doesn't keep the agent's model.

Use the host menu or Settings to manage connections. Disconnected hosts leave the list.

The list has no title and no find field. Ctrl K opens Find a terminal, a list of every
terminal the sidebar lists, Running's and Background's folded ones too, under the same sections and newest
first, and starts on the terminal on screen. Its rows are Activity rows:
glyph, name and the machine with the message under it, the word and the age on the right. Typing filters by the name, the machine or the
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
- **Facts are reports, not values fixed at start.** The model changes with `/model`, and an
  agent's title changes during a conversation, so a program reports each one again as it
  changes. Rex has no API that sets a record, so a status record is the one channel a
  program in a pane already has.
- **Ages read back on connecting** are the last report's (`Age::reported`). They order the
  section as they are; the find field's rows show them with the Activity list's words, "state
  may have begun earlier".
- **Ctrl Tab keeps the host and session order** in By state, as the list reorders itself
  while you step. It does step into the tabs of collapsed hosts, which this list shows.
- **Ctrl Shift J goes to the next agent that waits** (`client.tab.next_waiting`, local
  only, in every Tab position). It takes Needs you's order across connected hosts, but only
  the terminals whose program is blocked on a question, a permission or a sign-in: errors,
  bells and failed progress reports there wait for no answer, and muted terminals show no
  activity. From a terminal outside that list it goes to the first, and it wraps. It steps
  as Ctrl Tab does, so a repeat while it settles goes on from where the last one is going,
  and once the terminal is on screen its waiting pane takes the focus, as a matching line in
  Find a terminal does. It types nothing.
- **The 2 s hold** is `TabTime::stopped`: `track_activity_times_at` records when a tab's
  programs stop running and clears it when they run again, pause, ask or fail, which show at
  once. `Section::of` checks trouble and
  questions before the hold, so a run that stops to ask moves to Needs you at once.
  `poll_terminal_list` wakes the app when a hold ends, and only while the list shows; the
  find field's ages redraw once a minute with the Activity list's.
- **Two windows, one position.** `tabs_by_state` and `vertical_tabs` merge as one value when
  windows save, so one window's Sidebar never keeps another's By state.
- **The rows are not drag handles,** because the list orders itself. The tab menu's move rows
  say Move left and Move right, the order the toolbar shows when the sidebar closes.
- **Ctrl K finds a terminal in By state.** `session.switch` opens Find a terminal while the
  list shows (`switch_or_find`), so Commands calls the row Find a terminal… and the empty
  workspace asks for a terminal. The session switcher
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

Background stays at the foot when there is room. Opening it reveals the tabs above that
edge. A question or error moves up to Needs you as soon as it arrives.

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
- A progress report that says Paused leaves the tab in Background.
- **Move back remembers per window.** The window records the last session selected on each
  host other than a background one, starting with the one it reopens there; without one it
  picks the host's first other session, and with none, Move back is off.

## Checks

The event-order tests in `terminals_tests.rs` cover changes in status and focus.
The layout tests check folding, scrolling, keyboard navigation and alignment.
`terminal_rows.rs` covers helpers across hosts, missing parents and opener cycles.

## Gaps

- A move forgets on this client what it knew only for the tab's old place: its panes' progress
  bars, which only a new report brings back. A mute or a highlight follows the tab, except
  when another client moves it and this client reads the source's layout before the
  destination's, which it then takes for a close.
- A progress report that a program made before Rex Rune connected isn't read back, so a
  terminal paused then shows in Running until it reports again.
