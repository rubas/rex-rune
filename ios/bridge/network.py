"""Measure what a bad mobile network does to the connection between the phone and its server.

    python3 ios/bridge/network.py target/release/rex-rune-mobile [--profile weak] [--json]
    python3 ios/bridge/network.py --check

It takes the real path. A private Rex server runs about 50 terminals, a private sshd starts the
bridge, and an ssh client stands in for the phone behind a proxy that behaves like the network.
--check tests only that proxy. The proxy ends TCP on both sides, so a lost packet shows as
delay and never slows the sender down.
"""
import argparse
import asyncio
import contextlib
import json
import os
from pathlib import Path
import random
import re
import shlex
import signal
import socket
import statistics
import struct
import subprocess
import sys
import threading
import time
from collections import Counter, deque

# Nothing stays behind, also not the compiled imports.
sys.dont_write_bytecode = True
from test import Copy, fixture  # noqa: E402

sys.path.append(str(Path(__file__).resolve().parents[2] / "scripts"))
import private_sockets  # noqa: E402
import private_ssh  # noqa: E402

# One way and both ways alike: delay and jitter in seconds, bits per second.
PROFILES = dict(
    good=dict(delay=.02, jitter=0, rate=50e6),
    mobile=dict(delay=.06, jitter=.03, rate=2e6),
    weak=dict(delay=.15, jitter=.08, rate=400e3),
    plane=dict(delay=.7, jitter=.3, rate=250e3),
)
PACKET = 1448


class Line:
    """One direction of a connection: a buffer, the slow link behind it, then the way there."""

    def __init__(self, network, name, rate):
        self.network, self.name, self.rate = network, name, rate / 8
        self.start = self.free = network.clock()
        self.packets, self.arrived = deque(), asyncio.Event()

    def jitter(self, at):
        """The same in every run. It moves slowly enough that no packet overtakes another."""
        if not self.network.jitter:
            return 0
        step, part = divmod((at - self.start) / (3 * self.network.jitter), 1)
        before, after = (random.Random(f"{self.name} {step + i}").uniform(-1, 1) for i in (0, 1))
        return self.network.jitter * (before + (after - before) * part)

    def held(self):
        """The bytes in front of the link, and those that the receiver doesn't take."""
        now = self.network.clock()
        late = 0
        for due, data in self.packets:
            if due > now:
                break
            late += len(data)
        return late + max(0, self.free - now) * self.rate

    async def take(self, source):
        data = True
        while data:
            while self.held() + PACKET > self.network.buffer:
                await asyncio.sleep(.002)
            data = await asyncio.get_running_loop().sock_recv(source, PACKET)
            self.free = max(self.free, self.network.clock()) + len(data) / self.rate
            due = self.free + self.network.delay + self.jitter(self.free)
            self.packets.append((due, data))
            self.arrived.set()

    async def give(self, sink):
        data = True
        while data:
            while not self.packets:
                self.arrived.clear()
                await self.arrived.wait()
            due, data = self.packets[0]
            await self.network.until(due)
            await asyncio.get_running_loop().sock_sendall(sink, data)
            self.packets.popleft()
            self.network.passed[self.name] += len(data)
        sink.shutdown(socket.SHUT_WR)


class Network:
    """A TCP proxy to a local port. Its methods are for the thread of the test."""

    def __init__(self, target, *, delay=0, jitter=0, rate=1e9, up=None, buffer=256 << 10):
        self.target, self.delay, self.jitter = target, delay, jitter
        self.rates, self.buffer = dict(down=rate, up=up or rate), buffer
        self.passed = dict(down=0, up=0)
        self.port = 0
        self.stalled = self.behind = 0
        self.connections = set()
        self.listener = self.accepting = None
        self.loop = asyncio.new_event_loop()
        self.thread = threading.Thread(target=self.loop.run_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        try:
            self._run(self._refuse())
            self.accept()
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_):
        self._run(self._close())
        self.loop.call_soon_threadsafe(self.loop.stop)
        self.thread.join()
        self.loop.close()

    def stall(self, seconds):
        """Nothing moves in either direction, also what is already on its way."""
        async def stall():
            now = self.clock()
            self.stalled = max(self.stalled, time.monotonic() + seconds)
            self.behind = self.stalled - now
        self._run(stall())

    def cut(self):
        """Resets every connection. What is on its way is gone."""
        self._run(self._cut())

    def refuse(self):
        """Refuses new connections. The open ones stay."""
        self._run(self._refuse())

    def accept(self):
        async def accept():
            self.listener.listen()
            self.accepting = asyncio.create_task(self._accept())
        self._run(accept())

    def _run(self, work):
        return asyncio.run_coroutine_threadsafe(work, self.loop).result(10)

    def clock(self):
        """Stands still during a stall, and with it everything that waits for a time."""
        return max(time.monotonic(), self.stalled) - self.behind

    async def until(self, due):
        while (left := due - self.clock()) > 0:
            await asyncio.sleep(left + max(0, self.stalled - time.monotonic()))

    async def _refuse(self):
        if self.accepting:
            self.accepting.cancel()
            await asyncio.wait([self.accepting])
            self.accepting = None
        if self.listener:
            self.listener.close()
        # Bound without listening, it refuses and keeps the port.
        self.listener = self._socket()
        self.listener.bind(("127.0.0.1", self.port))
        self.port = self.listener.getsockname()[1]

    async def _cut(self):
        for connection in self.connections:
            connection.cancel()
        if self.connections:
            await asyncio.wait(self.connections)

    async def _close(self):
        if self.listener:
            await self._refuse()
            self.listener.close()
        await self._cut()

    @staticmethod
    def _socket():
        """With small buffers of its own, so that only the buffer of the network counts."""
        made = socket.socket()
        made.setblocking(False)
        made.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        for size in (socket.SO_RCVBUF, socket.SO_SNDBUF):
            made.setsockopt(socket.SOL_SOCKET, size, 32 << 10)
        # The packets of loopback are larger than these buffers, which would add pauses.
        made.setsockopt(socket.IPPROTO_TCP, socket.TCP_MAXSEG, PACKET)
        made.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        return made

    async def _accept(self):
        while True:
            client, _ = await self.loop.sock_accept(self.listener)
            connection = asyncio.create_task(self._connection(client))
            self.connections.add(connection)
            connection.add_done_callback(self.connections.discard)

    async def _connection(self, client):
        server = self._socket()
        ended = False
        try:
            up, down = (Line(self, name, self.rates[name]) for name in ("up", "down"))
            async with asyncio.TaskGroup() as tasks:
                # The handshake of TCP, which the kernel already did without the delay.
                await self.until(up.start + 2 * self.delay)
                tasks.create_task(up.take(client))
                await self.until(up.start + 3 * self.delay)
                await self.loop.sock_connect(server, ("127.0.0.1", self.target))
                tasks.create_task(up.give(server))
                tasks.create_task(down.take(server))
                tasks.create_task(down.give(client))
            ended = True
        except* OSError:
            pass  # One end is gone, so the other one hears of it.
        finally:
            for end in (client, server):
                if not ended:
                    end.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                end.close()


class Protocol:
    """All that this script knows of the messages between the phone and the bridge."""

    # An older bridge ignores the words after its name and sends everything each time.
    command = "rex-rune-mobile sync 0A1B2C3D-0000-4000-8000-000000000001"

    def __init__(self, write, last=None):
        self.write = write
        self.copy = Copy(last and last.copy)
        # What the bridge sent of each kind.
        self.bytes = Counter()
        self.tasks, self.complete = 0, False
        self.target, self.screen = None, ""
        self.waits = False

    def receive(self, line):
        """Takes one message and says what is new, "tasks" or "screen"."""
        message = json.loads(line)
        self.bytes["tasks" if "tasks" in message else "screen" if "rows" in message else "other"] += len(line)
        message = self.copy.whole(message)
        if "n" in message:
            self.write(dict(op="took", n=message["n"]))
        if "tasks" in message:
            self.tasks = len(message["tasks"])
            self.complete = message["online"] and message["complete"]
            return "tasks"
        if "rows" in message:
            self.target = message["target"]
            self.screen = "\n".join("".join(run["text"] for run in row) for row in message["rows"])
            return "screen"
        if "accepted" in message:
            if not message["accepted"]:
                raise RuntimeError("The bridge refused a key press")
            self.waits = False

    def show(self, task, cols, rows):
        self.write(dict(op="show", id=task, cols=cols, rows=rows))

    def press(self, key):
        """Whether it goes out. The app sends no key while the last one has no answer."""
        if self.waits:
            return False
        self.waits = True
        self.write(dict(op="key", target=self.target, key=key))
        return True


class Phone:
    """An ssh client that notes when each message was here."""

    def __init__(self, ssh, log, last=None):
        self.log = log
        self.lists, self.frames = [], []
        self.changed, self.over = threading.Condition(), None
        self.protocol = Protocol(self.write, last and last.protocol)
        self.started = time.time()
        with log.open("w") as errors:
            self.process = subprocess.Popen([*ssh, self.protocol.command, *self.protocol.copy.words()], stdin=subprocess.PIPE,
                                            stdout=subprocess.PIPE, stderr=errors)
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.process.kill()
        self.process.wait()
        self.reader.join()
        self.process.stdout.close()
        with contextlib.suppress(OSError):
            self.process.stdin.close()

    def write(self, request):
        self.process.stdin.write(json.dumps(request).encode() + b"\n")
        self.process.stdin.flush()

    def read(self):
        why = "The connection ended"
        try:
            for line in self.process.stdout:
                now = time.time()
                new = self.protocol.receive(line)
                with self.changed:
                    if new == "tasks":
                        self.lists.append((now, self.protocol.tasks, self.protocol.complete))
                    elif new == "screen":
                        found = re.search(r"now (\d{13}) ms.*> keys (\d+)", self.protocol.screen, re.S)
                        shown, keys = found.groups() if found else (0, 0)
                        self.frames.append((now, int(shown) / 1000, int(keys)))
                    self.changed.notify_all()
        except Exception as error:
            why = repr(error)
        with self.changed:
            self.over = why
            self.changed.notify_all()

    def first(self, found, matches):
        """The time of the first list or frame that matches, or nothing after the limit."""
        def when():
            return next((entry[0] for entry in found if matches(*entry)), None)

        with self.changed:
            self.changed.wait_for(lambda: self.over or when(), LIMIT)
            if self.over and not when():
                raise RuntimeError(f"{self.over}. {self.log.read_text().strip()}")
            return when()


# Reports a status and waits. The one that is busy reports again every 1.5 s.
AGENT = r"""
report() { printf '\033]7501;%s\033\\' "$1"; }
text() { printf %s "$1" | base64 -w0; }
report "state=idle:id=rex-rune/title:title=$(text "$2")"
report "state=idle:id=rex-rune/model:title=$(text 'Opus 5.6')"
case $1 in
    waits)
        report "state=idle:id=ask/1:title=$(text 'Ship it now')"
        report "state=idle:id=ask/2:title=$(text 'Wait for the review')"
        report "state=idle:id=ask/why:msg=$(text 'CI is green and the review has no open comments.')"
        report "state=blocked:kind=question:id=ask:msg=$(text 'Should I merge this and deploy it?')" ;;
    works|busy) report "state=working:id=turn:msg=$(text 'Running the tests of the server')" ;;
    rests) report "state=idle:id=turn:msg=$(text 'All checks pass and the branch is pushed.')" ;;
esac
: > "$3"
step=0
while [ "$1" = busy ]; do
    read -r -t 1.5
    step=$((step + 1))
    report "state=working:id=turn:msg=$(text "Running test $step of 400")"
done
read -r
"""

# Draws like Claude Code: output that scrolls, and below it a spinner, an input and a status.
PANE = r"""
import os, select, signal, sys, time, tty
from pathlib import Path

OUTPUT = [
    ("1", "● Update the reader so that it takes one event at a time"),
    ("2", "  ⎿  Read src/connection/events.rs, 214 lines"),
    ("", "    {n:4}   let next = self.queue.pop_front();"),
    ("31", "    {n:4} - if next.is_none() {{ return Ok(()); }}"),
    ("32", "    {n:4} + let Some(event) = next else {{ break }};"),
    ("32", "    {n:4} + self.apply(event, Instant::now())?;"),
    ("", ""),
    ("1", "● The queue is empty after step {n}, so the test goes on."),
    ("", "  I run the whole suite again to see if that holds."),
    ("2", "  ⎿  test result: ok. {n} passed, 0 failed, finished in 4 s"),
]
FOOTER = 7
keys = 0
lines = 100
resized = True

def resize(*_):
    global resized
    resized = True

def output(n, cols):
    style, text = OUTPUT[n % len(OUTPUT)]
    return f"\033[{style}m{text.format(n=n)[:cols - 1]}\033[m\r\n"

def footer(tick, cols):
    spinner = "·✢✳✶✻✽"[tick % 6]
    now = time.time_ns() // 1_000_000
    return "\r\n".join([
        "", f"\033[38;5;174m{spinner} Testing…\033[2m {tick // 10} s, now {now} ms\033[m", "",
        "\033[2m" + "─" * cols + "\033[m", f"> keys {keys}", "\033[2m" + "─" * cols + "\033[m",
        "  \033[33m⏵⏵ auto mode on\033[2m, esc to interrupt\033[m"])

signal.signal(signal.SIGWINCH, resize)
tty.setraw(0)
start = time.monotonic()
tick = 0
while True:
    cols, rows = os.get_terminal_size()
    if resized:
        resized = False
        room = range(max(0, lines - rows + FOOTER), lines)
        above = "\033[2J\033[3J\033[H" + "".join(output(n, cols) for n in room)
    else:
        above = f"\r\033[{FOOTER - 1}A\033[J"
    if lines <= 100 + tick // 5:
        above += output(lines, cols)
        lines += 1
    sys.stdout.write("\033[?2026h" + above + footer(tick, cols) + "\033[?2026l")
    sys.stdout.flush()
    if not tick:
        Path(sys.argv[1]).touch()
    # A key shows at once, everything else ten times a second.
    if select.select([0], [], [], max(0, start + (tick + 1) / 10 - time.monotonic()))[0]:
        keys += os.read(0, 1024).count(b"C")
    else:
        tick += 1
"""
COLS, ROWS = 60, 45
WINDOW = 20
PRESSES = 4, 10, 16
# Enough for all that can wait in front of the slowest link.
LIMIT = 120


def load(home, api):
    """Starts the terminals. Returns how many there are and the one that draws."""
    work = home / "load"
    work.mkdir()
    shell = work / "claude"
    shell.symlink_to("/bin/bash")
    (work / "agent").write_text(AGENT)
    (work / "pane").write_text(PANE)
    kinds = ["waits", "works", "rests", "works", "rests", "rests"]
    commands = [[str(shell), str(work / "agent"), kinds[n % len(kinds)] if n else "busy",
                 f"Repair the import of step {n}", str(work / f"ready-{n}")] for n in range(47)]

    def windows(commands):
        return [{"layout": {"block": {"flavor": "com.superlogical.terminal.shell",
                                      "options": {"command": command, "cwd": str(work)}}}}
                for command in commands]

    for n in range(0, len(commands), 6):
        api("session.create", label=f"demo/project-{n // 6}", initial_windows=windows(commands[n:n + 6]))
    pane = [sys.executable, "-I", str(work / "pane"), str(work / "ready-pane")]
    made = api("session.create", label="demo/live", initial_windows=windows([pane]))
    deadline = time.monotonic() + 20
    while len(list(work.glob("ready-*"))) < len(commands) + 1:
        if time.monotonic() > deadline:
            raise RuntimeError("The terminals failed to start")
        time.sleep(.05)
    view = api("session.view", session_id=made["session_id"])
    # The fixture brings two shells.
    return len(commands) + 3, view["windows"][0]["focused_block_id"]


@contextlib.contextmanager
def server(binary, env):
    """A private sshd that starts the bridge. Yields its port and the start of the ssh command."""
    work = Path(env["HOME"], "ssh")
    work.mkdir(mode=0o700)
    pids = work / "bridges"
    force = work / "force"
    values = " ".join(shlex.quote(f"{name}={value}") for name, value in env.items())
    # The helper logs in once with "true" to see that it works.
    force.write_text(f"""#!/bin/sh
[ "$SSH_ORIGINAL_COMMAND" != true ] || exit 0
echo $$ >> {pids}
exec env -i SSH_ORIGINAL_COMMAND="$SSH_ORIGINAL_COMMAND" {values} {shlex.quote(binary)}
""")
    force.chmod(0o755)
    started = private_ssh.start(work, force, isolated=True)
    if isinstance(started, str):
        raise RuntimeError(started)
    process, port, _ = started
    try:
        yield port, [str(work / "bin/ssh"), "-o", "ConnectTimeout=60",
                     "-o", f"HostKeyAlias=[127.0.0.1]:{port}"]
    finally:
        private_ssh.stop(process)
        for pid in map(int, pids.read_text().split() if pids.exists() else []):
            end(pid, binary)


def end(pid, binary):
    """Waits for a bridge, which gives the terminal its size back, and stops it if it stays."""
    deadline = time.monotonic() + 5
    while os.path.realpath(f"/proc/{pid}/exe") == binary:
        if time.monotonic() > deadline:
            with contextlib.suppress(ProcessLookupError):
                os.kill(pid, signal.SIGKILL)
            return
        time.sleep(.05)


def ages(frames, start, end):
    """How old the picture on the phone is, every 10 ms."""
    shown, coming, found = 0, deque(frames), []
    for step in range(round((end - start) * 100)):
        now = start + step / 100
        while coming and coming[0][0] <= now:
            shown = coming.popleft()[1] or shown
        found.append(now - shown)
    return found


def measure(binary, profile):
    with (fixture() as (env, api), server(binary, env) as (port, ssh)):
        count, pane = load(Path(env["HOME"]), api)
        # Let the reports reach the server.
        time.sleep(1)
        with (Network(port, **PROFILES[profile]) as network,
              Phone([*ssh, "-p", str(network.port), "127.0.0.1"], Path(env["HOME"], "ssh.log")) as phone):
            first = phone.first(phone.lists, lambda _, tasks, complete: tasks)
            whole = phone.first(phone.lists, lambda _, tasks, complete: complete and tasks == count)
            if whole is None:
                raise RuntimeError(f"No complete list of {count} tasks, but {phone.lists[-1:]}")
            # He taps a task soon after the list is there, also while the bridge still sends more.
            time.sleep(1)
            asked = time.time()
            phone.protocol.show(pane, COLS, ROWS)
            start = phone.first(phone.frames, lambda _, shown, keys: shown)
            if start is None:
                raise RuntimeError("No frame")
            before = network.passed["down"]
            pressed = []
            for after in PRESSES:
                time.sleep(max(0, start + after - time.time()))
                at = time.time()
                if phone.protocol.press("arrow_right"):
                    pressed.append(at)
            time.sleep(max(0, start + WINDOW - time.time()))
            if phone.over:
                raise RuntimeError(phone.over)
            end, passed = time.time(), network.passed["down"] - before
            shows = [phone.first(phone.frames, lambda _, shown, keys: keys >= n)
                     for n in range(1, len(pressed) + 1)]
            seen = [when and round(when - at, 3) for when, at in zip(shows, pressed)]
            frames = [entry for entry in phone.frames if entry[0] < end]
            old = ages(frames, start, end)
            # He was away for a moment. The app shows the same terminal again.
            network.cut()
            time.sleep(2)
            with Phone([*ssh, "-p", str(network.port), "127.0.0.1"], Path(env["HOME"], "ssh.log"), phone) as again:
                again.protocol.show(pane, COLS, ROWS)
                back = again.first(again.lists, lambda _, tasks, complete: complete and tasks == count)
                seen_again = again.first(again.frames, lambda _, shown, keys: shown)
                if None in (back, seen_again):
                    raise RuntimeError("The next connection brought no list or no frame")
                after = dict(again_list=round(back - again.started, 3),
                             again_frame=round(seen_again - again.started, 3),
                             list_bytes=phone.protocol.bytes["tasks"], again_bytes=again.protocol.bytes["tasks"])
            return dict(
                first_list=round(first - phone.started, 3),
                complete_list=round(whole - phone.started, 3), first_frame=round(start - asked, 3),
                bytes_per_second=round(passed / (end - start)),
                age_median=round(statistics.median(old), 3), age_worst=round(max(old), 3),
                frames_per_second=round(len(frames) / (end - start), 1),
                key=None if None in seen else statistics.median(seen), keys=seen, **after)


COLUMNS = dict(first_list="first list s", complete_list="full list s", first_frame="first frame s",
               bytes_per_second="down B/s", age_median="age s", age_worst="worst age s",
               frames_per_second="frames/s", key="key s", again_list="list again s",
               again_frame="frame again s", again_bytes="list again B")


def table(results):
    lines = [["profile", *COLUMNS.values()]]
    for profile, result in results.items():
        lines.append([profile, *(f"over {LIMIT}" if result[name] is None else
                                 str(result[name]) if name in ("bytes_per_second", "again_bytes") else
                                 f"{result[name]:.2f}" for name in COLUMNS)])
    widths = [max(map(len, column)) for column in zip(*lines)]
    return "\n".join("  ".join(cell.rjust(width) for cell, width in zip(line, widths))
                     for line in lines)


def check():
    """The proxy itself, against a server that sends back what it gets."""
    def echo(peer):
        with peer, contextlib.suppress(ConnectionError):
            while data := peer.recv(1 << 16):
                peer.sendall(data)

    def serve(listener):
        with contextlib.suppress(OSError):
            while True:
                threading.Thread(target=echo, args=[listener.accept()[0]], daemon=True).start()

    def connect(network):
        return socket.create_connection(("127.0.0.1", network.port), timeout=20)

    def read(peer, size=None):
        data = bytearray()
        while (size is None or len(data) < size) and (more := peer.recv(1 << 16)):
            data += more
        return bytes(data)

    def ping(peer):
        start = time.monotonic()
        peer.sendall(b"ping")
        assert read(peer, 4) == b"ping"
        return time.monotonic() - start

    def near(value, wanted, slack):
        assert abs(value - wanted) < slack, (value, wanted)

    with socket.create_server(("127.0.0.1", 0)) as listener:
        threading.Thread(target=serve, args=[listener], daemon=True).start()
        target = listener.getsockname()[1]

        # Every byte in order, at the speed of the link, also with jitter and stalls.
        data = random.Random(1).randbytes(5_000_000)
        with Network(target, delay=.02, jitter=.015, rate=20e6) as network, connect(network) as peer:
            def send():
                peer.sendall(data)
                peer.shutdown(socket.SHUT_WR)
            start = time.monotonic()
            sender = threading.Thread(target=send, daemon=True)
            sender.start()
            for _ in range(3):
                time.sleep(.2)
                network.stall(.2)
            assert read(peer) == data
            near(time.monotonic() - start, len(data) * 8 / 20e6 + .6 + 6 * .02, .3)
            sender.join()

        # One way at a time.
        with Network(target, delay=.1, rate=4e6, up=1e6) as network, connect(network) as peer:
            near(ping(peer), .4, .03)
            near(ping(peer), .2, .02)
            start = time.monotonic()
            peer.sendall(bytes(125_000))
            read(peer, 125_000)
            near(time.monotonic() - start, 1.2, .08)
            network.stall(.5)
            near(ping(peer), .7, .03)

            # Nobody can connect, and the open connection stays.
            network.refuse()
            for _ in range(2):
                try:
                    connect(network).close()
                    raise AssertionError("It has to refuse")
                except ConnectionRefusedError:
                    pass
            near(ping(peer), .2, .02)
            network.accept()
            with connect(network) as other:
                ping(other)
                network.cut()
                for end in (peer, other):
                    try:
                        assert not end.recv(1), "It has to be gone"
                    except ConnectionResetError:
                        pass
            with connect(network) as other:
                ping(other)

        # A full buffer holds the sender back, in front of the link and of a slow receiver.
        for rate in (8e3, 1e9):
            with Network(target, rate=rate, buffer=64 << 10) as network, connect(network) as peer:
                peer.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 32 << 10)
                peer.settimeout(1)
                sent = 0
                with contextlib.suppress(TimeoutError):
                    while sent < 100 << 20:
                        sent += peer.send(bytes(1 << 14))
                assert 64 << 10 < sent < 20 << 20, (rate, sent)
    print("Passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("binary", nargs="?", help="the bridge, rex-rune-mobile")
    parser.add_argument("--profile", choices=PROFILES, help="only this network")
    parser.add_argument("--json", action="store_true", help="print JSON instead of a table")
    parser.add_argument("--check", action="store_true", help="test only the proxy")
    args = parser.parse_args()
    # So that timeout(1) leaves nothing behind either.
    private_sockets.exit_on_sigterm()
    if args.check:
        return check()
    if not args.binary:
        parser.error("name the bridge")
    binary = str(Path(args.binary).resolve(strict=True))
    results = {profile: measure(binary, profile)
               for profile in ([args.profile] if args.profile else PROFILES)}
    print(json.dumps(results, indent=2) if args.json else table(results))


if __name__ == "__main__":
    main()
