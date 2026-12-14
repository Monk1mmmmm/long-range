"""High-detail people of the Insurgence (built with LR_HD=1, files `<name>_hd`, shown at high building detail close up;
the blocky versions of `models_insurgence.person` stay as the `mesh_low`). Same skeleton as the low ones: a `Torso` part
that turns (yaw), an `Arm` part that tilts (pitch) and a `Muzzle`, at the same places, so the data does not change.
A man is about 1 world unit tall: round limbs bent at knee and elbow, a face (brow, nose, eyes, ears, jaw), clothes with
collar, cuffs, belt, chest rig and boots, a backpack with straps, and weapons with receiver, magazine, sights, sling."""
import math

from kit import along

TEAM = "cloth_team"


# ---------------------------------------------------------------- body
def legs(k, trousers="jeans", boots="black", bulk=1.0):
    """Standing with the weight on one leg: thighs, shins, boots with soles and toe caps, trouser cuffs."""
    for s in (-1, 1):
        fwd = -0.02 if s > 0 else 0.015
        hip = (s * 0.058 * bulk, 0.0, 0.5)
        knee = (s * 0.064 * bulk, -0.012 + fwd, 0.275)
        ank = (s * 0.062 * bulk, 0.004 + fwd, 0.075)
        k.sphere(0.052 * bulk, hip, trousers, seg=10, rings=6)
        along(k, hip, knee, 0.05 * bulk, trousers, seg=10, r2=0.04 * bulk)
        k.sphere(0.041 * bulk, knee, trousers, seg=8, rings=5)
        along(k, knee, ank, 0.04 * bulk, trousers, seg=10, r2=0.034 * bulk)
        k.cyl(0.039 * bulk, 0.035, (ank[0], ank[1], 0.075), trousers, seg=10, r2=0.037 * bulk)   # cuff over the boot
        k.cyl(0.038 * bulk, 0.1, (ank[0], ank[1], 0.0), boots, seg=10, r2=0.036 * bulk)                    # boot shaft
        k.box((0.082, 0.2, 0.062), (ank[0], ank[1] - 0.035, 0.036), boots, bevel=0.016)
        k.sphere(0.04, (ank[0], ank[1] - 0.105, 0.034), boots, seg=8, rings=5, scale=(1, 1, 0.75))          # toe cap
        k.box((0.088, 0.21, 0.016), (ank[0], ank[1] - 0.04, 0.008), "rubber", bevel=0.004)                   # sole
        k.box((0.07, 0.05, 0.05), (ank[0], ank[1] + 0.05, 0.05), boots, bevel=0.012)                         # heel counter
    k.box((0.19 * bulk, 0.125, 0.09), (0, 0.0, 0.5), trousers, bevel=0.025)                                  # hips


def head(k, z, hat=None, goggles=False, hair=True, r=0.076):
    """A head with skull, brow, nose, eyes, ears and jaw, hair, and the hat."""
    k.sphere(r, (0, 0.004, z), "skin", seg=14, rings=9, scale=(0.9, 1.0, 1.12))                              # skull
    k.sphere(r * 0.82, (0, -0.014, z - 0.04), "skin", seg=12, rings=7, scale=(0.9, 0.95, 0.8))               # jaw and chin
    k.sphere(0.017, (0, -r - 0.001, z - 0.012), "skin", seg=8, rings=5, scale=(0.9, 1.2, 1.4))               # nose
    for s in (-1, 1):
        k.sphere(0.019, (s * r * 0.9, 0.012, z - 0.004), "skin", seg=8, rings=5, scale=(0.5, 1, 1.4))        # ears
        if not goggles:
            k.sphere(0.0105, (s * 0.027, -r * 0.93, z + 0.012), "black", seg=6, rings=4)                    # eyes
            k.box((0.04, 0.012, 0.009), (s * 0.028, -r * 0.93, z + 0.03), "hair", rot=(0, 0, s * -8))        # brows
    k.box((0.034, 0.008, 0.008), (0, -r * 0.88, z - 0.044), "rubber")                                        # mouth line
    if goggles:
        k.box((r * 1.9, 0.05, 0.05), (0, -r * 0.86, z + 0.01), "black", bevel=0.01)
        for s in (-1, 1):
            k.cyl(0.03, 0.02, (s * 0.034, -r * 0.86 - 0.025, z + 0.01), "glass", axis="-y", seg=10)
        k.cyl(r * 1.04, 0.026, (0, 0.004, z + 0.012), "black", seg=14)                                      # strap round the head
    elif hair:
        k.sphere(r * 1.04, (0, 0.016, z + 0.014), "hair", seg=12, rings=7, scale=(0.94, 1.0, 1.0), half=False)
        k.box((r * 1.5, 0.03, 0.03), (0, -r * 0.7, z + 0.056), "hair", bevel=0.008)                         # fringe
    if hat == "cap":
        k.sphere(r * 1.08, (0, 0.006, z + 0.034), "cloth_olive", seg=14, rings=7, scale=(0.95, 1.02, 0.72))
        k.box((r * 1.45, 0.09, 0.012), (0, -r * 1.0, z + 0.04), "cloth_olive", bevel=0.004, rot=(-14, 0, 0))   # bill
        k.cyl(0.011, 0.012, (0, 0, z + 0.092), "cloth_olive", seg=8)                                           # button
    elif hat == "helmet":
        k.sphere(r * 1.18, (0, 0.004, z + 0.03), "yellow", seg=14, rings=7, scale=(1, 1.05, 0.8))
        k.cyl(r * 1.4, 0.014, (0, -0.006, z + 0.028), "yellow", seg=16, r2=r * 1.3)                          # brim
        k.box((0.03, 0.17, 0.022), (0, 0.0, z + 0.094), "yellow", bevel=0.006)                              # ridge
        k.box((0.1, 0.05, 0.016), (0, -r * 1.4, z + 0.022), "yellow", bevel=0.004, rot=(-10, 0, 0))          # peak
        for s in (-1, 1):
            k.box((0.008, 0.012, 0.07), (s * r * 0.96, 0.0, z - 0.03), "rubber")                            # chin strap
    elif hat == "beret":
        k.sphere(r * 1.18, (0.012, 0.012, z + 0.04), "cloth_black", seg=14, rings=6, scale=(1.08, 1.04, 0.42))
        k.box((r * 1.9, 0.012, 0.014), (0, -r * 0.8, z + 0.03), "cloth_black")                              # band
        k.cyl(0.008, 0.016, (0.012, 0.012, z + 0.074), "cloth_black", seg=6)                                 # stalk
        k.box((0.022, 0.006, 0.018), (-0.045, -r * 0.88, z + 0.045), "yellow")                              # badge
    elif hat == "hood":
        k.sphere(r * 1.32, (0, 0.03, z + 0.008), "camo", seg=14, rings=8, scale=(0.98, 1.05, 1.0))
        k.box((r * 1.9, 0.02, 0.1), (0, -r * 1.07, z - 0.04), "camo", rot=(0, 0, 0), bevel=0.01)             # scarf over the mouth
        for s in (-1, 1):
            k.sphere(0.01, (s * 0.03, -r * 0.95, z + 0.012), "black", seg=6, rings=4)
    elif hat == "bandana":
        k.sphere(r * 1.07, (0, 0.006, z + 0.036), TEAM, seg=14, rings=6, scale=(0.98, 1.03, 0.3))            # band over the forehead
        k.sphere(0.03, (0.0, r * 1.02, z + 0.034), TEAM, seg=8, rings=5, scale=(1, 0.6, 0.8))                # knot
        k.box((0.022, 0.012, 0.07), (0.022, r * 1.08, z - 0.004), TEAM, rot=(0, 0, 12))                      # tails
        k.box((0.022, 0.012, 0.06), (-0.018, r * 1.08, z - 0.002), TEAM, rot=(0, 0, -10))


def person(k, torso, shirt="cloth_olive", trousers="jeans", hat=None, goggles=False, pack=None, scarf=True, bulk=1.0, hair=True, extra=None):
    """Legs (in the model root) and the torso part, drawn at the same places as the blocky man."""
    legs(k, trousers=trousers, bulk=bulk)
    b = bulk
    with k.into(torso):
        k.sphere(0.145, (0, 0.0, 0.685), shirt, seg=14, rings=8, scale=(1.0 * b, 0.64, 1.0))                # chest
        k.box((0.23 * b, 0.125, 0.15), (0, 0.0, 0.575), shirt, bevel=0.03)                                  # belly
        k.box((0.25 * b, 0.14, 0.05), (0, 0.0, 0.525), shirt, bevel=0.02)                                   # jacket hem over the hips
        k.box((0.255 * b, 0.145, 0.034), (0, 0.0, 0.5), "leather", bevel=0.01)                              # belt
        k.box((0.035, 0.012, 0.03), (0, -0.075, 0.5), "steel", bevel=0.004)                                 # buckle
        for sx in (-1, 1):
            k.sphere(0.047, (sx * 0.15 * b, 0.0, 0.77), shirt, seg=10, rings=6)                              # shoulders
            k.box((0.05, 0.06, 0.07), (sx * 0.125 * b, 0.0, 0.5), "cloth_black", bevel=0.01)                 # belt pouches at the hips
        k.box((0.06 * b, 0.1, 0.03), (0, 0.0, 0.8), shirt, bevel=0.01)                                      # yoke
        k.cyl(0.067, 0.028, (0, 0.0, 0.795), shirt, seg=12, r2=0.06)                                        # collar
        k.cyl(0.034, 0.075, (0, 0.002, 0.78), "skin", seg=10)                                               # neck
        # chest rig: straps over the shoulders and three pouches on the front
        for sx in (-1, 1):
            k.box((0.03, 0.14, 0.01), (sx * 0.07 * b, 0.0, 0.822), "cloth_black", bevel=0.003)
            k.box((0.03, 0.01, 0.28), (sx * 0.07 * b, -0.09, 0.67), "cloth_black", bevel=0.003)
        for px in (-0.065, 0.0, 0.065):
            k.box((0.056, 0.03, 0.085), (px * b, -0.101, 0.62), "cloth_black", bevel=0.008)
            k.box((0.058, 0.032, 0.02), (px * b, -0.105, 0.655), "cloth_black", bevel=0.004)
        head(k, 0.895, hat=hat, goggles=goggles, hair=hair)
        if scarf:
            k.sphere(0.07, (0, -0.004, 0.805), TEAM, seg=12, rings=6, scale=(1.05, 1.0, 0.5))                # team-coloured scarf
            k.box((0.05, 0.02, 0.15), (0.04, -0.066, 0.738), TEAM, bevel=0.006, rot=(0, 0, -6))              # hanging end
        if pack == "bag":
            k.box((0.25 * b, 0.12, 0.3), (0, 0.13, 0.66), "cloth_brown", bevel=0.035)
            k.box((0.23 * b, 0.05, 0.12), (0, 0.205, 0.58), "cloth_brown", bevel=0.015)                       # pocket
            k.box((0.26 * b, 0.12, 0.07), (0, 0.13, 0.815), "cloth_brown", bevel=0.02)                        # flap
            k.cyl(0.04, 0.3 * b, (-0.15 * b, 0.13, 0.86), "cloth_olive", axis="x", seg=10)                    # rolled mat on top
            k.box((0.22 * b, 0.01, 0.015), (0, 0.19, 0.66), "cloth_black")
        elif pack == "tools":
            k.box((0.26 * b, 0.13, 0.32), (0, 0.13, 0.66), "cloth_brown", bevel=0.035)
            k.box((0.24 * b, 0.05, 0.14), (0, 0.205, 0.58), "cloth_brown", bevel=0.015)
            k.cyl(0.014, 0.5, (0.1, 0.205, 0.44), "plank_d", seg=8)                                           # shovel handle
            k.box((0.13, 0.03, 0.15), (0.1, 0.205, 0.405), "steel", bevel=0.008)                              # shovel blade
            k.box((0.15, 0.06, 0.05), (0.1, 0.205, 0.97), "steel", bevel=0.01)                                # hammer head
        elif pack == "radio":
            k.box((0.22, 0.09, 0.27), (0, 0.12, 0.66), "cloth_black", bevel=0.02)
            k.box((0.18, 0.01, 0.1), (0, 0.168, 0.7), "steel_d", bevel=0.003)                                 # radio's panel
            for i in range(3):
                k.cyl(0.011, 0.014, (-0.05 + i * 0.05, 0.175, 0.68), "red" if i == 2 else "black", axis="y", seg=6)
            k.cyl(0.008, 0.42, (0.08, 0.14, 0.78), "black", seg=5)                                            # antenna
        elif pack == "quad":
            k.box((0.3, 0.13, 0.2), (0, 0.14, 0.62), "plate", bevel=0.02)
            for s in (-1, 1):
                k.cyl(0.07, 0.02, (s * 0.12, 0.15, 0.72), "black", seg=12)
                k.cyl(0.075, 0.006, (s * 0.12, 0.15, 0.735), "steel_d", seg=12)
        if extra:
            extra(k)
    return k, torso


# ---------------------------------------------------------------- arms and weapons
# (right hand, left hand) for each kind, in the Arm part's frame
HANDS = {
    "rifle": ((0.06, -0.12, 0.665), (0.06, -0.37, 0.71)),
    "mg": ((0.06, -0.1, 0.665), (0.06, -0.38, 0.71)),
    "rpg": ((0.1, -0.06, 0.725), (0.1, -0.3, 0.725)),
    "sniper": ((0.06, -0.1, 0.665), (0.06, -0.4, 0.68)),
    "manpads": ((0.1, -0.06, 0.745), (0.1, -0.32, 0.745)),
    "mortar": ((0.06, -0.19, 0.75), (0.06, -0.26, 0.88)),
    "pistol": ((0.09, -0.27, 0.745), (0.075, -0.26, 0.72)),
    "controller": ((0.11, -0.3, 0.7), (-0.11, -0.3, 0.7)),
    "tool": ((0.1, -0.24, 0.66), (0.1, -0.24, 0.8)),
}


def arm(k, s, hand, sleeve="cloth_olive", glove="skin"):
    sh = (s * 0.158, 0.0, 0.765)
    mid = ((sh[0] + hand[0]) / 2, (sh[1] + hand[1]) / 2, (sh[2] + hand[2]) / 2)
    el = (mid[0] + s * 0.035, mid[1] + 0.055, mid[2] - 0.075)                  # the elbow juts out, back and down
    along(k, sh, el, 0.043, sleeve, seg=10, r2=0.036)
    k.sphere(0.037, el, sleeve, seg=8, rings=5)
    along(k, el, hand, 0.034, sleeve, seg=10, r2=0.027)
    d = (hand[0] - el[0], hand[1] - el[1], hand[2] - el[2])
    n = math.sqrt(sum(c * c for c in d)) or 1.0
    wr = (hand[0] - d[0] / n * 0.03, hand[1] - d[1] / n * 0.03, hand[2] - d[2] / n * 0.03)
    k.sphere(0.03, wr, "cloth_black", seg=8, rings=4, scale=(1, 1, 0.7))                               # cuff
    k.sphere(0.03, hand, glove, seg=8, rings=5, scale=(1, 1.15, 0.9))                                  # hand
    k.box((0.05, 0.03, 0.014), (hand[0], hand[1] - 0.026, hand[2] + 0.002), glove, bevel=0.004)         # fingers


def mag(k, x, y, z, h=0.12, mat="black"):
    """A curved magazine: two slanted boxes."""
    k.box((0.032, 0.05, h * 0.55), (x, y, z), mat, bevel=0.006, rot=(8, 0, 0))
    k.box((0.032, 0.05, h * 0.55), (x, y - 0.012, z - h * 0.5), mat, bevel=0.006, rot=(18, 0, 0))


def finish_person(k, torso, kind):
    sh = (0.17, -0.02, 0.76)
    arm_part = k.part("Arm", sh, torso)
    with k.into(arm_part):
        rh, lh = HANDS[kind]
        arm(k, 1, rh)
        arm(k, -1, lh)
        my = _weapon(k, kind)
    k.part("Muzzle", (0.07, my, 0.74), arm_part)
    return k


def _weapon(k, kind):
    """The weapon's pieces (current part); returns the muzzle's y."""
    x = 0.06
    if kind in ("rifle", "mg", "sniper"):
        long = {"rifle": 0.6, "mg": 0.68, "sniper": 0.88}[kind]
        k.box((0.05, 0.19, 0.07), (x, -0.15, 0.715), "gun", bevel=0.008)                                  # receiver
        k.box((0.044, 0.06, 0.012), (x, -0.13, 0.757), "steel_d")                                        # dust cover seam / sight rail
        k.box((0.042, 0.2, 0.085), (x, 0.08, 0.69), "plank_d", bevel=0.012, rot=(-6, 0, 0))              # stock
        k.box((0.044, 0.014, 0.1), (x, 0.185, 0.685), "rubber", bevel=0.004, rot=(-6, 0, 0))             # butt plate
        k.box((0.03, 0.045, 0.085), (x, -0.075, 0.645), "plank_d", bevel=0.008, rot=(-18, 0, 0))         # pistol grip
        k.box((0.012, 0.05, 0.022), (x, -0.095, 0.675), "steel_d")                                       # trigger guard
        if kind == "sniper":
            k.box((0.046, 0.3, 0.06), (x, -0.4, 0.71), "plank_d", bevel=0.01)                            # handguard
            k.cyl(0.011, long - 0.5, (x, -0.55, 0.715), "gun", axis="-y", seg=8)                         # long barrel
            k.cyl(0.016, 0.07, (x, -long + 0.0, 0.715), "steel_d", axis="-y", seg=8)                     # muzzle brake
            k.cyl(0.026, 0.19, (x, -0.2, 0.795), "black", axis="-y", seg=12)                             # scope
            k.cyl(0.034, 0.045, (x, -0.375, 0.795), "black", axis="-y", seg=12, r2=0.026)                # scope's objective bell
            k.cyl(0.03, 0.04, (x, -0.1, 0.795), "black", axis="-y", seg=12, r2=0.034)                    # scope's eyepiece
            k.cyl(0.027, 0.004, (x, -0.414, 0.795), "glass", axis="-y", seg=12)
            k.box((0.02, 0.025, 0.035), (x, -0.16, 0.755), "steel_d")                                    # mounts
            k.box((0.02, 0.025, 0.035), (x, -0.26, 0.755), "steel_d")
            k.box((0.05, 0.1, 0.03), (x, 0.0, 0.735), "plank_d", bevel=0.008)                            # cheek rest
            mag(k, x, -0.2, 0.655, 0.09)
            for s in (-1, 1):                                                                            # bipod
                along(k, (x + s * 0.01, -0.48, 0.7), (x + s * 0.075, -0.6, 0.5), 0.0075, "gun", seg=5)
            return -long
        if kind == "mg":
            k.cyl(0.026, 0.3, (x, -0.28, 0.715), "steel_d", axis="-y", seg=10)                           # barrel shroud
            for i in range(5):
                k.box((0.03, 0.02, 0.008), (x, -0.3 - i * 0.05, 0.742), "black")                         # cooling slots
            k.cyl(0.012, 0.16, (x, -0.52, 0.715), "gun", axis="-y", seg=8)
            k.cyl(0.018, 0.04, (x, -long + 0.0, 0.715), "steel_d", axis="-y", seg=8)                     # flash hider
            k.box((0.05, 0.1, 0.1), (x, -0.12, 0.62), "black", bevel=0.012)                              # ammo box under the receiver
            k.box((0.04, 0.012, 0.26), (x, -0.07, 0.755), "yellow", bevel=0.004, rot=(0, 0, 0))           # belt of rounds
            k.box((0.014, 0.1, 0.03), (x, -0.18, 0.78), "steel_d")                                       # carrying handle
            for s in (-1, 1):
                along(k, (x + s * 0.01, -0.5, 0.7), (x + s * 0.075, -0.64, 0.49), 0.0085, "gun", seg=5)
            return -long
        k.box((0.046, 0.2, 0.055), (x, -0.37, 0.715), "plank_d", bevel=0.01)                             # handguard
        k.cyl(0.011, 0.13, (x, -0.47, 0.715), "gun", axis="-y", seg=8)                                   # barrel
        k.cyl(0.0085, 0.2, (x, -0.28, 0.76), "gun", axis="-y", seg=6)                                    # gas tube
        k.cyl(0.016, 0.04, (x, -long + 0.0, 0.715), "steel_d", axis="-y", seg=8)                         # muzzle brake
        k.box((0.01, 0.012, 0.03), (x, -long + 0.06, 0.745), "gun")                                      # front sight post
        k.box((0.02, 0.03, 0.012), (x, -0.22, 0.756), "gun")                                             # rear sight
        mag(k, x, -0.21, 0.645)
        k.box((0.008, 0.01, 0.4), (x + 0.025, 0.0, 0.62), "cloth_black", rot=(90, 0, 0), bevel=0.002)    # sling
        return -long
    if kind in ("rpg", "manpads"):
        tube_r = 0.05 if kind == "rpg" else 0.06
        ln = 0.85 if kind == "rpg" else 1.05
        z = 0.8 if kind == "rpg" else 0.82
        k.cyl(tube_r, ln, (0.1, 0.35, z), "olive", axis="-y", seg=12)
        for yy in (0.28, 0.0, -0.3):
            k.cyl(tube_r * 1.06, 0.025, (0.1, yy, z), "black", axis="-y", seg=12)                         # bands
        k.box((0.05, 0.14, 0.05), (0.1, -0.1, z - 0.07), "gun", bevel=0.01)                              # grip housing
        k.box((0.028, 0.04, 0.08), (0.1, -0.06, z - 0.12), "black", bevel=0.006, rot=(-12, 0, 0))        # grip
        k.box((0.03, 0.12, 0.028), (0.1, -0.2, z + 0.06), "steel_d", bevel=0.005)                        # sight
        k.box((0.012, 0.014, 0.05), (0.1, -0.15, z + 0.085), "steel_d")
        if kind == "rpg":
            k.cyl(0.075, 0.18, (0.1, -0.5, z), "gun", axis="-y", seg=12, r2=0.03)                         # warhead
            k.sphere(0.03, (0.1, -0.68, z), "gun", seg=8, rings=4, scale=(1, 1.3, 1))                     # its nose
            k.cyl(0.06, 0.14, (0.1, 0.38, z), "gun", axis="y", seg=12, r2=0.095)                          # blast cone
            return -0.62
        k.cyl(0.064, 0.05, (0.1, 0.4, z), "gun", axis="y", seg=12)
        k.cyl(0.07, 0.12, (0.1, -0.66, z), "black", axis="-y", seg=12, r2=0.05)                           # seeker cap
        k.box((0.07, 0.2, 0.14), (0.1, -0.22, z - 0.12), "steel_d", bevel=0.012)                          # gripstock and battery
        k.cyl(0.02, 0.1, (0.1, -0.3, z - 0.2), "steel", seg=8)
        return -0.72
    if kind == "mortar":
        along(k, (x, -0.12, 0.62), (x, -0.33, 1.0), 0.05, "gun", seg=10, r2=0.042)
        k.sphere(0.055, (x, -0.115, 0.605), "gun", seg=8, rings=5)                                        # breech
        k.box((0.26, 0.26, 0.03), (x, -0.08, 0.04), "plate", bevel=0.008)                                 # baseplate
        k.cyl(0.04, 0.46, (x, -0.12, 0.05), "gun", axis="z", seg=8, r2=0.02)
        for s in (-1, 1):
            along(k, (x, -0.27, 0.84), (x + s * 0.1, -0.4, 0.05), 0.011, "gun", seg=5)                    # bipod
        k.box((0.04, 0.04, 0.05), (x + 0.045, -0.22, 0.84), "steel_d")                                    # sight
        return -0.36
    if kind == "pistol":
        k.box((0.034, 0.12, 0.04), (0.09, -0.3, 0.755), "gun", bevel=0.006)
        k.box((0.03, 0.04, 0.07), (0.09, -0.26, 0.7), "plank_d", bevel=0.006, rot=(-14, 0, 0))
        k.cyl(0.008, 0.06, (0.09, -0.36, 0.755), "gun", axis="-y", seg=6)
        return -0.42
    if kind == "controller":
        k.box((0.28, 0.12, 0.05), (0.0, -0.3, 0.66), "cloth_black", bevel=0.01)                           # transmitter
        k.box((0.1, 0.06, 0.018), (0.0, -0.31, 0.69), "glass", bevel=0.003)                               # its screen
        for s in (-1, 1):
            k.cyl(0.012, 0.04, (s * 0.1, -0.3, 0.68), "black", seg=6)                                     # sticks
            k.sphere(0.016, (s * 0.1, -0.3, 0.725), "red", seg=6, rings=4)
            k.cyl(0.006, 0.16, (s * 0.12, -0.28, 0.7), "black", seg=4)                                    # antennas
        k.box((0.04, 0.04, 0.26), (0.09, -0.32, 0.8), "black")
        return -0.45
    k.cyl(0.015, 0.4, (0.1, -0.24, 0.55), "plank_d", seg=8)                                              # tool
    k.box((0.16, 0.05, 0.07), (0.1, -0.24, 0.93), "steel", bevel=0.01)
    return -0.4
