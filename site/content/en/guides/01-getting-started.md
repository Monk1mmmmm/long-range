---
title: Getting started
summary: Your first game: start a skirmish, build an economy, scout, and send your first attack.
---
## Start a game

In the main menu click **Host game / Skirmish vs AI**. In the lobby, click a slot to switch it between Open, Closed and an AI type. Hover an AI slot to read what that type does. For a first game pick one **Simple** or **Turtle** opponent on a small map, then press **START**.

You can also start straight into a game against three AIs with `longrange --skirmish`.

## What you start with

You begin with your {{unit:commander}}, 650 mass and 4000 energy. The Commander builds, fights and is your base. In the default mode, annihilation, you lose when your commander dies, so keep it away from the front. Its death blast also hurts everything close to it.

The game has two resources, mass and energy. Both flow in over time and everything you build drains them. The [economy guide](02-economy.html) covers this in detail.

## The first minutes

1. Select the Commander and build a {{unit:windmill}} or two. Energy is what you run out of first.
2. Build a {{unit:pump}} on every mass deposit near your start. Drag a circle with the pump selected to queue every deposit inside it.
3. Build a {{unit:land_factory}}.
4. Queue {{unit:engineer}}s in the factory. Left-click a unit in the factory menu to queue it, Shift-click to queue five.
5. Let the Commander and the engineers assist the factory. Assisting adds their build power to its work.
6. Add a {{unit:buggy}} for scouting and a few {{unit:crony}} tanks or {{unit:pike}} mortars.
7. Press {{key:R}} on a factory to repeat its queue.

Press {{key:.}} to jump to the next idle builder and {{key:,}} to jump to the Commander. Both save a lot of clicking.

> Do not leave builders idle. An idle engineer is wasted build power.

## Scouting

Most guns in this game out-range their own unit's sight. A tank can shoot 80 units but see only 30. It only fires at targets that your team sees or has on radar. That is why scouts matter. Send the {{unit:buggy}} out early, or build a {{unit:radar_tower}} on high ground. Read the [scouting and radar guide](03-scouting-and-radar.html) before your first real fight.

## Attacking

Box-select your army and right-click the enemy to attack. A few commands you will use every game:

- {{key:A}} then click: attack-move. Units shoot what they find on the way.
- Right-drag a line: spread the selected units along the line. The same effect is shown in the [command reference](../commands.html#line-spread).
- Shift plus any order queues it.
- {{key:P}} then a point: patrol.
- {{key:S}}: stop. It also cancels factory queues and upgrades.

A box selection takes your army. Engineers and the Commander join it only when no fighting unit is inside the box. Use {{key:Ctrl+B}} to select all engineers and {{key:Ctrl+D}} for the whole land army.

The bars over a unit are health (green), main gun reload (orange, blue when ready) and construction (cyan).

## Camera and help

- Mouse wheel zooms.
- Arrow keys, screen edges or middle-drag pan the view.
- Click the minimap to jump.
- Ctrl+0-9 sets a control group, 0-9 recalls it, and a double tap centres the camera on it.
- {{key:F1}} shows the controls in game. {{key:F6}} toggles shadows, {{key:F11}} fullscreen, {{key:Esc}} opens the menu.
- {{key:Tab}} pauses your builders and factories (see the economy guide).

The Esc menu has a **Hotkeys** entry that switches to a layout modelled on FAF's alternative keys. The [commands page](../commands.html) lists both.

## Where to go next

- [Economy](02-economy.html) to stop stalling.
- [Scouting and radar](03-scouting-and-radar.html) to find targets.
- [Artillery](04-artillery.html) and [armor and damage](05-armor-and-damage.html) to understand why your shots do what they do.
