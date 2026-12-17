"""Read and write Phase 3 reference fixtures (.zsfx): a JSON header plus raw little-endian arrays.

The format is described in docs/phase3-fixture-format.md. Rust reads the same files
(rust/sim-core/src/fixture.rs).

    write("f.zsfx", {"schema": "routing", ...}, {"node_x": np.array(..., np.float32), ...})
    header, arrays = read("f.zsfx")
"""
from __future__ import annotations

import json
import os
import struct
from pathlib import Path

import numpy as np

MAGIC = b"ZSFX"
VERSION = 1
DTYPES = {"|u1": np.uint8, "<i4": np.int32, "<i8": np.int64, "<f4": np.float32, "<f8": np.float64,
          # added for the tickzero schema (Milestone B): the engine's own widths, booleans as booleans
          "|b1": np.bool_, "|i1": np.int8, "<i2": np.int16, "<u2": np.uint16, "<u4": np.uint32, "<u8": np.uint64}


def _dtype_str(a: np.ndarray) -> str:
    if a.dtype in (np.uint8, np.int8, np.bool_):
        s = a.dtype.str
    else:
        s = np.dtype(a.dtype).newbyteorder("<").str
    if s not in DTYPES:
        raise TypeError(f"unsupported dtype {a.dtype}")
    return s


def write(path, header: dict, arrays: dict, bool_as_u1: bool = True) -> Path:
    """Write atomically (temporary file in the same folder, then rename). The routing schemas store
    booleans as |u1 (bool_as_u1, as they always have); tickzero keeps them |b1."""
    path = Path(path)
    arrs = {}
    for k, v in arrays.items():
        a = np.ascontiguousarray(v)
        if a.dtype == np.bool_ and bool_as_u1:
            a = a.astype(np.uint8)
        arrs[k] = a.astype(np.dtype(_dtype_str(a)), copy=False)
    entries = {k: {"dtype": _dtype_str(a), "shape": list(a.shape), "offset": 0, "nbytes": int(a.nbytes)} for k, a in arrs.items()}
    head = dict(header, arrays=entries)
    room = 0
    while True:                                  # the offsets depend on the header's length, and it on them
        start = (16 + len(json.dumps(head, sort_keys=True).encode()) + room + 7) // 8 * 8
        pos = start
        for k, a in arrs.items():
            entries[k]["offset"] = pos
            pos = (pos + a.nbytes + 7) // 8 * 8
        hb = json.dumps(head, sort_keys=True).encode()
        if 16 + len(hb) <= start:
            break
        room += 64
    hb = hb + b" " * (start - 16 - len(hb))      # JSON ends at the first array; spaces are valid JSON whitespace
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(tmp, "wb") as f:
        f.write(MAGIC + struct.pack("<IQ", VERSION, len(hb)) + hb)
        for k, a in arrs.items():
            f.write(b"\0" * (entries[k]["offset"] - f.tell()))
            f.write(a.tobytes(order="C"))
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)
    return path


def read(path) -> tuple[dict, dict]:
    data = Path(path).read_bytes()
    if data[:4] != MAGIC:
        raise ValueError(f"{path}: not a .zsfx file")
    version, hlen = struct.unpack("<IQ", data[4:16])
    if version != VERSION:
        raise ValueError(f"{path}: format version {version}, this reader knows {VERSION}")
    head = json.loads(data[16:16 + hlen])
    arrays = {}
    for k, e in head["arrays"].items():
        a = np.frombuffer(data, DTYPES[e["dtype"]], count=int(np.prod(e["shape"])) if e["shape"] else 1, offset=e["offset"])
        arrays[k] = a.reshape(e["shape"])
    return head, arrays
