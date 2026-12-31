"""Exercise Diff caret navigation and selection at the Windows viewport edges."""
import ctypes
import time

from PIL import Image, ImageChops

from probe_diff_workspace import main
from probe_workspace import click, key


def hold(hwnd, start, end, duration=2.2):
    user = ctypes.windll.user32
    scale = user.GetDpiForWindow(hwnd) / 96

    def send(message, button, step):
        x, y = (round((a + (b - a) * step / 10) * scale) for a, b in zip(start, end))
        user.PostMessageW(hwnd, message, button, x | (y << 16))

    send(0x200, 0, 0)
    time.sleep(0.1)
    send(0x201, 1, 0)
    time.sleep(0.18)
    try:
        for step in range(1, 11):
            send(0x200, 1, step)
            time.sleep(0.055)
        time.sleep(duration)
    finally:
        send(0x202, 0, 10)
    time.sleep(0.6)


def navigate(repo, env, hwnd, record, wheel, option):
    frames = {}

    def take(name):
        frames[name] = record(name)

    take("initial")
    hold(hwnd, (987, 612), (1103, 828), 0.78)
    take("partial")
    time.sleep(0.62)
    take("released")
    hold(hwnd, (987, 612), (1103, 847))
    take("below")
    hold(hwnd, (1100, 344), (986, 99))
    take("above")
    key(hwnd, 0x77)
    time.sleep(0.8)
    take("long")
    hold(hwnd, (1102, 223), (1430, 223))
    take("right")
    hold(hwnd, (1115, 223), (883, 223))
    take("left")
    click(hwnd, 1008, 223)
    key(hwnd, 0x23)
    take("end")
    key(hwnd, 0x24)
    take("home")
    option(173)
    click(hwnd, 1008, 223)
    take("wrap")
    key(hwnd, 0x28)
    take("down")
    key(hwnd, 0x26)
    take("up")
    key(hwnd, 0x22)
    take("page")
    key(hwnd, 0x21)
    take("page-back")
    click(hwnd, 1323, 104)
    take("unified")
    hold(hwnd, (536, 610), (663, 847))
    take("unified-below")
    return verify(frames)


def verify(frames):
    with Image.open(frames["initial"]) as image:
        scale = image.width / 1440
    checks = {"selected_pixels": {}, "changed_pixels": {}}

    def require(ok, message):
        if not ok:
            raise RuntimeError(message)

    def crop(name, box):
        with Image.open(frames[name]) as image:
            return image.crop(tuple(round(p * scale) for p in box)).convert("RGB")

    def delta(before, after, box, minimum=0):
        diff = ImageChops.difference(crop(before, box), crop(after, box))
        red, green, blue = diff.split()
        mask = ImageChops.lighter(red, ImageChops.lighter(green, blue))
        count = diff.width * diff.height - mask.histogram()[0]
        checks["changed_pixels"][f"{before}_{after}_{box[0]}"] = count
        require(count >= minimum * scale * scale if minimum else count == 0,
                f"Unexpected change between {before} and {after} at {box}: {count}")
        return diff.getbbox()

    text = (976, 151, 1380, 819)
    other = (423, 151, 772, 632)
    gutter = (920, 153, 959, 670)
    near_top = (980, 158, 1132, 204)
    color = crop("below", (980, 194, 983, 196)).getpixel((0, 0))
    checks["selection_color"] = color
    for name, box, minimum in [
            ("initial", text, 0), ("below", text, 45000), ("below", other, 0),
            ("above", text, 45000), ("right", text, 2500), ("left", text, 2500),
            ("home", text, 0), ("unified-below", (490, 151, 1220, 800), 45000)]:
        pixels = crop(name, box).getcolors(65536)
        count = sum(n for n, c in pixels if c == color)
        require(count >= minimum * scale * scale if minimum else count == 0, f"Wrong selection in {name}: {count}")
        checks["selected_pixels"].setdefault(name, []).append(count)
    delta("initial", "partial", gutter, 450)
    delta("partial", "released", (420, 153, 1380, 809))
    delta("released", "below", gutter, 450)
    delta("initial", "below", other, 800)
    delta("initial", "above", other)
    delta("initial", "above", (919, 249, 958, 609))
    delta("long", "right", near_top, 500)
    delta("long", "left", near_top)
    delta("long", "end", near_top, 500)
    delta("long", "home", near_top)
    delta("long", "end", other)
    caret = delta("wrap", "down", text, 15)
    require(caret and (caret[2] - caret[0]) <= 2 * scale and 38 * scale <= caret[3] - caret[1] <= 42 * scale,
            f"Down must move the caret to the next wrapped row: {caret}")
    checks["caret_bounds"] = caret
    delta("wrap", "up", text)
    delta("up", "page", gutter, 600)
    delta("up", "page-back", text)
    delta("unified", "unified-below", (411, 162, 482, 733), 600)
    return checks


if __name__ == "__main__":
    main(navigate)
