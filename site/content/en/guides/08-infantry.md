---
title: Infantry
summary: Troopers and specialists, stealth, cover, garrisons, storming, capture and field works.
---
## Why infantry

Infantry is cheap, hard to spot and fine against buildings and light vehicles. Armored tanks shrug off their small arms, so you pair them with anti-tank troops and artillery cover.

## The roster

| Unit | Role |
|---|---|
| {{unit:trooper}} (T1) | Armored assault bot. Cheap plasma gun, range 15. Binoculars range 140 |
| {{unit:at_trooper}} (T2) | Guided anti-tank missile, range 95, 300 damage. Six rounds, spent rounds come back one a minute for mass. Best fired from cover or a building |
| {{unit:sniper_trooper}} (T2) | Long rifle, range 110. Slow, accurate shots. Picks off infantry in buildings without harming the building |
| {{unit:sam_trooper}} (T2) | Homing anti-air missile, range 80, aircraft only |
| {{unit:drone_operator}} (T3) | Flies a recon quadcopter ahead of it, up to 110 away. A lost drone is replaced after 40 s. Pistol only |
| {{unit:strike_operator}} (T3) | Flies a kamikaze quadcopter with the strength of an anti-tank missile. A new drone is ready 40 s after the last. Pistol only |

The operators are weak in a straight fight. Keep them behind the line.

## Stealth and spotting

Infantry has stealth 3 and never shows on radar. They are only seen by sight, and only after a spotting delay: 5 seconds standing, 0.5 seconds moving. A still squad can wait in the open and ambush a column. A moving squad is easy to miss. Read the [scouting guide](03-scouting-and-radar.html) for the details.

## Cover-seeking

Idle or fighting infantry look for cover within about 10 units of where you sent them, against the nearest known armed enemy up to 100 away. They go behind trees, rocks, wrecks, sandbags and trenches by themselves. Give a move order to a spot with cover behind it, and they will use it. See the [armor and damage guide](05-armor-and-damage.html) for how cover works.

## Garrisons

Infantry can occupy buildings that hold a garrison: many map buildings, field bunkers and watch towers. Right-click a building, or use **L** and click it. Hover a building to see how many slots are taken.

- They fire from the roof.
- Their sight and binocular range are 1.3 times longer.
- They take only a small share of hits on the building (0.04 of every hit, with their armor applied).
- If the building is destroyed, they are thrown out and lose 40% of their hit points.

Enemy infantry that you order into a held building **storm** it. At the door both sides trade damage, and the defenders deal 1.25 times their normal assault damage. When nobody is left inside, the attackers walk in.

A {{unit:sniper_trooper}} can shoot garrisons from far away without damaging the building. Artillery and tanks destroy the building and eject them.

You can also occupy buildings with a drag: unload a transport over a circle and the infantry go into free buildings in it. See the [transports guide](07-transports-and-navy.html).

## Capture

The lobby option **Infantry capture buildings** is on by default. Infantry take over enemy and neutral buildings they stand near, while no armed enemy unit stands near the building. They do not need an order, and can also be ordered to capture. Factories, houses, field bunkers and field works are not captured: those are stormed or entered. Infantry in garrisoned buildings and trenches also hold control points. See the [control points guide](10-control-points.html).

## Field works

Engineer Mk2 and Mk3 build fortifications.

- {{unit:sandbags}}: a wall that takes half the damage of any shot flying through it. Units can cross it. Infantry of every side take cover behind it.
- {{unit:trench}}: the ground is dug out and stays dug even if the trench is destroyed. Infantry in it take only part of every hit and blast.
- {{unit:field_bunker}}: concrete bunker for up to 4 infantry. They fire from it and take only a small share of the hits.
- {{unit:watch_tower}}: a tall lookout for 2 infantry. They see and use their binoculars 1.6 times as far, over trees and low hills.

For sandbags and trenches, draw a line of any shape with the right mouse button, or drag a straight one. They cost very little mass.

{{demo:fieldworks-line}}

Field works are cover for every side. An enemy squad uses your trenches if it gets there first.

### Dig in

The lobby option **Infantry dig in** (off by default) gives infantry a shovel button. They stop and dig a trench piece in the cell they stand in, for free. Several men in one cell dig faster. Shift queues it after their other orders.

## Using infantry

- Use binoculars scouts and snipers behind trenches to hold a line cheaply.
- Keep an {{unit:at_trooper}} in a building. The rest of its job is waiting.
- Keep SAM Troopers with your army. They are cheap anti-air.
- Do not put a squad in the open against a gunship or artillery.
