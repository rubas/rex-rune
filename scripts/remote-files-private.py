#!/usr/bin/env python3
"""Click paths in a pane of another machine, with real input on a private X server.

Two private Rex servers stand in for two machines: this computer's own, on the default socket
of a private runtime directory, and "epyc" on another one. The client shows a pane of epyc that
prints paths as agents do. A fake xdg-open and a stand-in portal on a private session bus record
what would have opened. Checks:

- a picture opens with one click: the copy in the private cache, never the path itself;
- a path that Claude Code broke at the edge of the pane, and one ending there;
- a path from the folder that the program went to, and a page from the home folder;
- a missing file, a folder, a file Rex may not read and one that is too large each say so;
- a text file asks first, then goes to the app chooser; a script goes to its folder only;
- a table with a picture's name asks first, too;
- a large video says that it loads (the server is stopped meanwhile), then that the
  connection dropped once the server is gone;
- in a pane of this computer the same click asks about the local path, also a short one.

Requires rex (API 27 or newer), Xvfb, openbox, xdotool, ImageMagick, dbus-daemon, file,
python-gobject and a built client. REX_BIN names the client (default target/debug/rex-rune). --captures DIR
keeps screenshots. --before only captures the hover and the click, for a client without this.
Nothing reaches the person's desktop, servers, bus or settings.
"""
import argparse
from contextlib import ExitStack
import importlib.util
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from private_sockets import exit_on_sigterm, socket_dir

COLUMNS = 100
WINDOW = (COLUMNS * 9 + 16 + 4, 700)
PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010804000000b51c0c02"
    "0000000b4944415478da6364f80f00010501012718e3660000000049454e44ae426082")

PORTAL = r'''
import json, os, sys
import gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

XML = """<node><interface name="org.freedesktop.portal.OpenURI">
<method name="OpenFile"><arg type="s" direction="in"/><arg type="h" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
<method name="OpenDirectory"><arg type="s" direction="in"/><arg type="h" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method>
<property name="version" type="u" access="read"/>
</interface></node>"""
DESKTOP = "/org/freedesktop/portal/desktop"

def call(conn, sender, path, iface, method, args, invocation):
    _, handle, options = args.unpack()
    fd = invocation.get_message().get_unix_fd_list().get(handle)
    with open(sys.argv[1], "a") as log:
        log.write(json.dumps([method, os.readlink(f"/proc/self/fd/{fd}")]) + "\n")
    os.close(fd)
    request = f"{DESKTOP}/request/{sender[1:].replace('.', '_')}/{options['handle_token']}"
    invocation.return_value(GLib.Variant("(o)", (request,)))
    conn.emit_signal(sender, request, "org.freedesktop.portal.Request", "Response",
                     GLib.Variant("(ua{sv})", (0, {})))

def acquired(conn, name):
    node = Gio.DBusNodeInfo.new_for_xml(XML)
    conn.register_object(DESKTOP, node.interfaces[0], call, lambda *_: GLib.Variant("u", 4), None)
    print("ready", flush=True)

loop = GLib.MainLoop()
Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.portal.Desktop", Gio.BusNameOwnerFlags.NONE,
                 acquired, None, lambda *_: loop.quit())
loop.run()
'''


def wait(check, message, seconds=15):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if result := check():
            return result
        time.sleep(0.05)
    raise AssertionError(message() if callable(message) else message)


def lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def files(there):
    """The files on "epyc", and the row of the pane that names each."""
    there.mkdir()
    (there / "shot.png").write_bytes(PNG)
    with (there / "clip.mp4").open("wb") as clip:
        clip.write(b"\0\0\0\x20ftypisom")
        clip.truncate(700_000_000)
    with (there / "huge.mp4").open("wb") as huge:
        huge.truncate(3_200_000_000)
    (there / "folder.png").mkdir()
    (there / "notes.txt").write_text("notes")
    (there / "tool.txt").write_text("#!/bin/sh\necho no\n")
    (there / "secret.pdf").write_bytes(b"%PDF-1.7")
    (there / "secret.pdf").chmod(0)
    # A table, whatever a picture starts with.
    (there / "table.gif").write_text("GIF89a,a,b\n" + "1,2,3\n" * 12)
    (there / "link.png").symlink_to(there / "tool.txt")
    (there / "docs").mkdir()
    (there / "docs/day.png").write_bytes(PNG)
    Path(os.environ["HOME"], "report.html").write_text("<h1>From the home folder</h1>")

    def filled(indent, ending):
        """A path that ends in the last column of a row with this indent."""
        name = "x" * (COLUMNS - indent - len(str(there)) - 1 - len(ending)) + ending
        return there / name

    # Claude Code draws a list item this way: the break is its own, at the last column.
    broken = filled(4, "").with_name(filled(4, "").name + "-final.png")
    broken.write_bytes(PNG)
    edge = filled(2, ".png")
    edge.write_bytes(PNG)
    colour = "\x1b[38;2;177;185;249m"
    text = str(broken)
    rows = [
        f"The picture is at {colour}{there}/shot.png\x1b[m, see it.",
        f"![]({there}/clip.mp4)",
        f"See {there}/missing.png.",
        f"{there}/folder.png",
        f"{there}/secret.pdf",
        f"{there}/huge.mp4",
        f"({there}/notes.txt), ok.",
        f"{there}/tool.txt:1",
        f"  - {colour}{text[:COLUMNS - 4]}",
        f"    {text[COLUMNS - 4:]}\x1b[m",
        f"  {edge}",
        "  it ends there",
        f"{there}/table.gif",
        f"{there}/link.png",
        "I saved docs/day.png and ~/report.html for you.",
        "* Write(docs/day.png)",
    ]
    return rows, broken, edge


def exercise(root, run, rex, binary, before):
    kept = {key: os.environ[key] for key in ("PATH", "GI_TYPELIB_PATH", "REX_CAPTURE_OUT")
            if key in os.environ}
    path = kept["PATH"]
    os.environ.clear()
    os.environ.update(kept, SHELL="/bin/sh", LANG="C.UTF-8", XDG_RUNTIME_DIR=str(run))
    for key, name in (
        ("HOME", "home"), ("XDG_CONFIG_HOME", "cfg"), ("XDG_STATE_HOME", "state"),
        ("XDG_CACHE_HOME", "cache"), ("XDG_DATA_HOME", "data"), ("TMPDIR", "tmp"),
    ):
        folder = root / name
        folder.mkdir(mode=0o700)
        os.environ[key] = str(folder)
    tempfile.tempdir = os.environ["TMPDIR"]
    tools = root / "bin"
    tools.mkdir()
    opened_log, portal_log = root / "opened.jsonl", root / "portal.jsonl"
    opened_log.touch()
    portal_log.touch()
    opener = tools / "xdg-open"
    # The type is what the real one picks the app by on a desktop such as Hyprland.
    opener.write_text(f"#!{sys.executable}\nimport json, subprocess, sys\n"
                      "kind = subprocess.check_output(\n"
                      "    ['file', '--brief', '--mime-type', sys.argv[1]], text=True).strip()\n"
                      f"open({str(opened_log)!r}, 'a').write(json.dumps([*sys.argv[1:], kind]) + '\\n')\n")
    opener.chmod(0o700)
    os.environ["PATH"] = f"{tools}{os.pathsep}{path}"
    os.environ["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={run}/bus"
    (root / "init.lua").touch()

    spec = importlib.util.spec_from_file_location("acceptance", ROOT / "scripts/rune-acceptance-x11.py")
    accept = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(accept)
    there = root / "there"
    rows, broken, edge = files(there)

    with ExitStack() as stack:
        def spawn(args, name, **options):
            log = stack.enter_context((root / f"{name}.log").open("w"))
            process = subprocess.Popen(args, cwd=root, stdout=log, stderr=subprocess.STDOUT, **options)
            stack.callback(accept.stop_owned, process)
            return process

        (root / "bus.conf").write_text(
            '<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"'
            ' "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">'
            f"<busconfig><type>session</type><listen>unix:path={run}/bus</listen>"
            '<policy context="default"><allow send_destination="*" eavesdrop="true"/>'
            '<allow eavesdrop="true"/><allow own="*"/></policy></busconfig>')
        spawn(["dbus-daemon", f"--config-file={root / 'bus.conf'}", "--nofork", "--nopidfile"], "bus")
        wait((run / "bus").exists, "the private bus did not start")
        (root / "portal.py").write_text(PORTAL)
        spawn([sys.executable, str(root / "portal.py"), str(portal_log)], "portal")
        wait(lambda: "ready" in (root / "portal.log").read_text(), "the stand-in portal did not start")

        def machine(name, socket, output):
            socket.parent.mkdir(exist_ok=True)
            endpoint = f"unix://{socket}"
            server = spawn([str(rex), "server", "run", "--listen", endpoint, "--restore=false",
                            "--config", str(root / "init.lua"), "--state-dir", str(root / name)], name)
            stack.callback(server.send_signal, signal.SIGCONT)
            wait(socket.is_socket, f"the server of {name} did not start")
            text = root / f"{name}.txt"
            text.write_text("\r\n".join(output))
            created = subprocess.run(
                [str(rex), "--autostart=false", "-S", endpoint, "api", "call", "session.create",
                 json.dumps({"label": name, "initial_windows": [{"layout": {
                     "type": "block", "block": {
                         "flavor": "com.superlogical.terminal.shell",
                         "options": {"command": ["/bin/sh", "-c", f"cd {there}; sleep 4; cat {text}; exec sleep 999"]},
                     }}}]})],
                cwd=root, text=True, capture_output=True, timeout=15, check=True)
            return server, endpoint, json.loads(created.stdout)["session_id"]

        server, remote, far = machine("epyc", run / "epyc.sock", rows)
        desktop = accept.Desktop()
        stack.callback(desktop.close)

        def client(name, endpoint, session):
            config = accept.pin_layout(
                root / f"{name}.json", client_label=name, sync_shared_hosts=False,
                notifications={"system_notifications": False},
                hosts=[{"label": name, "endpoint": endpoint}])
            log = stack.enter_context((root / f"{name}-client.log").open("w"))
            _, window = desktop.launch(session, config, "x".join(map(str, WINDOW)), log=log,
                                       binary=str(binary))
            time.sleep(4)
            return window

        def shot(window, name):
            accept.OUT.mkdir(parents=True, exist_ok=True)
            subprocess.run(["import", "-window", window, str(accept.OUT / f"{name}.png")],
                           env=desktop.env, check=True)

        def hover(window, row, column):
            x, y = accept.cell_point(column, row)
            desktop.x("mousemove", "--window", window, x, y)
            desktop.x("keydown", "ctrl")
            desktop.x("mousemove_relative", "--", 1, 0)

        def click(window, row, column, name=None, settle=0.8):
            hover(window, row, column)
            desktop.x("click", 1)
            desktop.x("keyup", "ctrl")
            time.sleep(settle)
            if name:
                shot(window, name)

        window = client("epyc", remote, far)
        hover(window, 0, 30)
        time.sleep(1.5)
        shot(window, "hover")
        for column, name in ((12, "short"), (30, "home")):
            hover(window, 14, column)
            time.sleep(1.5)
            shot(window, f"hover-{name}")
        desktop.x("keyup", "ctrl")
        if before:
            click(window, 0, 30, "click")
            click(window, 2, 20, "error")
            assert lines(opened_log) == lines(portal_log) == []
            return

        copies = root / "cache/rex-rune/opened"
        count = 0

        def opens(original, row, column):
            nonlocal count
            count += 1
            click(window, row, column)
            try:
                wait(lambda: len(lines(opened_log)) == count, f"{original.name} did not open")
            except AssertionError:
                shot(window, "failed")
                raise
            copy, kind = lines(opened_log)[-1]
            copy = Path(copy)
            assert kind == "image/png", kind
            assert copy.parent.parent == copies and copy.name == original.name, copy
            assert copy.read_bytes() == original.read_bytes()
            assert copy.stat().st_mode & 0o777 == 0o644, oct(copy.stat().st_mode)
            return copy

        first, second = opens(there / "shot.png", 0, 30), opens(there / "shot.png", 0, 30)
        assert first != second and first.exists()
        assert copies.stat().st_mode & 0o777 == 0o700
        print("PASS a picture opens with one click, twice, as two private copies")
        opens(broken, 8, 20)
        opens(broken, 9, 6)
        opens(edge, 10, 20)
        print("PASS a path broken at the edge and one that ends there")
        opens(there / "docs/day.png", 14, 12)
        opens(there / "docs/day.png", 15, 12)
        click(window, 14, 30, "page", settle=4)
        desktop.key("Escape")
        assert len(lines(opened_log)) == count and lines(portal_log) == []
        print("PASS a path from the program's folder and a page from the home folder (see the capture)")

        for row, name in ((2, "missing"), (3, "folder"), (4, "denied"), (5, "too-large")):
            click(window, row, 20, name)
        assert len(lines(opened_log)) == count and lines(portal_log) == []
        print("PASS missing, folder, denied and too large open nothing (see the captures)")

        click(window, 6, 20, "dialog")
        desktop.key("Tab", "Tab", "Return")
        wait(lambda: lines(portal_log), "the text file did not reach the app chooser")
        click(window, 7, 20)
        desktop.key("Tab", "Tab", "Return")
        wait(lambda: len(lines(portal_log)) == 2, "the script did not reach its folder")
        (open_file, notes), (open_folder, tool) = lines(portal_log)
        assert (open_file, open_folder) == ("OpenFile", "OpenDirectory"), lines(portal_log)
        for copy, name in ((notes, "notes.txt"), (tool, "tool.txt")):
            assert Path(copy).name == name and Path(copy).parent.parent == copies, copy
        print("PASS a text file asks first, a script is only shown in its folder")

        click(window, 12, 20, "disguised")
        assert len(lines(opened_log)) == count and len(lines(portal_log)) == 2
        desktop.key("Return")
        # Rex calls a link by its own name, so only the content tells.
        click(window, 13, 20)
        desktop.key("Tab", "Tab", "Return")
        wait(lambda: len(lines(portal_log)) == 3, "the linked script did not reach its folder")
        method, link = lines(portal_log)[-1]
        assert method == "OpenDirectory" and Path(link).name == "link.png", lines(portal_log)
        print("PASS a table and a script behind a picture's name ask first")

        server.send_signal(signal.SIGSTOP)
        click(window, 1, 20, "loading")
        server.send_signal(signal.SIGCONT)
        clip = there / "clip.mp4"

        def part():
            sizes = [f.stat().st_size for f in copies.glob("*/*") if "clip" in f.name]
            return sizes and max(sizes) > 20_000_000

        wait(part, "the video did not start to load")
        server.send_signal(signal.SIGSTOP)
        time.sleep(0.8)
        shot(window, "progress")
        assert len(lines(opened_log)) == count, "it opened before it was here"
        server.kill()
        server.wait()
        time.sleep(1.5)
        shot(window, "dropped")
        assert len(lines(opened_log)) == count
        assert not [f for f in copies.glob("*/*") if "clip" in f.name], "a part of it stayed"
        assert clip.exists()
        print("PASS loading, progress and a dropped connection (see the captures)")

        _, local, near = machine("here", run / "rex/server.sock", rows)
        window = client("here", local, near)
        click(window, 0, 30, "local")
        assert len(lines(opened_log)) == count, "a local picture opened without a question"
        desktop.key("Tab", "Tab", "Return")
        wait(lambda: len(lines(portal_log)) == 4, "the local file did not reach the app chooser")
        assert lines(portal_log)[-1] == ["OpenFile", str(there / "shot.png")], lines(portal_log)
        click(window, 14, 12, "local-short")
        assert len(lines(opened_log)) == count, "a short local path opened without a question"
        desktop.key("Tab", "Tab", "Return")
        wait(lambda: len(lines(portal_log)) == 5, "the short local path did not reach the app chooser")
        assert lines(portal_log)[-1] == ["OpenFile", str(there / "docs/day.png")], lines(portal_log)
        print("PASS a pane of this computer asks about the file itself, also by a short path")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rex", type=Path, default=Path("/usr/bin/rex"))
    parser.add_argument("--captures", type=Path)
    parser.add_argument("--before", action="store_true")
    args = parser.parse_args()
    binary = Path(os.environ.get("REX_BIN", ROOT / "target/debug/rex-rune")).resolve()
    for tool in (str(args.rex), str(binary), "Xvfb", "openbox", "xdotool", "import", "dbus-daemon", "file", "xdg-mime"):
        if not shutil.which(tool):
            parser.error(f"{tool} required")
    sys.dont_write_bytecode = True
    exit_on_sigterm()
    with tempfile.TemporaryDirectory(prefix="rex-remote-files-") as folder:
        root = Path(folder)
        os.environ["REX_CAPTURE_OUT"] = captures = str((args.captures or root / "captures").resolve())
        try:
            with socket_dir(root / "run", ("rex/server.sock", "epyc.sock", "bus"), "rex-rf-") as run:
                exercise(root, run, args.rex.resolve(), binary, args.before)
        except Exception:
            for log in sorted(root.glob("*.log")):
                print(f"{log.name}:\n{log.read_text(errors='replace')[-3000:]}", file=sys.stderr)
            raise
        finally:
            tempfile.tempdir = None
        if args.captures:
            print(f"captures: {captures}")


if __name__ == "__main__":
    main()
