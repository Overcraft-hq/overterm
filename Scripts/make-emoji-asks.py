#!/usr/bin/env python3
"""Writes desktop/crates/fonts/files/OvertermEmoji.ttf, a font of our own with
no emoji in it: a blank, an empty "m", and a weight no other font has, by which
an emoji on Linux is looked for in the system's fonts of colours first
(docs/rust.md, Emoji on Linux). Run again only to change it, and then the hash
in desktop/crates/fonts/tests/files.rs."""

import struct
from pathlib import Path

FAMILY = "Overterm Emoji"
WEIGHT = 1
EM, ASCENT, DESCENT, WIDTH = 1000, 800, 200, 600
OUT = Path(__file__).parent.parent / "desktop/crates/fonts/files/OvertermEmoji.ttf"


def pack(form, *values):
    return struct.pack(">" + form, *values)


def padded(data):
    return data + b"\0" * (-len(data) % 4)


def checksum(data):
    data = padded(data)
    return sum(struct.unpack(f">{len(data) // 4}I", data)) & 0xFFFFFFFF


def characters():
    # The blank and the "m", then the end every such table has.
    ends = pack("3H", 0x20, 0x6D, 0xFFFF)
    starts = pack("3H", 0x20, 0x6D, 0xFFFF)
    steps = pack("3H", (1 - 0x20) & 0xFFFF, (2 - 0x6D) & 0xFFFF, 1)
    body = pack("4H", 6, 4, 1, 2) + ends + pack("H", 0) + starts + steps + bytes(6)
    table = pack("3H", 4, len(body) + 6, 0) + body
    return pack("HHHHI", 0, 1, 3, 1, 12) + table


def names():
    named = {1: FAMILY, 2: "Regular", 3: FAMILY, 4: FAMILY, 5: "Version 1.0"}
    named[6] = FAMILY.replace(" ", "")
    records = text = b""
    for which, name in named.items():
        name = name.encode("utf-16-be")
        records += pack("6H", 3, 1, 0x409, which, len(name), len(text))
        text += name
    return pack("3H", 0, len(named), 6 + len(records)) + records + text


def tables():
    # For what no character asks for: a speck, as a font needs an outline.
    speck = pack("5h", 1, 0, 0, 1, 1) + pack("2H", 2, 0) + bytes([1, 1, 1])
    speck = padded(speck + pack("6h", 0, 1, 0, 0, 0, 1))
    return {
        "OS/2": pack("H4H", 4, WIDTH, WEIGHT, 5, 0)
        + bytes(22 + 10 + 16)
        + b"OVTM"
        + pack("3H", 0x40, 0x20, 0x6D)
        + pack("3h2H", ASCENT, -DESCENT, 0, ASCENT, DESCENT)
        + pack("2I", 1, 0)
        + pack("2h3H", 500, 700, 0, 0x20, 0),
        "cmap": characters(),
        "glyf": speck,
        "head": pack("4I2H2q4h2H3h", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, EM, 0, 0, 0, 0, 1, 1, 0, 8, 2, 0, 0),
        "hhea": pack("I3hH11hH", 0x10000, ASCENT, -DESCENT, 0, WIDTH, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 1),
        "hmtx": pack("Hh2h", WIDTH, 0, 0, 0),
        "loca": pack("4H", 0, len(speck) // 2, len(speck) // 2, len(speck) // 2),
        "maxp": pack("I14H", 0x10000, 3, 3, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0),
        "name": names(),
        "post": pack("I2h5I", 0x30000, 0, 0, 0, 1, 0, 0, 0)[:16] + bytes(16),
    }


def font(tables):
    start = 12 + 16 * len(tables)
    index = body = b""
    for tag, data in sorted(tables.items()):
        index += tag.encode() + pack("3I", checksum(data), start + len(body), len(data))
        body += padded(data)
    return pack("I4H", 0x10000, len(tables), 128, 3, 16 * len(tables) - 128) + index + body


made = tables()
whole = 0xB1B0AFBA - checksum(font(made))
made["head"] = made["head"][:8] + pack("I", whole & 0xFFFFFFFF) + made["head"][12:]
OUT.write_bytes(font(made))
print(f"{OUT.name}: {OUT.stat().st_size} bytes")
