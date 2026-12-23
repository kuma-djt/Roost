"""Looks at Roost's page in a real Chromium the size of the Raspberry Pi's touch screen, and checks
that it never shows old data as live: when Roost freezes, when a track fades, and when there is no
street map. Run from the repo root:

  python3 ci/page_check.py path/to/roost [path/to/chromium]
"""

import copy
import json
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from speed import Browser, demo, end, start, step, tidily

PORT = 7881

PAGE = """
const text = (id) => document.getElementById(id).textContent;
const shown = (id) => !document.getElementById(id).hidden;
const middle = (node) => { const r = node.getBoundingClientRect(); return [(r.left + r.right) / 2, (r.top + r.bottom) / 2]; };
const tracks = () => [...document.querySelectorAll('#map .track')];
// What a finger would touch at each track that is on the map.
const covered = () => {
  const map = document.getElementById('map').getBoundingClientRect();
  return tracks().map((t) => [t, ...middle(t.querySelector('.sym'))])
    .filter(([, x, y]) => x > map.left && x < map.right && y > map.top && y < map.bottom)
    .filter(([, x, y]) => !document.elementFromPoint(x, y)?.closest('.track')).length;
};
const live = () => tracks().filter((t) => !t.classList.contains('quiet')).length;
const until = async (ready) => { while (!ready()) await new Promise((done) => setTimeout(done, 50)); };
"""


def feed():
    """The demo's four aircraft, heard now, and one more heard ten minutes ago, 500 km north."""
    report = json.loads(next(l for l in open("examples/demo.jsonl") if json.loads(l)["adapter"] == "adsb"))
    old = copy.deepcopy(report["outcomes"][0])
    old["envelope"]["identity"] |= {"entity_id": "adsb:~00000f", "crosswalk": [{"system": "adsb", "native_id": "~00000f"}]}
    old["envelope"]["space"]["position"]["lat_deg"] += 4.5
    now = int(time.time())
    for outcome, at in [*((o, now) for o in report["outcomes"]), (old, now - 600)]:
        outcome["envelope"]["time"] = {k: {"s": at, "ns": 0} for k in ("observed_at", "received_at")}
    report["outcomes"].insert(0, old)  # heard first, as it would be
    return json.dumps(report).encode() + b"\n"


def main():
    program = sys.argv[2] if len(sys.argv) > 2 else shutil.which("google-chrome") or shutil.which("chromium")
    if not program:
        sys.exit("No Chromium found. Give its path.")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as made:
        folder = pathlib.Path(made)
        os.mkfifo(folder / "feed")
        (folder / "roost.json").write_text(json.dumps(
            {"roost": 1, "show": "all", "center": "middle", "range_km": "fit", "fade_after_s": 120}))
        step("opening the page")
        roost = start([pathlib.Path(sys.argv[1]).resolve(), "--registry", demo.REGISTRY, "--settings", folder / "roost.json",
                       "--maps", folder / "none", "--port", PORT, "--live", folder / "feed"], stdout=subprocess.PIPE)
        roost.stdout.readline()  # it says where to look once it is listening
        browser = Browser(program, folder, window=False, slow=1)

        def check(what, script, expected):
            step(what, 20)
            got = browser.run(f"(async () => {{ {script} }})()")
            if got != expected:
                sys.exit(f"FAILED: {what}.\n  expected {expected!r}\n  got      {got!r}")
            print(f"ok: {what}")

        with open(folder / "feed", "wb", buffering=0) as pipe:
            pipe.write(feed())
            browser.call("Emulation.setDeviceMetricsOverride", width=800, height=480, deviceScaleFactor=1, mobile=False)
            browser.call("Page.navigate", url=f"http://127.0.0.1:{PORT}")
            browser.run("new Promise((done) => document.readyState === 'complete' ? done() : addEventListener('load', done))")
            browser.run(PAGE)
            check("the page says there is no street map, and hides no track with it",
                  "await until(() => shown('map-notes') && tracks().length); return [live(), covered(), text('hearing')]", [4, 0, "Hearing 1 feed"])
            check("a faded track far away is listed and said to be off the map",
                  "return [document.querySelectorAll('#rows tr').length, text('note').includes('1 faded track is off the map.')]",
                  [5, True])
            roost.send_signal(signal.SIGSTOP)
            check("when Roost freezes the page says so, and shows nothing as live",
                  "await until(() => shown('trouble')); return [text('trouble').startsWith('Roost has stopped answering'), live(), text('hearing')]",
                  [True, 0, "Hearing 0 feeds"])
            check("ages go on counting while it is frozen",
                  "const age = () => parseInt(document.querySelector('#rows td:last-child').textContent);"
                  "const before = age(); await until(() => age() > before); return true", True)
            roost.send_signal(signal.SIGCONT)
            check("when Roost answers again the tracks are live again",
                  "await until(() => !shown('trouble')); return [live(), text('hearing')]", [4, "Hearing 1 feed"])
        end(browser.process)
        end(roost)


tidily(main)
