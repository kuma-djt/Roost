// Draws what Roost answers. Ranges, bearings, fading and the settings rules are worked out in
// Rust; this page only asks, draws and sends back the settings a person picked.

import { background } from "./map.js";

const $ = (id) => document.getElementById(id);

// What to call a feed, and its shape. A feed not listed here still shows, by its own name.
const KINDS = {
  adsb: { one: "Aircraft", many: "aircraft", shape: "aircraft" },
  cat062: { one: "Radar track", many: "radar tracks", shape: "aircraft" },
  ais: { one: "Boat", many: "boats", shape: "boat" },
  mavlink: { one: "Drone", many: "drones", shape: "drone" },
  klv: { one: "Video drone", many: "video drones", shape: "drone" },
  meshcore: { one: "Mesh node", many: "mesh nodes", shape: "node" },
  cot: { one: "TAK track", many: "TAK tracks", shape: "other" },
  remoteid: { one: "Remote ID drone", many: "Remote ID drones", shape: "drone" },
  cat048: { many: "radar detections" },
  sapient: { many: "sensor detections" },
};
const kind = (feed) => KINDS[feed] ?? { one: feed, many: feed, shape: "other" };
const SHAPES = {
  aircraft: "M0 -11 L8 9 L0 4 L-8 9 Z",
  boat: "M0 -11 C6 -5 6 4 5 9 L-5 9 C-6 4 -6 -5 0 -11 Z",
  drone: "M0 -9 L9 0 L0 9 L-9 0 Z",
  node: "M-6.5 -6.5 H6.5 V6.5 H-6.5 Z",
  other: "M0 -8 A8 8 0 1 1 0 8 A8 8 0 1 1 0 -8 Z",
};
const TURNS = new Set(["aircraft", "boat"]);

let answer = null; // the last good answer from Roost
let answeredAt = 0; // when it came, on the page's own clock
let draft = null; // the settings being asked about, or null while looking at the view
let open = "show"; // the question that is open
let typed = null; // a node position being typed: { lat, lon } as text
let picked = null; // the track or sensor picked on the map or in the list
let asked = 0; // counts requests, so a slow answer never overwrites a newer one
let waiting = null; // stops the request still unanswered, when a newer one replaces it
let pressed = 0; // while a button is held down: when to stop waiting for it to come up
let problem = ""; // why what a person last asked for was refused, shown until they ask for something else

// ---- Talking to Roost

const PATIENCE = 3000; // ms; Roost answers within a second even when there is no news

/** True when `answer` is new, false when something is wrong, null when a newer request took over. */
async function ask(method, path, settings) {
  const turn = ++asked;
  waiting?.abort();
  const request = (waiting = new AbortController());
  const late = setTimeout(() => request.abort(), PATIENCE);
  if (!path.includes("?after=")) problem = "";
  let reply, body;
  try {
    reply = await fetch(path, {
      method,
      signal: request.signal,
      headers: settings && { "Content-Type": "application/json" },
      body: settings && JSON.stringify(settings),
    });
    body = await reply.json();
  } catch {
    if (turn !== asked) return null;
    waiting = null;
    trouble("Roost has stopped answering. What you see is no longer up to date. Start Roost again on this machine.");
    if (answer) {
      answer = outdated();
      draw();
    }
    return false;
  } finally {
    clearTimeout(late);
  }
  if (turn !== asked) return null;
  waiting = null;
  if (!reply.ok) {
    trouble((problem = body.problems.join("\n")));
    return false;
  }
  answer = body;
  answeredAt = performance.now();
  const said = problem ? [problem] : [];
  if (body.maps_problem) said.push(`Roost ${body.maps_problem}.`);
  if (body.refused.length) said.push(`The settings file was not used:\n${body.refused.join("\n")}\nIt is kept as it is until you press Show my view.`);
  const { stopped, never_heard: never } = body.source.live ?? { stopped: [], never_heard: [] };
  if (stopped.length) said.push(`Pidgin has stopped sending ${and(stopped.map((f) => kind(f).many))}. What you see of them is no longer up to date.`);
  if (never.length) said.push(`Nothing came from ${and(never)} before it ended. The terminal Pidgin was started from says why.`);
  trouble(said.join("\n"));
  return true;
}

/** The last answer once Roost has gone quiet: everything in it is as old as it is now, and none of it is live. */
function outdated() {
  const more = Math.round((performance.now() - answeredAt) / 1000);
  answeredAt += more * 1000;
  const old = (list) => list.map((one) => ({ ...one, age_s: one.age_s + more, quiet: true }));
  const { tracks, sensors, feeds } = answer.view;
  const view = { ...answer.view, tracks: old(tracks), sensors: old(sensors), feeds: feeds.map((f) => ({ ...f, hearing: false })) };
  return { ...answer, view };
}

/** Ask for the view now, or with `after`, once there is something newer than that version. */
const refresh = (after = "") => (draft ? ask("POST", `/api/view${after}`, draft) : ask("GET", `/api/view${after}`));

async function follow() {
  // What a person just asked for is answered first.
  const got = waiting ? null : await refresh(answer ? `?after=${answer.version}` : "");
  const began = performance.now();
  if (got) {
    if (!draft && !answer.answered) startAsking();
    draw();
  }
  // Ten times a second at most, and slower where drawing is slow, so taps are still answered.
  const rest = Math.max(100, 3 * (performance.now() - began));
  setTimeout(follow, got === false ? 1000 : rest);
}

function trouble(text) {
  if ($("trouble").textContent === text) return; // a screen reader reads it out each time it is set
  $("trouble").textContent = text;
  $("trouble").hidden = !text;
}

// ---- Small builders

function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attributes)) {
    if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
    else node.setAttribute(k, v);
  }
  node.append(...children);
  return node;
}

function svg(tag, attributes = {}, ...children) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attributes)) node.setAttribute(k, v);
  node.append(...children);
  return node;
}

/** Redraw a part of the page without losing the keyboard's place in it. */
function replace(parent, ...children) {
  const key = parent.contains(document.activeElement) && document.activeElement.dataset.key;
  parent.replaceChildren(...children);
  if (key) parent.querySelector(`[data-key="${CSS.escape(key)}"]`)?.focus();
}

const nameOf = (t) => t.name ?? `${kind(t.feed).one} ${t.native_id}`;
/** Pidgin's ID for a sensor, without the feed's name, and a long one cut to what tells two apart. */
const sensorName = (s) => {
  const id = s.id.replace(`${s.feed}:`, "");
  return `${s.radar ? "Radar" : "Sensor"} ${/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(id) ? id.slice(0, 8) : id}`;
};
const labelOf = ({ text, confidence }) => (confidence === null ? text : `${text}, ${Math.round(confidence * 100)}%`);
const count = (n, one, many = one + "s") => `${n} ${n === 1 ? one : many}`;
const km = (n) => (n < 100 ? n.toFixed(1) : n.toFixed(0)) + " km";
const degrees = (n) => `${String(Math.round(n) % 360).padStart(3, "0")}°`;
const age = (s) => (s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s` : `${Math.floor(s / 3600)} h`);
/** Whether range and bearing are from somewhere a person chose, not from the middle of whatever is heard. */
const measured = () => answer.settings.center !== "middle";
const and = (words) => (words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`);

// ---- The sentence and its questions

const QUESTIONS = ["show", "range", "center", "fade"];

function startAsking() {
  draft = answer.settings;
  open = "show";
  typed = null;
}

const words = {
  show: () => (draft.show === "all" ? "everything" : and(draft.show.map((f) => kind(f).many))),
  range: () => (draft.range_km === "fit" ? "any distance" : `${draft.range_km} km`),
  center: () => {
    if (draft.center === "middle") return "the middle of the tracks";
    if (!draft.center.follow) return "this node";
    const track = answer.view.tracks.find((t) => t.id === draft.center.follow);
    return track ? nameOf(track) : draft.center.follow;
  },
  fade: () => (draft.fade_after_s % 60 ? `${draft.fade_after_s} seconds` : count(draft.fade_after_s / 60, "minute")),
};

function set(change) {
  draft = { ...draft, ...change };
  draw();
  refresh().then((ok) => ok && draw());
}

function blank(name) {
  const attributes = { class: "blank", "data-key": name, "aria-expanded": open === name, "aria-controls": "question" };
  return el("button", { ...attributes, onclick: () => ((open = name), draw()) }, words[name]());
}

function choice(key, title, detail, on, pick) {
  return el("button", { class: "choice", "data-key": key, "aria-pressed": on, onclick: pick }, el("strong", {}, title), el("span", {}, detail));
}

const questions = {
  show: {
    text: "What do you want to see?",
    choices() {
      const every = answer.view.feeds;
      const sum = (what) => every.reduce((n, f) => n + f[what], 0);
      const heard = ({ tracks, sensors }) => and([...(tracks || !sensors ? [count(tracks, "track")] : []), ...(sensors ? [count(sensors, "sensor")] : [])]);
      const toggle = (feed) => {
        const now = draft.show === "all" ? [] : draft.show;
        const next = every.map((f) => f.feed).filter((f) => now.includes(f) !== (f === feed));
        set({ show: next.length ? next : "all" });
      };
      return [
        choice("all", "Everything", heard({ tracks: sum("tracks"), sensors: sum("sensors") }), draft.show === "all", () => set({ show: "all" })),
        ...every.map((f) => {
          const many = kind(f.feed).many;
          const detail = f.hearing ? heard(f) : "not heard now";
          return choice(f.feed, many[0].toUpperCase() + many.slice(1), detail, draft.show !== "all" && draft.show.includes(f.feed), () => toggle(f.feed));
        }),
      ];
    },
  },
  range: {
    text: "How far out do you want to see?",
    choices() {
      // Round distances, up to the first that holds everything heard.
      const { tracks, sensed_km, center } = answer.view;
      const far = tracks.map((t) => t.range_km ?? 0);
      const farthest = Math.max(sensed_km, ...far);
      const steps = [1, 2, 5, 10, 20, 50, 100, 200, 500];
      const last = steps.findIndex((s) => s >= farthest);
      const end = last < 0 ? steps.length : Math.max(last + 1, 3);
      const offer = new Set(steps.slice(end - 3, end));
      if (draft.range_km !== "fit") offer.add(draft.range_km);
      // With no middle there is nothing to measure from, so how many are within reach is not known.
      const within = (r) => (tracks.length && !center ? STATES.unknown : count(far.filter((d) => d <= r).length, "track"));
      return [
        ...[...offer].sort((a, b) => a - b).map((r) => choice(`km${r}`, `${r} km`, within(r), draft.range_km === r, () => set({ range_km: r }))),
        choice("fit", "Any distance", "Fits them all", draft.range_km === "fit", () => set({ range_km: "fit" })),
      ];
    },
  },
  center: {
    text: "Where is the middle of your map?",
    choices() {
      const { center } = draft;
      const here = typed || center.lat_deg !== undefined;
      const tracks = [...answer.view.tracks].sort((a, b) => nameOf(a).localeCompare(nameOf(b)));
      const parts = [
        choice("middle", "The middle of the tracks", "Moves as they move", center === "middle" && !typed, () => ((typed = null), set({ center: "middle" }))),
        choice("here", "This node", "You type where it is", Boolean(here), () => {
          typed = { lat: String(center.lat_deg ?? ""), lon: String(center.lon_deg ?? "") };
          draw();
          document.querySelector("[data-key=lat]").focus({ preventScroll: true });
          showTyped();
        }),
      ];
      if (tracks.length) {
        parts.push(choice("follow", "One of the tracks", "The map follows it", Boolean(center.follow) && !typed, () => {
          typed = null;
          set({ center: { follow: tracks[0].id } });
          showTyped();
        }));
      }
      if (here) parts.push(typeNode());
      else if (center.follow) parts.push(pickTrack(tracks));
      return parts;
    },
  },
  fade: {
    text: "When should a track that has gone silent fade?",
    choices: () =>
      [...new Set([60, 120, 300, 600, draft.fade_after_s])].sort((a, b) => a - b).map((s) =>
        choice(`s${s}`, s % 60 ? `${s} seconds` : count(s / 60, "minute"), "after it was last heard", draft.fade_after_s === s, () => set({ fade_after_s: s })),
      ),
  },
};

/** Bring what a choice opened out from behind the bar at the bottom. */
const showTyped = () => document.querySelector(".typed").scrollIntoView({ block: "nearest" });

/** The position being typed, or null while it is not one. */
function typedPosition() {
  const [lat_deg, lon_deg] = [typed.lat, typed.lon].map((v) => (v.trim() ? Number(v) : NaN));
  return Math.abs(lat_deg) <= 90 && Math.abs(lon_deg) <= 180 ? { lat_deg, lon_deg } : null;
}

function typeNode() {
  typed ??= { lat: String(draft.center.lat_deg), lon: String(draft.center.lon_deg) };
  const box = (key, label, example) =>
    el("label", {}, label, el("input", {
      "data-key": key, value: typed[key], placeholder: example, inputmode: "text", autocomplete: "off", "aria-describedby": "typed-help",
      oninput: (e) => {
        typed[key] = e.target.value;
        const center = typedPosition();
        if (center) set({ center });
        $("typed-help").textContent = center ? "The map is using this position." : TYPE_HELP;
      },
    }));
  return el("div", { class: "typed" }, box("lat", "Latitude", "10.0"), box("lon", "Longitude", "-30.0"),
    el("p", { id: "typed-help" }, typedPosition() ? "The map is using this position." : TYPE_HELP));
}
const TYPE_HELP = "Type both in decimal degrees. South and west are negative.";

function pickTrack(tracks) {
  const select = el("select", { "data-key": "track", onchange: (e) => set({ center: { follow: e.target.value } }) },
    ...tracks.map((t) => el("option", { value: t.id }, nameOf(t))));
  if (!tracks.some((t) => t.id === draft.center.follow)) select.prepend(el("option", { value: draft.center.follow }, `${draft.center.follow} (not heard)`));
  select.value = draft.center.follow;
  return el("div", { class: "typed" }, el("label", {}, "Track", select));
}

function drawAsk() {
  replace($("sentence"), "Show me ", blank("show"), " within ", blank("range"), " of ", blank("center"), " and fade anything not heard for ", blank("fade"));
  // Someone typing or choosing from a list is not interrupted by the next answer.
  if (!["INPUT", "SELECT"].includes(document.activeElement.tagName) || $("question").dataset.open !== open) {
    $("question").dataset.open = open;
    if ($("question-text").textContent !== questions[open].text) $("question-text").textContent = questions[open].text;
    replace($("choices"), ...questions[open].choices());
  }
  // It keeps its room when it goes, so a second tap on it does not land on Cancel.
  $("next").style.visibility = open === QUESTIONS.at(-1) ? "hidden" : "";
  $("cancel").hidden = !answer.answered; // the first time, there is no view to go back to
  drawMap($("preview"), false);
}

// ---- The map

/** Ring distances: a round step that gives three to five rings. */
function rings(radius) {
  const unit = 10 ** Math.floor(Math.log10(radius / 3));
  const step = [1, 2, 5, 10].map((m) => m * unit).findLast((s) => radius / s >= 3);
  return Array.from({ length: Math.floor(radius / step + 1e-9) }, (_, i) => Number(((i + 1) * step).toPrecision(3)));
}

function symbol(track) {
  const { shape } = kind(track.feed);
  return svg("path", { class: "sym", d: SHAPES[shape], transform: `rotate(${TURNS.has(shape) ? (track.course_deg ?? 0) : 0})` });
}

const sensorSymbol = () => [
  svg("circle", { class: "sym", r: 2.6, cy: 5 }),
  svg("path", { class: "cross", d: "M-5 0 A7 7 0 0 1 5 0 M-9 -4 A12.5 12.5 0 0 1 9 -4" }),
];

/** Draw a sensor and what it sensed: a cross where something is, a wedge the way it is, a circle as far
    as it is. Returns where the crosses are, and the names to write with where each belongs. */
function drawSensor(picture, s, spot, scale, labels) {
  const at = s.at && spot(s.at);
  const [crosses, names] = [[], []];
  const group = svg("g", { class: `sensor${s.quiet ? " quiet" : ""}` });
  for (const { label, mark } of s.drawn) {
    let by;
    if (mark.at) crosses.push((by = spot(mark.at)));
    else if (mark.between) {
      const [from, a, b] = [mark.between.from, ...mark.between.ends].map(spot);
      group.append(svg("path", { class: "wedge", d: `M${a.x} ${a.y} L${from.x} ${from.y} L${b.x} ${b.y}` }));
      const [x, y] = [(a.x + b.x) / 2 - from.x, (a.y + b.y) / 2 - from.y];
      const far = 110 / Math.hypot(x, y);
      by = { x: from.x + x * far, y: from.y + y * far };
    } else {
      const from = spot(mark.away.from);
      const r = mark.away.km * scale;
      group.append(svg("circle", { class: "away", cx: from.x, cy: from.y, r }));
      by = { x: from.x, y: from.y + r };
    }
    if (label) names.push({ name: labelOf(label), at: by });
  }
  if (labels && at && s.id === picked) {
    group.append(svg("path", { class: "tie", d: crosses.map(({ x, y }) => `M${at.x} ${at.y} L${x} ${y}`).join("") }));
  }
  const d = crosses.map(({ x, y }) => `M${x - 5} ${y - 5} l10 10 m0 -10 l-10 10`).join("");
  group.append(svg("path", { class: "cross under", d }), svg("path", { class: "cross", d }));
  if (at) {
    const mast = svg("g", { class: "mast", transform: `translate(${at.x} ${at.y})` }, ...sensorSymbol());
    if (labels && s.id === picked) mast.append(svg("circle", { class: "picked-ring", r: 21 }));
    mast.append(svg("circle", { r: 22, fill: "transparent" }));
    mast.addEventListener("click", () => pick(s.id));
    group.append(mast);
  }
  picture.append(group);
  return { s, at, crosses, names };
}

/** Draw the map in `box`. Returns how many tracks are past its edges, which only faded ones can be when it fits them all. */
function drawMap(box, labels) {
  const { center, radius_km: radius, tracks, sensors } = answer.view;
  const { width: w, height: h } = box.getBoundingClientRect();
  if (!w || !h) return 0;
  if (!center) {
    const follow = answer.settings.center.follow;
    const why = follow ? `${follow} has not been heard with a position yet, so the map has no middle.` : "Listening. Nothing with a position has been heard yet.";
    replace(box, el("p", {}, why));
    return 0;
  }
  const [cx, cy] = [w / 2, h / 2];
  const scale = (Math.min(w, h) / 2 - 30) / radius;
  const text = (x, y, words, more = {}) => svg("text", { x, y, ...more }, words);
  const picture = svg("svg", { role: "img", "aria-label": "Map of the tracks, north up. The list beside it has the same tracks, and the sensors." });
  const taken = []; // boxes already drawn on, so names never cover each other
  const apart = (a, b) => a.x + a.w < b.x || b.x + b.w < a.x || a.y + a.h < b.y || b.y + b.h < a.y;
  const free = (b) => taken.every((t) => apart(b, t));
  const under = background(box, { center, scale, w, h, night: isNight() }, answer.maps, redraw);
  const step = rings(radius)[0];
  if (measured()) {
    picture.append(svg("path", { class: "ring", d: `M${cx} 0 V${h} M0 ${cy} H${w}` }));
    for (const r of rings(radius)) {
      picture.append(svg("circle", { class: "ring", cx, cy, r: r * scale }));
      picture.append(text(cx, cy + r * scale + 4, `${r} km`, { class: "scale", "text-anchor": "middle" }));
      taken.push({ x: cx - 22, y: cy + r * scale - 9, w: 44, h: 18 });
    }
    picture.append(text(cx + 8, 20, "North"));
    if (!answer.settings.center.follow) {
      picture.append(svg("circle", { class: "here", cx, cy, r: 6 }), text(cx - 11, cy + 5, "You", { "text-anchor": "end" }));
      taken.push({ x: cx - 42, y: cy - 9, w: 50, h: 18 });
    }
  }
  taken.push({ x: 0, y: h - 48, w: step * scale + 24, h: 48 }, { x: w - 130, y: h - 26, w: 130, h: 26 });

  const spot = ({ range_km, bearing_deg }) => {
    const a = (bearing_deg * Math.PI) / 180;
    return { x: cx + range_km * scale * Math.sin(a), y: cy - range_km * scale * Math.cos(a) };
  };
  const sensed = sensors.filter((s) => s.drawn.length || s.at).map((s) => drawSensor(picture, s, spot, scale, labels));
  const placed = tracks.filter((t) => t.inside).map((t) => ({ t, ...spot(t) }));
  for (const { x, y } of placed) taken.push({ x: x - 9, y: y - 9, w: 18, h: 18 });
  for (const { t, x, y } of placed) {
    const group = svg("g", { class: `track${t.quiet ? " quiet" : ""}`, transform: `translate(${x} ${y})` });
    if (t.course_deg !== null && t.speed_mps !== null) {
      const a = (t.course_deg * Math.PI) / 180;
      const far = 14 + Math.min(t.speed_mps, 210) * 0.16;
      group.append(svg("path", { class: "course", d: `M0 0 l${far * Math.sin(a)} ${-far * Math.cos(a)}` }));
    }
    if (labels && t.id === picked) group.append(svg("circle", { class: "picked-ring", r: 21 }));
    group.append(symbol(t), svg("circle", { r: 22, fill: "transparent" }));
    group.addEventListener("click", () => pick(t.id));
    picture.append(group);
  }
  if (labels) {
    for (const { s, at } of sensed) if (at) taken.push({ x: at.x - 11, y: at.y - 11, w: 22, h: 22 });
    const crosses = sensed.flatMap((s) => s.crosses).map(({ x, y }) => ({ x: x - 6, y: y - 6, w: 12, h: 12 }));
    /** Write a name beside a place, clear of the crosses: a detection's always, the others' if it can be. What finds no room is left out. */
    const label = (name, { x, y }, gap, east = false, look = "") => {
      const long = name.length * 9.5 + 4;
      const [right, left, below, above] = [
        { x: x + gap, y: y - 9 }, { x: x - gap - long, y: y - 9, anchor: "end" },
        { x: x - long / 2, y: y + gap - 4, anchor: "middle" }, { x: x - long / 2, y: y - gap - 16, anchor: "middle" },
      ].map((s) => ({ ...s, w: long, h: 18 }));
      const open = (east ? [below, above, left, right] : [right, left, below, above]).filter(
        (s) => s.x > 0 && s.x + long < w && s.y > 0 && s.y + 18 < h && free(s),
      );
      const spot = open.find((s) => crosses.every((c) => apart(s, c))) ?? (look ? null : open[0]);
      if (!spot) return;
      taken.push(spot);
      const at = spot.x + { end: long, middle: long / 2 }[spot.anchor] || spot.x;
      picture.append(text(at, spot.y + 14, name, { class: look, "text-anchor": spot.anchor ?? "start" }));
    };
    // The picked one's name goes first, so it always has room; then tracks, sensors and what they sensed.
    const names = [
      ...placed.map(({ t, x, y }) => ({ id: t.id, name: nameOf(t), at: { x, y }, east: t.course_deg > 45 && t.course_deg < 135 })),
      ...sensed.filter((s) => s.at).map(({ s, at }) => ({ id: s.id, name: sensorName(s), at })),
    ];
    for (const n of names.sort((a, b) => (b.id === picked) - (a.id === picked))) label(n.name, n.at, n.id === picked ? 26 : 16, n.east);
    const said = []; // a thing reported again and again in one place is named once
    for (const { name, at } of sensed.flatMap((s) => s.names)) {
      if (said.some((o) => o.name === name && Math.hypot(o.at.x - at.x, o.at.y - at.y) < 60)) continue;
      said.push({ name, at });
      label(name, at, 11, false, "sensed-name");
    }
    taken.push(...crosses);
  }
  for (const { name, x, y } of under.places) {
    const long = name.length * 8 + 4;
    const spot = { x: x - long / 2, y: y - 9, w: long, h: 18 };
    if (spot.x < 0 || spot.x + long > w || spot.y < 0 || spot.y + 18 > h || !free(spot)) continue;
    taken.push(spot);
    picture.append(text(x, y + 5, name, { class: "place", "text-anchor": "middle" }));
  }
  const bar = el("div", { class: "bar" }, `${step} km`);
  bar.style.width = `${step * scale}px`; // set here, not as an attribute, which the page's own rules refuse
  replace(box, under.canvas, picture, bar, el("div", { class: "credit" }, under.credit));
  if (labels && under.notes) sayAboutMap(under.notes);
  return placed.filter(({ x, y }) => x < 0 || x > w || y < 0 || y > h).length;
}

/** Say what is wrong with the map above it, not on it, where the words would hide tracks. */
function sayAboutMap(found) {
  const notes = found.map(([strong, rest]) => el("p", {}, el("strong", {}, strong), ` ${rest}`));
  if ($("map-notes").textContent === notes.map((n) => n.textContent).join("")) return;
  $("map-notes").replaceChildren(...notes);
  $("map-notes").hidden = !notes.length;
  redraw(); // the map is another size now
}

const redraw = () => answer && draw();

// ---- The list

function pick(id) {
  picked = picked === id ? null : id;
  draw();
}

const STATES = { unknown: "not known", absent: "not sent", withheld: "held back" };

const rows = new Map(); // each track's row, kept so that only what differs is changed

function put(node, words, look) {
  if (node.textContent !== words) node.textContent = words;
  if (node.className !== look) node.className = look;
}

function makeRow(t) {
  const icon = svg("svg", { width: 24, height: 24, viewBox: "-12 -12 24 24", "aria-hidden": true }, symbol({ ...t, course_deg: 0 }));
  const name = el("span");
  const button = el("button", { class: "row-button", title: `${kind(t.feed).one}, ${t.id}`, onclick: () => pick(t.id) }, icon, name);
  const cells = Array.from({ length: 4 }, () => el("td"));
  return { feed: t.feed, line: el("tr", {}, el("th", { scope: "row" }, button), ...cells), button, icon, name, cells };
}

function fillRow({ line, button, icon, name, cells }, t) {
  const height = typeof t.height === "string" ? STATES[t.height] : `${Math.round(t.height.known.value_m).toLocaleString("en")} m ${t.height.known.reference ?? ""}`;
  const on = t.id === picked;
  if ((line.className === "picked") !== on) line.className = on ? "picked" : "";
  button.ariaPressed = on;
  if (icon.classList.contains("quiet") !== t.quiet) icon.classList.toggle("quiet", t.quiet);
  put(name, nameOf(t), "");
  put(cells[0], t.range_km === null ? "–" : km(t.range_km), "from-here");
  put(cells[1], t.bearing_deg === null || t.id === answer.settings.center.follow ? "–" : degrees(t.bearing_deg), "from-here");
  put(cells[2], height, typeof t.height === "string" ? "height soft" : "height");
  put(cells[3], age(t.age_s), t.quiet ? "soft" : "");
}

function drawRows(tracks) {
  const body = $("rows");
  const focused = body.contains(document.activeElement) && document.activeElement;
  const gone = new Set(rows.keys());
  let next = body.firstChild; // the row that is where the next track's row belongs
  for (const t of tracks) {
    gone.delete(t.id);
    let row = rows.get(t.id);
    if (row?.feed !== t.feed) {
      if (next === row?.line) next = next?.nextSibling;
      row?.line.remove();
      rows.set(t.id, (row = makeRow(t)));
    }
    fillRow(row, t);
    if (next && next !== row.line && next.nextSibling === row.line) {
      // The one in the way moved down the list. Taking it out saves moving everyone it passed.
      next.remove();
      next = row.line;
    }
    if (next === row.line) next = next.nextSibling;
    else body.insertBefore(row.line, next);
  }
  for (const id of gone) {
    rows.get(id).line.remove();
    rows.delete(id);
  }
  // A row that moved lost the keyboard's place in it.
  if (focused && focused.isConnected && focused !== document.activeElement) focused.focus({ preventScroll: true });
}

function drawSensors(sensors) {
  replace($("sensors"), ...sensors.map((s) => {
    const on = s.id === picked;
    const icon = svg("svg", { class: s.quiet ? "quiet" : "", width: 24, height: 24, viewBox: "-12 -12 24 24", "aria-hidden": true }, ...sensorSymbol());
    const button = el("button", { class: "row-button", "data-key": s.id, "aria-pressed": on, title: s.id, onclick: () => pick(s.id) }, icon, el("span", {}, sensorName(s)));
    return el("tr", { class: on ? "picked" : "" }, el("th", { scope: "row" }, button),
      el("td", { class: "from-here" }, s.at ? km(s.at.range_km) : "–"), el("td", { class: "from-here" }, s.at ? degrees(s.at.bearing_deg) : "–"),
      el("td", {}, `${s.count}${s.more ? "+" : ""}`), el("td", { class: s.quiet ? "soft" : "" }, age(s.age_s)));
  }));
  $("sensing").hidden = !sensors.length;
}

function drawLook() {
  const { tracks, sensors, feeds, no_position: lost, gone, not_tracks: other, rejected } = answer.view;
  const { show } = answer.settings;
  const missing = feeds.filter((f) => !f.hearing && show !== "all" && show.includes(f.feed)).map((f) => kind(f.feed).many);
  const { recording } = answer.source;
  $("hearing").textContent = [
    ...(recording ? [recording.ended ? "Recording ended" : "Playing a recording"] : []),
    `${recording ? "hearing" : "Hearing"} ${count(feeds.filter((f) => f.hearing).length, "feed")}`,
    ...(missing.length ? [`not hearing ${and(missing)}`] : []),
  ].join(", ");
  const off = drawMap($("map"), true);
  $("look").classList.toggle("unmeasured", !measured());
  drawRows(tracks.filter((t) => t.inside));
  drawSensors(sensors);
  const outside = tracks.filter((t) => !t.inside).length;
  const nowhere = sensors.reduce((n, s) => n + s.no_place, 0);
  const refused = rejected.reduce((n, r) => n + r.count, 0);
  const notes = [
    outside && `${count(outside, "track")} farther out than ${answer.settings.range_km} km.`,
    gone && `${count(gone, "track")} left off after an hour of silence.`,
    off && answer.settings.range_km === "fit" && `${count(off, "faded track is", "faded tracks are")} off the map.`,
    lost && `${lost} heard with no position.`,
    nowhere && `${count(nowhere, "detection")} with nothing to place ${nowhere === 1 ? "it" : "them"} by.`,
    other && `${other} heard that ${other === 1 ? "is not a track" : "are not tracks"}.`,
    refused && `${count(refused, "message")} rejected.`,
  ].filter(Boolean);
  replace($("note"), notes.join(" ") + " ", ...(refused ? [el("button", { class: "quiet-button", "data-key": "why", onclick: showWhy }, "See why")] : []));
}

function showWhy() {
  $("reasons").replaceChildren(...answer.view.rejected.map((r) =>
    el("li", {}, el("strong", {}, `${r.count} from ${r.feed}: ${r.code.replaceAll("_", " ")}`), el("br"), r.detail)));
  $("why").showModal();
}

function draw() {
  // Drawing makes new buttons, and a press that began on an old one would be lost.
  if (performance.now() < pressed) return;
  $("ask").hidden = !draft;
  $("look").hidden = Boolean(draft);
  if (draft) drawAsk();
  else drawLook();
}

// ---- Buttons that are always there

$("next").addEventListener("click", () => {
  open = QUESTIONS[QUESTIONS.indexOf(open) + 1];
  draw();
});
/** Leave the questions for the view Roost answered with. */
function showLook() {
  draft = null;
  draw();
  $("change").focus(); // the button that was pressed has gone, and the keyboard's place with it
}
$("cancel").addEventListener("click", async () => {
  if (await ask("GET", "/api/view")) showLook();
});
$("show-view").addEventListener("click", async () => {
  if (typed && !typedPosition()) {
    open = "center";
    draw();
    $("typed-help").textContent = `Nothing was saved yet. ${TYPE_HELP}`;
    document.querySelector("[data-key=lat]").focus();
    $("typed-help").scrollIntoView({ block: "nearest" });
    return;
  }
  if (await ask("PUT", "/api/settings", draft)) showLook();
});
$("change").addEventListener("click", () => {
  startAsking();
  draw();
  document.querySelector(".blank").focus();
});
const isNight = () => document.documentElement.classList.contains("night");
function night(on) {
  document.documentElement.classList.toggle("night", on);
  $("night").textContent = on ? "Day" : "Night";
  redraw();
}
$("night").addEventListener("click", () => night(!isNight()));
night(matchMedia("(prefers-color-scheme: dark)").matches);
addEventListener("resize", redraw);
// Not for longer than a press takes: one that ends outside the window must not freeze the map.
addEventListener("pointerdown", () => (pressed = performance.now() + 1000), true);
for (const over of ["pointerup", "pointercancel"]) addEventListener(over, () => (pressed = 0), true);
follow();
