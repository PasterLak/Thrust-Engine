import re
import sys
from pathlib import Path

UNSAFE = re.compile(r"\bunsafe\s*(\{|fn\b|impl\b|extern\b|trait\b)|#\[unsafe\(")


def rows(register):
    for line in register.read_text(encoding="utf-8").splitlines():
        if line.startswith("| `thrust-"):
            yield line.split("|")[1]


def named(crates, name, words):
    return any(f"`{name}`" in row and any(re.search(rf"\b{re.escape(word)}\b", row) for word in words) for row in crates)


def main(root, register):
    known = list(rows(Path(register)))
    whole = {match for row in known for match in re.findall(r"^ `([a-z-]+)` $", row)}
    wrong = []
    for path in sorted(Path(root).glob("*/*/**/*.rs")):
        crate, kind, *inner = path.relative_to(root).parts
        if (kind == "src" and crate in whole) or not UNSAFE.search(path.read_text(encoding="utf-8")):
            continue
        words = [part.removesuffix(".rs") for part in inner]
        words = [word for word in words if word not in ("main", "lib", "support")]
        words += [word.replace("_", " ") for word in words]
        words += [word.removesuffix("s") for word in words]
        if not named(known, crate, words):
            wrong.append(f"error: {path} has unsafe code and no row in {register}")
    print(*wrong, sep="\n")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
