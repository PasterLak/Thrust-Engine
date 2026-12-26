import struct
import zlib

SIGNATURE = b"\x89PNG\r\n\x1a\n"


def largest(icon):
    count = struct.unpack_from("<H", icon, 4)[0]
    entries = [struct.unpack_from("<BBBBHHII", icon, 6 + index * 16) for index in range(count)]
    entry = max(entries, key=lambda entry: entry[0] or 256)
    return icon[entry[7] : entry[7] + entry[6]]


def paeth(left, above, corner):
    guess = left + above - corner
    far = [abs(guess - left), abs(guess - above), abs(guess - corner)]
    if far[0] <= far[1] and far[0] <= far[2]:
        return left
    return above if far[1] <= far[2] else corner


def unfilter(raw, side, channels):
    stride = side * channels
    above = bytearray(stride)
    rows = []
    for start in range(0, side * (stride + 1), stride + 1):
        kind = raw[start]
        row = bytearray(raw[start + 1 : start + 1 + stride])
        if kind:
            for at in range(stride):
                left = row[at - channels] if at >= channels else 0
                corner = above[at - channels] if at >= channels else 0
                up = above[at]
                add = (left, up, (left + up) // 2, paeth(left, up, corner) if kind == 4 else 0)[kind - 1]
                row[at] = (row[at] + add) & 255
        rows.append(row)
        above = row
    return rows


def read(path):
    with open(path, "rb") as file:
        data = file.read()
    if not data.startswith(SIGNATURE):
        if data[:4] != b"\0\0\1\0":
            raise SystemExit(f"error: {path} is not a PNG picture")
        data = largest(data)
    width, height, depth, color, _, _, interlaced = struct.unpack_from(">IIBBBBB", data, 16)
    if width != height or width < 256 or depth != 8 or color not in (2, 6) or interlaced:
        raise SystemExit(f"error: {path} must be square, from 256 pixels, with 8 bit RGB or RGBA, not interlaced")
    packed, at = b"", 8
    while at < len(data):
        length, name = struct.unpack_from(">I4s", data, at)
        if name == b"IDAT":
            packed += data[at + 8 : at + 8 + length]
        at += length + 12
    channels = 3 if color == 2 else 4
    rows = unfilter(zlib.decompress(packed), width, channels)
    return [
        [
            (row[at], row[at + 1], row[at + 2], row[at + 3] if channels == 4 else 255)
            for at in range(0, width * channels, channels)
        ]
        for row in rows
    ]


def shrink(rows, side):
    old = len(rows)
    if old <= side:
        return rows
    parts = [(place * old // side, -(-(place + 1) * old // side)) for place in range(side)]
    result = []
    for top, bottom in parts:
        line = []
        for left, right in parts:
            red = green = blue = alpha = 0
            for row in rows[top:bottom]:
                for pixel in row[left:right]:
                    weight = pixel[3]
                    red += pixel[0] * weight
                    green += pixel[1] * weight
                    blue += pixel[2] * weight
                    alpha += weight
            full = max(alpha, 1)
            count = (bottom - top) * (right - left)
            line.append((red // full, green // full, blue // full, alpha // count))
        result.append(line)
    return result


def sizes(path, sides):
    rows = read(path)
    result = {}
    for side in sorted(sides, reverse=True):
        rows = shrink(rows, side)
        result[side] = write(rows)
    return result


def write(rows):
    side = len(rows)
    raw = b"".join(b"\0" + bytes(value for pixel in row for value in pixel) for row in rows)

    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    head = struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)
    return SIGNATURE + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
