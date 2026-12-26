import gzip
import json
import re
import struct
import sys
import tarfile
import zipfile
from pathlib import Path

import icon

MOMENT = 1577836800
DENSITIES = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
SIDES = [16, 24, 32, 48, 64, 128, 256]
ICON, GROUP, VERSION = 3, 14, 16


def numbers(version):
    parts = re.match(r"(\d+)(?:\.(\d+))?(?:\.(\d+))?", version)
    if not parts:
        raise SystemExit(f"error: version {version} must look like 1.2.3")
    return [int(part or 0) for part in parts.groups()]


def target(package, program):
    data = json.load(sys.stdin)
    found = [entry for entry in data["packages"] if entry["name"] == package]
    if not found:
        raise SystemExit(f"error: no package named {package}")
    for kind in ("bin", "example"):
        for entry in found[0]["targets"]:
            if entry["name"] == program and kind in entry["kind"] and "bin" in entry["crate_types"]:
                print(kind, found[0]["version"], data["target_directory"])
                return
    raise SystemExit(f"error: {package} has no program named {program}")


def aligned(data):
    return data + bytes(-len(data) % 4)


def resource(kind, name, data):
    head = struct.pack("<HHHHIHHII", 0xFFFF, kind, 0xFFFF, name, 0, 0x30, 0x409 if kind else 0, 0, 0)
    return aligned(struct.pack("<II", len(data), 32) + head + data)


def block(name, value=b"", text=False, children=()):
    head = aligned(bytes(6) + name.encode("utf-16-le") + b"\0\0")[6:]
    body = head + value
    for child in children:
        body = aligned(bytes(6) + body)[6:] + child
    length = len(value) // 2 if text else len(value)
    return struct.pack("<HHH", len(body) + 6, length, int(text)) + body


def version_block(title, version, program):
    major, minor, patch = numbers(version)
    high, low = major << 16 | minor, patch << 16
    fixed = struct.pack("<13I", 0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0)
    texts = {
        "FileDescription": title,
        "FileVersion": version,
        "InternalName": program,
        "OriginalFilename": f"{program}.exe",
        "ProductName": title,
        "ProductVersion": version,
    }
    lines = [block(name, f"{text}\0".encode("utf-16-le"), True) for name, text in texts.items()]
    table = block("StringFileInfo", children=[block("040904b0", children=lines)])
    words = block("VarFileInfo", children=[block("Translation", struct.pack("<HH", 0x409, 1200))])
    return block("VS_VERSION_INFO", fixed, children=[table, words])


def windows(picture, title, version, program, output):
    images = icon.sizes(picture, SIDES)
    file = resource(0, 0, b"").replace(b"\x30\0", b"\0\0")
    group = struct.pack("<HHH", 0, 1, len(SIDES))
    for number, side in enumerate(SIDES, 1):
        image = images[side]
        file += resource(ICON, number, image)
        group += struct.pack("<BBBBHHIH", side % 256, side % 256, 0, 0, 1, 32, len(image), number)
    file += resource(GROUP, 1, group)
    file += resource(VERSION, 1, version_block(title, version, program))
    Path(output).write_bytes(file)


def linux(picture, output):
    Path(output).write_bytes(icon.sizes(picture, [256])[256])


def android(picture, output):
    images = icon.sizes(picture, DENSITIES.values())
    for name, side in DENSITIES.items():
        folder = Path(output) / f"mipmap-{name}"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "icon.png").write_bytes(images[side])


def archive(folder, output):
    root = Path(folder)
    files = [path for path in sorted(root.rglob("*")) if path.is_file()]
    if output.endswith(".zip"):
        with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as package:
            for path in files:
                entry = zipfile.ZipInfo(path.relative_to(root.parent).as_posix(), (2020, 1, 1, 0, 0, 0))
                entry.compress_type = zipfile.ZIP_DEFLATED
                entry.external_attr = 0o644 << 16
                with path.open("rb") as source, package.open(entry, "w", force_zip64=True) as sink:
                    while part := source.read(1 << 20):
                        sink.write(part)
        return
    with open(output, "wb") as raw, gzip.GzipFile("", "wb", 9, raw, MOMENT) as packed:
        with tarfile.open(fileobj=packed, mode="w") as package:
            for path in files:
                entry = package.gettarinfo(path, path.relative_to(root.parent).as_posix())
                entry.uid = entry.gid = 0
                entry.uname = entry.gname = ""
                entry.mtime = MOMENT
                entry.mode = 0o755 if entry.mode & 0o100 else 0o644
                with path.open("rb") as source:
                    package.addfile(entry, source)


def code(version):
    major, minor, patch = numbers(version)
    if minor > 999 or patch > 999 or major > 2000:
        raise SystemExit(f"error: version {version} is too large for Android")
    print(max(major * 1000000 + minor * 1000 + patch, 1))


def label(title):
    text = title.replace("\\", "\\\\").replace("'", "\\'")
    if text[:1] in ("@", "?"):
        text = "\\" + text
    print(text.replace("&", "&amp;").replace("<", "&lt;").replace('"', "&quot;"))


ACTIONS = {
    "target": target,
    "windows": windows,
    "linux": linux,
    "android": android,
    "archive": archive,
    "code": code,
    "label": label,
}
ACTIONS[sys.argv[1]](*sys.argv[2:])
