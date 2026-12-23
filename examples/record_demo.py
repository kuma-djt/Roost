"""Makes examples/demo.jsonl: three minutes of made-up aircraft, boats and drones, recorded by Pidgin.

Every position, name and ID is invented, in open ocean, with IDs outside the ranges given to real
ones. The feeds are written in their public formats (readsb aircraft.json, AIVDM, MAVLink 2) and
turned into records by Pidgin's own pidgin-adapt, so the file has exactly what Pidgin gives. Run
from the repo root:

  python3 examples/record_demo.py path/to/pidgin-adapt
"""

import json
import math
import pathlib
import struct
import subprocess
import sys
import tempfile

START = 1797379200  # 2026-12-15T16:00:00Z
NODE = (10.0, -30.0)
REGISTRY = pathlib.Path("examples/registry.fictional.json").resolve()
OUT = pathlib.Path("examples/demo.jsonl")

# id, name, km east, km north, course, km/h, height m, seconds between reports, last report
AIRCRAFT = [
    ("~000001", "RUR123", -11.5, 8.6, 87, 742, 10870, 10, 180),
    ("~000002", "RUR208", 7.2, 13.4, 196, 611, 8230, 10, 180),
    ("~000003", "TRAIN5", 2.6, 6.3, 140, 203, 1220, 10, 180),
    ("~000004", "SYL44", 13.8, -4.1, 301, 455, None, 10, 180),
]
BOATS = [
    (999000001, "HARBOUR TUG", -3.9, -3.4, 271, 12, None, 30, 180),
    (999000002, "GREY HERON", -7.8, -6.1, 318, 21, None, 30, 180),
    (999000003, "PILOT 2", 4.4, -3.1, 45, 31, None, 30, 180),
    (999000004, "LADY ANNE", -13.6, -1.2, 92, 18, None, 30, 30),
]
DRONES = [(1, "", 1.9, 1.8, 220, 46, 118, 10, 180), (2, "", -2.2, 3.6, 10, 38, 96, 10, 180)]


def at(row, t):
    """Where a mover is `t` seconds in, on a flat patch of sea: near enough over a few km."""
    _, _, east, north, course, kmh, *_ = row
    far = kmh * t / 3600
    east += far * math.sin(math.radians(course))
    north += far * math.cos(math.radians(course))
    return NODE[0] + north / 111.2, NODE[1] + east / (111.2 * math.cos(math.radians(NODE[0])))


def due(rows, t):
    return [r for r in rows if t % r[7] == 0 and t <= r[8]]


def adsb(t):
    aircraft = []
    for r in due(AIRCRAFT, t):
        lat, lon = at(r, t)
        a = {"hex": r[0], "flight": f"{r[1]:<8}", "gs": round(r[5] / 1.852, 1), "track": r[4]}
        a |= {"lat": round(lat, 6), "lon": round(lon, 6), "seen_pos": 0.4, "seen": 0.2}
        if r[6] is not None:
            a["alt_geom"] = round(r[6] / 0.3048 / 25) * 25
        aircraft.append(a)
    return [json.dumps({"now": START + t, "messages": t, "aircraft": aircraft}).encode()] if aircraft else []


def nmea(fields):
    """One AIVDM message from (value, bits) fields; text is six-bit ASCII. Splits at 60 characters."""
    bits = ""
    for value, size in fields:
        if isinstance(value, str):
            bits += "".join(f"{ord(c) % 64:06b}" for c in value.ljust(size // 6, "@"))
        else:
            bits += f"{value % (1 << size):0{size}b}"
    fill = -len(bits) % 6
    bits += "0" * fill
    codes = [int(bits[i : i + 6], 2) for i in range(0, len(bits), 6)]
    chars = "".join(chr(c + 48 if c < 40 else c + 56) for c in codes)
    parts = [chars[i : i + 60] for i in range(0, len(chars), 60)]
    out = b""
    for i, part in enumerate(parts, 1):
        seq = 1 if len(parts) > 1 else ""
        line = f"AIVDM,{len(parts)},{i},{seq},A,{part},{fill if i == len(parts) else 0}"
        check = 0
        for c in line.encode():
            check ^= c
        out += f"!{line}*{check:02X}\r\n".encode()
    return out


def ais(t):
    out = []
    for r in due(BOATS, t):
        lat, lon = at(r, t)
        knots = round(r[5] / 1.852 * 10)
        out.append(nmea([(1, 6), (0, 2), (r[0], 30), (0, 4), (0, 8), (knots, 10), (1, 1), (round(lon * 600000), 28),
                         (round(lat * 600000), 27), (r[4] * 10, 12), (r[4], 9), (t % 60, 6), (0, 2), (0, 3), (0, 1),
                         (0, 19)]))
        if t == 0:
            out.append(nmea([(5, 6), (0, 2), (r[0], 30), (0, 2), (0, 30), ("", 42), (r[1], 120), (0, 8), (0, 9),
                             (0, 9), (0, 6), (0, 6), (1, 4), (0, 4), (0, 5), (24, 5), (60, 6), (0, 8), ("", 120),
                             (0, 1), (0, 1)]))
    if t == 60:
        out.append(out[0].replace(b"*", b"0*") if out else b"")  # a garbled sentence, for Pidgin to reject
    return out


def frame(system, seq, message, crc_extra, payload):
    payload = payload.rstrip(b"\0") or b"\0"
    body = struct.pack("<BBBBBB", len(payload), 0, 0, seq % 256, system, 1) + message.to_bytes(3, "little") + payload
    crc = 0xFFFF
    for byte in body + bytes([crc_extra]):
        x = (byte ^ crc) & 0xFF
        x = (x ^ (x << 4)) & 0xFF
        crc = (crc >> 8) ^ (x << 8) ^ (x << 3) ^ (x >> 4)
    return b"\xfd" + body + struct.pack("<H", crc)


def mavlink(t):
    out = []
    for r in due(DRONES, t):
        lat, lon = at(r, t)
        speed = r[5] / 3.6 * 100
        north, east = (round(speed * f(math.radians(r[4]))) for f in (math.cos, math.sin))
        out.append(frame(r[0], t, 33, 104, struct.pack("<IiiiihhhH", t * 1000, round(lat * 1e7), round(lon * 1e7),
                                                       r[6] * 1000, r[6] * 1000, north, east, 0, r[4] * 100)))
    return out


def main():
    adapt = pathlib.Path(sys.argv[1]).resolve()
    lines = []
    for t in range(0, 181, 10):
        for adapter, units in (("adsb", adsb(t)), ("ais", ais(t)), ("mavlink", mavlink(t))):
            if not units:
                continue
            with tempfile.TemporaryDirectory() as folder:
                context = {"received_at": {"s": START + t, "ns": 500000000},
                           "marking": {"scheme": "RURITANIA", "level": "OPEN", "rel_to": ["RUR"]}}
                pathlib.Path(folder, "context.json").write_text(json.dumps(context))
                feed = pathlib.Path(folder, adapter)
                feed.mkdir()
                for i, unit in enumerate(units):
                    (feed / f"{t:03}-{i:02}").write_bytes(unit)
                run = [adapt, "--adapter", adapter, "--registry", REGISTRY, "--context", "context.json", adapter]
                lines.append(subprocess.run(run, cwd=folder, check=True, capture_output=True, text=True).stdout)
    OUT.write_text("".join(lines))


if __name__ == "__main__":
    main()
