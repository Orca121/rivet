"""Exercise the Commit and Project actions in a new private work tree."""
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
from probe_workspace import click, drag, key
from probe_project import setup


def exercise(exe, out, root):
    config = root / "settings.txt"
    config.write_text("theme=dark\nenable_indexing=false\nlog_in_editor=true\n")
    env = dict(os.environ, REBASED_CONFIG=str(config), REBASED_START="status",
               GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(name, None)
    repo, state, head = setup(root, env)
    before = state()
    user = ctypes.windll.user32
    events = []
    process = subprocess.Popen([exe, repo], env=env)
    hwnd = None

    def frame(name, verify=None):
        if window_for(process.pid) != hwnd or user.IsHungAppWindow(hwnd):
            raise RuntimeError("Window stopped responding")
        for attempt in range(4):
            try:
                capture(hwnd, out / (name + ".png"), process.pid)
                if verify:
                    verify(name)
                break
            except (subprocess.CalledProcessError, RuntimeError):
                if attempt == 3 or window_for(process.pid) != hwnd:
                    raise
                time.sleep(0.4)
        events.append(name)
        print(name, flush=True)

    def staged(expected):
        files = subprocess.check_output(["git", "diff", "--cached", "--name-only"], cwd=repo, env=env, text=True).splitlines()
        if sorted(files) != sorted(expected):
            raise RuntimeError(f"Unexpected index after {events[-1]}: {files}")

    def legend(name, expected):
        scale = user.GetDpiForWindow(hwnd) / 96
        area = tuple(round(x * scale) for x in (305, 533, 387, 556))
        with Image.open(out / (name + ".png")) as shot:
            colors = shot.crop(area).convert("RGB").getcolors(maxcolors=100000)
        blue = sum(n for n, (r, g, b) in colors if b > r + 65 and b > g + 30)
        if (blue > 10 * scale ** 2) != expected:
            raise RuntimeError(f"Unexpected modified count in {name} ({blue} blue pixels)")

    def tree_focus(name, expected):
        scale = user.GetDpiForWindow(hwnd) / 96
        with Image.open(out / (name + ".png")) as shot:
            r, _, b = shot.convert("RGB").getpixel((round(310 * scale), round(135 * scale)))
        if (b > r + 25) != expected:
            raise RuntimeError(f"Unexpected change tree focus in {name}")

    def create(item, name):
        click(hwnd, 224, 62)
        frame(f"add-{item}")
        click(hwnd, 257, 91 + 21 * item)
        for char in name:
            user.PostMessageW(hwnd, 0x102, ord(char), 1)
        time.sleep(0.5)
        frame(f"name-{item}")
        key(hwnd, 0x0D)
        time.sleep(0.7)
        frame(f"created-{item}")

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
        frame("commit", lambda name: legend(name, False))
        click(hwnd, 84, 135)
        frame("include", lambda name: legend(name, True))
        staged(["src/main.rs"])
        click(hwnd, 119, 603)
        frame("message-focused", lambda name: tree_focus(name, False))
        key(hwnd, 0x1B)
        frame("tree-focused", lambda name: tree_focus(name, True))
        key(hwnd, 0x20)
        frame("exclude", lambda name: legend(name, False))
        staged([])
        click(hwnd, 60, 183)
        frame("untracked")
        click(hwnd, 84, 183)
        frame("add-untracked")
        staged(["binary.dat", "src/local.txt"])
        click(hwnd, 84, 135)
        frame("all")
        staged(["binary.dat", "src/local.txt", "src/main.rs"])
        drag(hwnd, (403, 245), (341, 245))
        frame("compact-count")
        layout = json.loads(config.with_suffix(".editor.dock.json").read_bytes())
        left = round(layout["left_dock"]["size"])
        if left >= 330:
            raise RuntimeError(f"Commit panel did not shrink: {left}")
        drag(hwnd, (38 + left, 245), (403, 245))
        frame("full-count", lambda name: legend(name, True))
        click(hwnd, 84, 135)
        frame("none")
        staged([])
        if state() != before:
            raise RuntimeError("Round trip did not restore the work tree and index")
        click(hwnd, 150, 159, twice=True)
        frame("diff")
        click(hwnd, 166, 101)
        frame("options")
        click(hwnd, 225, 132)
        frame("grouped")
        if "group_changes=true" not in config.read_text().splitlines():
            raise RuntimeError("Directory grouping was not saved")
        click(hwnd, 166, 101)
        click(hwnd, 225, 154)
        frame("hide-unversioned")
        if "show_unversioned=false" not in config.read_text().splitlines():
            raise RuntimeError("Unversioned visibility was not saved")
        click(hwnd, 20, 112)
        frame("project")
        click(hwnd, 296, 62)
        frame("expanded")
        click(hwnd, 324, 62)
        frame("collapsed")
        create(1, "new-folder")
        if not (repo / "new-folder").is_dir():
            raise RuntimeError("No new directory")
        create(0, "example.txt")
        if not (repo / "new-folder/example.txt").is_file():
            raise RuntimeError("No new file in the selected directory")
        create(2, "notes.txt")
        if not (root / "scratches/notes.txt").is_file():
            raise RuntimeError("Scratch file was not created outside the project")
        staged([])
    finally:
        if hwnd and window_for(process.pid) == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
            raise
    after = state()
    if process.returncode or before[:2] != after[:2] or before[3] != after[3]:
        raise RuntimeError("Unexpected work tree or index change")
    return dict(head=head, events=events, index_restored=True, tracked_files_unchanged=True)


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    dest = Path(sys.argv[2]).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory() as folder:
        result = exercise(Path(sys.argv[1]).resolve(), dest, Path(folder))
    (dest/"result.json").write_text(json.dumps(result, indent=2)+"\n", newline="\n")
    print(result)
