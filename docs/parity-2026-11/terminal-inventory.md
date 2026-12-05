# Terminal names in every session

Base: `aa2aef84` (API 37 support). Checked 2026-12-05 against Rex 1.0.1 (API 31).

Every tab of every session on a connected host now has its terminal title, folder and
program, also in sessions this client never opened. Before, only the selected session read
them, so the sidebar, the Activity list and desktop notifications named the tabs of other
sessions by their default label, such as `Window 24728d47`. This is the data side of a
sidebar that lists each terminal by name. That sidebar is not drawn here.

## What changed

- The one pass of background reads per connection ([status pass](M3.2-status-sweep.md))
  now reads each terminal pane's `com.superlogical.terminal.title` and `.process` too,
  after every status is asked for. `status_sweep::next` returns a pane's status read before
  any name read and the title before the process. Statuses, and with them the
  "Reading activity…" and "Some activity could not be read." lines, are as fast as before;
  name reads are quiet and never count as missing coverage.
- Same slot, pacing and deadline as the statuses: up to `status_sweep::IN_FLIGHT` (3) reads
  out with the sidebar prefetch, starts 25 ms apart, eight seconds per read. A session a live
  report arrives for is still read next, and a layout the sidebar retries after a failure
  goes before the names. The methods stay read-only: `session.view` and the three terminal
  reads. No attach, data ticket, resize, ownership, theme or input.
  `HostModel::names_reading` is true while names are left to read or out; the probes wait
  for it.
- `ControlState::asked` holds, per pane, which of the three reads this connection has
  asked for, failures included, whether the selected session's reads or the pass asked.
  So no read goes out twice: selecting a session whose panes the pass has read sends only
  `session.attach`, and the pass skips panes the selected session has read.
  `event_dropped` for a pane clears all three, as it did for the status. A title or process
  event that the sequence cutoff drops, because a layout read or an attach answered after it
  was sent, makes the pane's read of that kind go out again (`ControlState::reread`), and a
  read of that kind still out for the pane is dropped like an overtaken one.
  Layouts carry neither, so without this a rename while a session is being opened stayed
  hidden until the next one.
- **A read never replaces a newer live title or process.** A reply is handed over while the
  socket is read, so an event right behind it on the wire can be handled first. A live
  title or process event for a pane while its read of that kind is out marks the read
  overtaken (`status_sweep::Reader::live`), and its reply is dropped. Statuses keep the
  rule they had: a live record wins, and a record removed while the read was out stays
  removed.
- Live events keep the names current afterwards. On a private server, a tab of a session
  the client never opened moved to another folder, took another title and started a
  program that reported work; the next print showed all four. A plain `cd` arrives as a
  process event too.
- `Workspace::terminals` (`app/terminals.rs`) gives one `Terminal` per tab of every
  session, in server order: its name (`tab_name`: a chosen label, else the front pane's
  title), the front pane's folder and program, a `State` and how long it has been in it.
  `State` folds the tab's records with the Activity list's order (Needs you, Error,
  Working, Done, Idle), and Done carries the existing unseen latch. The age is the tab clock
  the Activity list uses (`tab_clock`), and `None` where nothing reported a time, such as
  a plain shell. Nothing reads it yet; it carries an `expect(dead_code)` until the
  sidebar's rows do.

## Cost

Three reads per terminal instead of one, once per connection. There is no polling.
`scripts/status-sweep-private.py --bench 12` and `--bench 40` (eight `/bin/sh` panes per
session; the proxy now also counts title and process reads, and the probe also waits for
every pane's program) on one machine, base and this branch:

| | 12 sessions / 96 panes | 40 sessions / 320 panes |
| --- | ---: | ---: |
| Reads: layouts, statuses, titles, processes | 107 → 299 | 359 → 999 |
| JSON bytes sent / received | 23,277 / 53,820 → 65,496 / 112,455 | 78,101 / 189,704 → 218,881 / 385,204 |
| Connected → every status read | 2.46 s → 2.46 s | 8.76 s → 8.77 s |
| Connected → every name read | 6.86 s | 24.38 s |
| Server CPU over the pass and five seconds after | 0.27 s → 0.81 s | 1.14 s → 2.56 s |
| Selected-session view round trip during the pass: median / p95 / max | 0.79 / 1.20 / 3.80 ms → 0.89 / 1.16 / 2.59 ms | 0.92 / 1.09 / 1.62 ms → 0.89 / 1.15 / 5.14 ms |

The names take as long as they do because starts are 25 ms apart and there are 192 and 640
more reads. Each process read costs the server some CPU: an earlier run of the branch gave
0.72 s and 3.25 s. The selected session's eight panes are in the counts on both sides.
Session views and every pane's size and owner were unchanged in all runs.

With 50 ms added to every server frame, statuses were through after 3.8 s and 13.2 s and
names after 9.6 s and 33.8 s.

## Checked on real servers

`examples/terminal_inventory_probe.rs`, built for aarch64, ran on a laptop against its own
server and three over SSH, two of which had sessions: 11 tabs, 9 of them in sessions the
probe never opened, most running coding agents whose status and title changed during the
run. The probe stayed connected for about a minute. Four times, with `rex block call` (`title`,
`process`, `program_status`), `rex window ls --json` and `rex capture` read just before
and just after each print, every tab matched: tab label, title, folder, program, and each
status record's id and state.

## Tests

- `status_sweep_order_tests.rs`: `background_reads_and_live_reports_in_any_order_never_go_back_and_end_equal`
  drives the real `handle_event` and reader with a loopback client and a model server
  whose panes change title, process and status records. Over 300 runs of 160 random steps
  (changes, reads, replies and events delivered in any order) no pane ever shows an older
  value than one it has already shown, and once everything is delivered each pane equals
  the server. Breaking each guard on purpose fails it: dropping the overtaken check in 22 of
  300 runs, ignoring removals while a read is out in 8, and letting a read replace a live
  record in 39.
- `status_sweep_tests.rs` and `connection/tests.rs`: the wire order, names after statuses,
  one read of each kind per pane, selection sending nothing again, a rename the attach
  answers over read again and kept over an older read that answers later, and a sidebar
  layout retry going before the names. The unit
  tests pin `next` and which read a live event overtakes.
- `terminals_tests.rs`: two hosts and three sessions, with names, folders and programs in
  server order, an unseen Done that clears when its tab is in front, and
  `reports_from_several_sessions_and_hosts_in_any_order_end_the_same` (200 runs).
  Breaks it catches: the first pane instead of the focused one, an unseen latch that
  ignores the host, and Error folded as Working.
- `scripts/terminal-inventory-private.py` checks the probe on a private server, three
  sessions with titles, folders, a program and a Needs you report, before and after a
  live change in a session it never opened.

## Left as it was

Status events that the sequence cutoff drops keep master's handling. A status change or
removal that arrives while a layout read or an attach for its session is out is lost until
the next report, and a status read still out can bring a removed record back. Reading the
status again fixes one of these cases and opens others, because `status_sweep::merge` keeps
live records, so it is left to the status pass's own rules.

## What the Rex API does not offer

- No batched read. Each terminal costs three requests; one read of a session's panes'
  status, title and process would cost one per session.
- No sequence on `title` and `process` replies, so the client orders a reply against live
  events only by what it saw while the read was out.
- No time a state began. `updated_at` moves on every report
  ([elapsed time](M3.2-elapsed-time.md)), and a plain shell has no record, so its tab has
  no age.
- An unattached `session.view` records the reading client in the session's focus history.
  The status pass already did this; the names add no view reads.

## Reproduction

```sh
export CARGO_TARGET_DIR="$HOME/.cache/agent-ws/rex-m32-sweep/target" TMPDIR=/var/tmp
cargo build --locked --release --no-default-features --example status_sweep_probe
python3 scripts/status-sweep-private.py --bench 12
python3 scripts/status-sweep-private.py --bench 40
cargo build --locked --no-default-features --example terminal_inventory_probe
REX_INVENTORY_PROBE="$CARGO_TARGET_DIR/debug/examples/terminal_inventory_probe" \
  python3 scripts/terminal-inventory-private.py
```
