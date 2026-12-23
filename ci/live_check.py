"""Runs Roost on live feeds from the real pidgin-adapt and checks what its page is told.

The made-up aircraft, boats and drones of examples/record_demo.py are sent over UDP, in the formats
their real sources use, to three running `pidgin-adapt --listen`, each filling a named pipe that
Roost reads. Then one Pidgin is stopped and started again. Run from the repo root:

  python3 ci/live_check.py path/to/roost path/to/pidgin-adapt [--stay]

With --stay it keeps sending until Ctrl-C, to look at the page with.
"""

import json
import os
import pathlib
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

sys.path.insert(0, "examples")
import record_demo as demo

PORT = 7879
UDP = {"adsb": 17901, "ais": 17902, "mavlink": 17903}
running = {}


def start(name, *command, **how):
    running[name] = subprocess.Popen([str(c) for c in command], stderr=subprocess.DEVNULL, **how)


def pidgin(adapt, folder, feed):
    with open(folder / feed, "wb") as pipe:  # opens once Roost is reading it
        start(feed, adapt, "--adapter", feed, "--registry", demo.REGISTRY, "--context", folder / "context.json",
              "--listen", f"udp:127.0.0.1:{UDP[feed]}", stdout=pipe)


def send(out, t, feeds):
    # The demo's own times have every mover report at 0 and at 30 seconds.
    for feed in feeds:
        for unit in getattr(demo, feed)(t):
            out.sendto(unit, ("127.0.0.1", UDP[feed]))


def view():
    with urllib.request.urlopen(f"http://127.0.0.1:{PORT}/api/view", timeout=5) as reply:
        return json.load(reply)


def until(what, true):
    """Wait for the page to be told something, or fail saying what it was told."""
    end = time.monotonic() + 15
    while time.monotonic() < end:
        try:
            seen = view()
            if true(seen):
                print("ok:", what)
                return seen
        except OSError:
            seen = "no answer"
        time.sleep(0.2)
    sys.exit(f"FAILED: {what}\n{json.dumps(seen, indent=1)}")


def stopped(seen):
    return seen["source"]["live"]["stopped"]


def positions(seen):
    return {t["native_id"]: t for t in seen["view"]["tracks"]}


def main():
    roost, adapt = (pathlib.Path(p).resolve() for p in sys.argv[1:3])
    out = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    with tempfile.TemporaryDirectory() as made:
        folder = pathlib.Path(made)
        marking = {"scheme": "RURITANIA", "level": "OPEN", "rel_to": ["RUR"]}
        (folder / "context.json").write_text(json.dumps({"received_at": {"s": 0, "ns": 0}, "marking": marking}))
        pipes = []
        for feed in UDP:
            os.mkfifo(folder / feed)
            pipes += ["--live", folder / feed]
        # What a shell's <(command) gives, from a command that has already ended.
        ended, write = os.pipe()
        os.close(write)
        if "--stay" not in sys.argv:
            pipes += ["--live", f"/dev/fd/{ended}"]
        start("roost", roost, "--registry", demo.REGISTRY, "--settings", folder / "roost.json", "--port", PORT, *pipes,
              pass_fds=[ended])
        for feed in UDP:
            pidgin(adapt, folder, feed)
        until("Roost answers before anything is heard", lambda v: stopped(v) == [])
        time.sleep(0.5)  # for each Pidgin to have its port
        send(out, 0, UDP)
        seen = until("all ten movers are tracks", lambda v: len(v["view"]["tracks"]) == 10 and all(
            t["name"] for t in v["view"]["tracks"] if t["feed"] != "mavlink"))
        for t in seen["view"]["tracks"]:
            assert t["age_s"] <= 15 and not t["quiet"], t
        assert {f["feed"] for f in seen["view"]["feeds"] if f["hearing"]} == set(UDP), seen["view"]["feeds"]

        # The numbers on the page against the ones that were sent, with this node in the middle.
        settings = {"roost": 1, "show": "all", "center": {"lat_deg": demo.NODE[0], "lon_deg": demo.NODE[1]},
                    "range_km": 20, "fade_after_s": 120}
        request = urllib.request.Request(f"http://127.0.0.1:{PORT}/api/settings", json.dumps(settings).encode(),
                                         {"Content-Type": "application/json"}, method="PUT")
        urllib.request.urlopen(request, timeout=5).close()
        tracks = positions(view())
        for native, _, east, north, *_ in demo.AIRCRAFT + demo.BOATS + demo.DRONES:
            sent = (east**2 + north**2) ** 0.5
            got = tracks[str(native)]["range_km"]
            assert abs(got - sent) < sent * 0.01, f"{native}: sent {sent} km out, shown {got}"
        print("ok: every range is within 1% of what was sent")

        running["ais"].terminate()
        running["ais"].wait()
        seen = until("the page is told the boats' Pidgin has gone", lambda v: stopped(v) == ["ais"])
        assert all(t["quiet"] == (t["feed"] == "ais") for t in seen["view"]["tracks"]), seen["view"]["tracks"]
        print("ok: the boats fade at once, and nothing else does")
        if "--stay" in sys.argv:
            input("AIS is stopped. Enter starts it again.")
        pidgin(adapt, folder, "ais")
        time.sleep(0.5)
        before = positions(view())["999000001"]["bearing_deg"]
        send(out, 30, UDP)
        until("a restarted Pidgin is heard, and the boat has moved", lambda v: stopped(v) == []
              and positions(v)["999000001"]["bearing_deg"] != before)
        if "--stay" in sys.argv:
            while True:
                for t in range(0, 181, 10):
                    send(out, t, UDP)
                    time.sleep(10)
        user, system = pathlib.Path(f"/proc/{running['roost'].pid}/stat").read_text().split()[13:15]
        spent = (int(user) + int(system)) / os.sysconf("SC_CLK_TCK")
        assert spent < 1, f"Roost used {spent} s of processor time: it is spinning on a pipe that ended"
        assert view()["source"]["live"]["never_heard"] == [f"/dev/fd/{ended}"]
        print("ok: a pipe that ended is said, and costs nothing to wait on")


try:
    main()
finally:
    for process in running.values():
        process.kill()
