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
from probe_workspace import click, drag, key


def exercise(exe, out, root, indexed, split=False, groups=False):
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

    def frame(name, record=True):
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
        if record:
            events.append(name)
            print(name, flush=True)

    def type_text(text):
        for char in text:
            user.PostMessageW(hwnd, 0x102, ord(char), 1)
            time.sleep(0.04)
        time.sleep(0.45)

    def search():
        for attempt in range(6):
            if attempt in (0, 3):
                click(hwnd, 1236, 20)
            time.sleep(0.45)
            frame("search-ready", record=False)
            with Image.open(out / "search-ready.png") as shot:
                box = tuple(round(v * scale) for v in (370, 175, 721, 205))
                colors = dict((color, count) for count, color in shot.crop(box).convert("RGB").getcolors(500000))
                if colors.get((38, 40, 44), 0) > 6000 * scale**2 and colors.get((42, 67, 113), 0) > 400 * scale**2:
                    return
        raise RuntimeError("Search tabs did not appear before text input")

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

    def layout(label):
        path = config.with_suffix(".editor.dock.json")
        data = json.loads(path.read_bytes())["center"]
        (out / (label + ".json")).write_text(json.dumps(data, indent=2) + "\n", newline="\n")
        return data

    def check_groups(other, previous, expected):
        notes = repo / "docs/notes.md"
        untouched = notes.read_bytes()
        drag(hwnd, (975, 63), (764, 63))
        frame("drop-left")
        if "RivetRightFile" in json.dumps(layout("drop-left")):
            raise RuntimeError("Dropping the last right tab on the left strip did not close the group")
        type_text("moved-")
        search()
        type_text("notes.md")
        match("notes-target")
        click(hwnd, 994, 751)
        time.sleep(1)
        frame("notes-open")
        if "RivetRightFile" not in json.dumps(layout("notes-open")):
            raise RuntimeError("Failed to reopen the right group")
        drag(hwnd, (635, 63), (1190, 63))
        type_text("back-")
        frame("drop-right")
        if "RivetRightFile" not in json.dumps(layout("drop-right")):
            raise RuntimeError("Moving a tab lost the split")
        point = round(1084 * scale) | (round(63 * scale) << 16)
        for msg, flags in [(0x200, 0), (0x204, 2), (0x205, 0)]:
            user.PostMessageW(hwnd, msg, flags, point)
            time.sleep(0.15)
        frame("group-menu")
        click(hwnd, 1137, 208)
        time.sleep(0.9)
        frame("unsplit")
        if "RivetRightFile" in json.dumps(layout("unsplit")):
            raise RuntimeError("Unsplit left a right group")
        type_text("merged-")
        if other.read_bytes() != previous or main.read_bytes() != expected or notes.read_bytes() != untouched:
            raise RuntimeError("Moving or merging tabs saved a draft")
        click(hwnd, 1375, 839)
        time.sleep(0.9)
        frame("merged-saved")
        if other.read_bytes() != b"right-moved-back-merged-" + previous:
            raise RuntimeError("Moving or merging tabs lost the active editor, draft or caret")
        if main.read_bytes() != expected or notes.read_bytes() != untouched:
            raise RuntimeError("Saving a merged tab changed a different file")

    def check_split():
        other = repo / "README.md"
        previous = other.read_bytes()
        search()
        type_text("README.md")
        match("split-target")
        click(hwnd, 994, 751)
        time.sleep(1)
        frame("right-open")
        initial = layout("split-initial")
        if len(initial["children"]) != 2 or "RivetRightFile" not in json.dumps(initial["children"][1]):
            raise RuntimeError(f"Missing right group: {initial}")
        type_text("right-")
        frame("right-edit")
        click(hwnd, 520, 63)
        type_text("left-")
        frame("both-edited")
        if main.read_bytes() != saved or other.read_bytes() != previous:
            raise RuntimeError("Switching panes wrote a draft")
        click(hwnd, 1375, 839)
        time.sleep(0.8)
        frame("left-saved")
        expected = saved.replace(b"first-second-", b"first-second-left-")
        if main.read_bytes() != expected or other.read_bytes() != previous:
            raise RuntimeError("Saving the left editor modified the wrong file or lost its caret")
        if groups:
            return check_groups(other, previous, expected)
        click(hwnd, 985, 63)
        type_text("again-")
        user.PostMessageW(hwnd, 0x10, 0, 0)
        time.sleep(0.7)
        frame("right-guard")
        key(hwnd, 0x1B)
        if other.read_bytes() != previous:
            raise RuntimeError("Cancelling exit saved the right draft")
        click(hwnd, 1375, 839)
        time.sleep(0.8)
        frame("right-saved")
        if main.read_bytes() != expected or other.read_bytes() != b"right-again-" + previous:
            raise RuntimeError("The right editor lost its draft after cancelling exit")
        drag(hwnd, (902, 340), (840, 340))
        time.sleep(0.8)
        frame("resized")
        moved = layout("split-resized")
        if initial["info"] == moved["info"]:
            raise RuntimeError(f"Divider did not move: {initial}")
        point = round(930 * scale) | (round(63 * scale) << 16)
        for msg, flags in [(0x200, 0), (0x207, 16), (0x208, 0)]:
            user.PostMessageW(hwnd, msg, flags, point)
            time.sleep(0.1)
        time.sleep(1)
        frame("right-closed")
        if "RivetRightFile" in json.dumps(layout("split-closed")):
            raise RuntimeError("Closing the last right tab left an empty pane")
        if main.read_bytes() != expected or other.read_bytes() != b"right-again-" + previous:
            raise RuntimeError("Closing the pane changed a saved document")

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
        for _ in range(50):
            if process.poll() is not None or window_for(process.pid) != hwnd:
                raise RuntimeError("Test window closed while maximizing")
            if not user.GetClientRect(hwnd, ctypes.byref(rect)):
                raise ctypes.WinError()
            scale = user.GetDpiForWindow(hwnd) / 96
            if scale > 0 and rect.right == 1440 * scale and rect.bottom == 852 * scale:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError(f"Expected 1440 by 852 at scale {scale}, got {rect.right} by {rect.bottom} pixels")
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
        saved = original.replace(b"// Line 158 ", b"first-second-// Line 158 ")
        if main.read_bytes() != saved:
            changed = [line for line in main.read_bytes().splitlines() if b"first-" in line or b"second-" in line]
            raise RuntimeError(f"Search missed the target line or lost the editor caret: {changed}")
        if split:
            check_split()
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
    return dict(head=head, events=events, indexing=indexed, split=split, caret_restored=True, git_index_unchanged=True)


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    dest = Path(sys.argv[2]).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=dest) as folder:
        flags = sys.argv[3:]
        groups = "--groups" in flags
        result = exercise(Path(sys.argv[1]).resolve(), dest, Path(folder), "--indexed" in flags, groups or "--split" in flags, groups)
        if groups:
            result["groups"] = True
    (dest / "result.json").write_text(json.dumps(result, indent=2) + "\n", newline="\n")
    print(result)
