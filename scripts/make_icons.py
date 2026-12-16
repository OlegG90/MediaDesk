"""Generates the app icons with Pillow. Run from the repo root:

    python scripts/make_icons.py
"""

from PIL import Image, ImageDraw

ACCENT = (0, 95, 184, 255)  # the WinUI-ish accent from style.css


def make(size: int) -> Image.Image:
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    radius = int(size * 0.22)
    margin = int(size * 0.04)
    d.rounded_rectangle(
        [margin, margin, size - margin, size - margin],
        radius=radius,
        fill=ACCENT,
    )
    # A white play triangle: the media mark.
    cx = size * 0.55
    cy = size * 0.5
    r = size * 0.22
    d.polygon(
        [(cx - r, cy - r), (cx - r, cy + r), (cx + r, cy)],
        fill=(255, 255, 255, 255),
    )
    return img


def main() -> None:
    out = "src-tauri/icons"
    base = make(256)
    base.save(f"{out}/icon.ico", sizes=[(16, 16), (32, 32), (48, 48), (256, 256)])
    make(32).save(f"{out}/32x32.png")
    make(128).save(f"{out}/128x128.png")
    make(256).save(f"{out}/128x128@2x.png")
    print("icons written to", out)


if __name__ == "__main__":
    main()
