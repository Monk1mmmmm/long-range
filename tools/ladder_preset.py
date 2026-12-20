#!/usr/bin/env python3
"""Turns the no-ladder data (the "NoLadder" preset, Mk1-3 mass pumps) into the pump ladder data.

The built-in data (assets/data) has the ladder since 0.22.1; the NoLadder preset keeps the old pumps. The one Mass Pump
climbs a ladder of levels by itself (rules.pump_ladder, `eco.ladder` on the unit): all of a player's pumps run at the
highest level the spare energy pays for and drop a level when the energy goes (sim/systems.rs `pump_levels`).
This script is for trying other numbers: python3 tools/ladder_preset.py [mass,mass,... [out folder name under presets]]
writes presets/<name> (default "PumpLadder", then play it with LR_PRESET) from the NoLadder preset. To change the built-in
data, edit assets/data by hand (keep its formatting) and keep the NoLadder preset as it is.
"""Writes the "PumpLadder" data preset (assets/data/presets/PumpLadder) from the built-in data.

Alternate mass pump system: no Mk2 / Mk3 upgrades. The one Mass Pump climbs a ladder of levels by itself
(rules.pump_ladder, `eco.ladder` on the unit): all of a player's pumps run at the highest level the spare
energy pays for and drop a level when the energy goes (sim/systems.rs `pump_levels`).
Run it again after the built-in data changes: python3 tools/ladder_preset.py [mass,mass,... [preset name]]  (the optional arguments are for trying other numbers)
"""
import json
import pathlib
import shutil
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent / "assets" / "data"
SRC = ROOT / "presets" / "NoLadder"
OUT = ROOT / "presets" / (sys.argv[2] if len(sys.argv) > 2 else "PumpLadder")

# Energy upkeep per pump of each level (the friend's progression: x4 per level after the first, x5 at the start).
ENERGY = [5, 20, 80, 320, 1280, 5120]
# Mass per second of one pump at each level (cumulative): the friend's +1, +2, +3... read as steps, so 1, 3, 6, 10, 15, 21.
# Tried against the AI matches (turtle vs simple, 2 seeds, mass income of the turtle at 5 / 10 / 15 min), the old
# Mk1/Mk2/Mk3 pumps gave +39/85/111 and +27/57/85; these give +28/79/94 and +29/57/109 (the old economy, as asked), while the
# plain +1..+6 gave only +16/36/59 and +16/33/53 (about half), and 2, 6, 12, 20, 30, 42 gave +55/145/205 (2-3x).
MASS = [1, 3, 6, 10, 15, 21]
SHARE = 0.75


def ladder():
    mass = [float(x) for x in sys.argv[1].split(",")] if len(sys.argv) > 1 else MASS
    assert len(mass) == len(ENERGY)
    return [[m, e] for m, e in zip(mass, ENERGY)]


def rules():
    r = json.loads((SRC / "rules.json").read_text(encoding="utf-8"))
    r["pump_ladder"] = ladder()
    r["pump_ladder_share"] = SHARE
    r["_comment_pump_ladder"] = (
        "Mass pumps with eco.ladder have levels: [mass per second, energy upkeep] of one pump at level 1, 2, 3... "
        "All of a player's pumps run at the highest level that pump_ladder_share of the spare energy (income minus other "
        "upkeep) pays for, as many as the rest buys one level higher; they drop by themselves when energy is lost.")
    r["_comment_preset"] = "Made by tools/ladder_preset.py from the NoLadder preset."
    return r


def faction(f):
    ids = {u["id"] for u in f["units"]}
    if "pump" not in ids or "pump2" not in ids:
        return f
    lad = ladder()
    f["units"] = [u for u in f["units"] if u["id"] not in ("pump2", "pump3")]
    for u in f["units"]:
        if u["id"] == "pump":
            u["desc"] = "Extracts mass from a deposit. Rises through levels by itself as the energy allows."
            u["eco"] = {"mass": lad[0][0], "upkeep": lad[0][1], "ladder": True}
            u.pop("upgrade", None)
            u["build"]["tier"] = 1
    return f


def write(path, obj):
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(obj, indent=1, ensure_ascii=False) + "\n"
    path.write_bytes(text.replace("\n", "\r\n").encode("utf-8"))


def main():
    if OUT.exists():
        shutil.rmtree(OUT)
    write(OUT / "rules.json", rules())
    for fp in sorted((SRC / "factions").glob("*.json")):
        write(OUT / "factions" / fp.name, faction(json.loads(fp.read_text(encoding="utf-8"))))
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
