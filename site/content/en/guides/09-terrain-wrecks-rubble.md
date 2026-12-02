---
title: Terrain, wrecks and rubble
summary: Craters, terraforming, wrecks, ruins, rubble mounds, reclaim, revive, trees and rocks.
---
## Craters

Shells dig craters where they hit the ground. The deeper the damage, the deeper the crater, within a limit (never more than 2 below the original ground). Small hits under 35 damage leave nothing. Craters are real terrain. They change where tanks can drive and what hides behind what. This is a rule switch and is on in the default data.

## Terraforming
 {#terraforming badge=off}
Engineers can reshape the ground. In the default data **terraforming is off**. The host can switch it on in a preset (see the [modding guide](12-modding-and-maps.html)). When it is on:

- Select an engineer and press the **Terraform** button.
- Drag a circle on the map to level it to the height at its centre.
- Turn the mouse wheel before the drag to raise or lower the ground instead. The wheel changes the amount, and 0 means level.
- Terraforming costs energy and build power, and is limited to 12 above or below the original ground.

{{demo:terraform}}

Use it to dig a firing position, flatten a base site, or build a ridge to block sight. The AI does not terraform.

## Wrecks

A destroyed unit leaves a wreck (if the rule is on, which it is by default). It holds a share of the unit's value, which you get back by reclaiming it. Wrecks stay until reclaimed or shot to pieces. Weapons never remove them by themselves, but they can be shot: a unit's wreck has twice the unit's hit points.

Wrecks are cover and they block sight. Blasts and shots shove them around. With the lobby option **Rubble blocks paths** (on by default), wrecks, building ruins and big pieces of debris stand in the way of land units, which drive round them. You can still build on them.

## Reclaim

Reclaiming turns wrecks, debris, trees and rocks into mass and energy. It also takes standing buildings apart.

- {{key:E}}: click a wreck, tree, rock or building, or drag a circle to collect everything inside.
- Right-click a wreck with an engineer or scavenger does the same.
- In the FAF layout the key is {{key:Q}}.

{{demo:reclaim-area}}

You can reclaim an enemy building. Clear a road choked by wrecks this way. Mass gets paid into your storage as you go. The [economy guide](02-economy.html) covers why this matters.

## Revive

The {{unit:scavenger}} cannot build, but it can reclaim, and it can **revive** wrecks as working units for your side.

- {{key:J}}: click a wreck, or drag a circle to bring back everything inside.
- A unit whose wreck has just been revived cannot be revived again for 60 seconds.

Revived units are yours, whoever's they were. Assist works for scavengers too: they help with revives and reclaim.

{{demo:revive-area}}

> After a big fight, send scavengers to the middle of the field. The dead are the cheapest army you can get.

## Debris

Buildings hit hard or destroyed shed debris, pieces of wreck lying around them. A single hit of at least 8% of the building's hit points drops some. A destroyed building drops most of what is left, in up to 14 pieces. Debris is reclaimable like wrecks. Big pieces block sight. Falling pieces hurt what they land on.

## Ruins and mounds

A destroyed building leaves a ruin. A ruin can be shot down. It is not removed: it breaks down into a **low mound** of rubble.

- Land units drive over the mound.
- It blocks sight like a hill.
- Craters never dig it away.
- Big reclaimable pieces lie on it, and loose debris flies off.

So a heavily shelled town becomes a field of mounds and craters. Blasts can still shove the loose pieces.

## Trees and rocks

Trees and rocks are reclaimable features on the map. They never block movement or shots. They block sight, and they give cover when a shot flies through them (rocks the most). A big enough hit fells a tree or shatters a rock. A felled tree is lower, gives less cover and no longer blocks sight. Weapons never remove them. Only reclaiming does.

Trees give mostly energy. Rocks give mass: a Stone 6, a Rock 15 and a Boulder 40.
