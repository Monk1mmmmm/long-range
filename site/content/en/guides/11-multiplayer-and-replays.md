---
title: Multiplayer and replays
summary: Host and join LAN games, set up teams and AI, observe, recover from disconnects and watch replays.
---
## Hosting

In the main menu click **Host game / Skirmish vs AI**. You get the game lobby. The lobby shows the address other players can join at, and the port.

In the lobby you can:

- Click a slot to switch it between Open, an AI type, or Closed. You can also move a player to another slot.
- Give each slot a team. The same team number means allies.
- Everyone can change their own team, colour and faction.
- Pick the map: random (small, medium or large, 2 to 10 players) or any map from `assets/maps`. A map brings its own number of start positions.
- Set the **Mode**: annihilation or control points. See the [control points guide](10-control-points.html).
- Pick **Game data**: the built-in values or one of your presets. See the [modding guide](12-modding-and-maps.html).
- Tick options such as *Neutral and hostile buildings known from the start*, *Mass and energy income visible to everyone*, *Infantry capture buildings*, *Infantry dig in*, *Rubble blocks paths* and *Speed slider*.
- Choose the weather, or Random.

Then press **START**.

## Joining

Open **Join game**. Games on your LAN are listed under **LAN games**. You can also type the host's IP into **Or by IP**. Games already started that you can rejoin are marked in the list.

Allow the game through the firewall. On Windows that means private networks. The ports are:

- TCP 47800
- UDP 47801 (finding LAN games)

Over a VPN (for example Radmin) the host's VPN address is what the others type.

### Game data and maps

The game data (`assets/data`) is the host's. A player whose files differ receives the host's rules and units for that game. The same goes for a map the other player does not have: it is downloaded when the game starts, and kept. All players should still be on the same game version.

## AI types

You can fill any slot with an AI. Hover an AI entry in the lobby to read its description. They are:

| AI | What it does |
|---|---|
| Simple | The old AI: builds up at home and attacks in growing waves |
| Overseer | Changes strategy with the situation: rush, eco and tech, air, turtle, commander kill |
| Zones | Takes and holds the map zone by zone, scouts everything, helps allies |
| Adaptive | Expands wide, raids extractors, builds what counters your army |
| Rusher | Many factories, cheap units, early and constant attacks |
| Turtle | Turrets, radar and long range guns; techs up and attacks late |

Simple is the easiest to learn against. Turtle is a good practice target for artillery and attacks. Rusher punishes a slow start.

AIs run on the host's machine. The Simple type uses no scavengers, transports, garrisons, field works or storming; the other types do.

## Teams

Same team number means allies. Allies share a victory. In control points mode the team shares a pool too.

## Observers

A player can leave their slot with **Watch instead** and only watch. The list has up to 8 observer slots. **Take a slot** brings them back in the first open slot. Observers see every player's income. Observers never host.

## Pings and drawing

With nothing selected, right double-click pings the map, also on the minimap. Right-drag draws on the map. Your team sees both, in your colour.

## When a connection breaks

- A player whose connection breaks does not lose at once. The game pauses and waits up to 3 minutes for them. Their game reconnects by itself. After a crash or restart they can join again from the game browser, marked as in progress and rejoinable, under the same name.
- Any player can resume meanwhile and play on without them.
- A player who quits on purpose is out at once.
- If the host quits or drops, the remaining human players take over. The lowest-numbered one becomes the new host, from the last confirmed state. The old host's player resigns, and the others reconnect on their own. AI players restart under the new host, rebuilding what they know from the world.

## Speed

With the **Speed slider** option on, every player can set the game speed from x0.25 to x20, and any of them can change it for everybody. Use it carefully in team games.

## Replays

Every game you play or watch is saved as a replay, unless you turn it off in Settings. Open **Replays** in the main menu to see the list: date, map, players, length, result and version. Click **Watch** to play one.

In playback you can:

- Pause, and use the speed slider (x0.25 to x32; double-click for x1).
- Jump back along the time line.
- See the game as one player does, with their fog of war, radar and economy, or see everything.

A replay shorter than 15 seconds is not kept. A replay marked *cut off* means the game did not end normally. A replay recorded with another version may play back differently, and the game tells you when it does.

Replays live in the settings folder (`%APPDATA%\LongRange` on Windows, `~/.config/longrange` on Linux). The oldest ones are deleted after a while.
