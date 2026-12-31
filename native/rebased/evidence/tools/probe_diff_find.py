"""Exercise revision search, highlights and navigation in an isolated Diff workspace."""
import ctypes
from ctypes import wintypes
from itertools import groupby
import time

from PIL import Image, ImageChops

from probe_diff_workspace import fit_client, main
from probe_workspace import click, drag, key


def stripes(path, x, color):
    with Image.open(path) as source:
        image = source.convert("RGB")
    scale = image.width / 1440
    start = round(189 * scale)
    pixels = (image.getpixel((round(x * scale), y)) for y in range(start, round(822 * scale)))
    found = []
    for value, items in groupby(pixels):
        end = start + sum(1 for _ in items)
        if value == color:
            found.append((start + end) / (2 * scale))
        start = end
    return found


def exercise(repo, env, hwnd, capture, wheel, option):
    user = ctypes.windll.user32
    pid = wintypes.DWORD()
    user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    scale = user.GetDpiForWindow(hwnd) / 96
    frames = {}

    def take(name):
        frames[name] = capture(name)
        return frames[name]

    def enter(text):
        for char in text:
            if not user.PostMessageW(hwnd, 0x102, ord(char), 1):
                raise RuntimeError("Lost the fixture input")
            time.sleep(0.035)
        time.sleep(0.65)

    def query(text):
        key(hwnd, 0x70)
        enter(text)

    def context(x, y):
        point = round(x * scale) | (round(y * scale) << 16)
        user.PostMessageW(hwnd, 0x200, 0, point)
        time.sleep(0.15)
        user.PostMessageW(hwnd, 0x204, 2, point)
        user.PostMessageW(hwnd, 0x205, 0, point)
        time.sleep(0.6)

    def resize(width, height):
        fit_client(hwnd, pid.value, width, height)
        time.sleep(0.5)

    take("before")
    key(hwnd, 0x70)
    take("open")
    enter("visible")
    first = take("matches")
    with Image.open(first) as im:
        dark = im.getpixel((round(1200 * scale), round(211 * scale)))[0] < 128
    color = (0x72, 0xd6, 0xd6) if dark else (0xc4, 0x72, 0x33)
    results = stripes(first, 1399, color)
    print("stripes", len(results), results[:4], results[-4:], flush=True)
    key(hwnd, 0x28)
    take("arrow-down")
    key(hwnd, 0x26)
    take("arrow-up")
    key(hwnd, 0x0d)
    take("advance")
    key(hwnd, 0x7b)
    take("back")
    key(hwnd, 0x1b)
    take("close")
    key(hwnd, 0x72)
    take("again")
    key(hwnd, 0x1b)
    click(hwnd, 1084, 223, twice=True)
    take("word")
    context(1084, 223)
    take("menu")
    click(hwnd, 1134, 289)
    take("prefill")
    query("ACTIVE")
    take("insensitive")
    click(hwnd, 807, 137)
    take("case")
    click(hwnd, 807, 137)
    query("column")
    take("prefix")
    click(hwnd, 831, 137)
    take("words")
    click(hwnd, 831, 137)
    click(hwnd, 855, 137)
    query("[")
    take("invalid")
    query("column_0[23]")
    take("regex")
    click(hwnd, 855, 137)
    query("visible")
    take("toolbar")
    click(hwnd, 987, 137)
    take("in-word")
    click(hwnd, 1012, 137)
    take("selection-off")
    click(hwnd, 959, 137)
    take("button-next")
    click(hwnd, 930, 137)
    take("button-back")
    if results:
        click(hwnd, 1395, results[-1])
        take("stripe-last")
        key(hwnd, 0x72)
        take("wrapped")
    key(hwnd, 0x1b)
    key(hwnd, 0x1b)
    drag(hwnd, (978, 181), (1142, 244))
    take("range")
    query("visible")
    take("in-range")
    key(hwnd, 0x1b)
    click(hwnd, 475, 185)
    query("active")
    take("old")
    query("visible")
    take("old-visible")
    click(hwnd, 1381, 137)
    take("closed-left")
    click(hwnd, 1324, 104)
    query("active")
    take("unified")
    query("visible")
    take("unified-both")
    key(hwnd, 0x1b)
    key(hwnd, 0x1b)
    click(hwnd, 1275, 104)
    click(hwnd, 627, 104)
    take("folded")
    query("column_48")
    take("revealed")
    key(hwnd, 0x1b)
    click(hwnd, 627, 104)
    key(hwnd, 0x77)
    time.sleep(0.8)
    query("example")
    take("long")
    for _ in range(7):
        key(hwnd, 0x72)
    take("horizontal")
    option(173)
    take("soft-wrap")
    resize(794, 720)
    take("narrow")
    click(hwnd, 515, 104)
    take("overflow")
    key(hwnd, 0x1b)
    take("overflow-closed")
    resize(545, 720)
    take("tiny")
    resize(1440, 852)
    key(hwnd, 0x1b)
    key(hwnd, 0x1b)
    click(hwnd, 445, 62)
    time.sleep(0.5)
    key(hwnd, ord("3"))
    time.sleep(1.1)
    take("commit")
    query("visible")
    take("history")
    key(hwnd, 0x1b)
    take("history-closed")
    key(hwnd, 0x72)
    take("history-again")
    return verify(frames, dark, color)


def verify(frames, dark, color):
    def require(valid, reason):
        if not valid:
            raise RuntimeError(reason)

    with Image.open(frames["before"]) as first:
        scale = first.width / 1440
    selected = (0x21, 0x42, 0x83) if dark else (0xa6, 0xd2, 0xff)
    hit = (0x11, 0x49, 0x57) if dark else (0xfc, 0xd4, 0x7e)
    error = (0xf5, 0x7e, 0x84) if dark else (0xc5, 0x4e, 0x58)
    checks = dict(marker_rgb=color, match_rgb=hit, selected_rgb=selected, markers={}, selection={}, errors={})

    def crop(name, region):
        with Image.open(frames[name]) as frame:
            return frame.crop(tuple(round(v * scale) for v in region)).convert("RGB")

    def mask(image, expected):
        delta = ImageChops.difference(image, Image.new("RGB", image.size, expected)).split()
        return ImageChops.lighter(delta[0], ImageChops.lighter(delta[1], delta[2])).point(lambda v: 0 if v else 255)

    def position(name, region=(963, 190, 1390, 820)):
        pixels = mask(crop(name, region), selected)
        bbox = pixels.getbbox()
        require(bbox and pixels.histogram()[255] >= 400 * scale * scale, f"Missing editor selection in {name}")
        box = [round(p / scale + region[i % 2], 1) for i, p in enumerate(bbox)]
        checks["selection"][name] = box
        return box

    def markers(name, left, right):
        actual = [len(stripes(frames[name], x, color)) for x in (405.5, 1399)]
        require(actual == [left, right], f"Wrong number of find markers in {name}: {actual}")
        checks["markers"][name] = actual

    for name in ["matches", "back", "selection-off", "stripe-last", "wrapped"]:
        markers(name, 0, 62)
    for name in ["close", "case", "words", "invalid", "in-word", "old", "closed-left", "history-closed"]:
        markers(name, 0, 0)
    for name, left, right in [
            ("prefill", 0, 1), ("insensitive", 0, 1), ("prefix", 0, 64), ("regex", 0, 2),
            ("in-range", 0, 3), ("old-visible", 64, 0), ("unified", 0, 1), ("unified-both", 0, 64),
            ("revealed", 1, 0), ("long", 0, 1), ("horizontal", 0, 1), ("soft-wrap", 0, 4), ("history", 0, 128)]:
        markers(name, left, right)

    code = (975, 192, 1190, 740)
    matches = crop("matches", code)
    require(mask(matches, hit).histogram()[255] > 10000 * scale * scale, "Wrong search color")
    require(mask(crop("close", code), hit).getbbox() is None, "Closing Find left highlights")
    require(mask(crop("matches", (426, 192, 611, 740)), hit).getbbox() is None, "Wrong side highlighted")
    for name in ("case", "words", "invalid", "old", "in-word"):
        count = mask(crop(name, (882, 122, 983, 152)), error).histogram()[255]
        require(count > 6 * scale * scale, f"Missing status message in {name}")
        checks["errors"][name] = count
    require(not mask(crop("regex", (882, 122, 983, 152)), error).getbbox(), "Bad pattern error remained")
    initial = position("matches")
    following = position("advance")
    require(following[1] - initial[1] == 21, "Enter did not move one result down")
    for name in ["arrow-up", "back", "button-back", "selection-off"]:
        require(position(name) == initial, f"Could not return to the first location with {name}")
    for name in ["arrow-down", "button-next"]:
        require(position(name) == following, f"Could not advance with {name}")
    require(position("again")[1] - position("close")[1] == 21, "F3 stopped working after Escape")
    require(position("stripe-last")[1] > 690 and position("wrapped")[1] < 230, "Last marker or F3 wrap failed")
    require(position("in-range")[1] < initial[1], "Selection did not bound the matches")
    require(position("unified", (420, 190, 875, 820))[0] > 530, "Unified selection missed the code")
    require(position("revealed", (421, 190, 880, 823))[1] > 500, "Hidden result was not revealed")
    require(position("horizontal")[0] - position("long")[0] > 145, "Long line did not scroll horizontally")
    require(position("soft-wrap")[1] > position("long")[1], "The active result did not follow soft wraps")
    require(position("history-again")[1] - position("history-closed")[1] == 21, "History Find did not resume")

    region = (413, 125, 643, 153)
    closed = crop("narrow", region)
    require(ImageChops.difference(closed, crop("overflow", region)).getbbox(), "Missing narrow toolbar")
    require(not ImageChops.difference(closed, crop("overflow-closed", region)).getbbox(), "Escape also closed Find")
    for x in (419, 440, 463, 490):
        small = crop("tiny", (x - 7, 205, x + 7, 222))
        require(small.getcolors(3) is None, f"Missing compact Find control at {x}")
    return checks



if __name__ == "__main__":
    main(exercise, bindings=[("diff.find", "F1"), ("diff.find.previous", "F12")])
