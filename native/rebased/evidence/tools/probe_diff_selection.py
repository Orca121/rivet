"""Check Diff text selection through the Windows client area."""
import ctypes
import time

from PIL import Image, ImageChops

from probe_diff_workspace import main
from probe_workspace import click, drag, key


def verify(paths):
    def crop(name, rect):
        with Image.open(paths[name]) as im:
            factor = im.width / 1440
            return im.crop(tuple(round(p * factor) for p in rect)).convert("RGB")

    def require(ok, reason):
        if not ok:
            raise RuntimeError(reason)

    region = (976, 155, 1233, 604)
    a = crop("caret", region)
    b = crop("right", region)
    caret = ImageChops.difference(a, b).getbbox()
    require(caret and 9 < caret[2] - caret[0] < 25, "Right must move the caret by one character")
    selection_color = crop("forward", (986, 193, 991, 196)).getpixel((0, 0))
    require(selection_color != crop("before", (986, 193, 991, 196)).getpixel((0, 0)), "No selection")
    cases = [
        ("before", region, 0, 0),
        ("forward", region, 12000, 30000),
        ("cleared", region, 0, 0),
        ("word", region, 1500, 4800),
        ("all", region, 85000, 500000),
        ("cleared-all", region, 0, 0),
        ("backward", (415, 150, 631, 371), 20000, 52000),
        ("backward", region, 0, 0),
        ("unified-selected", (529, 150, 713, 352), 13000, 27500),
        ("wrap-selection", (976, 150, 1378, 375), 76000, 135000),
        ("visible-spaces", (976, 150, 1378, 375), 76000, 135000),
    ]
    pixels = {}
    for name, box, low, high in cases:
        image = crop(name, box)
        count = sum(n for n, color in image.getcolors(image.width * image.height) if color == selection_color)
        require(low <= count <= high, f"Wrong highlight in {name} at {box}: {count}")
        pixels.setdefault(name, []).append(count)
    return dict(caret_bounds=caret, selection_color=selection_color, selected_pixels=pixels)


def select(repo, env, hwnd, capture, wheel, option):
    paths = {}

    def record(name):
        paths[name] = capture(name)

    def menu(x, y):
        user = ctypes.windll.user32
        scale = user.GetDpiForWindow(hwnd) / 96
        point = round(x * scale) | (round(y * scale) << 16)
        user.PostMessageW(hwnd, 0x200, 0, point)
        time.sleep(0.1)
        user.PostMessageW(hwnd, 0x204, 2, point)
        user.PostMessageW(hwnd, 0x205, 0, point)
        time.sleep(0.65)

    record("before")
    click(hwnd, 1000, 202)
    record("caret")
    key(hwnd, 0x27)
    record("right")
    drag(hwnd, (978, 202), (1103, 223))
    record("forward")
    key(hwnd, 0x1b)
    record("cleared")
    click(hwnd, 1084, 223, twice=True)
    record("word")
    menu(1084, 223)
    record("menu")
    click(hwnd, 1140, 261)
    record("all")
    key(hwnd, 0x1b)
    record("cleared-all")
    drag(hwnd, (554, 244), (424, 181))
    record("backward")
    click(hwnd, 1323, 104)
    record("unified")
    drag(hwnd, (533, 223), (652, 244))
    record("unified-selected")
    click(hwnd, 1275, 104)
    key(hwnd, 0x77)
    time.sleep(0.75)
    option(173)
    record("wrapped")
    drag(hwnd, (978, 223), (1120, 288))
    record("wrap-selection")
    option(218)
    record("visible-spaces")
    return verify(paths)


if __name__ == "__main__":
    main(select)
