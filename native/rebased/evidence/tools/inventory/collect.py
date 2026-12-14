"""Read the original Windows product registry in a separate temporary profile."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


def collect(home: Path, root: Path, appearance=False, tree=False):
    product = json.loads((home / "product-info.json").read_text(encoding="utf-8"))
    launch = product["launch"][0]
    jdk = home / "jbr/bin"
    classes = root / "classes"
    source = Path(__file__).with_name("ProjectWindow.java" if tree else "Appearance.java" if appearance else "Inventory.java")
    subprocess.run([jdk / "javac.exe", "-proc:none", "-cp", home / "lib/*",
                    "-d", classes, source], check=True)
    lib = root / "plugins/audit/lib"
    lib.mkdir(parents=True)
    with zipfile.ZipFile(lib / "audit.jar", "w") as jar:
        jar.writestr("META-INF/plugin.xml", f"""<idea-plugin>
  <id>audit.inventory</id>
  <name>Registry inventory</name>
  <vendor>Local</vendor>
  <version>1</version>
  <depends>com.intellij.modules.platform</depends>
  <extensions defaultExtensionNs="com.intellij">
    <appStarter id="rivetInventory" implementation="audit.{source.stem}"/>
  </extensions>
</idea-plugin>""")
        for file in classes.rglob("*.class"):
            jar.write(file, file.relative_to(classes))

    options = (home / launch["vmOptionsFilePath"]).read_text().splitlines()
    options = [s for s in options if s and not s.startswith("#")]
    options.extend(s.replace("%IDE_HOME%", str(home)) for s in launch["additionalJvmArguments"])
    options.extend(f"-Didea.{key}.path={root / key}" for key in ("config", "system", "log", "plugins"))
    classpath = os.pathsep.join(str(home / "lib" / name) for name in launch["bootClassPathJarNames"])
    output = root / "registry.json"
    mode = "-Djava.awt.headless=false" if appearance or tree else "-Djava.awt.headless=true"
    subprocess.run([jdk / "java.exe", *options, mode,
                    "-cp", classpath, "com.intellij.idea.Main", "rivetInventory", output],
                   cwd=root, timeout=65 if appearance else 150, check=True)
    data = json.loads(output.read_text(encoding="utf-8"))
    data["version"] = product["version"]
    data["build"] = product["buildNumber"]
    return data


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        tree = "--tree" in sys.argv[3:]
        registry = collect(Path(sys.argv[1]).resolve(), Path(folder), "--appearance" in sys.argv[3:], tree)
        if tree:
            for image in Path(folder).glob("tree-*.png"):
                Path(sys.argv[2]).with_name(image.name).write_bytes(image.read_bytes())
    print({key: len(val) if isinstance(val, (list, dict)) else val for key, val in registry.items()})
    Path(sys.argv[2]).write_text(json.dumps(registry, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
