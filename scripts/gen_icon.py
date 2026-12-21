import math
import os
import struct
import zlib

os.makedirs("assets", exist_ok=True)


def clamp(v, lo=0.0, hi=1.0):
    return max(lo, min(hi, v))


def lerp(a, b, t):
    return a + (b - a) * t


def render_icon(size: int) -> bytes:
    """Genera un PNG RGBA (size x size) con un icono moderno de visor de imágenes."""
    rows = []
    half = (size - 1) * 0.5
    radius = size * 0.44
    corner_r = size * 0.12

    for y in range(size):
        row = bytearray([0])  # filter type 0
        ny = (y - half) / half  # -1..1
        for x in range(size):
            nx = (x - half) / half  # -1..1

            # Rounded square (squircle-like) SDF
            px = abs(x - half) - (radius - corner_r)
            py = abs(y - half) - (radius - corner_r)
            dist = math.hypot(max(px, 0.0), max(py, 0.0)) + min(max(px, py), 0.0) - corner_r
            alpha = clamp(0.5 - dist * 0.9)

            if alpha <= 0.0:
                row.extend((0, 0, 0, 0))
                continue

            # Fondo degradado azul noche -> azul vibrante
            t = clamp((nx * 0.45 + ny * 0.75 + 1.0) * 0.5)
            r = lerp(24.0, 14.0, t)
            g = lerp(34.0, 52.0, t)
            b = lerp(56.0, 118.0, t)

            # Borde interior sutil luminoso
            if dist > -size * 0.028:
                edge_t = clamp((dist + size * 0.028) / (size * 0.028))
                r = lerp(r, 98.0, edge_t * 0.65)
                g = lerp(g, 178.0, edge_t * 0.65)
                b = lerp(b, 255.0, edge_t * 0.65)

            # Marco de foto interior
            ix = nx / 0.68
            iy = (ny + 0.02) / 0.54
            if abs(ix) <= 1.0 and abs(iy) <= 1.0:
                # Cielo interior
                sky_t = clamp((iy + 1.0) * 0.5)
                ir = lerp(42.0, 88.0, sky_t)
                ig = lerp(118.0, 188.0, sky_t)
                ib = lerp(228.0, 255.0, sky_t)

                # Sol brillante
                sd = math.hypot((ix - 0.42) * 1.15, (iy + 0.42) * 0.92)
                if sd < 0.24:
                    sa = clamp((0.24 - sd) * 16.0)
                    ir = lerp(ir, 255.0, sa)
                    ig = lerp(ig, 232.0, sa)
                    ib = lerp(ib, 140.0, sa)

                # Montaña trasera
                m1 = 0.25 - 0.78 * max(0.0, 1.0 - abs(ix - 0.28) * 1.35)
                if iy > m1:
                    ir, ig, ib = 22.0, 46.0, 96.0

                # Montaña delantera (cristal)
                m2 = 0.42 - 0.98 * max(0.0, 1.0 - abs(ix + 0.22) * 1.18)
                if iy > m2:
                    shade = clamp((iy - m2) * 1.8)
                    ir = lerp(34.0, 14.0, shade)
                    ig = lerp(74.0, 28.0, shade)
                    ib = lerp(148.0, 62.0, shade)

                # Borde fino blanco del marco
                if abs(ix) > 0.91 or abs(iy) > 0.89:
                    ir = lerp(ir, 235.0, 0.9)
                    ig = lerp(ig, 245.0, 0.9)
                    ib = lerp(ib, 255.0, 0.9)

                # Suavizado mínimo al interior
                r, g, b = ir, ig, ib

            # Anillo sutil de lente / brillo superior
            d_ring = math.hypot(nx + 0.35, ny + 0.45)
            glow = clamp(1.0 - d_ring * 1.1) * 0.12
            r = clamp(r + 255.0 * glow, 0.0, 255.0)
            g = clamp(g + 255.0 * glow, 0.0, 255.0)
            b = clamp(b + 255.0 * glow, 0.0, 255.0)

            row.extend((int(r), int(g), int(b), int(alpha * 255.0)))
        rows.append(bytes(row))

    raw = b"".join(rows)

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    idat = zlib.compress(raw, 9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def write_ico(path: str, sizes):
    pngs = [(s, render_icon(s)) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries = []
    for s, data in pngs:
        dim = 0 if s >= 256 else s
        entries.append(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    with open(path, "wb") as f:
        f.write(header)
        for e in entries:
            f.write(e)
        for _, data in pngs:
            f.write(data)


if __name__ == "__main__":
    png256 = render_icon(256)
    with open("assets/rocavisor.png", "wb") as f:
        f.write(png256)
    write_ico("assets/rocavisor.ico", [16, 32, 48, 64, 128, 256])
    print("Iconos generados: assets/rocavisor.png y assets/rocavisor.ico")
