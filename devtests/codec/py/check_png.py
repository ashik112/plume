"""Independent PNG/APNG validator (pure Python + zlib, no PIL).

usage: check_png.py FILE W H FRAME0.rgba [FRAME1.rgba ...]

Parses every chunk and checks its CRC, the IHDR fields, the sRGB chunk, IDAT
contiguity and (for APNG) acTL placement, fcTL/fdAT sequence numbers and frame
rectangles. Then it inflates and unfilters every frame, composites it the way
an APNG viewer does (blend and dispose ops), and compares each displayed frame
with the expected RGBA file (alpha is ignored for colour type 2).
"""
import struct
import sys
import zlib

SIG = b"\x89PNG\r\n\x1a\n"


def fail(msg):
    sys.exit("FAIL: " + msg)


def read_chunks(data):
    if data[:8] != SIG:
        fail("bad signature")
    pos, out = 8, []
    while pos < len(data):
        if pos + 12 > len(data):
            fail("truncated chunk header")
        (n,) = struct.unpack(">I", data[pos:pos + 4])
        kind = data[pos + 4:pos + 8]
        body = data[pos + 8:pos + 8 + n]
        if len(body) != n or pos + 12 + n > len(data):
            fail("truncated chunk")
        (crc,) = struct.unpack(">I", data[pos + 8 + n:pos + 12 + n])
        if zlib.crc32(kind + body) & 0xFFFFFFFF != crc:
            fail("CRC mismatch in " + kind.decode("latin1"))
        out.append((kind.decode("latin1"), body))
        pos += 12 + n
    return out


def unfilter(raw, fw, fh, bpp):
    stride = fw * bpp
    if len(raw) != fh * (stride + 1):
        fail(f"frame data is {len(raw)} bytes, expected {fh * (stride + 1)}")
    out = bytearray()
    prev = bytearray(stride)
    for y in range(fh):
        base = y * (stride + 1)
        ft = raw[base]
        line = bytearray(raw[base + 1:base + 1 + stride])
        if ft == 1:
            for i in range(bpp, stride):
                line[i] = (line[i] + line[i - bpp]) & 255
        elif ft == 2:
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 255
        elif ft == 3:
            for i in range(stride):
                a = line[i - bpp] if i >= bpp else 0
                line[i] = (line[i] + ((a + prev[i]) >> 1)) & 255
        elif ft == 4:
            for i in range(stride):
                a = line[i - bpp] if i >= bpp else 0
                c = prev[i - bpp] if i >= bpp else 0
                b = prev[i]
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[i] = (line[i] + pr) & 255
        elif ft != 0:
            fail(f"bad filter type {ft}")
        out += line
        prev = line
    return out


def main():
    path, w, h = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    expected = [open(p, "rb").read() for p in sys.argv[4:]]
    chunks = read_chunks(open(path, "rb").read())
    names = [c[0] for c in chunks]
    if names[0] != "IHDR" or names[-1] != "IEND" or names.count("IEND") != 1:
        fail("IHDR must be first and IEND last")
    iw, ih, depth, ct, comp, filt, inter = struct.unpack(">IIBBBBB", chunks[0][1])
    if (iw, ih) != (w, h) or depth != 8 or ct not in (2, 6) or (comp, filt, inter) != (0, 0, 0):
        fail(f"unexpected IHDR {iw}x{ih} depth {depth} type {ct}")
    channels = 4 if ct == 6 else 3
    idat = [i for i, n in enumerate(names) if n == "IDAT"]
    if not idat or idat != list(range(idat[0], idat[-1] + 1)):
        fail("IDAT chunks missing or not contiguous")
    if "sRGB" not in names or names.index("sRGB") > idat[0] or chunks[names.index("sRGB")][1] != b"\x00":
        fail("sRGB chunk missing, misplaced or not intent 0")

    frames = []  # [fctl tuple, data]
    if "acTL" in names:
        if names.index("acTL") > idat[0]:
            fail("acTL after IDAT")
        num_frames, num_plays = struct.unpack(">II", chunks[names.index("acTL")][1])
        if num_plays != 0:
            fail("expected infinite loop")
        seq = 0
        for name, body in chunks:
            if name == "fcTL":
                f = struct.unpack(">IIIIIHHBB", body)
                if f[0] != seq:
                    fail(f"fcTL sequence {f[0]}, expected {seq}")
                seq += 1
                _, fw, fh, fx, fy, dn, dd, dop, bop = f
                if fw == 0 or fh == 0 or fx + fw > w or fy + fh > h or dop > 2 or bop > 1:
                    fail(f"bad fcTL {f}")
                if not frames and (fw, fh, fx, fy) != (w, h, 0, 0):
                    fail("first fcTL must cover the image")
                frames.append([f, b""])
            elif name == "IDAT":
                if len(frames) != 1:
                    fail("IDAT must belong to the first fcTL")
                frames[0][1] += body
            elif name == "fdAT":
                (s,) = struct.unpack(">I", body[:4])
                if s != seq:
                    fail(f"fdAT sequence {s}, expected {seq}")
                seq += 1
                if len(frames) < 2:
                    fail("fdAT before second fcTL")
                frames[-1][1] += body[4:]
        if len(frames) != num_frames:
            fail(f"acTL says {num_frames} frames, found {len(frames)}")
    else:
        frames.append([(0, w, h, 0, 0, 1, 1, 0, 0), b"".join(chunks[i][1] for i in idat)])

    if len(frames) != len(expected):
        fail(f"{len(frames)} frames, {len(expected)} expected")
    canvas = bytearray(w * h * 4)
    for n, (f, z) in enumerate(frames):
        _, fw, fh, fx, fy, _, _, dop, bop = f
        pix = unfilter(zlib.decompress(z), fw, fh, channels)
        saved = bytes(canvas) if dop == 2 else None
        for y in range(fh):
            for x in range(fw):
                s = (y * fw + x) * channels
                src = list(pix[s:s + channels]) + ([255] if channels == 3 else [])
                d = ((fy + y) * w + fx + x) * 4
                if bop == 0 or src[3] == 255:
                    canvas[d:d + 4] = bytes(src)
                elif src[3] != 0:
                    fail("partial-alpha OVER blending not expected from this encoder")
        exp = expected[n]
        for c in range(channels):
            if canvas[c::4] != exp[c::4]:
                fail(f"frame {n} channel {c} differs")
        if dop == 1:
            for y in range(fy, fy + fh):
                canvas[(y * w + fx) * 4:(y * w + fx + fw) * 4] = bytes(fw * 4)
        elif dop == 2:
            canvas = bytearray(saved)
    print("ok", len(frames))


main()
