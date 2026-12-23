"""Make ui/outline.pmtiles: the world's coastlines and larger towns, which Roost shows where a node has no map file.

    pip install pmtiles==3.8.2 mapbox-vector-tile==2.3.0 shapely==2.2.0
    python3 tools/make_outline.py ui/outline.pmtiles

The source is Natural Earth, which is public domain. Layers and fields are named as in a Protomaps basemap,
so the page draws this file and a street map file with the same code.
"""

import gzip
import json
import sys
import urllib.request

import mapbox_vector_tile
import numpy as np
from pmtiles.tile import Compression, TileType, zxy_to_tileid
from pmtiles.writer import Writer
from shapely import STRtree, box, make_valid, transform
from shapely.geometry import shape

SOURCE = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/v5.1.2/geojson/{}.geojson"
MAX_ZOOM = 6  # Natural Earth's finest scale, 1:10 million, has no more detail than this.
EXTENT = 4096
EDGE = 85.0511287  # where a square web map ends


def features(name):
    with urllib.request.urlopen(SOURCE.format(name)) as reply:
        return json.load(reply)["features"]


def flat(points):
    """Longitude and latitude to the unit square of a web map, y growing north."""
    lat = np.radians(points[:, 1].clip(-EDGE, EDGE))
    return np.column_stack([(points[:, 0] + 180) / 360, 0.5 + np.arcsinh(np.tan(lat)) / (2 * np.pi)])


def parts(geometry):
    return getattr(geometry, "geoms", [geometry])


land = [
    make_valid(transform(part, flat))
    for name in ("ne_10m_land", "ne_10m_minor_islands")
    for f in features(name)
    for part in parts(shape(f["geometry"]))
]
towns = [
    (transform(shape(f["geometry"]), flat), {"kind": "locality", "name": p["name"], "population_rank": p["rank_max"]}, p["min_zoom"])
    for f in features("ne_10m_populated_places_simple")
    for p in [f["properties"]]
]

tiles = {}
for z in range(MAX_ZOOM + 1):
    size = 1 / 2**z
    simple = [g.simplify(size / 1024) for g in land]
    shown = [t for t in towns if t[2] <= z + 1 or z == MAX_ZOOM]
    land_near, towns_near = STRtree(simple), STRtree([t[0] for t in shown])
    for x in range(2**z):
        for y in range(2**z):
            west, south = x * size, 1 - (y + 1) * size
            bounds = (west, south, west + size, south + size)
            around = box(west - size / 64, south - size / 64, west + size * 65 / 64, south + size * 65 / 64)
            earth = [simple[i].intersection(around) for i in land_near.query(around)]
            layers = [
                {"name": "earth", "features": [
                    {"geometry": p, "properties": {"kind": "earth"}}
                    for g in earth for p in parts(g) if p.geom_type == "Polygon" and not p.is_empty
                ]},
                {"name": "places", "features": [
                    {"geometry": shown[i][0], "properties": shown[i][1]}
                    for i in sorted(towns_near.query(box(*bounds)))
                ]},
            ]
            tile = mapbox_vector_tile.encode(
                [l for l in layers if l["features"]], default_options={"quantize_bounds": bounds, "extents": EXTENT}
            )
            tiles[zxy_to_tileid(z, x, y)] = gzip.compress(tile, 9, mtime=0)

with open(sys.argv[1], "wb") as out:
    writer = Writer(out)
    for tile_id in sorted(tiles):
        writer.write_tile(tile_id, tiles[tile_id])
    whole = {"min_lon_e7": -1800000000, "min_lat_e7": -850511287, "max_lon_e7": 1800000000, "max_lat_e7": 850511287}
    writer.finalize(
        {"tile_type": TileType.MVT, "tile_compression": Compression.GZIP, "center_zoom": 0, "center_lon_e7": 0,
         "center_lat_e7": 0, **whole},
        {"name": "Roost outline", "attribution": "Natural Earth",
         "vector_layers": [{"id": "earth", "fields": {"kind": "String"}},
                           {"id": "places", "fields": {"kind": "String", "name": "String", "population_rank": "Number"}}]},
    )
