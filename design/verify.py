"""Check the editable Rivet design and its 2x Windows exports against Rebased."""
import argparse
import json
from itertools import groupby
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent
REFERENCE = ROOT.parent / "native/rebased/evidence/screenshots/original-ui"
DESIGN = json.loads((ROOT / "rivet.pen").read_bytes())
TOKENS = {k: entry["value"] for k, entry in DESIGN["variables"].items()}


def require(actual, expected, label):
    if actual != expected:
        raise ValueError(f"{label}: expected {expected}, got {actual}")


def walk(node):
    yield node
    for child in node.get("children", []):
        yield from walk(child)


def runs(image, start, step, count, token):
    x, y = start
    dx, dy = step
    color = bytes.fromhex(TOKENS[token][1:])
    samples = (bytes(image.getpixel((2 * (x + dx*i) + 1, 2 * (y + dy*i) + 1))) == color
               for i in range(count))
    segments = []
    cursor = 0
    for matched, group in groupby(samples):
        length = sum(1 for _ in group)
        if matched:
            segments.append((cursor, length))
        cursor += length
    return segments


def compare(export, original, offset, probes):
    with Image.open(REFERENCE / original) as source:
        require(source.size, (2880, 1704), original)
        x, y = offset
        ref = source.convert("RGB").crop((2*x, 2*y, 2*x + export.width, 2*y + export.height))
    for name, start, step, count, token in probes:
        expected = runs(ref, start, step, count, token)
        if not expected:
            raise ValueError(f"Missing reference color for {name}")
        require(runs(export, start, step, count, token), expected, name)
        print(f"{name}: {expected}")


def capture_image(folder, name):
    with Image.open(folder / f"{name}.png") as png:
        require(png.size, (2880, 1704), name)
        if name == "settings":
            return png.convert("RGB").crop((552, 152, 2328, 1542))
        return png.convert("RGB")


def check(capture=None):
    nodes = list(walk(DESIGN))
    components = {n["id"] for n in nodes if n.get("reusable")}
    require([n["name"] for n in nodes if n.get("placeholder")], [], "Unfinished frames")
    require({n["ref"] for n in nodes if n.get("type") == "ref"} - components, set(), "Missing components")
    for node in nodes:
        fill = node.get("fill")
        if isinstance(fill, dict) and fill.get("type") == "image":
            require((ROOT / fill["url"]).is_file(), True, node["name"])
    print(f"{len(components)} components, {len(TOKENS)} variables")
    for key, size in [("V2aO7u", (888, 695)), ("MTxHg", (1440, 852)), ("J2A3K5", (1440, 852))]:
        frame = next(n for n in nodes if n.get("id") == key)
        require((frame["width"], frame["height"]), size, frame["name"])
        with Image.open(ROOT / "previews" / f"{key}.png") as png:
            require(png.size, tuple(2*v for v in size), key)
            image = png.convert("RGB")
        if key == "V2aO7u":
            if capture:
                image = capture_image(capture, "settings")
            compare(image, "11-settings.png", (276, 76), [
                ("Navigation selection", (166, 310), (0, 1), 130, "active"),
                ("Navigation divider", (192, 180), (1, 0), 36, "chrome"),
                ("Unchecked controls", (259, 180), (0, 1), 250, "dark"),
                ("Delay field", (620, 332), (0, 1), 42, "outline"),
                ("Footer", (340, 620), (0, 1), 40, "chrome"),
                ("Primary action", (580, 676), (1, 0), 299, "accent"),
            ])
        if key == "MTxHg":
            if capture:
                image = capture_image(capture, "commit")
            compare(image, "02-status.png", (0, 0), [
                ("Commit pane", (0, 420), (1, 0), 435, "surface"),
                ("Changes selection", (342, 119), (0, 1), 105, "active"),
                ("Graph connector", (450, 150), (1, 0), 18, "branch"),
                ("Commit nodes", (456, 150), (0, 1), 666, "branch"),
                ("Details splitter", (1210, 560), (0, 1), 80, "chrome"),
                ("Commit button", (58, 789), (0, 1), 28, "accent"),
            ])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tokens", action="store_true", help="Refresh the exported design variables")
    parser.add_argument("--capture", type=Path, help="Also compare a probe_settings.py --layout run")
    args = parser.parse_args()
    check()
    if args.capture:
        print("Checking Rivet window captures")
        check(args.capture)
    path = ROOT / "tokens.json"
    if args.tokens:
        path.write_text(json.dumps(TOKENS, indent=2, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    require(json.loads(path.read_bytes()), TOKENS, "Design tokens")
