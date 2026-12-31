import re
import sys
from pathlib import Path

PARTNERS = {
    "BetweenData": "flow_common.slang:Between",
    "BoardRecord": "Board",
    "Book": "PageBook",
    "BurstRecord": "Burst",
    "ClusterRecord": "Cluster",
    "DecalRecord": "Decal",
    "EffectRecord": "screen_effect.slang:EffectRecord",
    "EmitterRecord": "Emitter",
    "FrameData": "Frame",
    "Head": "PageHead",
    "HeadRecord": "ParticleHead",
    "InteriorData": "Interior",
    "KindRecord": "ParticleKind",
    "LampRecord": "Light",
    "LampShadow": "LampMap",
    "LineRecord": "line_vertex.slang:Line",
    "Mark": "sheet_draw.slang:Mark",
    "MaterialRecord": "Material",
    "PathData": "Paths",
    "PresserRecord": "Presser",
    "PrintRecord": "Footprint",
    "PushData": "Push",
    "Quad": "quad_common.slang:Quad",
    "QuadPush": "quad_common.slang:QuadPush",
    "RutsRecord": "Ruts",
    "ShiftPush": "shift.slang:ShiftPush",
    "ShroudRecord": "Shroud",
    "SlotRecord": "TrampleSlot",
    "SmokeRecord": "SmokeBox",
    "SourceRecord": "SmokeSource",
    "SplashRecord": "Splash",
    "SpotRecord": "GlowSpot",
    "SpritesRecord": "Sprites",
    "StirrerRecord": "Stirrer",
    "TrackData": "Tracks",
    "WorldSprite": "Sprite",
}
RUST = {
    "u32": "u", "i32": "u", "f32": "f", "u64": "uu", "Vec2": "ff", "IVec2": "uu", "Vec3": "fff", "Vec4": "ffff",
    "Quat": "ffff", "Mat4": "f" * 16, "[u8; 4]": "u", "[u16; 2]": "u", "[u16; 4]": "uu",
    "[i16; 4]": "uu",
}
SLANG = {"uint": "u", "int": "u", "float": "f", "half2": "u", "uint64_t": "uu"}
INLINE = {"StudioData"}
GROUPS = {
    ("FrameData", "studio"): "studiosky",
    ("RasterHead", "addresses"): "clusters",
    ("InstanceRecord", "transform"): "rows",
    ("MaterialRecord", "textures"): "albedo",
}
SPARE = re.compile(r"spare|padding|unused|^_", re.I)


class Unknown(Exception):
    pass


def number(text, constants, seen=()):
    text = re.sub(r"\b(?:as \w+|usize|u32)\b", "", text).strip()

    def value(match):
        name = match.group()
        if name in seen or name not in constants:
            raise Unknown(f"no number for {name}")
        return str(number(constants[name], constants, (*seen, name)))

    text = re.sub(r"\b[A-Za-z_]\w*\b", value, re.sub(r"(?<=\d)_(?=\d)", "", text))
    if not re.fullmatch(r"[\d\s()+*/<>-]+", text):
        raise Unknown(f"no number in {text!r}")
    return int(eval(text.replace("/", "//")))


def split_array(kind):
    depth = 0
    for index in range(len(kind) - 1, 0, -1):
        depth += {"]": 1, "[": -1}.get(kind[index], 0)
        if kind[index] == ";" and depth == 1:
            return kind[1:index].strip(), kind[index + 1 : -1]
    raise Unknown(f"no array in {kind}")


def rust_words(kind, structs, constants):
    if kind in RUST:
        return RUST[kind]
    if kind.startswith("["):
        inner, count = split_array(kind)
        return rust_words(inner, structs, constants) * number(count, constants)
    if kind in structs:
        return "".join(rust_words(field, structs, constants) for _, field in structs[kind])
    raise Unknown(f"no size for {kind}")


def slang_words(kind, structs, constants):
    array = re.fullmatch(r"(.*?)\[([^\]]*)\](.*)", kind)
    if array:
        return slang_words(array[1] + array[3], structs, constants) * number(array[2], constants)
    if kind.endswith("*"):
        return "uu"
    vector = re.fullmatch(r"(uint|int|float)([234])", kind)
    if vector:
        return SLANG[vector[1]] * int(vector[2])
    if kind in SLANG:
        return SLANG[kind]
    if kind in structs:
        return "".join(slang_words(field, structs, constants) for _, field in structs[kind])
    raise Unknown(f"no size for {kind}")


def read_rust(folder):
    structs, constants, shared = {}, {}, []
    for path in sorted(Path(folder).rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        constants.update(re.findall(r"\bconst (\w+): (?:usize|u32) = ([^;]+);", text))
        pattern = r"#\[repr\(C[^\]]*\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([a-z]+\))? )?struct (\w+) \{(.*?)\n\}"
        for name, body in re.findall(pattern, text, re.S):
            fields = re.findall(r"^\s*(?:pub(?:\([a-z]+\))? )?(\w+): (.+?),?$", body, re.M)
            structs[name] = fields
            shared.append(name)
    return structs, constants, shared


def read_slang(folder):
    structs, constants = {}, {}
    for path in sorted(Path(folder).glob("*.slang")):
        text = path.read_text(encoding="utf-8")
        constants.update(re.findall(r"\bstatic const u?int (\w+) = ([^;]+);", text))
        for name, body in re.findall(r"^(?:public )?struct (\w+) \{(.*?)^\}", text, re.M | re.S):
            fields = re.findall(r"^    (\w+\s?\*?) ?(\w+)((?:\[[^\]]*\])*);", body, re.M)
            fields = [(field, kind.replace(" ", "") + array) for kind, field, array in fields]
            structs[f"{path.name}:{name}"] = fields
            if path.name == "common.slang":
                structs[name] = fields
    return structs, constants


def places(fields, words):
    at, found = 0, {}
    for name, kind in fields:
        size = len(words(kind))
        found[at] = name.replace("_", "").lower()
        at += size
    return found


def compare(name, partner, rust, slang):
    ours = "".join(rust_words(kind, *rust) for _, kind in rust[0][name])
    theirs = "".join(slang_words(kind, *slang) for _, kind in slang[0][partner])
    left = places(rust[0][name], lambda kind: rust_words(kind, *rust))
    right = places(slang[0][partner], lambda kind: slang_words(kind, *slang))
    tail = slang[0][partner][-1][1]
    is_head = tail.endswith("]") and len(ours) == len(theirs) - len(slang_words(tail, *slang))
    if len(ours) != len(theirs) and not is_head:
        yield f"{len(ours) * 4} bytes in Rust, {len(theirs) * 4} in Slang"
    for at in range(min(len(ours), len(theirs))):
        if ours[at] != theirs[at]:
            near = [max(place for place in side if place <= at) for side in (left, right)]
            yield f"byte {at * 4}: {left[near[0]]} and {right[near[1]]} differ in type"
            return
    for at in sorted(left.keys() & right.keys()):
        one, other = left[at], right[at]
        if one != other and GROUPS.get((name, one)) != other and not (SPARE.search(one) and SPARE.search(other)):
            yield f"byte {at * 4}: {one} in Rust, {other} in Slang"


def main(source, shaders):
    structs, constants, shared = read_rust(source)
    rust, slang = (structs, constants), read_slang(shaders)
    wrong = []
    for name in shared:
        if name in INLINE:
            continue
        partner = PARTNERS.get(name, name)
        if partner not in slang[0]:
            wrong.append(f"error: {name} has no partner in {shaders}, name it in tools/lib/layouts.py")
            continue
        try:
            wrong.extend(f"error: {name}: {text}" for text in compare(name, partner, rust, slang))
        except Unknown as problem:
            wrong.append(f"error: {name}: {problem}")
    print(*wrong, sep="\n")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
