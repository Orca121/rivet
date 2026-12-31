"""Exercise Diff change markers and thumb drags with the Windows fixture."""
from itertools import groupby
from PIL import Image, ImageChops

from probe_diff_workspace import main
from probe_workspace import click, drag, key


def marks(path, left=False):
    with Image.open(path) as frame:
        image = frame.convert("RGB")
        scale = image.width / 1440
    x = round((405.5 if left else 1399) * scale)
    top = round(150 * scale)
    background = image.getpixel((x, top + 3))
    pixels = (image.getpixel((x, y)) for y in range(top, round(822 * scale)))
    spans = []
    for color, group in groupby(pixels):
        end = top + len(list(group))
        if color != background and end - top >= scale:
            spans.append([top / scale, end / scale, color])
        top = end
    return spans


def middle(spans, index):
    start, end, _ = spans[index]
    return (start + end) / 2


def navigate(repo, env, hwnd, record, wheel, option):
    frames = {}

    def take(name):
        frames[name] = record(name)
        return frames[name]

    start = take("first")
    right = marks(start)
    left = marks(start, left=True)
    key(hwnd, 0x76)
    take("second")
    key(hwnd, 0x76)
    take("third")
    click(hwnd, 1395, middle(right, 1))
    take("right-middle")
    key(hwnd, 0x76)
    take("after-right")
    click(hwnd, 410, middle(left, 0))
    take("left-first")
    drag(hwnd, (410, middle(left, 0)), (410, middle(left, 1)))
    take("dragged")
    click(hwnd, 410, middle(left, 1))
    take("left-middle")
    option(151)
    click(hwnd, 1395, middle(right, 0))
    take("independent-first")
    click(hwnd, 1395, middle(right, 2))
    take("independent-last")
    option(151)
    click(hwnd, 1323, 104)
    unified = marks(take("unified"))
    click(hwnd, 1395, middle(unified, 0))
    take("unified-first")
    key(hwnd, 0x76)
    take("unified-next")
    click(hwnd, 1395, middle(unified, 3))
    take("added")
    click(hwnd, 1395, middle(unified, 2))
    take("removed")
    click(hwnd, 1275, 104)
    click(hwnd, 627, 104)
    folded = marks(take("folded"))
    click(hwnd, 1395, middle(folded, 0))
    take("folded-first")
    key(hwnd, 0x76)
    take("folded-next")
    checks = dict(left=left, right=right, unified=unified, folded=folded)
    verify(frames, checks)
    return checks


def verify(frames, checks):
    def require(valid, reason):
        if not valid:
            raise RuntimeError(reason)

    with Image.open(frames["first"]) as first:
        scale = first.width / 1440
    left = checks["left"]
    right = checks["right"]
    unified = checks["unified"]
    folded = checks["folded"]
    require(len(left) == len(right) == len(folded) == 3, "Expected three visible changes on each side")
    require(len(unified) == 6 and unified[2][2] != unified[3][2], "Missing added or removed marks")
    require(all(end - start == 2 for start, end, _ in left), "A single line must have a thin mark")
    require(8 <= right[1][1] - right[1][0] <= 11, "Incorrect height for the two-line change")
    require(folded[0][0] == 150 + 3 * 21 and folded[1][1] - folded[1][0] == 21,
            "The folded file should use the actual line pitch")

    def crop(name, region):
        with Image.open(frames[name]) as im:
            return im.crop(tuple(round(v * scale) for v in region)).convert("RGB")

    def changed(a, b, region, minimum=0):
        diff = ImageChops.difference(crop(a, region), crop(b, region))
        r, g, b_channel = diff.split()
        mask = ImageChops.lighter(r, ImageChops.lighter(g, b_channel))
        count = diff.width * diff.height - mask.histogram()[0]
        checks.setdefault("changed_pixels", {})[f"{a}_{b}_{region[0]}"] = count
        require(count >= minimum * scale * scale if minimum else not count,
                f"Unexpected change between {a} and {b} in {region}: {count}")
        return diff.getbbox()

    old = (433, 155, 740, 795)
    new = (995, 155, 1330, 795)
    for region in (old, new):
        changed("second", "right-middle", region)
        changed("third", "after-right", region)
        changed("first", "left-first", region)
        changed("first", "dragged", region, 5000)
        changed("second", "dragged", region, 5000)
        changed("dragged", "left-middle", region, 5000)
    changed("left-middle", "independent-first", old)
    changed("independent-first", "independent-last", old)
    changed("first", "independent-first", new)
    changed("third", "independent-last", new)
    changed("independent-first", "independent-last", new, 5000)
    changed("unified-first", "unified-next", new, 5000)
    changed("added", "removed", new, 5000)
    changed("unified-next", "removed", new)
    changed("folded-first", "folded-next", (920, 155, 970, 760), 70)
    for a, b in [("second", "right-middle"), ("first", "left-first"), ("unified-next", "removed")]:
        caret = changed(a, b, (418, 155, 1385, 795), 10)
        require(caret and caret[2] - caret[0] <= 2 * scale and 17 * scale <= caret[3] - caret[1] <= 21 * scale,
                f"{b} should only add a caret to the keyboard target: {caret}")
        checks.setdefault("caret", {})[b] = caret


if __name__ == "__main__":
    main(navigate)
