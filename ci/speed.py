"""Times each step from a feed message reaching Pidgin to it showing on Roost's page.

Made-up aircraft are sent over UDP once a second, as readsb does, to a real `pidgin-adapt --listen`
that fills Roost's pipe. A real Chromium shows the page. One extra aircraft jumps now and then, and
the test times how long each jump takes to arrive. Nothing leaves this machine. Run from the repo
root, with release builds:

  python3 ci/speed.py path/to/roost path/to/pidgin-adapt [--browser chromium] [--tracks 100,500]
                      [--window] [--slow 4] [--maps folder --at 32.7,-117.17]

--window opens a real browser window, which is the number to trust on a machine with a screen;
without it the browser draws off screen. --slow slows only the page's scripts, by that many times.
--maps gives Roost a folder of street map files, and --at puts the aircraft over one of them.
It takes about 40 seconds for each number of tracks, and prints one table.
"""

import argparse
import json
import math
import os
import pathlib
import platform
import random
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.request

sys.path.insert(0, str(pathlib.Path(__file__).parents[1] / "examples"))
import record_demo as demo

PORT, UDP = 7880, 17911
ROOST = f"http://127.0.0.1:{PORT}"
PROBE = "~ffffff"
SAMPLES = 20
# The owner's, 2026-12-23: on a Raspberry Pi 5 with 100 tracks. Judge them by the slower number.
TARGETS = {"MESSAGE TO SCREEN": "250 ms", "page opened to first view": "1000 ms",
           "tap an answer, preview redrawn": "100 ms", "tap Show my view, saved and drawn": "100 ms"}
running = []


def step(what, seconds=60):
    """Start a step that must be over in `seconds`, so nothing that failed is waited on forever."""
    def late(*_):
        gone = [p.args[0] for p in running if p.poll() is not None]
        sys.exit(f"FAILED: {what} took over {seconds} s." + "".join(f"\n{p} has ended." for p in gone))

    signal.signal(signal.SIGALRM, late)
    signal.alarm(seconds)


def start(command, **how):
    process = subprocess.Popen([str(c) for c in command], **how)
    running.append(process)
    return process


def end(process):
    running.remove(process)
    process.kill()
    process.wait()


def tidily(work):
    """Do the work, and leave nothing running however it ends."""
    try:
        work()
    finally:
        for process in running:
            process.kill()


class Feed:
    """`count` aircraft on circles, each reporting once a second, and the one that jumps."""

    def __init__(self, count, at):
        self.count, self.at, self.t, self.jumps = count, at, 0, 0
        self.out = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.next = 0

    def aircraft(self, name, east, north, course):
        return {"hex": name, "flight": f"RUR{name[-4:].upper()} ", "gs": 400, "track": course, "alt_geom": 10000,
                "lat": round(self.at[0] + north / 111.2, 6),
                "lon": round(self.at[1] + east / (111.2 * math.cos(math.radians(self.at[0]))), 6), "seen_pos": 0.1}

    def send(self, aircraft):
        for i in range(0, len(aircraft), 50):  # under the largest datagram
            self.out.sendto(json.dumps({"now": time.time(), "messages": 1, "aircraft": aircraft[i:i + 50]}).encode(),
                            ("127.0.0.1", UDP))

    def tick(self):
        """Send everyone's report, if a second has passed."""
        if time.monotonic() < self.next:
            return
        self.next = time.monotonic() + 1
        self.t += 1
        flock = []
        for i in range(self.count):
            far, turn = 10 + 85 * (i * 0.618 % 1), i * 2.4 + self.t * 0.002
            flock.append(self.aircraft(f"~{i:06x}", far * math.sin(turn), far * math.cos(turn),
                                       round(math.degrees(turn) + 90) % 360))
        self.send(flock)

    def jump(self):
        """Move the extra aircraft to a range the page has not shown. Returns the time and the new range."""
        self.jumps += 1
        km = 2 + self.jumps * 0.2
        at = time.time()
        self.send([self.aircraft(PROBE, 0, km, 0)])
        return at, km

    def wait(self, seconds):
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            self.tick()
            time.sleep(0.005)


class Browser:
    """Chromium, spoken to over a pipe (--remote-debugging-pipe), so no port and no extra package."""

    def __init__(self, program, folder, window, slow):
        theirs_in, self.out = os.pipe()
        self.inp, theirs_out = os.pipe()

        def pipes():
            a, b = os.dup(theirs_in), os.dup(theirs_out)
            os.dup2(a, 3)
            os.dup2(b, 4)

        # Chromium calls home unless it can find nothing but this machine.
        flags = ["--remote-debugging-pipe", f"--user-data-dir={folder}/browser", "--no-first-run",
                 "--window-size=1280,800", "--no-proxy-server",
                 "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
                 *([] if window else ["--headless"]),
                 *(["--no-sandbox"] if os.geteuid() == 0 else [])]
        self.process = start([program, *flags, "about:blank"], preexec_fn=pipes, close_fds=False,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.close(theirs_in)
        os.close(theirs_out)
        self.turn, self.rest = 0, b""
        pages = self.call("Target.getTargets")["targetInfos"]
        page = next(p["targetId"] for p in pages if p["type"] == "page")
        self.session = self.call("Target.attachToTarget", targetId=page, flatten=True)["sessionId"]
        if slow > 1:
            self.call("Emulation.setCPUThrottlingRate", rate=slow)

    def call(self, method, **params):
        self.turn += 1
        message = {"id": self.turn, "method": method, "params": params}
        if hasattr(self, "session"):
            message["sessionId"] = self.session
        os.write(self.out, json.dumps(message).encode() + b"\0")
        while True:
            while b"\0" not in self.rest:
                more = os.read(self.inp, 1 << 20)
                if not more:
                    sys.exit("the browser ended")
                self.rest += more
            line, self.rest = self.rest.split(b"\0", 1)
            reply = json.loads(line)
            if reply.get("id") == self.turn:
                if "error" in reply:
                    sys.exit(f"{method}: {reply['error']}")
                return reply["result"]

    def run(self, script):
        reply = self.call("Runtime.evaluate", expression=script, awaitPromise=True, returnByValue=True)
        if "exceptionDetails" in reply:
            sys.exit(f"the page failed: {json.dumps(reply['exceptionDetails'])[:600]}")
        return reply["result"].get("value")


# Resolves once the next frame is drawn, before anything the page put off until after it, such as the map's ground.
PAGE = """
globalThis.shown = () => new Promise((done) => requestAnimationFrame(
  () => scheduler.postTask(() => done(Date.now()), { priority: 'user-blocking' })));
globalThis.seen = {};
new MutationObserver(async () => {
  const row = [...document.querySelectorAll('#rows tr')].find((r) => r.querySelector('button').title.endsWith('%s'));
  const km = row?.children[1].textContent;
  if (km && !(km in seen)) { seen[km] = 0; seen[km] = await shown(); }
}).observe(document.getElementById('rows'), { childList: true, subtree: true, characterData: true });
""" % PROBE


# Taps as a person makes them, each timed until what it asked for has been drawn.
TAPS = """
const one = (css) => document.querySelector(css);
// Checked on every change to the page, not by a timer: that could fire after the frame to be timed.
const until = (ready) => new Promise((done) => {
  if (ready()) return done();
  const watch = new MutationObserver(() => ready() && (watch.disconnect(), done()));
  watch.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true });
});
const timed = async (tap, ready) => { const t = Date.now(); tap(); await until(ready); return await shown() - t; };
// The map's ground is drawn just after a tap is answered. It must not count against the next tap.
const settled = () => until(() => [...document.querySelectorAll('.credit')].every((c) => c.textContent || !c.offsetParent));
const times = async (run) => {
  const all = [];
  for (let i = 0; i < 10; i++) { all.push(await run(i)); await settled(); await shown(); }
  return all;
};
globalThis.answers = async () => {
  one('#change').click();
  one('[data-key=range]').click();
  // Roost always offers three distances around the farthest track, then the one in use if it is farther.
  const near = [...document.querySelectorAll('[data-key^=km]')].slice(1, 3).map((b) => b.dataset.key.slice(2));
  // The rings come from Roost's answer, and the farthest is the distance that was tapped.
  const all = await times((i) => {
    const km = near[i % 2];
    const ring = () => [...document.querySelectorAll('#preview .scale')].at(-1);
    return timed(() => one('[data-key=km' + km + ']').click(), () => ring()?.textContent === km + ' km');
  });
  one('#show-view').click();
  await until(() => !one('#look').hidden);
  return all;
};
globalThis.views = () => times(async () => {
  one('#change').click();
  await shown();
  await settled();
  return timed(() => one('#show-view').click(), () => !one('#look').hidden);
});
globalThis.nights = () => times(async () => {
  const before = one('#map canvas');
  return timed(() => one('#night').click(), () => one('#map canvas') !== before);
});
"""


def view():
    with urllib.request.urlopen(f"{ROOST}/api/view", timeout=5) as reply:
        return reply.read()


def spent(process):
    """Processor seconds used by a process and everything it started."""
    children = {}
    for stat in pathlib.Path("/proc").glob("[0-9]*/stat"):
        try:
            fields = stat.read_text().rsplit(")", 1)[1].split()
        except OSError:
            continue
        children.setdefault(int(fields[1]), []).append((int(stat.parent.name), int(fields[11]) + int(fields[12])))
    own = {pid: ticks for group in children.values() for pid, ticks in group}
    total, todo = 0, [process.pid]
    while todo:
        pid = todo.pop()
        total += own.get(pid, 0)
        todo += [child for child, _ in children.get(pid, [])]
    return total / os.sysconf("SC_CLK_TCK")


def memory_mb(process):
    status = pathlib.Path(f"/proc/{process.pid}/status").read_text()
    return int(status.split("VmRSS:")[1].split()[0]) / 1024


def pidgin(args, folder, pipe):
    return start([args.pidgin, "--adapter", "adsb", "--registry", demo.REGISTRY, "--context", folder / "context.json",
                  "--listen", f"udp:127.0.0.1:{UDP}"], stdout=pipe)


def ms(times):
    """The middle one, and the one that 19 in 20 beat."""
    times = sorted(times)
    return f"{statistics.median(times):.0f} / {times[math.ceil(len(times) * 0.95) - 1]:.0f} ms"


def pidgin_alone(args, folder, count):
    """From a message sent to Pidgin's whole line."""
    feed, times = Feed(count, args.at), []
    process = pidgin(args, folder, subprocess.PIPE)
    time.sleep(0.5)
    for _ in range(SAMPLES):
        flock = [feed.aircraft(f"~{i:06x}", 10, i / 10, 0) for i in range(min(count, 50))]
        began = time.time()
        feed.send(flock)
        process.stdout.readline()
        times.append((time.time() - began) * 1000)
    end(process)
    return times


def measure(args, folder, count):
    step("Pidgin alone")
    row = {"Pidgin alone, a message of up to 50 aircraft": ms(pidgin_alone(args, folder, count))}
    (folder / "roost.json").write_text(json.dumps({
        "roost": 1, "show": "all", "center": {"lat_deg": args.at[0], "lon_deg": args.at[1]}, "range_km": 100,
        "fade_after_s": 120}))
    step("starting Roost", 10)
    began = time.time()
    roost = start([args.roost, "--registry", demo.REGISTRY, "--settings", folder / "roost.json", "--port", PORT,
                   "--live", folder / "feed", *(["--maps", args.maps] if args.maps else [])], stdout=subprocess.DEVNULL)
    while True:
        try:
            view()
            break
        except OSError:
            time.sleep(0.001)
    row["Roost starts and answers"] = f"{(time.time() - began) * 1000:.0f} ms"
    with open(folder / "feed", "wb") as pipe:
        adapt = pidgin(args, folder, pipe)
    time.sleep(0.5)
    feed = Feed(count, args.at)
    feed.wait(2)

    step("messages reaching Roost")
    times = []
    for _ in range(SAMPLES):
        feed.wait(random.uniform(0.05, 0.3))
        at, km = feed.jump()
        while not any(t["id"].endswith(PROBE) and abs(t["range_km"] - km) < 0.05
                      for t in json.loads(view())["view"]["tracks"]):
            time.sleep(0.001)
        times.append((time.time() - at) * 1000)
    row["message to Roost has it"] = ms(times)

    times = []
    for _ in range(SAMPLES):
        feed.wait(0.05)
        began = time.time()
        size = len(view())
        times.append((time.time() - began) * 1000)
    row["Roost answers the page"] = f"{ms(times)}, {size / 1024:.0f} KB"

    step("opening the page")
    browser = Browser(args.browser, folder, args.window, args.slow)
    began = time.time()
    browser.call("Page.navigate", url=ROOST)
    while not browser.run("document.readyState === 'complete' && Boolean(document.querySelector('#rows tr'))"):
        time.sleep(0.002)
    drawn = browser.run("new Promise((d) => requestAnimationFrame(() => requestAnimationFrame(() => d(Date.now()))))")
    row["page opened to first view"] = f"{drawn - began * 1000:.0f} ms"
    browser.run(PAGE)
    if browser.run("Boolean(document.querySelector('#map canvas'))"):
        while not browser.run("document.querySelector('#map .credit').textContent"):
            time.sleep(0.002)
        row["page opened to the map's ground drawn"] = f"{browser.run('shown()') - began * 1000:.0f} ms"

    step("messages reaching the screen", 120)
    times = []
    for _ in range(SAMPLES):
        feed.wait(random.uniform(0.05, 1.05))
        at, km = feed.jump()
        key = json.dumps(f"{km:.1f} km")
        while not (shown := browser.run(f"seen[{key}] || 0")):
            feed.wait(0.01)
        times.append(shown - at * 1000)
    row["MESSAGE TO SCREEN"] = ms(times)

    step("redraws and taps", 120)
    row["one redraw of the page"] = ms(browser.run(
        """(async () => { const all = []; for (let i = 0; i < 20; i++) { const t = performance.now();
           dispatchEvent(new Event('resize')); document.body.getBoundingClientRect();
           all.push(performance.now() - t); await shown(); } return all; })()"""))

    before, began = [spent(p) for p in (adapt, roost, browser.process)], time.time()
    feed.wait(5)
    after = [spent(p) for p in (adapt, roost, browser.process)]
    row["processor: Pidgin, Roost, browser"] = ", ".join(
        f"{(b - a) / (time.time() - began) * 100:.0f}%" for a, b in zip(before, after)) + " of one core"
    row["memory: Pidgin, Roost"] = f"{memory_mb(adapt):.0f}, {memory_mb(roost):.0f} MB"

    browser.run(TAPS)
    row["tap an answer, preview redrawn"] = ms(browser.run("answers()"))
    row["tap Show my view, saved and drawn"] = ms(browser.run("views()"))
    if browser.run("Boolean(document.querySelector('#map canvas'))"):
        row["tap Night, the map's ground drawn"] = ms(browser.run("nights()"))
    for process in (browser.process, adapt, roost):
        end(process)
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("roost", type=pathlib.Path)
    parser.add_argument("pidgin", type=pathlib.Path)
    parser.add_argument("--browser", default=shutil.which("chromium") or shutil.which("chromium-browser"))
    parser.add_argument("--tracks", default="100,500")
    parser.add_argument("--window", action="store_true")
    parser.add_argument("--slow", type=float, default=1)
    parser.add_argument("--maps", type=pathlib.Path)
    parser.add_argument("--at", default=",".join(map(str, demo.NODE)))
    args = parser.parse_args()
    args.at = [float(n) for n in args.at.split(",")]
    if not args.browser:
        sys.exit("no chromium found; name one with --browser")
    args.roost, args.pidgin = args.roost.resolve(), args.pidgin.resolve()
    model = pathlib.Path("/proc/device-tree/model")
    if model.exists():
        machine = model.read_text().strip("\0")
    else:
        machine = next((l.split(":")[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")), "unknown")
    print(f"Machine: {machine}, {platform.machine()}, {os.cpu_count()} cores")
    print(f"Browser: {'a real window' if args.window else 'off screen'}, page scripts slowed {args.slow:g} times")
    print(f"Times are the middle one / the one 19 in 20 beat, of {SAMPLES} or fewer.\n")
    counts = [int(n) for n in args.tracks.split(",")]
    rows = []
    for count in counts:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as made:
            folder = pathlib.Path(made)
            marking = {"scheme": "RURITANIA", "level": "OPEN", "rel_to": ["RUR"]}
            (folder / "context.json").write_text(json.dumps({"received_at": {"s": 0, "ns": 0}, "marking": marking}))
            os.mkfifo(folder / "feed")
            rows.append(measure(args, folder, count))
    print(f"| Step | {' | '.join(f'{n} tracks' for n in counts)} | Target, Pi 5, 100 tracks |")
    print("|---" * (len(counts) + 2) + "|")
    for step in rows[0]:
        print(f"| {step} | {' | '.join(r[step] for r in rows)} | {TARGETS.get(step, '')} |")


if __name__ == "__main__":
    tidily(main)
