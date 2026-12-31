"""Exercise the mobile bridge against a private server and disposable shells."""
import base64
import contextlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from concurrent.futures import Future, ThreadPoolExecutor


@contextlib.contextmanager
def fixture(projects=False):
    with tempfile.TemporaryDirectory() as folder, contextlib.ExitStack() as cleanup:
        root = Path(folder)
        env = dict(PATH=os.environ["PATH"], HOME=folder, TMPDIR=folder)
        for name in ("CONFIG_HOME", "STATE_HOME", "RUNTIME_DIR", "CACHE_HOME"):
            directory = root / name
            directory.mkdir(mode=0o700)
            env["XDG_" + name] = str(directory)
        path = root / "s"
        endpoint = "unix://" + str(path)
        config = Path(__file__).with_name("fixture.lua").resolve() if projects else "/dev/null"
        server = subprocess.Popen(
            ["rex", "server", "run", "--listen", endpoint, "--restore=false",
             "--config", str(config), "--state-dir", str(root / "state")],
            env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        def stop():
            server.terminate()
            server.wait(timeout=5)
        cleanup.callback(stop)
        start = time.monotonic()
        while not path.exists():
            if server.poll() is not None or time.monotonic() - start > 5:
                raise RuntimeError("Private Rex failed to start")
            time.sleep(.02)
        def api(method, **args):
            return json.loads(subprocess.check_output(
                ["rex", "--autostart=false", "--server", endpoint, "api", "call",
                 method, json.dumps(args)], env=env, timeout=5))
        def layout(project):
            cwd = root / project
            cwd.mkdir()
            return {"block": {"flavor": "com.superlogical.terminal.shell",
                              "options": {"shell": "/bin/sh", "cwd": str(cwd)}}}
        api("session.create", label="Atlas", initial_windows=[{"layout": layout("Atlas")}])
        api("session.create", label="Studio", initial_windows=[
            {"window_label": "Window favorite", "layout": layout("Studio")}])
        yield dict(env, REX_SERVER=endpoint), api


class Copy:
    """What the phone has already, so that the bridge sends only what changed."""

    def __init__(self, last=None):
        self.took, self.rows = 0, []
        self.tasks, self.order = (dict(last.tasks), last.order) if last else ({}, [])

    def words(self):
        """What the phone says about it when it connects again."""
        return ["".join(self.tasks[id].get("tag", "") for id in self.order)] * bool(self.order)

    def whole(self, message):
        if "n" not in message:
            return message
        assert message["n"] == self.took + 1
        self.took += 1
        if "tasks" in message:
            self.tasks.update((task["id"], task) for task in message["tasks"])
            if message["order"] is not None:
                self.order = message["order"]
            message["tasks"] = [self.tasks[id] for id in self.order]
        else:
            new, count = iter(message["rows"]), len(message["rows"]) + sum(s[2] for s in message["same"])
            old = {at + i: self.rows[row + i] for at, row, rows in message["same"] for i in range(rows)}
            self.rows = message["rows"] = [old[y] if y in old else next(new) for y in range(count)]
        return message


class Bridge:
    """The phone. With `sync` it keeps a copy, as the app does now. Older apps get everything."""

    def __init__(self, binary, env, sync=False, device=None, last=None):
        self.epoch, self.listed = None, False
        self.sync, self.copy = sync, Copy(last)
        words = [*["sync"] * sync, *[device] * bool(device), *self.copy.words()]
        self.process = subprocess.Popen([binary, *words], env=env, text=True,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.process.stdin.close()
        self.process.wait(timeout=5)
        assert self.process.returncode == 0

    def send(self, **request):
        print(json.dumps(request), file=self.process.stdin, flush=True)

    def receive(self, predicate):
        for line in self.process.stdout:
            message = json.loads(line)
            # Until the bridge knows all tasks, it says only that it is here.
            self.listed = self.listed or bool(message.get("complete"))
            assert ("n" in message) == (self.sync and ("rows" in message or "tasks" in message and self.listed)), message
            message = self.copy.whole(message)
            if self.copy.took:
                self.send(op="took", n=self.copy.took)
            if "tasks" in message:
                self.epoch = message.get("projects")
            if predicate(message):
                return message
        raise AssertionError("Premature EOF")

    def upload(self, data):
        """In parts, like the app. The bridge says how much it has."""
        name, size = str(uuid.uuid4()), None
        while size != len(data):
            part = data[size:size + 5] if size is not None else b""
            self.send(op="part", file=name, at=size or 0, bytes=base64.b64encode(part).decode())
            size = self.receive(lambda m: m.get("got") == name)["size"]
        return name


# Asks a question with two choices.
ASKS = r"""
report() { printf '\033]7501;%s\033\\' "$1"; }
text() { printf %s "$1" | base64 -w0; }
ask() {
    report "state=idle:id=ask/1:title=$(text 'Ship it')"
    report "state=idle:id=ask/2:title=$(text 'Wait')"
    report "state=idle:id=ask/why:msg=$(text 'CI is green.')"
    report "state=blocked:kind=question:id=ask:msg=$(text "$1")"
}
report "state=idle:id=rex-rune/phone:title=$(text 1)"
ask 'Ship now?'
"""

# It asks, takes a line at a time and says what it got. The terminal passes on each key, as to an
# agent with a prompt.
AGENT = r"""
stty -icanon
""" + ASKS + r"""
while read -r line; do
    case $line in
        size) stty size ;;
        links) printf '%s\n' "See https://example.com/a and $HOME/notes.txt or /no/such.txt" ;;
        works) report "state=working" ;;
        ends) report "state=clear:id=ask"; report "state=done:msg=$(text 'Shipped')" ;;
        broken) printf '%s\n' "In ($HOME/a" '  /long-' '  name.txt). More' ;;
        *) printf 'got <%s>\n' "$line" ;;
    esac
    [ "$line" != '1. Ship it' ] || ask 'And tell them?'
done
"""


def test_agent(binary, sync):
    with fixture() as (env, api):
        home = Path(env["HOME"])
        shutil.copy("/bin/bash", home / "claude")
        (home / "agent").write_text(AGENT)
        (home / "notes.txt").write_text("Remember")
        (home / "a").mkdir()
        (home / "a/long-name.txt").write_text("Broken")
        settings = home / "CONFIG_HOME/rex-rune"
        settings.mkdir()
        (settings / "voice.json").write_text(json.dumps({"note": "Read it."}))
        created = api("session.create", label="Agent", initial_windows=[{"layout": {"block": {
            "flavor": "com.superlogical.terminal.shell",
            "options": {"command": [str(home / "claude"), str(home / "agent")], "cwd": str(home)}}}}])
        block = api("session.view", session_id=created["session_id"])["windows"][0]["focused_block_id"]

        def size():
            found = api("com.superlogical.terminal.size", session_id=created["session_id"], block_id=block, args={})
            return found["columns"], found["rows"]

        before = size()
        with Bridge(binary, env, sync) as bridge:
            send, receive = bridge.send, bridge.receive

            def asks(text):
                def entry(message):
                    return next((t for t in message.get("tasks", [])
                                 if t["id"] == block and (t.get("question") or {}).get("text") == text
                                 and t["agent"]), None)
                return entry(receive(entry))

            task = asks("Ship now?")
            question = task["question"]
            assert question["choices"] == ["Ship it", "Wait"] and question["why"] == "CI is green.", question
            assert task["voice"] and task["phone"] and task["state"] == "waiting" and "." not in task["since"], task
            assert not task["beside"] and "result" not in task, task

            # He answers from the list, with no terminal open.
            for other in (dict(text="Another?"), dict(choices=["Wait", "Ship it"])):
                send(op="answer", id=block, question=dict(question, **other), text="1. Ship it")
                refused = receive(lambda m: "accepted" in m)
                assert not refused["accepted"] and refused["changed"], refused
            send(op="answer", id=block, question=question, text="1. Ship it")
            assert receive(lambda m: "accepted" in m)["accepted"]
            later = asks("And tell them?")["question"]
            send(op="answer", id=block, question=question, text="2. Wait")
            assert receive(lambda m: "accepted" in m)["changed"], "never the next question"

            # The open terminal has the phone's width.
            send(op="show", id=block, cols=50, rows=20)
            frame = receive(lambda m: "rows" in m)
            assert frame["cols"] == 50 and size() == (50, 20), "no picture in the old size"
            assert "2. Wait" not in str(frame["rows"])
            target = frame["target"]
            send(op="send", target=target, text="links")
            linked = receive(lambda m: "/no/such.txt" in "".join(
                run["text"] for row in m.get("rows", []) for run in row).replace("\n", ""))
            links = {run["link"] for row in linked["rows"] for run in row if "link" in run}
            assert links == {"https://example.com/a", str(home / "notes.txt")}, links
            send(op="read", path=str(home / "notes.txt"), file="one")
            assert base64.b64decode(receive(lambda m: m.get("file") == "one")["bytes"]) == b"Remember"
            send(op="read", path="/no/such.txt", file="two")
            assert receive(lambda m: m.get("file") == "two")["bytes"] is None
            (home / "a/out.txt").symlink_to(home / "notes.txt")
            (home / "a/link.txt").symlink_to(home / "a/long-name.txt")
            for path, inside in [("a/long-name.txt", True), ("a/out.txt", False), ("a/link.txt", False),
                                 ("a/../notes.txt", False)]:
                send(op="read", path=str(home / path), folder=str(home / "a"), file=path)
                assert (receive(lambda m: m.get("file") == path)["bytes"] is not None) == inside, path

            send(op="send", target=target, text="broken")
            broken = receive(lambda m: "name.txt). More" in "".join(
                run["text"] for row in m.get("rows", []) for run in row))
            parts = [run["text"] for row in broken["rows"] for run in row
                     if run.get("link") == str(home / "a/long-name.txt")]
            assert parts[-2:] == ["/long-", "name.txt"], parts

            send(op="send", target=target, text="works")
            receive(lambda m: any(t["beside"] and t["state"] == "waiting" and t["works"] for t in m.get("tasks", [])))

            audio, photo = b"\0\0\0\x18ftypM4A", b"\xff\xd8\xff"
            files = dict(audio=base64.b64encode(audio).decode(), photos=[base64.b64encode(photo).decode()])
            if sync:
                files = dict(audio=dict(file=bridge.upload(audio)), photos=[dict(file=bridge.upload(photo))])
            send(op="answer", id=block, question=later, text="Look", files=files)
            assert receive(lambda m: m.get("accepted"))
            told = receive(lambda m: "Read it." in str(m.get("rows")))
            assert "got <Look>" in str(told["rows"]) and "Photo 1: " in str(told["rows"])
            assert len(list((home / ".cache/tasks/rex-phone").iterdir())) == 2
            send(op="send", target=target, text="ends")
            receive(lambda m: any(t["state"] == "ready" and t.get("result") for t in m.get("tasks", [])))

            send(op="show", id=None)
            deadline = time.monotonic() + 5
            while size() != before:
                assert time.monotonic() < deadline, "the terminal gets its own size back"
                time.sleep(.02)
            send(op="show", id=block, cols=50, rows=20)
            receive(lambda m: m.get("cols") == 50)
        assert size() == before, "also when the phone goes away"

        # At any moment, also before the first picture in the new size, and with nobody reading.
        def knows(message):
            return any(t["id"] == block for t in message.get("tasks", []))

        for wait in (0, .003, .01, .03, .1, .3):
            with Bridge(binary, env, sync) as bridge:
                bridge.receive(knows)
                bridge.send(op="show", id=block)
                bridge.receive(lambda m: m.get("target", {}).get("id") == block)
                bridge.send(op="show", id=block, cols=50, rows=20)
                time.sleep(wait)
            assert size() == before, wait
        bridge = Bridge(binary, env, sync)
        bridge.receive(knows)
        bridge.send(op="show", id=block, cols=50, rows=20)
        bridge.receive(lambda m: m.get("cols") == 50)
        bridge.process.stdout.close()
        bridge.send(op="read", path="/no/such.txt", file="gone")
        assert bridge.process.wait(timeout=5) != 0
        bridge.process.stdin.close()
        assert size() == before, "nobody reads"


def test_shell(binary):
    """A question that a shell shows, in whatever name, has no answer that the shell could run."""
    with fixture() as (env, api):
        home = Path(env["HOME"])
        (home / "text").write_text(ASKS + 'report "state=idle:id=name:app=antigravity"\n')
        session = api("session.list")["sessions"][0]["session_id"]
        block = api("session.view", session_id=session)["windows"][0]["focused_block_id"]

        def terminal(method, **args):
            return api("com.superlogical.terminal." + method, session_id=session, block_id=block, args=args)

        terminal("input", parts=[dict(paste=f". {home}/text"), dict(key="enter")])
        with Bridge(binary, env) as bridge:
            def waits(message):
                return next((t for t in message.get("tasks", []) if t["id"] == block and t["state"] == "waiting"), None)

            task = waits(bridge.receive(waits))
            assert not task["agent"] and "question" not in task, task
            stamp = next(r["updated_at"] for r in terminal("program_status")["records"] if r.get("id") == "ask")
            question = dict(record="ask", stamp=stamp, text="Ship now?", choices=["Ship it", "Wait"])
            bridge.send(op="answer", id=block, question=question, text="1. Ship it; touch $HOME/ran")
            assert not bridge.receive(lambda m: "accepted" in m)["accepted"]
            bridge.send(op="send", id=block, agent=True, text="touch $HOME/ran")
            assert not bridge.receive(lambda m: "accepted" in m)["accepted"]
        # The shell takes the next line only after all that came before it.
        terminal("input", parts=[dict(paste="touch $HOME/last"), dict(key="enter")])
        deadline = time.monotonic() + 5
        while not (home / "last").exists():
            assert time.monotonic() < deadline
            time.sleep(.02)
        assert not (home / "ran").exists()


def test_drop(binary):
    """The key for voice notes hands in a recording and can do nothing else."""
    with fixture() as (env, api):
        home = Path(env["HOME"])
        config = home / "CONFIG_HOME/rex-rune/drop.json"
        note = dict(drop="0A1B2C3D-0000-4000-8000-000000000001",
                    audio=base64.b64encode(b"\0\0\0\x18ftypM4A").decode())

        def hand_in(line, *args, before=(), **more):
            lines = "".join(json.dumps(line) + "\n" for line in [*before, line])
            done = subprocess.run([binary, *args], env=dict(env, **more), input=lines,
                                  text=True, capture_output=True, timeout=10)
            return [json.loads(answer) for answer in done.stdout.splitlines()], done.returncode

        def flagged():
            with Bridge(binary, env) as bridge:
                return bridge.receive(lambda m: "online" in m)["drops"]

        assert not flagged()
        answers, code = hand_in(note, "drop")
        assert not answers and code != 0, "without a command the phone keeps it"
        config.parent.mkdir()
        taker = home / "taker"
        taker.write_text('#!/bin/sh\n[ -e "$HOME/ready" ] || exit 1\nsleep 1\necho "$1" >> "$HOME/taken"\n')
        taker.chmod(0o755)
        config.write_text(json.dumps(dict(command=[str(taker)])))
        assert flagged()
        answers, code = hand_in(note, "drop")
        assert not answers and code != 0, "the command failed, so the phone keeps it"
        (home / "ready").touch()
        # The last attempt can still run when the phone tries again.
        with ThreadPoolExecutor() as pool:
            tries = [pool.submit(hand_in, note, *args, **more) for args, more in [
                (["drop"], {}), ([], dict(SSH_ORIGINAL_COMMAND="rex-rune-mobile drop")),
                (["drop"], dict(SSH_ORIGINAL_COMMAND="rex-rune-mobile", REX_SERVER="none"))]]
        for answers, code in map(Future.result, tries):
            assert answers == [{"dropped": note["drop"]}] and code == 0, answers
        folder, = (home / "taken").read_text().splitlines()
        assert Path(folder, "note.m4a").read_bytes()[4:8] == b"ftyp"
        for line in (dict(op="projects", epoch=1), dict(op="show", id=None), dict(note, drop="../" * 12),
                     dict(drop=note["drop"][:-1] + "2"),
                     dict(drop=note["drop"][:-1] + "2", audio=base64.b64encode(b"#!/bin/sh").decode())):
            answers, code = hand_in(line, "drop")
            assert not answers and code != 0, line
        assert len((home / "taken").read_text().splitlines()) == 1

        # In parts. The first connection ends in the middle.
        sound, name = b"\0\0\0\x18ftypM4A" + bytes(100), "0a1b2c3d-0000-4000-8000-000000000009"
        first, second = (dict(op="part", file=name, at=at, bytes=base64.b64encode(sound[at:end]).decode())
                         for at, end in ((0, 50), (50, len(sound))))
        assert hand_in(first, "drop") == ([dict(got=name, size=50)], 0)
        again = dict(drop="0A1B2C3D-0000-4000-8000-000000000003", audio=dict(file=name))
        answers, code = hand_in(again, "drop", before=[first, second])
        assert answers == [dict(got=name, size=50), dict(got=name, size=len(sound)),
                           dict(dropped=again["drop"])] and code == 0, answers
        folder = (home / "taken").read_text().splitlines()[-1]
        assert Path(folder, "note.m4a").read_bytes() == sound
        assert len(api("session.list")["sessions"]) == 2


def test_lost(binary):
    """The phone comes back while its last connection still hangs on."""
    phone, other = (f"0A1B2C3D-0000-4000-8000-00000000000{n}" for n in (1, 2))
    with fixture() as (env, api):
        with Bridge(binary, env, True, other) as stays:
            tasks = stays.receive(lambda m: len(m.get("tasks", [])) == 2)["tasks"]
            block, session = tasks[0]["id"], tasks[0]["session"]

            def size():
                found = api("com.superlogical.terminal.size", session_id=session, block_id=block, args={})
                return found["columns"], found["rows"]

            before = size()
            lost = Bridge(binary, env, True, phone)
            lost.receive(lambda m: len(m.get("tasks", [])) == 2)
            lost.send(op="show", id=block, cols=50, rows=20)
            target = lost.receive(lambda m: m.get("cols") == 50)["target"]
            line = dict(op="send", text="echo $((137 * 43)) >> count",
                        ticket="0a1b2c3d-0000-4000-8000-000000000003")
            lost.send(**line, target=target)
            answer = lost.receive(lambda m: "accepted" in m)
            assert answer["accepted"] and answer["ticket"] == line["ticket"]
            # More than the pipe holds, and nobody reads it anymore.
            Path(env["HOME"], "large.txt").write_text("x" * 1_000_000)
            lost.send(op="read", path=str(Path(env["HOME"], "large.txt")), file="large")
            time.sleep(.3)
            start = time.monotonic()
            with Bridge(binary, env, True, phone) as bridge:
                # It asks for its terminal before it has the list.
                bridge.send(op="show", id=block, cols=50, rows=20)
                bridge.receive(lambda m: m.get("cols") == 50)
                took = time.monotonic() - start
                assert lost.process.wait(timeout=1) == 0 and took < 2, took
                lost.process.stdin.close()
                # The new connection has other numbers for the same terminal.
                bridge.send(**line, id=block, agent=False)
                assert bridge.receive(lambda m: "accepted" in m)["accepted"], "it knows the answer"
                bridge.send(**dict(line, ticket=line["ticket"][:-1] + "4"), id=block, agent=True)
                assert not bridge.receive(lambda m: "accepted" in m)["accepted"], "the agent is gone"
                bridge.send(**dict(line, ticket=line["ticket"][:-1] + "5"), id=block, agent=False)
                assert bridge.receive(lambda m: "accepted" in m)["accepted"]
                bridge.send(op="ping")
                assert bridge.receive(lambda m: "pong" in m)
            assert size() == before
            deadline = time.monotonic() + 5
            count = Path(env["HOME"], "Atlas/count")
            while not count.exists() or len(count.read_text().split()) < 2:
                assert time.monotonic() < deadline
                time.sleep(.02)
            time.sleep(.3)
            assert count.read_text().split() == ["5891"] * 2, "the first and the last"
            assert stays.process.poll() is None, "another phone stays"


def layout(api):
    """The panes of each session, in the order of the sessions."""
    def panes(session):
        windows = api("session.view", session_id=session).get("windows", [])
        return {block["block_id"] for w in windows for layer in w["layers"] for block in layer["blocks"]}
    return {s["session_id"]: panes(s["session_id"]) for s in api("session.list")["sessions"]}


def test_close(binary):
    """He closes a task with its subtasks and takes it back, also once that bridge is gone."""
    phone = "0A1B2C3D-0000-4000-8000-000000000001"
    first, second, half, early = (f"0a1b2c3d-0000-4000-8000-00000000001{n}" for n in range(4))
    with fixture() as (env, api):
        shell = {"block": {"flavor": "com.superlogical.terminal.shell",
                           "options": {"shell": "/bin/sh", "cwd": env["HOME"]}}}
        session = api("session.create", label="Family", initial_windows=[{"layout": shell}] * 4)["session_id"]

        def panes():
            return layout(api).get(session, set())

        def size(block):
            found = api("com.superlogical.terminal.size", session_id=session, block_id=block, args={})
            return found["columns"], found["rows"]

        task, sub, other, rest = all = panes()

        def shows(wanted):
            return lambda m: "tasks" in m and {t["id"] for t in m["tasks"]} & all == wanted

        before = size(task)
        lost = Bridge(binary, env, True, phone)
        lost.receive(shows(all))
        lost.send(op="show", id=task, cols=50, rows=20)
        target = lost.receive(lambda m: m.get("cols") == 50)["target"]
        lost.send(op="send", target=target, text="kept=alive; clear")
        assert lost.receive(lambda m: "accepted" in m)["accepted"]
        lost.send(op="show")
        # One of the subtasks ended by itself in the meantime.
        close = dict(op="close", ids=[task, "block:gone", sub], ticket=first)
        lost.send(**close)
        assert lost.receive(lambda m: "closed" in m) == dict(closed=True, ticket=first)
        lost.receive(shows({other, rest}))
        assert panes() == {other, rest}
        lost.process.kill()
        lost.process.wait(timeout=5)
        lost.process.stdin.close()

        with Bridge(binary, env, True, phone) as bridge:
            def ask(answer, **request):
                bridge.send(**request)
                message = bridge.receive(lambda m: answer in m)
                assert message["ticket"] == request["ticket"], message
                return message[answer]

            bridge.receive(shows({other, rest}))
            assert ask("closed", **close), "it knows the answer"
            # An undo reaches only its own close, not the last one.
            assert ask("closed", op="close", ids=[other], ticket=second)
            assert panes() == {rest}
            assert ask("reopened", op="reopen", ticket=first)
            assert panes() == {task, sub, rest}
            bridge.receive(shows({task, sub, rest}))
            assert ask("reopened", op="reopen", ticket=second) and panes() == all
            bridge.receive(shows(all))
            assert ask("reopened", op="reopen", ticket=first) and panes() == all, "once more changes nothing"
            assert ask("closed", **close) and panes() == all, "never twice"
            assert size(task) == before
            bridge.send(op="show", id=task)
            target = bridge.receive(lambda m: "rows" in m)["target"]
            bridge.send(op="send", target=target, text="echo still-$kept")
            bridge.receive(lambda m: "still-alive" in str(m.get("rows")))

            assert not ask("closed", op="close", ids=["block:gone", other], ticket=half[:-1] + "9")
            # A bridge that ended in the middle closed some of them. They come back with the refusal.
            assert ask("closed", op="close", ids=[task, sub], ticket=half) and panes() == {other, rest}
            Path(env["XDG_STATE_HOME"], "rex-rune/tickets", half).write_text("begun")
            assert not ask("closed", op="close", ids=[task, sub], ticket=half) and panes() == all
            # He took it back before it got here.
            assert ask("reopened", op="reopen", ticket=early)
            assert not ask("closed", op="close", ids=[task], ticket=early) and panes() == all


def test_close_sessions(binary):
    """A session ends with its last pane, and the next bridge brings it back with its programs."""
    phone = "0A1B2C3D-0000-4000-8000-000000000001"
    with fixture() as (env, api):
        shell = {"block": {"flavor": "com.superlogical.terminal.shell",
                           "options": {"shell": "/bin/sh", "cwd": env["HOME"]}}}
        files = {"block": {"flavor": "com.superlogical.fs.browser"}}

        def create(label, *layouts):
            made = api("session.create", label=label, initial_windows=[{"layout": layout} for layout in layouts])
            return made["session_id"], [block for w in made["initial_windows"] for block in w["block_ids"]]

        def beside(before, after):
            return {"split": {"direction": "horizontal", "before": before, "after": after}}

        pair, (task, *subs) = create("Pair", beside(shell, shell), shell)
        # He never sees the file browser on the phone, so it doesn't close with the task beside it.
        mixed, (sub, browser) = create("Mixed", beside(shell, files))
        # Nor does a program that is in no tab, and only Rex knows about it.
        kept, (last,) = create("Kept", shell)
        hidden = api("session.new_block", session_id=kept, **shell["block"])["block_id"]
        family = [task, *subs, sub, last]
        api("com.superlogical.terminal.write", session_id=pair, block_id=task, args={"data": "kept=alive; clear\r"})

        def closes_and_comes_back(ids, ticket, left):
            before, tasks = layout(api), set(ids)
            bridge = Bridge(binary, env, True, phone)
            bridge.receive(lambda m: "tasks" in m and tasks <= {t["id"] for t in m["tasks"]})
            bridge.send(op="close", ids=ids, ticket=ticket)
            assert bridge.receive(lambda m: "closed" in m)["closed"]
            bridge.receive(lambda m: "tasks" in m and not tasks & {t["id"] for t in m["tasks"]})
            bridge.process.kill()
            bridge.process.wait(timeout=5)
            bridge.process.stdin.close()
            assert layout(api) == left(before)
            with Bridge(binary, env, True, phone) as bridge:
                bridge.send(op="reopen", ticket=ticket)
                assert bridge.receive(lambda m: "reopened" in m)["reopened"]
                bridge.receive(lambda m: "tasks" in m and tasks <= {t["id"] for t in m["tasks"]})
                assert list(layout(api).items()) == list(before.items()), "each at its place"
                bridge.send(op="show", id=task)
                target = bridge.receive(lambda m: "rows" in m)["target"]
                bridge.send(op="send", target=target, text=f"echo {ticket[-1]}-$kept")
                bridge.receive(lambda m: f"{ticket[-1]}-alive" in str(m.get("rows")))

        ticket = "0a1b2c3d-0000-4000-8000-00000000002"
        closes_and_comes_back(family, ticket + "1", lambda before: {
            **{session: panes for session, panes in before.items() if session != pair}, mixed: {browser}, kept: set()})
        # The same when nothing is left on the server.
        api("block.close", session_id=mixed, block_id=browser)
        api("block.close", session_id=kept, block_id=hidden)
        everything = [task, *(block for panes in layout(api).values() for block in panes - {task})]
        closes_and_comes_back(everything, ticket + "2", lambda _: {})


def test_again(binary):
    """The next connection brings only what the phone missed."""
    phone = "0A1B2C3D-0000-4000-8000-000000000001"

    def again(last):
        with Bridge(binary, env, True, phone, last) as bridge:
            for line in bridge.process.stdout:
                message = json.loads(line)
                if message["complete"]:
                    return bridge.copy, message, bridge.copy.whole(dict(message))["tasks"]
                assert message["tasks"] == [], "the phone keeps what it has"

    with fixture() as (env, api):
        first, sent, all = again(None)
        assert len(sent["tasks"]) == len(sent["order"]) == 2, sent
        same, sent, tasks = again(first)
        assert (sent["tasks"], sent["order"], tasks) == ([], None, all), sent
        made = api("session.create", label="Later", initial_windows=[{"layout": {"block": {
            "flavor": "com.superlogical.terminal.shell", "options": {"shell": "/bin/sh", "cwd": env["HOME"]}}}}])
        more, sent, tasks = again(same)
        assert len(sent["tasks"]) == 1 and len(sent["order"]) == 3, sent
        api("session.destroy", session_id=made["session_id"])
        assert again(more)[2] == all
        # He comes back with tags that nobody knows, as after an update of the bridge.
        more.tasks = {id: dict(task, tag="x" * 8) for id, task in more.tasks.items()}
        assert again(more)[2] == all


def test_slow(binary):
    """A phone that takes nothing for a while gets the newest picture next, not all of them."""
    with fixture() as (env, api):
        with Bridge(binary, env, True) as bridge:
            tasks = bridge.receive(lambda m: len(m.get("tasks", [])) == 2)["tasks"]
            bridge.send(op="show", id=tasks[0]["id"])
            target = bridge.receive(lambda m: "rows" in m)["target"]
            bridge.send(op="send", target=target, text="clear; for i in $(seq 1000 1100); do echo $i; done")
            bridge.receive(lambda m: "1100" in str(m.get("rows")))
            sent = 0
            # Wide rows of text that never repeats, so that a picture is large.
            loop = ("i=0; while [ $i -lt 40 ]; do i=$((i + 1)); sleep .05; clear; "
                    "head -c 1500 /dev/urandom | base64 -w70; echo end-$i; done")
            bridge.send(op="send", target=target, text=loop)
            time.sleep(4)
            for line in bridge.process.stdout:
                message = bridge.copy.whole(json.loads(line))
                sent += "rows" in message
                if "end-40" in str(message.get("rows")):
                    break
                # Only now does the phone take what waited in the pipe.
                bridge.send(op="took", n=bridge.copy.took)
            else:
                raise AssertionError("no last picture")
            assert sent < 15, sent


def test(binary, sync):
    with fixture(True) as (env, api):
        with Bridge(binary, env, sync) as bridge:
            send, receive = bridge.send, bridge.receive
            initial = receive(lambda m: "online" in m)
            assert initial["online"], "show connecting until Rex responds"
            clients = [c["info"] for c in api("client.list")["clients"]
                       if c.get("info", {}).get("label") == "iOS"]
            assert [c["kind"] for c in clients] == ["other"]
            tasks = initial["tasks"]
            if len(tasks) != 2:
                tasks = receive(lambda m: len(m.get("tasks", [])) == 2)["tasks"]
            assert {t["project"] for t in tasks} == {"Atlas", "Studio"}, tasks
            assert {t["title"] for t in tasks} == {"Atlas", "Window favorite"}, tasks
            pane = tasks[1]["id"]
            send(op="show", id=pane)
            target = receive(lambda m: m.get("target", {}).get("id") == pane)["target"]
            send(op="send", target=target, files=dict(audio="AAAAAGZ0eXBNOEE="))
            assert not receive(lambda m: "accepted" in m)["accepted"], "a shell cannot take voice notes"
            send(op="send", target=dict(target, stream=target["stream"] + 1), text="exit")
            assert receive(lambda m: "accepted" in m)["accepted"] is False
            send(op="send", target=target, text="echo $((137 * 43))")
            assert receive(lambda m: "accepted" in m)["accepted"]
            receive(lambda m: "5891" in str(m.get("rows")))
            send(op="send", target=target, text=r"printf '\033[?25l'; seq 1 99; echo $((29 * 131))")
            assert receive(lambda m: "accepted" in m)["accepted"]
            hidden = receive(lambda m: "3799" in str(m.get("rows")))
            assert hidden["cursor"] is not None, "keep the prompt in view when the cursor is hidden"
            for key in ("arrow_up", "arrow_down", "arrow_left", "arrow_right", "escape", "ctrl+c"):
                send(op="key", target=target, key=key)
                assert receive(lambda m: "accepted" in m)["accepted"], key
            send(op="scroll", target=target, lines=-60)
            receive(lambda m: "3799" not in str(m.get("rows", "3799")))
            # A program with a screen of its own that ignores the mouse gets arrow keys.
            send(op="send", target=target, text=r"printf '\033[?1049h'; cat")
            assert receive(lambda m: "accepted" in m)["accepted"]
            receive(lambda m: "rows" in m and "3799" not in str(m["rows"]))
            send(op="scroll", target=target, lines=-2)
            receive(lambda m: "^[[A^[[A" in str(m.get("rows")))
            send(op="key", target=target, key="ctrl+c")
            assert receive(lambda m: "accepted" in m)["accepted"]
            send(op="show", id=tasks[0]["id"])
            send(op="key", target=target, key="enter")
            assert receive(lambda m: "accepted" in m)["accepted"] is False
            receive(lambda m: m.get("target", {}).get("id") == tasks[0]["id"])
            assert len(api("session.list")["sessions"]) == 2
            # A phone that never asks for the catalog sees only v1 events.
            if bridge.epoch is None:
                receive(lambda m: m.get("projects") is not None)
            epoch = bridge.epoch

            def catalog():
                send(op="projects", epoch=epoch)
                return receive(lambda m: "catalog" in m)["data"]

            assert catalog()["projects"][0] == "demo/Atlas"
            launch = dict(id="one", project="demo/Atlas", agent="codex",
                          effort="xhigh", task="--keep this literal\nSecond line")
            for stale, invalid in [(epoch + 1, launch), (epoch, dict(launch, project="wrong/project")),
                                   (epoch, dict(launch, agent="claude")), (epoch, dict(launch, task=" "))]:
                send(op="start", epoch=stale, launch=invalid)
                assert receive(lambda m: "start" in m)["result"] == "rejected"
            assert len(api("session.list")["sessions"]) == 2

            send(op="start", epoch=epoch, launch=launch)
            opened = receive(lambda m: "start" in m)
            assert opened["result"] == "opened" and opened["start"] == "one"
            send(op="start", epoch=epoch, launch=launch)
            assert receive(lambda m: "start" in m)["result"] == "rejected"
            assert len(api("session.list")["sessions"]) == 3
            assert catalog()["withoutProject"]
            send(op="start", epoch=epoch, launch=dict(id="two", project="No project",
                                                       agent="claude", task="Lose reply"))
            lost = receive(lambda m: "start" in m)
            assert lost == {"start": "two", "result": "unknown"}, lost
            assert len(api("session.list")["sessions"]) == 4


if __name__ == "__main__":
    for sync in (True, False):
        test(sys.argv[1], sync)
        test_agent(sys.argv[1], sync)
    test_shell(sys.argv[1])
    test_again(sys.argv[1])
    test_slow(sys.argv[1])
    test_lost(sys.argv[1])
    test_close(sys.argv[1])
    test_close_sessions(sys.argv[1])
    test_drop(sys.argv[1])
    print("Passed")
