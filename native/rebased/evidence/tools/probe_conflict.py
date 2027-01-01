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


def has_discard_prompt(path, scale):
    with Image.open(path) as frame:
        x, y = frame.width // 2, frame.height // 2
        area = x, y, x + round(218 * scale), y + round(116 * scale)
        counts = frame.crop(area).convert("RGB").getcolors(1000000)
    blue = sum(n for n, (r, g, b) in counts if b - r > 100 and b - g > 65)
    return blue >= 700 * scale**2


def measure_panes(path, dpi):
    scale = dpi / 96
    with Image.open(path) as frame:
        image = frame.convert("L")
    pitches = []
    for i in range(3):
        x = image.width * i // 3 + round(30 * scale)
        area = image.crop((x, round(125 * scale), x + round(155 * scale), round(320 * scale)))
        background = max(area.getcolors())[1]
        pixels = area.load()
        rows = [y for y in range(area.height)
                if sum(abs(pixels[x, y] - background) > 55 for x in range(area.width)) > 5]
        starts = [y for j, y in enumerate(rows) if not j or y - rows[j - 1] > 5 * scale]
        if len(starts) < 3:
            raise RuntimeError(f"Cannot locate the three sample lines in pane {i}: {starts}")
        pitches.append([round((b - a) / scale, 1) for a, b in zip(starts[:2], starts[1:3])])
    return pitches


def count_gutter(path, dpi, color):
    with Image.open(path) as frame:
        width = round(14 * dpi / 96)
        rail = round(43 * dpi / 96)
        y = round(114 * dpi / 96)
        height = frame.height - round(100 * dpi / 96)
        counts = []
        for pane in range(3):
            start = round(rail + (frame.width - 2 * rail) * pane / 3)
            band = frame.crop((start, y, start + width, height)).convert("RGB")
            counts.append(sum(n for n, rgb in band.getcolors(band.width * band.height) if rgb == color))
        return counts


def exercise(exe, out, theme, root, typography=False, multiple=False, keyboard=False, gutter=True):
    multiple = multiple or keyboard
    repo = root / "merge-review"
    repo.mkdir()
    config = root / "settings.txt"
    settings = f"theme={theme}\nenable_indexing=false\n"
    if not gutter:
        settings += "merge_gutter=false\n"
    if typography:
        settings += "editor_font=JetBrains Mono\neditor_size=18\nline_spacing=15\n"
    if keyboard:
        settings += ("shortcut=diff.previous=F6\nshortcut=merge.left=F8\n"
                     "shortcut=merge.right=F9\nshortcut=merge.focus=F11\n")
    config.write_text(settings)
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
        sample = "same sample\n" * 3 if typography else ""
        content = f"{sample}[layout]\nview = {value}\nzoom = 100\n"
        if multiple:
            content += "".join(f"column_{i} = visible\n" for i in range(52))
            content += f"[history]\npanel = {value}\n"
        path.write_bytes(content.encode())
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
    if not stages or original.count(b"<<<<<<<") != (2 if multiple else 1):
        raise RuntimeError("Unexpected number of Git conflict blocks")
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
            path = out / (label + ".png")
            for attempt in range(3):
                if window_for(process.pid) != hwnd:
                    raise RuntimeError("Window changed")
                try:
                    capture(hwnd, path, process.pid)
                    return path
                except (subprocess.CalledProcessError, subprocess.TimeoutExpired, RuntimeError) as error:
                    if attempt == 2 or (isinstance(error, RuntimeError) and str(error) != "Invalid capture"):
                        raise
                    time.sleep(0.5)

        def check_marks(label, visible):
            palette = Path(__file__).resolve().parents[2] / "app/assets/appearance.json"
            scheme = "Light" if theme == "light" else "Dark"
            colors = json.loads(palette.read_text(encoding="utf-8"))["schemes"][scheme]
            color = tuple(bytes.fromhex(colors["MODIFIED_LINES_COLOR"]))
            counts = count_gutter(out / (label + ".png"), dpi, color)
            if counts[0] or counts[2] or (counts[1] >= 20 * (dpi / 96)**2) != (gutter and visible):
                raise RuntimeError(f"Unexpected {color} marker coverage in {label}: {counts}")
            metrics.setdefault("marker_pixels", {})[label] = counts

        def record_block(label):
            scale = dpi / 96
            color = "#ffd5cc" if theme == "light" else "#45302b"
            pitch = 36 if typography else 21
            expected = [pitch, 7 * pitch, pitch]
            for _ in range(8):
                with Image.open(record(label)) as shot:
                    heights = []
                    for i in range(3):
                        area = shot.crop((rect.right * i // 3, round(113 * scale),
                                          rect.right * (i + 1) // 3, rect.bottom - round(100 * scale))).convert("RGB")
                        delta = ImageChops.difference(area, Image.new("RGB", area.size, color)).convert("L")
                        box = delta.point(lambda value: 255 if value == 0 else 0).getbbox()
                        heights.append((box[3] - box[1]) / scale if box else 0)
                if all(abs(a - b) <= 1 for a, b in zip(heights, expected)):
                    metrics.setdefault("pane_highlights", {})[label] = heights
                    return
                time.sleep(0.25)
            raise RuntimeError(f"{label} shows {heights} logical pixels instead of {expected}")

        def open_editor(label):
            scale = dpi / 96
            bounds = tuple(round(v * scale) for v in (45, height - 112, 200, height - 35))
            for _ in range(15):
                with Image.open(record("workspace")) as shot:
                    counts = shot.crop(bounds).convert("RGB").getcolors(1000000)
                    blue = sum(n for n, (r, g, b) in counts if b - r > 100 and b - g > 65)
                    if blue > 650 * scale**2:
                        click(hwnd, 110, height - 56)
                        record_block(label)
                        return
                time.sleep(0.4)
            raise RuntimeError("Resolve Conflicts button did not appear")

        def check_result_change(before, after):
            region = (rect.right // 3 + round(24 * dpi / 96), round(135 * dpi / 96),
                      rect.right * 2 // 3 - round(24 * dpi / 96), rect.bottom // 2)
            with Image.open(out / (before + ".png")) as first, Image.open(out / (after + ".png")) as second:
                delta = ImageChops.difference(first.crop(region), second.crop(region)).convert("L")
                if sum(delta.histogram()[20:]) < 250:
                    raise RuntimeError(f"Result editor did not change after {after}")

        def command(number, x, y):
            if keyboard:
                key(hwnd, 0x70 + number - 1)
            else:
                click(hwnd, x, y)

        def check_pane(label, expected):
            with Image.open(record(label)) as frame:
                band = frame.crop((0, round(106 * dpi / 96), rect.right, round(116 * dpi / 96))).convert("RGB")
            focused = []
            for index, pane in enumerate(("left", "result", "right")):
                x = round((index + 0.5) * band.width / 3)
                if any(b > r + 80 and b > g + 45 for r, g, b in (band.getpixel((x, y)) for y in range(band.height))):
                    focused.append(pane)
            if focused != [expected]:
                raise RuntimeError(f"Expected only {expected} to show focus, got {focused}")
            metrics.setdefault("pane_focus", []).append(expected)

        def check_prompt(label):
            if not has_discard_prompt(record(label), dpi / 96):
                raise RuntimeError(f"No Keep Editing button after {label}")
            if path.read_bytes() != original or git("ls-files", "-u") != stages:
                raise RuntimeError("The confirmation changed the worktree or index")
            metrics.setdefault("confirmations", []).append(label)

        def edit_menu(redo):
            click(hwnd, 59, 20)
            key(hwnd, 0x28)
            key(hwnd, 0x28)
            key(hwnd, 0x27)
            if redo:
                key(hwnd, 0x28)
            record("redo-menu" if redo else "undo-menu")
            key(hwnd, 0x0D)

        metrics = {}
        if keyboard:
            metrics["merge_gutter"] = gutter
            open_editor("clean")
            key(hwnd, 0x1B)
            if has_discard_prompt(record("clean-cancel"), dpi / 96):
                raise RuntimeError("Unchanged merge should close without confirmation")
        open_editor("conflict")
        if typography:
            pitches = measure_panes(out / "conflict.png", dpi)
            if any(abs(step - 36) > 1 for pane in pitches for step in pane):
                raise RuntimeError(f"Expected 36 logical pixels in all three panes, got {pitches}")
            metrics.update(editor_size=18, line_spacing=1.5, line_pitch=pitches)
        if multiple:
            command(7, width - 70, 66)
            record_block("second")
            check_result_change("conflict", "second")
            command(6, width - 137, 66)
            record_block("previous")
            check_result_change("second", "previous")
        command(8, 95, height - 58)
        if multiple:
            record_block("left")
        else:
            record("left")
        check_result_change("conflict", "left")
        if keyboard:
            edit_menu(False)
            record_block("undo")
            check_result_change("left", "undo")
            edit_menu(True)
            record_block("redo")
            check_result_change("undo", "redo")
            click(hwnd, 332, height - 58)
            check_prompt("restore")
            key(hwnd, 0x0D)  # Keep Editing is the default.
            record_block("kept")
            click(hwnd, 20, 112)  # Project tool window.
            check_prompt("navigate")
            key(hwnd, 0x1B)
            record_block("kept-after-switch")
        key(hwnd, 0x1B)
        check_prompt("discard")
        key(hwnd, 0x09)
        record("discard-focused")
        if keyboard:
            key(hwnd, 0x09)
            record("keep-focused")
            with Image.open(out / "discard-focused.png") as first, Image.open(out / "keep-focused.png") as second:
                box = (rect.right // 2 - 70, rect.bottom // 2, rect.right // 2 + 65, rect.bottom // 2 + 180)
                delta = ImageChops.difference(first.crop(box), second.crop(box)).convert("L")
                if sum(delta.histogram()[15:]) < 40:
                    raise RuntimeError("Tab did not move the focus indicator")
            key(hwnd, 0x09)
        key(hwnd, 0x0D)
        time.sleep(1)
        if has_discard_prompt(record("cancelled"), dpi / 96):
            raise RuntimeError("The merge prompt did not close")
        check_result_change("left", "cancelled")
        if path.read_bytes() != original or git("ls-files", "-u") != stages:
            raise RuntimeError("Cancel changed the file or index")
        open_editor("reopened")
        if keyboard:
            check_pane("focus-result", "result")
            for pane in ("right", "left"):
                key(hwnd, 0x7A)
                check_pane("focus-" + pane, pane)
                user.PostMessageW(hwnd, 0x102, ord("?"), 1)
            key(hwnd, 0x7A)
            check_pane("focus-back", "result")
            key(hwnd, 0x26)  # Up to the line before the first marker.
            key(hwnd, 0x23)  # End
            user.PostMessageW(hwnd, 0x102, ord("!"), 1)
            time.sleep(0.5)
            key(hwnd, 0x77)  # F8 must leave the line outside a conflict alone.
            record_block("manual")
            check_marks("reopened", False)
            check_marks("manual", True)
            user.PostMessageW(hwnd, 0x10, 0, 0)
            time.sleep(0.6)
            check_prompt("exit")
            key(hwnd, 0x1B)
            check_pane("kept-after-exit", "result")
            key(hwnd, 0x28)
        if multiple:
            command(7, width - 70, 66)
            command(8, 95, height - 58)
            record_block("second-left")
            if path.read_bytes() != original or git("ls-files", "-u") != stages:
                raise RuntimeError("A preview changed the file or index")
        command(9, 211, height - 58)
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
        if keyboard:
            expected = expected.replace(b"[layout]", b"[layout]!")
            metrics.update(keyboard=True, manual_edit_preserved=True, shortcuts=settings.splitlines()[2:])
        if multiple:
            expected = expected.replace(b"panel = editor", b"panel = dock")
            metrics.update(resolved_second_first=True, worktree_and_index_match_selection=True)
        else:
            metrics.update(worktree_and_index_match_topic=True)
        if git("ls-files", "-u") or git("show", ":settings.txt") != expected or path.read_bytes() != expected:
            raise RuntimeError("Resolution does not match the chosen sides in the work tree and index")
        if git("rev-parse", "HEAD") != head:
            raise RuntimeError("Applying a resolution created a commit")
        screenshots = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(out.glob("*.png"))}
        return dict(theme=theme, dpi=dpi, client=[rect.right, rect.bottom], head=head.decode().strip(),
                    git=git("--version").decode().strip(), binary=hashlib.sha256(exe.read_bytes()).hexdigest(),
                    original_sha256=hashlib.sha256(original).hexdigest(), result=expected.decode(),
                    cancel_preserved_stages=True, head_unchanged=True, screenshots=screenshots, **metrics)
    finally:
        failed = sys.exc_info()[0] is not None
        if hwnd and window_for(process.pid) == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait()
            if not failed:
                raise
        if process.returncode and not failed:
            raise RuntimeError(f"Client exited with {process.returncode}")


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    output = Path(sys.argv[2]).resolve()
    output.mkdir(parents=True, exist_ok=False)
    with TemporaryDirectory() as folder:
        report = exercise(Path(sys.argv[1]).resolve(), output, sys.argv[3], Path(folder),
                          "--typography" in sys.argv[4:], "--multiple" in sys.argv[4:], "--keyboard" in sys.argv[4:],
                          "--no-gutter" not in sys.argv[4:])
    (output / "manifest.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(report)
