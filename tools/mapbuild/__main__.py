"""Build a county's map, once; runs then load it.

    python tools/mapbuild build --county "Navarro County" --state Texas --out maps/navarro
    python tools/mapbuild crop --map maps/navarro --box 48000,16000,76000,44000 \
        --name "East Navarro" --seat Kerens --out maps/navarro_east

It needs numpy, scipy, matplotlib and pillow (`pip install numpy scipy matplotlib pillow`), and nothing
else in this repository. `build` downloads the county from OpenStreetMap and its elevation from the AWS
Terrain Tiles, and keeps both beside the map; `crop` downloads nothing.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))


def cmd_build(args) -> None:
    from mapbuild.osm_build import build
    out = build(args.county, args.state, Path(args.out), population=args.population, seat_name=args.seat,
                terrain=not args.no_terrain)
    print(f"\nMap ready: {out}  (report: {out / 'build_report.md'})")
    print(f"Run it with a config that has  county: {{source: map, map: {out.as_posix()}}}")


def cmd_crop(args) -> None:
    from mapbuild.crop import crop
    box = [float(v) for v in args.box.split(",")]
    info = crop(args.map, box, Path(args.out), name=args.name, seat=args.seat)
    print(f"\nMap ready: {args.out}. Run it with  --set county.source=map --set county.map={Path(args.out).as_posix()} "
          f"--set county.population={info['population']} --set county.seat=\"{info['seat']}\"")


def main(argv=None) -> None:
    p = argparse.ArgumentParser(prog="python tools/mapbuild", description=__doc__,
                                formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)

    b = sub.add_parser("build", help="build a real county from OpenStreetMap")
    b.add_argument("--county", default="Navarro County")
    b.add_argument("--state", default="Texas")
    b.add_argument("--seat", default="Corsicana", help="county seat (place name)")
    b.add_argument("--population", type=int, default=57200, help="people to find homes for")
    b.add_argument("--out", default="maps/navarro")
    b.add_argument("--no-terrain", action="store_true", help="skip the elevation grid (it needs a download)")
    b.set_defaults(fn=cmd_build)

    c = sub.add_parser("crop", help="cut a smaller county out of a built map")
    c.add_argument("--map", default="maps/navarro")
    c.add_argument("--box", required=True, help="x0,y0,x1,y1 in metres, in the map's coordinates")
    c.add_argument("--name", default=None)
    c.add_argument("--seat", default=None, help="the main town (default: the biggest in the box)")
    c.add_argument("--out", required=True)
    c.set_defaults(fn=cmd_crop)

    args = p.parse_args(argv)
    args.fn(args)


if __name__ == "__main__":
    main()
