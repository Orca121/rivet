"""Exercise cancellation and staging in a new local repository only."""

import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

from probe_dock import capture, window_for
from probe_workspace import click, key
from PIL import Image, ImageChops


def exercise(exe, out, theme, root):
    repo = root / "merge-review"
    repo.mkdir()
    config = root / "settings.txt"
    config.write_text(f"theme={theme}\nenable_indexing=false\n")
    env = dict(os.environ, REBASED_CONFIG=str(config), REBASED_START="status", REBASED_THEME=theme,
               GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z", GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for name in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO",
                 "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(name, None)

    def git(*args, expected=0):
        result = subprocess.run(["git", *args], cwd=repo, env=env, capture_output=True)
        if result.returncode != expected:
            raise RuntimeError(result.stderr.decode(errors="replace"))
        return result.stdout

    git("init", "-b", "main")
    for name, value in (("user.name", "Fixture"), ("user.email", "test@example.invalid"),
                        ("core.autocrlf", "false"), ("merge.conflictStyle", "diff3"), ("commit.gpgsign", "false"),
                        ("rerere.enabled", "false"), ("core.hooksPath", str(root / "no-hooks"))):
        git("config", name, value)
    path = repo / "settings.txt"

    def revise(value):
        path.write_bytes(f"[layout]\nview = {value}\nzoom = 100\n".encode())
        git("add", "settings.txt")
        git("commit", "-m", value)

    revise("default")
    git("switch", "-c", "topic")
    revise("editor")
    git("switch", "main")
    revise("dock")
    git("merge", "topic", "--no-edit", expected=1)
    head = git("rev-parse", "HEAD")
    original = path.read_bytes()
    stages = git("ls-files", "-u")
    if not stages or b"<<<<<<<" not in original:
        raise RuntimeError("Expected a merge conflict")
    user = ctypes.windll.user32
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
        time.sleep(3)
        rect = wintypes.RECT()
        user.GetClientRect(hwnd, ctypes.byref(rect))
        dpi = user.GetDpiForWindow(hwnd)
        width, height = rect.right * 96 / dpi, rect.bottom * 96 / dpi

        def record(label):
            if window_for(process.pid) != hwnd:
                raise RuntimeError("Window changed")
            capture(hwnd, out / (label + ".png"), process.pid)

        def check_result_change(before, after):
            region = (rect.right // 3 + round(24 * dpi / 96), round(135 * dpi / 96),
                      rect.right * 2 // 3 - round(24 * dpi / 96), rect.bottom // 2)
            with Image.open(out / (before + ".png")) as first, Image.open(out / (after + ".png")) as second:
                delta = ImageChops.difference(first.crop(region), second.crop(region)).convert("L")
                if sum(delta.histogram()[20:]) < 250:
                    raise RuntimeError(f"Result editor did not change after {after}")

        click(hwnd, 130, 117)
        time.sleep(1)
        record("conflict")
        click(hwnd, 95, height - 58)
        record("left")
        check_result_change("conflict", "left")
        key(hwnd, 0x1B)
        time.sleep(1)
        record("cancelled")
        check_result_change("left", "cancelled")
        if path.read_bytes() != original or git("ls-files", "-u") != stages:
            raise RuntimeError("Cancel changed the file or index")
        click(hwnd, 130, 117)
        time.sleep(1)
        click(hwnd, 211, height - 58)
        record("right")
        check_result_change("conflict", "right")
        check_result_change("left", "right")
        click(hwnd, width - 122, height - 58)
        for _ in range(50):
            if not git("ls-files", "-u"):
                break
            time.sleep(0.1)
        time.sleep(1)
        record("applied")
        expected = git("show", "topic:settings.txt")
        if git("ls-files", "-u") or git("show", ":settings.txt") != expected or path.read_bytes() != expected:
            raise RuntimeError("Expected the incoming resolution in the work tree and index")
        if git("rev-parse", "HEAD") != head:
            raise RuntimeError("Applying a resolution created a commit")
        return dict(theme=theme, dpi=dpi, client=[rect.right, rect.bottom], head=head.decode().strip(),
                    git=git("--version").decode().strip(), binary=hashlib.sha256(exe.read_bytes()).hexdigest(),
                    original_sha256=hashlib.sha256(original).hexdigest(), result=expected.decode(),
                    cancel_preserved_stages=True, worktree_and_index_match_topic=True, head_unchanged=True)
    finally:
        if hwnd and window_for(process.pid) == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
            raise
        if process.returncode:
            raise RuntimeError(f"Client exited with {process.returncode}")


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    output = Path(sys.argv[2]).resolve()
    output.mkdir(parents=True, exist_ok=False)
    with TemporaryDirectory() as folder:
        report = exercise(Path(sys.argv[1]).resolve(), output, sys.argv[3], Path(folder))
    (output / "manifest.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(report)
