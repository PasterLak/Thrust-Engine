import json
import sys
from collections import defaultdict
from pathlib import Path

NAMES = ("licen", "copying", "notice", "copyright", "unlicense")


def used(data, name):
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    packages = {package["id"]: package for package in data["packages"]}
    members = set(data["workspace_members"])
    first = next((key for key in members if packages[key]["name"] == name), None)
    if first is None:
        raise SystemExit(f"error: no package named {name}")
    seen, waiting = {first}, [first]
    while waiting:
        node = waiting.pop()
        for dependency in nodes[node]["deps"]:
            kinds = {kind["kind"] for kind in dependency["dep_kinds"]}
            wanted = None in kinds or (node == first and "dev" in kinds)
            if wanted and dependency["pkg"] not in seen:
                seen.add(dependency["pkg"])
                waiting.append(dependency["pkg"])
    return sorted((packages[key] for key in seen if packages[key]["source"]), key=lambda found: found["name"])


def texts(package):
    folder = Path(package["manifest_path"]).parent
    files = [path for path in folder.iterdir() if path.is_file() and path.name.lower().startswith(NAMES)]
    return [path.read_text(encoding="utf-8", errors="replace").strip() for path in sorted(files)]


def main(name, engine, output):
    packages = used(json.load(sys.stdin), name)
    lines = ["This program contains the software listed here, each part under its own licence.", ""]
    sharing = defaultdict(list)
    sharing[Path(engine).read_text(encoding="utf-8").strip()].append("ThrustEngine")
    for package in packages:
        label = f"{package['name']} {package['version']}"
        home = package["repository"] or f"https://crates.io/crates/{package['name']}"
        found = texts(package)
        remark = "" if found else ", published without a licence text"
        lines.append(f"{label}: {package['license'] or 'see its text'}, source {home}{remark}")
        for text in found:
            sharing[text].append(label)
    for text, labels in sharing.items():
        lines += ["", "=" * 80, ", ".join(labels), "", text]
    Path(output).write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main(*sys.argv[1:])
