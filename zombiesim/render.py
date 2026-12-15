"""A quick static debug map (PNG) of one moment in a run. Not the viewer:
just enough to check the sim is doing something sensible. Needs matplotlib."""
from __future__ import annotations

import json
from pathlib import Path

import numpy as np

from .events import frame_files, load_frames


def render_map(run_dir: Path, day: float | None = None, out: str | None = None) -> Path:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.collections import LineCollection

    run_dir = Path(run_dir)
    meta = json.loads((run_dir / "world.json").read_text(encoding="utf-8"))
    z = np.load(run_dir / "world.npz")
    W, H = meta["width"], meta["height"]
    fig, ax = plt.subplots(figsize=(11, 11), dpi=110)
    ax.set_facecolor("#f4f1ea")
    ax.imshow(np.ma.masked_where(~z["water"], z["water"]), origin="lower", extent=(0, W, 0, H), cmap="Blues", vmin=0, vmax=1.3)
    u, v, cls = z["e_u"], z["e_v"], z["e_class"]
    m = u < v
    segs = np.stack([np.stack([z["node_x"][u[m]], z["node_y"][u[m]]], 1), np.stack([z["node_x"][v[m]], z["node_y"][v[m]]], 1)], 1)
    ax.add_collection(LineCollection(segs, colors=np.where(cls[m] <= 1, "#c9a66b", "#bbb"), linewidths=np.where(cls[m] <= 1, 1.4, 0.4)))
    for t in meta["towns"]:
        ax.annotate(t["name"], (t["x"], t["y"] + t["r"] + 200), fontsize=8, color="#333", ha="center")
    frames = frame_files(run_dir / "frames")
    title = meta["name"]
    if frames:
        want = max(frames) if day is None else min(frames, key=lambda d: abs(d - int(day)))
        f = load_frames(frames[want])
        keys = sorted((k for k in f if k.startswith("z_")), key=lambda k: int(k[2:]))
        if keys:
            target = keys[-1] if day is None else min(keys, key=lambda k: abs(int(k[2:]) / 288 - day))
            hs, zs = {}, {}
            for k in keys:                              # replay deltas up to the target frame
                for row in f["h_" + k[2:]]:
                    hs[int(row[0])] = row
                for row in f[k]:
                    zs[int(row[0])] = row
                if k == target:
                    break
            t = int(target[2:])
            hc = f["h_" + keys[0][2:]].shape[1]
            zc = f[keys[0]].shape[1]
            hh = np.array([r for r in hs.values() if r[5] == 1 and r[4] == 0]).reshape(-1, hc)
            zz = np.array([r for r in zs.values() if r[4] == 1]).reshape(-1, zc)
            ax.scatter(zz[:, 1], zz[:, 2], s=0.6, c="#b3261e", alpha=0.5, linewidths=0, label=f"undead ({len(zz):,})")
            ax.scatter(hh[:, 1], hh[:, 2], s=0.6, c="#1f5fa8", alpha=0.6, linewidths=0, label=f"living ({len(hh):,})")
            m_ = 20 * 60 + t * 5
            title += f" - day {m_ // 1440} {m_ % 1440 // 60:02d}:{m_ % 60:02d}"
            ax.legend(loc="lower left", markerscale=12)
    ax.set_title(title)
    ax.set_xlim(0, W)
    ax.set_ylim(0, H)
    ax.set_aspect("equal")
    ax.set_xticks([])
    ax.set_yticks([])
    out_p = Path(out) if out else run_dir / f"map_day{'' if day is None else int(day)}.png"
    fig.savefig(out_p, bbox_inches="tight")
    plt.close(fig)
    return out_p
