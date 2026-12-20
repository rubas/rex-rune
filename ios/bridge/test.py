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
def fixture():
    with tempfile.TemporaryDirectory() as folder, contextlib.ExitStack() as cleanup:
        root = Path(folder)
        env = dict(PATH=os.environ["PATH"], HOME=folder, TMPDIR=folder)
        for name in ("CONFIG_HOME", "STATE_HOME", "RUNTIME_DIR", "CACHE_HOME"):
            directory = root / name
            directory.mkdir(mode=0o700)
            env["XDG_" + name] = str(directory)
        path = root / "s"
        endpoint = "unix://" + str(path)
        server = subprocess.Popen(
            ["rex", "server", "run", "--listen", endpoint, "--restore=false",
             "--config", "/dev/null", "--state-dir", str(root / "state")],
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
        layout = {"block": {"flavor": "com.superlogical.terminal.shell",
                            "options": {"shell": "/bin/sh"}}}
        api("session.create", label="Atlas", initial_windows=[{"layout": layout}])
        api("session.create", label="Studio", initial_windows=[
            {"window_label": "Window favorite", "layout": layout}])
        yield dict(env, REX_SERVER=endpoint), api


def test(binary):
    with fixture() as (env, api):
        with subprocess.Popen([binary], env=env, text=True, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE) as bridge:
            def send(**request):
                print(json.dumps(request), file=bridge.stdin, flush=True)
            def receive(predicate):
                for line in bridge.stdout:
                    message = json.loads(line)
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
            assert {t["project"] for t in tasks} == {"Atlas", "Studio"}
            assert {t["title"] for t in tasks} == {"Atlas", "Window favorite"}, tasks
            pane = tasks[1]["id"]
            send(op="show", id=pane)
            target = receive(lambda m: m.get("target", {}).get("id") == pane)["target"]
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
            bridge.stdin.close()
            bridge.wait(timeout=5)
            assert bridge.returncode == 0
            print("Passed")


if __name__ == "__main__":
    test(sys.argv[1])
