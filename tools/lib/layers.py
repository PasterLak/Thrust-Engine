import json
import re
import sys

NAMED_RANKS = {"L2 to L3": 2.5, "L3 to L4": 3.5, "Binaries": 5.0}


def rank_of(cell):
    return float(cell[1:]) if re.fullmatch(r"L\d", cell) else NAMED_RANKS.get(cell)


def layers(text):
    found = {}
    for line in text.splitlines():
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        rank = rank_of(cells[0]) if len(cells) == 2 else None
        if rank is not None:
            found.update({name: rank for name in re.findall(r"`(thrust[a-z-]*)`", cells[1])})
    return found


def main(spec):
    with open(spec, encoding="utf-8") as file:
        text = file.read()
    known = layers(text)
    allowed = set(re.findall(r"`(thrust[a-z-]*) -> (thrust[a-z-]*)`", text))
    wrong = set()
    for package in json.load(sys.stdin)["packages"]:
        name = package["name"]
        if name not in known:
            wrong.add(f"error: {name} is in no layer of {spec}")
            continue
        for dependency in package["dependencies"]:
            other = dependency["name"]
            if dependency["kind"] == "dev" or not other.startswith("thrust") or (name, other) in allowed:
                continue
            if other not in known or known[other] >= known[name]:
                wrong.add(f"error: {name} must not depend on {other}")
    print(*sorted(wrong), sep="\n")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
