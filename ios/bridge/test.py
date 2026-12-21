"""Exercise the mobile bridge against a private server and disposable shells."""
import contextlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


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


def test(binary):
    with fixture(True) as (env, api):
        with subprocess.Popen([binary], env=env, text=True, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE) as bridge:
            def send(**request):
                print(json.dumps(request), file=bridge.stdin, flush=True)
            epoch = None
            def receive(predicate):
                nonlocal epoch
                for line in bridge.stdout:
                    message = json.loads(line)
                    if "tasks" in message:
                        epoch = message.get("projects")
                    if predicate(message):
                        return message
                raise AssertionError("Premature EOF")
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
            send(op="voice", target=target, audio="AAAAAGZ0eXBNOEE=", agent=1)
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
            send(op="show", id=tasks[0]["id"])
            send(op="key", target=target, key="enter")
            assert receive(lambda m: "accepted" in m)["accepted"] is False
            receive(lambda m: m.get("target", {}).get("id") == tasks[0]["id"])
            assert len(api("session.list")["sessions"]) == 2
            # A phone that never asks for the catalog sees only v1 events.
            if epoch is None:
                epoch = receive(lambda m: m.get("projects") is not None)["projects"]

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
            bridge.stdin.close()
            bridge.wait(timeout=5)
            assert bridge.returncode == 0
            print("Passed")


if __name__ == "__main__":
    test(sys.argv[1])
