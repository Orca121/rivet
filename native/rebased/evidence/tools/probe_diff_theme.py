"""Change the shell theme while a work tree diff uses an explicit editor scheme."""
import json
import time

from PIL import Image
from probe_workspace import click


def commit_diff_count(trace, head):
    starts = []
    for line in trace.read_bytes().splitlines(keepends=True):
        if line.endswith(b"\n"):
            event = json.loads(line)
            if event.get("event") == "start":
                starts.append(event["argv"])
    if not starts:
        raise RuntimeError("Git did not provide the command trace")
    return sum("diff" in args and head in args for args in starts)


def exercise_theme(hwnd, out, scale, frame, pick, iteration, report, settings, trace):
    def inspect(name, light, area=(435, 186, 1390, 734)):
        frame(name)
        with Image.open(out / (name + ".png")) as source:
            rect = tuple(round(v * scale) for v in area)
            counts = {color: n for n, color in source.crop(rect).convert("RGB").getcolors(maxcolors=1000000)}
        sample = {
            "dark": counts.get((43, 43, 43), 0),
            "white": counts.get((255, 255, 255), 0),
            "added": counts.get((190, 230, 190) if light else (41, 68, 54), 0),
            "text": counts.get((8, 8, 8) if light else (169, 183, 198), 0),
            "numbers": counts.get((174, 179, 194) if light else (96, 99, 102), 0),
        }
        report[name] = sample
        wrong, expected = ("dark", "white") if light else ("white", "dark")
        if sample[wrong] > 2000 or sample[expected] < 8000 or sample["added"] < 4000:
            raise RuntimeError(f"Unexpected diff palette in {name}: {sample}")
        if sample["numbers"] < 15 or sample["text"] < 32:
            raise RuntimeError(f"Missing line numbers or source text in {name}: {sample}")

    pick(754, 669)
    frame(f"commit-{iteration}")
    count = commit_diff_count(trace, report["head"])
    report[f"startup_commit_diffs_{iteration}"] = count
    if count:
        raise RuntimeError("Startup read a commit diff before selection")
    click(hwnd, 154, 158, twice=True)
    time.sleep(0.8)
    if iteration:
        inspect("restored", True)
        return
    inspect("before", False)
    click(hwnd, 1275, 22)
    pick(465, 99)
    pick(387, 155)
    frame("light-preview")
    pick(754, 669)
    inspect("cancelled", False)
    click(hwnd, 1275, 22)
    pick(465, 99)
    pick(387, 155)
    pick(834, 669)
    pick(754, 669)
    if settings().get("theme_id") != "Islands Light" or settings().get("color_scheme") != "Darcula":
        raise RuntimeError("The UI theme and editor scheme did not remain independent")
    inspect("light", True)
    click(hwnd, 1361, 101)
    inspect("unified", True)
    click(hwnd, 1285, 101)
    inspect("split", True)
    click(hwnd, 436, 61)
    count = commit_diff_count(trace, report["head"])
    click(hwnd, 556, 134)
    time.sleep(1.8)
    inspect("log", True, (431, 630, 1380, 815))
    delta = commit_diff_count(trace, report["head"]) - count
    if delta < 1:
        raise RuntimeError("Selecting a log entry did not request its diff")
    report["selected_commit_diffs"] = delta
    click(hwnd, 556, 134, twice=True)
    time.sleep(1.6)
    inspect("details", True, (425, 138, 1380, 817))
    report.update(editor="Darcula", theme="Islands Light")
