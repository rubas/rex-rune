# Terminals by state

Choose **By state** under Tab position to see the tabs of all connected machines.
Each tab gets one row. The machine icon on the right shows its name on hover.
Hold Ctrl (Command on macOS)
to see the first nine jump keys there. Press a digit while holding the key to switch tabs.

## What it shows

| Section | What goes here |
| --- | --- |
| Pinned | Tabs you pinned, whatever they do. Those that need you come first, then the stopped ones (Ready without the pin), then those that run or watch, each in pin order. An amber dot marks the first two. A muted tab, or one whose status its host hasn't told yet, gets none and stands with what runs. |
| Needs you | Agents with an open question, also while their subagents still work, errors, failed progress reports and unseen bells. The oldest question comes first and trouble after the questions. |
| Ready | Results you haven't read (marked with a small dot), paused work and muted tabs come first. Results you've read and shells where nothing runs follow. |
| Running | Active work in a quieter colour, without a program title's leading dot spinner. A short pause between updates keeps the tab in place for two seconds. Starts folded to a line with its count. |
| Watching | Agents whose turn is over and that only wait for something outside, such as a chat message, and running tabs moved there by hand. Also starts folded to a line with its count. |

The newest change comes first in both parts of Ready and in the other sections.
Shells without a timestamp stay in server order. Muting activity keeps a tab in
Ready. An empty section disappears. Select a heading to fold it. The tab on
screen stays visible. When the list is too long for the window, Running,
Watching and Snoozed stay in sight at the bottom if they fit. Running and
Watching stay put only while those bottom sections are no taller than half the
list. Otherwise they scroll with the rest.

While the pointer moves over the list, every tab stays in its place so you don't click the wrong tab. The list sorts itself again when the pointer leaves it or has rested for two seconds. It also keeps its order for two seconds after you press Ctrl (Command on macOS) to see the jump keys, so each digit opens the tab that shows it. While the list holds still, a tab that starts to need you gets an amber dot in its place. A new tab that appears meanwhile goes to the end of its section. What you do yourself, such as pinning or snoozing, shows at once. When you open a tab with a new result, it keeps its place until you switch to another tab, instead of moving down in Ready or to Watching or Running right away. That also holds in the Focus sidebar, while the rest is only in By state.

A chevron beside a tab opens or folds its helpers. The opener is a pane ID on the same
machine. Helpers always stay under their parent. The parent's activity sets their place
unless a helper waits for you. When a helper asks you a question, for an approval or for a
sign-in, the parent and all its helpers move to Needs you. The waiting helper shows right
under the parent with an amber dot and the first line of its question, even while the others
are folded. Once you answer, the parent goes back to its own section with its helpers. An
error in a helper doesn't move anything, because its parent's agent gets it. Expand the
parent to see helper errors. A parent that is done stands under Running while a helper works. When the parent tab closes, each helper becomes a tab of its
own in the section for its state. Select the cross on a helper to close its tab. Middle
click, double click and the tab menu also work here.

## What programs tell it

The model, the repository, the opener and the agent's own title aren't things Rex knows. A
program reports them as OSC 7501 records with ids under `rex-rune/`, `state=idle` and the
value in `title`: `rex-rune/model`, `rex-rune/repo`, `rex-rune/opener` (the opener
pane's `REX_BLOCK`), `rex-rune/title`, `rex-rune/rest`, `rex-rune/voice` (any value: he started the agent by voice) and `rex-rune/phone` (any value: from his iPhone or his watch). Each report replaces the last, so a model switched
in the middle of a conversation, or a title an agent renames, shows at once.

`rex-rune/rest` says that the agent's turn is over. Its words are `finished` for a reply that is a
result to read, and `working` or `watching` for what still runs. Claude Code reports that it works
as long as a background shell of it runs, so before this record a finished task with a dev server
and an agent waiting for a message both looked like work. While the record stands, the working
records of the same program don't count. A result shows under Ready until the tab was in front
and another tab is on screen, then the tab goes to Watching or Running by what is left. When nothing is, it stays in Ready, below what is new.
`state.json` keeps the time of the last result read in each pane, so one that came while the app
was closed is new and one read before isn't. On a host without such an entry everything that is
done counts as read. When a message wakes an agent that only
watches, the end of that turn is no news, and an unread result from before shows again. The agent
removes the record when its next turn starts.

`HostModel` keeps them with the other records, so Rex's ordering of reports and reads
covers them too, and `activity::statuses` leaves them out of every status reader: apart from
`rest`, they decide no state, age, word or notification. Rex keeps a record after its program exits,
with the program that was in front when it arrived as its `owner`. `Facts::of` drops a
fact whose owner is no longer in the pane's foreground chain (`HostModel::foreground`), so
a shell left behind by an agent doesn't keep the agent's model.

Click a server icon at the bottom to open its projects. When a server goes offline,
its tabs leave the list and its icon turns red. Hover for the name and connection status.

The list has no title and no find field. Ctrl K opens Find a terminal, a list of every
terminal in the sidebar, including folded tabs, under the same sections and newest
first. Enter returns to the previous available terminal. With no previous tab, the
selection starts on the terminal on screen. Typing selects an exact name first,
then a name starting with the query, without moving sections. The rows show
the glyph, name and machine with the message below and the word and age on
the right. Typing filters by the name, the machine or the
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
- Ctrl Shift J opens Answer Stack, which goes through every pane that waits. To go
  straight to the tab of a waiting pane,
  choose Next waiting agent in Commands (`client.tab.next_waiting`, local only,
  unbound by default). It follows Needs you across connected hosts and visits only
  the terminals whose program is blocked on a question, a permission or a sign-in: errors,
  bells and failed progress reports there wait for no answer, and muted terminals show no
  activity. From a terminal outside that list it goes to the first, and it wraps. It steps
  as Ctrl Tab does, so a repeat while it settles goes on from where the last one is going,
  and once the terminal is on screen its waiting pane takes the focus, as a matching line in
  Find a terminal does. It types nothing.
- **The 2 s hold** is `Run::stopped` in `app/by_state/terminals.rs`: `track_activity_times_at` records when a tab's
  programs stop running and clears it when they run again, pause, ask or fail, which show at
  once. `Section::of` checks trouble and
  questions before the hold, so a run that stops to ask moves to Needs you at once.
  `poll_terminal_list` wakes the app when a hold ends, and only while the list shows; the
  find field's ages redraw once a minute with the Activity list's.
- **Two windows, one position.** `tabs_by_state` and `vertical_tabs` merge as one value when
  windows save, so one window's Sidebar never keeps another's By state.
- **The rows are not drag handles,** because the list orders itself. Move tab left and Move tab
  right in Commands change the order in the toolbar when the sidebar closes.
- **Ctrl K finds a terminal in By state.** `session.switch` opens Find a terminal while the
  list shows (`switch_or_find`), so Commands calls the row Find a terminal… and the empty
  workspace asks for a terminal. Focus uses the same finder. The session switcher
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

A machine's `background` session holds scheduled jobs and tabs you move there.
They appear alongside other tabs in Needs you, Ready and Running. Search for
Background in Find a terminal to see them together.

- Move to Background in Commands acts on the tab on screen. It sends
  `session.transfer_window`, the transfer a drop onto a session row sends, to the host's first
  session labelled `background`. The host's worker picks that session when the move's turn
  comes (`HostCommand::TransferToLabelledSession`), and when there is none it makes one with
  `session.create` and only the label, so two moves queued before the first one's session is
  listed share it. In Background the row says Move back instead, which moves the tab to the
  session last selected on its host (`List::last_sessions`, kept per window), else to the
  host's first other session. Both actions need API 22 and By state.
  Moving the terminal on screen, to Background or back,
  first sends the screen to the row below it, else the row above, as its close would
  (`Workspace::row_after`). A host sends the source's
  layout before the destination's, so following it would look like a close for a moment.
  With no other row, the screen waits until the host lists the terminal in its new session
  and goes there (`Workspace::moved_to`).

### Decisions

- **Matched by label, exactly.** A second session labelled `background` is Background too,
  and Move to Background picks the first in Rex's order.
- **Move back remembers per window.** The window records the last session selected on each
  host other than a background one, starting with the one it reopens there; without one it
  picks the host's first other session, and with none, Move back is off.

## Activity filters and Keep tabs in toolbar (#457)

Based on [Peter Olofsson's sidebar filters](https://github.com/shuv1337/rex-rune/issues/457):

- **All Tabs / Activity eye toggle** (`sidebar-activity-eye`, `client.sidebar.activity.toggle`, `interface.sidebar_activity`): **By state** opens in **All Tabs** by default and remembers the eye choice across launches without changing `TabPosition::Top` or `TabPosition::Sidebar`.
- **Activity rows**: one 44 pt row per reporting pane from cached `HostModel.activity` (zero extra polling or background requests), grouped by **Priority** (`Needs you`, `Error`, `Done`, `Working`, `Idle`; default) or **Session** (`interface.activity_grouping`), with per-pane unread `Done` tracking (`Done` in `ACCENT` until that split is visited, no status dots). Clicking a row for an unfocused split sends one `session.focus_block` request plus one confirming view read (`session.attach` when already attached, else read-only `session.view`) via `HostCommand::FocusActivityPane`, holding keyboard input, IME, clipboard/PRIMARY paste and implicit-pane actions until focus is confirmed.
- **Show Idle Tabs** (`interface.hide_idle_tabs` in **All Tabs**, `interface.hide_idle_activity` in **Activity**): remembered independently per view, toggleable in place with Space, while **Find a terminal** (`Ctrl K`) continues to search all tabs across all connected machines.
- **Tab stepping in All Tabs**: `Ctrl+Tab` and `Ctrl+Shift+Tab` step through unopened/background sessions using only the tabs currently listed in the sidebar (skipping folded `Running` rows and idle tabs hidden by **Show Idle Tabs**; a background session with no listed tabs remains a single session stop).
- **Keep tabs in toolbar** (`interface.keep_tabs_in_toolbar`, Settings -> Interface -> Sidebar and tabs, default off): keeps the current session's horizontal toolbar tab track visible while `TabPosition` is `Sidebar` or `ByState`.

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
