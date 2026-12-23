// The page where someone with internet picks an area and gets its street map file for Roost.

import { ground, places, Source } from "../ui/map.js";
import { openMap } from "../ui/pmtiles.js";
import { across, down, openBig } from "./cut.js";

// The whole world's street map, from OpenStreetMap: https://source.coop/protomaps/openstreetmap
const WORLD = "https://s3.us-west-2.amazonaws.com/us-west-2.opendata.source.coop/protomaps/openstreetmap/v4.pmtiles";
const MOST_KM = 1000; // past this even finding the size takes long
const MOST_BYTES = 500e6; // the file is put together in this computer's memory
const TRIES = 3;
const [TILE, CLOSEST, LEAST_BOX, STEP] = [256, 16, 60, 10];
const HANDLED = "button, #box, canvas";

const $ = (id) => document.getElementById(id);
const [map, canvas, box, get] = [$("map"), $("ground"), $("box"), $("get")];
const css = getComputedStyle(document.documentElement);
const colour = (name) => css.getPropertyValue(`--${name}`);
const clamp = (n, low, high) => Math.max(low, Math.min(high, n));
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

const view = { x: 0.5, y: 0.4, zoom: 0 }; // the middle, 0 to 1 across and down the world, and how close
const area = { left: 0.25, right: 0.75, top: 0.12, bottom: 0.88 }; // the box, as parts of the map on screen
let opening = null; // the big file being opened
let world = null; // and once it is open
let found = null; // what the box needs, once that is known
let named = [];
let stopped = null; // while a map is being fetched: whether to stop

/** Ask for part of the world's map. `version` makes sure every part is of the same edition. */
async function ask(offset, length, version, priority = "high") {
  for (let left = TRIES - 1; ; left--) {
    try {
      const reply = await fetch(WORLD, { priority, headers: { Range: `bytes=${offset}-${offset + length - 1}`, ...(version && { "If-Match": version }) } });
      if (reply.status !== 206) throw new Error(`the map's server answered ${reply.status}`);
      return { reply, bytes: new Uint8Array(await reply.arrayBuffer()) };
    } catch (e) {
      if (!left) throw e;
      await wait(1000);
    }
  }
}

async function open() {
  const { reply, bytes } = await ask(0, 16384); // the header and the first directory
  const [version, size] = [reply.headers.get("ETag"), Number(reply.headers.get("Content-Range").split("/")[1])];
  // The size is worth more than the picture, so what it needs goes first.
  const read = (priority) => async (offset, length) =>
    offset + length <= bytes.length ? bytes.slice(offset, offset + length) : (await ask(offset, length, version, priority)).bytes;
  return { big: await openBig(read("high")), tiles: new Source(openMap(read("low"), size), draw) };
}

const worldSize = () => TILE * 2 ** view.zoom; // the whole world, in pixels

/** The box in degrees. */
function edges() {
  const size = worldSize();
  const lon = (part) => (view.x + ((part - 0.5) * map.clientWidth) / size) * 360 - 180;
  const lat = (part) => (Math.atan(Math.sinh(Math.PI * (1 - 2 * (view.y + ((part - 0.5) * map.clientHeight) / size)))) * 180) / Math.PI;
  return { west: lon(area.left), east: lon(area.right), north: lat(area.top), south: lat(area.bottom) };
}

let resting = true; // nothing has moved for a moment
let asked = 0;
function draw() {
  asked ||= requestAnimationFrame(() => {
    asked = 0;
    paint();
  });
}

function paint() {
  const [w, h] = [map.clientWidth, map.clientHeight];
  for (const side of ["left", "top"]) box.style[side] = `${area[side] * 100}%`;
  box.style.right = `${(1 - area.right) * 100}%`;
  box.style.bottom = `${(1 - area.bottom) * 100}%`;
  canvas.width = w * devicePixelRatio;
  canvas.height = h * devicePixelRatio;
  const g = canvas.getContext("2d");
  g.scale(devicePixelRatio, devicePixelRatio);
  g.lineJoin = "round";
  g.fillStyle = colour("water");
  g.fillRect(0, 0, w, h);
  const file = world?.tiles.file;
  if (!file) return;

  const size = worldSize();
  const [left, top] = [view.x * size - w / 2, view.y * size - h / 2];
  const at = ({ z, x, y }) => {
    const side = size / 2 ** z;
    return (u, v) => [(x + u) * side - left, (y + v) * side - top];
  };
  const tiles = (z) => {
    const side = size / 2 ** z;
    const all = [];
    for (let x = Math.max(0, Math.floor(left / side)); x < Math.min(2 ** z, (left + w) / side); x++) {
      for (let y = Math.max(0, Math.floor(top / side)); y < Math.min(2 ** z, (top + h) / side); y++) all.push({ z, x, y, across: x });
    }
    return all;
  };
  const come = (t) => world.tiles.tiles.get(`${t.z}/${t.x}/${t.y}`);
  const z = Math.min(Math.floor(view.zoom), file.maxZoom);
  // New tiles are asked for only once the map rests, so those passed on the way do not hold them up.
  const wanted = tiles(z);
  const here = world.tiles.take(resting ? wanted : wanted.filter(come));
  if (here.length < wanted.length) {
    // Until they are all here, the closest coarser ones that are.
    for (let coarse = z - 1; coarse >= 0; coarse--) {
      const under = tiles(coarse).filter(come);
      if (!under.length) continue;
      ground(g, at, world.tiles.take(under), colour);
      break;
    }
  }
  ground(g, at, here, colour);
  named = places(here, at);
  label(g, z < 4 ? places(here, at, "country") : named);
}

function label(g, names) {
  g.font = "700 14px Atkinson";
  g.textAlign = "center";
  g.lineWidth = 4;
  g.strokeStyle = colour("land");
  g.fillStyle = colour("muted");
  const taken = [];
  for (const { name, x, y } of names) {
    const half = g.measureText(name).width / 2 + 6;
    if (taken.some((t) => Math.abs(t.x - x) < t.half + half && Math.abs(t.y - y) < 20)) continue;
    taken.push({ x, y, half });
    g.strokeText(name, x, y);
    g.fillText(name, x, y);
  }
}

function say(size, note, button = "Get this map", ready = false) {
  $("size").textContent = size;
  $("more").textContent = note;
  get.textContent = button;
  get.disabled = !ready;
}

const about = (n) => (n < 10 ? Math.max(1, Math.round(n)) : Number(n.toPrecision(2))).toLocaleString("en");
const megabytes = (bytes) => (bytes < 1e9 ? `About ${about(bytes / 1e6)} MB` : `About ${(bytes / 1e9).toFixed(1)} GB`);

let latest = 0;
/** The map or the box has moved: draw it, and find the new size once it rests. */
async function moved() {
  const turn = ++latest;
  found = null;
  const [w, h] = [map.clientWidth, map.clientHeight];
  view.zoom = clamp(view.zoom, Math.log2(Math.max(w, h) / TILE), CLOSEST);
  const [half, tall] = [w / 2 / worldSize(), h / 2 / worldSize()];
  view.x = clamp(view.x, half, 1 - half);
  view.y = clamp(view.y, tall, 1 - tall);
  draw();
  const where = edges();
  const [middle, wide] = [((where.north + where.south) / 2) * (Math.PI / 180), (where.east - where.west) * 111.195];
  const km = wide * Math.cos(middle);
  const high = (where.north - where.south) * 111.195;
  const far = Math.max(km, high) > MOST_KM;
  const span = `About ${about(km)} km across`;
  if (far) say("Zoom in to your area", "The box is too big for one file.");
  else say("Working out the size", span);
  resting = false;
  if (world) await wait(200);
  if (turn !== latest) return;
  resting = true;
  draw();
  try {
    world = await (opening ??= open());
    if (far || turn !== latest) return;
    const answer = await world.big.measure(where, () => turn === latest);
    if (!answer || turn !== latest) return;
    if (answer.bytes > MOST_BYTES) return say(megabytes(answer.bytes), "Too big for one file. Make the box smaller.");
    found = answer;
    say(megabytes(answer.bytes), span, "Get this map", true);
  } catch {
    if (turn === latest) lost();
  }
}

function lost() {
  opening = world = found = null;
  say("The map could not be reached", "Check this computer's internet connection.", "Try again", true);
}

async function fetchMap() {
  const [size, stop] = [megabytes(found.bytes), { now: false }];
  const inside = named.find(({ x, y }) => {
    const [across, down] = [x / map.clientWidth, y / map.clientHeight];
    return across > area.left && across < area.right && down > area.top && down < area.bottom;
  });
  const { north, west } = edges();
  const plain = inside?.name.normalize("NFKD").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  const name = `${plain || `map-${north.toFixed(2)}_${west.toFixed(2)}`}.pmtiles`;
  stopped = stop;
  document.body.classList.add("busy");
  const progress = (part) => {
    if (stop.now) throw new Error("stopped");
    say(`${Math.floor(part * 100)}%`, `${size}. Keep this page open.`, "Stop", true);
  };
  try {
    progress(0);
    const file = new Blob(await found.cut(progress));
    progress(1); // Stop may have been pressed while the file was put together
    const link = document.createElement("a");
    link.href = URL.createObjectURL(file);
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    say(`Saved ${name}`, "Carry it over on a USB stick, into Roost's maps folder.", "Get it again", true);
  } catch {
    if (stop.now) moved();
    else lost();
  } finally {
    stopped = null;
    document.body.classList.remove("busy");
  }
}

get.onclick = () => {
  if (stopped) stopped.now = true;
  else if (found) fetchMap();
  else moved();
};

/** Zoom by `steps`, keeping the place at these pixels where it is. */
function zoom(steps, px = map.clientWidth / 2, py = map.clientHeight / 2) {
  const [dx, dy, before] = [px - map.clientWidth / 2, py - map.clientHeight / 2, worldSize()];
  view.zoom = clamp(view.zoom + steps, 0, CLOSEST);
  view.x += dx / before - dx / worldSize();
  view.y += dy / before - dy / worldSize();
  moved();
}

/** Move what was taken hold of: a corner, the box, or the map under it. */
function shift(target, dx, dy) {
  const [x, y] = [dx / map.clientWidth, dy / map.clientHeight];
  const corner = target.dataset.corner?.split(" ");
  if (corner) {
    const [least, short] = [LEAST_BOX / map.clientWidth, LEAST_BOX / map.clientHeight];
    const [side, end] = corner;
    area[side] = side === "left" ? clamp(area.left + x, 0, area.right - least) : clamp(area.right + x, area.left + least, 1);
    area[end] = end === "top" ? clamp(area.top + y, 0, area.bottom - short) : clamp(area.bottom + y, area.top + short, 1);
  } else if (target === box) {
    const [right, below] = [clamp(x, -area.left, 1 - area.right), clamp(y, -area.top, 1 - area.bottom)];
    area.left += right;
    area.right += right;
    area.top += below;
    area.bottom += below;
  } else {
    view.x -= dx / worldSize();
    view.y -= dy / worldSize();
  }
  moved();
}

const held = new Map(); // fingers or the mouse on the map
map.onpointerdown = (e) => {
  if (stopped || e.button || e.target.closest(".zoom, a")) return;
  held.set(e.pointerId, { target: e.target.closest(HANDLED), ...spot(e) });
  map.setPointerCapture(e.pointerId);
};
function spot(e) {
  const { left, top } = map.getBoundingClientRect();
  return { x: e.clientX - left, y: e.clientY - top };
}
map.onpointermove = (e) => {
  const finger = held.get(e.pointerId);
  if (!finger) return;
  const now = spot(e);
  const [dx, dy] = [now.x - finger.x, now.y - finger.y];
  const other = [...held.values()].find((f) => f !== finger);
  if (other) {
    const apart = (f) => Math.max(1, Math.hypot(f.x - other.x, f.y - other.y));
    zoom(Math.log2(apart(now) / apart(finger)), (now.x + other.x) / 2, (now.y + other.y) / 2);
  } else shift(finger.target, dx, dy);
  Object.assign(finger, now);
};
map.onpointerup = map.onpointercancel = (e) => held.delete(e.pointerId);
map.addEventListener("wheel", (e) => {
  e.preventDefault();
  if (stopped) return;
  const { x, y } = spot(e);
  zoom(clamp(-e.deltaY / 300, -1, 1), x, y);
}, { passive: false });
map.onkeydown = (e) => {
  if (stopped) return;
  const way = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  if (way) {
    const by = e.target === canvas ? -4 * STEP : STEP; // the map goes the other way, so the view follows the arrow
    shift(e.target, way[0] * by, way[1] * by);
  } else if (e.key === "+" || e.key === "=") zoom(0.5);
  else if (e.key === "-") zoom(-0.5);
  else return;
  e.preventDefault();
};
$("closer").onclick = () => zoom(1);
$("wider").onclick = () => zoom(-1);
new ResizeObserver(() => !stopped && moved()).observe(map);
document.fonts.load("700 14px Atkinson").then(draw);
moved();
