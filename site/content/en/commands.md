---
title: Commands
summary: Every order in the game, with its keys in both hotkey presets. **Default** is the game's own layout; **FAF keys** is the preset modelled on Forged Alliance Forever's "alternative" keymap (Esc menu → Hotkeys). Hold **Shift** with any order to queue it.
---
## Selecting {#select}
{{keys:Click, drag a box, double-click|}}

- **Click** a unit to select it, **drag a box** to select many. A box takes the army first; engineers and the commander only when no fighting unit is inside it.
- **Double-click** selects every unit of that type on screen. **Shift** adds to the selection.
- In the selection panel, click a unit type to keep only that type, **Shift**-click to drop it.
- {{key:Ctrl+A}} air, {{key:Ctrl+D}} land army, {{key:Ctrl+B}} engineers, {{key:Ctrl+X}} the whole army, {{key:Ctrl+C}} the army on screen, {{key:Ctrl+Z}} everything of the selected types, {{key:Ctrl+H}} factories on screen, {{key:Ctrl+Shift+D}} / {{key:Ctrl+Shift+A}} the nearest land / air factory.
- {{key:.}} next idle builder, {{key:,}} the commander, {{key:/}} the nearest mass pump of your lowest tier (to upgrade it next; {{key:Shift+/}} adds the next one).

## Control groups {#groups}
{{keys:Ctrl+0-9, 0-9|Ctrl+0-9, 0-9}}

{{key:Ctrl}} + a number stores the selection as a group, the number alone recalls it, and a double tap centres the camera on it. {{key:Shift}} + a number adds a group to the current selection.

## Move {#move order=move}
{{keys:Right-click|W, click}}

Right-click the ground to move there. What a right-click does depends on what is under the cursor: an enemy is attacked, a friendly unit is assisted, repaired or guarded, a wreck is reclaimed, a transport is boarded. The cursor shows which order you are about to give.

## Spread along a line {#line-spread order=move}
{{keys:Right-drag|Right-drag}}

Hold the right button and drag a line: the selected units spread out along it, each to its own spot. Hold {{key:Alt}} while dragging to make it an attack-move line. This is the fastest way to set up a firing line or a screen of scouts.

{{demo:line-spread}}

## Move in step {#move-in-step order=move}
{{keys:Ctrl+Right-click|Ctrl+Right-click}}

A normal move sends every unit at its own top speed, so fast units run ahead of the group. With {{key:Ctrl}} held, the selection moves in step, at the pace of its slowest unit, and arrives together.

{{demo:move-in-step}}

## Attack-move {#attack-move order=attack_move}
{{keys:A, click or drag a line|Alt+Right-click}}

Units move to the point but stop to fight every enemy they meet on the way, then carry on. Drag a line instead of clicking to spread them along it as they go.

{{demo:attack-move}}

## Attack {#attack order=attack_move}
{{keys:Right-click an enemy|R, click an enemy}}

Right-click an enemy unit or building to attack it. Guns only fire at what your team can see or has on radar, so a target must be spotted first.

## Patrol {#patrol order=patrol}
{{keys:P, click|Alt+W, click}}

The unit goes back and forth between where it is and the point, fighting what it meets. With **Shift** you can add more points to the route.

{{demo:patrol}}

## Ground fire {#ground-fire order=ground}
{{keys:G, click|R, click the ground}}

Fires at a spot on the ground instead of at a unit. Use it to hit what you cannot see: a remembered building (right-clicking a ghost does the same), a road the enemy uses, a gun line you know is behind a hill. The guns move into range if they have to, fire a few volleys and the order ends.

{{demo:ground-fire}}

## Shell an area {#area-shelling order=ground}
{{keys:G, drag a circle|R, drag a circle}}

Drag a circle instead of clicking. Each shell lands at a random point inside the circle, and a wider circle gets more volleys. This is how artillery works over ground you only know roughly: a radar contact, a treeline, a town. Bombers fly one run over the area.

{{demo:area-shelling}}

## Queue orders {#queue}
{{keys:Shift + any order|Shift + any order}}

With {{key:Shift}} held, an order goes after the ones the unit already has instead of replacing them. A selected unit shows its queue as a line through every stop. {{key:Ctrl+R}} shares the queued orders of the selection out among its units.

{{demo:queue}}

## Stop {#stop order=stop}
{{keys:S|Esc}}

Clears all orders. On a factory it also cancels the build queue, and it cancels upgrades. With the FAF keys, {{key:Esc}} first cancels a pending order and the menu moves to {{key:F10}}.

## Build {#build}
{{keys:Build menu, click|Z X C V G S D Y M}}

Select a builder, click a structure in the build menu, then click the map. Ways to place many at once:

- **Drag** for a row at any angle; hold {{key:Ctrl}} for a filled block.
- **Mass pumps:** drag a circle to queue a pump on every deposit inside it.
- **Sandbags and trenches:** draw a line of any shape with the right button.
- {{key:Shift}} keeps the building picked so you can place more.

With the FAF keys, hotbuild picks a building by class: {{key:Z}} builders and factories, {{key:X}} mass, {{key:C}} power, {{key:V}} radar and scouts, {{key:G}} direct fire, {{key:S}} artillery, {{key:D}} anti-air, {{key:Y}} missiles, {{key:M}} engineering station. Press the key again within a second to cycle to the next building of that class. On a selected factory the same keys queue units ({{key:Shift}} for five).

{{demo:build-row}}

{{demo:pump-area}}

{{demo:fieldworks-line}}

## Factories {#factories}
{{keys:Left-click queues, right-click removes|Left-click queues, right-click removes}}

In the factory menu, left-click queues a unit ({{key:Shift}} queues five), right-click removes one, and you can drag the queue strip to reorder it. {{key:R}} (FAF: {{key:`}}) switches repeat on, so the queue builds over and over. With a factory selected, right-click the map to set where new units go; {{key:Shift}} adds more rally orders, including attack-move and patrol. A transport told to assist a factory picks up what it builds and flies it along the rally route.

## Assist and repair {#assist order=assist}
{{keys:Right-click a friendly unit|I or T, click}}

Builders add their build power to whatever the target is doing: a factory's production, a building going up, an upgrade. Damaged targets are repaired. Engineering stations assist everything in their range on their own.

{{demo:assist}}

## Upgrade {#upgrade order=upgrade}
{{keys:U|O}}

Pumps, factories and radar towers upgrade in place to the next tier. Assist the upgrade with engineers to finish it sooner.

## Reclaim {#reclaim-area order=reclaim}
{{keys:E, click or drag a circle|Q, click or drag a circle}}

Click a wreck, tree, rock or building to take it apart for mass and energy, or drag a circle to collect every wreck, tree and rock inside. Clicking one of your own or an enemy's buildings takes it apart; the area order leaves buildings alone. Right-clicking a wreck reclaims it too.

{{demo:reclaim-area}}

## Revive {#revive-area order=revive}
{{keys:J, click or drag a circle|J, click or drag a circle}}

Scavengers rebuild wrecks as working units of your side. Click one wreck or drag a circle over many. A revived unit's wreck cannot be revived again for a while.

{{demo:revive-area}}

## Capture {#capture order=capture}
{{keys:Order button|Order button}}

Engineers can capture a neutral or enemy unit or building with the capture button (not commanders or aircraft). It takes time and energy, and the target changes sides when done. With the lobby option **Infantry capture buildings**, infantry take buildings over too: right-click one with infantry selected.

## Terraform {#terraform order=terraform}
{{keys:Terraform button, drag a circle|Terraform button, drag a circle}}

Engineers level, raise or lower the ground. Drag a circle to level it to the height at its centre; turn the mouse wheel while the order is armed to raise or lower by an amount instead. Use it to dig guns in behind a ridge, to flatten a slope for building, or to raise a mound that blocks a line of sight. It is switched off in the built-in rules; presets can switch it on.

{{demo:terraform}}

## Load and unload {#load-unload order=load}
{{keys:L, K|L, K}}

With a transport selected, {{key:L}} and a click picks up one unit; drag a circle to pick up everything inside. {{key:K}} and a click or a circle sets the cargo down, spread over the circle; infantry also go into free buildings inside it. With units selected, right-click a transport to board it. Infantry can also use {{key:L}} on a building to occupy it, or drag a circle to occupy and storm every building inside.

{{demo:load-unload}}

## Ferry {#ferry order=ferry}
{{keys:F, click|F, click}}

With a transport selected, {{key:F}} and a click sets where the cargo goes ({{key:Shift}} adds more drop points). A beacon appears where the transports are. Send land units to the beacon with {{key:F}} and a click on it: they wait there, get carried, and then carry on with their next orders. The transports keep shuttling until you stop them.

{{demo:ferry}}

## Pause {#pause order=pause}
{{keys:Tab|Tab}}

Pauses the selected units' work: builders and factories stop, pumps and radars switch off and use no energy. When energy runs short, pause what you can spare so the rest keeps going. Press again to resume.

## Self-destruct {#self-destruct}
{{keys:Ctrl+K|Ctrl+K}}

Destroys the selected units.

## Pings and drawing {#pings}
{{keys:Right double-click, right-drag|Right double-click, right-drag}}

With nothing selected, a right double-click pings the map (also on the minimap) and a right-drag draws on it. Your team sees both in your colour.

## Camera and interface {#camera}
{{keys:Wheel, arrows, middle-drag|Wheel, arrows, middle-drag}}

Zoom with the wheel, pan with the arrow keys or by dragging with the middle button, or click the minimap. Zoomed out, units are drawn as strategic icons. {{key:F1}} shows the controls in game, {{key:F6}} toggles shadows, {{key:F11}} fullscreen, {{key:Esc}} the menu ({{key:F10}} with the FAF keys).
