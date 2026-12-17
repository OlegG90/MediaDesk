"""Generates the app icons with Pillow. Run from the repo root:

    python scripts/make_icons.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

ACCENT = (0, 95, 184, 255)  # the WinUI-ish accent from style.css
WHITE = (255, 255, 255, 255)


def make(size: int, mark: str) -> Image.Image:
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    radius = int(size * 0.22)
    margin = int(size * 0.04)
    d.rounded_rectangle(
        [margin, margin, size - margin, size - margin],
        radius=radius,
        fill=ACCENT,
    )
    MARKS[mark](d, size)
    return img


def play(d: ImageDraw.ImageDraw, size: int) -> None:
    """A play triangle: any media."""
    cx = size * 0.55
    cy = size * 0.5
    r = size * 0.22
    d.polygon([(cx - r, cy - r), (cx - r, cy + r), (cx + r, cy)], fill=WHITE)


def film(d: ImageDraw.ImageDraw, size: int) -> None:
    """A strip of film."""
    d.rectangle([size * 0.22, size * 0.25, size * 0.78, size * 0.75], fill=WHITE)
    for row in (0.29, 0.645):
        for column in range(4):
            x = size * (0.265 + column * 0.13)
            d.rectangle([x, size * row, x + size * 0.08, size * (row + 0.065)], fill=ACCENT)
    d.rectangle([size * 0.22, size * 0.4, size * 0.78, size * 0.6], fill=ACCENT)
    d.rectangle([size * 0.22, size * 0.43, size * 0.78, size * 0.57], fill=WHITE)


def note(d: ImageDraw.ImageDraw, size: int) -> None:
    """Two beamed notes."""
    for x in (0.34, 0.62):
        d.ellipse([size * (x - 0.1), size * 0.6, size * (x + 0.06), size * 0.74], fill=WHITE)
        d.rectangle([size * (x + 0.01), size * 0.28, size * (x + 0.06), size * 0.67], fill=WHITE)
    d.rectangle([size * 0.35, size * 0.26, size * 0.68, size * 0.36], fill=WHITE)


MARKS = {"play": play, "film": film, "note": note}


def main() -> None:
    for app, mark in (("mediahub", "play"), ("video", "film"), ("music", "note")):
        out = Path("apps") / app / "icons"
        out.mkdir(exist_ok=True)
        make(256, mark).save(out / "icon.ico", sizes=[(16, 16), (32, 32), (48, 48), (256, 256)])
        make(32, mark).save(out / "32x32.png")
        make(128, mark).save(out / "128x128.png")
        make(256, mark).save(out / "128x128@2x.png")
        print("icons written to", out)


if __name__ == "__main__":
    main()
