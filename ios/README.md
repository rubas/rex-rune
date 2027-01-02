# Rex Rune for iPhone and iPad

The app stays dark in both light and dark appearance. On a folded iPhone Duo
and other iPhones, the app opens on the task list at launch, even when an
agent is waiting for your answer. A question that arrives later does not take
you out of the list. Tap a task to open its terminal full screen. In the
terminal, tasks that need you, pinned tasks and ready ones are tabs along the
top. Tap Back to return to the task list.

On an unfolded iPhone Duo and on iPad, the list stays beside the terminal. At
launch, the first task that needs you opens next to the list. Folding the phone
keeps the open terminal on screen. Your selection, draft and connection survive
folding.

Pinned comes first in the list, followed by "Needs you" and Ready. On the
desktop, pinned tasks come first too. "Needs you" has every unpinned task with
an open question, even if its agent or helpers are still working. The question
that has waited longest is first.

A pinned task with an open question stays under Pinned instead of moving to
"Needs you". In place of the project name, each pinned row shows "Needs you",
Ready, Running or Watching. The icon still shows the project. Open questions
come first in Pinned, with the one that has waited longest at the top. After
those come new results, then the other tasks under Ready, then running tasks
and finally tasks that only watch for something like a chat message, each with
the newest first. If you fold Pinned while a task in it waits for an answer,
the heading turns yellow.

A task you start from the phone or the watch, typed or as a voice note, gets
pinned on its own. It stays pinned until you unpin or close it. If you unpin it,
the app doesn't pin it again. For new tasks to get pinned this way, the server
needs an updated `rex-rune-mobile` helper to tell the phone about the status
record `rex-rune/phone` and each task's agent has to report it. An updated
`project_agent` action takes care of that for New Task, while [Take voice notes
on a server](#take-voice-notes-on-a-server) shows what to do for a setup of your
own.

In Ready, paused work and any result you haven't opened on this phone yet come
first. Results you've read and shells where nothing runs follow. Each part has
the newest first. A small green dot after the name marks an unread result in
Ready and in Pinned. Opening the task removes the dot. The phone tracks what
you've read on its own, so a result you read on the desktop stays among the new
ones until you open it on the phone. Once you've opened a task and gone back,
it moves below them. If something still runs there, it goes to Running or
Watching instead. When the phone connects to a server for the first time,
results already there count as read and stand in Ready after the new ones.

Running, Watching and Snoozed sit at the bottom as counters that open with a
tap. Snooze lasts an hour. If the agent asks a new question in that time, the
task wakes up. The question you snoozed doesn't wake it.

Swipe a task left or pick Close in its menu to end it immediately without
asking, even while the agent is working. Its subtasks close too. Closing one
leaves the rest alone. A bottom bar offers Undo for 60 seconds while the
server keeps the programs running. Undo restores the task and its subtasks,
even if you lose connection and reconnect in time. Closing another task
replaces the bar, so you can't undo the earlier one from the phone. If the
server stays unreachable for a minute, the task returns with a message. Close
appears once the server's `rex-rune-mobile` helper is updated, but on a Rex
server below API 33 the task isn't closed and returns with the same message.

You read a question in the terminal. Its choices sit in one row of buttons
under the terminal. Each button shows a number and the first words of the
choice. If the question's text has scrolled off the screen, it appears above
the choices. While a question is open or the keyboard is up, the app hides the
agent's own empty prompt and status lines to leave room for its text.

Tap a choice to send it. The app stays on that task so you see the agent take
the answer. The task keeps its place in the list, marked "Answered", until you
go to another task. If the agent asks something else after your answer, an
unpinned task moves to the end of "Needs you" once you leave it, while a pinned
one stays under Pinned and goes behind the other open questions there. The
previous and next arrows step through the open questions in Pinned first and
then those in "Needs you", in list order. They wrap from the last back to the
first. If the agent replaced the question in the meantime, the app sends nothing
and says so. Tap Page in the toolbar to open the web page an agent made for its
question. It does not open on its own.

## Set up the server

On each Unix host that runs Rex, use the repository's Rust and Zig toolchain.
Run these commands from the repository root as the Rex user.

```sh
cargo build --locked --release --no-default-features --bin rex-rune-mobile
install -Dm755 target/release/rex-rune-mobile "$HOME/.local/bin/rex-rune-mobile"
```

The bridge runs over SSH on demand. It reads the local Rex Unix socket and
opens no listener. If your server uses a custom socket, set a fixed
`REX_SERVER=unix:///absolute/path` in the forced command before `exec`.

## Build the app

Use Xcode 27.3 and XcodeGen. The minimum OS is iOS or iPadOS 27.

```sh
cd ios
xcodegen generate
pins=RexRune.xcodeproj/project.xcworkspace/xcshareddata/swiftpm
mkdir -p "$pins"
cp Package.resolved "$pins/"
open RexRune.xcodeproj
```

Select the RexRune scheme. Choose your signing team and an available bundle
identifier for device builds. To try the list without a server, use a Debug
simulator build with the launch argument `-sample`.

## Connect

1. In Tasks, open Servers. Share the SSH public keys through a trusted channel.
   The private keys stay in the device's Secure Enclave. The second key is
   only for [voice notes](#take-voice-notes-on-a-server).
2. Verify the first public key with the person holding the phone. Add a separate
   entry to the Rex user's authorized keys. Replace the source and public key
   placeholders below. Keep the existing SSH source and access restrictions.
3. Obtain the server's public SSH host key through a trusted channel. Choose
   the first offered algorithm in this order — Ed25519, ECDSA P384, P256 or
   P521. In Servers, paste one line in the form
   `user@host ssh-ed25519 BASE64_PUBLIC_KEY`, check the fields and tap Connect.

```text
from="DEVICE_ADDRESS",restrict,command="exec $HOME/.local/bin/rex-rune-mobile" ecdsa-sha2-nistp256 DEVICE_PUBLIC_KEY
```

Treat this as shell access. The phone can submit commands to existing terminals and
start project tasks. Grant access only to devices you trust with that account.
A changed host key requires verification and adding the server again.
Removing a server from the phone clears its local configuration. To retire a
device, remove its own authorized key on every server after verifying its identity.

## Start a task

Touch and hold the app icon and choose New Task. In Tasks, Search and New Task
are round buttons to the left and right of the record button. On iPhone, the
list has no bar at the top. On an unfolded iPhone Duo and on iPad, both buttons
sit beside the record button too, while Servers stays in the bar at the top. You
can also touch and hold a task to use its server and project. An unfinished
draft keeps its original choices. Choose your server, project and harness. Every
new task starts on Claude Code, so another harness you pick applies only to that
task. Codex shows effort when the server supports it.

New Task also takes photos and a voice note, with or without text. The
microphone appears when the chosen harness can take a recording. If a project
is chosen, releasing the microphone starts the task.

Tap Start to open the new terminal. If the phone loses the confirmation, check
Tasks before trying again. Starting a task can use your agent account. It
requires an updated bridge and the server's `project_agent` action. Older
bridges still work for existing terminals.

New Task saves one draft on the device, protected while locked and excluded
from backup. That draft holds only the text and choices, not photos or
recordings. New Task clears the text when the server confirms the start or you
remove the chosen server.

## Voice notes

Tap the big record button in Tasks, talk and tap the arrow to send a voice note
to your server, where an agent in the right project starts on what you said.
Once it's sent, you're back in Tasks. The new task appears there after a few
seconds. Use X or Discard to throw the recording away. While the server is still
sorting out where a note belongs, a row at the top of Pinned says so. As soon as
the task has started, it shows up in Pinned on the phone and stands with all the
others in the desktop task list.

You can also record without opening the app. For the iPhone Action button, go to Settings > Action Button > Controls and pick Voice Note under Rex Rune. For a double tap on the back of your phone, add the Voice Note action to a new shortcut in the Shortcuts app. Then choose that shortcut in Settings > Accessibility > Touch > Back Tap > Double Tap. On an Apple Watch Ultra, choose Control in the watch's Settings > Action Button and pick Voice Note under Rex Rune. The first press starts recording and the second one sends it. On your iPhone you can also tap the recording in the Dynamic Island or on the Lock Screen to send it.

Your watch hands recordings to your iPhone, which sends voice notes on to your server even while your phone is locked. When you send a recording from your watch, the app shows "Sent to your iPhone" for a second, then closes on its own and takes you back to your watch face. If handing it over fails, the app stays open. Your watch keeps the recording and sends it the next time you open the app. If your server can't be reached, your iPhone keeps the recording and sends it the next time the app connects.

### Take voice notes on a server

Put `drop.json` beside the server's `voice.json`, in Rex Rune's settings
folder. Its `command` starts the agent. The bridge calls it with one more
argument, the folder that holds the recording as `note.m4a`. The phone keeps
the recording until the command exits with 0, so it has to return within
seconds. Without the file the app sends the server nothing. The app discards a
recording that reaches 15 minutes, as somebody forgot it or pressed the button
by accident.

```json
{ "command": ["/usr/local/bin/my-voice-notes"] }
```

While a note is being sorted out, a row at the top of Pinned says so. That row
goes away after 90 seconds or as soon as the new task's agent reports the
status record `rex-rune/voice`. The app pins the task only if its agent also
reports `rex-rune/phone`. If your command starts the agent through the
`project_agent` action, passing `phone = true` takes care of it. Otherwise your
command has to make sure the agent reports it.

The key of the terminals needs an unlocked device. For notes from a locked
iPhone, authorize the second key that Servers shares, with its options and the
phone's address. Its command takes one recording and shows no terminal.
`REX_SERVER=none` keeps an older bridge, which ignores `drop`, from opening the
terminals with this key.

```text
from="DEVICE_ADDRESS",restrict,command="REX_SERVER=none exec $HOME/.local/bin/rex-rune-mobile drop" ecdsa-sha2-nistp256 DEVICE_NOTES_KEY
```

Anyone who holds the locked phone can then give your agents a task. After a
restart, unlock the phone once before this key works.

## Using the terminal

Send pastes the reply and presses Enter. On the Duo outer display, the reply
field spans the screen. The back and ... buttons sit on the right, plus Page
when an agent's question has a web page. The ... menu puts the arrow keys in one
row at the top with Enter below them, followed by Escape, Tab, Ctrl+C, Page up,
Page down, Fit to screen and the task actions. The menu stays open while you tap
arrows so you can press one several times. Tapping Enter closes it. On other
displays, the keyboard menu holds the terminal keys, including Backspace, while
the ... menu holds the rest. To hide the keyboard, tap the button beside the
reply field or tap the terminal. While the keyboard is up, the app hides the top
tabs so more lines fit.

Tap the plus beside the reply field to add up to four photos from the library
or the camera. The app shrinks them to 2048 pixels. Hold the microphone to
talk and release to send. Slide away to cancel. A tap records hands-free until
the next tap. Switching tasks cancels recording. An unsent reply keeps its
text, photos and recording.

Photos and voice notes upload in small parts so the terminal and your replies
don't wait for a file to finish. An upload picks up where it left off after a
lost connection or when you send the same photo again, but if nothing gets
through for five minutes everything stays in the reply field. A voice note
recorded without choosing a task needs the updated `rex-rune-mobile` helper on
the server and stays on the phone until it arrives.

Codex with Astra and Antigravity with Gemini listen to the recording
themselves. For other agents, the bridge reads `note` from `voice.json` in Rex
Rune's settings folder on the server, the same file the desktop uses for
[voice notes](../docs/configuration.md#voice-notes). Without it, no microphone
appears for them. The bridge saves recordings and photos in
`~/.cache/tasks/rex-phone` on the server and sends their paths. Rex does not
transcribe.

While the phone shows a terminal, that terminal uses the phone's width and
height on the server so no line is cut off. A desktop viewing the same
terminal sees that size too. The terminal takes the new size after you fold,
unfold or turn the device. The keyboard never changes the size of the program.
The terminal returns to its previous size when you leave the task, close the
app or lose the connection, unless someone else resized it in the meantime.
Turn off Fit to screen in the menu to stop resizing and scroll in both
directions.

Pinch to change the text size. Drag to scroll, including inside programs that
scroll themselves. Web links open in Safari. Paths to files on the server open
in the app if the file exists and is at most 5 MB.

The server owns the colors. The phone shows text, bold and cursor color.
Images, mouse reporting and a raw keystroke mode are outside this version.
Older bridges still work for text replies. They show no questions, photos,
recordings or links and do not resize the terminal.

When the app starts fresh, such as after an update or after iOS ends it, the
last task list appears at once with a small "1 reconnecting" at the bottom
until the servers update it by sending only the tasks that changed. You can't
answer a question until its server is back because its agent may already have
an answer. On an unfolded iPhone Duo or an iPad, the first open question opens
beside the list only once its server has answered. Each time you leave the app,
the phone saves the list in a file protected while locked and excluded from
backup, which also drops the tasks of any server you removed. That file holds
what the task list shows, never the contents of a terminal.

When the connection drops or goes quiet for 15 seconds, the app reconnects on
its own and keeps trying every few seconds. It also checks right away when the
phone switches networks. It stops only if the server's host key changed or the
server rejects the phone's key. While the connection is down, the task list and
the last view of the terminal stay on screen, slightly dimmed, with
"Reconnecting" or "Offline" at the top. Tap that to try now. In the background,
the connection stays open for 20 seconds and the terminal returns to its
previous size at once.

A reply you send while disconnected goes out once the server is back. The
bridge tracks each reply's ID so it types the reply only once, even if the
phone sends it again. After five minutes without an answer, the app gives up
and asks you to check the terminal. Keys like Enter or the arrows are never
sent later, because they could hit a different screen. With an older bridge, a
lost reply isn't sent again. Check the terminal first. Replies stay in memory,
so they're gone when iOS ends the app. Pin, snooze and which tasks you've
opened are local to this app. Opening a terminal never creates a session.

## Check the build

From the repository root, run the bridge against a private Rex server.

```sh
timeout 30 python3 ios/bridge/test.py target/release/rex-rune-mobile
```

Before and after a change to the messages between the app and the bridge,
measure them on a good, a mobile, a weak and a plane network. It takes about
six minutes. `--profile weak` runs one of them and `--json` prints JSON.

```sh
python3 ios/bridge/network.py target/release/rex-rune-mobile
```

From `ios/`, run the app tests on your own simulator.

```sh
xcodebuild -scheme RexRune -destination "platform=iOS Simulator,id=$UDID" test
```

Open a task, enter a draft and switch between the two Duo displays. Check that
the sidebar selection, draft and terminal contents survive. Repeat with the
keyboard hidden.

Rex Rune uses the icon of the official Rex app. `App/AppIcon.icon` holds its
layers and opens in Icon Composer. See
[where they come from](../resources/icons/README.md).
