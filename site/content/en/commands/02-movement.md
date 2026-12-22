---
title: Movement
summary: Moving, spreading along a line, moving in step, patrols, queues and stopping.
---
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

## Patrol {#patrol order=patrol}
{{keys:P, click|Alt+W, click}}

The unit goes back and forth between where it is and the point, fighting what it meets. With **Shift** you can add more points to the route.

{{demo:patrol}}

## Queue orders {#queue}
{{keys:Shift + any order|Shift + any order}}

With {{key:Shift}} held, an order goes after the ones the unit already has instead of replacing them. A selected unit shows its queue as a line through every stop. {{key:Ctrl+R}} shares the queued orders of the selection out among its units.

{{demo:queue}}

## Stand your ground {#stand-ground order=hold}
{{keys:H|H}}

Ground units and ships without orders look after themselves. They keep just outside the reach of an enemy they outrange while they shoot, get away from an enemy they cannot hurt, pull back when badly damaged, and return to their post when it is quiet. They never go far from where they stood. On an attack move or a patrol they only keep their distance from an enemy that comes at them. Every other order is obeyed to the letter.

This button makes the selected units hold their position no matter what comes. Press it again to let them manoeuvre.

## Stop {#stop order=stop}
{{keys:S|Esc}}

Clears all orders. On a factory it also cancels the build queue, and it cancels upgrades. With the FAF keys, {{key:Esc}} first cancels a pending order and the menu moves to {{key:F10}}.
