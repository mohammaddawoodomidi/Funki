#!/usr/bin/env python3
"""Generate every Funki icon variant from one procedural design.

Outputs (relative to repo root):
  assets/icons/funki.ico                     multi-size Windows icon (exe resource, installer, shortcuts)
  assets/icons/funki-256.png                 embedded in the binary for the runtime window/taskbar icon
  assets/icons/hicolor/<N>x<N>/apps/funki.png  Linux icon theme sizes (deb, AppImage, .desktop)

Requires: Pillow.  Run:  python3 tools/gen_icons.py
"""
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icons"
S = 1024  # master canvas; downscaled with LANCZOS for crisp small sizes
SIZES = [16, 24, 32, 48, 64, 96, 128, 256, 512]
C1, C2 = (79, 70, 229), (168, 85, 247)      # indigo -> violet
INK = (67, 56, 202)                          # letter colour


def gradient(size, c1, c2):
    v = Image.linear_gradient("L").resize((size, size))
    h = v.transpose(Image.Transpose.ROTATE_90)
    mask = ImageChops.add(v, h, scale=2)
    return Image.composite(Image.new("RGB", (size, size), c2), Image.new("RGB", (size, size), c1), mask)


def rounded_layer(w, h, radius, fill):
    layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    x0, y0 = (S - w) // 2, (S - h) // 2
    d.rounded_rectangle([x0, y0, x0 + w, y0 + h], radius=radius, fill=fill)
    return layer, (x0, y0)


def build_master():
    bg = gradient(S, C1, C2).convert("RGBA")
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=int(S * 0.225), fill=255)
    bg.putalpha(mask)

    # back card (translucent, tilted left)
    back, _ = rounded_layer(int(S * 0.46), int(S * 0.58), int(S * 0.07), (255, 255, 255, 120))
    back = back.rotate(12, resample=Image.Resampling.BICUBIC, center=(S / 2, S / 2)).transform(
        (S, S), Image.Transform.AFFINE, (1, 0, int(S * 0.07), 0, 1, -int(S * 0.02)))
    # front card with soft shadow (tilted right)
    front, (x0, y0) = rounded_layer(int(S * 0.46), int(S * 0.58), int(S * 0.07), (255, 255, 255, 255))
    d = ImageDraw.Draw(front)
    w, h = int(S * 0.46), int(S * 0.58)
    # letter F built from rounded bars, centred on the card
    t = int(S * 0.075)                       # stroke thickness
    fx, fy = x0 + int(w * 0.30), y0 + int(h * 0.20)
    fw, fh = int(w * 0.42), int(h * 0.60)
    d.rounded_rectangle([fx, fy, fx + t, fy + fh], radius=t // 2, fill=INK)                     # stem
    d.rounded_rectangle([fx, fy, fx + fw, fy + t], radius=t // 2, fill=INK)                     # top bar
    d.rounded_rectangle([fx, fy + int(fh * 0.42), fx + int(fw * 0.78), fy + int(fh * 0.42) + t], radius=t // 2, fill=INK)  # mid bar
    front = front.rotate(-7, resample=Image.Resampling.BICUBIC, center=(S / 2, S / 2)).transform(
        (S, S), Image.Transform.AFFINE, (1, 0, -int(S * 0.03), 0, 1, int(S * 0.02)))
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    shadow.putalpha(front.getchannel("A").point(lambda a: int(a * 0.35)))
    shadow = shadow.filter(ImageFilter.GaussianBlur(S * 0.025)).transform(
        (S, S), Image.Transform.AFFINE, (1, 0, 0, 0, 1, -int(S * 0.02)))

    out = Image.alpha_composite(bg, back)
    out = Image.alpha_composite(out, shadow)
    out = Image.alpha_composite(out, front)
    # clip everything to the rounded-square silhouette
    out.putalpha(ImageChops.multiply(out.getchannel("A"), mask))
    return out


def main():
    master = build_master()
    OUT.mkdir(parents=True, exist_ok=True)
    for n in SIZES:
        img = master.resize((n, n), Image.Resampling.LANCZOS)
        d = OUT / "hicolor" / f"{n}x{n}" / "apps"
        d.mkdir(parents=True, exist_ok=True)
        img.save(d / "funki.png", optimize=True)
    master.resize((256, 256), Image.Resampling.LANCZOS).save(OUT / "funki-256.png", optimize=True)
    master.save(OUT / "funki.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    print("icons written to", OUT)


if __name__ == "__main__":
    main()
