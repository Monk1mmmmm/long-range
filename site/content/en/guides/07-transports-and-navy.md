---
title: Transports and navy
summary: Carriers, aircraft, ferry routes, airdrops and factory lifts, plus the Naval Yard and ships.
---
## Land carriers

Armored carriers move infantry and light vehicles at speed, and protect them on the way.

- {{unit:apc}} (Tavria, T1): carries four land units. Fast and cheap. Proof against rifles and machine guns, not much more. Unarmed.
- {{unit:apc_amph}} (Slavuta, T2): carries six. It is amphibious: it floats across rivers and lakes of any depth at full speed.
- {{unit:apc_heavy}} (Zaporozhets, T2): carries eight under thick armor, with a roof machine gun. Slow.
- {{unit:apc_heavy3}} (Hetman, T3): carries ten, with reactive armor and twin roof machine guns.

Use an amphibious carrier to put infantry on the far side of a river, away from the bridges.

## Loading and unloading

- {{key:L}}: load. Click a unit, or drag a circle to pick up everything inside.
- {{key:K}}: unload. Click a spot, or drag a circle. The cargo is set down spread over it.
- Right-click a transport with units selected to board it.
- Infantry can also board a building: press **L** and click it, or right-click it. Dragging a circle with **L** makes them occupy and storm every building inside.

Transports have a limited number of slots, and not every unit fits every transport. Hover a transport to see how many slots are taken. Orders you queued behind boarding are carried out after the unit is set down.

{{demo:load-unload}}

Dragging a circle with **K** also sends infantry into free buildings inside it.

## Ferry routes

A ferry route is a loop between a pick-up beacon and a drop point. Select the transports, press {{key:F}}, click where cargo should be set down, and Shift-click more points. Then select the units to carry, press {{key:F}} and click the beacon: they wait there, the transports load them and carry them across, again and again. The units go on with their next orders when they land.

{{demo:ferry}}

This is the way to feed a front line over a river, without micromanaging each trip.

### Ferry points

A beacon works like SupCom's ferry point:

- More transports join a route: right-click its beacon, or a transport already flying it. They copy the route and split the trips.
- A factory can rally onto a beacon: select it and right-click the beacon. Everything it builds goes to the beacon and is ferried across; **Shift**-click further points to give the units somewhere to go after landing. Transports the factory builds join the route themselves, so queuing a few Storks at an air factory rallied to the beacon grows the ferry.

{{demo:ferry-point}}

Pair it with repeat production: a factory on repeat, rallied to a beacon, delivers a steady stream across the river.

## Air transports

- {{unit:air_transport}} (Stork, T2): carries eight land units over cliffs and water. Unarmed. Stealth 1.
- {{unit:fast_transport}} (Swift, T3): twice as fast, and it never stops. Stealth 1.

### Airdrops

Order {{key:K}} over a spot, or a dragged circle, with a Swift. It flies straight through without landing. The cargo falls spread over the area and lands 2 to 3 seconds later. Units are helpless while falling. A dragged circle also sends infantry into free buildings inside it. Loading works the same way in reverse: the Swift scoops up units it flies over.

Drop where the enemy has no anti-air. Stealth 1 means only T2 or better radar sees it coming.

### Factory lifts

Set a rally point on a factory (select it and right-click the map). Then order a transport to **assist** the factory (right-click the factory). The transport:

1. Loads what comes out of the factory, waiting if a fitting unit is in production.
2. Flies the rally route.
3. Sets down at the last move point before any patrol, and comes back for more.

Units arrive at the front in groups. It works over cliffs and rivers.

## Naval Yard and ships

The {{unit:naval_factory}} (T2) must be built on a shore: half on land and half over deep water, however steep the bank. It faces the water, and ships leave on that side. It is expensive.

It builds tier 2 warships:

- {{unit:patrol_boat}}: twin heavy machine guns, fires at ground and air. Fast, lightly armored.
- {{unit:gunboat}}: 30 mm autocannon (range 90), with its own radar of range 120. Well armored.

Ships sail only on deep water. Shallows and land are closed to them. Plan the yard's position so deep water leads to where you want to fight.

> Check the map for deep water before you build the yard. Ships cannot leave it.

## Tips

- Escort transports. They die to any anti-air.
- Amphibious carriers do not stop for rivers, which makes them good for surprise landings.
- Keep a spare transport near your factory.
