"""The Insurgence's own models: a human resistance in a machine world. People are small (a man is about 1 world unit
tall), vehicles are consumer cars and farm machines made into fighting machines with welded plates, aircraft are
hang gliders and farm planes, boats are canoes and fishing boats, buildings are slums of boards and corrugated sheet,
fortifications are sandbags, tyres and pallets, and the perimeter monitoring stations are poles with webcams.
Weathered and patched everywhere: faded paint, rust, tarpaulins. Team colour: armbands, scarves, painted stripes.
Run with `.venv/bin/python art/build.py leader militia ...` (see art/build.py)."""
import math

import numpy as np

from kit import HD, Kit, along, model, rgb, tiles, tile_plain, tile_corrugated, tile_wood, tile_dirt, tile_steel
import models_air as air
import people_hd

# ---------------------------------------------------------------- extra tiles for this faction
_T = tiles()
_T.update({
    "cloth_olive": tile_plain(rgb(84, 94, 68), 1.0, 0.16, seed=81), "cloth_brown": tile_plain(rgb(112, 84, 60), 1.0, 0.16, seed=82),
    "cloth_grey": tile_plain(rgb(110, 112, 112), 1.0, 0.16, seed=83), "cloth_black": tile_plain(rgb(40, 40, 42), 1.0, 0.1, seed=84),
    "jeans": tile_plain(rgb(58, 74, 106), 1.0, 0.14, seed=85), "skin": tile_plain(rgb(206, 160, 128), 1.0, 0.04, seed=86),
    "hair": tile_plain(rgb(60, 44, 34), 1.0, 0.05, seed=87), "camo": tile_plain(rgb(76, 88, 58), 1.0, 0.3, seed=88),
    "paint_blue": tile_plain(rgb(54, 84, 130), 1.5, 0.22, seed=90), "paint_red": tile_plain(rgb(150, 50, 42), 1.5, 0.22, seed=91),
    "paint_white": tile_plain(rgb(200, 200, 192), 1.5, 0.24, seed=92), "paint_yellow": tile_plain(rgb(196, 166, 58), 1.5, 0.22, seed=93),
    "paint_green": tile_plain(rgb(70, 108, 80), 1.5, 0.22, seed=94), "paint_grey": tile_plain(rgb(124, 128, 128), 1.5, 0.22, seed=95),
    "paint_orange": tile_plain(rgb(196, 112, 44), 1.5, 0.22, seed=96),
    "plank": tile_wood(rgb(132, 118, 98), 1.0, seed=97), "plank_d": tile_wood(rgb(88, 74, 60), 1.0, seed=98),
    "sheet_rust": tile_corrugated(rgb(148, 98, 68), seed=99), "sheet_blue": tile_corrugated(rgb(84, 112, 150), seed=100),
    "sheet_green": tile_corrugated(rgb(88, 124, 98), seed=101), "sheet_grey": tile_corrugated(rgb(142, 144, 142), seed=102),
    "tarp_blue": tile_plain(rgb(66, 110, 168), 1.2, 0.2, seed=103), "tarp_green": tile_plain(rgb(74, 112, 74), 1.2, 0.2, seed=104),
    "tarp_orange": tile_plain(rgb(204, 120, 40), 1.2, 0.2, seed=105), "plate": tile_steel(rgb(96, 98, 92), 1.2, (0.7, 0.5), seed=106),
    "plate_rust": tile_dirt(rgb(128, 82, 52), 1.2, seed=107), "earth": tile_dirt(rgb(112, 92, 66), 2.0, seed=108),
    "leather": tile_plain(rgb(74, 52, 38), 1.0, 0.18, seed=110),
})
# ---- worn, patched surfaces for the vehicles: sun-faded paint over rust, scratches, dents, panel seams, dust
from kit import Tile, fbm


def tile_worn(col, seed, rust=0.5, size=1.5, panels=(0.75, 0.75), n=512):
    t = Tile(size, n)
    t.fill(col)
    t.grime(0.34, 3, seed)                      # fading and dirt, big patches
    t.grime(0.22, 14, seed + 1)
    t.grime(0.16, 64, seed + 2)                 # fine grain
    dent = fbm(n, 5, seed + 3)
    t.c *= (0.88 + 0.24 * dent)[..., None]       # dents and waves in the panels
    # rust: patches that bite in from where the paint has gone, with a darker core and an orange fringe
    r = fbm(n, 4, seed + 4)
    edge = np.clip((r - (0.66 - 0.2 * rust)) * 9.0, 0, 1)
    core = np.clip((r - (0.74 - 0.2 * rust)) * 9.0, 0, 1)
    fine = fbm(n, 48, seed + 5)
    rcol = np.array([140, 78, 42]) / 255.0
    dark = np.array([84, 46, 30]) / 255.0
    for m, c in ((edge, rcol), (core, dark)):
        w = (m * (0.55 + 0.45 * fine))[..., None]
        t.c = t.c * (1 - w) + c * w
    # bare-metal scratches and chips along thin ridges of noise
    for k, cells in enumerate((9, 17)):
        ridge = np.abs(fbm(n, cells, seed + 10 + k, 3) - 0.5)
        sc = ridge < 0.006
        t.c[sc] = t.c[sc] * 0.4 + np.array([0.62, 0.62, 0.6]) * 0.6
    # chips: small bright-edged specks of exposed metal
    chip = fbm(n, 90, seed + 20, 2) > 0.74
    t.c[chip] = t.c[chip] * 0.45 + np.array([0.35, 0.34, 0.33]) * 0.55
    t.lines(panels[0], panels[1], 0.55)           # panel seams
    t.dots(panels[0] / 5, panels[1], 0.01, 0.62, oy=0.03)
    # dust: a pale veil on the high-frequency noise
    dust = fbm(n, 6, seed + 30, 3)
    t.c = t.c * (1 - 0.22 * dust[..., None]) + np.array([0.55, 0.5, 0.42]) * 0.22 * dust[..., None]
    t.c = np.clip(t.c, 0, 1)
    return t


def tile_hull(base, seed, team=False, rust=0.0, size=2.4, panels=(1.2, 0.8), n=512):
    """The metallic look of the mod's hulls (Crony, Overtaker, Commander): brushed grey steel cut into inset panels with
    bevelled bright rims, dark seams, rivets, edge chips and vents. With `team` the panel insides carry the owner's colour."""
    t = Tile(size, n)
    t.fill(base)
    rng = np.random.default_rng(seed)
    rows = rng.random(n)
    rows = np.convolve(np.r_[rows, rows[:8]], np.ones(5) / 5, "same")[:n]
    t.c *= (0.93 + 0.14 * rows)[:, None, None]            # brushed grain
    t.grime(0.22, 4, seed)
    t.grime(0.12, 30, seed + 1)
    px, py = panels
    fx, fy = (t.x % px), (t.y % py)
    m = 0.06                                               # width of the bevel
    gap = 0.008
    dl, dr = fx, px - fx
    db, dt = fy, py - fy
    d = np.minimum(np.minimum(dl, dr), np.minimum(db, dt))
    seam = d < gap
    rim = (d >= gap) & (d < m)
    inner = d >= m
    t.c[inner] *= 1.04
    # bevel: light on the upper and left rims, dark on the lower and right ones
    lit = rim & ((dt < dl) | (dl < db)) & ((dt <= dr) | (dl <= dr)) & ((dt < db) | (dl < dr))
    lit = rim & (np.minimum(dt, dl) < np.minimum(db, dr))
    t.c[lit] *= 1.32
    t.c[rim & ~lit] *= 0.62
    t.c[seam] *= 0.28
    # panel plates: every other panel is a slightly different tone
    pid = (np.floor(t.x / px) + 3 * np.floor(t.y / py)).astype(int)
    tone = (np.random.default_rng(seed + 7).random(64)[pid % 64] - 0.5) * 0.16
    t.c *= (1 + tone)[..., None]
    # rivets along the inside of each panel
    t.dots(px / 4, py, 0.011, 0.55, ox=0.0, oy=m * 0.55)
    t.dots(px / 4, py, 0.011, 0.55, ox=0.0, oy=py - m * 0.55)
    # edge chips and scuffs on the rims
    chip = fbm(n, 70, seed + 3, 2)
    wear = rim & (chip > 0.64)
    t.c[wear] = t.c[wear] * 0.5 + 0.5 * 0.82
    scratch = np.abs(fbm(n, 12, seed + 4, 3) - 0.5) < 0.005
    t.c[scratch & inner] *= 1.3
    # a vent grille on one panel in eight
    vent = (pid % 8 == 5) & (d > m * 1.6) & (dl > 0.12) & (dr > 0.12) & (db > 0.12) & (dt > 0.12)
    t.c[vent & ((fy % 0.03) < 0.014)] *= 0.35
    w = np.zeros((n, n))
    if rust:
        # rust: blotches eating in from the seams and rims, a darker core, streaks running down from them
        r = fbm(n, 6, seed + 5) + 0.12 * np.clip(1 - d / 0.1, 0, 1)
        w = np.clip((r - (0.78 - 0.22 * rust)) * 6, 0, 1) * (0.55 + 0.45 * fbm(n, 44, seed + 6))
        streak = np.clip((fbm(n, 3, seed + 9, 2) - 0.5) * 3, 0, 1) * np.clip(np.sin(t.x * 90 + 3 * fbm(n, 8, seed + 10, 2)) * 0.5 + 0.5, 0, 1) ** 6
        w = np.clip(w + streak * 0.3 * rust, 0, 1)
        core = np.clip(w - 0.6, 0, 1) * 2.5
        t.c = t.c * (1 - w[..., None]) + np.array([0.52, 0.3, 0.17]) * w[..., None]
        t.c = t.c * (1 - 0.5 * core[..., None]) + np.array([0.28, 0.15, 0.09]) * 0.5 * core[..., None]
    if team:
        # the owner's paint on the panel insides, framed by bare steel, chipped and rusted through
        tm = inner & (d > 0.11)
        t.team[tm] = 1.0
        t.team[rim] = 0.0
        t.team[chip > 0.6] = 0.0
        t.team *= np.clip(1 - w * 1.6, 0, 1)
    dust = fbm(n, 6, seed + 8, 3)
    t.c = t.c * (1 - 0.14 * dust[..., None]) + np.array([0.5, 0.47, 0.42]) * 0.14 * dust[..., None]
    t.c = np.clip(t.c, 0, 1)
    return t


def tile_tyre(seed=70, size=0.5, n=256):
    t = Tile(size, n)
    t.fill(rgb(34, 34, 35))
    t.grime(0.3, 5, seed)
    t.grime(0.2, 40, seed + 1)
    t.mul(0.55, (t.x % 0.05) < 0.014)             # tread cuts
    d = fbm(n, 6, seed + 2, 3)
    t.c = t.c * (1 - 0.35 * d[..., None]) + np.array([0.42, 0.38, 0.33]) * 0.35 * d[..., None]   # dried mud
    return t


def tile_glass_d(seed=72, size=1.0, n=256):
    t = Tile(size, n)
    t.fill(rgb(54, 70, 84))
    g = fbm(n, 3, seed, 3)
    t.c *= (0.8 + 0.5 * g)[..., None]
    dust = fbm(n, 24, seed + 1, 3)
    t.c = t.c * (1 - 0.3 * dust[..., None]) + np.array([0.5, 0.48, 0.44]) * 0.3 * dust[..., None]
    ridge = np.abs(fbm(n, 7, seed + 2, 3) - 0.5) < 0.004   # hairline cracks
    t.c[ridge] = t.c[ridge] * 0.5 + 0.45
    return t


_STEEL = rgb(158, 162, 166)
for _n, _tint, _s, _team in (("paint_blue", (0.96, 1.0, 1.06), 90, True), ("paint_red", (1.04, 1.0, 0.98), 91, True), ("paint_white", (1.06, 1.06, 1.04), 92, False),
                             ("paint_yellow", (1.04, 1.02, 0.96), 93, True), ("paint_green", (0.97, 1.02, 0.98), 94, True), ("paint_grey", (0.9, 0.92, 0.94), 95, False),
                             ("paint_orange", (1.04, 1.0, 0.95), 96, True)):
    _T[_n] = tile_hull(_STEEL * np.array(_tint), _s, team=_team, rust=0.5)
_T["plate"] = tile_hull(rgb(112, 116, 118), 106, rust=0.55, panels=(0.7, 0.5))
_T["plate_rust"] = tile_hull(rgb(128, 98, 78), 107, rust=0.9, panels=(0.7, 0.5))
_T["tyre"] = tile_tyre()
_T["glass_d"] = tile_glass_d()

_ct = tile_plain(rgb(150, 150, 150), 1.0, 0.14, seed=109)
_ct.team[:] = 1.0  # painted / dyed in the owner's colour
_T["cloth_team"] = _ct
TEAM = "cloth_team"


# ---------------------------------------------------------------- people
def legs(k, w=0.1, h=0.46, trousers="jeans", boots="black", z0=0.0, spread=0.0):
    for s in (-1, 1):
        k.box((0.1, 0.12, h * 0.9), (s * w * 0.5, 0, z0 + h * 0.5 + 0.02), trousers)
        k.box((0.1, 0.17, 0.06), (s * w * 0.5, -0.02, z0 + 0.03), boots)


def head(k, z, hat=None, face="skin", goggles=False, hair=True, r=0.1):
    k.sphere(r, (0, 0, z), face, seg=10, rings=6)
    if goggles:
        k.box((r * 1.8, 0.06, 0.07), (0, -r * 0.82, z + 0.01), "black")
        k.box((r * 1.4, 0.02, 0.05), (0, -r * 0.88, z + 0.01), "glass")
    elif hair:
        k.sphere(r * 1.05, (0, 0.02, z + 0.03), "hair", seg=10, rings=6, scale=(1, 1, 0.75))
    if hat == "cap":
        k.sphere(r * 1.08, (0, 0, z + 0.04), "cloth_olive", seg=10, rings=5, scale=(1, 1, 0.7))
        k.box((r * 1.5, 0.12, 0.02), (0, -r * 0.95, z + 0.05), "cloth_olive")
    elif hat == "helmet":
        k.sphere(r * 1.15, (0, 0, z + 0.03), "yellow", seg=10, rings=5, scale=(1, 1, 0.75))
        k.box((r * 2.5, 0.18, 0.02), (0, -0.02, z + 0.0), "yellow")
    elif hat == "beret":
        k.sphere(r * 1.15, (0, 0.01, z + 0.05), "cloth_black", seg=10, rings=5, scale=(1.05, 1, 0.45))
    elif hat == "hood":
        k.sphere(r * 1.25, (0, 0.03, z + 0.01), "camo", seg=10, rings=6, scale=(1, 1.05, 0.95))
    elif hat == "bandana":
        k.box((r * 2.1, r * 2.1, 0.04), (0, 0, z + 0.04), TEAM)


def person(name, shirt="cloth_olive", trousers="jeans", hat=None, goggles=False, weapon="rifle", pack=None, scarf=True, height=1.0, bulk=1.0, hair=True, extra=None):
    """A man standing, turned to the front (-y), with a Torso part that aims (yaw), an Arm part (pitch) and a Muzzle."""
    k = Kit(name)
    if HD:
        torso = k.part("Torso", (0, 0, 0.5))
        return people_hd.person(k, torso, shirt=shirt, trousers=trousers, hat=hat, goggles=goggles, pack=pack, scarf=scarf, bulk=bulk, hair=hair, extra=extra)
    legs(k, trousers=trousers)
    torso = k.part("Torso", (0, 0, 0.5))
    with k.into(torso):
        k.box((0.3 * bulk, 0.17, 0.32), (0, 0, 0.64), shirt, bevel=0.02)
        k.box((0.32 * bulk, 0.19, 0.05), (0, 0, 0.49), "cloth_black")  # belt
        head(k, 0.87, hat=hat, goggles=goggles, hair=hair)
        k.cyl(0.04, 0.06, (0, 0, 0.78), "skin", seg=6)
        if scarf:
            k.box((0.22, 0.14, 0.05), (0, -0.01, 0.8), TEAM)  # team-coloured scarf / armband
            k.box((0.07, 0.04, 0.12), (0.06, -0.09, 0.74), TEAM)
        if pack == "bag":
            k.box((0.24, 0.12, 0.3), (0, 0.15, 0.66), "cloth_brown")
        elif pack == "tools":
            k.box((0.26, 0.14, 0.32), (0, 0.15, 0.66), "cloth_brown")
            k.box((0.04, 0.04, 0.5), (0.1, 0.19, 0.7), "plank_d")
            k.box((0.14, 0.05, 0.06), (0.1, 0.19, 0.97), "steel")
        elif pack == "radio":
            k.box((0.2, 0.08, 0.26), (0, 0.13, 0.66), "cloth_black")
            k.cyl(0.01, 0.4, (0.08, 0.15, 0.78), "black", seg=4)
        elif pack == "quad":
            k.box((0.3, 0.14, 0.2), (0, 0.15, 0.62), "plate")
            for s in (-1, 1):
                k.cyl(0.07, 0.02, (s * 0.12, 0.15, 0.72), "black", seg=8)
        if extra:
            extra(k)
    return k, torso


def finish_person(k, torso, kind):
    """Adds the arms and the weapon as Arm (pitch) and Muzzle parts, per kind."""
    if HD:
        return people_hd.finish_person(k, torso, kind)
    sh, hip = (0.17, -0.02, 0.76), None
    arm = k.part("Arm", sh, torso)
    with k.into(arm):
        # both arms reach forward to the weapon
        for s in (-1, 1):
            along(k, (s * 0.17, 0.0, 0.76), (s * 0.1, -0.22, 0.7), 0.04, "cloth_olive", seg=6)
            k.sphere(0.04, (s * 0.1, -0.23, 0.7), "skin", seg=6, rings=4)
        if kind == "rifle":
            k.box((0.05, 0.62, 0.07), (0.06, -0.26, 0.72), "gun")
            k.box((0.05, 0.2, 0.1), (0.06, 0.1, 0.7), "plank_d")
            k.box((0.04, 0.12, 0.09), (0.06, -0.14, 0.64), "black")
            my = -0.6
        elif kind == "mg":
            k.box((0.06, 0.7, 0.08), (0.06, -0.3, 0.72), "gun")
            k.box((0.07, 0.2, 0.12), (0.06, 0.06, 0.68), "plank_d")
            k.box((0.1, 0.1, 0.1), (0.06, -0.12, 0.6), "steel_d")
            for s in (-1, 1):
                along(k, (0.06, -0.5, 0.7), (0.06 + s * 0.07, -0.64, 0.5), 0.012, "gun", seg=4)
            my = -0.68
        elif kind == "rpg":
            k.cyl(0.05, 0.85, (0.1, 0.35, 0.8), "olive", axis="-y", seg=8)
            k.cyl(0.075, 0.18, (0.1, -0.5, 0.8), "gun", axis="-y", seg=8, r2=0.03)
            k.cyl(0.06, 0.14, (0.1, 0.38, 0.8), "gun", axis="y", seg=8, r2=0.09)
            my = -0.62
        elif kind == "sniper":
            k.box((0.05, 0.9, 0.06), (0.06, -0.3, 0.74), "gun")
            k.box((0.05, 0.22, 0.1), (0.06, 0.14, 0.72), "plank_d")
            k.cyl(0.03, 0.2, (0.06, -0.16, 0.81), "black", axis="-y", seg=6)
            k.cyl(0.012, 0.22, (0.06, -0.75, 0.74), "gun", axis="-y", seg=5)
            my = -0.88
        elif kind == "manpads":
            k.cyl(0.06, 1.05, (0.1, 0.35, 0.82), "olive", axis="-y", seg=8)
            k.box((0.07, 0.2, 0.16), (0.1, -0.22, 0.7), "steel_d")
            k.cyl(0.07, 0.12, (0.1, -0.66, 0.82), "black", axis="-y", seg=8, r2=0.05)
            my = -0.72
        elif kind == "mortar":
            my = -0.36
            along(k, (0.06, -0.12, 0.62), (0.06, -0.33, 1.0), 0.05, "gun", seg=8)
            k.box((0.24, 0.24, 0.04), (0.06, -0.08, 0.04), "plate")
            k.cyl(0.04, 0.5, (0.06, -0.12, 0.05), "gun", axis="z", seg=6, r2=0.02)
        elif kind == "pistol":
            k.box((0.04, 0.2, 0.06), (0.1, -0.3, 0.74), "gun")
            my = -0.42
        elif kind == "controller":
            k.box((0.28, 0.12, 0.12), (0.0, -0.3, 0.66), "cloth_black")
            for s in (-1, 1):
                k.cyl(0.012, 0.12, (s * 0.12, -0.3, 0.72), "black", seg=4)
            k.box((0.04, 0.04, 0.26), (0.09, -0.32, 0.8), "black")
            my = -0.45
        else:  # tool
            k.box((0.04, 0.04, 0.36), (0.1, -0.24, 0.7), "plank_d")
            k.box((0.16, 0.05, 0.06), (0.1, -0.24, 0.9), "steel")
            my = -0.4
    k.part("Muzzle", (0.07, my, 0.74), arm)
    return k


@model
def militia():
    k, t = person("militia", shirt="cloth_olive", trousers="jeans", hat="cap", weapon="rifle")
    return finish_person(k, t, "rifle")


@model
def gunner():
    k, t = person("gunner", shirt="cloth_brown", trousers="cloth_olive", hat="bandana", bulk=1.15, pack="bag")
    with k.into(t):
        if not HD:
            k.box((0.34, 0.2, 0.04), (0, -0.09, 0.7), "yellow")  # belts of rounds
    return finish_person(k, t, "mg")


@model
def organizer():
    k, t = person("organizer", shirt="cloth_grey", trousers="cloth_brown", hat="helmet", pack="tools")
    return finish_person(k, t, "tool")


@model
def rpg():
    k, t = person("rpg", shirt="cloth_brown", trousers="cloth_olive", hat="bandana", pack="bag")
    return finish_person(k, t, "rpg")


@model
def marksman():
    k, t = person("marksman", shirt="camo", trousers="camo", hat="hood", scarf=False, hair=False)
    return finish_person(k, t, "sniper")


@model
def manpads():
    k, t = person("manpads", shirt="cloth_olive", trousers="cloth_olive", hat="cap", pack="bag")
    return finish_person(k, t, "manpads")


@model
def mortar_team():
    k, t = person("mortar_team", shirt="cloth_olive", trousers="jeans", hat="helmet", pack="bag")
    # a second man crouches behind with a shell
    with k.into(t):
        if HD:
            # crouching loader: bent legs, round torso, head with a cap, shell in the hands
            for sx in (-0.05, 0.05):
                along(k, (0.36 + sx, 0.28, 0.3), (0.36 + sx, 0.16, 0.2), 0.045, "jeans", seg=8, r2=0.04)
                along(k, (0.36 + sx, 0.16, 0.2), (0.36 + sx, 0.2, 0.04), 0.038, "jeans", seg=8, r2=0.032)
                k.box((0.08, 0.17, 0.05), (0.36 + sx, 0.15, 0.03), "black", bevel=0.012)
            k.sphere(0.13, (0.36, 0.29, 0.44), "cloth_grey", seg=12, rings=7, scale=(1.0, 0.75, 1.1))
            k.sphere(0.07, (0.36, 0.27, 0.65), "skin", seg=10, rings=6, scale=(0.9, 1, 1.1))
            k.sphere(0.075, (0.36, 0.28, 0.69), "cloth_brown", seg=10, rings=5, scale=(1, 1, 0.55))
            k.box((0.1, 0.07, 0.012), (0.36, 0.2, 0.68), "cloth_brown", rot=(-14, 0, 0))
            along(k, (0.3, 0.26, 0.46), (0.28, 0.16, 0.3), 0.032, "cloth_grey", seg=8)
            along(k, (0.42, 0.26, 0.46), (0.3, 0.16, 0.28), 0.032, "cloth_grey", seg=8)
            k.cyl(0.04, 0.22, (0.28, 0.2, 0.28), "olive", seg=10, r2=0.034)
            k.sphere(0.04, (0.28, 0.2, 0.5), "gun", seg=8, rings=5, scale=(1, 1, 1.3))
            k.box((0.08, 0.1, 0.06), (0.36, 0.2, 0.55), TEAM, bevel=0.01)
            return finish_person(k, t, "mortar")
        for sx in (-0.05, 0.05):
            k.box((0.09, 0.12, 0.24), (0.36 + sx, 0.28, 0.14), "jeans")
        k.box((0.26, 0.16, 0.26), (0.36, 0.28, 0.4), "cloth_grey")
        k.sphere(0.09, (0.36, 0.28, 0.62), "skin", seg=8, rings=5)
        k.sphere(0.1, (0.36, 0.28, 0.66), "cloth_brown", seg=8, rings=4, scale=(1, 1, 0.6))
        k.cyl(0.04, 0.22, (0.28, 0.2, 0.28), "olive", seg=6)
        k.box((0.08, 0.1, 0.06), (0.36, 0.26, 0.5), TEAM)
    return finish_person(k, t, "mortar")


@model
def quad_pilot():
    k, t = person("quad_pilot", shirt="cloth_grey", trousers="jeans", hat="cap", goggles=True, pack="quad")
    return finish_person(k, t, "controller")


@model
def fpv_pilot():
    k, t = person("fpv_pilot", shirt="cloth_black", trousers="cloth_black", hat=None, goggles=True, pack="radio")
    with k.into(t):
        k.cyl(0.012, 0.25, (0.08, -0.12, 0.99), "black", seg=4)
    return finish_person(k, t, "controller")


@model
def leader():
    k, t = person("leader", shirt="cloth_brown", trousers="cloth_black", hat="beret", pack="radio", bulk=1.15, height=1.05)
    if HD:
        with k.into(t):
            for sx in (-1, 1):                                                                                  # long coat skirt: two flaring halves
                k.box((0.15, 0.17, 0.3), (sx * 0.078, 0.0, 0.38), "cloth_brown", bevel=0.03, taper=(0.82, 0.85), rot=(0, 180, 0))
            k.box((0.05, 0.012, 0.3), (0, -0.088, 0.64), "cloth_black")                                         # coat's front seam
            k.box((0.32, 0.03, 0.04), (0, -0.075, 0.78), TEAM, bevel=0.008)
            k.box((0.03, 0.03, 0.16), (0.13, -0.078, 0.62), "plank_d", bevel=0.006)                              # holster strap
        return finish_person(k, t, "rifle")
    with k.into(t):
        k.box((0.36, 0.2, 0.34), (0, 0, 0.62), "cloth_brown")  # long coat
        k.box((0.34, 0.2, 0.2), (0, 0, 0.36), "cloth_brown")
        k.box((0.32, 0.03, 0.05), (0, -0.1, 0.78), TEAM)
        k.box((0.08, 0.04, 0.3), (0.1, -0.1, 0.58), "plank_d")
    return finish_person(k, t, "rifle")


# ---------------------------------------------------------------- cars
def wheel(k, x, y, r, w=0.2, rim="steel", spare=False):
    """A tyre with a tread ring, a rim with lug nuts and a hub cap; x is the outer face's side."""
    s = 1 if x >= 0 else -1
    k.cyl(r, w, (x - w / 2, y, r), "tyre", axis="x", seg=16, caps={0: rim, 1: rim})
    k.cyl(r * 1.0, w * 0.22, (x - w / 2 + (w * 0.39) * 0, y, r), "black", axis="x", seg=16, r2=r * 1.0) if False else None
    for i in range(0, 16, 2):  # tread blocks round the tyre
        a = i / 16 * 2 * math.pi
        k.box((w * 1.02, r * 0.16, r * 0.1), (x - w / 2, y + math.cos(a) * r * 0.99, r + math.sin(a) * r * 0.99), "black", rot=(math.degrees(a) - 90 + 90, 0, 0))
    ox = x + s * 0.005
    k.cyl(r * 0.62, 0.03, (ox - (0.03 if s > 0 else 0), y, r), rim, axis="x", seg=12)
    for i in range(5):
        a = i / 5 * 2 * math.pi
        k.cyl(0.02, 0.045, (ox - (0.045 if s > 0 else 0) + s * 0.0, y + math.cos(a) * r * 0.36, r + math.sin(a) * r * 0.36), "steel_d", axis="x", seg=5)
    k.cyl(r * 0.2, 0.06, (ox - (0.06 if s > 0 else 0), y, r), "steel_d", axis="x", seg=8)


def arch(k, x, y, r, z0, W_side=1, depth=0.28, mat="black"):
    """A wheel-arch flare: a thin dark rim over the tyre, standing out a little from the body."""
    sg = 1 if x >= 0 else -1
    k.box((0.07, r * 2.3, 0.07), (x + sg * 0.1, y, 2 * r + 0.03), mat, bevel=0.015)
    k.box((0.07, 0.07, r * 0.5), (x + sg * 0.1, y - r * 1.15, 2 * r - r * 0.2), mat)
    k.box((0.07, 0.07, r * 0.5), (x + sg * 0.1, y + r * 1.15, 2 * r - r * 0.2), mat)


def lights(k, y, z, w, front=True):
    for s in (-1, 1):
        if front:
            k.box((0.2, 0.06, 0.13), (s * (w / 2 - 0.2), y, z), "steel_d")
            k.cyl(0.055, 0.05, (s * (w / 2 - 0.2), y - 0.02, z), "yellow", axis="-y", seg=8)
        else:
            k.box((0.18, 0.05, 0.1), (s * (w / 2 - 0.18), y, z), "red")


def antenna(k, x, y, z, h=1.0, mat="black"):
    k.cyl(0.012, h, (x, y, z), mat, seg=4)
    k.sphere(0.03, (x, y, z + h), "steel_d", seg=6, rings=3)


def rivets(k, pts, mat="steel_d", r=0.022):
    for p in pts:
        k.cyl(r, 0.03, p[:3], mat, axis=p[3] if len(p) > 3 else "y", seg=5)


def jerrycan(k, x, y, z, mat="olive", rot=0):
    k.box((0.2, 0.1, 0.28), (x, y, z + 0.14), mat, bevel=0.015, rot=(0, 0, rot))
    k.box((0.07, 0.05, 0.05), (x, y, z + 0.3), "black")


def spare_tyre(k, x, y, z, r=0.3, axis="y"):
    k.cyl(r, 0.18, (x, y, z), "tyre", axis=axis, seg=14, caps={0: "steel", 1: "steel"})
    k.cyl(r * 0.4, 0.2, (x, y, z), "steel_d", axis=axis, seg=8)


def bumper(k, y, W, z, mat="steel_d", front=True):
    k.box((W + 0.05, 0.12, 0.14), (0, y, z), mat, bevel=0.02)
    for s in (-1, 1):
        k.box((0.14, 0.14, 0.16), (s * (W / 2 + 0.02), y, z), mat, bevel=0.02)


def mirrors(k, y, z, W):
    for s in (-1, 1):
        k.box((0.04, 0.05, 0.22), (s * (W / 2 + 0.05), y, z + 0.1), "black", rot=(0, 0, 12 * s))
        k.box((0.04, 0.16, 0.12), (s * (W / 2 + 0.1), y, z + 0.2), "black", bevel=0.01)


def door_seams(k, W, y0, y1, z0, z1, n=2):
    """Thin dark panel gaps and handles on both sides of a cabin."""
    for s in (-1, 1):
        x = s * (W / 2 - 0.045)
        for i in range(n + 1):
            y = y0 + (y1 - y0) * i / n
            k.box((0.02, 0.025, z1 - z0), (x, y, (z0 + z1) / 2), "black")
        for i in range(n):
            y = y0 + (y1 - y0) * (i + 0.8) / n
            k.box((0.03, 0.12, 0.03), (x + s * 0.01, y, z1 - 0.12), "steel_d")


def car_body(k, L, W, paint, z0=0.35, hood=0.82, roof=1.38, cab0=-0.1, cab1=1.15, wheel_r=0.34, axle=(-1.0, 1.1), pickup=False, trim="paint_grey"):
    """A passenger car in side profile (front -y): sloped bonnet, wheel arches, bumpers, cabin with pillars, mirrors,
    door seams, grille, lights, exhaust. Returns the roof z."""
    y0, y1 = -L / 2, L / 2
    ya, yb = y0 + L * 0.3, y0 + L * 0.52  # base of windscreen, top of windscreen
    prof = [(y0, z0 + 0.12), (y0 + 0.1, z0 + 0.02), (y1 - 0.12, z0 + 0.02), (y1, z0 + 0.12), (y1, hood - 0.05), (y1 - 0.06, hood), (y0 + 0.5, hood), (y0 + 0.05, hood - 0.1)]
    k.prism(prof, "x", -W / 2, W / 2, paint, side_mats=[paint] * 8, bevel=0.02)
    k.box((W - 0.1, 0.9, 0.04), (0, y0 + 0.55, hood + 0.01), paint, rot=(-1, 0, 0))
    k.box((0.5, 0.35, 0.03), (0, y0 + 0.8, hood + 0.035), "steel_d", bevel=0.01)  # bonnet scoop / seam
    for s in (-1, 1):  # sill and flare
        k.box((0.04, L - 0.6, 0.1), (s * (W / 2 + 0.01), 0, z0 + 0.1), "steel_d")
    # cabin
    if pickup:
        c1 = y0 + L * 0.62
        cab = [(ya, hood), (yb, roof), (c1 - 0.12, roof), (c1, hood)]
        k.prism(cab, "x", -W / 2 + 0.05, W / 2 - 0.05, paint, side_mats=[paint] * 4, bevel=0.02)
        k.box((W - 0.2, 0.04, roof - hood - 0.2), (0, (ya + yb) / 2 - 0.02, (hood + roof) / 2), "glass_d", rot=(-24, 0, 0))
        k.box((W - 0.3, 0.04, 0.3), (0, c1 - 0.04, hood + 0.3), "glass_d")
        for s in (-1, 1):
            k.box((0.03, (c1 - yb) * 0.8, roof - hood - 0.22), (s * (W / 2 - 0.04), (yb + c1) / 2, (hood + roof) / 2 - 0.02), "glass_d")
            k.box((0.04, 0.05, roof - hood), (s * (W / 2 - 0.04), (yb + c1) / 2 - 0.02, (hood + roof) / 2), paint)  # B pillar
        door_seams(k, W, yb - 0.1, c1, hood + 0.02, roof - 0.28, n=1)
        # open bed with ribbed floor, wheel humps and a tail gate
        for s in (-1, 1):
            k.box((0.06, y1 - c1, 0.34), (s * (W / 2 - 0.03), (c1 + y1) / 2, hood + 0.14), paint, bevel=0.015)
            k.box((0.1, y1 - c1, 0.04), (s * (W / 2 - 0.03), (c1 + y1) / 2, hood + 0.32), "steel_d")
            k.box((0.3, 0.8, 0.14), (s * (W / 2 - 0.24), y1 - 0.9, hood + 0.06), paint, bevel=0.02)
        k.box((W, 0.06, 0.34), (0, y1 - 0.03, hood + 0.14), paint, bevel=0.015)
        k.box((W - 0.1, 0.05, 0.05), (0, y1 + 0.01, hood + 0.1), "steel_d")  # tail gate latch bar
        k.box((W - 0.1, 0.07, 0.34), (0, c1 + 0.03, hood + 0.14), paint, bevel=0.015)
        for i in range(5):
            k.box((W - 0.14, 0.03, 0.02), (0, c1 + 0.2 + i * (y1 - c1 - 0.3) / 4, hood + 0.0), "steel_d")
        k.box((0.6, 0.06, 0.08), (0, c1 - 0.06, roof + 0.02), "steel_d")
    else:
        c0, c1 = ya, y1 - L * 0.16
        cab = [(c0, hood), (yb, roof), (c1 - 0.45, roof), (c1, hood)]
        k.prism(cab, "x", -W / 2 + 0.06, W / 2 - 0.06, paint, side_mats=[paint] * 4, bevel=0.025)
        k.box((W - 0.2, 0.04, roof - hood - 0.16), (0, (ya + yb) / 2 - 0.02, (hood + roof) / 2), "glass_d", rot=(-30, 0, 0))
        k.box((W - 0.26, 0.04, roof - hood - 0.2), (0, c1 - 0.2, (hood + roof) / 2), "glass_d", rot=(35, 0, 0))
        for s in (-1, 1):
            k.box((0.03, (c1 - yb) * 0.85, roof - hood - 0.2), (s * (W / 2 - 0.06), (yb + c1) / 2 - 0.1, (hood + roof) / 2), "glass_d")
            k.box((0.04, 0.06, roof - hood - 0.1), (s * (W / 2 - 0.05), (yb + c1) / 2 - 0.1, (hood + roof) / 2), paint)  # B pillar
        door_seams(k, W, c0 + 0.05, c1 - 0.5, hood + 0.02, roof - 0.28, n=2)
        k.box((W - 0.3, 0.05, 0.06), (0, y1 - 0.05, hood + 0.06), paint, rot=(0, 0, 0))  # boot lid lip
    mirrors(k, ya + 0.15, hood, W)
    for ay in axle:
        for s in (-1, 1):
            arch(k, s * (W / 2 - 0.1), ay * L / 3.4, wheel_r, z0 - 0.15, depth=0.3)
            wheel(k, s * (W / 2 - 0.05), ay * L / 3.4, wheel_r, 0.26)
    lights(k, y0 + 0.01, z0 + 0.38, W)
    lights(k, y1 - 0.01, z0 + 0.38, W, front=False)
    bumper(k, y0 - 0.03, W, z0 + 0.1)
    bumper(k, y1 + 0.03, W, z0 + 0.1, front=False)
    # grille with slats
    k.box((W - 0.7, 0.04, 0.2), (0, y0 - 0.005, z0 + 0.36), "black")
    for i in range(4):
        k.box((W - 0.76, 0.02, 0.02), (0, y0 - 0.03, z0 + 0.3 + i * 0.05), "steel_d")
    k.cyl(0.04, 0.5, (0.5, y1 + 0.08, z0 + 0.04), "steel_d", axis="y", seg=6)  # exhaust
    k.box((0.2, 0.06, 0.1), (-0.4, y1 + 0.02, z0 + 0.28), "white")  # plate
    return roof


def plates(k, pts, mat="plate"):
    """Welded steel plates with rivets along the edges: each (x, y, z, sx, sy, sz, rotx[, material])."""
    for p in pts:
        m = mat if len(p) < 8 else p[7]
        k.box((p[3], p[4], p[5]), (p[0], p[1], p[2]), m, rot=(p[6] if len(p) > 6 else 0, 0, 0), bevel=0.015)
        if min(p[3], p[4], p[5]) < 0.12 and max(p[3], p[4], p[5]) > 0.3 and (p[6] if len(p) > 6 else 0) == 0:
            big = [p[3], p[4], p[5]]
            ax = big.index(min(big))
            n = max(2, int(max(big) / 0.3))
            axn = "xyz"[ax]
            span = [i for i in (0, 1, 2) if i != ax]
            u = max(span, key=lambda i: big[i])
            for i in range(n):
                f = (i + 0.5) / n - 0.5
                c = [p[0], p[1], p[2]]
                c[u] += f * big[u] * 0.9
                c[ax] += big[ax] / 2 + 0.005
                rivets(k, [(c[0], c[1], c[2], axn)], r=0.018)


def roof_rack(k, y0, y1, z, W, mat="steel_d"):
    k.box((W, 0.04, 0.04), (0, y0, z), mat)
    k.box((W, 0.04, 0.04), (0, y1, z), mat)
    for s in (-1, 1):
        k.box((0.04, y1 - y0, 0.04), (s * W / 2, (y0 + y1) / 2, z), mat)
    for i in range(4):
        k.box((W, 0.025, 0.025), (0, y0 + (y1 - y0) * (i + 0.5) / 4, z), mat)
    for s in (-1, 1):
        for y in (y0, y1):
            k.box((0.04, 0.04, 0.08), (s * W / 2, y, z - 0.04), mat)


def sandbags(k, x, y, z, w, d, rows=2):
    for r in range(rows):
        for i in range(max(2, int(w / 0.28))):
            k.box((0.26, d, 0.12), (x - w / 2 + 0.14 + i * (w - 0.28) / max(1, int(w / 0.28) - 1) + (0.07 if r % 2 else 0), y, z + 0.07 + r * 0.12), "sandbag", bevel=0.03)


@model
def sedan():
    k = Kit("sedan")
    car_body(k, 3.6, 1.7, "paint_blue", z0=0.32, hood=0.78, roof=1.3)
    k.box((0.7, 0.6, 0.05), (0, 0.9, 1.33), TEAM)  # painted team stripe on the roof
    k.box((0.5, 0.3, 0.05), (0.0, -0.9, 0.82), "rust")
    roof_rack(k, 0.2, 1.4, 1.36, 1.1)  # roof rack with luggage
    k.box((0.9, 0.6, 0.3), (0, 0.8, 1.52), "tarp_green", bevel=0.05)
    k.box((1.0, 0.04, 0.04), (0, 0.8, 1.64), "rope") if False else None
    k.box((0.04, 0.04, 0.32), (-0.2, 0.8, 1.52), "black")
    k.box((0.04, 0.04, 0.32), (0.2, 0.8, 1.52), "black")
    jerrycan(k, 0.55, 1.55, 1.36, "paint_red", 0)
    antenna(k, 0.7, 0.5, 1.3, 1.1)
    spare_tyre(k, 0, 1.75, 0.75, 0.28, "y")
    return k


@model
def technical():
    k = Kit("technical")
    car_body(k, 3.7, 1.8, "paint_white", z0=0.4, hood=0.9, roof=1.5, pickup=True, wheel_r=0.4, axle=(-1.0, 1.05))
    k.box((0.7, 0.5, 0.05), (0, -0.4, 1.0), TEAM)
    k.box((0.4, 0.4, 0.04), (0.3, -1.2, 0.93), "rust")
    # welded plate on the cab's front and a bar over the roof
    plates(k, [(0, -0.82, 1.46, 1.5, 0.05, 0.12, 0), (0, -0.1, 1.55, 1.3, 0.8, 0.05, 0, "plate_rust")])
    for s in (-1, 1):
        k.box((0.05, 0.05, 0.4), (s * 0.7, -0.45, 1.68), "steel_d")
    roof_rack(k, 0.35, 0.9, 1.58, 1.1)
    sandbags(k, 0, 1.7, 0.92, 1.5, 0.16, rows=1)
    jerrycan(k, -0.55, 1.35, 0.92, "olive")
    jerrycan(k, -0.55, 1.1, 0.92, "olive", 20)
    k.box((0.5, 0.4, 0.2), (0.5, 1.25, 1.0), "tarp_orange", bevel=0.04)
    antenna(k, 0.85, 0.3, 1.5, 1.3)
    t = k.part("Turret", (0, 0.95, 1.1))
    with k.into(t):
        k.cyl(0.3, 0.1, (0, 0.95, 1.0), "steel_d", seg=10)
        k.box((0.5, 0.5, 0.06), (0, 0.95, 1.08), "steel_d")
        k.box((0.3, 0.2, 0.5), (0, 0.95, 1.12), "plate")
        for s in (-1, 1):
            k.box((0.05, 0.3, 0.14), (s * 0.28, 0.95, 1.5), "steel_d")  # trunnion arms
        k.box((0.56, 0.05, 0.42), (0, 0.76, 1.46), "plate", bevel=0.015)  # shield
        k.box((0.4, 0.04, 0.12), (0, 0.735, 1.5), "black")  # slit
        rivets(k, [(x, 0.745, z, "y") for x in (-0.22, 0.22) for z in (1.3, 1.6)])
    b = k.part("Turret_Barrel", (0, 0.88, 1.45), t)
    with k.into(b):
        k.box((0.12, 0.3, 0.14), (0, 0.84, 1.45), "steel_d")
        k.box((0.18, 0.2, 0.2), (0, 1.05, 1.45), "gun")  # receiver
        k.cyl(0.035, 0.8, (0, 0.8, 1.45), "gun", axis="-y", seg=8)
        k.cyl(0.05, 0.4, (0, 0.7, 1.45), "steel_d", axis="-y", seg=8)  # jacket
        k.cyl(0.06, 0.1, (0, 0.0, 1.45), "black", axis="-y", seg=8)  # flash hider
        k.box((0.14, 0.2, 0.1), (0.14, 1.0, 1.4), "olive", bevel=0.01)  # ammo box
    k.part("Turret_Muzzle", (0, 0.0, 1.45), b)
    return k


@model
def minibus():
    k = Kit("minibus")
    L, W, H = 4.6, 2.0, 1.9
    k.box((W, L, H - 0.45), (0, 0, 0.45 + (H - 0.45) / 2), "paint_yellow", bevel=0.05, taper=(0.94, 0.96))
    k.box((W - 0.1, 0.9, 0.4), (0, -L / 2 + 0.3, 0.7), "paint_yellow", bevel=0.03)
    k.box((W + 0.04, L - 0.4, 0.1), (0, 0, 0.5), "steel_d")  # sill
    k.box((W - 0.2, 0.04, 0.1), (0, 0, H - 0.1), "paint_grey") if False else None
    for s in (-1, 1):
        for i in range(5):
            k.box((0.03, 0.6, 0.45), (s * (W / 2 + 0.01), -1.5 + i * 0.7, 1.45), "glass_d")
            k.box((0.04, 0.04, 0.5), (s * (W / 2 + 0.015), -1.85 + i * 0.7, 1.45), "steel_d")  # window pillars
        k.box((0.04, 0.8, 1.0), (s * (W / 2 + 0.03), -1.6, 1.0), "paint_yellow", bevel=0.01)  # door
        k.box((0.04, 0.03, 1.0), (s * (W / 2 + 0.05), -1.2, 1.0), "black")
        plates(k, [(s * (W / 2 + 0.03), -0.5, 1.0, 0.05, 2.0, 0.7, 0), (s * (W / 2 + 0.03), 1.3, 1.0, 0.05, 1.1, 0.7, 0, "plate_rust")])
        for ay in (-1.45, 1.4):
            arch(k, s * (W / 2 - 0.1), ay, 0.42, 0.0, depth=0.34)
            wheel(k, s * (W / 2 - 0.1), ay, 0.42, 0.3)
        k.box((0.12, 0.22, 0.24), (s * (W / 2 - 0.15), -L / 2 - 0.02, 0.48), "steel_d")
    k.box((W - 0.3, 0.05, 0.7), (0, -L / 2 - 0.02, 1.25), "glass_d", rot=(-8, 0, 0))
    k.box((0.04, 0.05, 0.7), (0, -L / 2 - 0.03, 1.25), "steel_d")  # screen divider
    plates(k, [(0, -L / 2 - 0.05, 1.7, W - 0.2, 0.06, 0.16, 0), (0, -L / 2 - 0.05, 0.85, W - 0.4, 0.08, 0.4, 0, "plate_rust")])
    for s in (-1, 1):
        k.box((0.05, 0.12, 0.3), (s * (W / 2 + 0.06), -L / 2 + 0.3, 1.3), "black", rot=(0, 0, 0))  # mirrors
        k.box((0.18, 0.04, 0.5), (s * 0.5, -L / 2 - 0.1, 1.3), "black", rot=(-10, 0, 0))  # wipers
    k.box((1.2, 2.2, 0.08), (0, 0.4, H + 0.04), "plate_rust", bevel=0.02)  # roof plate
    k.box((0.8, 0.8, 0.3), (0, 0.4, H + 0.2), TEAM, bevel=0.03)
    roof_rack(k, -1.9, -0.5, H + 0.04, 1.6)
    for i in range(3):  # roof luggage and spare tyres
        spare_tyre(k, -0.4 * (i - 1), 1.9 if False else -1.2, H + 0.3 + 0.0, 0.3, "y") if i == 1 else None
    k.box((1.2, 0.5, 0.3), (0, 1.8, H + 0.2), "tarp_blue", bevel=0.05)
    lights(k, -L / 2 - 0.02, 0.8, W)
    bumper(k, -L / 2 - 0.08, W, 0.35)
    bumper(k, L / 2 + 0.05, W, 0.35, front=False)
    k.box((W - 0.2, 0.05, 0.3), (0, L / 2 + 0.01, 1.2), "glass_d")  # rear window
    antenna(k, 0.85, -1.9, H, 1.2)
    return k


@model
def atgm_jeep():
    k = Kit("atgm_jeep")
    L, W = 3.3, 1.7
    k.box((W, L, 0.45), (0, 0, 0.58), "paint_green", bevel=0.04)
    k.box((W - 0.1, 1.1, 0.35), (0, -L / 2 + 0.55, 0.92), "paint_green", bevel=0.03)  # hood
    k.box((0.5, 0.4, 0.04), (0, -L / 2 + 0.6, 1.11), "steel_d", bevel=0.01)
    for i in range(3):  # grille
        k.box((W - 0.5, 0.02, 0.05), (0, -L / 2 - 0.01, 0.6 + i * 0.12), "steel_d")
    k.box((W - 0.2, 0.05, 0.6), (0, -0.4, 1.2), "glass_d", rot=(-20, 0, 0))
    k.box((W - 0.1, 0.05, 0.05), (0, -0.52, 1.5), "steel_d", rot=(-20, 0, 0))  # screen frame
    for s in (-1, 1):
        k.box((0.06, 0.9, 0.7), (s * (W / 2 - 0.1), 0.4, 1.0), "paint_green", bevel=0.015)  # seats' sides
        k.box((0.3, 0.7, 0.2), (s * 0.4, 0.5, 0.95), "cloth_black", bevel=0.04)
        k.box((0.3, 0.1, 0.4), (s * 0.4, 0.88, 1.1), "cloth_black", bevel=0.04)  # seat backs
        for ay in (-1.0, 1.0):
            arch(k, s * (W / 2 - 0.1), ay, 0.4, 0.0, depth=0.3)
            wheel(k, s * (W / 2 - 0.05), ay, 0.4, 0.26)
        k.box((0.05, 0.05, 0.8), (s * 0.6, -0.5, 1.4), "steel_d", rot=(-20, 0, 0))  # screen posts
    k.box((0.6, 0.4, 0.04), (0, -1.0, 0.77), TEAM)
    k.box((1.2, 0.05, 0.35), (0, L / 2 - 0.1, 1.0), "plate", bevel=0.015)
    spare_tyre(k, 0.35, L / 2 + 0.12, 0.85, 0.32, "y")  # spare on the tailgate
    jerrycan(k, -0.55, L / 2 + 0.06, 0.62, "olive")
    k.box((0.5, 0.08, 0.2), (-0.6, -0.3, 1.6) if False else (-0.6, 0.0, 0.8), "olive", bevel=0.01) if False else None
    bumper(k, -L / 2 - 0.04, W, 0.5)
    lights(k, -L / 2 - 0.02, 0.8, W)
    k.cyl(0.04, 0.6, (0.7, L / 2 + 0.05, 0.5), "steel_d", axis="y", seg=6)
    antenna(k, -0.75, 0.1, 1.2, 1.3)
    t = k.part("Turret", (0, 0.9, 1.0))
    with k.into(t):
        k.cyl(0.3, 0.12, (0, 0.9, 0.92), "steel_d", seg=10)
        k.box((0.5, 0.5, 0.1), (0, 0.9, 1.05), "plate", bevel=0.015)
        k.cyl(0.08, 0.28, (0, 0.9, 1.1), "steel_d", seg=8)
    b = k.part("Turret_Barrel", (0, 0.9, 1.3), t)
    with k.into(b):
        k.box((0.4, 0.35, 0.3), (0, 0.9, 1.32), "steel_d", bevel=0.02)
        for s in (-1, 1):
            k.cyl(0.07, 0.9, (s * 0.14, 0.7, 1.32), "olive", axis="-y", seg=10, caps={1: "steel_d"})
            k.cyl(0.075, 0.08, (s * 0.14, 0.15, 1.32), "steel_d", axis="-y", seg=10)
            k.box((0.05, 0.4, 0.08), (s * 0.14, 0.9, 1.15), "steel_d")  # tube mounts
        k.box((0.1, 0.1, 0.12), (0, 0.55, 1.5), "glass_d")
        k.box((0.18, 0.3, 0.12), (0, 0.75, 1.52), "black", bevel=0.01)  # sight housing
        k.box((0.3, 0.12, 0.2), (0, 1.12, 1.32), "plate", bevel=0.015)  # battery box
    k.part("Turret_Muzzle", (0, -0.2, 1.32), b)
    return k


def pickup_base(k, paint, L=3.7, W=1.8):
    car_body(k, L, W, paint, z0=0.4, hood=0.9, roof=1.5, pickup=True, wheel_r=0.4, axle=(-1.0, 1.05))
    k.box((0.7, 0.5, 0.05), (0, -0.4, 1.0), TEAM)
    k.box((0.4, 0.4, 0.04), (-0.3, -1.2, 0.93), "rust")
    antenna(k, 0.85, 0.3, 1.5, 1.2)
    roof_rack(k, 0.3, 0.85, 1.58, 1.1)


@model
def flak_pickup():
    k = Kit("flak_pickup")
    pickup_base(k, "paint_orange")
    plates(k, [(0, 0.1, 1.66, 1.2, 1.0, 0.06, 0), (0, 1.75, 1.2, 1.6, 0.05, 0.4, 0)])
    for s in (-1, 1):  # bed side plates and ammunition crates
        plates(k, [(s * 0.88, 1.3, 1.2, 0.05, 1.0, 0.36, 0, "plate_rust")])
        k.box((0.3, 0.4, 0.22), (s * 0.55, 1.55, 1.03), "olive", bevel=0.02)
        k.box((0.1, 0.04, 0.05), (s * 0.55, 1.35, 1.12), "steel_d")
    t = k.part("Turret", (0, 1.1, 1.0))
    with k.into(t):
        k.cyl(0.35, 0.1, (0, 1.1, 0.95), "steel_d", seg=10)
        k.box((0.5, 0.5, 0.35), (0, 1.1, 1.2), "plate", bevel=0.02)
        for s in (-1, 1):
            k.box((0.08, 0.5, 0.36), (s * 0.34, 1.1, 1.5), "steel_d", bevel=0.01)  # cradle
            k.box((0.2, 0.2, 0.06), (s * 0.26, 1.24, 1.3), "steel_d")
    b = k.part("Turret_Barrel", (0, 1.1, 1.5), t)
    with k.into(b):
        k.box((0.6, 0.35, 0.3), (0, 1.1, 1.5), "steel_d", bevel=0.02)
        k.box((0.5, 0.2, 0.2), (0, 1.35, 1.52), "olive", bevel=0.02)  # magazine
        for sx in (-0.2, 0.2):
            for sz in (-0.1, 0.1):
                k.cyl(0.03, 0.95, (sx, 1.0, 1.5 + sz), "gun", axis="-y", seg=6)
                k.cyl(0.045, 0.3, (sx, 0.5, 1.5 + sz), "steel_d", axis="-y", seg=8)
                k.cyl(0.05, 0.08, (sx, 0.05, 1.5 + sz), "black", axis="-y", seg=8)
        k.box((0.1, 0.18, 0.1), (0.0, 0.8, 1.72), "glass_d")
        k.box((0.04, 0.35, 0.04), (0.0, 0.9, 1.68), "steel_d")  # ring sight
    k.part("Turret_Muzzle", (0, 0.05, 1.5), b)
    return k


@model
def rocket_pickup():
    k = Kit("rocket_pickup")
    pickup_base(k, "paint_red")
    for s in (-1, 1):
        plates(k, [(s * 0.88, 1.35, 1.2, 0.05, 1.1, 0.36, 0, "plate_rust")])
    k.box((0.5, 0.3, 0.22), (0.0, 1.7, 1.03), "olive", bevel=0.02)  # reload crate
    t = k.part("Turret", (0, 1.15, 1.0))
    with k.into(t):
        k.cyl(0.4, 0.1, (0, 1.15, 0.95), "steel_d", seg=10)
        k.box((0.9, 0.7, 0.3), (0, 1.15, 1.2), "plate", bevel=0.02)
        rivets(k, [(x, 0.8, 1.2, "y") for x in (-0.35, 0, 0.35)])
    b = k.part("Turret_Barrel", (0, 1.5, 1.4), t)
    with k.into(b):
        k.box((1.0, 0.9, 0.12), (0, 1.15, 1.42), "steel_d", bevel=0.015)
        for s in (-1, 1):
            k.box((0.06, 1.2, 0.5), (s * 0.5, 0.95, 1.6), "steel_d", bevel=0.01)  # side frames
        for ix in range(3):
            for iz in range(2):
                k.cyl(0.07, 1.2, (-0.3 + ix * 0.3, 0.55, 1.5 + iz * 0.2), "gun", axis="-y", seg=10, caps={1: "black"})
                k.cyl(0.085, 0.1, (-0.3 + ix * 0.3, 0.0, 1.5 + iz * 0.2), "steel_d", axis="-y", seg=10)
        k.box((0.8, 0.05, 0.5), (0, 1.58, 1.6), "plate")
    k.part("Turret_Muzzle", (0, -0.1, 1.6), b)
    return k


@model
def tractor_cannon():
    k = Kit("tractor_cannon")
    # a farm tractor: big rear wheels, small front ones, a hood, welded plates round the cab
    for s in (-1, 1):
        wheel(k, s * 0.95, 0.85, 0.7, 0.4, rim="rust")
        wheel(k, s * 0.8, -1.0, 0.4, 0.26, rim="rust")
        k.box((0.5, 1.1, 0.06), (s * 0.95, 0.85, 1.45), "paint_green", bevel=0.02)  # rear mudguards
        k.box((0.06, 1.1, 0.2), (s * 1.18, 0.85, 1.38), "paint_green")
        k.box((0.3, 0.5, 0.05), (s * 0.8, -1.0, 0.86), "paint_green", bevel=0.02)  # front mudguards
    k.box((1.2, 2.8, 0.5), (0, 0, 0.75), "paint_green", bevel=0.04)
    k.box((0.9, 1.3, 0.55), (0, -1.0, 1.25), "paint_green", taper=(0.9, 0.9), bevel=0.04)
    for i in range(5):  # grille slats
        k.box((0.6, 0.02, 0.05), (0, -1.66, 1.1 + i * 0.1), "steel_d")
    for s in (-1, 1):
        k.cyl(0.07, 0.08, (s * 0.3, -1.66, 1.4), "yellow", axis="-y", seg=8)
        k.box((0.04, 0.5, 0.06), (s * 0.46, -1.0, 1.0), "steel_d")  # hood side bars
    k.cyl(0.07, 0.5, (0.2, -1.4, 1.5), "black", seg=8)  # exhaust
    k.cyl(0.09, 0.04, (0.2, -1.4, 2.0), "steel_d", seg=8)
    cab = [(0.0, 1.0), (0.2, 1.9), (1.45, 1.9), (1.55, 1.0)]
    k.prism(cab, "x", -0.65, 0.65, "plate", side_mats=["plate", "plate_rust", "plate", "plate_rust"], bevel=0.02)
    k.box((0.9, 0.05, 0.5), (0, -0.0, 1.45), "glass_d", rot=(-18, 0, 0))
    k.box((0.04, 0.05, 0.5), (0, -0.02, 1.45), "steel_d", rot=(-18, 0, 0))
    plates(k, [(s * 0.78, -0.2, 1.1, 0.07, 1.1, 0.7, 0, "plate_rust") for s in (-1, 1)] + [(0, -1.55, 1.0, 0.9, 0.08, 0.7, 0), (s * 0.7, 0.4, 1.9, 0.06, 0.7, 0.4, 0, "plate") ] if False else [(s * 0.78, -0.2, 1.1, 0.07, 1.1, 0.7, 0, "plate_rust") for s in (-1, 1)] + [(0, -1.55, 1.0, 0.9, 0.08, 0.7, 0)])
    k.box((0.7, 0.5, 0.05), (0, -1.0, 1.55), TEAM, bevel=0.01)
    k.box((1.4, 0.06, 0.1), (0, 1.55, 1.6), "steel_d")  # rear hitch bar
    k.cyl(0.05, 0.3, (0, 1.65, 1.0), "steel_d", axis="y", seg=6)
    for s in (-1, 1):
        k.box((0.1, 0.5, 0.06), (s * 0.5, 0.4, 2.02), "steel_d")  # roof bars
        jerrycan(k, s * 0.85, 1.15, 1.7 if False else 0.9, "paint_red" if s > 0 else "olive")
    antenna(k, -0.55, 1.35, 1.9, 1.3)
    t = k.part("Turret", (0, 1.0, 2.0))
    with k.into(t):
        k.cyl(0.55, 0.12, (0, 1.0, 1.9), "steel_d", seg=14)
        k.box((0.9, 0.6, 0.1), (0, 1.1, 2.0), "plate", bevel=0.02)
        k.box((0.9, 0.06, 0.55), (0, 0.65, 2.3), "plate", bevel=0.02)  # gun shield
        k.box((0.7, 0.05, 0.1), (0, 0.62, 2.1), "plate_rust")
        rivets(k, [(x, 0.62, z, "y") for x in (-0.38, 0.38) for z in (2.1, 2.5)])
        for s in (-1, 1):
            k.box((0.06, 0.4, 0.2), (s * 0.4, 0.95, 2.15), "steel_d")
    b = k.part("Turret_Barrel", (0, 0.8, 2.3), t)
    with k.into(b):
        k.box((0.3, 0.5, 0.3), (0, 0.9, 2.3), "steel_d", bevel=0.02)
        k.cyl(0.065, 1.7, (0, 0.8, 2.3), "gun", axis="-y", seg=10)
        k.cyl(0.095, 0.5, (0, 0.2, 2.3), "steel_d", axis="-y", seg=10)  # recoil sleeve
        k.cyl(0.09, 0.16, (0, -0.8, 2.3), "gun", axis="-y", seg=10)
        k.cyl(0.11, 0.06, (0, -0.74, 2.3), "black", axis="-y", seg=10)  # muzzle brake
        k.box((0.5, 0.3, 0.14), (0, 1.15, 2.3), "steel_d", bevel=0.02)  # breech
    k.part("Turret_Muzzle", (0, -1.0, 2.3), b)
    return k


@model
def rocket_truck():
    k = Kit("rocket_truck")
    L, W = 5.2, 2.2
    k.box((W, L - 1.8, 0.35), (0, 0.8, 0.8), "plate_rust", bevel=0.04)  # flatbed chassis
    for s in (-1, 1):  # fuel tank and tool boxes on the chassis
        k.cyl(0.22, 1.0, (s * (W / 2 + 0.02), 0.3, 0.6), "steel_d", axis="y", seg=10)
    k.box((W - 0.1, 1.8, 1.0), (0, -L / 2 + 0.9, 1.0), "paint_grey", bevel=0.06, taper=(0.9, 0.9))
    k.box((W - 0.2, 0.9, 0.5), (0, -L / 2 + 0.3, 0.7), "paint_grey", bevel=0.04)  # bonnet
    for i in range(4):
        k.box((W - 0.8, 0.02, 0.05), (0, -L / 2 - 0.0, 0.6 + i * 0.1), "steel_d")  # grille
    k.box((W - 0.3, 0.05, 0.6), (0, -L / 2 + 0.05, 1.55), "glass_d", rot=(-10, 0, 0))
    k.box((0.04, 0.05, 0.6), (0, -L / 2 + 0.04, 1.55), "steel_d", rot=(-10, 0, 0))
    k.box((0.7, 0.5, 0.05), (0, -L / 2 + 1.0, 1.55), TEAM, bevel=0.01)
    for s in (-1, 1):
        k.box((0.04, 1.2, 0.5), (s * (W / 2 - 0.1), -L / 2 + 1.2, 1.3), "glass_d")  # cab side windows
        k.box((0.05, 0.05, 0.4), (s * (W / 2 + 0.1), -L / 2 + 0.55, 1.5), "black")  # mirror arms
        k.box((0.05, 0.16, 0.3), (s * (W / 2 + 0.15), -L / 2 + 0.55, 1.65), "black")
        for ay in (-1.6, 0.9, 1.9):
            arch(k, s * (W / 2 - 0.1), ay, 0.55, 0.0, depth=0.36)
            wheel(k, s * (W / 2 - 0.1), ay, 0.55, 0.34)
        k.box((0.14, 0.6, 0.06), (s * (W / 2 + 0.2), 0.9, 0.55), "plate")  # stabiliser feet
        k.box((0.1, 0.1, 0.4), (s * (W / 2 + 0.2), 1.1, 0.4), "steel_d")
    k.box((W - 0.3, 1.0, 0.1), (0, -L / 2 + 0.9, 1.55), "plate", bevel=0.015)
    for i in range(3):  # roof lights
        k.box((0.14, 0.1, 0.1), (-0.4 + i * 0.4, -L / 2 + 0.2, 1.65), "yellow")
    lights(k, -L / 2 - 0.02, 0.9, W)
    bumper(k, -L / 2 - 0.08, W, 0.45)
    antenna(k, 0.9, -L / 2 + 1.5, 1.6, 1.6)
    spare_tyre(k, -0.8, -0.3, 1.1, 0.4, "x") if False else None
    k.box((W - 0.3, 0.2, 0.3), (0, 2.5, 0.8), "plate")  # rear bumper bar
    t = k.part("Turret", (0, 1.0, 1.0))
    with k.into(t):
        k.cyl(0.8, 0.12, (0, 1.0, 0.98), "steel_d", seg=14)
        k.box((1.5, 2.0, 0.3), (0, 1.1, 1.2), "plate", bevel=0.02)
        for s in (-1, 1):
            k.box((0.08, 1.8, 0.3), (s * 0.78, 1.1, 1.46), "plate_rust")
        rivets(k, [(x, 0.1, 1.2, "y") for x in (-0.6, -0.2, 0.2, 0.6)])
    b = k.part("Turret_Barrel", (0, 1.9, 1.5), t)
    with k.into(b):
        k.box((1.6, 2.0, 0.15), (0, 0.9, 1.5), "steel_d", bevel=0.015)
        k.box((1.6, 0.1, 0.55), (0, 1.85, 1.75), "plate")
        for s in (-1, 1):
            k.box((0.06, 2.0, 0.6), (s * 0.8, 0.9, 1.75), "steel_d", bevel=0.01)  # side frames
        for ix in range(4):
            for iz in range(2):
                k.cyl(0.1, 2.6, (-0.55 + ix * 0.37, 0.0, 1.62 + iz * 0.28), "gun", axis="-y", seg=10, caps={1: "black"})
                k.cyl(0.12, 0.12, (-0.55 + ix * 0.37, -0.1, 1.62 + iz * 0.28), "steel_d", axis="-y", seg=10)
                k.cyl(0.12, 0.1, (-0.55 + ix * 0.37, 0.9, 1.62 + iz * 0.28), "steel_d", axis="-y", seg=10)
    k.part("Turret_Muzzle", (0, -1.0, 1.75), b)
    return k


@model
def bomb_truck():
    """A delivery van packed with barrels of explosive, wired up for remote control: hazard stripes, blasting cap
    box, a camera on the roof, an aerial, sandbags round the load."""
    k = Kit("bomb_truck")
    L, W = 4.0, 1.8
    # cab
    prof = [(-L / 2, 0.5), (-L / 2 + 0.1, 0.38), (-0.4, 0.38), (-0.4, 1.7), (-L / 2 + 0.95, 1.7), (-L / 2 + 0.2, 1.05), (-L / 2, 0.95)]
    k.prism(prof, "x", -W / 2 + 0.05, W / 2 - 0.05, "paint_white", side_mats=["paint_white"] * 7, bevel=0.025)
    k.box((W - 0.25, 0.04, 0.5), (0, -L / 2 + 0.62, 1.38), "glass_d", rot=(-32, 0, 0))
    for s_ in (-1, 1):
        k.box((0.03, 0.8, 0.45), (s_ * (W / 2 - 0.045), -0.95, 1.38), "glass_d")
        k.box((0.04, 0.03, 0.9), (s_ * (W / 2 - 0.04), -0.55, 1.05), "black")
        k.box((0.04, 0.03, 0.9), (s_ * (W / 2 - 0.04), -1.45, 1.05), "black")
        k.box((0.03, 0.12, 0.03), (s_ * (W / 2 - 0.03), -0.65, 1.1), "steel_d")
        k.box((0.05, 0.05, 0.22), (s_ * (W / 2 + 0.05), -L / 2 + 0.95, 1.15), "black")
        k.box((0.04, 0.14, 0.12), (s_ * (W / 2 + 0.1), -L / 2 + 0.95, 1.28), "black", bevel=0.01)
        for ay in (-1.2, 1.2):
            arch(k, s_ * (W / 2 - 0.1), ay, 0.4, 0.0, depth=0.3)
            wheel(k, s_ * (W / 2 - 0.05), ay, 0.4, 0.26)
    # box body (cargo) with hazard stripes and a load of barrels poking out of the open top
    k.box((W - 0.05, 2.2, 1.0), (0, 0.9, 0.9), "plate_rust", bevel=0.03)
    k.box((W + 0.02, 2.2, 0.16), (0, 0.9, 1.0), "hazard")
    for i in range(5):
        k.box((W - 0.2, 0.03, 0.04), (0, -0.1 + i * 0.5, 1.42), "steel_d")  # ribs
    for ix in range(3):
        for iy in range(3):
            k.cyl(0.24, 0.5, (-0.5 + ix * 0.5, 0.0 + iy * 0.75, 1.4), "paint_orange" if (ix + iy) % 2 else "paint_red", seg=10, caps={1: "steel_d"})
            k.cyl(0.255, 0.04, (-0.5 + ix * 0.5, 0.0 + iy * 0.75, 1.62), "steel_d", seg=10)
    k.box((0.6, 0.5, 0.3), (0, 1.9, 1.6), "olive", bevel=0.02)  # blasting box with wires
    for i in range(3):
        k.cyl(0.012, 0.9, (-0.2 + i * 0.2, 1.9, 1.7), "black", axis="-y", seg=4)
    sandbags(k, 0, 2.0, 0.65, 1.7, 0.2, rows=1)
    k.box((0.7, 0.4, 0.05), (0, -L / 2 + 1.35, 1.72), TEAM, bevel=0.01)
    # remote control: camera on a stalk and two aerials
    k.cyl(0.03, 0.3, (0, -L / 2 + 1.45, 1.74), "black", seg=6)
    k.box((0.14, 0.14, 0.12), (0, -L / 2 + 1.45, 2.06), "steel_d", bevel=0.015)
    k.cyl(0.04, 0.05, (0, -L / 2 + 1.37, 2.1), "glass_d", axis="-y", seg=8)
    antenna(k, 0.7, -0.6, 1.7, 1.2)
    antenna(k, -0.7, 2.0, 1.55, 1.0)
    bumper(k, -L / 2 - 0.04, W, 0.45)
    lights(k, -L / 2 - 0.02, 0.8, W)
    lights(k, L / 2 + 0.0, 0.8, W, front=False)
    for i in range(4):
        k.box((W - 0.8, 0.02, 0.05), (0, -L / 2 - 0.0, 0.62 + i * 0.1), "steel_d")  # grille
    k.box((W - 0.2, 0.06, 0.2), (0, L / 2 + 0.03, 0.5), "hazard")  # rear bar
    return k


# ---------------------------------------------------------------- aircraft
@model
def deltaplane():
    k = Kit("deltaplane")
    # a delta wing on a trike: wing in team colour, a seat, a motor and a pusher propeller
    wing = [(0, -0.9), (-1.3, 0.5), (0, 0.2), (1.3, 0.5)]
    k.prism(wing, "z", 0.78, 0.8, "tarp_orange")
    k.prism([(0, -0.7), (-0.6, 0.35), (0, 0.15), (0.6, 0.35)], "z", 0.8, 0.805, TEAM)
    k.box((0.04, 1.4, 0.04), (0, -0.1, 0.77), "gun")
    for s in (-1, 1):
        along(k, (0, -0.9, 0.78), (s * 1.3, 0.5, 0.78), 0.02, "gun", seg=4)
    k.box((0.06, 0.8, 0.06), (0, 0.0, 0.4), "gun")
    along(k, (0, -0.1, 0.78), (0, 0.0, 0.3), 0.03, "gun", seg=4)
    k.box((0.3, 0.4, 0.12), (0, -0.12, 0.28), "cloth_brown")  # seat
    k.sphere(0.1, (0, -0.15, 0.5), "skin", seg=8, rings=5)
    k.box((0.2, 0.16, 0.26), (0, -0.05, 0.38), "cloth_olive")
    k.box((0.16, 0.2, 0.2), (0, 0.4, 0.3), "steel_d")  # engine
    for s in (-1, 1):
        k.cyl(0.07, 0.04, (s * 0.2, -0.05, 0.1), "rubber", axis="x", seg=8)
    air.prop(k, "Prop", (0, 0.55, 0.32), 0.3, blades=2)
    return k


@model
def ultralight():
    k = Kit("ultralight")
    k.box((0.3, 1.6, 0.14), (0, 0.0, 0.5), "steel", bevel=0.02)
    k.box((0.26, 0.5, 0.16), (0, -0.15, 0.64), "paint_yellow")
    k.box((0.3, 0.3, 0.1), (0, -0.7, 0.55), "steel_d")
    air.wing(k, -0.5, 0.5, 1.1, 0.45, 0.0, 0.95, t=0.04, mat="tarp_blue", tip_mat=TEAM, tip=0.18)
    for s in (-1, 1):
        along(k, (s * 0.12, -0.1, 0.58), (s * 0.6, -0.1, 0.95), 0.02, "gun", seg=4)
        k.cyl(0.1, 0.06, (s * 0.2, -0.45, 0.14), "rubber", axis="x", seg=8)
        along(k, (s * 0.1, -0.45, 0.5), (s * 0.2, -0.45, 0.15), 0.02, "gun", seg=4)
    air.fin(k, 0, 0.7, 0.4, 0.3, 0.1, 0.5, mat=TEAM)
    k.box((0.7, 0.2, 0.03), (0, 0.78, 0.55), "tarp_blue")
    air.prop(k, "Prop", (0, 0.88, 0.52), 0.35, blades=2)
    k.box((0.08, 0.3, 0.08), (0.1, -0.45, 0.72), "gun")
    k.part("Muzzle", (0.1, -0.7, 0.72))
    return k


@model
def crop_duster():
    k = Kit("crop_duster")
    air.fuselage(k, -1.1, 1.3, 0.5, 0.5, 0.55, nose=0.4, tail_w=0.25, mat="paint_yellow")
    air.canopy(k, 0.1, 0.78, 0.4, 0.7, 0.28)
    for z in (0.35, 1.0):
        air.wing(k, -0.4, 0.55, 1.35, 0.5, 0.0, z, t=0.04, mat="paint_yellow", tip_mat=TEAM, tip=0.25)
    for s in (-1, 1):
        for y in (-0.3, 0.2):
            k.box((0.02, 0.02, 0.65), (s * 0.9, y, 0.68), "gun")
    air.fin(k, 0, 1.0, 0.55, 0.4, 0.15, 0.6, mat=TEAM)
    air.wing(k, 1.0, 0.3, 0.55, 0.2, 0.0, 0.62, t=0.03, mat="paint_yellow", tip_mat=None)
    k.box((0.04, 0.5, 0.2), (0, -0.4, 0.18), "gun")
    for s in (-1, 1):
        k.cyl(0.12, 0.06, (s * 0.25, -0.5, 0.12), "rubber", axis="x", seg=8)
        k.box((0.05, 0.4, 0.2), (s * 0.22, 0.2, 0.4), "black")  # bomb rack
        k.sphere(0.1, (s * 0.22, 0.2, 0.26), "olive", seg=8, rings=5, scale=(1, 1.8, 1))
    air.prop(k, "Prop", (0, -1.2, 0.55), 0.5, blades=2)
    return k


@model
def heli():
    k = Kit("heli")
    k.box((1.4, 2.6, 1.4), (0, 0.0, 1.0), "paint_green", bevel=0.1, taper=(0.9, 0.9))
    k.sphere(0.8, (0, -1.5, 1.0), "paint_green", seg=10, rings=6, scale=(0.9, 1.1, 0.9))
    k.box((1.1, 0.05, 0.8), (0, -2.3, 1.2), "canopy", rot=(-25, 0, 0))
    k.box((0.4, 0.4, 0.2), (0, -0.3, 1.9), "steel_d")
    k.box((0.3, 3.4, 0.32), (0, 3.2, 1.3), "paint_green", taper=(0.7, 0.8))
    air.fin(k, 0, 4.6, 0.9, 0.7, 0.3, 1.3, mat=TEAM)
    for s in (-1, 1):
        k.box((0.06, 2.4, 0.06), (s * 0.55, -0.2, 0.2), "gun")
        k.box((0.06, 0.06, 0.55), (s * 0.55, -0.7, 0.45), "gun")
        k.box((0.5, 0.9, 0.7), (s * 0.7, -0.2, 0.9), "plate")  # welded armour plates
    air.rotor(k, "Rotor", (0, -0.3, 2.05), 3.0, blades=4)
    p = k.part("TailRotor", (0.2, 4.7, 1.5))
    with k.into(p):
        for i in range(2):
            with k.at((0.2, 4.7, 1.5), rot=(90 * i + 45, 0, 0)):
                k.box((0.03, 0.9, 0.08), (0, 0, 0), "black")
    k.nohit.add(p)
    return k


def quad_frame(k, arm, rot_r, z, body, mat, cam=True):
    k.box((body, body * 1.2, 0.12), (0, 0, z), mat, faces={"top": TEAM}, bevel=0.02)
    air.quad(k, arm, rot_r, z, body)
    for s in (-1, 1):
        k.box((0.03, 0.4, 0.03), (s * 0.15, 0, z - 0.14), "gun")
        k.box((0.03, 0.03, 0.14), (s * 0.15, -0.12, z - 0.08), "gun")
    if cam:
        k.sphere(0.07, (0, -0.1, z - 0.17), "black", seg=8, rings=5)
        k.sphere(0.03, (0, -0.16, z - 0.18), "glass", seg=6, rings=4)


@model
def quadcopter():
    k = Kit("quadcopter")
    quad_frame(k, 0.4, 0.22, 0.3, 0.3, "paint_white")
    return k


@model
def fpv_drone():
    k = Kit("fpv_drone")
    z = 0.3
    quad_frame(k, 0.36, 0.2, z, 0.26, "cloth_black", cam=False)
    k.cyl(0.05, 0.22, (0, -0.08, z - 0.12), "olive", axis="-y", seg=8, r2=0.03)  # charge
    k.box((0.16, 0.12, 0.08), (0, 0.1, z + 0.1), "yellow")  # battery strapped on top
    return k


# ---------------------------------------------------------------- boats
def hull(k, L, W, h, mat, inner="plank_d", z0=0.0, pointed=0.35):
    """A rowing-boat hull seen from above: pointed at both ends, open on top (a trough)."""
    y0, y1 = -L / 2, L / 2
    plan = [(0, y0), (W * 0.35, y0 + L * pointed * 0.5), (W / 2, -L * 0.1), (W / 2, L * 0.15), (W * 0.32, y1 - L * 0.12), (0, y1),
            (-W * 0.32, y1 - L * 0.12), (-W / 2, L * 0.15), (-W / 2, -L * 0.1), (-W * 0.35, y0 + L * pointed * 0.5)]
    k.prism(plan, "z", z0, z0 + h, mat, caps={1: inner}, scale1=1.0)


@model
def canoe():
    k = Kit("canoe")
    hull(k, 3.0, 0.9, 0.35, "paint_green", z0=0.05, pointed=0.5)
    k.prism([(0, -1.2), (0.28, -0.6), (0.34, 0.0), (0.3, 0.6), (0, 1.15), (-0.3, 0.6), (-0.34, 0.0), (-0.28, -0.6)], "z", 0.34, 0.37, "plank_d")
    k.box((0.9, 0.06, 0.05), (0, -0.4, 0.4), "plank")
    k.box((0.9, 0.06, 0.05), (0, 0.5, 0.4), "plank")
    k.box((0.92, 0.1, 0.08), (0, 0.0, 0.38), TEAM)
    for s in (-1, 1):
        k.box((0.05, 0.9, 0.04), (s * 0.4, 0.2, 0.4), "plank")
    along(k, (0.5, -0.6, 0.55), (0.9, 0.2, 0.2), 0.02, "plank")  # a paddle
    k.box((0.14, 0.22, 0.03), (0.92, 0.25, 0.18), "plank")
    return k


@model
def fishing_boat():
    k = Kit("fishing_boat")
    hull(k, 5.0, 1.8, 0.8, "paint_blue", z0=0.0, pointed=0.5)
    k.prism([(0, -2.3), (0.7, -1.0), (0.84, 0.0), (0.8, 1.4), (0, 2.3), (-0.8, 1.4), (-0.84, 0.0), (-0.7, -1.0)], "z", 0.78, 0.82, "plank")
    k.box((1.3, 1.5, 0.9), (0, 0.8, 1.3), "paint_white", bevel=0.04)  # wheelhouse
    k.box((1.35, 1.55, 0.06), (0, 0.8, 1.8), "plate_rust")
    k.box((1.1, 0.05, 0.4), (0, 0.03, 1.4), "glass")
    k.box((0.8, 0.05, 0.14), (0, 0.8, 1.9), TEAM)
    k.cyl(0.05, 0.6, (0.4, 1.4, 1.8), "black", seg=6)
    k.box((0.04, 0.04, 1.0), (-0.4, 1.0, 1.85), "gun")
    for y in (-1.5, 1.9):
        k.box((1.4, 0.1, 0.35), (0, y, 0.95), "plank_d")
    plates(k, [(s * 0.92, 0.2, 1.0, 0.06, 2.0, 0.5, 0, "plate") for s in (-1, 1)])
    t = k.part("Turret", (0, -1.4, 0.8))
    with k.into(t):
        k.cyl(0.3, 0.2, (0, -1.4, 0.82), "steel_d", seg=8)
        k.box((0.4, 0.5, 0.1), (0, -1.4, 1.1), "plate")
    b = k.part("Turret_Barrel", (0, -1.4, 1.2), t)
    with k.into(b):
        k.box((0.14, 0.3, 0.16), (0, -1.5, 1.2), "steel_d")
        k.cyl(0.03, 0.8, (0, -1.4, 1.2), "gun", axis="-y", seg=6)
    k.part("Turret_Muzzle", (0, -2.3, 1.2), b)
    t2 = k.part("Turret2", (0, 2.3 - 0.0, 0.85), None)
    with k.into(t2):
        k.cyl(0.25, 0.1, (0, 1.9, 0.85), "steel_d", seg=8)
    b2 = k.part("Turret2_Barrel", (0, 1.9, 1.05), t2)
    with k.into(b2):
        k.cyl(0.07, 0.9, (0, 1.9, 1.05), "olive", axis="-y", seg=8)
        k.box((0.12, 0.3, 0.14), (0, 1.9, 1.05), "steel_d")
    k.part("Turret2_Muzzle", (0, 1.0, 1.05), b2)
    return k


# ---------------------------------------------------------------- slums
def sheet_walls(k, w, d, h, z0, mats, taper=None):
    k.box((w, d, h), (0, 0, z0 + h / 2), mats[0], bevel=0.02, taper=taper)


def roof_sheets(k, w, d, z, mat="sheet_rust", pitch=8):
    for i, s in enumerate((-1, 1)):
        k.box((w * 0.52, d + 0.3, 0.06), (s * w * 0.25, 0, z + 0.12), mat, rot=(0, s * -pitch, 0))


def junk_door(k, x, y, z, normal=(0, -1, 0), w=0.5, h=1.0):
    k.door((x, y, z), normal, w, h, mat="plank_d", frame="plank")


@model
def shack():
    k = Kit("shack")
    k.box((1.7, 1.7, 1.5), (0, 0, 0.75), "plank", bevel=0.02)
    k.box((1.5, 0.1, 1.4), (0.1, -0.86, 0.75), "sheet_rust", rot=(0, 0, 2))
    k.box((0.7, 1.7, 1.2), (-0.8, 0.0, 0.7), "sheet_blue", rot=(0, 3, 0))
    roof_sheets(k, 2.0, 1.9, 1.5, "sheet_grey", pitch=6)
    k.box((1.1, 0.8, 0.04), (0.2, 0.3, 1.74), "tarp_blue")
    k.windows((0, -0.86, 0.95), (0, -1, 0), 0.9, 0.6, 1, 1, win=(0.4, 0.4), frame="plank", sill=0.0)
    junk_door(k, 0.55, -0.88, 0.0, w=0.4, h=1.05)
    k.cyl(0.07, 0.6, (0.5, 0.4, 1.6), "gun", seg=6)  # stove pipe
    k.box((0.4, 0.04, 0.12), (0.0, -0.9, 1.45), TEAM)
    k.cyl(0.12, 0.05, (-0.9, -0.5, 0.0), "rubber", seg=8)
    return k


@model
def tenement():
    k = Kit("tenement")
    k.box((3.4, 3.2, 2.0), (0, 0, 1.0), "plank", bevel=0.02)
    k.box((3.2, 3.0, 1.6), (0.1, 0.0, 2.8), "sheet_green", bevel=0.02, rot=(0, 0, 1.5))
    k.box((1.6, 1.2, 1.0), (-1.0, -1.9, 0.5), "sheet_blue")  # lean-to
    for z in (1.0, 2.8):
        k.windows((0, -1.62, z), (0, -1, 0), 2.6, 0.7, 1, 3, win=(0.5, 0.45), frame="plank", sill=0.0)
    k.windows((1.72, 0, 1.0), (1, 0, 0), 2.4, 0.7, 1, 2, win=(0.5, 0.45), frame="plank", sill=0.0)
    roof_sheets(k, 3.6, 3.4, 3.6, "sheet_rust", pitch=7)
    k.box((1.4, 1.2, 0.05), (1.0, 0.6, 3.86), "tarp_orange")
    junk_door(k, 0.9, -1.62, 0.0, w=0.6, h=1.3)
    k.box((1.6, 0.9, 0.08), (0.5, -2.0, 1.95), "plank_d")  # balcony
    k.box((1.6, 0.05, 0.4), (0.5, -2.45, 2.15), "sheet_rust")
    k.box((0.8, 0.04, 0.2), (-0.6, -1.64, 2.1), TEAM)
    k.cyl(0.08, 0.9, (-1.2, 0.5, 3.6), "gun", seg=6)
    k.box((0.6, 0.6, 0.5), (1.3, 0.8, 4.0), "plank_d")
    return k


@model
def slum_block():
    k = Kit("slum_block")
    for i, (x, y, w, d, h, m) in enumerate([(-1.8, -1.5, 3.6, 3.4, 2.4, "plank"), (1.9, -1.2, 3.4, 3.6, 3.2, "sheet_rust"), (-1.2, 1.8, 4.4, 3.2, 4.0, "plank"), (2.4, 2.2, 2.6, 2.8, 2.0, "sheet_blue")]):
        k.box((w, d, h), (x, y, h / 2), m, bevel=0.03)
        roof_sheets_at = (x, y, h)
        with k.at((x, y, 0)):
            roof_sheets(k, w + 0.2, d + 0.2, h, ["sheet_grey", "sheet_green", "sheet_rust", "sheet_blue"][i], pitch=5)
        k.windows((x, y - d / 2 - 0.01, h / 2), (0, -1, 0), w - 0.8, 0.8, 1, max(2, int(w)), win=(0.45, 0.45), frame="plank", sill=0.0, seed=i + 3)
    k.box((1.2, 6.0, 0.08), (0.0, 0.0, 2.4), "plank_d")  # a walkway
    k.box((0.08, 0.08, 2.4), (-0.6, 3.2, 1.2), "plank_d")
    for i in range(4):
        k.box((0.08, 0.08, 4.4 + i * 0.2), (-3.8 + i * 1.8, -3.5, 2.2), "gun")  # scaffold poles
    k.box((2.6, 1.5, 0.05), (1.9, -1.2, 3.35), "tarp_blue")
    k.box((1.5, 0.05, 0.5), (-1.8, -3.25, 2.0), TEAM)
    k.cyl(0.35, 0.9, (-3.6, 2.8, 4.0), "tank", seg=8)  # water tank
    junk_door(k, -1.0, -3.22, 0.0, w=0.8, h=1.5)
    return k


@model
def shanty_hall():
    k = Kit("shanty_hall")
    k.box((9.0, 8.0, 3.4), (0, 0, 1.7), "sheet_grey", bevel=0.04)
    for s in (-1, 1):
        k.box((0.3, 8.2, 4.2), (s * 4.5, 0, 2.1), "plank_d")
        roof_sheets(k, 9.6, 8.4, 3.4, "sheet_rust" if s > 0 else "sheet_blue", pitch=9)
        break
    k.box((9.4, 8.4, 0.1), (0, 0, 3.55), "sheet_rust")
    k.box((3.0, 3.0, 2.0), (-3.6, -5.2, 1.0), "plank")
    k.box((2.6, 4.0, 2.4), (4.4, -4.6, 1.2), "sheet_blue")
    k.box((2.0, 6.0, 1.6), (-5.6, 1.0, 0.8), "sheet_green")
    k.windows((0, -4.02, 1.9), (0, -1, 0), 7.0, 0.9, 1, 6, win=(0.6, 0.55), frame="plank", sill=0.0, seed=4)
    junk_door(k, 0, -4.05, 0.0, w=1.8, h=2.2)
    k.box((2.4, 0.1, 1.0), (0, -4.1, 3.0), TEAM)
    for i in range(6):
        k.box((0.1, 0.1, 5.2), (-4.5 + i * 1.8, -4.4, 2.6), "gun")
    k.box((5.0, 0.1, 0.1), (0, -4.4, 5.0), "gun")
    k.box((1.6, 4.0, 0.05), (2.8, 1.0, 3.7), "tarp_orange")
    k.cyl(0.3, 2.0, (3.0, 2.0, 3.6), "gun", seg=6)
    k.cyl(0.4, 1.4, (-3.0, 3.0, 3.6), "tank", seg=8)
    return k


@model
def hand_pump():
    k = Kit("hand_pump")
    k.box((1.6, 1.6, 0.1), (0, 0, 0.05), "plank_d")
    k.cyl(0.45, 0.9, (0, 0.2, 0.1), "sheet_rust", seg=10)
    k.box((0.14, 0.14, 1.2), (-0.5, -0.3, 0.7), "plank_d")
    k.box((0.14, 0.14, 1.2), (0.5, -0.3, 0.7), "plank_d")
    k.box((1.3, 0.1, 0.1), (0, -0.3, 1.3), "plank")
    with k.at((0, -0.3, 1.3), rot=(-14, 0, 0)):
        k.box((0.1, 1.8, 0.1), (0, 0.1, 0), "gun")
        k.box((0.22, 0.12, 0.2), (0, -0.78, -0.1), TEAM)
    k.cyl(0.05, 0.7, (0.4, 0.5, 0.95), "gun", seg=6)
    k.sphere(0.12, (0.4, 0.5, 1.65), "rust", seg=6, rings=4)
    return k


@model
def motor_pump():
    """The hand pump with a moped engine driving it by a belt: crank lever gone, a fuel can beside."""
    k = Kit("motor_pump")
    k.box((1.7, 1.7, 0.1), (0, 0, 0.05), "plank_d")
    k.cyl(0.45, 0.9, (0, 0.25, 0.1), "sheet_rust", seg=10)
    k.cyl(0.07, 0.8, (0, 0.25, 1.0), "gun", seg=6)  # pump rod housing
    k.box((0.5, 0.35, 0.1), (0, 0.25, 1.05), "steel_d")
    for s in (-1, 1):
        k.box((0.12, 0.12, 0.7), (s * 0.35, -0.45, 0.45), "plank_d")
    k.box((0.9, 0.5, 0.08), (0, -0.45, 0.82), "plank")
    k.box((0.45, 0.35, 0.35), (0, -0.45, 1.04), "steel_d")  # moped engine
    k.cyl(0.12, 0.3, (0.18, -0.45, 1.25), "rust", seg=8)  # cylinder
    with k.at((-0.28, -0.45, 1.04), rot=(0, 90, 0)):
        k.cyl(0.16, 0.05, (0, 0, 0), "rubber", seg=10)  # pulley
    k.box((0.04, 0.7, 0.04), (-0.3, -0.1, 1.05), "rubber")  # belt
    k.cyl(0.03, 0.5, (0.3, -0.6, 1.3), "black", seg=6)  # exhaust
    k.box((0.3, 0.2, 0.06), (0, -0.66, 1.05), TEAM)
    k.box((0.2, 0.3, 0.4), (0.6, 0.6, 0.3), "tarp_orange")  # jerrycan
    k.cyl(0.04, 0.6, (-0.55, 0.55, 0.2), "gun", seg=6)  # outlet pipe
    return k


@model
def diesel_pump():
    """A tractor diesel and a proper well pump under a lean-to of corrugated sheet, a fuel drum beside."""
    k = Kit("diesel_pump")
    k.box((1.9, 1.9, 0.12), (0, 0, 0.06), "plate")
    k.cyl(0.4, 1.1, (0.35, 0.35, 0.12), "steel_d", seg=12)  # well pump body
    k.cyl(0.12, 0.5, (0.35, 0.35, 1.22), "gun", seg=8)
    k.box((0.9, 0.55, 0.55), (-0.3, -0.35, 0.4), "rust")  # diesel block
    k.box((0.7, 0.45, 0.15), (-0.3, -0.35, 0.75), "steel_d")
    k.cyl(0.05, 1.3, (-0.6, -0.5, 0.8), "black", seg=6)  # exhaust stack
    k.cyl(0.08, 0.1, (-0.6, -0.5, 2.1), "rust", seg=6)
    k.box((0.04, 0.55, 0.3), (0.12, 0.0, 0.55), "rubber")  # drive belt
    k.box((0.5, 0.04, 0.2), (-0.3, -0.64, 0.5), TEAM)
    for x, y in ((-0.85, -0.85), (0.85, -0.85), (-0.85, 0.85), (0.85, 0.85)):
        k.box((0.1, 0.1, 2.0 if y < 0 else 1.7), (x, y, 1.0 if y < 0 else 0.85), "plank_d")
    with k.at((0, 0, 1.95), rot=(-9, 0, 0)):
        k.box((1.95, 1.95, 0.04), (0, 0, 0), "sheet_rust")  # lean-to roof
    k.cyl(0.28, 0.85, (0.55, -0.55, 0.12), "sheet_blue", seg=12)  # fuel drum
    k.cyl(0.06, 0.9, (0.35, 0.85, 0.6), "gun", seg=6)  # outlet
    return k


@model
def scrap_generator():
    """A car engine on cinder blocks driving an old alternator, exhaust pipe up, battery and jerrycan beside."""
    k = Kit("scrap_generator")
    k.box((1.6, 1.8, 0.08), (0, 0, 0.04), "plank_d")
    for s in (-1, 1):
        k.box((0.5, 0.35, 0.3), (s * 0.35, -0.2, 0.23), "plate")
    k.box((0.9, 0.7, 0.55), (0, -0.2, 0.66), "steel_d")  # engine block
    k.box((0.8, 0.5, 0.12), (0, -0.2, 1.0), "rust")  # valve cover
    k.cyl(0.2, 0.35, (0, 0.38, 0.62), "gun", seg=10)  # alternator
    with k.at((0, 0.2, 0.62), rot=(90, 0, 0)):
        k.cyl(0.24, 0.06, (0, 0, 0), "rubber", seg=12)  # belt wheel
    k.cyl(0.06, 1.1, (0.38, -0.55, 0.7), "rust", seg=6)  # exhaust
    k.cyl(0.09, 0.12, (0.38, -0.55, 1.8), "black", seg=6)
    k.box((0.35, 0.25, 0.25), (-0.5, 0.55, 0.2), "black")  # car battery
    k.box((0.36, 0.05, 0.06), (-0.5, 0.55, 0.34), TEAM)
    k.box((0.22, 0.35, 0.45), (0.55, 0.6, 0.3), "tarp_orange")  # jerrycan
    k.cyl(0.015, 0.6, (-0.3, 0.45, 0.35), "black", seg=4)
    return k


@model
def boat_dock():
    k = Kit("boat_dock")
    k.box((3.6, 3.6, 0.12), (0, 0.0, 0.3), "plank")
    for ix in range(4):
        for iy in range(4):
            k.cyl(0.14, 0.4, (-1.5 + ix * 1.0, -1.5 + iy * 1.0, 0.0), "plank_d", seg=6)
    for s in (-1, 1):
        k.cyl(0.18, 0.2, (s * 1.7, -1.7, 0.45), "rubber", seg=8)
        k.cyl(0.18, 0.2, (s * 1.7, 1.7, 0.45), "rubber", seg=8)
    k.box((1.6, 1.5, 1.5), (-0.7, 0.9, 1.1), "sheet_blue")
    roof_sheets(k, 1.9, 1.8, 1.85, "sheet_rust", pitch=6)
    k.box((1.0, 0.04, 0.2), (-0.7, 0.14, 1.5), TEAM)
    k.cyl(0.06, 1.8, (1.2, -1.0, 0.4), "gun", seg=6)
    k.box((0.5, 0.05, 0.4), (1.2, -1.0, 2.0), "tarp_orange")
    for i in range(3):
        k.box((0.6, 1.0, 0.1), (1.0, 0.4 + i * 0.5, 0.42), "plank_d")
    return k


def webcam_cluster(k, x, y, z, n=4, r=0.22, mat="black"):
    for i in range(n):
        a = i * 2 * math.pi / n
        cx, cy = x + math.cos(a) * r, y + math.sin(a) * r
        k.box((0.1, 0.1, 0.08), (cx, cy, z), mat)
        with k.at((cx, cy, z)):
            k.sphere(0.035, (math.cos(a) * 0.06, math.sin(a) * 0.06, 0.0), "glass", seg=6, rings=4)


@model
def monitor_pole():
    k = Kit("monitor_pole")
    k.cyl(0.35, 0.1, (0, 0, 0), "plank_d", seg=8)
    k.cyl(0.05, 4.6, (0, 0, 0.1), "plate", seg=6)
    for s in (-1, 1):
        along(k, (0, 0, 0.1), (s * 0.35, 0, 1.2), 0.02, "gun", seg=4)
    k.box((0.34, 0.34, 0.06), (0, 0, 4.7), "steel_d")
    webcam_cluster(k, 0, 0, 4.8, 4, 0.2)
    webcam_cluster(k, 0, 0, 4.25, 3, 0.16)
    k.box((0.2, 0.05, 0.1), (0.15, 0, 3.6), TEAM)
    k.cyl(0.01, 0.4, (0, 0.1, 4.75), "black", seg=4)
    return k


@model
def monitor_mast():
    k = Kit("monitor_mast")
    k.cyl(0.55, 0.1, (0, 0, 0), "plank_d", seg=8)
    k.cyl(0.07, 5.8, (0, 0, 0.1), "plate", seg=6)
    for a in (0, 2.1, 4.2):
        along(k, (0, 0, 0.1), (math.cos(a) * 0.6, math.sin(a) * 0.6, 1.8), 0.025, "gun", seg=4)
    k.box((0.5, 0.5, 0.06), (0, 0, 6.0), "steel_d")
    webcam_cluster(k, 0, 0, 6.1, 6, 0.28)
    webcam_cluster(k, 0, 0, 5.2, 4, 0.18)
    k.box((0.7, 0.04, 0.5), (0.0, 0.2, 4.6), "plate", rot=(-25, 0, 0))  # solar panel
    k.box((0.4, 0.05, 0.08), (0, -0.1, 3.0), TEAM)
    k.box((0.2, 0.2, 0.3), (0.3, 0, 2.2), "cloth_black")
    return k


@model
def monitor_array():
    k = Kit("monitor_array")
    k.cyl(0.7, 0.12, (0, 0, 0), "plank_d", seg=8)
    k.cyl(0.09, 7.4, (0, 0, 0.12), "plate", seg=6)
    for a in (0, 1.57, 3.14, 4.7):
        along(k, (0, 0, 0.12), (math.cos(a) * 0.8, math.sin(a) * 0.8, 2.2), 0.03, "gun", seg=4)
    k.cyl(0.4, 0.06, (0, 0, 7.5), "steel_d", seg=8)
    for i in range(8):
        webcam_cluster(k, 0, 0, 7.55, 8, 0.36)
        break
    webcam_cluster(k, 0, 0, 6.6, 6, 0.24)
    with k.at((0.3, 0.25, 5.8), rot=(-35, 0, 20)):
        k.cyl(0.35, 0.06, (0, 0, 0), "paint_white", seg=10, r2=0.34)
        k.cyl(0.02, 0.35, (0, 0, 0.0), "gun", seg=4)
    k.box((0.9, 0.04, 0.6), (-0.1, -0.3, 4.6), "plate", rot=(-25, 0, 0))
    k.box((0.3, 0.3, 0.3), (0.3, 0, 2.5), "yellow")  # a car battery
    k.box((0.5, 0.05, 0.1), (0, -0.12, 3.4), TEAM)
    return k


# ---------------------------------------------------------------- fortifications
def sandbag_ring(k, cx, cy, r, h=0.55, n=10, gap=None):
    for i in range(n):
        a = i * 2 * math.pi / n
        if gap is not None and abs(math.atan2(math.sin(a - gap), math.cos(a - gap))) < 0.5:
            continue
        with k.at((cx + math.cos(a) * r, cy + math.sin(a) * r, h / 2), rot=(0, 0, math.degrees(a) + 90)):
            k.box((r * 0.7, 0.34, h), (0, 0, 0), "sandbag", bevel=0.04)


@model
def mg_nest():
    k = Kit("mg_nest")
    k.box((1.9, 1.9, 0.1), (0, 0, 0.05), "plank_d")
    sandbag_ring(k, 0, 0, 0.8, h=0.6, n=9, gap=-math.pi / 2)
    t = k.part("Turret", (0, 0, 0.5))
    with k.into(t):
        k.box((0.3, 0.3, 0.3), (0, 0.1, 0.25), "plate")
        k.box((0.5, 0.05, 0.3), (0, -0.2, 0.75), "plate")
    b = k.part("Turret_Barrel", (0, -0.1, 0.65), t)
    with k.into(b):
        k.box((0.14, 0.4, 0.16), (0, -0.1, 0.65), "steel_d")
        k.cyl(0.03, 0.9, (0, -0.2, 0.65), "gun", axis="-y", seg=6)
    k.part("Turret_Muzzle", (0, -1.1, 0.65), b)
    k.box((0.3, 0.05, 0.25), (-0.5, -0.7, 0.4), TEAM)
    return k


@model
def aa_nest():
    k = Kit("aa_nest")
    k.box((1.9, 1.9, 0.1), (0, 0, 0.05), "plank_d")
    sandbag_ring(k, 0, 0, 0.8, h=0.45, n=9)
    t = k.part("Turret", (0, 0, 0.5))
    with k.into(t):
        k.cyl(0.3, 0.3, (0, 0, 0.1), "steel_d", seg=8)
        k.box((0.5, 0.4, 0.2), (0, 0, 0.5), "plate")
    b = k.part("Turret_Barrel", (0, 0, 0.8), t)
    with k.into(b):
        k.box((0.5, 0.3, 0.3), (0, 0, 0.8), "steel_d")
        for sx in (-0.15, 0.15):
            for sz in (-0.07, 0.07):
                k.cyl(0.025, 0.9, (sx, -0.1, 0.8 + sz), "gun", axis="-y", seg=6)
    k.part("Turret_Muzzle", (0, -1.0, 0.8), b)
    k.box((0.3, 0.05, 0.2), (0.5, -0.78, 0.4), TEAM)
    return k


@model
def rpg_nest():
    k = Kit("rpg_nest")
    k.box((1.9, 1.9, 0.1), (0, 0, 0.05), "plank_d")
    k.box((1.6, 0.4, 0.9), (0, -0.7, 0.55), "sandbag", bevel=0.05)
    for s in (-1, 1):
        k.box((0.4, 1.2, 0.8), (s * 0.8, 0.0, 0.5), "sandbag", bevel=0.05)
    k.box((1.5, 0.4, 0.3), (0, 0.8, 0.25), "plate_rust")
    t = k.part("Turret", (0, 0, 0.5))
    with k.into(t):
        k.box((0.4, 0.4, 0.3), (0, 0.1, 0.3), "plate")
    b = k.part("Turret_Barrel", (0, 0.1, 0.75), t)
    with k.into(b):
        k.cyl(0.07, 1.4, (0, 0.5, 0.75), "olive", axis="-y", seg=8)
        k.cyl(0.1, 0.2, (0, 0.52, 0.75), "gun", axis="y", seg=8, r2=0.14)
        k.box((0.1, 0.1, 0.14), (0, -0.2, 0.9), "glass")
    k.part("Turret_Muzzle", (0, -0.9, 0.75), b)
    k.box((0.5, 0.04, 0.12), (0, -0.92, 0.9), TEAM)
    return k


@model
def mortar_pit():
    k = Kit("mortar_pit")
    k.cyl(1.9, 0.12, (0, 0, 0), "earth", seg=14)
    sandbag_ring(k, 0, 0, 1.6, h=0.7, n=22)
    t = k.part("Turret", (0, 0, 0.12))
    with k.into(t):
        k.box((0.9, 0.9, 0.1), (0, 0, 0.17), "plate")
        k.cyl(0.25, 0.2, (0, 0, 0.22), "steel_d", seg=8)
    b = k.part("Turret_Barrel", (0, 0, 0.45), t)
    with k.into(b):
        along(k, (0, 0, 0.4), (0, -0.55, 1.4), 0.1, "gun", seg=8, r2=0.075)
        k.cyl(0.14, 0.08, (0, -0.55, 1.4), "gun", seg=8)
        for s in (-1, 1):
            along(k, (0, -0.3, 1.0), (s * 0.4, 0.0, 0.2), 0.025, "gun", seg=4)
    k.part("Turret_Muzzle", (0, -0.6, 1.5), b)
    for i in range(3):
        k.cyl(0.07, 0.3, (0.8, 0.5 + i * 0.2, 0.12), "olive", seg=6)
    k.box((0.5, 0.05, 0.2), (-1.0, -1.1, 0.5), TEAM)
    return k


@model
def sniper_roost():
    k = Kit("sniper_roost")
    for sx in (-1, 1):
        for sy in (-1, 1):
            along(k, (sx * 0.9, sy * 0.9, 0.0), (sx * 0.6, sy * 0.6, 4.2), 0.07, "plank_d", seg=6)
    for z in (1.2, 2.4, 3.4):
        k.box((1.4, 0.06, 0.06), (0, -0.78 + (z - 1.2) * 0.04, z), "plank")
        k.box((1.4, 0.06, 0.06), (0, 0.78 - (z - 1.2) * 0.04, z), "plank")
    k.box((1.9, 1.9, 0.1), (0, 0, 4.2), "plank")
    for s in (-1, 1):
        k.box((0.06, 1.9, 0.7), (s * 0.92, 0, 4.6), "sheet_rust")
    k.box((1.9, 0.06, 0.7), (0, 0.92, 4.6), "sheet_rust")
    k.box((1.9, 0.06, 0.3), (0, -0.92, 4.5), "sheet_rust")
    k.box((2.2, 2.2, 0.06), (0, 0, 5.3), "tarp_green")
    for i in range(5):
        k.box((0.12, 0.05, 0.05), (0.5, -0.6, 0.6 + i * 0.7), "plank")
    k.box((0.5, 0.05, 0.4), (-0.4, -0.95, 4.6), TEAM)
    return k


@model
def barricade():
    k = Kit("barricade")
    for i in range(3):
        k.cyl(0.4, 0.28, (-0.6 + i * 0.6, -0.1, 0.0), "rubber", seg=10, caps={1: "rubber"})
    for i in range(2):
        k.cyl(0.4, 0.28, (-0.3 + i * 0.6, -0.1, 0.28), "rubber", seg=10)
    k.box((0.7, 0.5, 0.55), (-0.5, 0.35, 0.28), "plank")
    k.box((0.7, 0.5, 0.55), (0.55, 0.3, 0.28), "plank_d")
    k.box((1.8, 0.08, 0.5), (0, 0.0, 0.85), "sheet_rust", rot=(-8, 0, 0))
    k.box((0.5, 0.04, 0.3), (0.1, -0.1, 0.62), TEAM)
    return k
