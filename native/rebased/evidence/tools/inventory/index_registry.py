"""Merge an isolated Windows registry capture into the feature inventory."""

from collections import Counter
import json
from pathlib import Path
import sys

POST = {"org.jetbrains.plugins.github", "org.jetbrains.plugins.gitlab", "org.jetbrains.plugins.terminal"}
MVP = {"Git4Idea", "com.intellij.platform.vcs", "intellij.git.commit.modal"}


def scope(row):
    owner = row.get("plugin") or row.get("class_plugin")
    identity = " ".join(row.get(key, "") for key in ("id", "class", "factory", "provider")).lower()
    if owner in POST or any(term in identity for term in ("localhistory", "searcheverywhere", "github", "gitlab")):
        return "post_mvp"
    if owner in MVP or identity.startswith(("git.", "vcs.", "changesview.", "diff.")):
        return "mvp"
    return "inventory"


def entries(data):
    for plugin in data["plugins"]:
        yield dict(kind="plugin", id=plugin, plugin=plugin)
    for name, plugin in data["modules"].items():
        yield dict(kind="module", id=name, plugin=plugin)
    for area in ("application", "project"):
        for name, point in data[area + "_points"].items():
            yield dict(kind="extension_point", area=area, id=name, **point)
        for page in data[area + "_settings"]:
            yield dict(kind="settings", area=area, **page)
    for window in data["tool_windows"]:
        yield dict(kind="tool_window", **window)
    for name, action in data["actions"].items():
        yield dict(id=name, **action)


def encode(row):
    return json.dumps(row, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def merge(data, inventory, date):
    if (data["version"], data["build"]) != ("1.1.24", "263.7307.SNAPSHOT"):
        raise ValueError("Review the product version before replacing the baseline")
    if any("error" in row for row in data["actions"].values()):
        raise ValueError("Incomplete action export")
    rows = sorted(entries(data), key=lambda row: (row["kind"], row.get("id", ""), encode(row)))
    kinds = Counter(row["kind"] for row in rows)
    if any(not kinds[k] for k in ("action", "group", "plugin", "module", "tool_window", "settings", "extension_point")):
        raise ValueError("Incomplete registry")
    if any(row.get("status") != "pending" for row in inventory["items"]):
        raise ValueError("Preserve reviewed rows before refreshing the export")
    for row in rows:
        row.update(scope=scope(row), status="pending")
    inventory.update(generator="native/rebased/evidence/tools/inventory/index_registry.py", generated_at=date,
                     runtime={key: data[key] for key in ("version", "build", "keymap")})
    inventory["coverage"].update(exported_items=len(rows), complete=False, counts=dict(sorted(kinds.items())),
                                 note="Windows headless and default project. Scope is provisional. See runtime-inventory.md.")
    inventory["matrix_ref"] = "M0.md"
    inventory["items"] = []
    del inventory["items"]
    header = json.dumps(inventory, ensure_ascii=False, indent=2).removesuffix("\n}")
    return header + ',\n  "items": [\n    ' + ",\n    ".join(map(encode, rows)) + "\n  ]\n}\n"


if __name__ == "__main__":
    dest = Path(sys.argv[2])
    result = merge(json.loads(Path(sys.argv[1]).read_text(encoding="utf-8")),
                   json.loads(dest.read_text(encoding="utf-8")), sys.argv[3])
    print(json.loads(result)["coverage"]["counts"])
    dest.write_text(result, encoding="utf-8", newline="\n")
