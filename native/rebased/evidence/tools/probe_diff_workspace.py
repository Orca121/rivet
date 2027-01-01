"""Windows Diff fixture for worktree and commit viewer interactions."""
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

from probe_dock import capture, window_for
from probe_workspace import click, drag, key


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fixture(root, env, toolbar_tail=""):
    repo = root / "diff-sample"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env)

    git("init", "-q", "-b", "main")
    git("config", "core.autocrlf", "false")
    text = "[editor]\n" + "".join(f"column_{i:02d} = visible\n" for i in range(64)) + "[layout]\nmode = default\n"
    names = ("display.ini", "toolbar.ini")
    originals = {name: text + (toolbar_tail if name == "toolbar.ini" else "") for name in names}
    for name in names:
        (repo / name).write_bytes(originals[name].encode())
    git("add", "--", *names)
    git("commit", "-qm", "Initial settings")
    for name in names:
        updated = originals[name].replace("column_02 = visible", "column_02 = active")
        updated = updated.replace("column_24 = visible", "column_24 = off\nnotice = new")
        updated = updated.replace("mode = default", "mode = split")
        if name == "toolbar.ini":
            updated = updated.replace("column_02 = active", "column_02 = active " + "example " * 24)
        (repo / name).write_bytes(updated.encode())

    def state():
        return dict(git=git("--version").decode().strip(), head=git("rev-parse", "HEAD").decode().strip(),
                    files={name: sha(repo / name) for name in names},
                    index=hashlib.sha256(git("ls-files", "--stage")).hexdigest(),
                    diff=hashlib.sha256(git("diff", "--", *names)).hexdigest())

    return repo, state


def fit_client(hwnd, pid, width, height):
    """Size only the fixture window, accounting for the current non-client frame."""
    user = ctypes.windll.user32
    for _ in range(5):
        if window_for(pid, "Rivet") != hwnd:
            raise RuntimeError("Lost fixture window before resize")
        rect, outer = wintypes.RECT(), wintypes.RECT()
        dpi = user.GetDpiForWindow(hwnd)
        if not dpi or not user.GetClientRect(hwnd, ctypes.byref(rect)) or not user.GetWindowRect(hwnd, ctypes.byref(outer)):
            raise RuntimeError("Missing client size or DPI")
        dx = round(width * dpi / 96) - rect.right
        dy = round(height * dpi / 96) - rect.bottom
        print("client", rect.right * 96 / dpi, rect.bottom * 96 / dpi, dpi, flush=True)
        if dx == dy == 0:
            return rect, dpi
        if user.IsZoomed(hwnd):
            user.ShowWindow(hwnd, 9)
        elif not user.SetWindowPos(hwnd, 0, 0, 0, outer.right - outer.left + dx, outer.bottom - outer.top + dy, 0x14):
            raise RuntimeError("Could not resize the fixture window")
        time.sleep(0.7)
    raise RuntimeError(f"Expected a {width} by {height} logical viewport")


def run(exe, out, root, env, repo, theme, restart=False, exercise=None, bindings=()):
    user = ctypes.windll.user32
    config = root / "settings.txt"
    if not restart:
        config.write_text(
            f"theme={theme}\nenable_indexing=false\nlog_in_editor=true\n"
            "shortcut=diff.previous=F6\nshortcut=diff.settings=F5\n"
            "shortcut=diff.file.next=F8\nshortcut=diff.file.previous=F9\nshortcut=merge.focus=F11\n",
            encoding="utf-8",
        )
    if bindings:
        with config.open("a", encoding="utf-8") as keys:
            for action, key_name in bindings:
                keys.write(f"shortcut={action}={key_name}\n")
    env = dict(env, REBASED_CONFIG=str(config), REBASED_START="m0")
    trace = root / "trace.log"
    with trace.open("wb") as log:
        proc = subprocess.Popen([exe, repo], env=env, cwd=root, stderr=log, creationflags=subprocess.CREATE_NO_WINDOW)
    hwnd = None
    try:
        for _ in range(200):
            hwnd = window_for(proc.pid, "Rivet")
            rect = wintypes.RECT()
            if hwnd and user.GetClientRect(hwnd, ctypes.byref(rect)) and rect.right and rect.bottom:
                break
            hwnd = None
            if proc.poll() is not None:
                break
            time.sleep(0.1)
        if not hwnd:
            raise RuntimeError("Missing Rivet window")
        user.ShowWindow(hwnd, 3)
        time.sleep(1.9)
        rect, dpi = fit_client(hwnd, proc.pid, 1440, 852)

        def frame(path):
            for attempt in range(3):
                if proc.poll() is not None or window_for(proc.pid, "Rivet") != hwnd:
                    raise RuntimeError("Lost target")
                try:
                    capture(hwnd, path, proc.pid)
                    break
                except RuntimeError as error:
                    if str(error) != "Invalid capture" or attempt == 2:
                        raise
                except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
                    if attempt == 2:
                        raise
                time.sleep(0.45)

        def record(name):
            path = out / (name + ".png")
            frame(path)
            print(name, flush=True)
            return path

        def wheel(x=1100, y=350, horizontal=False, n=3):
            point = wintypes.POINT(round(x * dpi / 96),round(y * dpi / 96))
            user.PostMessageW(hwnd, 0x200, 0, point.x | (point.y << 16))
            if not user.ClientToScreen(hwnd, ctypes.byref(point)):
                raise RuntimeError("No test window origin")
            time.sleep(0.2)
            for _ in range(abs(n)):
                delta = (120 if horizontal else -120) * (1 if n > 0 else -1)
                user.PostMessageW(hwnd, 0x20E if horizontal else 0x20A, (delta & 0xffff) << 16, (point.x & 0xffff) | (point.y << 16))
                time.sleep(0.055)
            time.sleep(0.65)

        def option(y):
            click(hwnd, 1374, 104)
            click(hwnd, 1320, y)

        for code in (ord("1"), 0x24, 0x28, 0x0D):
            key(hwnd, code)
        deadline = time.monotonic() + 30
        while True:
            time.sleep(0.45)
            first = root / "first.png"
            frame(first)
            with Image.open(first) as im:
                scale = dpi / 96
                def painted(box):
                    crop = im.crop(tuple(round(v * scale) for v in box))
                    return crop.getcolors(16) is None
                if painted((1365, 97, 1384, 114)) and painted((425, 175, 588, 215)):
                    break
            if time.monotonic() > deadline:
                first.replace(out / ("restart-timeout.png" if restart else "startup-timeout.png"))
                raise RuntimeError("The Diff toolbar and source text did not appear")
        if exercise:
            checks = exercise(repo, env, hwnd, record, wheel, option)
            return dict(theme=theme, dpi=dpi, client=[rect.right, rect.bottom], checks=checks)
        if restart:
            record("restart")
            key(hwnd, 0x77)
            record("reopened")
            key(hwnd, 0x73)
            time.sleep(0.6)
            record("source")
            return {}
        record("split")
        key(hwnd, 0x7a)
        record("focus-left")
        key(hwnd, 0x7a)
        key(hwnd, 0x74)
        record("settings-key")
        key(hwnd, 0x1b)
        key(hwnd, 0x76)
        record("key-pop-next")
        key(hwnd, 0x75)
        record("key-pop-back")
        drag(hwnd, (409, 225), (409, 358))
        record("bar")

        key(hwnd, 0x76)
        record("next")
        key(hwnd, 0x75)
        record("previous")
        drag(hwnd, (903, 370), (773, 370))
        record("drag-left")
        drag(hwnd, (773, 370), (993, 370))
        record("drag-right")
        click(hwnd, 993, 370, twice=True)
        record("reset")
        click(hwnd, 1323, 104)
        record("unified")
        click(hwnd, 1275, 104)
        record("again")
        click(hwnd, 1374, 104)
        record("settings")
        key(hwnd, 0x1B)
        wheel()
        record("sync-scroll")
        option(151)
        record("menu-closed")
        wheel()
        record("loose")
        option(151)
        key(hwnd, 0x24)
        click(hwnd, 627, 104)
        record("fold")
        click(hwnd, 550, 325)
        record("unfold-one")
        click(hwnd, 627, 104)
        key(hwnd, 0x77)
        time.sleep(0.6)
        record("next-file")
        key(hwnd, 0x78)
        time.sleep(0.6)
        record("previous-file")
        click(hwnd, 595, 104)
        time.sleep(0.7)
        record("long")
        wheel(y=224, horizontal=True, n=5)
        record("horizontal")
        option(173)
        record("wrap")
        option(128)
        record("aligned")
        drag(hwnd, (903, 370), (1055, 370))
        record("wrapped-drag")
        option(195)
        record("numbers-off")
        option(218)
        record("spaces")
        option(195)
        click(hwnd, 560, 104)
        record("files")
        key(hwnd, 0x1B)
        click(hwnd, 445, 62)
        time.sleep(0.5)
        record("log")
        key(hwnd, ord("3"))
        time.sleep(0.8)
        record("commit")
        click(hwnd, 550, 104)
        record("history-files")
        drag(hwnd, (1055, 367), (765, 367))
        record("history-drag")
        click(hwnd, 1324, 103)
        record("history-unified")
        click(hwnd, 1277, 103)
        drag(hwnd, (765, 367), (1055, 367))
        record("history-restored")
        time.sleep(0.7)
        return dict(theme=theme, dpi=dpi, client=[rect.right, rect.bottom])
    finally:
        if hwnd and window_for(proc.pid, "Rivet") == hwnd:
            user.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            proc.wait(timeout=12)
        except subprocess.TimeoutExpired:
            proc.terminate()
            proc.wait()
            raise
        if proc.returncode:
            print(trace.read_text(errors="replace")[-1100:], flush=True)
            raise RuntimeError(f"Rivet exited with {proc.returncode}")


def verify(out, dpi, theme):
    scale = dpi / 96
    checks = {}

    def require(value, description):
        if not value:
            raise RuntimeError(description)

    def frame(name):
        with Image.open(out / f"{name}.png") as image:
            return image.convert("RGB")

    def box(*values):
        return tuple(round(v * scale) for v in values)

    def changed(before, after, region, threshold=26):
        a = frame(before).crop(box(*region))
        b = frame(after).crop(box(*region))
        delta = ImageChops.difference(a, b).convert("L")
        return sum(delta.histogram()[threshold:])

    def divider(name, x, visible=True):
        im = frame(name)
        hits = []
        for i in range(round((x - 3) * scale), round((x + 3) * scale)):
            def center(y):
                row = round(y * scale)
                left = im.getpixel((i - 6, row))
                right = im.getpixel((i + 6, row))
                return left == right and im.getpixel((i, row)) != left
            if all(center(y) for y in [126, 143, 162, 185, 258, 335, 551, 736]):
                hits.append(i)
        require(bool(hits) == visible, f"Unexpected divider in {name}, expected {x} with visibility {visible}")
        checks.setdefault("divider_x", {})[name] = round((sum(hits) / len(hits) + .5) / scale, 2) if hits else None

    for name, x in [("split", 903), ("drag-left", 773), ("drag-right", 993),
                    ("reset", 903), ("again", 903), ("wrapped-drag", 1055)]:
        divider(name, x)
    divider("unified", 903, False)
    for name, x in [("restart", 1055), ("reopened", 1055), ("commit", 1055),
                    ("history-drag", 765), ("history-restored", 1055)]:
        divider(name, x)
    divider("history-unified", 765, False)
    im = frame("split")
    for label, rect in [("left", (854, 298, 890, 411)), ("right", (920, 298, 973, 411))]:
        colors = im.crop(box(*rect)).convert("L").histogram()
        ink = sum(colors[58:]) if theme == "dark" else sum(colors[:215])
        checks.setdefault("first_paint_gutter_pixels", {})[label] = ink
        require(ink > 125, f"Missing line numbers on first paint in {label} gutter")

    left = (439, 206, 668, 575)
    right = (989, 206, 1224, 575)
    for before, after, lhs, rhs in [
            ("split", "key-pop-next", True, True),
            ("split", "key-pop-back", False, False),
            ("split", "bar", True, True),
            ("split", "next", True, True),
            ("next", "previous", True, True),
            ("split", "previous", False, False),
            ("again", "sync-scroll", True, True),
            ("sync-scroll", "loose", False, True),
            ("fold", "unfold-one", True, True),
            ("long", "horizontal", False, True),
            ("horizontal", "wrap", False, True),
            ("wrap", "aligned", True, False)]:
        pair = [changed(before, after, r) for r in (left, right)]
        checks.setdefault("changed_text_pixels", {})[f"{before}_{after}"] = pair
        require([p > 350 for p in pair] == [lhs, rhs], f"Unexpected scroll or reflow for {before} -> {after}, {pair}")

    def block_height(name, x):
        image = frame(name)
        column = round(x * scale)
        plain = image.getpixel((column, round(188 * scale)))
        start = round(224 * scale)
        end = next(y for y in range(start, round(534 * scale)) if image.getpixel((column, y)) == plain)
        return round((end - start) / scale + 11, 1)

    for name, x in [("long", 976), ("wrap", 976), ("aligned", 976), ("wrapped-drag", 1128)]:
        checks.setdefault("first_change_height", {})[name] = block_height(name, x)
    heights = checks["first_change_height"]
    require(heights["long"] < heights["wrap"] == heights["aligned"] < heights["wrapped-drag"],
            f"Wrapping did not follow the splitter {heights}")
    for before, after, region, different in [
            ("split", "focus-left", (520, 147, 788, 152), True),
            ("split", "settings-key", (1236, 132, 1363, 270), True),
            ("settings-key", "settings", (1236, 132, 1363, 270), False),
            ("split", "next-file", (412, 123, 685, 148), True),
            ("split", "previous-file", (412, 123, 685, 148), False),
            ("next-file", "long", (408, 122, 1140, 491), False),
            ("wrapped-drag", "numbers-off", (1083, 151, 1330, 360), True),
            ("numbers-off", "spaces", (420, 152, 677, 505), True),
            ("restart", "reopened", (412, 123, 695, 148), True),
            ("reopened", "source", (421, 93, 697, 345), True)]:
        count = changed(before, after, region)
        checks.setdefault("changed_ui_pixels", {})[f"{before}_{after}"] = count
        require((count > 150) == different, f"Unexpected UI delta {before} -> {after}, {count}")
    return checks


def saved_options(root):
    config = root / "settings.txt"
    values = dict(line.split("=", 1) for line in config.read_text(encoding="utf-8").splitlines()
                  if line.startswith(("change_diff_", "log_diff_", "align_changes=")))
    expected = {"change_diff_wrap": "true", "change_diff_whitespace": "true",
                "change_diff_sync": "true", "change_diff_numbers": "true",
                "log_diff_wrap": "false", "log_diff_whitespace": "false",
                "log_diff_unified": "false", "align_changes": "true"}
    if not expected.items() <= values.items():
        raise RuntimeError(f"Unexpected saved Diff settings {values}")
    layout = json.loads(config.with_suffix(".editor.dock.json").read_text(encoding="utf-8"))
    ratio = layout["pane_sizes"]["diff_split"]
    if not 0.64 < ratio < 0.66:
        raise RuntimeError(f"Wrong saved divider position {ratio}")
    return dict(values, diff_split=ratio)


def main(exercise=None, bindings=(), prepare=None, reopen=None, toolbar_tail=""):
    ctypes.windll.user32.SetProcessDPIAware()
    exe, out = (Path(p).resolve() for p in sys.argv[1:3])
    if not Path(os.environ.get("REBASED_FRAME", "")).is_file():
        raise RuntimeError("REBASED_FRAME must refer to the window capture helper")
    theme = sys.argv[3]
    if theme not in ("dark", "light"):
        raise ValueError("Specify dark or light")
    out.mkdir(parents=True, exist_ok=False)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "REBASED_", "__COMPAT_LAYER"))}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="NUL", GIT_OPTIONAL_LOCKS="0")
    for role in ("AUTHOR", "COMMITTER"):
        env[f"GIT_{role}_NAME"] = "Fixture"
        env[f"GIT_{role}_EMAIL"] = "test@example.invalid"
        env[f"GIT_{role}_DATE"] = "2023-11-15T12:00:00Z"
    with TemporaryDirectory(dir=out) as temp:
        root = Path(temp)
        env.update(TEMP=temp, TMP=temp)
        repo, state = fixture(root, env, toolbar_tail)
        if prepare:
            prepare(repo)
        before = state()
        report = run(exe, out, root, env, repo, theme, exercise=exercise, bindings=bindings)
        if exercise is None:
            report["options"] = saved_options(root)
            run(exe, out, root, env, repo, theme, restart=True)
            if report["options"] != saved_options(root):
                raise RuntimeError("Reload changed the Diff settings")
            report["checks"] = verify(out, report["dpi"], theme)
        if reopen:
            report["restart"] = run(exe, out, root, env, repo, theme, restart=True, exercise=reopen)["checks"]
        if before != state():
            raise RuntimeError("Viewer changed the worktree, index or HEAD")
        if exercise is None:
            report["git_unchanged"] = True
        report.update(binary=sha(exe), fixture=before, final_state_matches=True,
                      screenshots={p.name: sha(p) for p in sorted(out.glob("*.png"))})
        (out / "manifest.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
