"""Generates the WBS Mail application icon (aurora amethyst tile with a glass envelope).

Usage: python apps/desktop/scripts/make_icon.py
Output: apps/desktop/src-tauri/icons/{32x32,128x128,128x128@2x,icon}.png and icon.ico
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "src-tauri" / "icons"
SIZE = 1024


def lerp(c1, c2, t):
    return tuple(int(round(a + (b - a) * t)) for a, b in zip(c1, c2))


def gradient_tile(size: int) -> Image.Image:
    small = 256
    img = Image.new("RGBA", (small, small))
    px = img.load()
    c0 = (196, 169, 255)  # #c4a9ff
    c1 = (139, 92, 246)   # #8b5cf6
    c2 = (24, 22, 74)     # deep indigo
    for y in range(small):
        for x in range(small):
            t = 0.55 * x / (small - 1) + 0.45 * y / (small - 1)
            t = min(1.0, max(0.0, t))
            if t < 0.52:
                col = lerp(c0, c1, t / 0.52)
            else:
                col = lerp(c1, c2, (t - 0.52) / 0.48)
            px[x, y] = (col[0], col[1], col[2], 255)
    return img.resize((size, size), Image.BICUBIC)


def rounded_mask(size: int, radius: int, inset: int = 0) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(mask)
    draw.rounded_rectangle(
        (inset, inset, size - 1 - inset, size - 1 - inset), radius=radius, fill=255
    )
    return mask


def build_master() -> Image.Image:
    size = SIZE
    tile = gradient_tile(size).convert("RGBA")

    # Soft aurora glows.
    glow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse((-140, -180, 620, 540), fill=(255, 255, 255, 84))
    gd.ellipse((560, 560, 1180, 1180), fill=(34, 211, 238, 110))
    glow = glow.filter(ImageFilter.GaussianBlur(160))
    tile = Image.alpha_composite(tile, glow)

    # Top glass highlight.
    hi = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    hd = ImageDraw.Draw(hi)
    hd.ellipse((-260, -620, 1280, 300), fill=(255, 255, 255, 54))
    hi = hi.filter(ImageFilter.GaussianBlur(70))
    tile = Image.alpha_composite(tile, hi)

    # Glass envelope.
    env = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ed = ImageDraw.Draw(env)
    left, top, right, bottom = 196, 292, 828, 740
    shadow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle(
        (left + 6, top + 28, right + 6, bottom + 34), radius=64, fill=(10, 8, 44, 130)
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(34))
    tile = Image.alpha_composite(tile, shadow)

    ed.rounded_rectangle((left, top, right, bottom), radius=64, fill=(248, 246, 255, 236))
    # Subtle inner gradient at the bottom of the card.
    card_shade = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(card_shade).rounded_rectangle(
        (left, top + 220, right, bottom), radius=64, fill=(196, 181, 253, 60)
    )
    card_mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(card_mask).rounded_rectangle((left, top, right, bottom), radius=64, fill=255)
    card_shade.putalpha(
        Image.composite(card_shade.getchannel("A"), Image.new("L", (size, size), 0), card_mask)
    )
    tile = Image.alpha_composite(tile, card_shade)

    # Envelope flap: V from top corners to the middle.
    env = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ed = ImageDraw.Draw(env)
    flap = [(left + 26, top + 40), (size // 2, 540), (right - 26, top + 40)]
    ed.line(flap, fill=(91, 63, 196, 255), width=44, joint="curve")
    for x, y in (flap[0], flap[2]):
        ed.ellipse((x - 22, y - 22, x + 22, y + 22), fill=(91, 63, 196, 255))
    ed.ellipse((size // 2 - 22, 540 - 22, size // 2 + 22, 540 + 22), fill=(91, 63, 196, 255))
    # Cyan "new mail" notification dot.
    ed.ellipse((704, 232, 856, 384), fill=(34, 211, 238, 255))
    ed.ellipse((704, 232, 856, 384), outline=(248, 246, 255, 255), width=18)
    tile = Image.alpha_composite(tile, env)

    # Outer 1px light rim for the glass tile.
    rim = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(rim).rounded_rectangle(
        (14, 14, size - 15, size - 15), radius=232, outline=(255, 255, 255, 70), width=10
    )
    tile = Image.alpha_composite(tile, rim)

    mask = rounded_mask(size, 232)
    result = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    result.paste(tile, (0, 0), mask)
    return result


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    master = build_master()
    master.resize((1024, 1024), Image.LANCZOS).save(OUT / "icon.png")
    for name, px in {
        "32x32.png": 32,
        "128x128.png": 128,
        "128x128@2x.png": 256,
        "icon.png": 512,
    }.items():
        master.resize((px, px), Image.LANCZOS).save(OUT / name)
    ico_sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
    master.resize((256, 256), Image.LANCZOS).save(OUT / "icon.ico", format="ICO", sizes=ico_sizes)
    print("icons written to", OUT)


if __name__ == "__main__":
    main()
