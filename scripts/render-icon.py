#!/usr/bin/env python3
"""Render assets/icon-source-1024.png: fine-line envelope + serif "S" on warm paper.

Design (outline §6.2): warm paper face, ink fine-line envelope silhouette, a
thin serif "S" at the centre in low-saturation brass. Drawn at 4x and
downsampled for clean anti-aliasing.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icon-source-1024.png"
SERIF = ROOT / "assets" / "fonts-src" / "InstrumentSerif-Regular.ttf"

PAPER = (245, 240, 230, 255)        # --color-paper-1
PAPER_HI = (251, 249, 244, 255)     # --color-paper-0
INK = (30, 28, 25, 255)             # --color-ink-900
LINE = (221, 212, 196, 255)         # --color-line
BRASS = (138, 106, 62, 255)         # --color-brass-600

S = 4           # supersample factor
W = 1024 * S


def sc(v: float) -> int:
    return int(round(v * S))


def main() -> None:
    img = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # Paper tile with rounded corners
    d.rounded_rectangle([0, 0, W - 1, W - 1], radius=sc(204), fill=PAPER)
    # Subtle top highlight
    d.rounded_rectangle(
        [sc(26), sc(26), W - sc(26), sc(520)], radius=sc(180), fill=PAPER_HI
    )
    d.rounded_rectangle([0, 0, W - 1, W - 1], radius=sc(204), fill=None, outline=LINE, width=sc(10))

    # Envelope outline
    left, top, right, bottom = 228, 320, 796, 704
    stroke = sc(9)
    d.rounded_rectangle(
        [sc(left), sc(top), sc(right), sc(bottom)],
        radius=sc(22),
        outline=INK,
        width=stroke,
    )
    # Flap lines
    d.line([sc(left + 16), sc(top + 34), sc(512), sc(540)], fill=INK, width=stroke)
    d.line([sc(512), sc(540), sc(right - 16), sc(top + 34)], fill=INK, width=stroke)

    # Serif "S"
    font = ImageFont.truetype(str(SERIF), sc(300))
    bbox = d.textbbox((0, 0), "S", font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    tx = (W - tw) / 2 - bbox[0]
    ty = sc(410) - bbox[1] - (th - sc(276)) / 2
    d.text((tx, ty), "S", font=font, fill=BRASS)

    out = img.resize((1024, 1024), Image.LANCZOS)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    out.save(OUT)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
