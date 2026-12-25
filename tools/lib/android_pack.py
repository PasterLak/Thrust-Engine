import sys
import zipfile
from pathlib import Path

MOMENT = (2020, 1, 1, 0, 0, 0)


def add(package, name, path):
    entry = zipfile.ZipInfo(name, MOMENT)
    entry.compress_type = zipfile.ZIP_STORED
    package.writestr(entry, Path(path).read_bytes())


def main():
    base, assets, *libraries = sys.argv[1:]
    with zipfile.ZipFile(base, "a") as package:
        for library in libraries:
            abi, path = library.split("=", 1)
            add(package, f"lib/{abi}/{Path(path).name}", path)
        if assets:
            root = Path(assets)
            for path in sorted(root.rglob("*")):
                if path.is_file():
                    add(package, f"assets/{path.relative_to(root).as_posix()}", path)


main()
