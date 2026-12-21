"""Measure Windows toolbar and dropdown labels on a disposable rivet/dev fixture."""

import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

from PIL import Image, ImageChops
from probe_dock import capture
from probe_ui import run
from probe_workspace import click, key


def bounds(image, left, right, top=19, bottom=66):
    points = []
    for x in range(left, right):
        base = image.getpixel((x, top - 3))
        for y in range(top, bottom):
            color = image.getpixel((x, y))
            if sum(abs(a - b) for a, b in zip(color, base)) > 220:
                points.append((x, y))
    if not points:
        raise RuntimeError(f"Missing text in region {(left, right, top, bottom)}")
    xs, ys = zip(*points)
    return [min(xs), min(ys), max(xs), max(ys)]


def check_menus(out, theme, sample):
    def frame(label):
        with Image.open(out / f"log-{theme}{label}.png") as image:
            return image.convert("RGB")

    project = frame("-project")
    branch = frame("-branch")
    for key, area in (("project", bounds(project, 215, 325, 192, 230)),
                      ("branch", bounds(branch, 538, 630, 238, 277))):
        sample[key + "_menu"] = area
        for axis in (0, 1):
            size = area[axis + 2] - area[axis]
            expected = sample[key][axis + 2] - sample[key][axis]
            if abs(size - expected) > 1:
                raise RuntimeError(f"{theme} {key} size differs between menu and toolbar")
    region = (985, 235, 1180, 310)
    if not ImageChops.difference(branch.crop(region), frame("-submenu").crop(region)).getbbox():
        raise RuntimeError("The branch submenu did not open")
    region = (540, 90, 1150, 315)
    if ImageChops.difference(frame("").crop(region), frame("-closed").crop(region)).getbbox():
        raise RuntimeError("Escape did not restore the workspace")


def check_dropdowns(out, theme, sample):
    # Text regions and expected ink widths in physical pixels at 192 DPI.
    labels = {
        "filter": ((645, 720, 300, 340), 40),  # dev
        "view": ((1570, 1790, 245, 283), 194),  # Show References
        "tools": ((34, 180, 386, 424), 125),  # Bookmarks
        "changes": ((340, 645, 288, 325), 270),  # Show Unversioned Files
        "theme": ((1215, 1390, 398, 437), 138),  # Islands Dark
    }
    sample["dropdowns"] = {}
    for name, (region, width) in labels.items():
        with Image.open(out / f"log-{theme}-{name}.png") as frame:
            area = bounds(frame.convert("RGB"), *region)
        w, h = area[2] - area[0] + 1, area[3] - area[1] + 1
        if abs(w - width) > 2 or not 18 <= h <= 21:
            raise RuntimeError(f"{theme} {name} dropdown text measured {w}x{h}, expected {width}±2 x 18–21")
        sample["dropdowns"][name] = area


def main():
    ctypes.windll.user32.SetProcessDPIAware()
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--menus", action="store_true")
    parser.add_argument("--dropdowns", action="store_true")
    parser.add_argument("--settle", type=float, default=5)
    parser.set_defaults(maximize=True, log_actions=False, pane_actions=False,
                        commit_actions=False, dock_actions=False)
    args = parser.parse_args()
    args.menus |= args.dropdowns
    args.exe = args.exe.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    for variable in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
        env.pop(variable, None)
    report = dict(binary=hashlib.sha256(args.exe.read_bytes()).hexdigest(),
                  git=subprocess.check_output(["git", "--version"], env=env, text=True).strip())
    with tempfile.TemporaryDirectory(dir=args.out.resolve()) as root:
        args.repo = Path(root) / "rivet"
        args.repo.mkdir()
        subprocess.run(["git", "init", "-q", "-b", "dev"], cwd=args.repo, env=env, check=True)
        subprocess.run(["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.org",
                        "-c", "commit.gpgSign=false", "-c", f"core.hooksPath={root}/no-hooks",
                        "commit", "-q", "--allow-empty", "-m", "Toolbar sample"], cwd=args.repo, env=env, check=True)

        def git(*command):
            return subprocess.check_output(["git", *command], cwd=args.repo, env=env, text=True).strip()

        head = git("rev-parse", "HEAD")

        def menus(hwnd, pid, name):
            for label, x in (("project", 131), ("branch", 301)):
                click(hwnd, x, 20)
                capture(hwnd, args.out / f"{name}-{label}.png", pid)
                if label == "branch":
                    for code in (0x26, 0x27):
                        key(hwnd, code)
                    capture(hwnd, args.out / f"{name}-submenu.png", pid)
                    key(hwnd, 0x1B)
                key(hwnd, 0x1B)
            capture(hwnd, args.out / f"{name}-closed.png", pid)
            if not args.dropdowns:
                return

            def dropdown(label, x, y):
                click(hwnd, x, y)
                capture(hwnd, args.out / f"{name}-{label}.png", pid)
                key(hwnd, 0x1B)

            dropdown("filter", 325, 99)
            dropdown("view", 947, 99)
            dropdown("tools", 20, 145)
            click(hwnd, 20, 60)
            dropdown("changes", 165, 100)
            click(hwnd, 1275, 22)
            dropdown("theme", 741, 178)
            key(hwnd, 0x1B)

        for theme in ("light", "dark"):
            sample = run(args, "log", theme, menus if args.menus else None)
            sample.pop("manifest")
            if sample["dpi"] != 192:
                raise RuntimeError("The reference captures require 192 DPI")
            with Image.open(args.out / f"log-{theme}.png") as frame:
                image = frame.convert("RGB")
            sample["project"] = bounds(image, 232, 295)
            sample["branch"] = bounds(image, 578, 630)
            if args.menus:
                check_menus(args.out, theme, sample)
                if args.dropdowns:
                    check_dropdowns(args.out, theme, sample)
                if git("branch", "--show-current") != "dev" or git("rev-parse", "HEAD") != head or git("status", "--porcelain"):
                    raise RuntimeError("Opening a selector modified the repository")
                sample.update(submenu_opened=True, escape_restored=True, git_unchanged=True)
            report[theme] = sample
            print(theme, sample)
    (args.out / "toolbar.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    for theme in ("light", "dark"):
        for label, reference in (("project", [240, 31, 287, 49]), ("branch", [583, 31, 622, 49])):
            actual = report[theme][label]
            if any(abs(a - b) > 2 for a, b in zip(actual, reference)):
                raise RuntimeError(f"{theme} {label} bounds {actual} differ from {reference}")


if __name__ == "__main__":
    main()
