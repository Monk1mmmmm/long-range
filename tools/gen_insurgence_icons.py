#!/usr/bin/env python3
"""Portraits of the Insurgence's fittings (workshop, hangar, generator, scrap recycler, aid station): a patched house with
the function's sign on it. 64x64 with the white halo of the other portraits. Others: tools/render_icons.py."""
import math, os
from PIL import Image, ImageDraw, ImageFilter
import numpy as np

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
S = 256


def glow(img):
    a = np.array(img)[..., 3]
    m = Image.fromarray(a).filter(ImageFilter.MaxFilter(3))
    halo = np.clip(np.array(m.filter(ImageFilter.GaussianBlur(1.6)), np.float32) / 255 * 1.5, 0, 1) * 0.85
    out = np.zeros(a.shape + (4,), np.float32)
    out[..., :3], out[..., 3] = 235, halo * 255
    base = Image.fromarray(out.astype(np.uint8))
    base.alpha_composite(img)
    return base


def house():
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.polygon([(40, 120), (128, 52), (216, 120)], fill=(150, 98, 70, 255))          # rusty roof
    d.rectangle([56, 118, 200, 214], fill=(128, 112, 92, 255))                       # planks
    d.rectangle([56, 118, 98, 214], fill=(84, 112, 150, 255))                        # blue sheet patch
    d.rectangle([172, 150, 200, 214], fill=(96, 80, 64, 255))
    return im, d


def sign(d, kind):
    w = (245, 245, 235, 255)
    cx, cy = 128, 168
    if kind == "workshop":
        d.ellipse([cx - 26, cy - 26, cx + 26, cy + 26], outline=w, width=9)
        for i in range(8):
            a = i * math.pi / 4
            d.line([cx + math.cos(a) * 26, cy + math.sin(a) * 26, cx + math.cos(a) * 38, cy + math.sin(a) * 38], fill=w, width=10)
    elif kind == "hangar":
        d.polygon([(cx, cy - 34), (cx + 36, cy + 28), (cx, cy + 12), (cx - 36, cy + 28)], fill=w)
    elif kind == "generator":
        d.polygon([(cx + 8, cy - 40), (cx - 22, cy + 4), (cx - 2, cy + 4), (cx - 10, cy + 40), (cx + 24, cy - 8), (cx + 2, cy - 8)], fill=(255, 224, 80, 255))
    elif kind == "recycler":
        d.polygon([(cx - 32, cy + 30), (cx + 32, cy + 30), (cx + 20, cy - 24), (cx - 20, cy - 24)], fill=w)
        d.rectangle([cx - 12, cy - 12, cx + 12, cy + 18], fill=(120, 120, 120, 255))
    else:
        d.rectangle([cx - 10, cy - 34, cx + 10, cy + 34], fill=(230, 60, 50, 255))
        d.rectangle([cx - 34, cy - 10, cx + 34, cy + 10], fill=(230, 60, 50, 255))


for kind in ("workshop", "hangar", "generator", "recycler", "aid_station"):
    im, d = house()
    sign(d, kind)
    bb = im.getchannel("A").getbbox()
    im = im.crop(bb)
    k = 58 / max(im.size)
    im = im.resize((round(im.width * k), round(im.height * k)), Image.LANCZOS)
    cv = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    cv.alpha_composite(im, ((64 - im.width) // 2, (64 - im.height) // 2))
    glow(cv).save(os.path.join(ROOT, "assets", "icons", "units", kind + ".png"))
    print(kind)
