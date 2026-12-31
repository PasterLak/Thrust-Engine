import shutil
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

LIMIT = 1.0


def drawn(cache, work):
    since = (work / "start").stat().st_mtime
    for path in sorted(cache.rglob("*.png")):
        if work not in path.parents and path.stat().st_mtime >= since:
            yield path


def apart(one, other):
    with Image.open(one) as left, Image.open(other) as right:
        if left.size != right.size:
            return 255.0
        found = ImageChops.difference(left.convert("RGB"), right.convert("RGB"))
        return sum(ImageStat.Stat(found).mean) / 3


def main(cache, work, keep=None):
    cache, work = Path(cache), Path(work)
    kept = work / "kept"
    same, fresh, changed = 0, 0, []
    for path in drawn(cache, work):
        name = path.relative_to(cache)
        old = kept / name
        if keep:
            old.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, old)
            fresh += 1
        elif not old.exists():
            fresh += 1
        else:
            difference = apart(old, path)
            if difference > LIMIT:
                changed.append(f"changed {name.as_posix()}: mean difference {difference:.2f} of 255")
            else:
                same += 1
    print(*changed, sep="\n", end="\n" if changed else "")
    print(f"kept {fresh} pictures" if keep else f"same {same}, changed {len(changed)}, without a kept picture {fresh}")
    return 1 if changed else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
