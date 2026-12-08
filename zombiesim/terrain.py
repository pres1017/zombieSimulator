"""Elevation for a map, from free open data: AWS Terrain Tiles ("terrarium" PNG tiles).

Each tile is 256 x 256 pixels of Web Mercator; a pixel's height in metres is
R * 256 + G + B / 256 - 32768. At zoom 12 a pixel is about 32 m across at this
latitude, finer than the map's 50 m grid. Tiles are cached under the map's
folder (terrain/<z>/<x>/<y>.png), so a county is downloaded once.

The grid it makes (`elev`, float32 metres, the same shape and orientation as the
water grid: row 0 is the south edge) is only drawn by the viewer for now; the
simulation does not read it.
"""
from __future__ import annotations

import io
import math
import time
import urllib.request
from pathlib import Path

import numpy as np

TILE_URL = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png"
USER_AGENT = "zombiesim-map-builder/0.1 (offline county simulation)"
ZOOM = 12


def _tile_xy(lat, lon, z: int):
    """Fractional tile coordinates (Web Mercator)."""
    n = 2.0 ** z
    lat = np.radians(np.asarray(lat, np.float64))
    x = (np.asarray(lon, np.float64) + 180.0) / 360.0 * n
    y = (1.0 - np.log(np.tan(lat) + 1.0 / np.cos(lat)) / math.pi) / 2.0 * n
    return x, y


def _decode(png: bytes) -> np.ndarray:
    from PIL import Image                    # only the map builder needs it
    a = np.asarray(Image.open(io.BytesIO(png)).convert("RGB"), np.float32)
    return a[..., 0] * 256.0 + a[..., 1] + a[..., 2] / 256.0 - 32768.0


def fetch_tile(z: int, x: int, y: int, cache_dir: Path, verbose: bool = False) -> np.ndarray:
    p = Path(cache_dir) / str(z) / str(x) / f"{y}.png"
    if not p.exists():
        url = TILE_URL.format(z=z, x=x, y=y)
        for k in range(4):
            try:
                req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
                with urllib.request.urlopen(req, timeout=60) as r:
                    data = r.read()
                break
            except OSError:
                if k == 3:
                    raise
                time.sleep(2.0 * (k + 1))
        p.parent.mkdir(parents=True, exist_ok=True)
        tmp = p.with_suffix(".tmp")
        tmp.write_bytes(data)
        tmp.replace(p)
        if verbose:
            print(f"  terrain tile {z}/{x}/{y}", flush=True)
    return _decode(p.read_bytes())


def sample(lat, lon, cache_dir: Path, z: int = ZOOM, verbose: bool = False) -> np.ndarray:
    """Elevation (m) at each point, bilinear between tile pixels."""
    tx, ty = _tile_xy(lat, lon, z)
    gx, gy = tx * 256.0 - 0.5, ty * 256.0 - 0.5            # pixel centres
    x0t, x1t = int(np.floor(gx.min() / 256)), int(np.floor((gx.max() + 1) / 256))
    y0t, y1t = int(np.floor(gy.min() / 256)), int(np.floor((gy.max() + 1) / 256))
    mosaic = np.zeros(((y1t - y0t + 1) * 256, (x1t - x0t + 1) * 256), np.float32)
    for ty_ in range(y0t, y1t + 1):
        for tx_ in range(x0t, x1t + 1):
            t = fetch_tile(z, tx_, ty_, cache_dir, verbose)
            mosaic[(ty_ - y0t) * 256:(ty_ - y0t + 1) * 256, (tx_ - x0t) * 256:(tx_ - x0t + 1) * 256] = t
    px, py = gx - x0t * 256, gy - y0t * 256
    h, w = mosaic.shape
    ix = np.clip(np.floor(px).astype(np.int64), 0, w - 2)
    iy = np.clip(np.floor(py).astype(np.int64), 0, h - 2)
    fx, fy = np.clip(px - ix, 0, 1), np.clip(py - iy, 0, 1)
    top = mosaic[iy, ix] * (1 - fx) + mosaic[iy, ix + 1] * fx
    bot = mosaic[iy + 1, ix] * (1 - fx) + mosaic[iy + 1, ix + 1] * fx
    return (top * (1 - fy) + bot * fy).astype(np.float32)


def grid(projection: dict, nx: int, ny: int, cell: float, cache_dir: Path, source=None,
         verbose: bool = False) -> np.ndarray:
    """The elevation of every grid cell's centre, [ny, nx] (row 0 the south edge). `source(lat, lon)`
    replaces the tiles (tests)."""
    xs = (np.arange(nx) + 0.5) * cell
    ys = (np.arange(ny) + 0.5) * cell
    X, Y = np.meshgrid(xs, ys)
    lat, lon = to_latlon(projection, X.ravel(), Y.ravel())
    if source is not None:
        e = np.asarray(source(lat, lon), np.float32)
    else:
        e = sample(lat, lon, Path(cache_dir), verbose=verbose)
    return e.reshape(ny, nx).astype(np.float32)


def to_latlon(projection: dict, x, y):
    """Map metres back to latitude and longitude (the inverse of osm_build.Projector.xy)."""
    p = projection
    lon = (np.asarray(x, np.float64) - p["ox"]) / p["kx"] + p["minlon"]
    lat = (np.asarray(y, np.float64) - p["oy"]) / p["ky"] + p["minlat"]
    return lat, lon
