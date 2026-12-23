# Roost

Roost shows one person at one node a live map and track list from what [Pidgin](https://github.com/kuma-djt/pidgin) hears, and lets them change it by finishing a sentence, with no internet and nobody sitting beside them. It only displays: it sends nothing to any feed.

![The map and the list, side by side](docs/look/view.png)

The demo's made-up tracks, moved to Honolulu, over a street map file (© OpenStreetMap).

## Status

Early, and not fit for operational use. It plays recordings made by Pidgin's `pidgin-adapt` at the speed they were heard; it does not read a live feed yet. It has not been run on a real Raspberry Pi.

## Try it

You need a stable [Rust toolchain](https://rustup.rs).

```sh
cargo run --release -- --registry examples/registry.fictional.json examples/demo.jsonl
```

Open the address it prints in a browser on the same machine, tap the coloured words, and press Show my view. The demo is three minutes of made-up aircraft, boats and drones in the middle of the Atlantic, so its map is open sea ([examples/record_demo.py](examples/record_demo.py)).

`--registry` is the marking registry your Pidgin uses: Roost checks every record again with Pidgin's own code, and that needs it. `--settings` names the settings file (`roost.json` if you don't), `--maps` the folder for street map files (`maps`), and `--port` the port (7878). Several recordings can be given at once.

## What it does with what it hears

- **Fading goes by position.** "Last heard" is the time since a track's last position. A later message without one does not make an old position look fresh.
- **Missing is said, never guessed.** A height is a number with its reference, or "not sent", "not known" or "held back". A track with no position is counted under the list, not drawn.
- **Nothing is dropped quietly.** What Pidgin rejected, and any record Pidgin's checks refuse here, is counted with its reason under "See why".
- **Colour never says friend or foe.** Kinds differ by shape.
- **The map comes from this node.** A world outline is built in, and a street map file for your area goes over it once you copy one on: [docs/maps.md](docs/maps.md).

The choices are kept in one file: [docs/settings.md](docs/settings.md).

## Known limits

- **Streets need a map file.** Without one for the area, Roost shows coastlines and larger towns only: [docs/maps.md](docs/maps.md).
- **The node's position is typed in decimal degrees.** Pidgin's records do not say where the node is. MGRS is not read.
- **Markings are not shown.** Roost checks each record's releasability marking but does not put it on the screen.
- **Names are found by guessing which field holds one** (`shipname`, `name`, `flight`, `callsign`), because Pidgin does not declare a name.
- **Only this machine can open the page.** It listens on 127.0.0.1.

## Working on it

Read [docs/standing-rules.md](docs/standing-rules.md) and [docs/intent.md](docs/intent.md) first. The look is in `ui/`, and is the owner's.

## License

[Apache 2.0](LICENSE). The typeface is Atkinson Hyperlegible Next, under the [SIL Open Font License](ui/atkinson-LICENSE.txt). The built-in outline is made from [Natural Earth](https://www.naturalearthdata.com/), which is public domain. Street map files are not part of Roost and keep their own licence.
