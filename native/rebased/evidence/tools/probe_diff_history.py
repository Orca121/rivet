"""Verify Windows editor history across files, commit revisions and Settings."""
import ctypes
import time

from probe_diff_crossing import differences
from probe_diff_workspace import main
from probe_workspace import click, key

BACK, FORWARD, EDIT, NEXT_FILE, CLOSE = 0x70, 0x7b, 0x73, 0x77, 0x79


def saved(repo):
    options = (repo.parent / "settings.txt").read_text(encoding="utf-8").splitlines()
    return next((value.split("=", 1)[1] for value in options if value.startswith("diff_history=")), "only_if_open")


def side_button(hwnd, forward):
    button = 2 if forward else 1
    for message in (0x20b, 0x20c):
        if not ctypes.windll.user32.PostMessageW(hwnd, message, button << 16, 400 | (420 << 16)):
            raise RuntimeError("Cannot send a navigation button to the test window")
    time.sleep(0.4)


def exercise(repo, env, hwnd, capture, wheel, option):
    frames = {}

    def snap(name):
        frames[name] = capture(name)

    def press(code, name):
        key(hwnd, code)
        snap(name)

    def preference(y, name, cancel=False):
        option(378)
        if name == "always":
            snap("settings")
            side_button(hwnd, False)
            snap("modal")
        click(hwnd, 855, 291)
        snap("choice-" + name)
        click(hwnd, 804, y)
        snap("draft-" + name)
        click(hwnd, 1026 if cancel else 953, 746)
        time.sleep(0.4)
        snap(name)
        return saved(repo)

    snap("start")
    press(0x76, "middle")
    press(0x7a, "left")
    press(EDIT, "source")
    press(BACK, "back")
    press(FORWARD, "forward")
    side_button(hwnd, False)
    snap("mouse-back")
    side_button(hwnd, True)
    snap("mouse-forward")
    press(BACK, "back-again")
    press(NEXT_FILE, "next")
    press(CLOSE, "close")
    press(BACK, "previous")
    press(FORWARD, "again")
    click(hwnd, 446, 62)
    time.sleep(0.4)
    press(ord("3"), "log")
    press(NEXT_FILE, "log-a")
    press(NEXT_FILE, "log-b")
    press(BACK, "log-back")
    press(FORWARD, "log-forward")
    modes = [saved(repo)]
    modes.append(preference(318, "always"))
    press(CLOSE, "close-log")
    press(BACK, "reopen-log")
    press(BACK, "previous-log")
    press(FORWARD, "forward-log")
    modes.append(preference(365, "cancel", True))
    modes.append(preference(365, "never"))
    press(BACK, "skip")
    press(FORWARD, "no-forward")
    press(ord("3"), "new-log")
    press(NEXT_FILE, "new-file")
    press(EDIT, "new-source")
    press(BACK, "skip-new")
    press(FORWARD, "source-only")
    click(hwnd, 59, 21)
    snap("menu")
    for _ in range(4):
        key(hwnd, 0x28)
    snap("choose-nav")
    press(0x0d, "navigate")
    press(0x0d, "menu-back")
    press(FORWARD, "menu-forward")
    if modes != ["only_if_open", "always", "always", "never"]:
        raise RuntimeError(f"Unexpected navigation policies {modes}")
    body = (413, 151, 1367, 749)
    source = (420, 112, 740, 359)
    source_position = (1315, 821, 1364, 851)
    title = (410, 82, 739, 150)
    search = (457, 89, 583, 112)
    choice = (540, 266, 938, 299)
    checks = differences(frames, [
        ("start", "middle", body, True), ("left", "source", source, True),
        ("source", "forward", source, False), ("source", "forward", source_position, False),
        ("source", "mouse-forward", source, False), ("source", "mouse-forward", source_position, False),
        ("left", "next", title, True), ("next", "close", title, True),
        ("source", "close", source, False), ("source", "again", source, False),
        ("log", "log-a", title, True), ("log-a", "log-b", title, True),
        ("log-a", "log-back", title, False), ("log-b", "log-forward", title, False),
        ("settings", "modal", (511, 156, 990, 330), False),
        ("modal", "draft-always", choice, True), ("draft-always", "draft-cancel", choice, True),
        ("log-b", "close-log", title, True), ("log-b", "reopen-log", title, False),
        ("log-a", "previous-log", title, False), ("log-b", "forward-log", title, False),
        ("log-b", "cancel", title, False), ("log-b", "never", title, False),
        ("close-log", "skip", search, False), ("skip", "no-forward", title, False),
        ("new-file", "new-source", source, True), ("skip", "skip-new", search, False),
        ("new-source", "source-only", source, False), ("skip-new", "source-only", title, True),
        ("choose-nav", "navigate", (45, 40, 254, 134), True), ("skip", "menu-back", search, False),
        ("source-only", "menu-forward", source, False)
    ])
    for name in ("back", "mouse-back", "back-again", "previous"):
        delta = differences(frames, [("left", name, body, False)])
        if any(delta.values()):
            raise RuntimeError(f"Diff viewport moved on return to {name}")
        checks.update(delta)
    return dict(modes=modes, changed_pixels=checks)


def restart(repo, env, hwnd, capture, wheel, option):
    frames = {"restart": capture("restart")}
    key(hwnd, NEXT_FILE)
    frames["after-restart"] = capture("after-restart")
    key(hwnd, BACK)
    frames["back-restart"] = capture("back-restart")
    key(hwnd, FORWARD)
    frames["forward-restart"] = capture("forward-restart")
    if saved(repo) != "never":
        raise RuntimeError("Restart did not preserve the navigation policy")
    title = (410, 82, 739, 150)
    return dict(mode=saved(repo), changed_pixels=differences(frames, [
        ("restart", "after-restart", title, True),
        ("restart", "back-restart", title, True),
        ("after-restart", "back-restart", title, True),
        ("back-restart", "forward-restart", title, False),
    ]))


if __name__ == "__main__":
    main(exercise, bindings=[("nav.back", "F1"), ("nav.forward", "F12"), ("menu.close", "F10")], reopen=restart)
