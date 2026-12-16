#!/usr/bin/env python3
"""Names for every terminal, checked on a private Rex server.

Starts its own Rex server under ~/.cache/agent-ws/rex-terminal-inventory/ and makes three
sessions. In each tab the shell moves to a folder of its own and sets a title; one tab per
session runs a program and one pane reports that it waits for the person (OSC 7501). Then
examples/terminal_inventory_probe.rs (REX_INVENTORY_PROBE) connects once. Every tab it prints,
in the sessions it never opened too, must carry the title, folder, program and status the
server gives when asked directly. Then a tab of a session the probe never opened moves to
another folder, takes another title and starts a program that reports work; the probe's next
print must show all of it, from live events alone. Every session view and pane size must be
unchanged throughout. Needs Rex API 13 or later. Stops what it started by PID.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

BASE = Path.home() / ".cache/agent-ws/rex-terminal-inventory"
BASE.mkdir(parents=True, exist_ok=True)
probe = os.environ.get("REX_INVENTORY_PROBE", str(BASE / "target/debug/examples/terminal_inventory_probe"))
work = Path(tempfile.mkdtemp(dir=BASE))
for key in list(os.environ):
    if key.startswith(("REX_", "HERDR_")):
        del os.environ[key]
for name in ("home", "config", "state", "runtime", "cache", "tmp"):
    (work / name).mkdir(mode=0o700)
os.environ.update(HOME=str(work / "home"), XDG_CONFIG_HOME=str(work / "config"),
                  XDG_STATE_HOME=str(work / "state"), XDG_RUNTIME_DIR=str(work / "runtime"),
                  XDG_CACHE_HOME=str(work / "cache"), TMPDIR=str(work / "tmp"))
SERVER = "unix://" + str(work / "rex.sock")
TERMINAL = "com.superlogical.terminal"
SHELL = {"block": {"flavor": TERMINAL + ".shell", "options": {"shell": "/bin/sh"}}}
processes = []


def api(method, **payload):
    return json.loads(subprocess.check_output(
        ["rex", "--autostart=false", "--server", SERVER, "api", "call", method, json.dumps(payload)],
        text=True, timeout=30))


def wait(predicate, description, timeout=20):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if predicate():
            return
        time.sleep(.1)
    raise AssertionError(description)


def line(session, block, text):
    api("block.event", session_id=session, block_id=block, event={"type": "paste", "payload": {"text": text}})
    api("block.event", session_id=session, block_id=block,
        event={"type": "key", "payload": {"key": "enter", "action": "press", "mods": ""}})


def read(session, block, name):
    return api(f"{TERMINAL}.{name}", session_id=session, block_id=block, args={})


def program(process):
    """The foreground program's name as the client takes it: script, else argv0, else name."""
    foreground = process.get("foreground") or {}
    for key in ("script", "argv0", "name"):
        if foreground.get(key):
            return foreground[key].rsplit("/", 1)[-1].lstrip("-")
    return None


def snapshot(sessions):
    views = [api("session.view", session_id=s) for s in sessions]
    sizes = {b["block_id"]: read(s, b["block_id"], "size")
             for s, view in zip(sessions, views) for w in view["windows"] for layer in w["layers"]
             for b in layer["blocks"]}
    return dict(views=views, sizes=sizes)


try:
    print("Artifacts:", work, flush=True)
    log = (work / "rex.log").open("w")
    processes.append(subprocess.Popen(["rex", "server", "run", "--listen", SERVER, "--restore=false",
                                       "--config", "/dev/null", "--state-dir", str(work / "rex-state")],
                                      stdout=log, stderr=subprocess.STDOUT))
    wait(lambda: (work / "rex.sock").exists(), "private Rex did not start")
    reporter = work / "report.py"
    reporter.write_text("import time\nprint('\\x1b]7501;state=blocked:kind=question:app=inventory-test\\x07',"
                        "end='',flush=True)\ntime.sleep(300)\n")
    expected = {}
    sessions = []
    for i in range(3):
        sid = api("session.create", label=f"Session-{i}", initial_windows=[
            {"layout": SHELL}, {"window_label": "Build", "layout": SHELL}])["session_id"]
        sessions.append(sid)
        view = api("session.view", session_id=sid)
        for j, window in enumerate(view["windows"]):
            block = window["focused_block_id"]
            folder = work / "home" / f"project-{i}-{j}"
            folder.mkdir()
            time.sleep(.3)
            line(sid, block, f"cd {folder} && printf '\\033]2;Task {i}-{j}\\007'")
            if j == 1:
                line(sid, block, "sleep 300")
            elif i == 1:
                line(sid, block, f"/usr/bin/python3 {reporter}")
            expected[block] = dict(session=sid, title=f"Task {i}-{j}", cwd=str(folder))
    for block, want in expected.items():
        wait(lambda: read(want["session"], block, "title").get("title", "").strip() == want["title"]
             and (read(want["session"], block, "process").get("foreground") or {}).get("cwd") == want["cwd"],
             f"{block} did not settle")
    wait(lambda: any(r.get("state") == "blocked" for b, w in expected.items() if w["session"] == sessions[1]
                     for r in read(sessions[1], b, "program_status").get("records", [])),
         "the status report did not arrive")
    time.sleep(1)
    before = snapshot(sessions)
    client = subprocess.Popen([probe, SERVER], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=(work / "probe.log").open("w"), text=True)
    processes.append(client)
    prints = []

    def tabs():
        """The probe's next print: one JSON line per tab, ended by an empty line."""
        lines = []
        while line := client.stdout.readline().strip():
            lines.append(json.loads(line))
        prints.append(lines)
        (work / "probe.jsonl").write_text("\n\n".join("\n".join(map(json.dumps, p)) for p in prints))
        return lines

    def check(tabs):
        """Each tab as the server tells it when asked directly."""
        assert len(tabs) == 6, tabs
        checked = []
        for tab in tabs:
            block, sid = tab["pane"], tab["session"]
            title = read(sid, block, "title").get("title", "").strip() or None
            process = read(sid, block, "process")
            states = sorted(r.get("state") for r in read(sid, block, "program_status").get("records", []))
            assert tab["title"] == title == expected[block]["title"], (tab, title)
            assert tab["cwd"] == (process.get("foreground") or {}).get("cwd") == expected[block]["cwd"], (tab, process)
            assert tab["program"] == program(process), (tab, process)
            assert sorted(s["state"].lower() for s in tab["status"]) == states, (tab, states)
            checked.append(dict(opened=tab["opened"], tab=tab["tab_label"], title=tab["title"],
                                folder=tab["folder"], program=tab["program"], states=states))
        return checked

    first = check(tabs())
    unopened = [c for c in first if not c["opened"]]
    assert len(unopened) >= 4, first
    assert any(c["states"] == ["blocked"] for c in unopened), first
    assert any(c["program"] == "sleep" for c in unopened), first

    # A tab of the last session, which the probe never opened, changes while it watches.
    sid = sessions[2]
    block = api("session.view", session_id=sid)["windows"][0]["focused_block_id"]
    folder = work / "home" / "moved"
    folder.mkdir()
    worker = work / "work.py"
    worker.write_text("import time\nprint('\\x1b]7501;state=working:app=inventory-test\\x07',"
                      "end='',flush=True)\ntime.sleep(300)\n")
    line(sid, block, f"cd {folder} && printf '\\033]2;Renamed\\007' && /usr/bin/python3 {worker}")
    expected[block].update(title="Renamed", cwd=str(folder))
    wait(lambda: read(sid, block, "title").get("title", "").strip() == "Renamed"
         and program(read(sid, block, "process")) == "work.py"
         and any(r.get("state") == "working" for r in read(sid, block, "program_status").get("records", [])),
         "the change did not settle")
    time.sleep(1)
    client.stdin.write("\n")
    client.stdin.flush()
    second = check(tabs())
    changed = [c for c in second if c["title"] == "Renamed"]
    assert changed == [dict(opened=False, tab=changed[0]["tab"], title="Renamed", folder="~/moved",
                            program="work.py", states=["working"])], second
    client.stdin.close()
    assert client.wait(timeout=10) == 0
    after = snapshot(sessions)
    assert before == after, "the probe changed a view, a size or an owner"
    result = dict(passed=True, tabs=first, changed_live=changed[0], unchanged_views_sizes_owners=True,
                  rex_version=subprocess.check_output(["rex", "version"], text=True).strip())
    (work / "result.json").write_text(json.dumps(result, indent=2))
    print(json.dumps(result, indent=2), flush=True)
finally:
    for process in reversed(processes):
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
