#!/usr/bin/env python3
"""Crony Gun Emplacement model: the Crony M1's turret (and nothing else of it) on a concrete platform.

    python3 tools/platform_turret.py            # -> assets/models/crony_emplacement{.glb,_albedo.png,_team.png,_normal.png}

Reads assets/models/crony.glb and its textures (numpy + Pillow only, no Blender): keeps the nodes `Turret`,
`Turret_Barrel`, `Turret_Muzzle` with their transforms and meshes, drops hull, exhausts and all machine guns,
and adds a stepped platform (square slab + octagonal plinth, flat shaded). Platform faces use UVs inside the
left strip of the atlas (u < 0.31), which only the Crony's hull used; that strip is repainted as concrete
(albedo is dark like the mod's: the model's `brightness` 2.1 lifts it), no team colour, flat normals.
Model units are the Crony's (`scale` 0.175 in JSON): platform 17 units = 3.0 world units, footprint 2 cells."""
import json
import math
import os
import struct

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
MODELS = os.path.join(HERE, "..", "assets", "models")
SRC, DST = "crony", "crony_emplacement"
STRIP = 0.31  # platform UVs stay left of this (the Crony's hull used it, the turret does not)

TOP = 3.35  # underside of the Crony's turret mesh, where its hull top was


def load_glb(path):
    b = open(path, "rb").read()
    n = struct.unpack("<I", b[12:16])[0]
    j = json.loads(b[20:20 + n])
    off = 20 + n
    bl = struct.unpack("<I", b[off:off + 4])[0]
    return j, b[off + 8:off + 8 + bl]


def accessor(j, bin_, i):
    a = j["accessors"][i]
    bv = j["bufferViews"][a["bufferView"]]
    k = {"VEC3": 3, "VEC2": 2, "SCALAR": 1}[a["type"]]
    dt = {5126: "<f4", 5123: "<u2", 5125: "<u4"}[a["componentType"]]
    return np.frombuffer(bin_, dt, count=a["count"] * k, offset=bv["byteOffset"] + a.get("byteOffset", 0)).reshape(-1, k)


class Mesh:
    def __init__(self):
        self.p, self.n, self.uv, self.i = [], [], [], []
        self.centre = np.zeros(3)  # inside of the solid being added: its faces are wound away from it

    def quad(self, a, b, c, d, uvr):
        """Flat quad a b c d (counter-clockwise seen from outside); uvr = (u0, v0, u1, v1) of the strip."""
        a, b, c, d = (np.array(v, float) for v in (a, b, c, d))
        nrm = np.cross(b - a, c - a)
        nrm /= np.linalg.norm(nrm)
        if np.dot(nrm, (a + b + c + d) / 4 - self.centre) < 0:  # wound inward: turn it round
            a, b, c, d = a, d, c, b
            nrm = -nrm
        base = len(self.p)
        u0, v0, u1, v1 = uvr
        for v, uv in ((a, (u0, v0)), (b, (u1, v0)), (c, (u1, v1)), (d, (u0, v1))):
            self.p.append(v)
            self.n.append(nrm)
            self.uv.append(uv)
        self.i += [base, base + 1, base + 2, base, base + 2, base + 3]

    def tri_fan(self, pts, up, uvr):
        """Flat polygon (convex, ordered counter-clockwise seen from above when `up`)."""
        pts = [np.array(v, float) for v in pts]
        base = len(self.p)
        u0, v0, u1, v1 = uvr
        k = len(pts)
        for t, v in enumerate(pts):
            ang = 2 * math.pi * t / k
            self.p.append(v)
            self.n.append(np.array([0, 1.0 if up else -1.0, 0]))
            self.uv.append((u0 + (u1 - u0) * (0.5 + 0.5 * math.cos(ang)), v0 + (v1 - v0) * (0.5 + 0.5 * math.sin(ang))))
        for t in range(1, k - 1):
            tri = [base, base + t, base + t + 1]
            a, b, c = (self.p[v] for v in tri)
            if (np.cross(b - a, c - a)[1] > 0) != up:
                tri = [base, base + t + 1, base + t]
            self.i += tri


def strip(slot):
    """UV rectangle of one of 8 horizontal bands in the concrete strip (faces differ a little)."""
    h = 1.0 / 8
    return (0.02, slot * h + 0.01, STRIP - 0.03, (slot + 1) * h - 0.01)


def ring(r, y, n=8):
    # octagon with flat sides facing +-x / +-z: vertices at 22.5 deg offsets (r = circumradius)
    return [(r * math.cos(2 * math.pi * (t + 0.5) / n), y, -r * math.sin(2 * math.pi * (t + 0.5) / n)) for t in range(n)]


def platform():
    m = Mesh()
    m.centre = np.array([0, 0.5, 0.0])
    # square slab 17 x 17, 1.0 high, sides slightly sloped in at the top
    h0, h1, y0, y1 = 8.5, 8.0, 0.0, 1.0
    c0 = [(-h0, y0, -h0), (h0, y0, -h0), (h0, y0, h0), (-h0, y0, h0)]
    c1 = [(-h1, y1, -h1), (h1, y1, -h1), (h1, y1, h1), (-h1, y1, h1)]
    for t in range(4):
        a, b = c0[t], c0[(t + 1) % 4]
        a1, b1 = c1[t], c1[(t + 1) % 4]
        # seen from outside, counter-clockwise: lower a -> lower b is clockwise from above, so go a, b, b1, a1
        # (y up, -z forward: for the side at -z, a=(-h,-h) b=(h,-h) gives outward normal -z)
        m.quad(a, b, b1, a1, strip(t))
    m.tri_fan([(-h1, y1, -h1), (-h1, y1, h1), (h1, y1, h1), (h1, y1, -h1)], True, strip(4))
    m.centre = np.array([0, 2.2, 0.0])
    # octagonal plinth, tapering 8.8 -> 7.6 up to the turret ring
    r0, r1 = 7.2, 6.2
    lo, hi = ring(r0, y1), ring(r1, TOP)
    for t in range(8):
        a, b = lo[t], lo[(t + 1) % 8]
        a1, b1 = hi[t], hi[(t + 1) % 8]
        # ring() runs clockwise seen from above (z negated), so a -> b with the top edge b1 -> a1 faces outward
        m.quad(b, a, a1, b1, strip(5 + t % 3))
    m.tri_fan(list(reversed(hi)), True, strip(6))
    # low parapet blocks at the four corners of the slab (sandbag-like cover, also reads as concrete)
    for sx in (-1, 1):
        for sz in (-1, 1):
            cx, cz, w, hh = sx * 6.6, sz * 6.6, 1.6, 1.7
            m.centre = np.array([cx, y1 + hh / 2, cz])
            lo4 = [(cx - w, y1, cz - w), (cx + w, y1, cz - w), (cx + w, y1, cz + w), (cx - w, y1, cz + w)]
            hi4 = [(x, y1 + hh, z) for x, _, z in lo4]
            for t in range(4):
                m.quad(lo4[t], lo4[(t + 1) % 4], hi4[(t + 1) % 4], hi4[t], strip(t))
            m.tri_fan([hi4[0], hi4[3], hi4[2], hi4[1]], True, strip(4))
    return m


def concrete(size):
    """Dark grey concrete with fine grain and faint stains for the strip (the model's brightness lifts it)."""
    rng = np.random.default_rng(1918)
    w, h = size
    g = rng.normal(0, 1, (h, w))
    blur = lambda a, k: sum(np.roll(np.roll(a, dx, 0), dy, 1) for dx in range(-k, k + 1) for dy in range(-k, k + 1)) / (2 * k + 1) ** 2
    low = blur(rng.normal(0, 1, (h, w)), 6) * 6
    img = 74 + 6 * g + 9 * low
    return np.clip(img, 0, 255)


def main():
    j, b = load_glb(os.path.join(MODELS, SRC + ".glb"))
    meshes = {m["name"]: m for m in j["meshes"]}
    nodes = {n["name"]: n for n in j["nodes"]}

    out_meshes = []  # (name, P, N, UV, I)
    plat = platform()
    out_meshes.append(("CRE_Platform", np.array(plat.p), np.array(plat.n), np.array(plat.uv), np.array(plat.i)))
    for name in ("Turret", "Turret_Barrel"):
        a = meshes[name]["primitives"][0]
        at = a["attributes"]
        out_meshes.append((name, accessor(j, b, at["POSITION"]), accessor(j, b, at["NORMAL"]), accessor(j, b, at["TEXCOORD_0"]), accessor(j, b, a["indices"]).reshape(-1)))

    blob = bytearray()
    views, accs, meshdefs = [], [], []
    for name, P, N, UV, I in out_meshes:
        attrs = {}
        for key, arr, typ, cnt in (("POSITION", P, "VEC3", 3), ("NORMAL", N, "VEC3", 3), ("TEXCOORD_0", UV, "VEC2", 2)):
            arr = np.asarray(arr, "<f4").reshape(-1, cnt)
            views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": arr.nbytes, "target": 34962})
            acc = {"bufferView": len(views) - 1, "componentType": 5126, "count": len(arr), "type": typ}
            if key == "POSITION":
                acc["min"], acc["max"] = arr.min(0).tolist(), arr.max(0).tolist()
            accs.append(acc)
            attrs[key] = len(accs) - 1
            blob += arr.tobytes()
        idx = np.asarray(I, "<u2")
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": idx.nbytes, "target": 34963})
        accs.append({"bufferView": len(views) - 1, "componentType": 5123, "count": len(idx), "type": "SCALAR"})
        blob += idx.tobytes()
        while len(blob) % 4:
            blob += b"\0"
        meshdefs.append({"name": name, "primitives": [{"attributes": attrs, "indices": len(accs) - 1, "material": 0}]})

    def keep(name, **kw):
        n = {k: v for k, v in nodes[name].items() if k != "children"}
        n.update(kw)
        return n

    gltf = {
        "asset": {"version": "2.0", "generator": "longrange platform_turret"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [
            {"name": "CRE0001", "mesh": 0, "children": [1]},
            keep("Turret", mesh=1, children=[2]),
            keep("Turret_Barrel", mesh=2, children=[3]),
            keep("Turret_Muzzle"),
        ],
        "meshes": meshdefs,
        "materials": j["materials"],
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accs,
    }
    js = json.dumps(gltf, separators=(",", ":")).encode()
    js += b" " * (-len(js) % 4)
    total = 12 + 8 + len(js) + 8 + len(blob)
    with open(os.path.join(MODELS, DST + ".glb"), "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total))
        f.write(struct.pack("<I4s", len(js), b"JSON") + js)
        f.write(struct.pack("<I4s", len(blob), b"BIN\0") + bytes(blob))

    # textures: the Crony's with the left strip repainted
    w = int(512 * STRIP) + 1
    alb = np.array(Image.open(os.path.join(MODELS, SRC + "_albedo.png")).convert("RGB"))
    c = concrete((w, 512))
    alb[:, :w, :] = np.stack([c * 1.0, c * 0.99, c * 0.95], -1).astype(np.uint8)
    Image.fromarray(alb).save(os.path.join(MODELS, DST + "_albedo.png"))
    team = np.array(Image.open(os.path.join(MODELS, SRC + "_team.png")).convert("L"))
    team[:, :w] = 0
    Image.fromarray(team).save(os.path.join(MODELS, DST + "_team.png"))
    nor = np.array(Image.open(os.path.join(MODELS, SRC + "_normal.png")).convert("RGB"))
    nor[:, :w, :] = (128, 128, 255)
    Image.fromarray(nor).save(os.path.join(MODELS, DST + "_normal.png"))

    allp = np.vstack([P for _, P, *_ in out_meshes[:1]])
    print("platform bounds", allp.min(0).round(2), allp.max(0).round(2), "(model units, x0.175 = world)")
    print("wrote", DST)


if __name__ == "__main__":
    main()
