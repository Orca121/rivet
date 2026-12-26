"""Mouse and keyboard workflow for the Rebased editor dock on Windows."""

import ctypes
import json
import time
from ctypes import wintypes

from PIL import Image, ImageChops

from probe_dock import capture, window_for


def click(hwnd, x, y, twice=False):
    user = ctypes.windll.user32
    scale = user.GetDpiForWindow(hwnd) / 96
    point = round(x * scale) | (round(y * scale) << 16)
    user.PostMessageW(hwnd, 0x200, 0, point)
    time.sleep(0.1)
    for _ in range(2 if twice else 1):
        user.PostMessageW(hwnd, 0x201, 1, point)
        user.PostMessageW(hwnd, 0x202, 0, point)
        time.sleep(0.08)
    time.sleep(0.55)


def key(hwnd, code):
    user = ctypes.windll.user32
    user.PostMessageW(hwnd, 0x100, code, 1)
    user.PostMessageW(hwnd, 0x101, code, 0xC0000001)
    time.sleep(0.5)



def drag(hwnd, start, end):
    user = ctypes.windll.user32
    scale = user.GetDpiForWindow(hwnd) / 96

    def send(message, pressed, step):
        x, y = (round((a + (b - a) * step / 12) * scale) for a, b in zip(start, end))
        user.PostMessageW(hwnd, message, pressed, x | (y << 16))
        time.sleep(0.045)

    send(0x200, 0, 0)
    send(0x201, 1, 0)
    for delta in range(1, 13):
        send(0x200, 1, delta)
    send(0x202, 0, 12)
    time.sleep(0.65)


def pane_steps(hwnd, pid, out):
    """Check independent dividers at 1440 by 852 logical pixels."""
    scale = ctypes.windll.user32.GetDpiForWindow(hwnd) / 96
    results = []

    def check(name, horizontal, vertical=()):
        path = out / (name + ".png")
        capture(hwnd, path, pid)
        with Image.open(path) as image:
            if image.size != (1440 * scale, 852 * scale):
                raise RuntimeError("Expected a maximized 1440 by 852 client")
            for x, y in horizontal + list(vertical):
                axis = (x, y) in vertical
                def pixel(i, offset):
                    a, b = (offset, i) if axis else (i, offset)
                    return image.getpixel((round((x+a)*scale), round((y+b)*scale)))
                if not any(all(pixel(i, j) != pixel(i, j - 4) and pixel(i, j) != pixel(i, j + 4)
                               for i in range(-60, 61, 10)) for j in range(-2, 3)):
                    raise RuntimeError(f"{name} missing divider at {x}, {y}")
        results.append(name)

    drag(hwnd, (1002, 275), (944, 275))
    check("detail-wide", [(1150, 599)], [(944, 275)])
    drag(hwnd, (1150, 599), (1150, 535))
    check("summary-tall", [(1150, 535)], [(944, 275)])
    drag(hwnd, (1150, 535), (1150, 599))
    check("summary-back", [(1150, 599)], [(944, 275)])
    click(hwnd, 20, 62)
    check("draft-start", [(204, 526)])
    drag(hwnd, (204, 526), (204, 470))
    check("draft-tall", [(204, 470)])
    drag(hwnd, (204, 470), (204, 526))
    check("draft-back", [(204, 526)])
    return results


def restore_panes(hwnd, frame, out, config, report, placement, restart):
    scale = ctypes.windll.user32.GetDpiForWindow(hwnd) / 96
    tool = placement == "tool"
    layout = config.with_suffix(".tool.dock.json" if tool else ".editor.dock.json")

    def measure(name, handles):
        frame(name)
        positions = {}
        with Image.open(out / (name + ".png")) as shot:
            image = shot.convert("RGB")
            if placement == "right":
                y = round(250 * scale)
                width = sum(image.getpixel((x, y)) == (29, 35, 54)
                            for x in range(round(410 * scale), round(1100 * scale))) / scale
                report.setdefault("log_width", {})[name] = width
                if width < 210:
                    raise RuntimeError(f"Side panels squeezed the Log to {width} pixels in {name}")
            for key, vertical, anchor, center, shift in handles:
                def line(i):
                    return all(image.getpixel((i, round(k * scale)) if vertical else (round(k * scale), i))
                               == (38, 40, 44) for k in range(anchor - 30, anchor + 31, 5))

                candidates = [i / scale for i in range(round((center - 16) * scale), round((center + 16) * scale))
                              if line(i)]
                if not candidates:
                    raise RuntimeError(f"Missing {key} near {center} in {name}")
                positions[key] = min(candidates, key=lambda x: abs(x - center))
        return positions

    if tool:
        handles = [("message", False, 203, 526, 36)]
    elif placement == "right":
        handles = [("preview_width", True, 280, 976, 60)]
    else:
        handles = [("message", False, 203, 526, -56), ("branches", True, 240, 622, 28),
                   ("details", True, 240, 1113, -54), ("summary", False, 1210, 355, -28),
                   ("preview_height", False, 880, 577, 40)]

    if restart:
        previous = report[placement]
        targets = [(k, v, a, previous["after"][k], d) for k, v, a, _, d in handles]
        observed = measure(placement + "-restart", targets)
        if any(abs(previous["after"][k] - value) > 1 for k, value in observed.items()):
            raise RuntimeError(f"Divider moved on restart in {placement}: {observed}")
        previous["restart"] = observed
        return

    start = measure(placement + "-start", handles)
    for key, vertical, anchor, _, delta in handles:
        pos = start[key]
        if vertical:
            drag(hwnd, (pos, anchor), (pos + delta, anchor))
        else:
            drag(hwnd, (anchor, pos), (anchor, pos + delta))
    moved = [(k, v, a, start[k] + d + (40 if k == "summary" else 0), d) for k, v, a, _, d in handles]
    after = measure(placement + "-moved", moved)
    if any(abs(after[k] - expected) > 2 for k, _, _, expected, _ in moved):
        raise RuntimeError(f"Unexpected drag result in {placement}: {after}")
    sizes = json.loads(layout.read_bytes())["pane_sizes"]
    report[placement] = dict(before=start, after=after, sizes=sizes)


def compare(before, after, out):
    with Image.open(out / (before + ".png")) as first, Image.open(out / (after + ".png")) as second:
        delta = ImageChops.difference(first, second).convert("L")
        changed = sum(delta.histogram()[12:])
    return changed


def dock_steps(hwnd, pid, out, config):
    user = ctypes.windll.user32
    scale = user.GetDpiForWindow(hwnd) / 96
    rect = wintypes.RECT()
    user.GetClientRect(hwnd, ctypes.byref(rect))
    height = round(rect.bottom / scale)
    layout = config.with_suffix(".editor.dock.json")
    events = {}

    def record(label):
        if window_for(pid) != hwnd or user.IsHungAppWindow(hwnd):
            raise RuntimeError("The test window stopped responding")
        path = out / (label + ".png")
        capture(hwnd, path, pid)
        if layout.exists():
            events[label] = json.loads(layout.read_bytes())
        print(label, events.get(label, {}).get("left_dock", {}).get("size"), flush=True)

    click(hwnd, 20, 62)
    record("commit-open")
    left = events.get("commit-open", {}).get("left_dock", {})
    x = round(40 + left.get("size", 365) - 2)
    drag(hwnd, (x, 245), (x + 64, 245))
    record("commit-resize")
    click(hwnd, 75, 63, twice=True)
    record("commit-zoom")
    click(hwnd, 75, 63, twice=True)
    record("commit-restore")
    click(hwnd, 20, 62)
    record("commit-hide")
    click(hwnd, 20, height - 50)
    record("git-open")
    click(hwnd, 20, height - 50)
    record("git-hide")
    key(hwnd, 0x33)
    record("diff")
    key(hwnd, 0x1B)
    record("return")
    for name, x in (("menu", 58), ("project-menu", 136), ("branches", 315)):
        click(hwnd, x, 21)
        record(name)
        key(hwnd, 0x1B)
        record("close-" + name)
    pairs = [("commit-open", "commit-resize"), ("commit-resize", "commit-zoom"),
             ("commit-zoom", "commit-restore"), ("commit-hide", "git-open"), ("diff", "return")]
    pairs.extend((label, "close-" + label) for label in ("menu", "project-menu", "branches"))
    deltas = {f"{a} -> {b}": compare(a, b, out) for a, b in pairs}
    report = {"client_scale": scale, "layouts": events, "changed_pixels": deltas}
    (out / "events.json").write_bytes((json.dumps(report, indent=2) + "\n").encode())
    failures = []
    if not events.get("commit-open", {}).get("left_dock", {}).get("open"):
        failures.append("Commit did not open")
    width = events.get("commit-resize", {}).get("left_dock", {}).get("size", 0)
    if width < left.get("size", 365) + 30:
        failures.append("Commit did not resize")
    if events.get("commit-hide", {}).get("left_dock", {}).get("open", True):
        failures.append("Commit did not close")
    if not events.get("git-open", {}).get("bottom_dock", {}).get("open"):
        failures.append("Git did not open")
    if events.get("git-hide", {}).get("bottom_dock", {}).get("open", True):
        failures.append("Git did not close")
    for name, pixels in deltas.items():
        if pixels < 5000 * scale:
            failures.append(f"Missing visual change for {name}")
    print(deltas)
    if failures:
        raise RuntimeError(" / ".join(failures))
    return deltas
