"""Check cross-file Diff navigation, Settings and restart in a disposable workspace."""
from pathlib import Path
import time

from PIL import Image, ImageChops

from probe_diff_workspace import main
from probe_workspace import click, drag, key


def differences(frames, pairs):
    with Image.open(next(iter(frames.values()))) as image:
        scale = image.width / 1440

    def block(name, bounds):
        with Image.open(frames[name]) as img:
            return img.crop(tuple(round(v * scale) for v in bounds)).convert("RGB")

    changes = {}
    for before, after, bounds, expected in pairs:
        delta = ImageChops.difference(block(before, bounds), block(after, bounds)).convert("L")
        count = sum(delta.histogram()[26:])
        changes[f"{before}-{after}-{bounds[0]}"] = count
        if (count > 65 * scale * scale) != expected:
            raise RuntimeError(f"Unexpected change in {before} -> {after} at {bounds}, {count} pixels")
    return changes


def saved(repo):
    path = repo.parent / "settings.txt"
    options = dict(line.split("=", 1) for line in path.read_text(encoding="utf-8").splitlines() if "=" in line)
    return {key: options.get(key) for key in ("change_diff_context", "log_diff_context", "diff_next_file")}


def exercise(repo, env, hwnd, capture, wheel, option):
    frames = {}

    def snap(name):
        frames[name] = capture(name)

    def press(code, name):
        key(hwnd, code)
        snap(name)

    snap("start")
    press(0x76, "middle")
    press(0x76, "last")
    press(0x76, "hint")
    press(0x1b, "esc")
    press(0x76, "retry")
    press(0x76, "forward")
    press(0x75, "back-hint")
    press(0x75, "back")
    for x, name in ((455, "click-hint"), (455, "click-next"), (430, "click-back-hint"), (430, "click-back")):
        click(hwnd, x, 103)
        snap(name)
    click(hwnd, 446, 62)
    time.sleep(0.4)
    key(hwnd, ord("3"))
    time.sleep(0.6)
    snap("log-start")
    press(0x76, "log-aggregate")
    press(0x76, "log-no-loop")
    press(0x77, "log")
    press(0x76, "log-hint")
    press(0x76, "log-next")
    press(0x75, "log-back-hint")
    press(0x75, "log-back")
    click(hwnd, 1374, 104)
    snap("gear")
    click(hwnd, 1305, 378)
    snap("settings")
    original = saved(repo)
    click(hwnd, 540, 254)
    drag(hwnd, (716, 203), (636, 203))
    snap("drag-one")
    press(0x27, "step-two")
    press(0x23, "disable")
    press(0x24, "home")
    click(hwnd, 756, 226)
    snap("tick-eight")
    click(hwnd, 1026, 746)
    snap("cancel")
    if saved(repo) != original:
        raise RuntimeError("Cancel wrote the draft")
    press(0x76, "after-cancel")
    press(0x1b, "dismiss")
    option(378)
    snap("reopen")
    click(hwnd, 540, 254)
    drag(hwnd, (716, 203), (796, 203))
    snap("disabled")
    click(hwnd, 953, 746)
    time.sleep(0.3)
    snap("saved")
    result = saved(repo)
    if result != {"change_diff_context": "-1", "log_diff_context": "-1", "diff_next_file": "false"}:
        raise RuntimeError(f"Wrong values after saving {result}")
    press(0x76, "off-hint")
    press(0x76, "off-next")
    press(0x77, "manual")
    press(0x75, "off-hint-back")
    press(0x75, "off-back")

    title = (412, 123, 660, 148)
    body = (480, 162, 690, 619)
    previous = (750, 153, 1050, 205)
    following = (750, 732, 1050, 793)
    field = (520, 225, 819, 269)
    slider = (619, 191, 814, 218)
    return {"options": result, "changed_pixels": differences(frames, [
        ("start", "middle", body, True), ("middle", "last", body, True),
        ("last", "hint", following, True), ("last", "hint", title, False),
        ("last", "esc", following, False), ("hint", "retry", following, False),
        ("start", "forward", title, True), ("forward", "back-hint", previous, True),
        ("forward", "back-hint", title, False), ("start", "back", title, False),
        ("last", "back", body, False), ("back", "click-hint", following, True),
        ("forward", "click-next", title, False), ("click-next", "click-back-hint", previous, True),
        ("last", "click-back", title, False), ("last", "click-back", body, False),
        ("log-start", "log-aggregate", (997, 157, 1364, 574), True),
        ("log-aggregate", "log-no-loop", (892, 136, 1340, 803), False),
        ("log-start", "log", title, True),
        ("log", "log-hint", following, True), ("log", "log-hint", title, False),
        ("log", "log-next", title, True), ("log-next", "log-back-hint", previous, True),
        ("log", "log-back", title, False),
        ("settings", "drag-one", field, True), ("settings", "drag-one", slider, True),
        ("drag-one", "step-two", slider, True), ("step-two", "disable", slider, True),
        ("drag-one", "home", slider, False), ("home", "tick-eight", slider, True),
        ("log-hint", "after-cancel", following, False),
        ("settings", "reopen", (520, 114, 1050, 310), False),
        ("saved", "off-hint", following, False), ("saved", "off-next", title, False),
        ("off-next", "manual", title, True), ("manual", "off-hint-back", previous, False),
        ("manual", "off-back", title, False),
    ])}


def restart(repo, env, hwnd, capture, wheel, option):
    frames = {"restored": capture("restored")}
    original = saved(repo)
    key(hwnd, 0x76)
    key(hwnd, 0x76)
    frames["restored-last"] = capture("restored-last")
    key(hwnd, 0x76)
    frames["restored-once"] = capture("restored-once")
    key(hwnd, 0x76)
    frames["restored-twice"] = capture("restored-twice")
    click(hwnd, 627, 104)
    frames["no-fold"] = capture("no-fold")
    option(378)
    frames["restored-page"] = capture("restored-page")
    click(hwnd, 636, 226)
    key(hwnd, 0x0d)
    time.sleep(0.4)
    click(hwnd, 627, 104)
    frames["fold-one"] = capture("fold-one")
    updated = saved(repo)
    if original != {"change_diff_context": "-1", "log_diff_context": "-1", "diff_next_file": "false"}:
        raise RuntimeError(f"Restart lost preferences {original}")
    if updated != {"change_diff_context": "1", "log_diff_context": "1", "diff_next_file": "false"}:
        raise RuntimeError(f"Wrong values after enabling folding {updated}")
    return {"options": updated, "changed_pixels": differences(frames, [
        ("restored", "restored-last", (490, 157, 720, 617), True),
        ("restored-last", "restored-once", (750, 732, 1050, 793), False),
        ("restored-last", "restored-twice", (412, 123, 660, 148), False),
        ("restored-last", "no-fold", (490, 157, 720, 617), False),
        ("no-fold", "fold-one", (490, 157, 720, 617), True),
    ])}


if __name__ == "__main__":
    main(exercise, reopen=restart)
