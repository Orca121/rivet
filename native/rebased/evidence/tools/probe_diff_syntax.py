"""Check configuration keys in the main editor and both Diff modes."""
import json
from pathlib import Path
import time

from PIL import Image

from probe_diff_workspace import main
from probe_workspace import click, drag, key


def prepare(repo):
    file = repo / "display.ini"
    text = file.read_bytes().replace(b"column_05 = visible", b"\tcolumn_05 = visible")
    text = text.replace(b"column_10 = visible", b"; column_10 = visible")
    file.write_bytes(text)
    file = repo / "toolbar.ini"
    text = file.read_bytes().replace(b"column_02", b"\t" + b"long_setting_" * 8 + b"name")
    file.write_bytes(text)


def colors(env):
    registry = Path(__file__).resolve().parents[2] / "app/assets/appearance.json"
    scheme = json.loads(registry.read_text(encoding="utf-8"))
    prefs = Path(env["REBASED_CONFIG"]).read_text(encoding="utf-8")
    name = "Light" if "theme=light" in prefs else "Islands Dark"
    return {key: bytes.fromhex(scheme["schemes"][name][key]) for key in ("DEFAULT_KEYWORD", "DEFAULT_LINE_COMMENT", "foreground")}


def samples(repo, env, hwnd, capture, wheel, option):
    frames = {}

    def record(name):
        frames[name] = capture(name)

    record("split")
    option(218)
    record("spaces")
    click(hwnd, 1323, 104)
    record("unified")
    click(hwnd, 1275, 104)
    key(hwnd, 0x77)
    time.sleep(0.85)
    record("long")
    option(173)
    record("wrap")
    drag(hwnd, (903, 370), (1055, 370))
    record("narrow")
    key(hwnd, 0x78)
    time.sleep(0.75)
    key(hwnd, 0x73)
    time.sleep(0.9)
    record("editor")
    return verify(frames, colors(env))


def verify(frames, palette):
    rgb = {key: tuple(color) for key, color in palette.items()}
    key = rgb["DEFAULT_KEYWORD"]
    comment = rgb["DEFAULT_LINE_COMMENT"]
    foreground = rgb["foreground"]
    counts = {}

    def ink(im, box, target):
        crop = im.crop(box)
        return sum(n for n, color in crop.getcolors(crop.width * crop.height) if color == target)

    def require(ok, reason):
        if not ok:
            raise RuntimeError(reason)

    for name in ("split", "spaces"):
        with Image.open(frames[name]) as im:
            changed = ink(im, (1953, 428, 2097, 460), key)
            indented = ink(im, (2014, 550, 2162, 595), key)
            note = ink(im, (1950, 763, 2346, 802), comment)
            require(changed > 100 and indented > 100 and note > 180, f"Missing spans in {name}")
            value = (2130, 428, 2300, 460)
            require(ink(im, value, key) == 0 and ink(im, value, foreground) > 70, f"Key leaked into the value in {name}")
            require(ink(im, (1950, 310, 2220, 339), key) == 0, "Section header has the key color")
            counts[name] = dict(changed=changed, indented=indented, comment=note)
    for name, x, lines in [("wrap", 1952, 3), ("narrow", 2250, 4)]:
        with Image.open(frames[name]) as im:
            rows = [ink(im, (x, 426 + i * 42, 2770, 468 + i * 42), key) for i in range(6)]
        require(all(n > 100 for n in rows[:lines]) and not any(rows[lines:]), f"Wrong wrap colors in {name}: {rows}")
        counts[name] = rows
    for name, box in [("unified", (1050, 426, 1206, 509)), ("editor", (921, 293, 1061, 326))]:
        with Image.open(frames[name]) as im:
            counts[name] = ink(im, box, key)
            require(counts[name] > 130, f"Missing key in {name}")
    return dict(palette=rgb, pixels=counts)


if __name__ == "__main__":
    main(samples, prepare=prepare)
