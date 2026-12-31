"""Exercise the Diff toolbar across Windows client sizes."""
import ctypes
from ctypes import wintypes
import hashlib
import subprocess
import time

from PIL import Image, ImageChops
from probe_diff_workspace import fit_client, main
from probe_workspace import click, key


def exercise(repo, env, hwnd, record, wheel, option):
    pid = wintypes.DWORD()
    user = ctypes.windll.user32
    user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    frames = {}
    index = {}

    def staged(name):
        return subprocess.check_output(["git", "show", ":" + name], cwd=repo, env=env)

    original = staged("display.ini")
    unchanged = staged("toolbar.ini")
    updated = (repo / "display.ini").read_bytes()

    def toggle(name, expected):
        click(hwnd, 484, 135)
        deadline = time.monotonic() + 12
        while staged("display.ini") != expected:
            if time.monotonic() > deadline:
                take("staging-error")
                raise RuntimeError(f"Index mismatch after {name}")
            time.sleep(0.15)
        if staged("toolbar.ini") != unchanged or (repo / "display.ini").read_bytes() != updated:
            raise RuntimeError(f"Unexpected file change after {name}")
        index[name] = hashlib.sha256(expected).hexdigest()
        hover(441, 311)
        take(name)

    def take(name):
        frames[name] = record(name)

    def resize(width, height=720):
        fit_client(hwnd, pid.value, width, height)
        time.sleep(0.4)

    def hover(x, y):
        scale = user.GetDpiForWindow(hwnd) / 96
        user.PostMessageW(hwnd, 0x200, 0, round(x * scale) | (round(y * scale) << 16))
        time.sleep(0.55)

    take("full")
    for width in (1024, 922, 860, 794, 710, 630, 545):
        resize(width)
        take(f"w{width}")
    toggle("tiny-included", updated)
    toggle("tiny-excluded", original)
    click(hwnd, 430, 104)
    take("tiny-open")
    key(hwnd, 0x1b)
    take("tiny-closed")
    key(hwnd, 0x74)
    take("tiny-settings")
    key(hwnd, 0x1b)
    resize(794)
    hover(515, 104)
    take("hover")
    hover(687, 380)
    take("outside")
    click(hwnd, 515, 104)
    take("open")
    click(hwnd, 556, 140)
    take("files")
    key(hwnd, 0x1b)
    take("dismiss-files")
    hover(684, 389)
    click(hwnd, 515, 104)
    click(hwnd, 595, 140)
    time.sleep(0.6)
    take("next")
    key(hwnd, 0x78)
    time.sleep(0.6)
    take("back")
    resize(630)
    click(hwnd, 515, 104)
    take("narrow-open")
    click(hwnd, 599, 140)
    take("unified")
    click(hwnd, 515, 104)
    click(hwnd, 551, 140)
    take("split")
    hover(515, 104)
    take("resizing")
    resize(1440, 852)
    take("restored")
    return dict(verify(frames), index=index)


def verify(frames):
    def require(ok, message):
        if not ok:
            raise RuntimeError(message)

    with Image.open(frames["full"]) as image:
        scale = image.width / 1440
    checks = {"widths": [], "changed_pixels": {}}

    def crop(name, region):
        with Image.open(frames[name]) as image:
            return image.crop(tuple(round(v * scale) for v in region)).convert("RGB")

    def delta(one, two, box, minimum=0):
        channels = ImageChops.difference(crop(one, box), crop(two, box)).split()
        mask = ImageChops.lighter(channels[0], ImageChops.lighter(channels[1], channels[2]))
        count = mask.width * mask.height - mask.histogram()[0]
        checks["changed_pixels"][f"{one}_{two}_{box[0]}"] = count
        require(count >= minimum * scale * scale if minimum else count == 0,
                f"Unexpected changes between {one} and {two} at {box}: {count}")

    def icon(name, x):
        return crop(name, (x - 10, 92, x + 10, 112))

    gear = icon("full", 1374)
    for width in (1024, 922, 860, 794, 710, 630, 545):
        name = f"w{width}"
        with Image.open(frames[name]) as image:
            require(image.size == (width * scale, 720 * scale), f"Wrong client size for {name}")
        require(ImageChops.difference(icon(name, width - 66), gear).getbbox() is None,
                f"Settings button moved or clipped at {width}")
        checks["widths"].append(width)
    arrow = icon("w794", 515)
    contrast = ImageChops.difference(arrow, Image.new("RGB", arrow.size, arrow.getpixel((0, 0))))
    outline = contrast.getbbox()
    require(outline and 4 * scale <= outline[2] - outline[0] <= 6 * scale
            and 7 * scale <= outline[3] - outline[1] <= 9 * scale, f"Wrong overflow arrow bounds {outline}")
    checks["arrow_bounds"] = outline
    require(crop("w545", (487, 155, 495, 211)).getcolors(4) is None, "The right gutter hides the text")
    for width, center in [(710, 482), (630, 515), (545, 430)]:
        require(ImageChops.difference(icon(f"w{width}", center), arrow).getbbox() is None,
                f"Different overflow button at {width}")
    delta("full", "w1024", (414, 88, 641, 116))
    delta("w545", "tiny-included", (475, 125, 493, 146), 55)
    delta("w545", "tiny-excluded", (475, 125, 493, 146))
    delta("w545", "tiny-open", (206, 123, 540, 155), 1000)
    delta("w545", "tiny-closed", (206, 123, 540, 155))
    delta("w545", "tiny-settings", (304, 120, 500, 333), 2000)
    delta("w794", "hover", (414, 123, 642, 155), 600)
    delta("hover", "open", (414, 123, 642, 155))
    delta("w794", "outside", (414, 123, 642, 155))
    delta("open", "files", (540, 161, 645, 208), 500)
    delta("open", "dismiss-files", (414, 125, 503, 153))
    delta("w794", "next", (493, 123, 558, 147), 100)
    delta("w794", "back", (411, 122, 744, 147))
    delta("w630", "narrow-open", (290, 123, 622, 156), 700)
    delta("w630", "unified", (412, 162, 584, 316), 1000)
    delta("w630", "split", (412, 162, 584, 316))
    delta("narrow-open", "resizing", (292, 123, 618, 156))
    delta("full", "restored", (411, 85, 1392, 148))
    delta("full", "restored", (410, 152, 1390, 323))
    return checks


if __name__ == "__main__":
    main(exercise)
