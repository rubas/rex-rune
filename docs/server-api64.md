# Rex Server API 42 through 64 compatibility

Rex Rune offers API **0 through 64**. Each connection uses the revision
chosen in WELCOME, so a server that ends at 37 or 41 answers exactly as before.
[API 38-41](server-api41.md) covers the previous range.

## Server and catalog

`vendor/rexrs/codegen/help.json` is `rex api list --json` and `version.json`
is `rex api call server.version`, both from a disposable Linux server without
plugins: `1.1.0-preview.2`, commit `be7e4dfeaaa349aba882553a7f6ea50d7ee983e2`.
Regenerate the types with `python3 codegen/generate.py` in `vendor/rexrs`.

## Wire changes

These are the server's compiled revision notes. A server translates every
message to the revision of its connection, so none of the new members reach a
client that offered less.

| API | Server change | Rex Rune |
| --- | --- | --- |
| 42 | A block can carry `availability`: its state, reason, message and next try. `block_availability_changed` reports it. | Shown on the pane, which gets no request and no input meanwhile (see below). The view that follows each change carries the same member, so the event needs no code. |
| 43 | `block_creator.list` names each creator's plugin and its `availability`. `block_creators_changed` reports a new list. | Decoded. |
| 44 | `server.status` lists block plugins, and `server.plugin_restart` restarts one. | Decoded, not offered. |
| 45 | A block to create can name the host it runs on. | Not sent. |
| 46 | A request can name the client it is made for and a data connection's nonce. | Not sent. |
| 47 | Blocks and flavors list the kinds of UI they present in `ui`. | Decides which panes draw a terminal. |
| 48 | Blocks report the host they run on. | Decoded. |
| 49, 51, 52, 64 | Drag and drop between blocks: `drag` and `drop`, a copy, and drops on the file browser and viewer. | Not used. Dropped files upload as before. |
| 50 | The Tailscale status can have an `error` while it starts, saying what it waits for. | Shown only while Tailscale is off, as before. |
| 53, 54 | `server.status` lists network plugins, and the server connects its machine's clients through them. | Decoded. |
| 55, 56 | A forwarded call's response lists the data tickets it issued. | Not used. |
| 57 | A running server turns off what a new device policy disallows. | No change in the messages. |
| 58, 59 | Flavors list the item types they `open`, and `session.open_items` opens a file by its type. | Not used. |
| 60 to 63 | The viewer opens any file and steps through several, `pwd` works on blocks with a terminal UI, and a script can ask the file browser for its selection. | `pwd` gives the folder of a file browser. |

## While a plugin is starting or down

Rex holds a call to a block that is `starting` until the block is up, and refuses
one to a block in any other state. The host connection waits for the answer to
several of them and takes eight silent seconds for a dead connection, so a slow
plugin could cost every pane of the host. While a block has an `availability`,
its pane therefore gets no ticket request, claim, size, theme, Reset, Clear or
input. An open stream is kept and nothing offers to reconnect it.

When the layout leaves `availability` out again, a pane without a stream
connects at once, and the size and theme are sent again because the program
behind the block may be a new one. Input is never replayed.

Local echo and clipboard reads (OSC 52) stay with Rex's own terminals, whatever
their settings say. The tests are in `src/connection/block_ui_tests.rs` and
`src/app/block_ui_tests.rs`.

## What a higher revision changes for ordinary sessions

Two clients watched the same server at the same moment, one offering 41 and one
offering the server's own revision, while a third created a session with ten
tabs, set titles, rang the bell, reported progress and program status, copied,
resized, typed, pasted, split, focused, zoomed, closed, undid the close,
reloaded the config and destroyed the session. The whole run was done once by a
client at 41 and once by a client at the higher revision.

| Server | Compared | Result |
| --- | --- | --- |
| `1.1.0-preview.2` | 41 and 64 | 97 events each, same order and content, plus `ui` and `drop` |
| `1.1.0-preview.1` | 41 and 57 | 97 events each, same order and content, plus `ui` and `drop` |

`scripts/api-compat-private.py` passed every pin on all four servers, up to 37,
41, 57 and 64. Two replies differ on `preview.2` whatever a client offers. It
no longer refuses a block's newer methods to an older client, such as `input`
below 35, and it answers an audio method on a terminal with `conflict` at every
revision.

The replies differed only by the new members in the table above. Ownership,
defaults and errors were the same. `1.0.2-preview.2` ends at 37 and
`1.0.2-preview.3` at 41, so there nothing in the connection changes.
