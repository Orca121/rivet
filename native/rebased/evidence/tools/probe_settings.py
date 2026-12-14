"""Exercise appearance previews and settings transactions in an isolated Windows profile."""
import ctypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from PIL import Image
from probe_dock import window_for, capture
from probe_workspace import click, key, drag
from probe_project import setup


def exercise(exe, out, root, editor=False):
    config = root / "settings.txt"
    config.write_text("theme=dark\nenable_indexing=false\nlog_in_editor=true\n")
    env = dict(os.environ, REBASED_CONFIG=str(config), REBASED_START="settings",
               GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(name, None)
    repo, state, head = setup(root, env)
    before = state()
    user = ctypes.windll.user32
    report = dict(head=head, dpi=192, client=[2880, 1704])

    def settings():
        return dict(line.split("=", 1) for line in config.read_text(encoding="utf-8").splitlines() if "=" in line)

    for iteration in range(2):
        process = subprocess.Popen([exe, repo], env=env)
        hwnd = None
        try:
            for _ in range(250):
                hwnd = window_for(process.pid)
                if hwnd or process.poll() is not None:
                    break
                time.sleep(0.1)
            if not hwnd:
                raise RuntimeError("No test window")
            user.ShowWindow(hwnd, 3)
            time.sleep(2.4)
            scale = user.GetDpiForWindow(hwnd) / 96

            def frame(name):
                if window_for(process.pid) != hwnd or user.IsHungAppWindow(hwnd):
                    raise RuntimeError("Window stopped responding")
                for attempt in range(4):
                    try:
                        capture(hwnd, out / (name + ".png"), process.pid)
                        break
                    except (subprocess.CalledProcessError, RuntimeError):
                        if attempt == 3 or window_for(process.pid) != hwnd:
                            raise
                        time.sleep(0.4)
                with Image.open(out / (name + ".png")) as im:
                    if im.size != (1440 * scale, 852 * scale):
                        raise RuntimeError("Expected 1440 x 852 logical pixels")
                    background = im.getpixel((int(750*scale), int(102*scale)))[:3]
                print(name, background, flush=True)
                return background

            def pick(x, y):
                click(hwnd, 276+x, 79+y)

            def type_text(text):
                for char in text:
                    user.PostMessageW(hwnd, 0x102, ord(char), 1)
                time.sleep(0.55)

            if editor:
                previous = settings()
                frame(f"appearance-{iteration}")
                pick(78, 64)
                type_text("ligatures")
                frame(f"font-{iteration}")
                if not iteration:
                    pick(262, 179)
                    pick(262, 214)
                    frame("font-checked")
                    pick(511, 100)
                    frame("fonts")
                    key(hwnd, 0x1B)
                    pick(834, 669)
                    frame("font-applied")
                    selected = settings()
                    if selected.get("monospaced") != "true" or selected.get("ligatures") != "true":
                        raise RuntimeError("Font preferences did not apply")
                    pick(219, 64)
                    pick(78, 64)
                    type_text("soft wrap")
                    frame("general")
                    pick(268,122)
                    pick(268,152)
                    pick(268,182)
                    frame("general-checked")
                    pick(670, 669)
                    if settings().get("soft_wrap") != "true" or not settings().get("monospaced") == "true":
                        raise RuntimeError("Editor settings did not apply in General")
                else:
                    for name in ("ligatures", "monospaced", "hard_tabs", "soft_wrap"):
                        if previous.get(name) != "true":
                            raise RuntimeError(f"Lost setting after restart: {name}")
                    if previous.get("indent_guides") != "false":
                        raise RuntimeError("Indent guides setting was lost")
                    report.update(font=True, formatting=True, restart=True)
                continue

            if iteration:
                if frame("restart") != (247, 248, 249):
                    raise RuntimeError("Appearance did not survive restart")
                pick(750, 669)
                click(hwnd, 375, 801)
                frame("commit")
                pick(242, 94)
                pick(669, 669)
                if settings()["clear_initial"] != "false":
                    raise RuntimeError("Commit preference was not saved by OK")
                report["restart"] = True
                continue

            frame("appearance")
            snapshot = settings()
            pick(294, 325)
            pick(754, 669)
            frame("cancel")
            if settings() != snapshot:
                raise RuntimeError("Cancel wrote to disk")
            click(hwnd, 1275, 22)
            pick(465, 99)
            frame("themes")
            pick(387, 155)
            if frame("preview") != (247, 248, 249):
                raise RuntimeError("Selecting Islands Light did not change the preview")
            if settings() != snapshot:
                raise RuntimeError("Preview wrote to disk")
            pick(293, 325)
            pick(834, 669)
            frame("applied")
            if settings()["theme_id"] != "Islands Light" or settings()["compact"] != "true":
                raise RuntimeError("Apply did not persist the draft")
            pick(298, 325)
            pick(755, 669)
            if settings()["compact"] != "true":
                raise RuntimeError("Cancel discarded applied preferences")
            click(hwnd, 1275, 22)
            pick(78, 64)
            type_text("color scheme")
            frame("color-scheme")
            key(hwnd, 0x1B)
            frame("cleared")
            key(hwnd, 0x1B)
            frame("closed")
            report.update(cancel=True, preview=True, apply=True)
        finally:
            if hwnd and window_for(process.pid) == hwnd:
                user.PostMessageW(hwnd, 0x10, 0, 0)
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.terminate()
                process.wait()
                raise
        if process.returncode:
            raise RuntimeError("Test window exited with an error")
    if state() != before:
        raise RuntimeError("Settings test changed the repository")
    report["unchanged"] = True
    return report


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    dest = Path(sys.argv[2]).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory() as folder:
        result = exercise(Path(sys.argv[1]).resolve(), dest, Path(folder), "--editor" in sys.argv[3:])
    (dest/"result.json").write_text(json.dumps(result, indent=2)+"\n", newline="\n")
    print(result)
