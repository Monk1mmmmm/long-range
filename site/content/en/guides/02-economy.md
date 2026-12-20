---
title: Economy
summary: Mass and energy flow, pumps, storage, reclaim, assisting and what to do when energy runs short.
---
## Flow, not stockpile

Long Range uses a flow economy. Mass and energy come in every second and everything you build or run takes some of it. If you cannot pay for everything, everything slows down together. Nothing is simply refused.

You start with 650 mass and 4000 energy. Costs are shown on each build button as mass and energy, plus build time.

## Mass

Mass comes from deposits on the map. Build a {{unit:pump}} on a deposit to extract from it.

The pump climbs a six-level ladder by itself; there is nothing to upgrade. All of your pumps run at the highest level that about three quarters of your spare energy (income minus other upkeep) pays for, and a few of them one level higher with what is left. Level by level, one pump gives mass 1 / 3 / 6 / 10 / 15 / 21 per second and costs energy 5 / 20 / 80 / 320 / 1280 / 5120. Lose energy and the pumps drop a level by themselves. Spare energy is therefore worth more than new deposits; the selection panel shows the current level.

The game data preset **NoLadder** brings back the old Mk1-3 pumps ({{unit:pump2}} and {{unit:pump3}} built or upgraded with {{key:U}}).

To place pumps in bulk, select an engineer, pick a pump from the build menu and drag a circle on the map: every deposit inside gets a pump queued.

{{demo:pump-area}}

## Energy

- {{unit:windmill}}: +20 energy, cheap.
- {{unit:power_plant}}: +120 energy. It explodes when destroyed.
- {{unit:solar}}: +400 energy, tier 3.

Upkeep is paid by pumps and radars. A radar tower costs 15 energy to run, the larger ones much more.

## Energy stall

When your energy income does not cover construction plus upkeep, every job slows by the same share. Pumps produce less. Radars switch off when power falls below half. This is a stall.

Fix a stall in this order:

1. Build more generators.
2. Press {{key:Tab}} to pause things you can spare. Paused builders and factories stop working, and paused pumps and radars cost no energy at all.
3. Resume with Tab again.

> Pausing a few big builders can let the rest of your base finish in seconds instead of everything crawling.

## Storage

- {{unit:energy_storage}}: stores 5000 energy. It explodes violently, so keep it away from factories.
- {{unit:mass_storage}}: stores 500 mass.

Factories and engineers also hold a little mass. Build storage if you keep hitting the cap.

## Reclaim is income

Wrecks of dead units, ruins and debris of buildings, trees and rocks all hold mass or energy. Reclaiming them pays it into your storage. Press {{key:E}} and click a wreck, or drag a circle to take everything in it. Right-clicking a wreck with an engineer also reclaims it.

{{demo:reclaim-area}}

Notes:

- Trees give mostly energy, rocks give mass. Energy from features is reclaimed 5 times faster than mass.
- You can reclaim an enemy building by clicking it with E, and your own to get resources back.
- The {{unit:scavenger}} cannot build but reclaims and revives. See the [terrain and wrecks guide](09-terrain-wrecks-rubble.html).

## Build power and assisting

Every builder has a build rate. The numbers from the data files:

| Builder | Build rate |
|---|---|
| {{unit:engineer}} | 5 |
| {{unit:commander}} | 10 |
| {{unit:engineer2}} | 10 |
| {{unit:engineer3}} | 15 |
| {{unit:land_factory}} / Mk2 / Mk3 | 20 / 40 / 60 |

Build power adds up. Right-click a friendly factory, building or unit with a builder to assist it. A big project with six engineers on it finishes six times as fast, as long as you can pay for it.

An {{unit:eng_station}} is an immobile builder with a radius of 14. It assists every construction, upgrade and repair in range by itself. Put a few next to your factories and you can stop assisting by hand.

{{demo:assist}}

## Habits that pay off

- Queue builds with Shift so engineers never idle.
- Build a row of windmills by dragging. Hold Ctrl for a filled block.
- Spend your mass. Floating storage is wasted.
- Guard your pumps. Raiders go for them first.
