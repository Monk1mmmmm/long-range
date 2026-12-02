---
title: Artillery
summary: Mortars, howitzers and heavy batteries: arcs, minimum range, aim time, area fire and counter-battery.
---
## Shells are real projectiles

Every shot is a projectile with gravity. It flies, takes time to land, and misses targets that move. Artillery shells land where the target was, not where it is. Against moving units, expect misses. Against buildings and parked units, expect hits.

Weapons have a kind:

- `direct`: flat shot. It needs a clear line to the target. Hills, buildings and cover block it.
- `arc`: a lobbed shot that flies over low obstacles.
- `high_arc`: steep. Flies over hills and lands from above.

Artillery also has a **minimum range**. Inside it the gun cannot fire at all. Keep your own guns far enough back, and close in on a gun that has you inside its minimum range.

## The guns

| Unit | Kind | Range | Notes |
|---|---|---|---|
| {{unit:pike}} (Pike Mortar) | high_arc | 100, minimum 25 | Mobile, tier 1. Fires only standing and stays put 3 s after each shot |
| {{unit:gauss_turret}} | high_arc | 105, minimum 30 | Tier 1 turret, very slow traverse |
| {{unit:heavy_battery}} | arc | 200, minimum 40 | Tier 2 emplacement, big blast, crawling traverse |
| {{unit:bohdana}} | high_arc | 300, minimum 60 | Tier 3 howitzer, 400 damage, 40 s reload |

Stats can change between versions. The in-game info panel always shows the current ones.

## Aim time and hold

Artillery is slow to aim. Turrets turn slowly and the gun needs an aim time before it fires. The Bohdana has 3 seconds of aim time and a 10 degree per second traverse. Change the target and it has to turn and aim again.

Mortars and the Bohdana also have **hold**. They fire only while stopped, and after each shot they stay put (3 s for the Pike, 5 s for the Bohdana). Do not give a moving order right after the shot and expect it to move at once.

Tips:

- Give a battery one target and let it work. Switching constantly wastes aim time.
- Move up, stop, fire. Do not shell while marching.
- A Bohdana without spotters does nothing. It sees 30 and shoots 300.

## Spread

Shells do not all land on the aim point. Each weapon has a spread. The Pike has spread 5, the Bohdana 1. Larger spread means you cover more ground and hit a single target less often. Splash helps: artillery hits everything near the blast centre with a fading share of damage.

## Ground fire

Artillery can target ground that holds no unit, or a unit you cannot see right now.

- Press {{key:G}} and click a spot to shell it. In the FAF layout this is {{key:R}}.
- Press {{key:G}} and drag a circle to shell the whole area. The guns spread their shells across the circle.

{{demo:ground-fire}}

{{demo:area-shelling}}

Use area shelling on a base you have only seen as ghosts, on a ridge where you think infantry are digging in, or on a road. Right-clicking an enemy ghost orders ground fire on it too, so you can shell buildings you saw earlier. See the [command reference](../commands.html#ground-fire).

## Counter-battery

While your shell flies inside an enemy's radar range, the gun that fired it shows on that radar. The enemy can then shell your guns. This is on by default. In practice:

- Fire a salvo, then expect a reply.
- Keep your artillery out of enemy radar range or beyond a reply gun's reach.
- If you have a long gun, use your own radar and answer their mortars the same way. A Bohdana out-ranges almost everything.

{{demo:counter-battery}}

## Craters and rubble

Shells dig craters where they hit the ground. Craters stay and change the terrain. Blasts also shove wrecks and debris and fell trees. A hail of mortar fire can break a ruin down into a low mound that blocks sight. See the [terrain guide](09-terrain-wrecks-rubble.html).

## Using artillery

1. Put a scout or radar on the target first. See the [scouting guide](03-scouting-and-radar.html).
2. Keep guns together so their salvos land at once.
3. Protect them. They are slow, have little armor and cannot shoot at close range.
4. Combine with a push. Artillery drives out infantry and breaks defences. Tanks finish them.

> Mortars are cheap and good against infantry, but their weak spot is the minimum range. Do not let enemy units get inside it.
