"""Uses the "Get a map for Roost" page as a person would, in a real Chromium.

The world's map is stood in for by Roost's own outline, answered inside the page, so replies can be
held back or lost on purpose and nothing leaves this machine. Run from the repo root:

  python3 ci/get_map_check.py [path/to/chromium]
"""

import base64
import functools
import http.server
import pathlib
import shutil
import sys
import tempfile
import threading

from speed import Browser, end, step, tidily

# Answers the page's reads of the world's map. `lose` and `hold` pick the reads, by their first byte.
WORLD = """
const world = Uint8Array.from(atob('%s'), (c) => c.charCodeAt(0));
globalThis.reads = [];
globalThis.lose = () => false;
globalThis.hold = () => false;
globalThis.held = [];
globalThis.release = () => held.splice(0).forEach((go) => go());
globalThis.fetch = async (_, { headers }) => {
  const [first, last] = headers.Range.match(/\\d+/g).map(Number);
  reads.push(first);
  if (hold(first)) await new Promise((go) => held.push(go));
  if (lose(first)) throw new TypeError('Failed to fetch');
  const range = `bytes ${first}-${last}/${world.length}`;
  return new Response(world.slice(first, last + 1), { status: 206, headers: { ETag: '"one"', 'Content-Range': range } });
};
"""

PAGE = """
const says = () => document.getElementById('size').textContent;
const button = document.getElementById('get');
const press = (id) => document.getElementById(id).click();
const until = async (ready) => { while (!ready()) await new Promise((done) => setTimeout(done, 20)); };
const pause = () => new Promise((done) => setTimeout(done, 300));
const sized = () => until(() => !button.disabled && button.textContent === 'Get this map');
"""


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def main():
    program = sys.argv[1] if len(sys.argv) > 1 else shutil.which("google-chrome") or shutil.which("chromium")
    if not program:
        sys.exit("No Chromium found. Give its path.")
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory="."))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    world = bytearray(pathlib.Path("ui/outline.pmtiles").read_bytes())
    # The notes on the map are read last. In the outline they come with the first read, so move them to the end.
    notes, length = (int.from_bytes(world[at:at + 8], "little") for at in (24, 32))
    end_of_tiles = len(world)
    world += world[notes:notes + length]
    world[24:32] = end_of_tiles.to_bytes(8, "little")

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        saved = pathlib.Path(folder, "saved")
        saved.mkdir()
        step("opening the page")
        browser = Browser(program, folder, window=False, slow=1)

        def check(what, script, expected):
            step(what, 20)
            got = browser.run(f"(async () => {{ {script} }})()")
            if got != expected:
                sys.exit(f"FAILED: {what}.\n  expected {expected!r}\n  got      {got!r}")
            print(f"ok: {what}")

        browser.call("Browser.setDownloadBehavior", behavior="allow", downloadPath=str(saved))
        browser.call("Page.enable")
        browser.call("Page.addScriptToEvaluateOnNewDocument", source=WORLD % base64.b64encode(world).decode())
        browser.call("Page.navigate", url=f"http://127.0.0.1:{server.server_port}/get-map/")
        browser.run("new Promise((done) => document.readyState === 'complete' ? done() : addEventListener('load', done))")
        browser.run(PAGE)

        check("the whole world is too big for one file",
              "await until(() => says() !== 'Working out the size' && says()); return [says(), button.disabled]",
              ["Zoom in to your area", True])
        check("zooming in gives a size and offers the map",
              "while (says() === 'Zoom in to your area') press('closer'); await sized(); return /^About \\d+ MB$/.test(says())",
              True)
        check("a reply lost for good is told, and later replies do not write over it", """
              let bad; const before = reads.length;
              hold = (at) => { bad ??= at; return at !== bad; };
              lose = (at) => at === bad;
              press('get');
              await until(() => button.textContent === 'Try again');
              const others = held.length;
              release(); await pause();
              hold = lose = () => false;
              return [others > 0, says(), button.textContent]""",
              [True, "The map could not be reached", "Try again"])
        check("Try again finds the size again", "press('get'); await sized(); return true", True)
        check("Stop works even once every part of the map has come", f"""
              hold = (at) => at === {end_of_tiles};
              press('get');
              await until(() => held.length);
              const last = [says(), button.textContent];
              press('get'); release(); hold = () => false;
              await until(() => button.textContent !== 'Stop');
              return [...last, says().startsWith('Saved')]""",
              ["100%", "Stop", False])
        if list(saved.iterdir()):
            sys.exit("FAILED: a stopped map was saved.")
        check("the map is saved",
              "await sized(); press('get'); await until(() => says().startsWith('Saved')); await pause(); return button.textContent",
              "Get it again")
        files = list(saved.iterdir())
        if len(files) != 1 or files[0].suffix != ".pmtiles" or files[0].read_bytes()[:8] != b"PMTiles\x03":
            sys.exit(f"FAILED: expected one PMTiles file, got {files}.")
        print(f"ok: {files[0].name} is a map file")
        end(browser.process)


tidily(main)
