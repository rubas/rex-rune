# Rex Rune for iPhone and iPad

Open a task to give its terminal the whole screen. On iPhone Duo, unfold and
tap the sidebar button to bring up the task list. Your selection, draft and
connection stay in place when you fold the phone again.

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

1. In Tasks, open Servers. Share the SSH public key through a trusted channel.
   The private key stays in the device's Secure Enclave.
2. Verify the public key with the person holding the phone. Add a separate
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

Touch and hold the app icon and choose New Task. In Tasks you can also tap
the plus or touch and hold a task to use its server and project. An unfinished
draft keeps its original choices. Choose your server, project and harness.
Codex shows effort when the server supports it.

Tap Start to open the new terminal. If the phone loses the confirmation,
check Tasks before trying again. Starting a task can use your agent account.
It requires an updated bridge and the server’s `project_agent` action.
Older bridges still work for existing terminals.

New Task saves one draft on the device, protected while locked and excluded
from backup. It clears the text when the server confirms the start or you
remove the chosen server.

## Using the terminal

Send pastes the reply and presses Enter. On the Duo outer display,
the reply field spans the screen. Tap an arrow or Enter on the right.
When the keyboard opens, the arrows move into the menu with Page up,
Page down and task actions. A longer draft moves Enter there too.
On other displays, the keyboard menu also offers Escape, Tab, Backspace and Ctrl+C.
Scroll the grid in either direction.

When an Astra task offers a microphone, tap it to record. Tap Send to send the
audio or Cancel to discard it. Switching tasks cancels recording. The host
saves the M4A in `~/.cache/tasks/rex-voice` and sends its path to the agent.
Rex does not transcribe it. Older bridges still accept typed replies.

The server owns the grid size and colors.
The phone shows text, bold and cursor color. Images,
mouse reporting and a raw keystroke mode are outside this version.

Pin and snooze are local to this app. Terminal replies stay in memory. Going into the
background disconnects SSH. After a lost confirmation, check the terminal
before resending. The app never retries input or creates a session on attach.

## Check the build

From the repository root, run the bridge against a private Rex server.

```sh
timeout 30 python3 ios/bridge/test.py target/release/rex-rune-mobile
```

From `ios/`, run the app tests on your own simulator.

```sh
xcodebuild -scheme RexRune -destination "platform=iOS Simulator,id=$UDID" test
```

Open a task, enter a draft and switch between the two Duo displays. Check that
the sidebar selection, draft and terminal contents survive. Repeat with the
keyboard hidden. The app icon uses the desktop code symbol. Refresh it with
`rsvg-convert AppIcon.svg > App/Assets.xcassets/AppIcon.appiconset/AppIcon.png`.
