"""Exercise Project edits, save conflicts and native window close on a private Windows fixture."""
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops
from probe_dock import capture, window_for
from probe_project import setup
from probe_workspace import click, key, drag


def exercise(exe, out, root):
    config = root / "settings.txt"
    config.write_text("theme=dark\nenable_indexing=false\nlog_in_editor=true\n")
    env = dict(os.environ, REBASED_CONFIG=str(config), REBASED_START="project",
               GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(name, None)
    repo, state, head = setup(root, env)
    original = b"\xef\xbb\xbfbase\r\n"
    path = repo / "src/local.txt"
    path.write_bytes(original)
    manifest = dict(head=head, files={str(f.relative_to(repo).as_posix()): hashlib.sha256(f.read_bytes()).hexdigest()
                                    for f in repo.rglob("*") if ".git" not in f.parts and f.is_file()})
    (out / "edit.manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", newline="\n")
    before = state()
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

    def middle(x, y):
        xy = round(x * scale) | (round(y * scale) << 16)
        for message, flags in [(0x200, 0), (0x207, 16), (0x208, 0)]:
            user.PostMessageW(hwnd, message, flags, xy)
            time.sleep(0.1)
        time.sleep(0.5)

    def expect(data, file=path):
        if file.read_bytes() != data:
            raise RuntimeError(f"Unexpected file after {events[-1]}: {file.read_bytes()!r}")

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
        frame("project")
        click(hwnd, 140, 148, twice=True)
        click(hwnd, 146, 196, twice=True)
        frame("open")
        type_text("c9s中文")
        frame("edited")
        expect(original)
        main = repo / "src/main.rs"
        initial_main = main.read_bytes()
        click(hwnd, 142, 220, twice=True)
        time.sleep(0.7)
        type_text("other-draft")
        frame("two-dirty")
        expect(initial_main, main)
        click(hwnd, 520, 62)
        type_text("X")
        frame("first-again")
        user.PostMessageW(hwnd, 0x10, 0, 0)
        time.sleep(0.7)
        frame("first-guard")
        click(hwnd, 801, 455)
        frame("second-guard")

        def difference(a, b, bounds):
            box = tuple(round(v * scale) for v in bounds)
            with Image.open(out / (a + ".png")) as x, Image.open(out / (b + ".png")) as y:
                change = ImageChops.difference(x.crop(box).convert("RGB"), y.crop(box).convert("RGB"))
                return sum(change.convert("L").histogram()[15:])
        if difference("first-guard", "second-guard", (518, 380, 741, 404)) < 100:
            raise RuntimeError("Window close did not ask about the second draft")
        key(hwnd, 0x1B)
        frame("cancel-exit")
        expect(original)
        expect(initial_main, main)
        xy = round(520 * scale) | (round(62 * scale) << 16)
        for msg, flags in [(0x200, 0), (0x204, 2), (0x205, 0)]:
            user.PostMessageW(hwnd, msg, flags, xy)
            time.sleep(0.15)
        frame("tab-menu")
        click(hwnd, 583, 118)
        frame("bulk-first")
        click(hwnd, 801, 455)
        frame("bulk-second")
        if difference("bulk-first", "bulk-second", (518, 380, 741, 404)) < 100:
            raise RuntimeError("Close All did not request both unsaved drafts")
        if difference("first-guard", "bulk-second", (518, 380, 741, 404)) > 100:
            raise RuntimeError("Close All lost the local.txt draft before confirmation")
        key(hwnd, 0x1B)
        frame("cancel-bulk")
        expect(original)
        expect(initial_main, main)
        drag(hwnd, (520, 62), (646, 62))
        frame("reordered")
        if difference("cancel-bulk", "reordered", (482, 49, 691, 75)) < 500:
            raise RuntimeError("Dragging the file tab did not change its position")
        middle(518, 62)
        frame("close-other")
        click(hwnd, 801, 455)
        frame("discard-other")
        expect(initial_main, main)
        click(hwnd, 142, 196, twice=True)
        frame("reopen")
        user.PostMessageW(hwnd, 0x10, 0, 0)
        time.sleep(0.7)
        frame("close")
        key(hwnd, 0x1B)
        frame("cancel")
        expect(original)
        click(hwnd, 1375, 839)
        time.sleep(0.5)
        frame("saved")
        expected = b"\xef\xbb\xbf" + "c9s中文Xbase\r\n".encode()
        expect(expected)
        key(hwnd, 0x23)
        type_text("end")
        click(hwnd, 1375, 839)
        frame("line-end")
        expected = expected.replace(b"base", b"baseend")
        expect(expected)
        type_text("mine")
        frame("mine")
        expect(expected)
        path.write_bytes(b"external\r\n")
        click(hwnd, 1375, 839)
        frame("conflict")
        expect(b"external\r\n")
        click(hwnd, 142, 220, twice=True)
        frame("switch")
        middle(520, 62)
        frame("background-close")
        key(hwnd, 0x0D)
        frame("save-blocked")
        expect(b"external\r\n")
        click(hwnd, 801, 470)
        frame("discard")
        expect(b"external\r\n")
        click(hwnd, 224, 62)
        click(hwnd, 257, 133)
        type_text("draft.txt")
        key(hwnd, 0x0D)
        time.sleep(0.6)
        type_text("scratch")
        frame("scratch")
        scratch = root / "scratches/draft.txt"
        expect(b"", scratch)
        user.PostMessageW(hwnd, 0x10, 0, 0)
        time.sleep(0.6)
        frame("exit")
        key(hwnd, 0x0D)
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            frame("timeout")
            raise
        expect(b"scratch", scratch)
        expect(b"external\r\n")
        if process.returncode or before != state() or list(repo.rglob(".rivet-*.tmp")):
            raise RuntimeError("Unexpected tracked content, HEAD, index, status or temporary file")
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=10)
    return dict(head=head, manifest="edit.manifest.json", events=events, guarded=True,
                saved=True, scratch=True, tracked_and_index_unchanged=True)


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    dest = Path(sys.argv[2]).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory() as folder:
        result = exercise(Path(sys.argv[1]).resolve(), dest, Path(folder))
    (dest / "result.json").write_text(json.dumps(result, indent=2) + "\n", newline="\n")
    print(result)
