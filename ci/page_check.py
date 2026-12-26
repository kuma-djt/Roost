"""Looks at Roost's page in a real Chromium the size of the Raspberry Pi's touch screen, and checks
that it never shows old data as live (when Roost freezes, when a track fades, when there is no street
map), that a press lands while a feed is busy, and that nothing a person needs is cut off or guessed.
Run from the repo root:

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
const at = (css) => middle(document.querySelector(css));
// Whether all of it can be seen: what is on top at its corners is it, or in it.
const whole = (css) => {
  const node = document.querySelector(css);
  const { left, right, top, bottom } = node.getBoundingClientRect();
  return [[left, top], [right, top], [left, bottom], [right, bottom]].every(([x, y]) =>
    node.contains(document.elementFromPoint(x + (x === left ? 6 : -6), y + (y === top ? 6 : -6))));
};
const live = () => tracks().filter((t) => !t.classList.contains('quiet')).length;
const pause = () => new Promise((done) => setTimeout(done, 300));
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
        program_and_feed = [pathlib.Path(sys.argv[1]).resolve(), "--registry", demo.REGISTRY, "--settings", folder / "roost.json",
                            "--maps", folder / "none", "--port", PORT, "--live", folder / "feed"]
        roost = start(program_and_feed, stdout=subprocess.PIPE)
        roost.stdout.readline()  # it says where to look once it is listening
        browser = Browser(program, folder, window=False, slow=1)

        def check(what, script, expected):
            step(what, 20)
            got = browser.run(f"(async () => {{ {script} }})()")
            if got != expected:
                sys.exit(f"FAILED: {what}.\n  expected {expected!r}\n  got      {got!r}")
            print(f"ok: {what}")

        def press(css, pipe):
            """Hold the mouse down on it as long as a person does, while the feed goes on."""
            x, y = browser.run(f"at({json.dumps(css)})")
            for kind in ("mousePressed", "mouseReleased"):
                browser.call("Input.dispatchMouseEvent", type=kind, x=x, y=y, button="left", clickCount=1)
                for _ in range(3 if kind == "mousePressed" else 0):
                    pipe.write(feed())
                    time.sleep(0.15)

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
            check("every track's height is in view beside its name and age",
                  "return ['.height', '#rows .height', '#rows td:last-child'].map(whole)", [True, True, True])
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
            press("#map .track .sym", pipe)
            check("a press on a track lands while its feed is busy",
                  "await until(() => document.querySelector('tr.picked')); return true", True)
            pipe.write(b"not a report\n" * 3 + b"".join(
                json.dumps({"adapter": f"feed {n}", "outcomes": [{"outcome": "rejected"}]}).encode() + b"\n" for n in range(9)))
            check("the reasons for what was rejected open at the top, with their title and Close in view",
                  "await until(() => text('note').includes('12 messages rejected'));"
                  "document.querySelector('#note button').click(); await pause();"
                  "const seen = [whole('#why-title'), whole('#why button')];"
                  "document.querySelector('#why button').click(); return seen", [True, True])
            press("#change", pipe)
            press(".blank[data-key=center]", pipe)
            check("a press on the sentence lands while the feed is busy", "return text('question-text')", "Where is the middle of your map?")
            check("Next question and Cancel are in view beside Show my view",
                  "return ['#show-view', '#next', '#cancel'].map(whole)", [True, True, True])
            check("every choice of every question is in view without scrolling",
                  "const hidden = []; for (const name of ['show', 'range', 'fade', 'center']) {"
                  "document.querySelector(`.blank[data-key=${name}]`).click(); await pause();"
                  "hidden.push(...[...document.querySelectorAll('.choice')].map((c) => `[data-key='${c.dataset.key}'].choice`).filter((c) => !whole(c))); }"
                  "return hidden", [])
            press("[data-key=here]", pipe)
            check("choosing to type a position shows both boxes and how to fill them in",
                  "await pause(); return [whole('[data-key=lat]'), whole('[data-key=lon]'), whole('#typed-help')]", [True, True, True])
            press("[data-key=follow]", pipe)
            check("choosing to follow a track shows which one", "await pause(); return whole('[data-key=track]')", True)
            saved = (folder / "roost.json").read_text()
            press("#cancel", pipe)
            check("Cancel goes back to the view as it was", "await until(() => shown('look')); await pause();"
                  "return document.getElementById('look').classList.contains('unmeasured')", True)
            if (folder / "roost.json").read_text() != saved:
                sys.exit("FAILED: Cancel changed the settings file.")
            press("#change", pipe)
            press(".blank[data-key=center]", pipe)
            press("[data-key=follow]", pipe)
            press("#show-view", pipe)
            check("the track in the middle of the map has no bearing from itself",
                  "await until(() => shown('look')); const cells = [...document.querySelectorAll('#rows tr')].map((r) => r.children[2].textContent);"
                  "return [cells[0], cells.slice(1).every((c) => c.endsWith('°'))]", ["–", True])
            check("range and bearing take the height's place",
                  "return [whole('#rows td.from-here'), getComputedStyle(document.querySelector('#rows .height')).display]", [True, "none"])
        end(roost)

        step("following a track that is not heard")
        (folder / "roost.json").write_text(json.dumps(
            {"roost": 1, "show": "all", "center": {"follow": "ais:000000000"}, "range_km": "fit", "fade_after_s": 120}))
        roost = start(program_and_feed, stdout=subprocess.PIPE)
        roost.stdout.readline()
        with open(folder / "feed", "wb", buffering=0) as pipe:
            pipe.write(feed())
            check("with nothing in the middle of the map, how many tracks are within a distance is not made up",
                  "await until(() => !shown('trouble') && text('map').includes('has no middle'));"
                  "document.getElementById('change').click(); document.querySelector('.blank[data-key=range]').click();"
                  "return [...document.querySelectorAll('[data-key^=km] span')].map((s) => s.textContent)", ["not known"] * 3)
        end(browser.process)
        end(roost)

tidily(main)
