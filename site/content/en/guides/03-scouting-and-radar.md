---
title: Scouting and radar
summary: Why you need eyes before guns, and how vision, radar, stealth and jammers decide who shoots first.
---
## Guns out-range sight

A {{unit:crony}} has a 200 damage gun with range 80 and sight of 30. A {{unit:bohdana}} fires out to 300. No unit sees as far as it can shoot. Weapons only engage targets that your team sees or that sit on your radar. So someone has to look for them.

Short vision is the main reason Long Range plays differently from other RTS games. Shooting is easy. Finding the target is the game.

## Ways to see

| Source | What it gives |
|---|---|
| {{unit:buggy}} | Land scout, vision 45, fast and fragile |
| {{unit:dragoon}} | Fast armored recon, vision 45 |
| {{unit:air_scout}} (Kestrel) | Vision 60, flies, unarmed |
| Infantry binoculars | A narrow cone with range 140 that scans, locks and tracks |
| {{unit:recon_drone}} | Flies far ahead of its operator and locks its camera on enemies |
| {{unit:watch_tower}} | Infantry inside see and use binoculars 1.6 times as far |

Anything closer than 6 units to one of your units is seen regardless of the rules below.

### Blocked sight

Hills block sight. So do trees, rocks, wrecks and standing buildings. High ground and tall towers see over low ground.

### Spotting delay

Infantry are not seen at once. A {{unit:trooper}} counts as seen only after 5 seconds in view while standing still, or 0.5 seconds while moving. Drones follow the same rule. Plan for it: moving infantry are far harder to pick out than infantry that stand and shoot.

{{demo:spotting}}

## Radar

Radar shows contacts out to its range, even through trees and buildings, but it needs a clear line over the terrain. Hills block radar. Build radar towers on high ground.

| Radar | Unstealthed | Stealth 1 | Stealth 2 |
|---|---|---|---|
| {{unit:radar_tower}} | 160 | none | none |
| {{unit:radar_tower2}} | 250 | 160 | none |
| {{unit:radar_tower3}} | 360 | 250 | 150 |

Mobile versions exist: {{unit:radar_car}} (120), {{unit:radar_car2}} (180) and {{unit:radar_car3}} (260). Radar needs energy. If your power falls below half, radars cut out.

{{demo:radar-los}}

### Stealth

Units have a stealth level. A radar must be at least as good as the stealth level to see it.

- Stealth 1: T2 aircraft such as the {{unit:fighter_bomber}}, {{unit:gunship}} and {{unit:air_transport}}, and the {{unit:fast_transport}}. Only T2 or better radar finds them.
- Stealth 2: T3 aircraft such as the {{unit:interceptor3}}. Only T3 radar finds them.
- Infantry never show on radar. You find them by sight.

A radar blip is not a perfect picture. Blips fade after about 10 seconds if the radar loses the contact.

## Ghosts

Enemy buildings you have seen stay on the map as ghosts, dimmed, until you look at the spot again. Right-click a ghost to shell it with ground fire. Artillery can kill buildings you saw once but cannot see now. Buildings destroyed out of sight may still show as ghosts until you look again.

## Jammers, decoys and satellites

- The {{unit:radar_tower2}} jams enemy drones within 45. They fall after 2.5 seconds.
- The {{unit:radar_tower3}} jams within 70 in 1 second, and puts out four false radar echoes ({{unit:decoy}}) that wander near it. Enemy radar sees units there. Guns shoot at them. Nothing is there.
- The {{unit:satellite_uplink}} shows every enemy unit on radar wherever it is, and shows the area round enemy commanders. Infantry still hide. It costs enormous amounts to build and run.

## Counter-battery

While a mortar or howitzer shell is in flight inside an enemy's radar range, the gun that fired it shows up on that radar. Big guns can be found and shelled back. See the [artillery guide](04-artillery.html) and the [command reference](../commands.html#counter-battery).

## Tips

- Scout before you shell. Wasted artillery fire is the commonest early mistake.
- A cheap radar tower on a hill is worth more than another tank.
- Weather changes vision. Fog halves it, storms and blizzards cut it further, and radar is weakened a little in storms. In fog, radar works as ever.
- Kill the enemy scouts. A blind army loses.
