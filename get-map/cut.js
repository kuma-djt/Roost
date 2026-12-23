// Cuts a box out of a PMTiles v3 file that is far too big to download, by asking only for the parts
// the box needs. The result is a PMTiles file of its own.
// https://github.com/protomaps/PMTiles/blob/main/spec/v3/spec.md

import { directory, leaves, tileId, unpack } from "../ui/pmtiles.js";

const HEADER = 127;
const ROOT = 16384; // the header and the first directory have to fit in this much
const LEAF = 4096; // tiles listed in one directory, unless that makes the first one too big
const GAP = 65536; // unwanted bytes worth reading to save asking twice
const PIECE = 4 * 1024 * 1024; // the most asked for at once
const AT_ONCE = 6;
const RAD = Math.PI / 180;

/** Where a place falls on the square map, 0 to 1 from the west and from the north. */
export const across = (lon) => (lon + 180) / 360;
export const down = (lat) => (1 - Math.asinh(Math.tan(lat * RAD)) / Math.PI) / 2;

/** Do every job, a few at a time. Once one fails no more are started, and `going()` tells those under way. */
async function each(jobs, work) {
  let failed = false;
  const line = jobs.values();
  const worker = async () => {
    for (const job of line) {
      if (failed) return;
      await work(job, () => !failed);
    }
  };
  await Promise.all(
    Array.from({ length: AT_ONCE }, () =>
      worker().catch((e) => {
        failed = true;
        throw e;
      }),
    ),
  );
}

/** The tiles a box touches at every zoom, as [first, past the last] tile numbers in order. */
export function runs({ west, south, east, north }, minZoom, maxZoom) {
  const found = [];
  for (let z = minZoom; z <= maxZoom; z++) {
    const size = 2 ** z;
    const on = (part) => Math.max(0, Math.min(size - 1, Math.floor(part * size)));
    const [left, right, top, bottom] = [on(across(west)), on(across(east)), on(down(north)), on(down(south))];
    const start = tileId(z, 0, 0);
    // A square of tiles is one unbroken stretch of the file's order, so only squares on the edge are split.
    const split = (level, x, y) => {
      const side = 2 ** (z - level);
      const [x0, y0, x1, y1] = [x * side, y * side, (x + 1) * side - 1, (y + 1) * side - 1];
      if (x0 > right || x1 < left || y0 > bottom || y1 < top) return;
      if (x0 >= left && x1 <= right && y0 >= top && y1 <= bottom) {
        const first = start + (tileId(level, x, y) - tileId(level, 0, 0)) * side * side;
        found.push([first, first + side * side]);
        return;
      }
      for (const [i, j] of [[0, 0], [1, 0], [0, 1], [1, 1]]) split(level + 1, 2 * x + i, 2 * y + j);
    };
    split(0, 0, 0);
  }
  found.sort((a, b) => a[0] - b[0]);
  const joined = [];
  for (const run of found) {
    if (joined.at(-1)?.[1] === run[0]) joined.at(-1)[1] = run[1];
    else joined.push(run);
  }
  return joined;
}

/** The parts of [first, past) that are in `wanted`. */
function* shared(first, past, wanted) {
  let [low, high] = [0, wanted.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (wanted[middle][1] <= first) low = middle + 1;
    else high = middle;
  }
  for (; low < wanted.length && wanted[low][0] < past; low++) {
    yield [Math.max(first, wanted[low][0]), Math.min(past, wanted[low][1])];
  }
}

/**
 * Open the big file. `read(offset, length)` gives a piece of it as a Uint8Array.
 * The answer's `measure(box, most)` finds what a box needs without fetching the map itself.
 */
export async function openBig(read) {
  const start = await read(0, ROOT);
  const head = new DataView(start.buffer, start.byteOffset, HEADER);
  const long = (at) => Number(head.getBigUint64(at, true));
  const [folders, minZoom, maxZoom] = [head.getUint8(97), head.getUint8(100), head.getUint8(101)];
  const root = directory(await unpack(start.subarray(long(8), long(8) + long(16)), folders));
  const leaf = leaves(read, long(40), folders);

  /** The tiles of a directory that are in `wanted`, going into the directories it points to. */
  async function find(entries, wanted, still) {
    const found = [];
    const deeper = [];
    entries.forEach((e, i) => {
      if (e.run) for (const [id, past] of shared(e.id, e.id + e.run, wanted)) found.push({ ...e, id, run: past - id });
      else if (!shared(e.id, entries[i + 1]?.id ?? Infinity, wanted).next().done) deeper.push(e);
    });
    await each(deeper, async (e) => {
      if (!still()) return;
      for (const entry of await find(await leaf(e), wanted, still)) found.push(entry);
    });
    return found;
  }

  return {
    /** `{ bytes, cut }` for a box, or null once `still()` is false because the box has moved on. */
    async measure(box, still = () => true) {
      const entries = await find(root, runs(box, minZoom, maxZoom), still);
      if (!still()) return null;
      entries.sort((a, b) => a.id - b.id);
      // The same tile, open sea say, is kept once however often it is used.
      const kept = new Map();
      let bytes = 0;
      const placed = entries.map((e) => {
        if (!kept.has(e.offset)) {
          kept.set(e.offset, { from: e.offset, to: bytes, length: e.length });
          bytes += e.length;
        }
        return { ...e, offset: kept.get(e.offset).to };
      });
      return { bytes, cut: (progress) => cut(box, placed, [...kept.values()], bytes, progress) };
    },
  };

  /** The new file, as pieces for a Blob. */
  async function cut(box, entries, tiles, bytes, progress) {
    const data = new Uint8Array(bytes);
    let done = 0;
    await each(asks(tiles), async ({ from, past, tiles }, going) => {
      const piece = await read(long(56) + from, past - from);
      if (!going()) return;
      for (const t of tiles) data.set(piece.subarray(t.from - from, t.from - from + t.length), t.to);
      done += tiles.reduce((sum, t) => sum + t.length, 0);
      progress(done / bytes);
    });
    const about = await read(long(24), long(32));
    const { first, rest } = await folded(entries);
    const header = start.slice(0, HEADER);
    const out = new DataView(header.buffer);
    const sizes = [first.length, about.length, rest.length, bytes];
    let at = HEADER;
    sizes.forEach((size, i) => {
      out.setBigUint64(8 + 16 * i, BigInt(at), true);
      out.setBigUint64(16 + 16 * i, BigInt(size), true);
      at += size;
    });
    const counts = [entries.reduce((sum, e) => sum + e.run, 0), entries.length, tiles.length];
    counts.forEach((count, i) => out.setBigUint64(72 + 8 * i, BigInt(count), true));
    out.setUint8(96, 1); // the tiles are in order
    out.setUint8(97, 2); // the directories are gzipped
    const { west, south, east, north } = box;
    out.setUint8(118, minZoom);
    [west, south, east, north].forEach((edge, i) => out.setInt32(102 + 4 * i, Math.round(edge * 1e7), true));
    [(west + east) / 2, (south + north) / 2].forEach((middle, i) => out.setInt32(119 + 4 * i, Math.round(middle * 1e7), true));
    return [header, first, about, rest, data];
  }
}

/** The fewest requests that fetch these tiles, joining those that are near each other. */
function asks(tiles) {
  const found = [];
  for (const tile of tiles.toSorted((a, b) => a.from - b.from)) {
    const [past, last] = [tile.from + tile.length, found.at(-1)];
    if (last && tile.from - last.past <= GAP && past - last.from <= PIECE) {
      last.tiles.push(tile);
      last.past = past;
    } else found.push({ from: tile.from, past, tiles: [tile] });
  }
  return found;
}

/** The directory of the new file: the first part, and the rest it points to if one is not enough. */
async function folded(entries) {
  let first = await pack(entries);
  for (let size = LEAF; first.length > ROOT - HEADER; size *= 2) {
    const leaves = [];
    for (let i = 0; i < entries.length; i += size) leaves.push(await pack(entries.slice(i, i + size)));
    let at = 0;
    first = await pack(leaves.map((leaf, i) => ({ id: entries[i * size].id, run: 0, offset: (at += leaf.length) - leaf.length, length: leaf.length })));
    if (first.length <= ROOT - HEADER) return { first, rest: new Uint8Array(await new Blob(leaves).arrayBuffer()) };
  }
  return { first, rest: new Uint8Array(0) };
}

async function pack(entries) {
  const bytes = [];
  const varint = (n) => {
    for (; n > 127; n = Math.floor(n / 128)) bytes.push((n % 128) + 128);
    bytes.push(n);
  };
  varint(entries.length);
  entries.forEach((e, i) => varint(e.id - (i ? entries[i - 1].id : 0)));
  for (const e of entries) varint(e.run);
  for (const e of entries) varint(e.length);
  entries.forEach((e, i) => {
    const before = entries[i - 1];
    varint(before && e.offset === before.offset + before.length ? 0 : e.offset + 1);
  });
  return new Uint8Array(await new Response(new Blob([new Uint8Array(bytes)]).stream().pipeThrough(new CompressionStream("gzip"))).arrayBuffer());
}
