---
title: Modding and maps
summary: Edit rules and units as JSON, share presets through the lobby, replace sounds, and make maps with the editor.
---
## What is data

Almost everything in Long Range is a JSON file under `assets/data`. Nothing about units or rules is fixed in the program.

- `assets/data/rules.json`: gravity, start resources, wreck and reclaim rates, radar fade, craters, terraforming, control point values, the armor table, colours and the rule switches (terraforming, craters, wrecks, counter-battery and more).
- `assets/data/factions/*.json`: one file per faction, with all its units and buildings.
- Maps: `assets/maps/<name>/`.

Back up the game folder before editing, or better, use a preset.

## Presets

Open **Game data presets** in the main menu. A preset is a named copy of all the game data in `assets/data/presets/<name>/`. You can create one from the built-in data or as a copy of another preset, and edit it in two ways:

- **Form view**: checkboxes, number fields and lists, with a tooltip on every setting.
- **JSON view**: the raw JSON, including model files and turret bones.

**Check and save** tests the data the way the game loads it, and only saves if it is sound.

The host picks a preset under **Game data** in the lobby. The other players receive it when the game starts and keep it as a preset, so nobody has to copy files. The game ships with two presets: **Relaxed** and **NoLadder** (the old Mass Pump Mk1-3 upgrades; in the normal game the pumps climb through six levels by themselves as spare energy allows, from +1 mass for 5 energy to +21 mass for 5120).

Presets you make are stored in your settings folder. They survive updates.

## Units and weapons

Each unit in a faction file has:

- stats: `hp`, `armor`, `cost` (mass, energy, time), `vision`, `tier`, `move`
- `built_by`: the build category. `build`: what it can construct, and up to which tier
- `weapons`: a list. A weapon has a `kind` (`direct`, `arc`, `high_arc`, `missile` or `bomb`), `damage`, `damage_type`, `range`, `min_range`, `reload`, `spread`, turret speeds, `aim_time`, `hold` and salvo settings
- `model`: a `.glb` file with optional textures, or a list of coloured `boxes`
- `icon`: a shape and glyphs. Every unit needs a unique icon.

Set `"playable": true` in a new faction file to make it selectable in the lobby. Change a unit's `tier` to move it to another factory level.

Text from the data keeps its English in the data. If you rename a unit in a preset, your name is shown as written.

## Rules worth changing

Some switches that make for different games:

- terraforming on or off
- craters on or off
- wrecks on or off
- sight blocked by hills, or by trees, rocks and wrecks
- radar blocked by hills
- counter-battery on or off
- `cp_start_points`, `cp_bleed` and the other control point values
- armor table values and armor angle factors

The lobby lists the switches that are off, so players can see them.

## Sounds

Sounds are synthesised. To replace one, put `<name>.wav` or `<name>.ogg` in `assets/sounds/`. Weapon sounds are cannon, mg, artillery, missile, bomb, blast and death. Interface sounds are select_tank, select_vehicle, select_infantry, select_air, select_radar, select_building, select_engineer, select_commander and ack.

## Maps

A map is a folder in `assets/maps/<name>/` with:

- `map.json`: deposits, start positions, pre-placed neutral and hostile buildings and units, control points, and the water level.
- `height.png`: a 16-bit greyscale heightmap.

Maps can be rectangular. The lobby lists every map in the folder, and its number of start positions sets the number of player slots. A map the other players lack is sent by the host when the game starts and kept.

## The map editor

Start it from **Map editor** in the main menu, or run `longrange --editor`. The game restarts itself into the editor. With it you can:

- Raise, lower, smooth and flatten the terrain, and set the water level.
- Make lakes.
- Scatter forests and rock fields.
- Paint ground and roads.
- Place deposits, start positions, control points, and buildings or units for the neutral or hostile side.
- Save with the **Save** button.

Start positions are placed with the **Start** tool. A map has 2 to 10. Pick the next number to add one. A map with no control points of its own gets them placed automatically in the control points mode, and the editor can place them for you with **Auto place**.

The editor can also write a generated map with towns, without opening a window:

```
longrange --editor --generate NAME CELLS SEED [PLAYERS]
```

Neutral units are never auto-targeted. Hostile buildings only hold their position and have no AI.

## Tips

- Test a change in a skirmish against an AI before you play it with friends.
- If you break something, delete the preset and make a new copy from the built-in data.
- Share a preset by hosting. The others get the data in the lobby.
