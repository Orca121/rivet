"""Check Diff comparison policies, navigation and staging on a disposable Windows fixture."""
import hashlib
from pathlib import Path
import subprocess
import time

from PIL import Image, ImageChops

from probe_diff_workspace import main
from probe_workspace import click, key


def prepare(repo):
    path = repo / "display.ini"
    original = path.read_bytes()
    changed = original.replace(b"column_02 = active", b"column_02 = visibly")
    changed = changed.replace(b"column_05 = visible", b"  column_05 = visible ")
    changed = changed.replace(b"column_09 = visible", b"column_09=visible")
    changed = changed.replace(b"column_13 = visible", b"\t\ncolumn_13 = visible")
    changed = changed.replace(b"column_16 = visible", b"column_16 = visible ")
    changed = changed.replace(b"column_17 = visible", b"column_17 = active")
    changed = changed.replace(b"column_18 = visible", b"column_18 = hidden")
    path.write_bytes(changed)


def settings(env):
    config = Path(env["REBASED_CONFIG"])
    return dict(line.split("=", 1) for line in config.read_text(encoding="utf-8").splitlines()
                if line.startswith(("change_diff_ignore=", "change_diff_highlight=", "log_diff_ignore=", "log_diff_highlight=")))


def choose(hwnd, env, capture, policy, value, name, place="change", popup=None):
    kinds = {
        "ignore": (299, ["none", "trim", "whitespaces", "empty_lines"]),
        "highlight": (323, ["lines", "words", "split", "characters", "off"]),
    }
    y, options = kinds[policy]
    field = f"{place}_diff_{policy}"
    expected = settings(env).get(field) if value == "off" else value
    click(hwnd, 1374, 104)
    click(hwnd, 1320, y)
    if popup:
        capture(popup)
    click(hwnd, 1150, y + 3 + 24 * options.index(value))
    deadline = time.monotonic() + 8
    while settings(env).get(field) != expected:
        if time.monotonic() > deadline:
            capture(name + "-failure")
            raise RuntimeError(f"Expected {field}={expected}, got {settings(env)}")
        time.sleep(0.16)
    return capture(name)


def compare(repo, env, hwnd, capture, wheel, option):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env)

    original = git("show", "HEAD:display.ini")
    changed = (repo / "display.ini").read_bytes()
    other = git("show", ":toolbar.ini")
    index = {}

    def stage(x, y, name, expected):
        click(hwnd, x, y)
        deadline = time.monotonic() + 10
        while git("show", ":display.ini") != expected:
            if time.monotonic() > deadline:
                capture(name + "-failure")
                raise RuntimeError(f"Wrong index after {name}")
            time.sleep(0.15)
        if git("show", ":toolbar.ini") != other or (repo / "display.ini").read_bytes() != changed:
            raise RuntimeError(f"Unexpected edit after {name}")
        index[name] = hashlib.sha256(expected).hexdigest()
        time.sleep(0.45)
        capture(name)

    paths = {"default": capture("default")}

    def pick(policy, value, popup=None):
        paths[value] = choose(hwnd, env, capture, policy, value, value, popup=popup)

    pick("ignore", "trim", "ignore-menu")
    pick("ignore", "whitespaces")
    pick("ignore", "empty_lines")
    pick("highlight", "lines", "highlight-menu")
    pick("highlight", "words")
    pick("highlight", "characters")
    pick("highlight", "split")
    key(hwnd, 0x76)
    paths["first"] = capture("first")
    key(hwnd, 0x76)
    paths["second"] = capture("second")
    key(hwnd, 0x75)
    paths["back"] = capture("back")
    key(hwnd, 0x24)
    time.sleep(0.3)
    hidden = original.replace(b"column_05 = visible", b"  column_05 = visible ")
    stage(962, 286, "hidden-included", hidden)
    stage(962, 286, "hidden-cleared", original)
    mixed = original.replace(b"column_16 = visible", b"column_16 = visible ")
    mixed = mixed.replace(b"column_17 = visible", b"column_17 = active")
    mixed = mixed.replace(b"column_18 = visible", b"column_18 = hidden")
    stage(962, 538, "mixed-included", mixed)
    stage(962, 538, "mixed-cleared", original)
    pick("highlight", "off")
    key(hwnd, 0x76)
    paths["off-next"] = capture("off-next")
    click(hwnd, 1323, 104)
    paths["unified-off"] = capture("unified-off")
    click(hwnd, 1275, 104)
    choose(hwnd, env, capture, "highlight", "characters", "restored")
    click(hwnd, 1323, 104)
    paths["unified"] = capture("unified")
    click(hwnd, 1275, 104)
    choose(hwnd, env, capture, "highlight", "off", "off-before-restart")
    click(hwnd, 445, 62)
    time.sleep(0.55)
    key(hwnd, ord("3"))
    time.sleep(1.2)
    capture("history")
    choose(hwnd, env, capture, "ignore", "trim", "history-trim", place="log")
    choose(hwnd, env, capture, "highlight", "lines", "history-lines", place="log")
    return dict(prefs=settings(env), index_sha256=index, checks=verify(paths))


def reopen(repo, env, hwnd, capture, wheel, option):
    restarted = capture("restart")
    region = (1962, 315, 2560, 1400)
    if differs(restarted, restarted.with_name("characters.png"), region):
        raise RuntimeError("Closing with highlighting disabled changed the saved comparison")
    expected = {"change_diff_ignore": "empty_lines", "change_diff_highlight": "characters",
                "log_diff_ignore": "trim", "log_diff_highlight": "lines"}
    if settings(env) != expected:
        raise RuntimeError(f"Wrong preferences {settings(env)}")
    return settings(env)


def crop(path, box):
    with Image.open(path) as im:
        return im.crop(box).convert("RGB")


def differs(before, after, box):
    return ImageChops.difference(crop(before, box), crop(after, box)).getbbox() is not None


def verify(paths):
    expected = {
        "default": "111111111", "trim": "101101111",
        "whitespaces": "100101111", "empty_lines": "100001111",
    }
    checked = {}
    for name, required in expected.items():
        with Image.open(paths[name]) as im:
            plain = im.getpixel((2410, 320))
            items = [2, 5, 9, 13, 17, 18, 19, 25, 26]
            painted = "".join(str(int(im.getpixel((2410, 362 + 42 * i)) != plain)) for i in items)
        if painted != required:
            raise RuntimeError(f"Wrong edited rows in {name}: {painted}")
        checked[name] = painted

    widths = {}
    for name in ("lines", "words", "characters"):
        with Image.open(paths[name]) as im:
            base = im.getpixel((2320, 429))
            widths[name] = sum(im.getpixel((x, 429)) != base for x in range(2140, 2260))
    if not (widths["lines"] == 0 and 10 <= widths["characters"] <= 20 and widths["words"] > 90):
        raise RuntimeError(f"Unexpected inline widths {widths}")

    rows = {}
    for step, y in [("first", 1098), ("second", 1140), ("back", 1098)]:
        before = crop(paths["split"], (1962, y, 2320, y + 42))
        selected = crop(paths[step], (1962, 951, 2320, 993))
        if ImageChops.difference(before, selected).getbbox():
            raise RuntimeError(f"Navigation went to the wrong row at {step}")
        rows[step] = "column_17" if y == 1098 else "column_18"
    if not differs(paths["first"], paths["second"], (1962, 951, 2320, 993)):
        raise RuntimeError("The adjacent changes must be distinct")
    if differs(paths["off"], paths["off-next"], (1820, 305, 2580, 1620)):
        raise RuntimeError("F7 moved while highlighting was disabled")
    if not differs(paths["unified-off"], paths["unified"], (2000, 305, 2580, 1620)):
        raise RuntimeError("Unified did not restore the edited row colors")
    return dict(highlighted_rows=checked, inline_pixels=widths, navigation=rows)


if __name__ == "__main__":
    main(compare, prepare=prepare, reopen=reopen)
