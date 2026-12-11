"""Houses made for the map themes (assets/data/themes.json): Adriatic stone and plaster, Central European
plaster houses and gabled townhouses, village log and whitewashed houses, Soviet blocks, industrial flat-roofed
houses. Footprint 2 (4 x 4 units) unless noted; front is -y."""
import math

from kit import Kit, model, LOW
from mathutils import Matrix, Vector


def gable(k, x, y, w, l, z, rise, roof, gable_mat, over=0.18, ridge="y"):
    """Pitched roof on walls w (x) by l (y) topping out at z: the ridge runs along y (or x)."""
    if ridge == "x":
        with k.at((x, y, 0), rot=(0, 0, 90)):
            gable(k, 0, 0, l, w, z, rise, roof, gable_mat, over, "y")
        return
    tri = [(x - w / 2, z), (x + w / 2, z), (x, z + rise)]
    k.prism(tri, "y", y - l / 2, y + l / 2, gable_mat, caps={0: gable_mat, 1: gable_mat})
    a = math.atan2(rise, w / 2)
    half = (w / 2 + over) / math.cos(a)
    for s in (-1, 1):
        ex, ez = x + s * (w / 2 + over), z - over * math.tan(a)
        with k.at(((ex + x) / 2, y, (ez + z + rise) / 2 + 0.03), rot=(0, s * math.degrees(a), 0)):
            k.box((half, l + 2 * over, 0.07), (0, 0, 0), roof, faces={"bottom": "steel_d"})
    k.box((0.16, l + 2 * over, 0.09), (x, y, z + rise + 0.05), "steel_d")


def hip(k, x, y, w, l, z, rise, roof, over=0.2):
    tx, ty = ((w - l) / (w + 2 * over), 0.05) if w >= l else (0.05, (l - w) / (l + 2 * over))
    k.box((w + 2 * over, l + 2 * over, rise), (x, y, z + rise / 2), roof, taper=(max(tx, 0.05), max(ty, 0.05)), faces={"bottom": "steel_d"})


def chimney(k, x, y, z, h, mat="brick"):
    k.box((0.3, 0.3, h), (x, y, z + h / 2), mat)
    k.box((0.4, 0.4, 0.06), (x, y, z + h), "concrete")


def front_windows(k, cx, yf, span, z0, storeys, sh, cols, win=(0.36, 0.5), shutter=None, trim="white", skip=(), lit=0.0, seed=1):
    """Windows in a grid on a -y face at y=yf, with optional shutters either side."""
    shutter = None if LOW else shutter
    k.windows((cx, yf, z0 + storeys * sh / 2), (0, -1, 0), span, storeys * sh, storeys, cols, win=win, sill=sh * 0.3, frame=trim, skip=skip, lit=lit, seed=seed)
    if shutter:
        for r in range(storeys):
            for c in range(cols):
                if (r, c) in skip:
                    continue
                x = cx - span / 2 + span / cols * (c + 0.5)
                z = z0 + r * sh + sh * 0.3 + win[1] / 2
                for s in (-1, 1):
                    k.box((0.13, 0.04, win[1] + 0.08), (x + s * (win[0] / 2 + 0.15), yf - 0.03, z), shutter)


def side_windows(k, x_face, sx, span, z0, storeys, sh, cols, win=(0.36, 0.5), trim="white", skip=(), yc=0.0):
    k.windows((x_face, yc, z0 + storeys * sh / 2), (sx, 0, 0), span, storeys * sh, storeys, cols, win=win, sill=sh * 0.3, frame=trim, skip=skip)


def balcony(k, x, y, z, w, d=0.4, mat="concrete"):
    if LOW:
        return
    k.box((w, d, 0.07), (x, y - d / 2, z), mat)
    k.box((w, 0.03, 0.04), (x, y - d, z + 0.34), "black")
    for i in range(int(w / 0.18) + 1):
        k.box((0.025, 0.025, 0.34), (x - w / 2 + i * w / int(w / 0.18), y - d, z + 0.17), "black")


# Models are made at a nominal size by parameters (width w, length l, wall height h, storeys, roof rise) and the
# `sized` variants (suffix _l: low house, _t: tall house) are then fitted to their box exactly (a final scale that
# is only a few percent when the parameters are right), so that every theme's stand-in for a base building has
# the same hit box as the building: `BOXES`.
BOXES = {"l": (3.0, 2.0, 3.0), "t": (3.4, 3.4, 3.4)}  # width, height, length
_SCALE = None
_SUFFIX = ""


def mk(name):
    k = Kit(name + _SUFFIX)
    if _SCALE:
        k.xf[0] = Matrix.Diagonal(Vector((_SCALE[0], _SCALE[1], _SCALE[2], 1.0)))
    return k


def sized(fn, suffix, **params):
    """A model function making `fn(**params)` fitted to BOXES[suffix]."""
    box = BOXES[suffix]

    def make():
        global _SCALE, _SUFFIX
        _SCALE, _SUFFIX = None, "_" + suffix
        probe = fn(**params)
        probe.finish()
        hb = probe.hit_box
        _SCALE = (box[0] / hb[0], box[2] / hb[2], box[1] / hb[1])  # x, y (length), z (height)
        k = fn(**params)
        _SCALE, _SUFFIX = None, ""
        return k

    make.is_model = True
    make.__name__ = fn.__name__ + "_" + suffix
    return make


# ---------------------------------------------------------------- Adriatic

@model
def adr_stone_house(w=3.5, l=3.0, h=2.5, st=2, rise=1.0):
    """Dalmatian stone house: dressed limestone, green shutters, an iron balcony, a hipped terracotta roof."""
    k = mk("adr_stone_house")
    sh = h / st
    k.box((w, l, h), (0, 0, h / 2), "stone", faces={"top": "stone_d"})
    k.box((w + 0.16, l + 0.16, 0.1), (0, 0, h + 0.04), "stone")  # cornice
    hip(k, 0, 0, w, l, h + 0.05, rise, "terracotta", over=0.28)
    chimney(k, w * 0.26, l * 0.13, h + rise * 0.6, rise * 0.7, "stone")
    cols = 3 if w > 3 else 2
    front_windows(k, 0, -l / 2, w - 0.5, 0.25, st, sh, cols, win=(0.34, 0.52), shutter="shutter_g", trim="stone", skip=((0, 1),) if cols == 3 else (), seed=2)
    k.door((0, -l / 2, 0.22), (0, -1, 0), 0.55, 1.0, "door", frame="stone")
    k.box((0.85, 0.05, 0.1), (0, -l / 2 - 0.03, 1.3), "stone")  # lintel
    if st > 1:
        balcony(k, 0, -l / 2, 1.55, 1.1)
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.7, 0.25, st, sh, 2, win=(0.32, 0.5), trim="stone")
    k.windows((0, l / 2, 0.25 + st * sh / 2), (0, 1, 0), w - 0.8, st * sh, st, 2, win=(0.34, 0.5), sill=0.35, frame="stone")
    return k


@model
def adr_townhouse(w=3.4, l=2.9, st=3, sh=1.2, rise=1.0):
    """Tall narrow town house of ochre or pink plaster with blue shutters and a ridge roof along the street."""
    k = mk("adr_townhouse")
    h = st * sh
    k.box((w, l, h), (0, 0, h / 2), "plaster_ochre", faces={"top": "stone_d"})
    for sx in (-1, 1):  # stone quoins
        for i in range(int(h / 0.5) - 1):
            k.box((0.22 + 0.08 * (i % 2), 0.22, 0.22), (sx * (w / 2 - 0.06), -l / 2 + 0.01, 0.4 + i * 0.5), "stone")
    k.box((w + 0.2, l + 0.2, 0.1), (0, 0, h + 0.04), "stone")
    gable(k, 0, 0, w, l, h + 0.09, rise, "terracotta", "plaster_ochre", over=0.26, ridge="x")
    chimney(k, -1.0, 0.0, h + rise / 2, rise * 0.8, "stone")
    front_windows(k, 0, -l / 2, w - 0.4, 0.3, st, sh, 3, win=(0.3, 0.5), shutter="shutter_b", trim="stone", skip=((0, 1),), seed=4)
    k.door((0, -l / 2, 0.25), (0, -1, 0), 0.55, 1.0, "door", frame="stone")
    balcony(k, 0.0, -l / 2, 1.5, 0.9)
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.8, 0.3, st, sh, 2, win=(0.3, 0.46), trim="stone")
    return k


# ---------------------------------------------------------------- Central European

@model
def ce_plaster_house(w=3.4, l=3.1, st=2, sh=1.2, rise=1.15):
    """Plain two-storey plaster house: a string course, framed windows, a small canopy over the door, a tiled gable roof."""
    k = mk("ce_plaster_house")
    h = st * sh + 0.2
    k.box((w, l, h), (0, 0, h / 2), "plaster_cream", faces={"top": "concrete"})
    if st > 1:
        k.box((w + 0.06, l + 0.06, 0.08), (0, 0, 0.2 + sh), "plaster_w")  # string course
    k.box((w + 0.14, l + 0.14, 0.1), (0, 0, h + 0.03), "plaster_w")  # eaves cornice
    gable(k, 0, 0, w, l, h + 0.08, rise, "roof_tile", "plaster_cream", over=0.24, ridge="x")
    chimney(k, w * 0.26, 0.2, h + rise / 2, rise * 0.8)
    cols = 3 if w > 3 else 2
    front_windows(k, 0, -l / 2, w - 0.6, 0.3, st, sh, cols, win=(0.38, 0.54), trim="white", skip=((0, 1),) if cols == 3 else (), seed=5)
    k.door((0, -l / 2, 0.24), (0, -1, 0), 0.55, 1.0, "door", frame="white")
    k.box((1.0, 0.45, 0.07), (0, -l / 2 - 0.22, min(1.35, 0.3 + sh)), "concrete")  # canopy
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.8, 0.3, st, sh, 2, win=(0.34, 0.5), trim="white")
    k.windows((0, l / 2, 0.3 + st * sh / 2), (0, 1, 0), w - 0.6, st * sh, st, cols, win=(0.36, 0.5), sill=0.35, frame="white")
    return k


@model
def ce_gabled_townhouse(w=3.0, l=3.4, st=3, sh=1.15, rise=1.3):
    """Pastel three-storey townhouse behind a stepped front gable."""
    k = mk("ce_gabled_townhouse")
    h = st * sh
    k.box((w, l, h), (0, 0, h / 2), "plaster_sky", faces={"top": "roof_tar"})
    for i, fw in enumerate((w, w * 0.78, w * 0.56, w * 0.34)):  # stepped gable on the front
        k.box((fw, 0.32, 0.3), (0, -l / 2 + 0.16, h + 0.15 + i * 0.3), "plaster_sky")
        k.box((fw + 0.08, 0.36, 0.06), (0, -l / 2 + 0.16, h + 0.3 + i * 0.3), "stone")
    gable(k, 0, 0.1, w, l - 0.4, h, rise, "roof_brown", "plaster_sky", over=0.12, ridge="y")
    chimney(k, 0.6, 0.9, h + rise * 0.6, rise * 0.6)
    front_windows(k, 0, -l / 2, w - 0.4, 0.3, st, sh, 2, win=(0.4, 0.55), trim="white", skip=((0, 0),), seed=6)
    k.door((-0.52, -l / 2, 0.25), (0, -1, 0), 0.55, 1.0, "door", frame="white")
    k.box((1.0, 0.2, 0.08), (-0.52, -l / 2 - 0.1, 1.35), "stone")
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.8, 0.3, st, sh, 2, win=(0.32, 0.48), trim="white")
    return k


# ---------------------------------------------------------------- village

@model
def vil_log_house(w=3.4, l=3.0, h=1.45, rise=1.1):
    """Log house: horizontal timber walls, blue-framed windows, a wooden porch and a green sheet roof."""
    k = mk("vil_log_house")
    k.box((w, l, h + 0.18), (0, 0, (h + 0.18) / 2), "log", faces={"top": "log_d"})
    for sx in (-1, 1):  # log ends sticking out at the corners
        for sy in (-1, 1):
            for i in range(max(2, int(h / 0.28))):
                k.box((0.16, 0.16, 0.12), (sx * (w / 2 + 0.02), sy * (l / 2 + 0.02), 0.3 + i * 0.28), "log_d")
    gable(k, 0, 0, w, l, 0.18 + h, rise, "corr_green", "log", over=0.3, ridge="x")
    chimney(k, -0.9, 0.3, 0.18 + h + rise * 0.5, rise * 0.8, "brick")
    front_windows(k, 0, -l / 2, w - 0.6, 0.25, 1, h - 0.15, 3 if w > 3 else 2, win=(0.4, 0.5), trim="trim_blue", skip=((0, 1),) if w > 3 else (), seed=7)
    for x in ((-0.95, 0.95) if w > 3 else (-0.8, 0.8)):  # carved shutters
        for s in (-1, 1):
            k.box((0.12, 0.04, 0.58), (x + s * 0.34, -l / 2 - 0.03, 0.18 + 0.4 + 0.25), "trim_blue")
    k.door((0, -l / 2, 0.2), (0, -1, 0), 0.55, 0.95, "door", frame="trim_blue")
    k.box((1.3, 0.8, 0.07), (0, -l / 2 - 0.4, 1.25), "corr_green")  # porch roof
    for sx in (-0.6, 0.6):
        k.box((0.09, 0.09, 1.05), (sx, -l / 2 - 0.75, 0.72), "wood")
    k.box((1.3, 0.8, 0.07), (0, -l / 2 - 0.4, 0.22), "wood")
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.8, 0.25, 1, h - 0.15, 2, win=(0.36, 0.46), trim="trim_blue")
    return k


@model
def vil_white_house(w=3.3, l=3.1, h=1.5, rise=1.3):
    """Whitewashed village house under a hipped thatch roof, blue trim and a veranda."""
    k = mk("vil_white_house")
    k.box((w, l, h + 0.2), (0, 0, (h + 0.2) / 2), "plaster_w", faces={"top": "plaster_w"})
    hip(k, 0, 0, w, l, 0.2 + h, rise, "thatch", over=0.42)
    chimney(k, 0.7, 0.2, 0.2 + h + rise * 0.6, rise * 0.6, "brick")
    front_windows(k, 0, -l / 2, w - 0.5, 0.3, 1, h - 0.2, 3 if w > 3 else 2, win=(0.4, 0.52), shutter="shutter_b", trim="trim_blue", skip=((0, 1),) if w > 3 else (), seed=8)
    k.door((0, -l / 2, 0.2), (0, -1, 0), 0.55, 0.95, "door", frame="trim_blue")
    k.box((1.5, 0.7, 0.07), (0, -l / 2 - 0.35, 1.3), "thatch")
    for sx in (-0.65, 0.65):
        k.box((0.09, 0.09, 1.1), (sx, -l / 2 - 0.65, 0.72), "trim_blue")
    k.box((1.5, 0.7, 0.07), (0, -l / 2 - 0.35, 0.22), "wood")
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.8, 0.3, 1, h - 0.2, 2, win=(0.36, 0.48), trim="trim_blue")
    return k


# ---------------------------------------------------------------- Soviet

@model
def sov_stalinka(w=3.8, l=3.4, st=3, sh=1.15, rise=0.75):
    """Post-war three-storey block: yellow plaster, a columned entrance, a cornice and a hipped sheet roof."""
    k = mk("sov_stalinka")
    h = st * sh
    k.box((w, l, h), (0, 0, h / 2), "plaster_y", faces={"top": "concrete"})
    k.box((w + 0.25, l + 0.25, 0.16), (0, 0, h + 0.05), "plaster_w")  # cornice
    hip(k, 0, 0, w, l, h + 0.1, rise, "corr_green", over=0.2)
    front_windows(k, 0, -l / 2, w - 0.5, 0.3, st, sh, 4 if w > 3.4 else 3, win=(0.36, 0.56), trim="white", skip=((0, 1), (0, 2)) if w > 3.4 else ((0, 1),), seed=9)
    # entrance portico
    k.box((1.0, 0.55, 0.12), (0, -l / 2 - 0.28, 1.45), "concrete")
    for sx in (-0.42, 0.42):
        k.cyl(0.08, 1.2, (sx, -l / 2 - 0.5, 0.3), "plaster_w", axis="z", seg=10)
    k.door((0, -l / 2, 0.3), (0, -1, 0), 0.7, 1.1, "metal_door", frame="white")
    k.box((1.2, 0.5, 0.08), (0, -l / 2 - 0.25, 0.28), "concrete")
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.6, 0.3, st, sh, 3, win=(0.34, 0.54), trim="white")
    return k


@model
def sov_block5():
    """Five-storey prefab slab (footprint 4): three stairwell entrances, a balcony strip, a flat tarred roof."""
    k = mk("sov_block5")
    w, l, sh = 7.4, 3.4, 1.2
    h = 5 * sh
    k.box((w, l, h + 0.3), (0, 0, (h + 0.3) / 2), "panel_grey", faces={"top": "roof_tar"})
    k.box((w + 0.12, l + 0.12, 0.2), (0, 0, 0.3 + h + 0.05), "concrete")
    front_windows(k, 0, -l / 2, w - 0.6, 0.55, 5, sh, 9, win=(0.3, 0.5), trim="white", skip=tuple((0, c) for c in (1, 4, 7)), lit=0.1, seed=10)
    for x in (-2.4, 0.0, 2.4):
        k.box((1.3, 0.55, 0.1), (x, -l / 2 - 0.27, 1.7), "concrete")  # entrance canopy
        k.door((x, -l / 2, 0.3), (0, -1, 0), 0.7, 1.15, "metal_door", frame="white")
    for f in range(1, 5):
        for x in (-3.0, -1.2, 1.2, 3.0):
            balcony(k, x, -l / 2, 0.3 + f * sh, 0.9, d=0.4)
    k.windows((0, l / 2, 0.3 + h / 2), (0, 1, 0), w - 0.6, h, 5, 9, win=(0.3, 0.5), sill=0.35, skip=tuple((0, c) for c in (1, 4, 7)))
    for sx in (-1, 1):
        k.box((0.9, 0.9, 0.5), (sx * 2.2, 0.0, 0.3 + h + 0.35), "concrete", faces={"top": "roof_tar"})  # roof access
    return k


# ---------------------------------------------------------------- industrial

@model
def ind_flat_house(w=3.5, l=3.4, h=2.4, st=2):
    """Flat-roofed utilitarian house of block and brick: ribbon windows, a steel door, roof vents and a tank."""
    k = mk("ind_flat_house")
    sh = (h - 0.2) / st
    k.box((w, l, h * 0.4), (0, 0, h * 0.2), "brick_y")
    k.box((w, l, h * 0.6), (0, 0, h * 0.4 + h * 0.3), "concrete_l", faces={"top": "roof_tar"})
    k.box((w + 0.2, l + 0.2, 0.14), (0, 0, h + 0.07), "concrete")
    cols = 3 if w > 3 else 2
    front_windows(k, 0, -l / 2, w - 0.4, 0.2, st, sh, cols, win=(0.5, 0.42), trim="steel_d", skip=((0, 1),) if cols == 3 else (), seed=11)
    k.door((0, -l / 2, 0.1), (0, -1, 0), 0.7, min(1.1, sh), "metal_door", frame="steel_d")
    k.box((1.0, 0.45, 0.07), (0, -l / 2 - 0.22, min(1.35, 0.2 + sh)), "steel_d")
    for sx in (-1, 1):
        side_windows(k, sx * w / 2, sx, l - 0.8, 0.2, st, sh, 2, win=(0.44, 0.4), trim="steel_d")
    for x in (-1.0, 0.1):
        k.box((0.5, 0.5, 0.4), (x, 0.7, h + 0.34), "steel_d", faces={"top": "roof_tar"})  # vents
    k.cyl(0.4, 0.8, (1.0, 0.9, h + 0.14), "corr", axis="z", seg=12)  # tank
    k.box((0.05, 1.2, 0.04), (1.0, 0.3, h + 0.5), "gun")
    return k


# ---------------------------------------------------------------- sized for the base houses' boxes
# _l: low house (one storey), box BOXES["l"]; _t: tall house, box BOXES["t"]. Parameters aim near the box; `sized`
# makes the last bit exact.
_VARIANTS = [
    (adr_stone_house, "l", dict(w=2.6, l=2.6, h=1.2, st=1, rise=0.55)),
    (adr_stone_house, "t", dict(w=3.0, l=2.8, h=2.0, st=2, rise=0.75)),
    (adr_townhouse, "t", dict(w=2.9, l=2.8, st=2, sh=1.05, rise=0.8)),
    (ce_plaster_house, "l", dict(w=2.7, l=2.6, st=1, sh=1.1, rise=0.55)),
    (ce_plaster_house, "t", dict(w=3.0, l=2.9, st=2, sh=1.1, rise=0.85)),
    (ce_gabled_townhouse, "t", dict(w=2.8, l=3.0, st=2, sh=1.0, rise=0.9)),
    (vil_log_house, "l", dict(w=2.7, l=2.6, h=1.05, rise=0.6)),
    (vil_log_house, "t", dict(w=3.0, l=2.8, h=1.9, rise=0.9)),
    (vil_white_house, "l", dict(w=2.7, l=2.6, h=1.05, rise=0.6)),
    (vil_white_house, "t", dict(w=3.0, l=2.8, h=1.8, rise=0.9)),
    (sov_stalinka, "t", dict(w=3.0, l=2.9, st=3, sh=0.9, rise=0.5)),
    (ind_flat_house, "l", dict(w=2.8, l=2.7, h=1.7, st=1)),
    (ind_flat_house, "t", dict(w=3.0, l=2.9, h=2.6, st=2)),
]
for _fn, _s, _p in _VARIANTS:
    _m = sized(_fn, _s, **_p)
    globals()[_m.__name__] = _m
