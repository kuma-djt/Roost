# Roost

Roost shows one person at one node a live map and track list from what [Pidgin](https://github.com/kuma-djt/pidgin) hears, and lets them change it by finishing a sentence, with no internet and nobody sitting beside them. It only displays: it sends nothing to any feed.

![Changing two words of the sentence to boats within 10 km, then opening the map and list, by day and by night](docs/look/demo.gif)

The demo's made-up tracks, moved to Honolulu, over a street map file (© OpenStreetMap).

## Status

Early, and not fit for operational use. It reads live feeds from Pidgin on the same machine, and plays recordings of them. It has not been run on a real Raspberry Pi.

## Try it

New to the Raspberry Pi? [docs/start.md](docs/start.md) goes from a blank card to a view you changed yourself.

On a Raspberry Pi (3, 4, 5 or Zero 2 W) where `uname -m` says `aarch64`:

```sh
curl -LO https://github.com/kuma-djt/Roost/releases/download/v0.1.0/roost-0.1.0-linux-arm64.tar.gz
tar -xzf roost-0.1.0-linux-arm64.tar.gz
cd roost-0.1.0-linux-arm64
./roost --registry examples/registry.fictional.json examples/demo.jsonl
```

There is nothing to install. For a node with no internet, download the file on another computer and carry it over. On an ordinary 64-bit Linux PC, use `linux-x86_64` in place of `linux-arm64`. The [release page](https://github.com/kuma-djt/Roost/releases) has each file's SHA-256 sum.

Open the address it prints in a browser on the same machine, tap the coloured words, and press Show my view. The demo is three minutes of made-up aircraft, boats and drones in the middle of the Atlantic, so its map is open sea ([examples/record_demo.py](examples/record_demo.py)).

`--registry` is the marking registry your Pidgin uses: Roost checks every record again with Pidgin's own code, and that needs it. `--settings` names the settings file (`roost.json` if you don't), `--maps` the folder for street map files (`maps`), and `--port` the port (7878). Several recordings can be given at once.

To build it instead, on Linux or macOS with a stable [Rust toolchain](https://rustup.rs), run `cargo build --release`. The program is `target/release/roost`.

## Live feeds

Roost reads what `pidgin-adapt --listen` prints, one `--live` for each feed. That needs a [Pidgin release](https://github.com/kuma-djt/pidgin/releases) newer than v0.2.0, which does not have `--listen`. With Pidgin's folder unpacked beside Roost's, in bash, from Roost's folder, for drones and boats:

```sh
pidgin=../pidgin-<version>-linux-arm64/pidgin-adapt
marks="--registry examples/registry.fictional.json"
./roost $marks \
  --live <($pidgin --adapter mavlink $marks --context examples/context.fictional.json --listen udp:0.0.0.0:14550) \
  --live <($pidgin --adapter ais $marks --context examples/context.fictional.json --listen udp:0.0.0.0:10110)
```

The registry and the context are made-up ones; use your own. The context holds the marking Pidgin puts on what it hears.

A radar (`cat048`) never says where it stands. Give its place under `sensor_sites` in the context, as [Pidgin's adapters README](https://github.com/kuma-djt/pidgin/blob/main/adapters/README.md#running-it) shows, or its detections are counted and not drawn.

To restart one feed without restarting Roost, use a named pipe: `mkfifo ais.pipe`, give Roost `--live ais.pipe`, and run `pidgin-adapt ... > ais.pipe`. When a `pidgin-adapt` stops, the page says which feed has gone and fades its tracks; when another opens the pipe and sends, they come back.

## What it does with what it hears

- **Fading goes by position.** "Last heard" is the time since a track's last position. A later message without one does not make an old position look fresh.
- **Faded tracks don't stretch the map.** When it fits everything, it fits what is still heard. A faded track past its edge stays in the list, and is counted under it.
- **A stopped Roost looks stopped.** If Roost doesn't answer the page for about four seconds, the page says so, every track fades and the ages keep counting.
- **An hour of silence takes a track off.** It leaves the map and the list, is counted under the list, and comes back when it is heard again. The track the map follows stays.
- **Missing is said, never guessed.** A height is a number with its reference, or "not sent", "not known" or "held back". A track with no position is counted under the list, not drawn.
- **A detection is not a track.** What a radar or a SAPIENT sensor reports is drawn by what the report knows: a cross where something is, a wedge when only its direction is known (running off the map, because the distance is not known), a dashed circle when only its distance is. Each sensor has one row under the tracks with how many it has reported lately; tap it to see which are its own. The words beside a cross are the source's.
- **Nothing is dropped quietly.** What Pidgin rejected, and any record Pidgin's checks refuse here, is counted with its reason under "See why".
- **Colour never says friend or foe.** Kinds differ by shape.
- **The map comes from this node.** A world outline is built in, and a street map file for your area goes over it once you copy one on: [docs/maps.md](docs/maps.md).

The choices are kept in one file: [docs/settings.md](docs/settings.md).

## Known limits

- **Streets need a map file.** Without one for the area, Roost shows coastlines and larger towns only: [docs/maps.md](docs/maps.md).
- **The node's position is typed in decimal degrees.** Pidgin's records do not say where the node is. MGRS is not read.
- **Markings are not shown.** Roost checks each record's releasability marking but does not put it on the screen.
- **Names are found by guessing which field holds one** (`shipname`, `name`, `flight`, `callsign`), because Pidgin does not declare a name.
- **Ages trust the clock.** "Last heard" compares the arrival time Pidgin wrote with the clock now. A Pi with no clock battery shows everything as old, or leaves it off, when its clock is first set, until each track is heard again. If the clock is set back, a silent track looks fresh for as long as the step.
- **Detections are counted by report.** A radar that gives every report a new ID counts one thing again on every sweep, and leaves a trail of crosses behind it if it moves. They go once they are older than the fading time. Roost keeps the newest 500 from each sensor, and shows a full count as `500+`.
- **Pidgin's newest feeds are counted, not drawn.** KrakenSDR, Batear and VolAnti sensors get a row and a count, and nothing on the map.
- **On a small screen names can cover crosses.** Tracks' and sensors' names come first when there is no clear room.
- **Ordinary drone traffic counts as rejected.** Pidgin reads only a drone's position messages; the rest are in the count under the list.
- **Two receivers on one feed count as one.** The page says a feed has stopped only when both have.
- **Only this machine can open the page.** It listens on 127.0.0.1.

## How fast it is

[ci/speed.py](ci/speed.py) times every step from a feed message reaching Pidgin to it showing on the page, with made-up aircraft and a real Chromium. On a Raspberry Pi with its desktop running, from this folder, with Pidgin's main branch checked out beside it:

```sh
cargo build --release
(cd ../pidgin/core && cargo build --release)
python3 ci/speed.py target/release/roost ../pidgin/core/target/release/pidgin-adapt --window
```

To time it with a street map too, add `--maps <folder> --at <latitude,longitude>` with a place the map covers. It prints one table, beside the targets for a Pi 5 with 100 tracks: a new position on the screen within a quarter of a second, a tap answered within a tenth, and the first view within a second of opening the page. No number has been taken on a Pi yet.

## Working on it

Read [docs/standing-rules.md](docs/standing-rules.md) and [docs/intent.md](docs/intent.md) first. The look is in `ui/`, and is the owner's.

## License

[Apache 2.0](LICENSE). The typeface is Atkinson Hyperlegible Next, under the [SIL Open Font License](ui/atkinson-LICENSE.txt). The built-in outline is made from [Natural Earth](https://www.naturalearthdata.com/), which is public domain. Street map files are not part of Roost and keep their own licence.
