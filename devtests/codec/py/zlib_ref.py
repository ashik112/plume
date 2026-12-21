"""Reference zlib streams and timings from CPython's zlib.

usage: zlib_ref.py compress IN OUT LEVEL    write zlib(IN, LEVEL) to OUT
       zlib_ref.py bench IN                 print "size seconds" for level 6
"""
import sys
import time
import zlib

mode = sys.argv[1]
if mode == "compress":
    src, dst, level = sys.argv[2], sys.argv[3], int(sys.argv[4])
    open(dst, "wb").write(zlib.compress(open(src, "rb").read(), level))
    print("ok")
elif mode == "bench":
    data = open(sys.argv[2], "rb").read()
    best = None
    for _ in range(3):
        t = time.perf_counter()
        out = zlib.compress(data, 6)
        dt = time.perf_counter() - t
        best = dt if best is None else min(best, dt)
    print(len(out), best)
else:
    sys.exit("unknown mode")
