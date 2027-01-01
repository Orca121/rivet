"""Check logical line jumps in source files, worktree revisions and a paged commit."""
import ctypes
import sys
import time

from PIL import Image, ImageChops

from probe_diff_crossing import differences
from probe_diff_workspace import main
from probe_workspace import click, key

GOTO, BACK, FORWARD = 0x70, 0x7b, 0x79
TAIL = "a\t\u732b\U0001f642z\n" + "".join(f"entry_{i:04d} = {i}\n" for i in range(1, 4501))


def assert_coordinates(frames, expected):
    def glyphs(name):
        with Image.open(frames[name]) as image:
            scale = image.width / 1440
            box = tuple(round(v * scale) for v in (692, 407, 778, 424))
            text = image.crop(box).convert("L")
            dark = text.getpixel((0, 0)) < 128
            ink = text.point(lambda v: 255 if (v > 128) == dark else 0)
        for x in range(ink.width):
            if sum(ink.getpixel((x, y)) > 0 for y in range(ink.height)) > scale * 11:
                ink.paste(0, (x, 0, x + 1, ink.height))
        return ink

    result = {}
    for name, value in expected.items():
        actual = glyphs(name)
        reference = glyphs(name + "-expected")
        changed = ImageChops.difference(actual, reference).histogram()[255]
        if changed or reference.histogram()[255] < 60:
            raise RuntimeError(f"{name} did not show {value}, {changed} differing text pixels")
        result[name] = value
    return result


def exercise(repo, env, hwnd, capture, wheel, option):
    frames = {}
    checked = {}

    def snap(name):
        frames[name] = capture(name)

    def press(code, name):
        key(hwnd, code)
        snap(name)

    def enter(text):
        for char in text:
            if not ctypes.windll.user32.PostMessageW(hwnd, 0x102, ord(char), 1):
                raise RuntimeError("Lost input to the test window")
            time.sleep(0.04)
        time.sleep(0.35)

    def jump(text, name):
        key(hwnd, GOTO)
        enter(text)
        press(0x0d, name)

    def check(name, expected):
        key(hwnd, GOTO)
        press(0x23, name)
        key(hwnd, 0x1b)
        key(hwnd, GOTO)
        enter(expected)
        snap(name + "-expected")
        key(hwnd, 0x1b)
        checked[name] = expected

    def source_positions():
        press(0x73, "source")
        jump("3201:7", "source-line")
        check("at-source", "3201:7")
        jump("-3", "source-relative")
        check("at-source-relative", "3198:1")
        press(BACK, "source-back")
        check("at-source-back", "3201:7")
        wheel(580, 450, n=2)
        snap("source-scrolled")
        jump("4:1", "source-wide")
        check("at-wide", "4:1")
        wheel(580, 218, horizontal=True, n=4)
        snap("source-panned")
        press(BACK, "restore-scroll")
        check("at-scroll", "3201:7")
        press(FORWARD, "restore-pan")
        check("at-pan", "4:1")

    source_checks = [
        ("source-line", "source-relative", (436, 139, 817, 762), True),
        ("source-line", "source-back", (436, 139, 817, 762), False),
        ("source-back", "source-scrolled", (436, 139, 817, 762), True),
        ("source-scrolled", "restore-scroll", (436, 139, 817, 762), False),
        ("source-wide", "source-panned", (461, 94, 924, 740), True),
        ("source-panned", "restore-pan", (461, 94, 924, 740), False),
    ]
    if "--viewport" in sys.argv[4:]:
        press(0x77, "next")
        source_positions()
        return dict(coordinates=assert_coordinates(frames, checked), changed_pixels=differences(frames, source_checks))

    snap("start")
    press(GOTO, "dialog")
    enter("0:4")
    snap("zero")
    press(0x0d, "invalid")
    press(0x1b, "cancel")
    user = ctypes.windll.user32
    scale = user.GetDpiForWindow(hwnd) / 96
    pt = round(1084 * scale) | (round(223 * scale) << 16)
    for msg, state in [(0x200, 0), (0x204, 2), (0x205, 0)]:
        user.PostMessageW(hwnd, msg, state, pt)
        time.sleep(0.2)
    snap("context")
    click(hwnd, 1134, 311)
    snap("from-context")
    click(hwnd, 849, 468)
    snap("dismiss")
    click(hwnd, 59, 21)
    for _ in range(4):
        key(hwnd, 0x28)
    key(hwnd, 0x0d)
    press(0x23, "menu")
    press(0x0d, "from-menu")
    enter("26:5")
    click(hwnd, 759, 469)
    snap("line")
    check("at-line", "26:5")
    jump(":12", "column")
    check("at-column", "26:12")
    jump("+21", "relative")
    check("at-relative", "47:1")
    press(BACK, "back")
    check("at-back", "26:12")
    press(BACK, "back-column")
    check("at-back-column", "26:5")
    press(FORWARD, "forward")
    check("at-forward", "26:12")
    press(0x7a, "focus-left")
    jump("40:3", "left")
    check("at-left", "40:3")
    click(hwnd, 627, 104)
    snap("fold")
    jump("12:4", "open-fold")
    check("at-fold", "12:4")
    click(hwnd, 1323, 104)
    jump("30,4", "unified")
    check("at-unified", "30:4")
    click(hwnd, 1275, 104)
    press(0x77, "next")
    option(173)
    jump("4:141", "wrapped")
    check("at-wrapped", "4:141")
    jump("69:7", "unicode")
    check("at-unicode", "69:7")
    source_positions()
    click(hwnd, 446, 62)
    time.sleep(0.4)
    key(hwnd, ord("3"))
    time.sleep(0.6)
    key(hwnd, 0x77)
    press(0x77, "log-start")
    jump("3201:5", "page-two")
    check("at-page-two", "3201:5")
    jump("4305:9", "page-three")
    check("at-page-three", "4305:9")
    press(BACK, "log-back")
    check("at-log-back", "3201:5")
    press(FORWARD, "log-forward")
    check("at-log-forward", "4305:9")
    jump("1", "first")
    check("at-first", "1:1")
    jump("99000:99000", "last")
    check("at-last", "4568:18")
    pixels = differences(frames, [
        ("start", "dialog", (573, 360, 873, 399), True),
        ("dialog", "zero", (573, 360, 873, 399), False),
        ("dialog", "invalid", (573, 360, 873, 399), False),
        ("dialog", "from-context", (687, 406, 779, 424), False),
        ("dialog", "from-menu", (687, 406, 779, 424), False),
        ("start", "cancel", (430, 166, 1364, 739), False),
        ("cancel", "dismiss", (430, 166, 1364, 739), False),
        ("dismiss", "line", (430, 166, 1364, 739), True),
        ("line", "back-column", (430, 166, 1364, 739), False),
        ("column", "relative", (430, 166, 1364, 739), True),
        ("column", "back", (430, 166, 1364, 739), False),
        ("column", "forward", (430, 166, 1364, 739), False),
        ("left", "fold", (430, 166, 1364, 739), True),
        ("fold", "open-fold", (430, 166, 1364, 739), True),
        ("open-fold", "unified", (430, 166, 1364, 739), True),
        ("wrapped", "unicode", (430, 166, 1364, 739), True),
        *source_checks,
        ("log-start", "page-two", (949, 178, 1350, 770), True),
        ("page-two", "page-three", (949, 178, 1350, 770), True),
        ("page-two", "log-back", (949, 178, 1350, 770), False),
        ("page-three", "log-forward", (949, 178, 1350, 770), False),
        ("first", "last", (949, 178, 1350, 770), True),
    ])
    return dict(coordinates=assert_coordinates(frames, checked), changed_pixels=pixels)


if __name__ == "__main__":
    main(exercise, bindings=[("nav.goto", "F1"), ("nav.back", "F12"), ("nav.forward", "F10")], toolbar_tail=TAIL)
