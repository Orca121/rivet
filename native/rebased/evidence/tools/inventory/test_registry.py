import hashlib
import json
from pathlib import Path
import re
import tempfile
import unittest
import xml.etree.ElementTree as ET

from collect import git_fixture
from index_registry import merge


class WindowsRegistry(unittest.TestCase):
    def test_m0_matrices(self):
        docs = Path(__file__).resolve().parents[5] / "docs/rust-migration"
        text = (docs / "M0.md").read_text(encoding="utf-8")
        snapshot = json.loads((docs / "FEATURE_INVENTORY.json").read_bytes())
        def matrix(title):
            return text.split(f"## {title} matrix\n")[1].split("\n## ")[0]

        features = matrix("Feature migration")
        rows = re.findall(r"^\| ((?:MVP|POST|INV)-\d{3}) \|", features, re.MULTILINE)
        self.assertEqual(len(set(rows)), snapshot["coverage"]["matrix_rows"])
        for title, prefix, count in (("Git compatibility", "GC", 45), ("Settings", "SM", 19), ("Asset", "AS", 7)):
            ids = set(re.findall(rf"^\| ({prefix}-\d{{3}}) \|", matrix(title), re.MULTILINE))
            expected = {f"{prefix}-{n:03}" for n in range(1, count + 1)}
            self.assertFalse(expected - ids, f"Missing matrix entries: {expected - ids}")

    def test_rivet_signature_assets(self):
        icons = Path(__file__).resolve().parents[3] / "app/assets/icons"
        for name in ("verified", "signed"):
            shapes = []
            for suffix in ("", "_dark"):
                source = (icons / f"{name}{suffix}.svg").read_text(encoding="utf-8")
                self.assertIn("SPDX-License-Identifier: Apache-2.0", source)
                svg = ET.fromstring(source)
                self.assertEqual(svg.get("viewBox"), "0 0 16 16")
                paths = [path.get("d") for path in svg.findall("{http://www.w3.org/2000/svg}path")]
                self.assertGreaterEqual(len(paths), 2)
                shapes.append(paths)
            self.assertEqual(*shapes)

    def test_published_snapshot(self):
        root = Path(__file__).resolve().parents[5]
        snapshot = json.loads((root / "docs/rust-migration/FEATURE_INVENTORY.json").read_text(encoding="utf-8"))
        rows = snapshot["items"]
        self.assertEqual(len(rows), snapshot["coverage"]["exported_items"])
        self.assertEqual(len(rows), sum(snapshot["coverage"]["counts"].values()))
        self.assertEqual(93, snapshot["coverage"]["matrix_rows"])
        actions = {r["id"]: r for r in rows if r["kind"] in {"action", "group"}}
        self.assertEqual(len(actions), 2304)
        self.assertEqual(actions["Vcs.Log.FocusTextFilter"]["shortcuts"], ["[ctrl pressed L]"])
        self.assertEqual(actions["Vcs.Log.Refresh"]["shortcuts"], ["[ctrl pressed F5]"])
        self.assertEqual(actions["LocalHistory.ShowHistory"]["scope"], "post_mvp")
        factories = {r["factory"] for r in rows if r["kind"] == "tool_window" and r["id"] == "Project"}
        self.assertEqual(len(factories), 2)

    def project_context(self):
        evidence = Path(__file__).resolve().parents[2]
        return json.loads((evidence / "samples/m0-project-context.json").read_bytes())

    def test_context_fixture_is_reproducible(self):
        expected = self.project_context()["fixture"]
        with tempfile.TemporaryDirectory() as folder:
            env, manifest = git_fixture(Path(folder))
            self.assertEqual(env["GIT_OPTIONAL_LOCKS"], "0")
            actual = manifest()
            expected.pop("git")
            actual.pop("git")
            self.assertEqual(actual, expected)

    def test_context_settings(self):
        data = self.project_context()
        self.assertEqual((data["version"], data["build"], data["keymap"]), ("1.1.24", "263.7307.SNAPSHOT", "$default"))
        paths = [entry["path"] for entry in data["settings"]]
        self.assertEqual(len(paths), 97)
        self.assertEqual(len(set(map(tuple, paths))), len(paths))
        for i, path in enumerate(paths):
            if len(path) > 1:
                self.assertIn(path[:-1], paths[:i])
        self.assertIn(["Editor", "Color Scheme", "Diff & Merge"], paths)
        self.assertIn(["Tools", "Diff & Merge", "External Diff Tools"], paths)
        images = Path(__file__).resolve().parents[2] / "screenshots/m0-project-context"
        for name in ("diff.base", "diff.external"):
            digest = hashlib.sha256((images / f"original-{name}.png").read_bytes()).hexdigest()
            self.assertEqual(data["previews"][name], digest)

    def test_context_actions_follow_selection(self):
        data = self.project_context()
        states = data["states"]
        self.assertEqual(set(states), {"commit", "log", "project", "selected", "diff", "git"})
        self.assertNotRegex(json.dumps(data), r"(?i)[a-z]:[\\/]|file:/|\\\\Users\\\\|@[\da-f]{6,}\b")

        def actions(state, place):
            bars = (data["toolbars"][i] for i in states[state]["toolbars"])
            return {a["id"]: a for bar in bars if bar["place"] == place for a in bar["items"] if "id" in a}

        self.assertEqual(len(states["commit"]["windows"]), 9)
        self.assertFalse(states["commit"]["windows"]["Project"]["visible"])
        self.assertTrue(states["project"]["windows"]["Project"]["visible"])
        self.assertTrue(any("ProjectViewPane" in s["class"] for s in states["project"]["selection"]))
        self.assertEqual(states["git"]["windows"]["Version Control"]["tabs"], ["Console"])
        self.assertTrue(any(s.get("node", "").endswith("ChangesBrowserChangeListNode") for s in states["commit"]["selection"]))
        self.assertFalse(actions("commit", "Vcs.Log.Toolbar")["Vcs.CherryPick"]["enabled"])
        self.assertNotIn("Vcs.ShowHistoryForRevision", actions("commit", "ChangesBrowser"))
        self.assertIn("Vcs.ShowHistoryForRevision", actions("log", "ChangesBrowser"))
        self.assertTrue(actions("log", "Vcs.Log.Toolbar")["Vcs.CherryPick"]["enabled"])
        self.assertTrue(any(s.get("file") == "display.ini" for s in states["selected"]["selection"]))
        self.assertTrue(actions("selected", "ChangesViewToolbar")["Diff.ShowDiff"]["enabled"])
        diff = actions("diff", "DiffToolbar")
        self.assertFalse(diff["PreviousDiff"]["enabled"])
        self.assertTrue(diff["NextDiff"]["enabled"])
        self.assertEqual(diff["NextDiff"]["shortcuts"], ["[pressed F7]"])
        self.assertEqual(diff["Diff.OpenInEditor"]["shortcuts"], ["[pressed F4]"])

    def test_reject_incomplete_data(self):
        data = {"version": "1.1.24", "build": "263.7307.SNAPSHOT", "actions": {"bad": {"error": "failed"}}}
        with self.assertRaisesRegex(ValueError, "Incomplete action"):
            merge(data, {}, "2026-12-13")
        data["version"] = "other"
        with self.assertRaisesRegex(ValueError, "product version"):
            merge(data, {}, "2026-12-13")


if __name__ == "__main__":
    unittest.main()
