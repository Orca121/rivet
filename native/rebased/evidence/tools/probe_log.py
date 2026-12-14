"""Exercise the native editor Log without interacting with any other process."""

import ctypes
import time
from ctypes import wintypes
from pathlib import Path

from PIL import Image, ImageChops

from probe_dock import capture, window_for
from probe_workspace import click, compare, key


def run_log(hwnd, pid, out, head):
    user = ctypes.windll.user32
    scale = user.GetDpiForWindow(hwnd) / 96
    rect = wintypes.RECT()
    user.GetClientRect(hwnd, ctypes.byref(rect))
    width, height = rect.right / scale, rect.bottom / scale
    y0, step = 134, 26
    selected = y0 + 4 * step
    out = Path(out)

    def record(name):
        if window_for(pid) != hwnd or user.IsHungAppWindow(hwnd):
            raise RuntimeError(f"Log stalled at {name}")
        path = out / f"{name}.png"
        capture(hwnd, path, pid)
        print(name, flush=True)

    def point(x, y):
        return round(x * scale) | (round(y * scale) << 16)

    def sample(name, x, y):
        with Image.open(out / f"{name}.png") as image:
            return image.getpixel((round(x * scale), round(y * scale)))[:3]

    def wait_selection(name, y):
        deadline = time.monotonic() + 10
        expected = sample("rail", 355, y0)
        while True:
            record(name)
            if sample(name, 355, y) == expected or time.monotonic() >= deadline:
                return
            time.sleep(0.3)

    if width < 1100 or height < 650:
        raise RuntimeError("Log workflow requires a desktop window")
    click(hwnd, 58, 101)
    record("tree")
    click(hwnd, 235, 101)
    record("rail")
    def wheel(ticks):
        pos = wintypes.POINT(round(270 * scale), round(268 * scale))
        if not user.ClientToScreen(hwnd, ctypes.byref(pos)):
            raise RuntimeError("Cannot position a wheel event")
        for _ in range(abs(ticks)):
            amount = 120 if ticks > 0 else -120
            user.PostMessageW(hwnd, 0x20A, (amount & 0xFFFF) << 16, (pos.x & 0xFFFF) | (pos.y << 16))
            time.sleep(0.025)
        time.sleep(0.55)

    wheel(-4)
    record("wheel-down")
    wheel(6)
    record("wheel-top")
    click(hwnd, 270, selected)
    wait_selection("selected", selected)
    for message, pressed in ((0x204, 2), (0x205, 0)):
        user.PostMessageW(hwnd, message, pressed, point(270, selected))
    time.sleep(0.5)
    record("context")
    key(hwnd, 0x1B)
    click(hwnd, 270, selected, twice=True)
    record("file-diff")
    click(hwnd, 240, 101)
    record("unified")
    click(hwnd, 151, 101)
    record("split")
    key(hwnd, 0x1B)
    wait_selection("back", selected)
    key(hwnd, 0x27)
    wait_selection("parent", selected + step)
    key(hwnd, 0x25)
    wait_selection("child", selected)
    click(hwnd, width - 461, 101)
    record("jump")
    for char in head[:8]:
        user.PostMessageW(hwnd, 0x102, ord(char), 1)
    time.sleep(0.5)
    record("typed")
    key(hwnd, 0x0D)
    wait_selection("tip", y0)
    click(hwnd, 144, 100)
    for char in head[:8]:
        user.PostMessageW(hwnd, 0x102, ord(char), 1)
    time.sleep(0.4)
    key(hwnd, 0x0D)
    time.sleep(1.2)
    record("hash")
    # Compare the popup interior with the same rows before the right click.
    # The dark surface and graph background have similar luminance.
    box = tuple(round(v * scale) for v in (276, selected + 5, 462, selected + 116))
    with Image.open(out / "context.png") as menu, Image.open(out / "selected.png") as rows:
        channels = ImageChops.difference(menu.crop(box).convert("RGB"), rows.crop(box).convert("RGB")).split()
        delta = ImageChops.lighter(ImageChops.lighter(channels[0], channels[1]), channels[2])
        changed = sum(delta.histogram()[6:]) / (delta.width * delta.height)
    tests = {
        "wheel_moves_rows": compare("rail", "wheel-down", out) > 4000 * scale,
        "wheel_returns_to_top": sample("rail", 355, y0) == sample("wheel-top", 355, y0)
        and sample("wheel-down", 355, y0) != sample("wheel-top", 355, y0),
        "branch_tree": compare("tree", "rail", out) > 10000 * scale,
        "context_menu": changed > 0.85,
        "diff_tab": compare("file-diff", "back", out) > 18000 * scale,
        "unified": compare("file-diff", "unified", out) > 18000 * scale,
        "split_again": compare("split", "unified", out) > 18000 * scale,
        "selected_before_diff": sample("selected", 355, selected),
        "selected_after_diff": sample("back", 355, selected),
        "parent_selected": sample("parent", 355, selected + step),
        "child_selected": sample("child", 355, selected),
        "jump_selected": sample("tip", 355, y0),
        "jump_kept_rows": sample("tip", 355, y0 + step) != sample("tip", 355, y0),
        "first_filtered": sample("hash", 355, y0),
        "second_filtered": sample("hash", 355, y0 + step),
    }
    with Image.open(out / "hash.png") as image:
        region = image.crop((round(85 * scale), round(150 * scale), round(390 * scale), round(420 * scale)))
        tests["hash_empty_below_tip"] = region.convert("RGB").getcolors(2) is not None
    with Image.open(out / "tip.png") as image:
        region = image.crop((round(85 * scale), round(150 * scale), round(390 * scale), round(420 * scale)))
        tests["jump_kept_rows"] &= region.convert("RGB").getcolors(2) is None
    print(tests, flush=True)
    removed = sample("file-diff", 450, 180)
    added = sample("file-diff", width - 340, 180)
    if (removed == added or sample("unified", width - 340, 180) != removed
            or sample("unified", 450, 205) != added or sample("split", width - 340, 180) != added):
        raise RuntimeError("The split and unified change bands disagree")
    for check in ("wheel_moves_rows", "wheel_returns_to_top", "branch_tree", "context_menu", "diff_tab", "unified", "split_again", "hash_empty_below_tip", "jump_kept_rows"):
        if not tests[check]:
            raise RuntimeError(f"Log workflow failed at {check}")
    for field in ("parent_selected", "child_selected", "jump_selected"):
        if tests[field] != tests["selected_after_diff"]:
            raise RuntimeError(f"Log navigation failed at {field}")
    if tests["selected_before_diff"] != tests["selected_after_diff"] or tests["first_filtered"] == tests["second_filtered"]:
        raise RuntimeError("Selection changed or the hash did not select one row")
    return tests
