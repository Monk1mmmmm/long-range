---
title: Armor and damage
summary: How damage types, armor classes, hit angle, splash and cover decide a fight.
---
## Damage type against armor class

Every weapon has a damage type: Normal, Autocannon, AP, Explosive or SmallArms. Every unit has an armor class. The damage you deal is multiplied by a value from a table. The full table is on the [Mechanics page](../mechanics.html). The ideas that matter:

- **AP** (gauss cannons, anti-tank missiles) does full damage to every armored class. Use it against tanks.
- **SmallArms** (rifles, plasma guns, machine guns, the Trooper) does only 0.1 to armored tanks. It does not hurt tanks. It is fine against infantry, buildings (0.6) and aircraft.
- **Autocannon** does 0.66 to light tanks and 0.33 to medium tanks.
- **Explosive** (mortars, howitzers, bombs) does full damage to light tanks and 0.8 to medium tanks. It is poor against aircraft (0.5) and very good against civilians (1.5).
- **Normal** does half to light tanks and a fifth to medium tanks.

A {{unit:hmg_turret}} bounces off armor. A {{unit:crony}} shrugs off a squad of {{unit:trooper}}s. A {{unit:robin}} kills most tanks with one hit (900 AP). A {{unit:bastion}} and a {{unit:apc_heavy}} have medium tank armor.

Use the right tool:

| Target | Good | Poor |
|---|---|---|
| Infantry | {{unit:hmg_turret}}, {{unit:gunship}}, mortars | tank cannons |
| Tanks | gauss guns, {{unit:robin}}, {{unit:at_trooper}} | rifles, machine guns |
| Buildings | artillery, bombers | rifles |
| Aircraft | dedicated anti-air | most ground guns |

## Armor angle

Armored units take less damage from the front and more from behind. The factors in the data:

- Front: 0.6
- Side: 1.0
- Rear: 1.5

The angle blends smoothly. The steeper the shell falls, the less the angle counts. Straight down it is 1. This is why you flank, and why you keep your tanks' fronts toward the enemy.

{{demo:armor-angle}}

Only units in the `armored` category are affected. Infantry and buildings are not.

## Splash

A shell with a blast radius deals its full damage to the unit it hits. Nearby units take a share that fades to nothing at the edge of the blast.

- Direct-fire guns: 0.4 of damage as splash, unless the weapon has its own.
- Artillery, bombs and missiles: all of it.
- Armored units take only 0.5 of any splash.

So armor protects against nearby blasts, while a squad of infantry bunched together is the perfect artillery target. Spread them with a right-drag line.

Friendly fire is on: shells and blasts hurt your own and allied units as well. Do not shell an area your own troops stand in, and keep tanks out of the blast of your artillery's targets.

## Cover

A shot that passes through a tree, rock or wreck loses part of its damage to it. The share is that object's cover value. Pines give 0.3, broadleaf trees 0.35, bushes 0.15 and rocks 0.65. A wreck gives 0.5. Cover is never used up, so it keeps absorbing.

Sandbags (cover 0.5) and trenches (0.6) work the same way for infantry. See the [infantry guide](08-infantry.html).

Guns try to aim round cover. Cover that stands right next to the shooter does not count, so units can fire out from behind their own wreck.

## Line of fire

A direct-fire gun fires only if the shell's real arc reaches the target before it hits ground, water, a building, a friendly unit or heavy cover. A blocked ground unit steps aside to find a clear shot. In a crowd, tanks may stand idle because friendly units are in the way. Spread your army out.

## Reactive armor

The {{unit:bastion}} and the {{unit:apc_heavy3}} have explosive reactive armor. Their first four missile hits lose three quarters of their damage. A full repair replaces the tiles. Missiles, such as the AT Trooper's and the Robin's, are what they are built to survive. To kill one, use gauss guns and artillery, or hit it with a lot of missiles in a row.

## Other armor notes

- The {{unit:commander}} has its own class. It takes 0.5 from Normal and SmallArms and 0.6 from Explosive. The gauss and missile AP damage is full.
- Structures take 0.6 from SmallArms and 1.0 from AP and Explosive.
