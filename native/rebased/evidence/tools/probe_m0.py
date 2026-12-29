"""Capture the five M0 views in a disposable Windows profile and Git repository."""

import argparse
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

from PIL import Image, ImageChops
from probe_conflict import has_discard_prompt
from probe_dock import capture, window_for
from probe_workspace import click, key


def fixture(root, env):
    repo = root / "sample"
    builder = Path(__file__).with_name("build_fixture.py")
    subprocess.run([sys.executable, builder, "--out", repo, "--commits", "160", "--files", "12"],
                   env=env, check=True)
    manifest = json.loads((root / "sample.manifest.json").read_bytes())

    def git(*args, expected=0):
        result = subprocess.run(["git", *args], cwd=repo, env=env, capture_output=True)
        if result.returncode != expected:
            raise RuntimeError(result.stderr.decode(errors="replace"))
        return result.stdout

    def revise(view):
        (repo / "settings.txt").write_bytes(f"[layout]\nview = {view}\nzoom = 100\nshow_details = true\n".encode())
        git("add", "settings.txt")
        git("commit", "-m", view)

    git("config", "merge.conflictStyle", "diff3")
    prefs = repo / "display.ini"
    prefs.write_bytes("[editor]\nfont_size = 13\nline_numbers = true\n\n[log]\nlimit = 100\nlabel = 日志\n".encode())
    git("add", "display.ini")
    revise("default")
    git("switch", "-c", "topic")
    revise("editor")
    git("switch", "main")
    revise("dock")
    git("merge", "topic", "--no-edit", expected=1)
    prefs.write_bytes("[editor]\nfont_size = 14\nline_numbers = true\n\n[log]\nlimit = 250\nlabel = 提交日志\nshow_graph = true\n".encode())
    with (repo / "activity.log").open("wb") as stream:
        for i in range(160_000):
            stream.write(f"2026-12-28 12:{i // 60 % 60:02d}:{i % 60:02d}  INFO  workspace  Loaded revision {i:06d} from history\n".encode())

    def state():
        stages = git("ls-files", "-u", "--", "settings.txt").decode().splitlines()
        if [line.split()[2] for line in stages] != ["1", "2", "3"]:
            raise RuntimeError("Expected all three conflict stages")
        return dict(head=git("rev-parse", "HEAD").decode().strip(), stages=stages,
                    all_commits=int(git("rev-list", "--count", "--all")),
                    reader_bytes=(repo / "activity.log").stat().st_size,
                    diff_sha256=hashlib.sha256(git("diff", "--", "display.ini")).hexdigest(),
                    file_sha256=hashlib.sha256((repo / "settings.txt").read_bytes()).hexdigest())

    return repo, manifest, state


def snapshot(trace, name, expected, viewport):
    for _ in range(80):
        lines = [line.split() for line in trace.read_text(errors="replace").splitlines() if line.startswith("M0 ")]
        if lines and lines[-1][1:5] == [*viewport, name]:
            values = list(map(int, lines[-1][5:]))
            if name.startswith("log-") and values != [expected["all_commits"]]:
                raise RuntimeError(f"Git and visible Log counts disagree: {values}")
            if name == "editor" and (values != [expected["reader_bytes"], 160_000] or values[0] < 10 * 1024**2):
                raise RuntimeError("Large file was truncated")
            if name == "diff" and values[0] <= 0:
                raise RuntimeError("Empty sample diff")
            return " ".join(lines[-1])
        time.sleep(0.15)
    raise RuntimeError(f"Expected {name} at {viewport}. Last records: {lines[-3:]}")


def check_interaction(hwnd, pid, before, factor, name, temp, width, height):
    user = ctypes.windll.user32
    if name == "merge":
        scale = factor * 96 / user.GetDpiForWindow(hwnd)
        with Image.open(before) as frame:
            area = frame.crop((frame.width // 3, round(113 * factor),
                               frame.width * 2 // 3, round(320 * factor))).convert("RGB")
            delta = ImageChops.difference(area, Image.new("RGB", area.size, "#45302b")).convert("L")
            marked = [y for y in range(area.height)
                      if sum(delta.crop((0, y, area.width, y + 1)).histogram()[:3]) >= 8 * factor]
            span = (marked[-1] - marked[0] + 1) / factor if marked else 0
            if len(marked) < 132 * factor or abs(span - 147) > 2:
                raise RuntimeError("Opening Merge with M did not preserve the seven-line diff3 block")
        click(hwnd, 95 * scale, (height - 58) * scale)
        region = (width // 3 + 30, 135, width // 3 + 380, 340)
        action = "accept_left_preview"
    else:
        top = height - 210 if name == "log-tool" else 230
        start = {"editor": 440, "log-tool": 266, "log-editor": 85}[name]
        region = (start, top, start + 490, top + 150)
        action = "wheel_down"
        point = wintypes.POINT(round((region[0] + 100) * factor), round((top + 15) * factor))
        user.PostMessageW(hwnd, 0x200, 0, point.x | (point.y << 16))
        if not user.ClientToScreen(hwnd, ctypes.byref(point)):
            raise RuntimeError("No test window origin")
        time.sleep(0.2)
        for _ in range(4):
            user.PostMessageW(hwnd, 0x20A, (-120 & 0xffff) << 16, (point.x & 0xffff) | (point.y << 16))
            time.sleep(0.055)
    time.sleep(0.65)
    after = temp / "interaction.png"
    capture(hwnd, after, pid)
    box = tuple(round(v * factor) for v in region)
    with Image.open(before) as a, Image.open(after) as b:
        delta = ImageChops.difference(a.crop(box), b.crop(box)).convert("L")
        count = sum(delta.histogram()[30:])
    if count < 250 * factor**2:
        raise RuntimeError(f"{action} did not change the content of {name}: {count}")
    result = dict(action=action, region=box, changed_pixels=count)
    if name == "merge":
        result.update(initial_highlight_height=span)
    return result


def run(exe, repo, root, env, out, layout, compat, native, expected):
    config = root / f"{layout}.txt"
    config.write_text(f"theme=dark\nenable_indexing=false\nlog_in_editor={str(layout == 'editor').lower()}\n")
    env = dict(env, REBASED_CONFIG=str(config), REBASED_START="m0")
    if compat:
        env["__COMPAT_LAYER"] = "DPIUNAWARE"
    trace = root / f"{layout}.log"
    user = ctypes.windll.user32
    with trace.open("wb") as log:
        app = subprocess.Popen([exe, repo], env=env, cwd=root, stderr=log)
    hwnd = None
    records = {}
    try:
        for _ in range(200):
            hwnd = window_for(app.pid, "Rivet")
            if hwnd or app.poll() is not None:
                break
            time.sleep(0.1)
        if not hwnd or (not native and user.GetDpiForWindow(hwnd) != 96):
            raise RuntimeError("Missing Rivet window or unexpected DPI")
        time.sleep(1)
        client, outer = wintypes.RECT(), wintypes.RECT()
        if not user.GetClientRect(hwnd, ctypes.byref(client)) or not user.GetWindowRect(hwnd, ctypes.byref(outer)):
            raise RuntimeError("No window bounds")
        if native:
            user.ShowWindow(hwnd, 3)
            time.sleep(1)
            if not user.GetClientRect(hwnd, ctypes.byref(client)):
                raise RuntimeError("No maximized client bounds")
            width, height = client.right, client.bottom
        else:
            factor = user.GetDpiForSystem() / 96 if compat else 1
            width, height = round(1920 * factor), round(1080 * factor)
            # Keep the full off-screen client even when the desktop is smaller.
            if not user.SetWindowPos(hwnd, 0, 0, 0, width + outer.right - outer.left - client.right,
                                     height + outer.bottom - outer.top - client.bottom, 0x400 | 0x10 | 0x04):
                raise RuntimeError("Window resize failed")
        dpi = user.GetDpiForWindow(hwnd) / 96
        factor = user.GetDpiForSystem() / 96 if compat else dpi
        viewport = [f"{v:g}" for v in (width / factor, height / factor, dpi)]
        steps = ["log-" + layout]
        if layout == "editor":
            steps += ["diff", "editor", "merge"]
        for name in steps:
            if window_for(app.pid, "Rivet") != hwnd:
                raise RuntimeError("Lost test window")
            if name == "log-tool":
                key(hwnd, ord("3"))
                key(hwnd, ord("2"))
            elif name == "diff":
                for code in (ord("1"), 0x24, 0x28, 0x0D):
                    key(hwnd, code)
            elif name == "editor":
                click(hwnd, 20 * factor / dpi, 112 * factor / dpi)
                time.sleep(0.6)
                for code in (*map(ord, "ACT"), 0x0D):
                    key(hwnd, code)
            elif name == "merge":
                click(hwnd, 20 * factor / dpi, 62 * factor / dpi)
                key(hwnd, ord("M"))
            try:
                view = snapshot(trace, name, expected, viewport)
            except RuntimeError:
                capture(hwnd, out / f"{name}-failure.png", app.pid)
                raise
            time.sleep(0.8)
            path = out / f"{name}.png"
            result = capture(hwnd, path, app.pid)
            with Image.open(path) as frame:
                if frame.size != (width, height):
                    raise RuntimeError(f"Unexpected frame dimensions {frame.size}")
            records[name] = dict(gpui=view, capture=result, sha256=hashlib.sha256(path.read_bytes()).hexdigest())
            print(view, result, flush=True)
            if name != "diff":
                records[name]["interaction"] = check_interaction(hwnd, app.pid, path, factor, name, root,
                                                                  round(width / factor), round(height / factor))
        if layout == "editor":
            key(hwnd, 0x1B)
            capture(hwnd, root / "discard.png", app.pid)
            if not has_discard_prompt(root / "discard.png", factor):
                raise RuntimeError("Missing confirmation for a modified merge result")
            key(hwnd, 0x09)
            key(hwnd, 0x0D)
            time.sleep(0.5)
            capture(hwnd, root / "cancelled.png", app.pid)
            if has_discard_prompt(root / "cancelled.png", factor):
                raise RuntimeError("The merge confirmation is still visible")
            with Image.open(root / "interaction.png") as before, Image.open(root / "cancelled.png") as after:
                box = records["merge"]["interaction"]["region"]
                change = ImageChops.difference(before.crop(box), after.crop(box)).convert("L")
                count = sum(change.histogram()[30:])
                if count < 250 * factor**2:
                    raise RuntimeError("Conflict editor still visible after discard")
                records["merge"]["interaction"]["discard_changed_pixels"] = count
    finally:
        failed = sys.exc_info()[0] is not None
        if hwnd and window_for(app.pid, "Rivet") == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            app.wait(timeout=10)
        except subprocess.TimeoutExpired:
            app.terminate()
            app.wait()
            if not failed:
                raise
    if app.returncode:
        raise RuntimeError(f"Rivet exited with {app.returncode}")
    return records


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    scale = parser.add_mutually_exclusive_group()
    scale.add_argument("--compat", action="store_true", help="Use Windows DPI virtualization only for Rivet")
    scale.add_argument("--native", action="store_true", help="Maximize at the current display scale")
    args = parser.parse_args()
    if not os.environ.get("REBASED_FRAME") or not Path(os.environ["REBASED_FRAME"]).is_file():
        parser.error("Set REBASED_FRAME to the Windows window capture helper")
    user = ctypes.windll.user32
    user.SetProcessDPIAware()
    args.out.mkdir(parents=True, exist_ok=False)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "REBASED_", "__COMPAT_LAYER"))}
    env.update(GIT_OPTIONAL_LOCKS="0", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="NUL")
    for role in ("AUTHOR", "COMMITTER"):
        env[f"GIT_{role}_NAME"] = "Fixture"
        env[f"GIT_{role}_EMAIL"] = "test@example.invalid"
        env[f"GIT_{role}_DATE"] = "2023-11-15T12:00:00Z"
    with TemporaryDirectory(dir=args.out.resolve()) as temp:
        root = Path(temp)
        env.update(TEMP=temp, TMP=temp)
        repo, manifest, state = fixture(root, env)
        before = state()
        views = {}
        for layout in ("editor", "tool"):
            views.update(run(args.exe.resolve(), repo, root, env, args.out, layout, args.compat, args.native, before))
            if before != state():
                raise RuntimeError("HEAD, conflict stages or file changed")
        report = dict(executable_sha256=hashlib.sha256(args.exe.read_bytes()).hexdigest(),
                      system_dpi=user.GetDpiForSystem(), dpi_virtualization=args.compat,
                      fixture=manifest, conflict_before_and_after=before, views=views)
        (args.out / "m0.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
