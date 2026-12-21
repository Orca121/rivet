"""Measure the Windows project and branch labels on a disposable rivet/dev fixture."""

import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

from PIL import Image
from probe_ui import run


def bounds(image, left, right):
    points = []
    for x in range(left, right):
        base = image.getpixel((x, 12))
        for y in range(19, 66):
            color = image.getpixel((x, y))
            if sum(abs(a - b) for a, b in zip(color, base)) > 220:
                points.append((x, y))
    if not points:
        raise RuntimeError("Missing toolbar label")
    xs, ys = zip(*points)
    return [min(xs), min(ys), max(xs), max(ys)]


def main():
    ctypes.windll.user32.SetProcessDPIAware()
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.set_defaults(maximize=True, settle=5, log_actions=False, pane_actions=False,
                        commit_actions=False, dock_actions=False)
    args = parser.parse_args()
    args.exe = args.exe.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_AUTHOR_DATE="2023-11-15T12:00:00Z",
               GIT_COMMITTER_DATE="2023-11-15T12:00:00Z")
    report = dict(binary=hashlib.sha256(args.exe.read_bytes()).hexdigest(),
                  git=subprocess.check_output(["git", "--version"], env=env, text=True).strip())
    with tempfile.TemporaryDirectory() as root:
        args.repo = Path(root) / "rivet"
        args.repo.mkdir()
        subprocess.run(["git", "init", "-q", "-b", "dev"], cwd=args.repo, env=env, check=True)
        subprocess.run(["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.org",
                        "-c", "commit.gpgSign=false", "-c", f"core.hooksPath={root}/no-hooks",
                        "commit", "-q", "--allow-empty", "-m", "Toolbar sample"], cwd=args.repo, env=env, check=True)
        for theme in ("light", "dark"):
            sample = run(args, "log", theme)
            sample.pop("manifest")
            if sample["dpi"] != 192:
                raise RuntimeError("The reference captures require 192 DPI")
            with Image.open(args.out / f"log-{theme}.png") as frame:
                image = frame.convert("RGB")
            sample["project"] = bounds(image, 232, 295)
            sample["branch"] = bounds(image, 578, 630)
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
