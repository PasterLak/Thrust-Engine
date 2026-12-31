import re
import sys
from pathlib import Path

ALLOWED = 0.05
MACHINE = "machine"
DRIFT = 0.25
ROOM = 1024


def machine():
    if sys.platform == "win32":
        import winreg

        path = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, path) as key:
            name = winreg.QueryValueEx(key, "ProcessorNameString")[0]
    else:
        lines = Path("/proc/cpuinfo")
        text = lines.read_text() if lines.exists() else ""
        found = re.search(r"model name\s*: (.*)", text)
        name = found[1] if found else "unknown"
    name = re.sub(r"\((R|TM)\)|CPU|@.*", " ", name)
    return re.sub(r"[^a-z0-9]+", "-", f"{name} {sys.platform}".lower()).strip("-")


def rounds(paths):
    found = {}
    for path in paths:
        for line in Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
            if line.startswith("bench\t"):
                name, *numbers = line.split("\t")[1:]
                found.setdefault(name, []).append([float(number) for number in numbers])
    return found


def summed(taken):
    times = sorted(row[0] for row in taken)
    noise = (times[1] - times[0]) / times[0] if len(times) > 1 else 0.0
    return [times[0], noise, min(row[1] for row in taken), max(row[2] for row in taken)]


def read(path):
    if not path.exists():
        return {}
    rows = (line.split("\t") for line in path.read_text(encoding="utf-8").splitlines()[1:])
    return {row[0]: [float(value) for value in row[1:]] for row in rows}


def write(path, costs):
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = ["name\tnanoseconds\tnoise\tallocations\tbytes"]
    for name, (time, noise, made, size) in sorted(costs.items()):
        lines.append(f"{name}\t{time:.1f}\t{noise:.3f}\t{made:.2f}\t{size:.0f}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def time_of(nanoseconds):
    for unit, size in (("ms", 1e6), ("us", 1e3)):
        if nanoseconds >= size:
            return f"{nanoseconds / size:.2f} {unit}"
    return f"{nanoseconds:.1f} ns"


def worse(old, new):
    faults = []
    if new[0] > old[0] * (1 + ALLOWED + min(old[1] + new[1], 0.25)):
        faults.append("time")
    if new[2] > old[2] * 1.02 + 0.01:
        faults.append(f"allocations {old[2]:g} -> {new[2]:g}")
    if new[3] > old[3] * 1.02 + ROOM:
        faults.append(f"memory {old[3] / 1024:.0f} -> {new[3] / 1024:.0f} KB")
    return faults


def main():
    mode, folder, *paths = sys.argv[1:]
    path = Path(folder) / f"{machine()}.tsv"
    costs = {name: summed(taken) for name, taken in rounds(paths).items()}
    if not costs:
        sys.exit("no benchmark was run")
    old = read(path)
    pace = costs[MACHINE][0] / old[MACHINE][0] if MACHINE in costs and MACHINE in old else 1.0
    pace = min(max(pace, 1 - DRIFT), 1 + DRIFT)
    if mode == "keep":
        steady = {name: [new[0] / pace, *new[1:]] for name, new in costs.items()}
        write(path, old | steady | {name: old[name] for name in (MACHINE,) if name in old})
        print(f"kept {len(costs)} benchmarks in {path.as_posix()}")
        return
    costs.pop(MACHINE, None)
    costs = {name: [new[0] / pace, *new[1:]] for name, new in costs.items()}
    slower = 0
    for name, new in sorted(costs.items()):
        if name not in old:
            if mode != "suspects":
                print(f"new    {name}: {time_of(new[0])}, {new[2]:g} allocations, {new[3] / 1024:.0f} KB")
            continue
        faults = worse(old[name], new)
        slower += bool(faults)
        change = f"{time_of(old[name][0])} -> {time_of(new[0])}, {new[0] / old[name][0] - 1:+.0%}"
        if faults:
            print(f"WORSE  {name}: {change}, by {', '.join(faults)}")
        elif mode != "suspects" and new[0] < old[name][0] * (1 - ALLOWED - new[1] - old[name][1]):
            print(f"better {name}: {change}")
        elif mode == "all":
            print(f"same   {name}: {change}, {new[2]:g} allocations, {new[3] / 1024:.0f} KB")
    if mode != "suspects":
        print(f"{len(costs)} benchmarks, {slower} worse, the machine runs at {1 / pace:.0%} of its kept speed")
    sys.exit(slower > 0)


main()
