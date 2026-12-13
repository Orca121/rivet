"""Exercise the native editor Log without interacting with any other process."""

import ctypes
import time
from ctypes import wintypes
from pathlib import Path

from PIL import Image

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

    if width < 1100 or height < 650:
        raise RuntimeError("Log workflow requires a desktop window")
    click(hwnd, 58, 101)
    record("tree")
    click(hwnd, 235, 101)
    record("rail")
    click(hwnd, 270, selected)
    time.sleep(1.1)
    record("selected")
    for message, pressed in ((0x204, 2), (0x205, 0)):
        user.PostMessageW(hwnd, message, pressed, point(270, selected))
    time.sleep(0.5)
    record("context")
    key(hwnd, 0x1B)
    click(hwnd, 270, selected, twice=True)
    record("file-diff")
    key(hwnd, 0x1B)
    record("back")
    click(hwnd, 144, 100)
    for char in head[:8]:
        user.PostMessageW(hwnd, 0x102, ord(char), 1)
    time.sleep(0.4)
    key(hwnd, 0x0D)
    time.sleep(1.2)
    record("hash")
    tests = {
        "branch_tree": compare("tree", "rail", out) > 10000 * scale,
        "context_menu": compare("context", "selected", out) > 9000 * scale,
        "diff_tab": compare("file-diff", "back", out) > 18000 * scale,
        "selected_before_diff": sample("selected", 355, selected),
        "selected_after_diff": sample("back", 355, selected),
        "first_filtered": sample("hash", 355, y0),
        "second_filtered": sample("hash", 355, y0 + step),
    }
    with Image.open(out / "hash.png") as image:
        region = image.crop((round(85 * scale), round(150 * scale), round(390 * scale), round(420 * scale)))
        tests["hash_empty_below_tip"] = region.convert("RGB").getcolors(2) is not None
    print(tests, flush=True)
    for check in ("branch_tree", "context_menu", "diff_tab", "hash_empty_below_tip"):
        if not tests[check]:
            raise RuntimeError(f"Log workflow failed at {check}")
    if tests["selected_before_diff"] != tests["selected_after_diff"] or tests["first_filtered"] == tests["second_filtered"]:
        raise RuntimeError("Selection changed or the hash did not select one row")
    return tests
