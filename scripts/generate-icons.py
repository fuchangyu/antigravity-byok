"""Generate app icons (PNG / ICO / ICNS source) without third-party packages."""
import math
import os
import struct
import subprocess
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, 'src-tauri', 'icons')
os.makedirs(OUT, exist_ok=True)
SIZE = 512


def png_bytes(width, height, pixels):
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)
    raw = b''.join(b'\x00' + pixels[y * width * 4:(y + 1) * width * 4] for y in range(height))
    return (b'\x89PNG\r\n\x1a\n'
            + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(raw, 9))
            + chunk(b'IEND', b''))


def render(n):
    buf = bytearray(n * n * 4)
    r = n * 0.22
    cx = cy = n / 2
    outer = n * 0.27
    inner = n * 0.13
    for y in range(n):
        for x in range(n):
            # rounded square mask
            dx = max(r - x, 0, x - (n - 1 - r))
            dy = max(r - y, 0, y - (n - 1 - r))
            inside = dx * dx + dy * dy <= r * r
            i = (y * n + x) * 4
            if not inside:
                buf[i:i + 4] = b'\x00\x00\x00\x00'
                continue
            # diamond ring: |dx| + |dy| between inner and outer
            d = abs(x - cx) + abs(y - cy)
            if inner <= d <= outer:
                t = (d - inner) / (outer - inner)
                buf[i:i + 4] = bytes((int(110 + 40 * t), int(125 + 35 * t), 255, 255))
            else:
                buf[i:i + 4] = bytes((21, 24, 33, 255))
    return bytes(buf)


def ico_bytes(png, size):
    """BMP (DIB) ICO entry with 32-bit BGRA + transparent AND mask."""
    row = size * 4
    mask_row = ((size + 31) // 32) * 4
    dib = struct.pack('<IiiHHIIiiII', 40, size, size * 2, 1, 32, 0, row * size + mask_row * size, 0, 0, 0, 0)
    rgba = render(size)
    pixels = bytearray()
    mask = bytearray()
    for y in range(size - 1, -1, -1):
        for x in range(size):
            i = (y * size + x) * 4
            b, g, r, a = rgba[i + 2], rgba[i + 1], rgba[i], rgba[i]
            pixels += bytes((b, g, r, a))
        for byte_index in range(mask_row):
            mask.append(0)
    header = struct.pack('<HHH', 0, 1, 1)
    entry = struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32,
                        len(dib) + len(pixels) + len(mask), 6 + 16)
    return header + entry + dib + bytes(pixels) + bytes(mask)


def main():
    pixels = render(SIZE)
    png = png_bytes(SIZE, SIZE, pixels)
    with open(os.path.join(OUT, 'icon.png'), 'wb') as f:
        f.write(png)
    with open(os.path.join(OUT, 'icon.ico'), 'wb') as f:
        f.write(ico_bytes(png, 256))

    iconset = os.path.join(OUT, 'icon.iconset')
    os.makedirs(iconset, exist_ok=True)
    for s in (16, 32, 128, 256, 512):
        out = os.path.join(iconset, f'icon_{s}x{s}.png')
        with open(out, 'wb') as f:
            f.write(png if s == SIZE else png_bytes(s, s, render(s)))
        if s <= 256:
            with open(os.path.join(iconset, f'icon_{s * 2}x{s * 2}@2x.png'), 'wb') as f:
                f.write(png_bytes(s * 2, s * 2, render(s * 2)))
    if subprocess.run(['which', 'iconutil'], capture_output=True).returncode == 0:
        subprocess.run(['iconutil', '-c', 'icns', iconset, '-o', os.path.join(OUT, 'icon.icns')], check=True)
    print('icons generated')


if __name__ == '__main__':
    main()
