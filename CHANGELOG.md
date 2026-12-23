# Changelog

## v0.1.0

First alpha. Not fit for operational use, and not yet run on a physical Raspberry Pi: read the [known limits](README.md#known-limits) first.

Roost shows one person at one node a live map and track list from what [Pidgin](https://github.com/kuma-djt/pidgin) hears, with no internet. It only displays.

**To try it on a Raspberry Pi** with a 64-bit OS, download `roost-0.1.0-linux-arm64.tar.gz` below and follow [Try it](README.md#try-it). There is nothing to install or build, and the made-up demo needs no Pidgin.

**Live feeds need Pidgin newer than v0.2.0**, for `pidgin-adapt --listen`.

- **Change the view by finishing a sentence.** Tap a coloured word to pick what to show, where the middle is, how far out, and when a track fades. The choices are one file that can be copied to another node: [docs/settings.md](docs/settings.md).
- **Ten kinds of feed on the map**, with nothing to set up per feed: ADS-B, AIS, MAVLink, Remote ID, CoT, KLV, MeshCore, ASTERIX CAT048 and CAT062, and SAPIENT.
- **Old data never looks live.** Tracks fade when they go quiet, and the page says so when a feed stops or Roost itself does.
- **What Pidgin rejected is counted, with the reason.**
- **Maps come from the node.** A world outline is built in; add a street map file for your area: [docs/maps.md](docs/maps.md).

Known gaps:

- Pidgin's newest feeds (KrakenSDR, Batear, VolAnti) get a row and a count for each sensor, but nothing on the map yet.
- There are downloads for 64-bit Linux only, on ARM and x86. On a Mac, build from source.
