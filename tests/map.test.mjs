// The map as the page reads and draws it. Run with: node --test tests/map.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { fill, moved, projection, Source, tilesFor } from "../ui/map.js";
import { layers, leaves, openMap, tileId } from "../ui/pmtiles.js";

const file = (path) => {
  const all = new Uint8Array(readFileSync(new URL(path, import.meta.url)));
  return openMap(async (at, length) => all.subarray(at, at + length), all.length);
};
const outline = await file("../ui/outline.pmtiles");

/** The tile of the outline's finest zoom that holds a place, and where in the tile it is. */
async function tileAt(lat, lon) {
  const size = 2 ** 6;
  const [x, y] = [((lon + 180) / 360) * size, ((1 - Math.asinh(Math.tan((lat * Math.PI) / 180)) / Math.PI) / 2) * size];
  return { layers: await outline.tile(6, Math.floor(x), Math.floor(y)), u: x % 1, v: y % 1 };
}

test("tiles are numbered as the PMTiles specification numbers them", () => {
  // The table in the specification's section 4.1, "Directory Entries".
  const table = [[0, 0, 0, 0], [1, 0, 0, 1], [1, 0, 1, 2], [1, 1, 1, 3], [1, 1, 0, 4], [2, 0, 0, 5], [12, 3423, 1763, 19078479]];
  for (const [z, x, y, id] of table) assert.equal(tileId(z, x, y), id);
});

test("the PMTiles project's own test file reads as its own reader reads it", async () => {
  const map = await file("maps/test_fixture_1.pmtiles");
  assert.deepEqual([map.minZoom, map.maxZoom, map.west, map.south, map.east, map.north], [0, 0, 0, 0, 0.9999999, 1]);
  // What @mapbox/vector-tile 2.0 gives for its one shape, in the tile's 4096 units.
  const corners = [2059, 2036, 2059, 2048, 2048, 2048, 2048, 2036, 2059, 2036];
  assert.deepEqual(await map.tile(0, 0, 0), { test_fixture_1pmtiles: [{ properties: {}, lines: [corners.map((n) => n / 4096)], area: true }] });
  assert.equal(await map.tile(1, 0, 0), null);
});

test("the outline has land where there is land and sea where there is sea", async () => {
  const dry = async (lat, lon) => {
    const { layers, u, v } = await tileAt(lat, lon);
    let inside = false;
    for (const { lines } of layers.earth ?? []) {
      for (const line of lines) {
        for (let i = 2; i < line.length; i += 2) {
          const [ax, ay, bx, by] = line.slice(i - 2, i + 2);
          if (ay > v !== by > v && u < ((bx - ax) * (v - ay)) / (by - ay) + ax) inside = !inside;
        }
      }
    }
    return inside;
  };
  const land = { Kansas: [38.5, -98], Paris: [48.86, 2.35], "Alice Springs": [-23.7, 133.88], Nairobi: [-1.29, 36.82], Oahu: [21.45, -158] };
  const sea = { "mid-Atlantic": [10, -30], "off Honolulu": [21.1, -157.9], "Tasman Sea": [-38, 160], "Bay of Biscay": [45, -5] };
  for (const [name, at] of Object.entries(land)) assert.equal(await dry(...at), true, name);
  for (const [name, at] of Object.entries(sea)) assert.equal(await dry(...at), false, name);
});

test("the outline names a town where it is", async () => {
  const { layers, u, v } = await tileAt(21.307, -157.858); // Honolulu
  const { lines } = layers.places.find((f) => f.properties.name === "Honolulu");
  assert.ok(Math.hypot(lines[0][0] - u, lines[0][1] - v) < 0.01); // a hundredth of a tile is 6 km
});

test("the ground is drawn where a track at the same place is drawn", () => {
  // A quarter of the world is 6371.0088 * pi / 2 = 10007.557 km. At 0.01 pixels a kilometre that is 100.08 pixels.
  const at = projection({ center: { lat_deg: 0, lon_deg: 0 }, scale: 0.01, w: 400, h: 400 })({ z: 0, x: 0, y: 0 });
  const near = ([x, y], [right, down]) => assert.ok(Math.hypot(x - 200 - right, y - 200 - down) < 0.01, `${x} ${y}`);
  near(at(0.5, 0.5), [0, 0]);
  near(at(0.75, 0.5), [100.08, 0]); // 90 degrees east
  near(at(0.25, 0.5), [-100.08, 0]); // 90 degrees west
});

test("shifting the ground for a small move puts it within a pixel of drawing it again", () => {
  const world = { z: 0, x: 0, y: 0 };
  const [w, h] = [700, 735];
  let shifted = 0;
  for (const lat_deg of [0, 21.3, -45, 70]) {
    for (const scale of [60, 16, 1.6, 0.3]) {
      for (const [north, east] of [[5, 0], [0, 40], [-30, 30], [60, 60], [90, 0]]) {
        const degree = 111.195 * scale;
        const from = { lat_deg, lon_deg: 179.999 };
        const center = { lat_deg: lat_deg + north / degree, lon_deg: 179.999 + east / degree / Math.cos((lat_deg * Math.PI) / 180) };
        if (center.lon_deg > 180) center.lon_deg -= 360;
        const shift = moved(from, { center, scale, w, h });
        if (north === 90) assert.equal(shift, null);
        if (!shift) continue;
        shifted++;
        const [before, after] = [projection({ center: from, scale, w, h })(world), projection({ center, scale, w, h })(world)];
        // Places around the box, by where they were drawn before the move.
        for (const [right, down] of [[0, 0], [300, 300], [-300, 300], [300, -300], [-300, -300]]) {
          const lat = ((lat_deg - down / degree) * Math.PI) / 180;
          const u = (from.lon_deg + right / degree / Math.cos(lat) + 180) / 360;
          const v = (1 - Math.asinh(Math.tan(lat)) / Math.PI) / 2;
          const [a, b] = [before(u, v), after(u, v)];
          assert.ok(Math.hypot(a[0] + shift[0] - b[0], a[1] + shift[1] - b[1]) < 1, `${lat_deg} ${scale} ${north} ${east}`);
        }
      }
    }
  }
  assert.ok(shifted >= 16, `${shifted}`);
});

test("the tiles asked for cover the box, also across the 180th meridian and near a pole", () => {
  const wide = { minZoom: 0, maxZoom: 15 };
  for (const [lat_deg, lon_deg] of [[21.3, -157.9], [0, 179.99], [-45, -179.99], [84, 10]]) {
    for (const scale of [60, 16, 1, 0.05]) {
      const view = { center: { lat_deg, lon_deg }, scale, w: 700, h: 735 };
      const tiles = tilesFor(wide, view);
      const size = 2 ** tiles[0].z;
      assert.ok(tiles.length <= 50 && tiles.every((t) => t.across >= 0 && t.across < size), `${tiles.length}`);
      const place = projection(view);
      // Away from the poles the tiles' own corners reach past every side of the box.
      const corners = tiles.flatMap((t) => [[0, 0], [1, 0], [0, 1], [1, 1]].map(([u, v]) => place(t)(u, v)));
      const [xs, ys] = [corners.map((c) => c[0]), corners.map((c) => c[1])];
      if (lat_deg < 80 && scale >= 1) assert.ok(Math.min(...xs) <= 0 && Math.max(...xs) >= 700 && Math.min(...ys) <= 0 && Math.max(...ys) >= 735);
    }
  }
});

test("tiles asked for together read a directory they share only once", async () => {
  const reads = [];
  const leaf = leaves(async (offset, length) => (reads.push(offset), new Uint8Array(length)), 100, 1);
  await Promise.all([leaf({ offset: 5, length: 1 }), leaf({ offset: 5, length: 1 }), leaf({ offset: 9, length: 1 })]);
  assert.deepEqual(reads, [105, 109]);
});

// The line and the polygon worked through in the Mapbox Vector Tile specification, sections 4.3.5.3 and 4.3.5.5.
test("a river's line is not filled in as if it were a lake", () => {
  const field = (tag, bytes) => [tag, bytes.length, ...bytes];
  const shape = (type, geometry) => field(18, [24, type, ...field(34, geometry)]);
  const line = shape(2, [9, 4, 4, 18, 0, 16, 16, 0]);
  const lake = shape(3, [9, 6, 12, 18, 10, 12, 24, 44, 15]);
  const tile = { layers: layers(new Uint8Array(field(26, [...field(10, [...new TextEncoder().encode("water")]), ...line, ...lake]))) };
  assert.deepEqual(tile.layers.water.map((s) => s.area), [false, true]);
  const drawn = [];
  const g = { beginPath() {}, fill() {}, moveTo: (x, y) => drawn.push([x, y]), lineTo: (x, y) => drawn.push([x, y]) };
  fill(g, () => (u, v) => [u * 4096, v * 4096], [tile], "water", () => true, "blue");
  assert.deepEqual(drawn, [[3, 6], [8, 12], [20, 34], [3, 6]]);
});

test("a file that is not a street map is refused with a reason", async () => {
  const not = (bytes) => openMap(async () => bytes, bytes.length);
  await assert.rejects(not(new Uint8Array(3000)), /not a PMTiles version 3 file/);
  const pictures = new Uint8Array(readFileSync(new URL("maps/test_fixture_1.pmtiles", import.meta.url)));
  pictures[99] = 2; // the specification's tile type for PNG
  await assert.rejects(not(pictures), /pictures/);
  const all = new Uint8Array(readFileSync(new URL("maps/test_fixture_1.pmtiles", import.meta.url)));
  await assert.rejects(not(all.subarray(0, all.length - 1)), /not all here/);
});

test("new tiles are told of once, when the last one asked for is in", async () => {
  const come = [];
  let told = 0;
  const source = new Source(Promise.resolve({ tile: () => new Promise((done) => come.push(done)) }), () => told++);
  const settle = () => new Promise((done) => setTimeout(done));
  await settle();
  assert.equal(told, 1); // the file itself
  const tiles = [0, 1].map((x) => ({ z: 1, x, y: 0, across: x }));
  source.take(tiles);
  come[0]({});
  await settle();
  assert.equal(told, 1);
  come[1]({});
  await settle();
  assert.equal(told, 2);
  assert.equal(source.take(tiles).length, 2);
});

test("a map that keeps moving holds a bounded number of tiles, and the ones in view", async () => {
  const source = new Source(Promise.resolve({ tile: async (z, x) => ({ x }) }), () => {});
  const settle = () => new Promise((done) => setTimeout(done));
  await settle();
  const view = (from) => [0, 1, 2].map((i) => ({ z: 12, x: from + i, across: from + i, y: 0 }));
  for (let from = 0; from < 1000; from++) {
    source.take([...view(from), { z: 12, x: 5000, across: 5000, y: 0 }]); // one tile stays in view throughout
    await settle();
  }
  assert.ok(source.tiles.size <= 200, `${source.tiles.size}`);
  assert.deepEqual(source.take([...view(999), { z: 12, x: 5000, across: 5000, y: 0 }]).map((t) => t.x), [999, 1000, 1001, 5000]);
});
