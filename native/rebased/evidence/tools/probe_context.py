"""Check context menus in the Windows Log, Commit and Project views."""

import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import tempfile
import time

from PIL import Image, ImageChops

from probe_dock import capture
from probe_project import setup
from probe_toolbar import bounds
from probe_ui import run
from probe_workspace import click, key


def check_contexts(out, theme, *, large=False):
    # Physical pixels at 192 DPI. Measure the first item where a delayed tooltip can appear.
    labels = {
        "log": ((550, 746, 279, 320), 111, 19),  # Show Diff
        "detail": ((2210, 2380, 415, 453), 111, 19),  # Show Diff
        "branch": ((256, 456, 352, 392), 178, 25),  # Show in Git Log
        "commit": ((324, 497, 330, 370), 111, 19),  # Show Diff
        "project": ((290, 465, 308, 347), 80, 25),  # Expand
        "tab": ((1080, 1234, 136, 175), 61, 19),  # Close
        "hover": ((570, 852, 298, 328), 271, 22),  # Create the example project
    }
    if large:
        labels = {
            "log": ((549, 827, 281, 331), 147, 26),  # Show Diff
            "view": ((1440, 1800, 250, 305), 257, 26),  # Show References
        }
    prefix = f"log-{theme}" + ("-size-16" if large else "")
    results = {}
    for label, (region, width, height) in labels.items():
        with Image.open(out / f"{prefix}-{label}.png") as frame:
            image = frame.convert("RGB")
        area = bounds(image, *region)
        w, h = area[2] - area[0] + 1, area[3] - area[1] + 1
        if abs(w - width) > 2 or abs(h - height) > 1:
            raise RuntimeError(f"{theme} {label} text measured {w}x{h}, expected {width}x{height}")
        if label not in ("hover", "view"):
            left, top, right, bottom = area
            box = (left, top, right + 1, bottom + 1)
            with Image.open(out / f"{prefix}-{label}-closed.png") as closed:
                delta = ImageChops.difference(image.crop(box), closed.crop(box).convert("RGB"))
            if sum(delta.convert("L").histogram()[50:]) < 0.15 * w * h:
                raise RuntimeError(f"Escape did not dismiss the {label} menu")
        results[label] = area
    return results


def exercise(args, hwnd, pid, name, *, log_only=False):
    user = ctypes.windll.user32
    rect = wintypes.RECT()
    if not user.GetClientRect(hwnd, ctypes.byref(rect)):
        raise RuntimeError("Cannot read the client size")
    if (rect.right, rect.bottom, user.GetDpiForWindow(hwnd)) != (2880, 1704, 192):
        raise RuntimeError("The context menu samples require a 2880 by 1704 client at 192 DPI")

    def context(label, x, y):
        point = (2 * x) | (2 * y << 16)
        for message, pressed in ((0x200, 0), (0x204, 2), (0x205, 0)):
            user.PostMessageW(hwnd, message, pressed, point)
        time.sleep(0.6)
        capture(hwnd, args.out / f"{name}-{label}.png", pid)
        key(hwnd, 0x1B)
        capture(hwnd, args.out / f"{name}-{label}-closed.png", pid)

    context("log", 270, 134)
    if log_only:
        click(hwnd, 947, 99)
        capture(hwnd, args.out / f"{name}-view.png", pid)
        key(hwnd, 0x1B)
        return
    user.PostMessageW(hwnd, 0x200, 0, 540 | (500 << 16))
    time.sleep(0.2)
    user.PostMessageW(hwnd, 0x200, 0, 540 | (268 << 16))
    time.sleep(0.9)
    capture(hwnd, args.out / f"{name}-hover.png", pid)
    click(hwnd, 270, 134)
    context("detail", 1100, 202)
    click(hwnd, 58, 101)
    context("branch", 123, 170)
    click(hwnd, 20, 60)
    context("commit", 157, 159)
    click(hwnd, 20, 112)
    context("project", 140, 148)
    click(hwnd, 145, 196, twice=True)
    context("tab", 535, 62)


def main():
    ctypes.windll.user32.SetProcessDPIAware()
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--settle", type=float, default=10)
    parser.set_defaults(maximize=True, log_actions=False, pane_actions=False,
                        commit_actions=False, dock_actions=False)
    args = parser.parse_args()
    args.exe = args.exe.resolve()
    args.out = args.out.resolve()
    args.out.mkdir(parents=True)
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(key, None)
    report = dict(binary=hashlib.sha256(args.exe.read_bytes()).hexdigest())
    with tempfile.TemporaryDirectory(dir=args.out) as root:
        args.repo, state, head = setup(Path(root), env)
        before = state()
        for theme in ("light", "dark"):
            sample = run(args, "log", theme, lambda *event: exercise(args, *event))
            sample.pop("manifest")
            sample["text_bounds"] = check_contexts(args.out, theme)
            if state() != before or sample["head"] != head:
                raise RuntimeError("Context menus changed the repository")
            sample["git_unchanged"] = True
            report[theme] = sample
            print(theme, sample, flush=True)
        large = run(args, "log", "light", lambda *event: exercise(args, *event, log_only=True), ui_size=16)
        large.pop("manifest")
        large["text_bounds"] = check_contexts(args.out, "light", large=True)
        if state() != before or large["head"] != head:
            raise RuntimeError("The large type sample changed the repository")
        large["git_unchanged"] = True
        report["large"] = large
    (args.out / "context.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
