#!/usr/bin/env python3
"""Copies Godot's Android template with one more thing the app says it can bear without being begun
anew: a change of the phone's theme or wallpaper colors ("assetsPaths"). Since Android 12 such a
change ends and restarts an app's screen, and Godot does not survive that: the app closes.

    keep_open.py android_debug.apk template.apk
"""

import struct
import sys
import zipfile

CONFIG_CHANGES = 0x0101001F  # android:configChanges
ASSETS_PATHS = 0x80000000  # ActivityInfo.CONFIG_ASSETS_PATHS
XML, POOL, IDS, ELEMENT = 0x0003, 0x0001, 0x0180, 0x0102


def patch(manifest: bytes) -> tuple[bytes, int]:
    """Android's binary XML: chunks of (kind, header size, size)."""
    b = bytearray(manifest)
    assert struct.unpack_from("<H", b)[0] == XML, "not a binary manifest"
    ids, at, done = (), struct.unpack_from("<H", b, 2)[0], 0
    while at < len(b):
        kind, head, size = struct.unpack_from("<HHI", b, at)
        if kind == IDS:
            ids = struct.unpack_from(f"<{(size - head) // 4}I", b, at + head)
        elif kind == ELEMENT:
            start, step, count = struct.unpack_from("<HHH", b, at + head + 8)
            for k in range(count):
                a = at + head + start + k * step
                name = struct.unpack_from("<I", b, a + 4)[0]
                if name < len(ids) and ids[name] == CONFIG_CHANGES:
                    value = struct.unpack_from("<I", b, a + 16)[0]
                    struct.pack_into("<I", b, a + 16, value | ASSETS_PATHS)
                    done += 1
        at += size
    return bytes(b), done


def main(old: str, new: str) -> None:
    with zipfile.ZipFile(old) as a, zipfile.ZipFile(new, "w") as z:
        for i in a.infolist():
            data = a.read(i)
            if i.filename == "AndroidManifest.xml":
                data, n = patch(data)
                assert n, "no activity with configChanges: has the template changed?"
                print(f"{new}: {n} activity stays open when the phone's theme changes")
            z.writestr(i, data, compress_type=i.compress_type)


if __name__ == "__main__":
    main(*sys.argv[1:])
