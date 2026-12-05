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


def box(x0, x1, y0, y1, z0, z1):
    P, N, U, I = [], [], [], []
    faces = [((1, 0, 0), [(x1, y0, z1), (x1, y0, z0), (x1, y1, z0), (x1, y1, z1)]),
             ((-1, 0, 0), [(x0, y0, z0), (x0, y0, z1), (x0, y1, z1), (x0, y1, z0)]),
             ((0, 1, 0), [(x0, y1, z1), (x1, y1, z1), (x1, y1, z0), (x0, y1, z0)]),
             ((0, -1, 0), [(x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1)]),
             ((0, 0, 1), [(x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)]),
             ((0, 0, -1), [(x1, y0, z0), (x0, y0, z0), (x0, y1, z0), (x1, y1, z0)])]
    for n, q in faces:
        k = len(P)
        P += q
        N += [n] * 4
        U += [(0.1, 0.6), (0.4, 0.6), (0.4, 0.9), (0.1, 0.9)]
        I += [k, k + 1, k + 2, k, k + 2, k + 3]
    return np.array(P, "<f4"), np.array(N, "<f4"), np.array(U, "<f4"), np.array(I, "<u2")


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
    x0, x1 = sorted((s * 3.7, s * 4.7))
    P, N, U, I = box(x0, x1, 0.15, 1.7, -5.6, 3.6)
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
