#!/usr/bin/env python3
"""Larry, TUInamp's sheep (art by giquo), as pictures.

    python3 assets/larry.py     (needs Pillow: pip install pillow)

He's drawn the way a terminal draws him: block characters (█ ▀ ▌), braille
dots (⣿ ⣤ ⠛, his headphones) and box lines (╔ ═ ║ ┬) as exact shapes, in cells twice as tall as wide. The
few other characters (_ \\ / ^ - U) are drawn as strokes too, so no font is
needed and the SVG is as sharp as the PNGs. Writes, next to this file:

- larry.png: Larry on a dark card, in a frame as in the Player (README).
- larry-faces.png: his four faces (normal, blink, happy, asleep).
- icons/hicolor/<size>/apps/tuinamp.png and scalable/apps/tuinamp.svg:
  the card, square, as the app icon (install.sh, the .desktop entry).

The art itself is in src/larry.rs; keep the two the same.
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent

# Catppuccin Mocha: base, text, overlay0.
BG, FG, FRAME = "#1e1e2e", "#cdd6f4", "#6c7086"


def larry(eyes: str) -> list[str]:
    return ["_╔═══════╗_", "\\║\\▀▀▀▀▀/║/", f"⣤⣿▀ {eyes} ▀⣿⣤", "⠛⣿█  ┬  █⣿⠛", "   ▀   ▀   "]


# ───────────────────────────── shapes ─────────────────────────────
# A picture is a list of shapes in pixels: ("rect", x0, y0, x1, y1) and
# ("line", [(x, y), ...], width) and ("dot", cx, cy, r). Both renderers draw the same list.


def cell_shapes(ch: str, x: float, y: float, c: float) -> list:
    """The shapes of character `ch` in the cell at (x, y), `c` wide."""
    h = 2 * c
    mx, my = x + c / 2, y + h / 2
    lw = c * 0.14  # line width, box lines and strokes alike
    gap = c * 0.22  # between the two lines of a double one
    half = lw / 2
    out = []

    def rect(x0, y0, x1, y1):
        out.append(("rect", x0, y0, x1, y1))

    def line(*pts):
        out.append(("line", [(x + px * c, y + py * h) for px, py in pts], lw))

    if ch == "█":
        rect(x, y, x + c, y + h)
    elif ch == "▀":
        rect(x, y, x + c, y + h / 2)
    elif ch == "▄":
        rect(x, y + h / 2, x + c, y + h)
    elif ch == "▌":
        rect(x, y, x + c / 2, y + h)
    elif ch == "▐":
        rect(x + c / 2, y, x + c, y + h)
    elif 0x2800 <= ord(ch) <= 0x28FF:
        # Braille: up to 8 dots, 2 across and 4 down; bit k is dot k + 1.
        cols_rows = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)]
        bits = ord(ch) - 0x2800
        for k, (i, j) in enumerate(cols_rows):
            if bits >> k & 1:
                out.append(("dot", x + (i + 0.5) * c / 2, y + (j + 0.5) * h / 4, c * 0.19))
    elif ch == "═":
        rect(x, my - gap - half, x + c, my - gap + half)
        rect(x, my + gap - half, x + c, my + gap + half)
    elif ch == "║":
        rect(mx - gap - half, y, mx - gap + half, y + h)
        rect(mx + gap - half, y, mx + gap + half, y + h)
    elif ch == "╔":
        rect(mx - gap - half, my - gap - half, x + c, my - gap + half)
        rect(mx - gap - half, my - gap - half, mx - gap + half, y + h)
        rect(mx + gap - half, my + gap - half, x + c, my + gap + half)
        rect(mx + gap - half, my + gap - half, mx + gap + half, y + h)
    elif ch == "╗":
        rect(x, my - gap - half, mx + gap + half, my - gap + half)
        rect(mx + gap - half, my - gap - half, mx + gap + half, y + h)
        rect(x, my + gap - half, mx - gap + half, my + gap + half)
        rect(mx - gap - half, my + gap - half, mx - gap + half, y + h)
    elif ch == "┬":
        rect(x, my - half, x + c, my + half)
        rect(mx - half, my - half, mx + half, y + h)
    elif ch == "_":
        rect(x + c * 0.08, y + h * 0.86, x + c * 0.92, y + h * 0.86 + lw)
    elif ch == "-":
        rect(x + c * 0.22, my - half, x + c * 0.78, my + half)
    elif ch == "\\":
        line((0.2, 0.18), (0.8, 0.84))
    elif ch == "/":
        line((0.8, 0.18), (0.2, 0.84))
    elif ch == "^":
        line((0.2, 0.46), (0.5, 0.28), (0.8, 0.46))
    elif ch == "U":
        # Two sides and a round bottom.
        pts = [(0.25, 0.3), (0.25, 0.58)]
        for k in range(1, 12):
            a = math.pi * k / 12
            pts.append((0.5 - 0.25 * math.cos(a), 0.58 + 0.12 * math.sin(a)))
        pts += [(0.75, 0.58), (0.75, 0.3)]
        line(*pts)
    elif ch != " ":
        raise ValueError(f"no shape for {ch!r}")
    return out


def picture(rows: list[str], cell: float, size: tuple[int, int], card: bool, frame: bool) -> list:
    """Shapes for `rows`, centred in `size` pixels: on a dark `card`, in a
    rounded `frame`, each if asked."""
    w, h = size
    cols = max(len(r) for r in rows)
    x0 = (w - cols * cell) / 2
    y0 = (h - len(rows) * 2 * cell) / 2
    shapes = []
    if card:
        shapes.append(("card", 0, 0, w, h, max(cell, min(w, h) / 16)))
    if frame:
        inset = cell * 0.5
        shapes.append(("frame", inset, inset, w - inset, h - inset, cell, max(1.0, cell / 8)))
    for i, row in enumerate(rows):
        for k, ch in enumerate(row):
            shapes += cell_shapes(ch, x0 + k * cell, y0 + i * 2 * cell, cell)
    return shapes


# ──────────────────────────── renderers ────────────────────────────


def to_png(shapes: list, size: tuple[int, int], path: Path, card=True):
    S = 4  # drawn 4× bigger, then scaled down: smooth edges
    w, h = size
    img = Image.new("RGBA", (w * S, h * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    for s in shapes:
        kind = s[0]
        if kind == "card":
            _, x0, y0, x1, y1, r = s
            d.rounded_rectangle([x0 * S, y0 * S, x1 * S - 1, y1 * S - 1], radius=r * S, fill=BG)
        elif kind == "frame":
            _, x0, y0, x1, y1, r, t = s
            d.rounded_rectangle([x0 * S, y0 * S, x1 * S, y1 * S], radius=r * S, outline=FRAME, width=round(t * S))
        elif kind == "rect":
            _, x0, y0, x1, y1 = s
            a, b = round(x0 * S), round(y0 * S)
            d.rectangle([a, b, max(a, round(x1 * S) - 1), max(b, round(y1 * S) - 1)], fill=FG)
        elif kind == "line":
            _, pts, lw = s
            d.line([(px * S, py * S) for px, py in pts], fill=FG, width=round(lw * S), joint="curve")
        elif kind == "dot":
            _, cx, cy, r = s
            d.ellipse([(cx - r) * S, (cy - r) * S, (cx + r) * S, (cy + r) * S], fill=FG)
    img.resize(size, Image.LANCZOS).save(path, optimize=True)


def to_svg(shapes: list, size: tuple[int, int], path: Path):
    w, h = size
    f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">']
    rects = []
    for s in shapes:
        kind = s[0]
        if kind == "card":
            _, x0, y0, x1, y1, r = s
            out.append(f'<rect x="{f(x0)}" y="{f(y0)}" width="{f(x1 - x0)}" height="{f(y1 - y0)}" rx="{f(r)}" fill="{BG}"/>')
        elif kind == "frame":
            _, x0, y0, x1, y1, r, t = s
            out.append(
                f'<rect x="{f(x0)}" y="{f(y0)}" width="{f(x1 - x0)}" height="{f(y1 - y0)}" rx="{f(r)}" '
                f'fill="none" stroke="{FRAME}" stroke-width="{f(t)}"/>'
            )
        elif kind == "rect":
            _, x0, y0, x1, y1 = s
            rects.append(f"M{f(x0)} {f(y0)}H{f(x1)}V{f(y1)}H{f(x0)}Z")
        elif kind == "line":
            _, pts, lw = s
            p = " ".join(f"{f(x)},{f(y)}" for x, y in pts)
            out.append(
                f'<polyline points="{p}" fill="none" stroke="{FG}" stroke-width="{f(lw)}" '
                f'stroke-linejoin="round" stroke-linecap="butt"/>'
            )
        elif kind == "dot":
            _, cx, cy, r = s
            out.append(f'<circle cx="{f(cx)}" cy="{f(cy)}" r="{f(r)}" fill="{FG}"/>')
    # All the blocks as one path: smaller, and no hairlines between them.
    out.append(f'<path fill="{FG}" d="{"".join(rects)}"/>')
    out.append("</svg>")
    path.write_text("\n".join(out) + "\n")


# ───────────────────────────── pictures ─────────────────────────────


def card_size(rows, cell, pad=(2, 1)):
    """A card around `rows`: `pad` cells (across, down) on each side."""
    cols = max(len(r) for r in rows)
    return int((cols + 2 * pad[0]) * cell), int((len(rows) + 2 * pad[1]) * 2 * cell)


def main():
    happy = larry("^ ^")

    size = card_size(happy, 32)
    to_png(picture(happy, 32, size, card=True, frame=True), size, HERE / "larry.png")

    faces = [larry(e) for e in ("▌ ▐", "- -", "^ ^", "U U")]
    rows = ["   ".join(f[i] for f in faces) for i in range(5)]
    size = card_size(rows, 20)
    to_png(picture(rows, 20, size, card=True, frame=False), size, HERE / "larry-faces.png")

    # The icon: the card, square. Larry's 11 cells and 2 of margin a side;
    # the frame only where it's more than a smudge.
    for px in (16, 24, 32, 48, 64, 128, 256, 512):
        cell = px / 15
        d = HERE / "icons" / "hicolor" / f"{px}x{px}" / "apps"
        d.mkdir(parents=True, exist_ok=True)
        to_png(picture(happy, cell, (px, px), card=True, frame=px >= 48), (px, px), d / "tuinamp.png")
    d = HERE / "icons" / "hicolor" / "scalable" / "apps"
    d.mkdir(parents=True, exist_ok=True)
    to_svg(picture(happy, 512 / 15, (512, 512), card=True, frame=True), (512, 512), d / "tuinamp.svg")


if __name__ == "__main__":
    main()
