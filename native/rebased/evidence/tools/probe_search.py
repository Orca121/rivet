"""Check Search Everywhere in a private Windows repository."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from PIL import Image
from probe_dock import capture, window_for
from probe_project import setup
from probe_workspace import click, key


def exercise(exe, out, root, indexed):
    config = root / "settings.txt"
    config.write_text(f"theme=dark\nenable_indexing={str(indexed).lower()}\nlog_in_editor=true\n")
    env = dict(os.environ, REBASED_CONFIG=str(config), REBASED_START="status",
               GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(name, None)
    repo, state, head = setup(root, env)
    before = state()
    main = repo / "src/main.rs"
    original = main.read_bytes()
    user = ctypes.windll.user32
    events = []
    process = subprocess.Popen([exe, repo], env=env)
    hwnd = None

    def frame(name):
        if process.poll() is not None or window_for(process.pid) != hwnd or user.IsHungAppWindow(hwnd):
            raise RuntimeError(f"Window closed or stopped responding before {name}")
        for attempt in range(4):
            try:
                capture(hwnd, out / (name + ".png"), process.pid)
                break
            except (subprocess.CalledProcessError, RuntimeError):
                if attempt == 3 or window_for(process.pid) != hwnd:
                    raise
                time.sleep(0.4)
        events.append(name)
        print(name, flush=True)

    def type_text(text):
        for char in text:
            user.PostMessageW(hwnd, 0x102, ord(char), 1)
            time.sleep(0.04)
        time.sleep(0.45)


    def search():
        click(hwnd, 1236, 20)
        time.sleep(0.45)

    def match(name):
        for attempt in range(5):
            frame(name)
            with Image.open(out / (name + ".png")) as shot:
                box = tuple(round(v * scale) for v in (380, 208, 1040, 300))
                colors = shot.crop(box).convert("RGB").getcolors(maxcolors=500000)
                if any(n > 20 and r > 215 and 155 < g < 205 and b < 120 for n, (r, g, b) in colors):
                    return
            if attempt < 4:
                events.pop()
                time.sleep(0.4)
        raise RuntimeError(f"No highlighted result in {name}")

    try:
        for _ in range(250):
            hwnd = window_for(process.pid)
            if hwnd or process.poll() is not None:
                break
            time.sleep(0.1)
        if not hwnd:
            raise RuntimeError("No test window")
        user.ShowWindow(hwnd, 3)
        time.sleep(2.5)
        rect = wintypes.RECT()
        user.GetClientRect(hwnd, ctypes.byref(rect))
        scale = user.GetDpiForWindow(hwnd) / 96
        if rect.right != 1440 * scale or rect.bottom != 852 * scale:
            raise RuntimeError("Expected a maximized 1440 by 852 client")
        frame("workspace")
        search()
        if indexed:
            click(hwnd, 1048, 189)
            for _ in range(80):
                if list((root / "text-index").glob("*.txt")):
                    break
                time.sleep(0.1)
            else:
                raise RuntimeError("No persistent index after build")
        type_text("main.rs")
        match("all")
        key(hwnd, 0x09)
        match("files")
        key(hwnd, 0x0D)
        time.sleep(1)
        frame("file-open")
        if indexed:
            search()
            type_text("main")
            click(hwnd, 510, 189)
            match("symbols")
            key(hwnd, 0x0D)
            frame("symbol-open")
        search()
        type_text("Line 158")
        click(hwnd, 641, 189)
        match("text")
        key(hwnd, 0x0D)
        time.sleep(0.8)
        frame("line-open")
        type_text("first-")
        search()
        type_text("/settings")
        match("action")
        key(hwnd, 0x1B)
        type_text("second-")
        frame("return")
        if state() != before:
            raise RuntimeError("Search or editing modified a file before save")
        click(hwnd, 1375, 839)
        time.sleep(0.8)
        frame("saved")
        if main.read_bytes() != original.replace(b"// Line 158 ", b"first-second-// Line 158 "):
            changed = [line for line in main.read_bytes().splitlines() if b"first-" in line or b"second-" in line]
            raise RuntimeError(f"Search missed the target line or lost the editor caret: {changed}")
        if not indexed and (root / "text-index").exists():
            raise RuntimeError("Indexing was disabled but an index directory was created")
        if state()[:2] != before[:2]:
            raise RuntimeError("Search changed HEAD or the index")
    finally:
        if hwnd and window_for(process.pid) == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            process.wait(timeout=6)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
    if process.returncode:
        raise RuntimeError("Window did not close cleanly")
    return dict(head=head, events=events, indexing=indexed, caret_restored=True, git_index_unchanged=True)


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    dest = Path(sys.argv[2]).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=dest) as folder:
        result = exercise(Path(sys.argv[1]).resolve(), dest, Path(folder), "--indexed" in sys.argv[3:])
    (dest / "result.json").write_text(json.dumps(result, indent=2) + "\n", newline="\n")
    print(result)
