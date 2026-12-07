#!/usr/bin/env python3
"""Makes the Carpet's model (assets/models/carpet*.glb/png) from the Overtaker's: its GLB and textures stay as they are
(parts, bones, texture), two flotation sponsons are added. No Blender needed. Textures become 512x1024: the mod's set
in the top half (its UVs are squeezed into it), a tile for the new parts in the bottom half.
    python3 tools/carpet_model.py"""
import json, pathlib, struct
import numpy as np
from PIL import Image

M = pathlib.Path(__file__).resolve().parent.parent / "assets" / "models"
b = (M / "overtaker.glb").read_bytes()
jl = struct.unpack("<I", b[12:16])[0]
j = json.loads(b[20:20 + jl])
bl = struct.unpack("<I", b[20 + jl:24 + jl])[0]
bin_ = bytearray(b[28 + jl:28 + jl + bl])

# squeeze existing UVs into the top half
for m in j["meshes"]:
    for p in m["primitives"]:
        acc = j["accessors"][p["attributes"]["TEXCOORD_0"]]
        bv = j["bufferViews"][acc["bufferView"]]
        o = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
        a = np.frombuffer(bytes(bin_[o:o + acc["count"] * 8]), "<f4").reshape(-1, 2).copy()
        a[:, 1] *= 0.5
        bin_[o:o + acc["count"] * 8] = a.astype("<f4").tobytes()


PANEL = (275 / 512, 180 / 1024, 485 / 512, 295 / 1024)  # hull top plate of the mod's texture: bevelled grey plating


def solid(rings):
    """Convex solid from two rings of 3D points (same count, same order): side quads + two caps, flat normals, UVs on the
    hull plating, winding fixed to point away from the centre."""
    P, N, U, I = [], [], [], []
    pts = np.array(rings[0] + rings[1], float)
    c = pts.mean(0)
    n = len(rings[0])
    faces = [rings[0], rings[1][::-1]] + [[rings[0][i], rings[0][(i + 1) % n], rings[1][(i + 1) % n], rings[1][i]] for i in range(n)]
    u0, v0, u1, v1 = PANEL
    for f in faces:
        f = [np.array(q, float) for q in f]
        nn = np.cross(f[1] - f[0], f[2] - f[0])
        nn /= np.linalg.norm(nn)
        if np.dot(nn, np.mean(f, 0) - c) < 0:
            f = f[::-1]
            nn = -nn
        k = len(P)
        P += [tuple(q) for q in f]
        N += [tuple(nn)] * len(f)
        uv = [(u0, v1), (u1, v1), (u1, v0), (u0, v0)]
        if len(f) == 4:
            U += uv
        else:  # cap: plan view of its own outline over the plating's flat middle
            zs, ys = [q[2] for q in f], [q[1] for q in f]
            U += [(u0 + (u1 - u0) * (0.15 + 0.7 * (q[2] - min(zs)) / (max(zs) - min(zs))),
                   v0 + (v1 - v0) * (0.25 + 0.5 * (q[1] - min(ys)) / (max(ys) - min(ys)))) for q in f]
        for i in range(1, len(f) - 1):
            I += [k, k + i, k + i + 1]
    return np.array(P, "<f4"), np.array(N, "<f4"), np.array(U, "<f4"), np.array(I, "<u2")


def merge(parts):
    P, N, U, I, o = [], [], [], [], 0
    for p, n, u, i in parts:
        P.append(p); N.append(n); U.append(u); I.append(i + o)
        o += len(p)
    return np.concatenate(P), np.concatenate(N), np.concatenate(U), np.concatenate(I).astype("<u2")


def pontoon(s):
    """Sloped-bow flotation float in the Overtaker's angular style: raked bow and stern, chamfered outer top edge, held to the hull by two struts."""
    prof = [(-5.6, 0.45), (-5.15, 0.15), (3.0, 0.15), (4.1, 0.85), (3.5, 1.7), (-5.15, 1.7), (-5.6, 1.25)]  # (z, y)
    xi, xo = s * 3.6, s * 4.75
    inner = [(xi, y, z) for z, y in prof]
    outer = []
    for z, y in prof:
        k = 0.5 if y > 1.0 else 0.0  # top corners pulled in: chamfer
        outer.append((xo - s * k, y, z))
    parts = [solid([inner, outer])]
    for z in (-3.4, 1.4):  # struts to the hull
        parts.append(solid([[(s * 3.2, 0.6, z - 0.35), (s * 3.2, 1.25, z - 0.35), (s * 3.2, 1.25, z + 0.35), (s * 3.2, 0.6, z + 0.35)],
                            [(xi, 0.6, z - 0.35), (xi, 1.25, z - 0.35), (xi, 1.25, z + 0.35), (xi, 0.6, z + 0.35)]]))
    return merge(parts)


def add(arr, typ, ct, target=None, minmax=False):
    while len(bin_) % 4:
        bin_.append(0)
    bv = {"buffer": 0, "byteOffset": len(bin_), "byteLength": arr.nbytes}
    if target:
        bv["target"] = target
    bin_.extend(arr.tobytes())
    j["bufferViews"].append(bv)
    ac = {"bufferView": len(j["bufferViews"]) - 1, "componentType": ct, "count": len(arr), "type": typ}
    if minmax:
        ac["min"], ac["max"] = arr.min(0).tolist(), arr.max(0).tolist()
    j["accessors"].append(ac)
    return len(j["accessors"]) - 1


for name, s in (("Sponson_Left", -1), ("Sponson_Right", 1)):
    P, N, U, I = pontoon(s)
    prim = {"attributes": {"POSITION": add(P, "VEC3", 5126, 34962, True), "NORMAL": add(N, "VEC3", 5126, 34962),
                           "TEXCOORD_0": add(U, "VEC2", 5126, 34962)}, "indices": add(I, "SCALAR", 5123, 34963), "material": 0}
    j["meshes"].append({"name": name, "primitives": [prim]})
    j["nodes"].append({"name": name, "mesh": len(j["meshes"]) - 1})
    j["nodes"][0]["children"].append(len(j["nodes"]) - 1)

j["buffers"][0]["byteLength"] = len(bin_)
js = json.dumps(j, separators=(",", ":")).encode()
js += b" " * (-len(js) % 4)
bb = bytes(bin_) + b"\0" * (-len(bin_) % 4)
(M / "carpet.glb").write_bytes(b"glTF" + struct.pack("<II", 2, 28 + len(js) + len(bb)) + struct.pack("<I4s", len(js), b"JSON") + js + struct.pack("<I4s", len(bb), b"BIN\0") + bb)

# textures: bottom half = new parts (dark grey-green plates, no team colour, flat normals)
for suf, fill in (("albedo", (78, 86, 78)), ("team", (0, 0, 0)), ("normal", (128, 128, 255))):
    im = Image.open(M / f"overtaker_{suf}.png")
    mode = im.mode
    out = Image.new(mode, (512, 1024), fill[0] if mode == "L" else fill)
    out.paste(im, (0, 0))
    out.save(M / f"carpet_{suf}.png")
