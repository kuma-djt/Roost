// Cutting a box out of a map file, against the PMTiles project's own tool. See tests/maps/README.md.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { openBig, runs } from "../get-map/cut.js";
import { directory, openMap, tileId, unpack } from "../ui/pmtiles.js";

const load = async (path) => new Uint8Array(await readFile(new URL(path, import.meta.url)));
const reader = (bytes) => async (offset, length) => bytes.slice(offset, offset + length);
const outline = await load("../ui/outline.pmtiles");
const ICELAND = { west: -25, south: 63, east: -13, north: 67 };

async function cutOut(box) {
  const { bytes, cut } = await (await openBig(reader(outline))).measure(box);
  const parts = [];
  const file = new Uint8Array(await new Blob(await cut((part) => parts.push(part))).arrayBuffer());
  return { bytes, file, parts };
}

test("a cut file holds the same tiles, places and bounds as the PMTiles tool's own cut", async () => {
  const theirs = await load("maps/iceland.pmtiles");
  const { bytes, file: ours, parts } = await cutOut(ICELAND);
  const long = (file, at) => Number(new DataView(file.buffer, file.byteOffset).getBigUint64(at, true));
  const tiles = (file) => file.slice(long(file, 56), long(file, 56) + long(file, 64));
  const list = async (file) => directory(await unpack(file.slice(long(file, 8), long(file, 8) + long(file, 16)), 2));
  assert.deepEqual(tiles(ours), tiles(theirs));
  assert.equal(bytes, tiles(theirs).length);
  assert.deepEqual(await list(ours), await list(theirs));
  assert.deepEqual(ours.slice(72, 118), theirs.slice(72, 118)); // counts, kinds, zooms and bounds
  assert.equal(parts.at(-1), 1);
});

test("Roost can open a cut file, and it is empty outside the box", async () => {
  const { file } = await cutOut(ICELAND);
  const map = await openMap(reader(file), file.length);
  assert.equal(map.west, -25);
  assert.ok((await map.tile(6, 28, 16)).earth);
  assert.equal(await map.tile(6, 40, 40), null);
});

test("the runs of a box are exactly the tiles it touches", () => {
  const listed = new Set(runs({ west: -10, south: -20, east: 50, north: 30 }, 0, 5).flatMap(([a, b]) => Array.from({ length: b - a }, (_, i) => a + i)));
  const at = (x, z) => (x * 360) / 2 ** z - 180;
  const up = (y, z) => (Math.atan(Math.sinh(Math.PI * (1 - (2 * y) / 2 ** z))) * 180) / Math.PI;
  for (let z = 0; z <= 5; z++) {
    for (let x = 0; x < 2 ** z; x++) {
      for (let y = 0; y < 2 ** z; y++) {
        const touches = at(x, z) <= 50 && at(x + 1, z) > -10 && up(y, z) > -20 && up(y + 1, z) <= 30;
        assert.equal(listed.has(tileId(z, x, y)), touches, `${z}/${x}/${y}`);
      }
    }
  }
});

test("once part of a cut fails, no more is asked for and no progress is shown", async () => {
  let [failing, asked, shown] = [false, 0, 0];
  const read = async (offset, length) => {
    if (!failing) return outline.slice(offset, offset + length);
    if (++asked === 1) throw new Error("lost");
    await new Promise((done) => setTimeout(done, 5));
    return outline.slice(offset, offset + length);
  };
  const { cut } = await (await openBig(read)).measure({ west: -1, south: -80, east: 1, north: 80 }); // nine pieces
  failing = true;
  await assert.rejects(cut(() => shown++), /lost/);
  await new Promise((done) => setTimeout(done, 50));
  assert.deepEqual({ asked, shown }, { asked: 6, shown: 0 });
});
