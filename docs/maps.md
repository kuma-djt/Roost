# Maps

Roost draws two things under the tracks. Neither uses a network.

- **The outline** is built in: the world's coastlines and larger towns. It works anywhere.
- **A street map file** adds roads, water, green areas and more towns for one area. Copy as many as you like into the `maps` folder beside where Roost runs (or the folder named with `--maps`). Roost finds a new file within a second or two, with no restart, and uses the one that holds the middle of the map.

With no file for the area, Roost shows the outline and says so.

## Make a street map file

Someone with internet does this once per area, on any computer, then carries the file over on a USB stick.

1. Get the free [`pmtiles` tool](https://github.com/protomaps/go-pmtiles/releases).
2. Pick the newest build at [maps.protomaps.com/builds](https://maps.protomaps.com/builds) and copy its address.
3. Cut out your area. The four numbers are its west, south, east and north edges in decimal degrees:

   ```sh
   pmtiles extract <address of the build> oahu.pmtiles --bbox=-158.87,20.4,-156.93,22.2
   ```

| Area | Size, from the March 2026 data |
|---|---|
| Honolulu, 40 km across | 8 MB |
| Oahu, 200 km across, mostly sea | 12 MB |
| San Diego, 200 km across | 127 MB |

Add `--maxzoom=12` for a smaller file with less detail up close.

Roost reads vector [PMTiles](https://github.com/protomaps/PMTiles) version 3 files with the [Protomaps basemap](https://docs.protomaps.com/basemaps/layers) layers. A file it cannot use is named on the map, with the reason.

## Licences

Street map files made this way hold OpenStreetMap data, under the [Open Database License](https://www.openstreetmap.org/copyright). Roost shows "© OpenStreetMap" on the map while it uses one; keep that credit on any picture you share. The outline is [Natural Earth](https://www.naturalearthdata.com/), public domain, built by [tools/make_outline.py](../tools/make_outline.py).
