"""Read the original Windows product registry in a separate temporary profile."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


def git_fixture(folder: Path):
    project = folder / "project-sample"
    project.mkdir()
    env = {key: val for key, val in os.environ.items() if not key.upper().startswith(("GIT_", "REBASED_"))}
    date = "2023-11-15T12:00:00Z"
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_OPTIONAL_LOCKS="0",
               GIT_TERMINAL_PROMPT="0", GIT_AUTHOR_DATE=date, GIT_COMMITTER_DATE=date)

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=project, env=env)

    git("init", "--quiet", "-b", "main", "--object-format=sha1")
    git("config", "user.email", "fixture@example.invalid")
    git("config", "user.name", "Rivet Fixture")
    git("config", "core.autocrlf", "false")
    (project / ".git/info/exclude").write_bytes(b"/.idea/\n/project-sample.iml\n")
    (project / "src").mkdir()
    (project / "src/main.rs").write_bytes(b"fn main() {}\n")
    (project / "display.ini").write_bytes(b"[view]\nwrap = false\n")
    git("add", "src/main.rs", "display.ini")
    git("commit", "--quiet", "-m", "Add viewer preferences")
    git("branch", "feature")
    (project / "display.ini").write_bytes(b"[view]\nwrap = true\n")
    (project / "src/main.rs").write_bytes(b'fn main() { println!("Rivet"); }\n')
    (project / "notes.txt").write_bytes(b"Untracked note\n")
    idea = project / ".idea"
    idea.mkdir()
    (idea / "vcs.xml").write_text("""<project version="4"><component name="VcsDirectoryMappings">
  <mapping directory="$PROJECT_DIR$" vcs="Git"/>
</component></project>""", encoding="utf-8")
    (idea / "modules.xml").write_text("""<project version="4"><component name="ProjectModuleManager">
  <modules><module fileurl="file://$PROJECT_DIR$/project-sample.iml" filepath="$PROJECT_DIR$/project-sample.iml"/></modules>
</component></project>""", encoding="utf-8")
    (project / "project-sample.iml").write_text("""<module type="EMPTY_MODULE" version="4">
  <component name="NewModuleRootManager"><content url="file://$MODULE_DIR$"/></component>
</module>""", encoding="utf-8")

    def manifest():
        return {
            "git": git("--version").decode().strip(),
            "head": git("rev-parse", "HEAD").decode().strip(),
            "branch": git("symbolic-ref", "--short", "HEAD").decode().strip(),
            "refs": git("show-ref").decode().splitlines(),
            "index": git("ls-files", "--stage").decode().splitlines(),
            "diff_sha256": hashlib.sha256(git("diff", "--binary")).hexdigest(),
            "status": git("status", "--porcelain=v1", "-z").decode().split("\0")[:-1],
            "files": {name: hashlib.sha256((project / name).read_bytes()).hexdigest()
                      for name in ("src/main.rs", "display.ini", "notes.txt")},
        }

    return env, manifest


def project_context(data):
    toolbars = []
    states = {}
    for name in ("commit", "log", "project", "selected", "diff", "git"):
        state = data.pop(name)
        indices = []
        for bar in state["toolbars"]:
            if bar not in toolbars:
                toolbars.append(bar)
            indices.append(toolbars.index(bar))
        states[name] = dict(state, toolbars=indices)
    return dict(data, toolbars=toolbars, states=states)


def collect(home: Path, root: Path, appearance=False, tree=False, context=False):
    if sum((appearance, tree, context)) > 1:
        raise ValueError("Select one inventory mode")
    env = None
    if context:
        env, manifest = git_fixture(root)
        before = manifest()
    product = json.loads((home / "product-info.json").read_text(encoding="utf-8"))
    launch = product["launch"][0]
    jdk = home / "jbr/bin"
    classes = root / "classes"
    source = Path(__file__).with_name("ProjectWindow.java" if tree or context else "Appearance.java" if appearance else "Inventory.java")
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
    output = root / ("context.json" if context else "registry.json")
    mode = "-Djava.awt.headless=false" if appearance or tree or context else "-Djava.awt.headless=true"
    subprocess.run([jdk / "java.exe", *options, mode,
                    "-cp", classpath, "com.intellij.idea.Main", "rivetInventory", output],
                   cwd=root, env=env, timeout=65 if appearance else 150, check=True)
    data = json.loads(output.read_text(encoding="utf-8"))
    data["version"] = product["version"]
    data["build"] = product["buildNumber"]
    if context:
        if before != manifest():
            raise RuntimeError("The fixture changed during collection")
        data = project_context(data)
        data["previews"] = {name: hashlib.sha256((root / f"context-{name}.png").read_bytes()).hexdigest()
                            for name in ("diff.base", "diff.external")}
        data["fixture"] = before
        data["launcher_sha256"] = hashlib.sha256((home / "bin/rebased64.exe").read_bytes()).hexdigest()
    return data


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        tree = "--tree" in sys.argv[3:]
        context = "--context" in sys.argv[3:]
        registry = collect(Path(sys.argv[1]).resolve(), Path(folder), "--appearance" in sys.argv[3:], tree, context)
        if tree or context:
            for image in Path(folder).glob("tree-*.png" if tree else "context-*.png"):
                name = image.name if tree else Path(sys.argv[2]).stem + image.name.removeprefix("context")
                Path(sys.argv[2]).with_name(name).write_bytes(image.read_bytes())
    print({key: len(val) if isinstance(val, (list, dict)) else val for key, val in registry.items()})
    Path(sys.argv[2]).write_text(json.dumps(registry, ensure_ascii=False, indent=2) + "\n", encoding="utf-8",
                               newline="\n" if context else None)
