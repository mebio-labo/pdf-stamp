"""Read the OpenType embedding flags of the Windows Japanese fonts found by PDF Stamp."""

import json
import re
import struct
import subprocess
import sys
import time
from pathlib import Path


def os2_header(data, index):
    base = 0
    if data[:4] == b"ttcf":
        base, = struct.unpack_from(">I", data, 12 + index * 4)
    table_count, = struct.unpack_from(">H", data, base + 4)
    for index in range(table_count):
        tag, _, start, length = struct.unpack_from(">4sIII", data, base + 12 + index * 16)
        if tag == b"OS/2" and length >= 10:
            version, = struct.unpack_from(">H", data, start)
            fs_type, = struct.unpack_from(">H", data, start + 8)
            return version, fs_type
    return None, None


def main(cli):
    start = time.perf_counter()
    raw = subprocess.check_output([cli, "fonts", "--json"])
    faces = json.loads(raw)["fonts"]
    elapsed = time.perf_counter() - start
    print(f"{len(faces)} faces, {sum(f['embeddable'] for f in faces)} embeddable, {elapsed:.2f}s")

    types = re.compile(r"^(meiryo|msgothic|msmincho|yugoth|yumin|biz[ _-]?ud)", re.I)
    data_by_path = {}
    print("PostScript name\tFile\tFace\tOS/2 version\tfsType\tPDF Stamp")
    for face in faces:
        path = Path(face["path"])
        if not types.match(path.name):
            continue
        if path not in data_by_path:
            data_by_path[path] = path.read_bytes()
        version, flags = os2_header(data_by_path[path], face["index"])
        permission = "embeddable" if face["embeddable"] else face["unavailable_reason"]
        print(
            face["postscript_name"], path.name, face["index"], version,
            f"0x{flags:04x}" if flags is not None else "missing", permission, sep="\t",
        )
    if not data_by_path:
        print("No matching Japanese font files are installed.")


if __name__ == "__main__":
    main(sys.argv[1])
