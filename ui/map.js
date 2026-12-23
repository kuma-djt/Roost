// The ground under the tracks: the outline Roost comes with, and over it the street map file for
// this area when the node has one. Drawn in the same projection as the tracks, by range and
// bearing from the middle of the map, so the two always line up.

import { openMap } from "./pmtiles.js";

const EARTH_KM = 6371.0088; // the same as src/tracks.rs
const RAD = Math.PI / 180;
const EDGE = 85.05; // where map tiles end, north and south
const KEEP = 200; // tiles held of each file; one view needs at most a quarter of them
const SPARE = 64; // pixels drawn past every side of the box, so a small move only shifts the picture
const DRAWN = new Set(["earth", "landuse", "water", "roads", "places"]); // the layers that are used
const GREEN = new Set(["forest", "wood", "nature_reserve", "park", "scrub", "wetland", "national_park"]);
const BUILT = new Set(["residential", "commercial", "industrial", "aerodrome", "airfield", "military"]);
const ROADS = { highway: 2.6, aeroway: 2, major_road: 1.2 };

async function piece(path) {
  const reply = await fetch(path);
  if (!reply.ok) throw new Error("it could not be read from this node");
  return new Uint8Array(await reply.arrayBuffer());
}

/** A map file and the tiles of it already asked for. Calls `changed` once all it was waiting for have come. */
export class Source {
  constructor(opening, changed) {
    this.changed = changed;
    this.file = null;
    this.problem = null;
    this.tiles = new Map();
    this.waiting = 1;
    opening
      .then((file) => (this.file = file))
      .catch((e) => (this.problem = e.message))
      .finally(() => this.arrived());
  }
  arrived() {
    this.waiting--;
    if (!this.waiting) this.changed();
  }
  /** The tiles that are here; the rest are asked for, and drawn when they come. */
  take(wanted) {
    const here = [];
    for (const { z, x, y, across } of wanted) {
      const key = `${z}/${across}/${y}`;
      if (!this.tiles.has(key)) {
        this.tiles.set(key, null);
        this.waiting++;
        this.file.tile(z, across, y, DRAWN)
          .then((layers) => this.tiles.has(key) && this.tiles.set(key, layers))
          .catch(() => {}) // a hole in the file: the outline shows through it
          .finally(() => this.arrived());
      }
      const layers = this.tiles.get(key);
      this.tiles.delete(key);
      this.tiles.set(key, layers); // last in line to be let go
      if (layers) here.push({ z, x, y, layers });
    }
    for (const key of this.tiles.keys()) {
      if (this.tiles.size <= KEEP) break;
      this.tiles.delete(key);
    }
    return here;
  }
}

let changed = () => {};
let version = 0; // goes up when something new can be drawn
let outline = null;
const waiting = () => [outline, ...streets.values()].some((s) => s.waiting);
// Drawn again once, when the last of what was asked for has come, not for each file.
const source = (opening) => new Source(opening, () => waiting() || changed());
const streets = new Map(); // by path and size, so a file still being copied is opened again
const drawn = new WeakMap(); // the last picture in each box
const next = new WeakMap(); // the look each box is about to be drawn with

/**
 * The ground for one box: `{ canvas, credit, places, notes }`. `view` is the middle, the pixels in a
 * kilometre and the box's size. `redraw` is called when more of the map has been read.
 */
export function background(box, view, files, redraw) {
  changed = () => (version++, redraw());
  outline ??= source(piece("/outline.pmtiles").then((all) => openMap(async (at, length) => all.subarray(at, at + length), all.length)));
  const here = files.map((f) => ({ ...f, key: `${f.path} ${f.bytes}` }));
  for (const key of streets.keys()) if (!here.some((f) => f.key === key)) streets.delete(key);
  for (const { key, path, bytes } of here) {
    if (!streets.has(key)) streets.set(key, source(openMap((at, length) => piece(`${path}/${at}/${length}`), bytes)));
  }
  const { center, ...rest } = view;
  const look = JSON.stringify([rest, devicePixelRatio]);
  const key = JSON.stringify([look, version, here.map((f) => f.key)]);
  let last = drawn.get(box);
  let shift = last?.key === key ? moved(last.center, view) : null;
  const sources = here.map((f) => ({ name: f.name, source: streets.get(f.key) }));
  const fresh = !shift && last?.look !== look;
  const tiles = shift ? null : gather(view, sources);
  if (fresh && (next.get(box) !== look || waiting())) {
    // Someone asked for a new look at the map. Drawing the ground is slow, so what they tapped shows
    // first, over the last picture if it is still in the right place. The ground is drawn after that,
    // when its tiles are here.
    if (next.get(box) !== look) requestAnimationFrame(() => setTimeout(redraw));
    next.set(box, look);
    const fits = last && ["scale", "w", "h"].every((k) => last.view[k] === view[k]);
    shift = fits ? moved(last.center, view) : null;
    if (!shift) return { canvas: sea(view), places: [], notes: [], credit: "" };
  } else if (!shift) {
    last = { key, look, view, center, ...paint(tiles, sources) };
    drawn.set(box, last);
    next.delete(box);
    shift = [0, 0];
  }
  const [right, down] = shift;
  last.canvas.style.transform = `translate(${right - SPARE}px, ${down - SPARE}px)`;
  return { ...last, places: last.places.map((p) => ({ ...p, x: p.x + right - SPARE, y: p.y + down - SPARE })) };
}

/**
 * How far to shift a picture drawn around `from` so it is right around the view's middle, in pixels.
 * Null when it has to be drawn again: past the spare edge, or where shifting is half a pixel wrong.
 */
export function moved(from, { center, scale, w, h }) {
  const lat = center.lat_deg * RAD;
  const east = (((center.lon_deg - from.lon_deg + 540) % 360) - 180) * RAD * Math.cos(lat) * EARTH_KM * scale;
  const north = (center.lat_deg - from.lat_deg) * RAD * EARTH_KM * scale;
  const far = Math.hypot(east, north);
  const reach = Math.hypot(w, h) / 2 / scale / EARTH_KM;
  const wrong = far * (reach + far / scale / EARTH_KM) * (1 + Math.abs(Math.tan(lat)));
  return Math.max(Math.abs(east), Math.abs(north)) <= SPARE && wrong < 0.5 ? [-east, north] : null;
}

/** What stands in for the ground until it is drawn. */
function sea({ w, h }) {
  const canvas = document.createElement("canvas");
  Object.assign(canvas.style, { width: `${w}px`, height: `${h}px`, background: "var(--water)" });
  return canvas;
}

/** The tiles for a view and the spare edge round it. Those not here yet are asked for. */
function gather(box, files) {
  const view = { ...box, w: box.w + 2 * SPARE, h: box.h + 2 * SPARE };
  const { center } = view;
  const covers = ({ west, south, east, north }) => center.lon_deg >= west && center.lon_deg <= east && center.lat_deg >= south && center.lat_deg <= north;
  const [street] = files
    .map((f) => f.source)
    .filter((s) => s.file && covers(s.file))
    .sort((a, b) => b.file.maxZoom - a.file.maxZoom);
  const under = outline.file ? outline.take(tilesFor(outline.file, view)) : [];
  const over = street ? street.take(tilesFor(street.file, view)) : [];
  return { view, street, under, over };
}

function paint({ view, street, under, over }, files) {
  const { w, h } = view;
  const canvas = document.createElement("canvas");
  canvas.width = w * devicePixelRatio;
  canvas.height = h * devicePixelRatio;
  canvas.style.width = `${w}px`;
  canvas.style.height = `${h}px`;
  const g = canvas.getContext("2d");
  g.scale(devicePixelRatio, devicePixelRatio);
  g.lineJoin = "round";
  const css = getComputedStyle(document.documentElement);
  const colour = (name) => css.getPropertyValue(`--${name}`);
  const at = projection(view);

  g.fillStyle = colour("water");
  g.fillRect(0, 0, w, h);
  land(g, at, under, colour);
  coast(g, at, under, colour);
  ground(g, at, over, colour);

  const notes = files.filter((f) => f.source.problem).map((f) => [`${f.name} was not used:`, `${f.source.problem}.`]);
  if (!street && files.every((f) => !f.source.waiting)) {
    notes.unshift(["No detailed map for this area.", "This is the outline Roost comes with. Tracks and distances are still right."]);
  }
  const named = places(over.length ? over : under, at);
  return { canvas, notes, places: named, credit: over.length ? "© OpenStreetMap" : "Natural Earth" };
}

/** From a place in a tile to a place in the box. */
export function projection({ center, scale, w, h }) {
  const [sin0, cos0, lon0] = [Math.sin(center.lat_deg * RAD), Math.cos(center.lat_deg * RAD), center.lon_deg * RAD];
  return ({ z, x, y }) => {
    const size = 2 ** z;
    return (u, v) => {
      const lat = Math.atan(Math.sinh(Math.PI * (1 - (2 * (y + v)) / size)));
      const lon = (((x + u) / size) * 2 - 1) * Math.PI - lon0;
      const [sin, cos] = [Math.sin(lat), Math.cos(lat)];
      const [east, north] = [Math.sin(lon) * cos, cos0 * sin - sin0 * cos * Math.cos(lon)];
      const off = Math.hypot(east, north);
      if (off < 1e-12) return [w / 2, h / 2];
      const far = (Math.atan2(off, sin0 * sin + cos0 * cos * Math.cos(lon)) * EARTH_KM * scale) / off;
      return [w / 2 + east * far, h / 2 - north * far];
    };
  };
}

/** The tiles that cover the box, at the zoom where each is drawn 256 to 512 pixels wide if the file goes that deep. */
export function tilesFor(file, { center, scale, w, h }) {
  const reach = Math.min(Math.hypot(w, h) / 2 / scale / EARTH_KM, Math.PI); // as an angle
  const lat = center.lat_deg * RAD;
  const [south, north] = [lat - reach, lat + reach];
  const pole = south <= -Math.PI / 2 || north >= Math.PI / 2;
  const wide = pole ? Math.PI : Math.asin(Math.min(1, Math.sin(reach) / Math.cos(lat)));
  const down = (rad) => (1 - Math.asinh(Math.tan(Math.max(-EDGE * RAD, Math.min(EDGE * RAD, rad)))) / Math.PI) / 2;
  const middle = Math.min(Math.abs(lat), EDGE * RAD);
  const wish = Math.floor(Math.log2((2 * Math.PI * EARTH_KM * Math.cos(middle) * scale) / 256));
  for (let z = Math.max(file.minZoom, Math.min(file.maxZoom, wish)); ; z--) {
    const size = 2 ** z;
    const left = Math.floor((0.5 + (center.lon_deg * RAD - wide) / (2 * Math.PI)) * size);
    const right = Math.min(Math.floor((0.5 + (center.lon_deg * RAD + wide) / (2 * Math.PI)) * size), left + size - 1);
    const [top, bottom] = [Math.floor(down(north) * size), Math.floor(down(south) * size)];
    // Near a pole tiles are narrow and many: use bigger ones.
    if ((right - left + 1) * (bottom - top + 1) > KEEP / 4 && z > file.minZoom) continue;
    const tiles = [];
    for (let x = left; x <= right; x++) {
      for (let y = top; y <= bottom; y++) tiles.push({ z, x, y, across: ((x % size) + size) % size });
    }
    return tiles;
  }
}

function trace(g, at, lines) {
  for (const line of lines) {
    for (let i = 0; i < line.length; i += 2) {
      const [x, y] = at(line[i], line[i + 1]);
      if (i) g.lineTo(x, y);
      else g.moveTo(x, y);
    }
  }
}

/** Fill every area of one layer that `wants` it, in one go. */
export function fill(g, at, tiles, layer, wants, colour) {
  g.beginPath();
  g.fillStyle = colour;
  for (const tile of tiles) {
    const place = at(tile);
    for (const { properties, lines, area } of tile.layers[layer] ?? []) if (area && wants(properties.kind)) trace(g, place, lines);
  }
  g.fill();
}

const land = (g, at, tiles, colour) => fill(g, at, tiles, "earth", () => true, colour("land"));

/** The coastline of the outline, without the edges where a tile was cut. */
function coast(g, at, tiles, colour) {
  g.beginPath();
  g.strokeStyle = colour("coast");
  g.lineWidth = 1.5;
  const cut = (a, b) => a === b && (a < 0 || a > 1);
  for (const tile of tiles) {
    const place = at(tile);
    for (const { lines } of tile.layers.earth ?? []) {
      for (const line of lines) {
        for (let i = 2; i < line.length; i += 2) {
          const [ax, ay, bx, by] = line.slice(i - 2, i + 2);
          if (cut(ax, bx) || cut(ay, by)) continue;
          g.moveTo(...place(ax, ay));
          g.lineTo(...place(bx, by));
        }
      }
    }
  }
  g.stroke();
}

/** Street map tiles. Each replaces what is drawn below it, sea and all. */
export function ground(g, at, tiles, colour) {
  g.beginPath();
  for (const tile of tiles) trace(g, at(tile), [[0, 0, 1, 0, 1, 1, 0, 1, 0, 0]]);
  g.fillStyle = g.strokeStyle = colour("water");
  g.lineWidth = 1;
  g.fill();
  g.stroke();
  land(g, at, tiles, colour);
  fill(g, at, tiles, "landuse", (kind) => GREEN.has(kind), colour("green"));
  fill(g, at, tiles, "landuse", (kind) => BUILT.has(kind), colour("built"));
  fill(g, at, tiles, "water", () => true, colour("water"));
  g.strokeStyle = colour("road");
  for (const [kind, width] of Object.entries(ROADS)) {
    g.beginPath();
    g.lineWidth = width;
    for (const tile of tiles) {
      const place = at(tile);
      for (const { properties, lines } of tile.layers.roads ?? []) if (properties.kind === kind) trace(g, place, lines);
    }
    g.stroke();
  }
}

/** The towns in these tiles, or another `kind` of place, biggest first. */
export function places(tiles, at, kind = "locality") {
  const found = new Map();
  for (const tile of tiles) {
    const place = at(tile);
    for (const { properties: p, lines } of tile.layers.places ?? []) {
      const name = p["name:en"] ?? p.name;
      if (p.kind !== kind || !name || found.has(name)) continue;
      const [x, y] = place(...lines[0]);
      found.set(name, { name, x, y, size: p.population_rank ?? 0 });
    }
  }
  return [...found.values()].sort((a, b) => b.size - a.size).slice(0, 14);
}
