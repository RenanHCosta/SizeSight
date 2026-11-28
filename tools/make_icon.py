"""Generates assets/icon.ico (multi-size, PNG-compressed) and assets/icon_64.rgba
for SizeSight. Pure standard library: run `python tools/make_icon.py`."""
import struct, zlib, os, math

OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "sizesight-app", "assets")

def lerp(a, b, t): return a + (b - a) * t

def render(n):
    ss = 4  # supersampling
    N = n * ss
    px = [[0.0] * 4 for _ in range(n * n)]
    radius = 0.22 * N
    # tiles in unit coords (x, y, w, h, opacity) — a tiny treemap
    tiles = [
        (0.16, 0.16, 0.40, 0.68, 1.00),
        (0.60, 0.16, 0.24, 0.38, 0.80),
        (0.60, 0.58, 0.24, 0.26, 0.55),
    ]
    tr = 0.06
    def inside_round(x, y, x0, y0, w, h, r):
        cx = min(max(x, x0 + r), x0 + w - r)
        cy = min(max(y, y0 + r), y0 + h - r)
        return (x - cx) ** 2 + (y - cy) ** 2 <= r * r and x0 <= x <= x0 + w and y0 <= y <= y0 + h
    for py in range(N):
        for pxx in range(N):
            x, y = pxx + 0.5, py + 0.5
            if not inside_round(x, y, 0, 0, N, N, radius):
                continue
            t = (x + y) / (2 * N)
            # indigo -> violet gradient
            r, g, b = lerp(0x4F, 0x8B, t), lerp(0x46, 0x5C, t), lerp(0xE5, 0xF6, t)
            u, v = x / N, y / N
            for (tx, ty, tw, th, op) in tiles:
                if inside_round(u, v, tx, ty, tw, th, tr):
                    r, g, b = lerp(r, 255, op * 0.92), lerp(g, 255, op * 0.92), lerp(b, 255, op * 0.92)
                    break
            p = px[(py // ss) * n + pxx // ss]
            p[0] += r; p[1] += g; p[2] += b; p[3] += 255
    out = bytearray()
    k = ss * ss
    for p in px:
        a = p[3] / k
        if a > 0:
            out += bytes([int(p[0] / (p[3] / 255)), int(p[1] / (p[3] / 255)), int(p[2] / (p[3] / 255)), int(a)])
        else:
            out += b"\0\0\0\0"
    return bytes(out)

def png(n, rgba):
    raw = b"".join(b"\0" + rgba[y * n * 4:(y + 1) * n * 4] for y in range(n))
    def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + \
        chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")

sizes = [16, 24, 32, 48, 64, 256]
imgs = {s: render(s) for s in sizes}
pngs = [png(s, imgs[s]) for s in sizes]
hdr = struct.pack("<HHH", 0, 1, len(sizes))
off = 6 + 16 * len(sizes)
dirs = b""
for s, p in zip(sizes, pngs):
    dirs += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(p), off)
    off += len(p)
with open(os.path.join(OUT, "icon.ico"), "wb") as f:
    f.write(hdr + dirs + b"".join(pngs))
with open(os.path.join(OUT, "icon_64.rgba"), "wb") as f:
    f.write(imgs[64])
with open(os.path.join(OUT, "icon_256.png"), "wb") as f:
    f.write(pngs[-1])
print("ok")
