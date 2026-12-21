"""Render native UI scenarios in an isolated Windows configuration."""

import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

from PIL import Image

from probe_dock import capture, window_for


def assert_theme(path, theme):
    expected = (25, 26, 28) if theme == "dark" else (255, 255, 255)
    with Image.open(path) as image:
        sample = image.getpixel((image.width // 2, image.height * 4 // 5))[:3]
    if any(abs(actual - target) > 2 for actual, target in zip(sample, expected)):
        raise RuntimeError(f"Expected {theme} background, got {sample}")


def run(args, scenario, theme, inspect=None, *, ui_size=None):
    user = ctypes.windll.user32
    name = f"{scenario}-{theme}"
    font = ""
    if ui_size is not None:
        name += f"-size-{ui_size}"
        font = f"custom_font=true\nui_size={ui_size}\n"
    config = args.out / f"{name}.txt"
    config.write_text(
        f"theme={theme}\nenable_indexing=false\nlog_in_editor={str(scenario != 'tool').lower()}\n{font}",
        encoding="utf-8",
    )
    env = dict(os.environ, REBASED_CONFIG=str(config), GIT_OPTIONAL_LOCKS="0", REBASED_THEME=theme)
    for key in ("REBASED_TERMINAL_COMMAND", "REBASED_PANIC_ON_START", "REBASED_REPO"):
        env.pop(key, None)
    env["REBASED_START"] = "log" if scenario == "tool" else scenario
    preview = scenario == "controls"
    title = "Interface Preview" if preview else "Rebased"
    command = [args.exe] if preview else [args.exe, args.repo]
    info = {"theme": theme, "scenario": scenario}
    if not preview:
        info["head"] = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=args.repo, env=env, text=True).strip()
        info["manifest"] = args.repo.with_suffix(".manifest.json").name
    process = subprocess.Popen(command, env=env)
    hwnd = None
    try:
        for _ in range(250):
            hwnd = window_for(process.pid, title)
            if hwnd or process.poll() is not None:
                break
            time.sleep(0.1)
        if not hwnd:
            raise RuntimeError(f"No {title} window, exit {process.poll()}")
        if args.maximize and not preview:
            user.ShowWindow(hwnd, 3)
        time.sleep(args.settle)
        if window_for(process.pid, title) != hwnd or user.IsHungAppWindow(hwnd):
            raise RuntimeError("Window stopped responding")
        for attempt in range(6):
            try:
                info.update(capture(hwnd, args.out / f"{name}.png", process.pid))
                break
            except RuntimeError as error:
                if str(error) != "Invalid capture" or attempt == 5:
                    raise
                time.sleep(1)
        if inspect:
            inspect(hwnd, process.pid, name)
        if args.log_actions and scenario == "log":
            from probe_log import run_log
            info["log"] = run_log(hwnd, process.pid, args.out, info["head"])
        if args.pane_actions and scenario == "log":
            from probe_workspace import pane_steps
            info["panes"] = pane_steps(hwnd, process.pid, args.out)
        if args.commit_actions and scenario == "log":
            from probe_commit import run_commit
            info["commit"] = run_commit(hwnd, process.pid, args.out, args.repo, env)
        if args.dock_actions and scenario == "log":
            from probe_workspace import dock_steps
            info["actions"] = dock_steps(hwnd, process.pid, args.out, config)
        if preview:
            assert_theme(args.out / f"{name}.png", theme)
            for code in (0x09, 0x0D):
                user.PostMessageW(hwnd, 0x100, code, 1)
                user.PostMessageW(hwnd, 0x101, code, 0xC0000001)
                time.sleep(0.3)
            after = args.out / f"{name}-tab-enter.png"
            capture(hwnd, after, process.pid)
            assert_theme(after, "light" if theme == "dark" else "dark")
    finally:
        if hwnd and window_for(process.pid, title) == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            start = time.monotonic()
            process.wait(timeout=15)
            info["exit_seconds"] = round(time.monotonic() - start, 3)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
            raise
    if process.returncode:
        raise RuntimeError(f"Rebased exited with {process.returncode}")
    print(name, info)
    return info


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, default=Path("target/release/rebased-app.exe"))
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--scenarios", nargs="+", default=["controls"])
    parser.add_argument("--themes", nargs="+", choices=["dark", "light"], default=["dark"])
    parser.add_argument("--log-actions", action="store_true")
    parser.add_argument("--commit-actions", action="store_true")
    parser.add_argument("--dock-actions", action="store_true")
    parser.add_argument("--maximize", action="store_true")
    parser.add_argument("--settle", type=float, default=2.0)
    parser.add_argument("--pane-actions", action="store_true")
    args = parser.parse_args()
    if sum((args.dock_actions, args.log_actions, args.commit_actions, args.pane_actions)) > 1:
        parser.error("Use separate configurations for the dock and log workflows")
    if any(s != "controls" for s in args.scenarios) and (args.repo is None or not args.repo.is_dir()):
        parser.error("Repository scenarios require --repo")
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    report = {
        "executable_sha256": hashlib.sha256(args.exe.read_bytes()).hexdigest(),
        "git": subprocess.check_output(["git", "--version"], text=True, env=dict(os.environ, GIT_OPTIONAL_LOCKS="0")).strip(),
        "samples": [],
    }
    for theme in args.themes:
        for scenario in args.scenarios:
            report["samples"].append(run(args, scenario, theme))
            (args.out / "capture.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
