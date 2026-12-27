#!/usr/bin/env python3
"""Gera os arquivos de ícone do app a partir dos dois SVGs desta pasta.

  k86-config.svg        desenho completo (usado de 40 px para cima)
  k86-config-small.svg  desenho simplificado, preso à grade de pixels (até 36 px)

Saída, nesta mesma pasta:
  png/<tamanho>.png        16 a 512 px: tema hicolor no Linux; o de 256 px também é o ícone da janela
  k86-config.ico           ícone do .exe do Windows (16 a 256 px, com os tamanhos das escalas de
                           125% a 250%); a janela no Windows usa os quadros dele (main.rs)

Precisa do resvg (cargo install resvg) e do Pillow (pip install pillow).
Uso: python3 assets/icon/make-icons.py
Depois de mudar um SVG, rode de novo e versione os arquivos gerados (o CI não gera ícones).
"""
import io
import os
import shutil
import struct
import subprocess
import sys
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
FULL = HERE / "k86-config.svg"
SMALL = HERE / "k86-config-small.svg"
SMALL_MAX = 36
PNG_SIZES = [16, 24, 32, 48, 64, 96, 128, 192, 256, 512]
ICO_SIZES = [16, 20, 24, 28, 30, 32, 36, 40, 48, 56, 64, 72, 80, 96, 256]


def render(svg: Path, size: int) -> Image.Image:
    resvg = os.environ.get("RESVG") or shutil.which("resvg")
    if not resvg:
        sys.exit("resvg não encontrado: instale com `cargo install resvg` ou aponte a variável RESVG")
    out = subprocess.run(
        [resvg, "-w", str(size), "-h", str(size), str(svg), "-c"],
        capture_output=True,
        check=True,
    ).stdout
    im = Image.open(io.BytesIO(out)).convert("RGBA")
    if im.size != (size, size):
        sys.exit(f"{svg.name} saiu com {im.size} em vez de {size}x{size}: o viewBox precisa ser quadrado")
    return im


def icon_at(size: int) -> Image.Image:
    return render(SMALL if size <= SMALL_MAX else FULL, size)


def png_bytes(im: Image.Image) -> bytes:
    buf = io.BytesIO()
    im.save(buf, "PNG", optimize=True)
    return buf.getvalue()


def bmp_frame(im: Image.Image) -> bytes:
    """Quadro BMP de 32 bits do .ico: cabeçalho DIB, pixels de baixo para cima e máscara AND."""
    w, h = im.size
    header = struct.pack("<IiiHHIIiiII", 40, w, h * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    px = im.tobytes("raw", "BGRA")
    stride = w * 4
    colors = b"".join(px[y * stride:(y + 1) * stride] for y in reversed(range(h)))
    alpha = im.getchannel("A").tobytes()
    mask_stride = (w + 31) // 32 * 4
    mask = bytearray()
    for y in reversed(range(h)):
        row = bytearray(mask_stride)
        for x in range(w):
            if alpha[y * w + x] == 0:
                row[x // 8] |= 0x80 >> (x % 8)
        mask += row
    return header + colors + bytes(mask)


def ico_bytes(frames: list[Image.Image]) -> bytes:
    """Arquivo .ico: BMP abaixo de 256 px (aceito por qualquer Windows) e PNG no de 256 px."""
    frames = sorted(frames, key=lambda im: im.width)
    blobs = [png_bytes(im) if im.width >= 256 else bmp_frame(im) for im in frames]
    out = struct.pack("<HHH", 0, 1, len(frames))
    offset = 6 + 16 * len(frames)
    for im, blob in zip(frames, blobs):
        side = 0 if im.width >= 256 else im.width
        out += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    return out + b"".join(blobs)


def main():
    for svg in (FULL, SMALL):
        if not svg.exists():
            sys.exit(f"falta {svg}")
    out = HERE / "png"
    out.mkdir(exist_ok=True)
    # O AppImage e o .deb instalam todo png/*.png: um tamanho que saiu da lista não pode ficar.
    keep = {f"{size}.png" for size in PNG_SIZES}
    for old in out.glob("*.png"):
        if old.name not in keep:
            old.unlink()
    for size in PNG_SIZES:
        (out / f"{size}.png").write_bytes(png_bytes(icon_at(size)))
    (HERE / "k86-config.ico").write_bytes(ico_bytes([icon_at(s) for s in ICO_SIZES]))
    print("ícones gerados em", HERE)


if __name__ == "__main__":
    main()
