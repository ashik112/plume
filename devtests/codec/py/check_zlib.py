"""Checks that zlib streams decompress (with CPython's zlib) to the expected bytes.

usage: check_zlib.py COMPRESSED RAW [COMPRESSED RAW ...]
"""
import sys
import zlib

args = sys.argv[1:]
if not args or len(args) % 2:
    sys.exit("usage: check_zlib.py COMPRESSED RAW [...]")
for comp_path, raw_path in zip(args[::2], args[1::2]):
    comp = open(comp_path, "rb").read()
    raw = open(raw_path, "rb").read()
    d = zlib.decompressobj()
    out = d.decompress(comp) + d.flush()
    if not d.eof:
        sys.exit(f"{comp_path}: stream not terminated")
    if d.unused_data:
        sys.exit(f"{comp_path}: {len(d.unused_data)} trailing bytes")
    if out != raw:
        sys.exit(f"{comp_path}: output differs ({len(out)} vs {len(raw)} bytes)")
print(f"ok {len(args) // 2}")
