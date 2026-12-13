import json
from pathlib import Path
import unittest

from index_registry import merge


class WindowsRegistry(unittest.TestCase):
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

    def test_reject_incomplete_data(self):
        data = {"version": "1.1.24", "build": "263.7307.SNAPSHOT", "actions": {"bad": {"error": "failed"}}}
        with self.assertRaisesRegex(ValueError, "Incomplete action"):
            merge(data, {}, "2026-12-13")
        data["version"] = "other"
        with self.assertRaisesRegex(ValueError, "product version"):
            merge(data, {}, "2026-12-13")


if __name__ == "__main__":
    unittest.main()
