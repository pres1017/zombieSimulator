"""Download one US county from OpenStreetMap (Overpass API), with a local cache.

Only public map data is requested: the county boundary, roads, buildings,
water, land use, places and points of interest. Results are cached as JSON
under maps/<slug>/osm/ so a map is downloaded once.
"""
from __future__ import annotations

import json
import time
import urllib.parse
import urllib.request
from pathlib import Path

ENDPOINTS = ["https://overpass-api.de/api/interpreter", "https://overpass.private.coffee/api/interpreter"]
USER_AGENT = "zombiesim-map-builder/0.1 (offline county simulation)"

ROAD_RE = ("motorway|motorway_link|trunk|trunk_link|primary|primary_link|secondary|secondary_link|"
           "tertiary|tertiary_link|unclassified|residential|living_street|track|service")


def queries(county: str, state: str) -> dict:
    area = (f'area["name"="{state}"]["admin_level"="4"]->.st;'
            f'area["name"="{county}"]["admin_level"="6"](area.st)->.a;')
    head = "[out:json][timeout:600];"
    return {
        "boundary": head + (f'area["name"="{state}"]["admin_level"="4"]->.st;'
                            f'rel["name"="{county}"]["admin_level"="6"]["boundary"="administrative"](area.st);out geom;'),
        "roads": head + area + f'way["highway"~"^({ROAD_RE})$"](area.a);out geom;',
        "buildings": head + area + 'way["building"](area.a);out geom;',
        "water": head + area + ('(way["natural"="water"](area.a);rel["natural"="water"](area.a);'
                                'way["landuse"="reservoir"](area.a);rel["landuse"="reservoir"](area.a);'
                                'way["waterway"~"^(river|stream|canal)$"](area.a););out geom;'),
        "landuse": head + area + 'way["landuse"~"^(residential|commercial|retail|industrial|farmland|farmyard|meadow|forest)$"](area.a);out geom;',
        "pois": head + area + ('(node["amenity"](area.a);way["amenity"](area.a);node["shop"](area.a);way["shop"](area.a);'
                               'node["office"](area.a);way["office"](area.a);node["tourism"~"^(hotel|motel)$"](area.a);'
                               'way["tourism"~"^(hotel|motel)$"](area.a);node["leisure"~"^(marina|slipway)$"](area.a);'
                               'way["leisure"~"^(marina|slipway)$"](area.a);node["man_made"~"^(water_well|silo)$"](area.a););out center tags;'),
        "places": head + area + ('(node["place"~"^(city|town|village|hamlet|island|islet)$"](area.a);'
                                 'way["place"~"^(island|islet)$"](area.a););out center tags;'),
    }


def fetch(county: str, state: str, cache_dir: Path, verbose: bool = True) -> dict:
    cache_dir.mkdir(parents=True, exist_ok=True)
    out = {}
    for name, q in queries(county, state).items():
        path = cache_dir / f"{name}.json"
        if path.exists():
            out[name] = json.loads(path.read_text(encoding="utf-8"))
            continue
        data = None
        for attempt in range(4):
            url = ENDPOINTS[attempt % len(ENDPOINTS)]
            try:
                if verbose:
                    print(f"  downloading {name} from {url.split('/')[2]} ...", flush=True)
                req = urllib.request.Request(url, data=urllib.parse.urlencode({"data": q}).encode(),
                                             headers={"User-Agent": USER_AGENT})
                with urllib.request.urlopen(req, timeout=900) as r:
                    raw = r.read()
                if not raw.lstrip().startswith(b"{"):
                    raise ValueError(raw[:400].decode("utf-8", "replace"))
                data = json.loads(raw)
                break
            except Exception as ex:  # retry on rate limits and timeouts
                if verbose:
                    print(f"    failed ({type(ex).__name__}: {ex}); retrying", flush=True)
                time.sleep(20 * (attempt + 1))
        if data is None:
            raise RuntimeError(f"could not download {name}")
        path.write_text(json.dumps(data), encoding="utf-8")
        if verbose:
            print(f"    {len(data.get('elements', [])):,} elements, {path.stat().st_size / 1e6:.1f} MB", flush=True)
        out[name] = data
        time.sleep(3)
    return out
