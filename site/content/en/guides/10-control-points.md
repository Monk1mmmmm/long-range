---
title: Control points
summary: How the control points mode works: holding positions, capturing, bleeding points, and how to win it.
---
## The idea

In control points mode every team has a pool of points. A team that holds fewer positions than its strongest opponent loses points from its pool. A team that reaches 0 is defeated. You do not have to kill the enemy. You have to hold more positions than they do, for long enough.

The host picks the mode in the lobby with the **Mode** button: *Annihilation (destroy the commanders)* or *Control points (hold more positions to drain the enemy)*.

## The numbers

These come from `rules.json` and a preset can change them:

| Setting | Default |
|---|---|
| Starting points per team | 8000 |
| Capture radius | 12 |
| Time to capture | 20 seconds |
| Bleed | 1 point per second for each point of difference |

The host can type another number of starting points in the lobby. The lobby also tells you how many control points the map has, and whether the map or the game placed them. A map without points of its own gets some placed automatically.

## Capturing

A control point is a marked position on the map. To take it:

- Stand on it with finished ground units, within 12 of its centre. Aircraft and buildings do not count.
- Be the only team there. If two teams stand on it, nothing changes.
- Stay for 20 seconds.

Infantry inside a garrisoned building or a trench on the point also hold it.

Taking a point that someone else owns first undoes their hold, and that goes twice as fast as capturing. If you leave a half-captured point, the progress slowly runs back.

Once you own a point, you keep it after you leave. Nobody has to stand on it. It only changes hands when an enemy captures it.

## Bleeding

Compare the number of points each team holds.

- If your team holds fewer than the team that holds the most, you lose 1 point per second for each point of difference. Holding 1 against their 4 drains 3 points a second.
- If both hold the same number, nothing changes.

With 8000 points, a gap of 1 would take over two hours to empty a pool. A gap of 4 takes about 33 minutes, and a gap of 8 about 17. Bigger leads end the game faster, so the winner is the team that takes a clear majority early and keeps it.

## Playing it

- Capture the points near you first. Your economy and a safe home matter more than a far point.
- Take the middle early. Both sides want it.
- Send a fast unit such as the {{unit:buggy}} or the {{unit:dragoon}} to grab lightly held points, and a carrier such as the {{unit:apc}} with infantry to hold them. See the [transports guide](07-transports-and-navy.html).
- A point you own stays yours until an enemy takes it. Hold it with a trench or a bunker so a single raider cannot do it. The [infantry guide](08-infantry.html) covers field works.
- Scout the points you do not hold. A radar tower on high ground can watch several of them. See the [scouting guide](03-scouting-and-radar.html).
- Contest a point to stop an enemy from capturing it. Standing on it with a single unit is enough to freeze their progress.
- A team that is ahead on points can sit back. A team that is behind has to attack.

> Aircraft cannot hold a point. Use bombers and artillery to clear it, and land units to take it.

## Teams

Points are counted per team. In a team game, allies together are one pool and one count, and the team is defeated when its pool is empty.
