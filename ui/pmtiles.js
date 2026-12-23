// Reads a PMTiles v3 file and the vector tiles in it.
// https://github.com/protomaps/PMTiles/blob/main/spec/v3/spec.md
// https://github.com/mapbox/vector-tile-spec/tree/master/2.1

const HEADER = 127;
const ROOT = 16384; // the header and the first directory always fit in this much
const NONE = 1;
const GZIP = 2;
const VECTOR = 1;

/** Reads the numbers and lengths both formats are made of. */
class Reader {
  constructor(bytes) {
    this.bytes = bytes;
    this.at = 0;
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }
  get more() {
    return this.at < this.bytes.length;
  }
  varint() {
    let value = 0;
    for (let scale = 1; ; scale *= 128) {
      if (!this.more) throw new Error("it ends too soon");
      const byte = this.bytes[this.at++];
      value += (byte & 127) * scale;
      if (byte < 128) return value;
    }
  }
  /** The bytes of a field that says its own length. */
  field() {
    const length = this.varint();
    if (this.at + length > this.bytes.length) throw new Error("it ends too soon");
    return this.bytes.subarray(this.at, (this.at += length));
  }
  skip(wire) {
    if (wire === 0) this.varint();
    else if (wire === 2) this.field();
    else this.at += wire === 1 ? 8 : 4;
  }
}

const signed = (n) => (n % 2 ? -(n + 1) / 2 : n / 2);

export async function unpack(bytes, how) {
  if (how === NONE) return bytes;
  const plain = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Uint8Array(await new Response(plain).arrayBuffer());
}

/** Where a tile comes in the file's order: all the smaller zooms, then along a Hilbert curve. */
export function tileId(z, x, y) {
  let id = (4 ** z - 1) / 3;
  for (let s = 2 ** (z - 1); s >= 1; s /= 2) {
    const [right, down] = [x & s ? 1 : 0, y & s ? 1 : 0];
    id += s * s * ((3 * right) ^ down);
    if (!down) {
      if (right) [x, y] = [s - 1 - (x & (s - 1)), s - 1 - (y & (s - 1))];
      [x, y] = [y, x];
    }
  }
  return id;
}

export function directory(bytes) {
  const r = new Reader(bytes);
  const entries = Array.from({ length: r.varint() }, () => ({}));
  let id = 0;
  for (const e of entries) e.id = id += r.varint();
  for (const e of entries) e.run = r.varint();
  for (const e of entries) e.length = r.varint();
  entries.forEach((e, i) => {
    const offset = r.varint();
    e.offset = offset ? offset - 1 : entries[i - 1].offset + entries[i - 1].length;
  });
  return entries;
}

/** Reads the directories a file's first one points to, from `start` on, each only once however many ask for it. */
export function leaves(read, start, how) {
  const known = new Map(); // by offset
  return ({ offset, length }) => {
    if (!known.has(offset)) {
      const reading = read(start + offset, length).then((bytes) => unpack(bytes, how)).then(directory);
      known.set(offset, reading);
      reading.catch(() => known.delete(offset)); // so it can be asked for again
    }
    return known.get(offset);
  };
}

/**
 * Open a map file of `size` bytes. `read(offset, length)` gives a piece of it as a Uint8Array.
 * The answer's `tile(z, x, y, wanted)` gives the tile's layers by name, or null where the file has none.
 */
export async function openMap(read, size) {
  const start = await read(0, ROOT);
  if (start.length < HEADER || new TextDecoder().decode(start.subarray(0, 7)) !== "PMTiles" || start[7] !== 3) {
    throw new Error("it is not a PMTiles version 3 file");
  }
  const head = new DataView(start.buffer, start.byteOffset, HEADER);
  const long = (at) => Number(head.getBigUint64(at, true));
  if (size < long(56) + long(64)) throw new Error("it is not all here. It may still be copying; if not, copy it again");
  const degrees = (at) => head.getInt32(at, true) / 1e7;
  const [folders, packed, kind] = [head.getUint8(97), head.getUint8(98), head.getUint8(99)];
  if (kind !== VECTOR) throw new Error("it holds pictures, not a street map Roost can draw");
  if (![NONE, GZIP].includes(folders) || ![NONE, GZIP].includes(packed)) throw new Error("it is compressed in a way Roost cannot read");

  const root = directory(await unpack(start.subarray(long(8), long(8) + long(16)), folders));
  const leaf = leaves(read, long(40), folders);
  async function find(id) {
    let entries = root;
    for (;;) {
      const e = entries.findLast((entry) => entry.id <= id);
      if (!e || (e.run && id >= e.id + e.run)) return null;
      if (e.run) return e;
      entries = await leaf(e);
    }
  }
  return {
    minZoom: head.getUint8(100),
    maxZoom: head.getUint8(101),
    west: degrees(102),
    south: degrees(106),
    east: degrees(110),
    north: degrees(114),
    async tile(z, x, y, wanted) {
      const e = await find(tileId(z, x, y));
      return e && layers(await unpack(await read(long(56) + e.offset, e.length), packed), wanted);
    },
  };
}

/** A tile's layers by name: those in `wanted`, or all of them. `area` tells a shape to fill from a line, such as a river. A shape is a list of lines, each [x, y, x, y, ...] with the tile 1 across and y going down. */
export function layers(bytes, wanted) {
  const found = {};
  const r = new Reader(bytes);
  while (r.more) {
    const tag = r.varint();
    if (tag !== 26) {
      r.skip(tag & 7);
      continue;
    }
    const bytes = r.field();
    const name = nameOf(new Reader(bytes));
    if (!wanted || wanted.has(name)) found[name] = features(new Reader(bytes));
  }
  return found;
}

const text = (bytes) => new TextDecoder().decode(bytes);

function nameOf(r) {
  while (r.more) {
    const tag = r.varint();
    if (tag === 10) return text(r.field());
    r.skip(tag & 7);
  }
  throw new Error("a layer has no name");
}

function features(r) {
  const [keys, values, raw] = [[], [], []];
  let extent = 4096;
  while (r.more) {
    const tag = r.varint();
    if (tag === 18) raw.push(r.field());
    else if (tag === 26) keys.push(text(r.field()));
    else if (tag === 34) values.push(value(new Reader(r.field())));
    else if (tag === 40) extent = r.varint();
    else r.skip(tag & 7);
  }
  return raw.map((bytes) => feature(new Reader(bytes), keys, values, extent));
}

function value(r) {
  const tag = r.varint();
  if (tag === 10) return text(r.field());
  if (tag === 21) return r.view.getFloat32(r.at, true);
  if (tag === 25) return r.view.getFloat64(r.at, true);
  if (tag === 32 || tag === 40) return r.varint();
  if (tag === 48) return signed(r.varint());
  if (tag === 56) return r.varint() === 1;
  return null;
}

function feature(r, keys, values, extent) {
  const properties = {};
  let [lines, area] = [[], false];
  while (r.more) {
    const tag = r.varint();
    if (tag === 18) {
      const pairs = new Reader(r.field());
      while (pairs.more) properties[keys[pairs.varint()]] = values[pairs.varint()];
    } else if (tag === 24) {
      area = r.varint() === 3;
    } else if (tag === 34) {
      lines = shape(new Reader(r.field()), extent);
    } else r.skip(tag & 7);
  }
  return { properties, lines, area };
}

function shape(r, extent) {
  const lines = [];
  let [x, y] = [0, 0];
  while (r.more) {
    const command = r.varint();
    if ((command & 7) === 7) {
      lines.at(-1).push(lines.at(-1)[0], lines.at(-1)[1]); // close the ring
      continue;
    }
    for (let n = Math.floor(command / 8); n > 0; n--) {
      if ((command & 7) === 1) lines.push([]);
      x += signed(r.varint());
      y += signed(r.varint());
      lines.at(-1).push(x / extent, y / extent);
    }
  }
  return lines;
}
