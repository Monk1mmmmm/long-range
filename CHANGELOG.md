# Changelog

Each `## vX.Y.Z` section is used as the text of the GitHub release with that tag
(`scripts/release.sh` / `scripts/release.ps1` pick it up automatically).

## Unreleased

Combat
- **Units look after themselves.** Ground units and ships without orders now act on their own when an enemy comes at them: they back away from an enemy they outrange while they keep shooting (tanks front first; mortars and missile troopers fire, then move while reloading), get away from an enemy they cannot hurt (engineers, radar cars, anti-air, empty launchers), pull back when badly damaged or shelled from beyond their range. They never go further than 30 from where they stood, and then stay where they ended up. On attack-move and patrol they only keep their distance from an enemy that comes at them. Any other order is obeyed to the letter.
- **Stand your ground** (H, new order button) switches this off for the selected units. Data: `tactics` and `tactics_leash` in `rules.json` (preset editor too).
- Ships with no line of fire to their target move to a spot that has one, like tanks do.

## v0.23.0

Tactics
- Ground units and ships without orders now look after themselves when an enemy comes at them (`src/sim/tactics.rs`, design in its header). They **kite**: back off from an enemy they outrange, staying just outside its reach but inside their own sight, and keep shooting (tanks keep their front armour to it; mortars and AT troopers fire first, then move while reloading). Engineers, radar cars, anti-air and empty launchers **give way** to an enemy they cannot hurt. Badly damaged units, and units shelled from beyond their range, **retreat** if that takes them out of reach. Afterwards they stay where they ended up, never further than 30 from where they stood (`tactics_leash`).
- On attack-move and patrol they only keep their distance from an enemy that is coming at them; every other order is obeyed to the letter. AI units use it too.
- New order **Stand your ground** (H) switches this off per unit; the rule `tactics` (preset editor) switches it off for a game.
- Ships with a blocked line of fire now step aside to a clear spot (the search used to accept only dry land).
- Infantry dig in with the **B** hotkey (Shift+B queues it).

## v0.22.1

Economy
- The mass pump ladder is now the default: one Mass Pump climbs six levels by itself as spare energy allows (energy 5/20/80/320/1280/5120, mass 1/3/6/10/15/21), and the Mk2 and Mk3 pumps are gone from the Coalition roster. The old pumps live on in the new game data preset **NoLadder** (it replaces the PumpLadder preset). The Insurgence pumps are unchanged. The Relaxed preset is regenerated with the ladder (and now includes the Insurgence). Guides updated.

## v0.22.0

Combat
- Tanks square their hull to the enemy in a shootout, and a turret holds its aim 4 s after the target is lost before it returns to the front.
- Drone operators hold a limited stock of drones that recharges slowly (`capacity`, `recharge`, `recharge_mass` in `drone`); none launches while the stock is empty.
- Trenches give 70% cover (was 60%), so four men in a trench hold against six on attack-move.
- Insurgence RPG and drones are bigger; the radar jammer's radius is longer.

Death animations
- Vehicles and ships (not foot soldiers, buildings or aircraft) now die one of several ways, picked by unit class: thrown upside down, tipped onto their side, nosed into the ground, rear blown down, cooked off (shakes, throws its turret and lumps, burns for a long time, ammunition pops again) or blown to bits (low heap, many lumps flung). Their wreck keeps that pose and height. The pose comes from the unit's id, so it is the same on every machine (`Wreck::style`, `sim::death_style`).

Factories and economy
- Units leaving a factory form a square round the rally point instead of piling up on it.
- New game data preset **PumpLadder**: one mass pump replaces Mk1-3 and climbs a six-level ladder by itself as spare energy allows (energy 5/20/80/320/1280/5120, mass 1/3/6/10/15/21). Rules `pump_ladder`, `pump_ladder_share`, pump flag `eco.ladder`; `tools/ladder_preset.py` builds it, `LR_PRESET` selects a preset in headless tests.

Docs
- README and tools/README are shorter (release steps, Blender and map examples).

## v0.21.5

Insurgence
- The Insurgence AIs take enemy factories (when infantry capture is on in the lobby): a squad looks at the enemy start until it knows a factory, then squads go for factories anywhere on the map, judged by the guards beside them rather than the whole base. They shoot the guards first, then their infantry capture the factory (men with blast weapons wait back so as not to hit them), and it produces for them. Factories whose owner cannot take them back are preferred. `LR_AIOFF=capture` turns it off.

## v0.21.4

Insurgence
- The Machine Gunner is cut; the Militiaman is the regular trooper, and now carries **binoculars** like the Coalition's troopers.
- Anti-air machine guns (Flak Pickup, Flak Nest) also fire at ground targets like machine guns.
- New **Gun Truck** (tier 2): a Surf-like support vehicle with twin heavy machine guns that sweep infantry and soft cars at short range.
- The Rocket Truck now really lobs its rockets in a high arc (like the other units with a dot icon); the Coalition's Heavy Battery too.
- Drone pilots: their drones can no longer be selected or clicked, their icons are much smaller, and a circle around each pilot shows how far its drone may go. A drone is taken in when its pilot boards a transport.
- Fitting-out circles (conversion orders) include every known building in the circle, in sight or not: builders walk up to the far ones themselves.
- Hang Glider and the Coalition's Air Scout (tier 1 air scouts): binoculars and a larger sight radius.

Scouting
- Binoculars of units standing together (a squad, a line) split the arc ahead between them from left to right, so they look at different ground instead of covering each other, and no two units follow the same enemy.
- Scout drones head for the nearest known enemy building and take sectors the other scouts leave free, short of known anti-air. Strike drones split their targets so that they do not overkill one enemy and hold back when everything is already covered.

## v0.21.3

Coalition AI
- The skirmish AI list is now Simple, Rusher, Adaptive and Turtle. The zone-by-zone holder is now **Turtle** (it replaces the old Turtle), the early-strike opportunist that counters what it sees is now **Rusher** (it replaces the old Rusher), and the plan-switching **Overseer** is renamed **Adaptive**. Lobby descriptions are clearer.
- Saved settings, replays and games in progress keep working: AI types are stored by number, and `LR_AI=overseer` still works.

## v0.21.2

Insurgence AI
- Three new AI types for the Insurgence, in the lobby's AI list: **Cells** (a net of small squads across the town), **Partisans** (far-off slum hideouts, fewer and stronger squads, revives more) and **Saboteurs** (fast vehicles and bomb trucks after the enemy's tech). They always play the Insurgence.
- They fit out the town's buildings spread apart, keep squads hidden inside, stage raids out of sight and strike with several squads at once, call a raid off when it goes badly, and defend a hideout under attack or leave it. Engineers revive wrecks behind the squads (enemy machines first), scouting cars find targets, bomb trucks go for costly buildings and crowds.
- At the start the leader drives the starting car to the nearest town on its side and makes it home.
- Against the Coalition's Zones AI on town maps they trade about even; against Simple about twice what they lose. Maps without towns are hard for the Insurgence by design.

Insurgence balance
- Hand pump: 35 mass (was 55), 1.6 mass/s (was 1.4), build time 150 (was 420). It upgrades in place to a **Motor Pump** (2.6 mass/s) and then a **Diesel Pump** (4.2 mass/s), both new models.
- Recyclers upgrade in place: small 1.3 -> 3.0 -> 6.0 mass/s, mid-size 3.5 -> 7.5. Base output up (0.6 / 1.3 / 3.5 / 6.5).
- Generators give more (8 / 22 / 65 / 140 energy) and store energy (200 / 400 / 800 / 1200). Workshops store 500 energy and 60 mass, so losing the leader no longer empties the energy store.
- New **Scrap Generator**: a car engine on blocks, buildable anywhere for 30 mass, 7 energy/s. It stands in the open.
- Leader 2500 hp (was 900); starting mass store 650 (was 500).
- The Insurgence gets 50 % more mass from reclaim (new faction field `reclaim_bonus`). From wrecks and buildings it is capped so a wreck never gives more than its unit cost.
- Revival is faster and cheaper: 4x work speed (was 3x) and a 50 % head start (was 40 %), so a whole wreck comes back almost free.
- Fix: a tier-3 workshop or hangar upgraded back to tier 2, so a fitted-out factory could sit upgrading forever.

## v0.21.1

Insurgence
- Insurgence infantry can capture enemy factories when ordered (right-click or the Capture button): a minute of one man's work, shared by several (`infantry_factory_secs`), stopped by armed defenders nearby like any infantry capture. The factory comes over empty and builds for its new owner. Infantry still never take factories by themselves. New unit flag `seize_factories` for other factions.
- Insurgence last stand: with 20 or fewer units and buildings left (after having been bigger, or after the leader fell) a two-minute countdown to defeat starts. It shows beside the player in the list and large at the top middle for the player themselves, and stops if they climb back above 20. Once the leader is dead nothing of theirs has stealth or a spotting delay any more.
- Vehicles, aircraft, boats and the leader get the mod's metallic hull look: brushed steel cut into bevelled panels with seams, rivets and vents, the owner's colour on the panel insides, chipped and rusted through, with rust streaks running from the seams. Tyres have tread and dried mud, glass is dusty and cracked. New portraits.
- More build power: organizer 8, foreman 15, master builder 24, leader 30 (Coalition: engineers 5 / 10 / 15, commander 10).
- Neutral buildings nobody can occupy (pylons, refineries, water towers, container yards...) can be fitted out too; a size that has no exact fitting gets the biggest one that fits.
- Fitted-out factories (workshops, hangars) upgrade in place like Coalition's: a small one goes to tier 2 and 3, a mid-size one to tier 3, with faster work and a bigger build list. They stay disguised.
- Fitting out takes circle orders: drag a circle in fit-out mode and every building in it that can be fitted out (visible, neutral or yours, size and builder tier allowing) is queued nearest first; the circle lights them up while dragging. A click still fits out one building.
- Fix: engineers that can revive (all Insurgence builders) get the Revive button (J) in the command panel, and the revive circle now actually orders them; before, J did nothing for them.
- Fix: the bomb truck did not blow up when it reached its target sideways (it has a fixed weapon and stopped without facing it, so it sat next to buildings and anything it approached at an angle). It now aims all round, and detonates on tanks, buildings, targets on hills and ground-attack spots (new combat test cases).
- Insurgence mines (anti-personnel and anti-vehicle IEDs) are much harder to spot: an enemy that comes within range takes 15 s to make one out instead of 1 s (Coalition's mines are unchanged).
- Fitted-out buildings stay garrisonable like any building, but an engineer's right-click on one is Assist and never walks them in by accident; garrisoning engineers takes an explicit Load order. (An own garrison with only our own units inside can be fitted out; they stay inside.)

## v0.21.0

New experimental faction: Insurgence (shown only as experimental; AI slots still play Coalition)
- Human resistance against the machine-reliant Coalition. No base: builders *fit out* existing buildings (neutral or their own) as workshops, hangars, generators, recyclers and aid stations. The fitting's size and tier follow the building's footprint. A fitted building keeps its model and shows to everyone else as an ordinary occupied neutral building, and is never auto-targeted. Building from scratch (slum shells, a hand pump on deposits) is slow and flimsy.
- Leader is a trooper with a fast sedan beside him at the start. His death does not end the game: the faction loses only when it has nothing left (`last_stand`).
- Roster: spammable, tougher infantry (militia, gunner, rpg, marksman, manpads, mortar team, drone pilots), improvised vehicles on consumer chassis (sedan, technical, minibus, ATGM jeep, flak and rocket pickups, tractor cannon, rocket truck), deltaplane / ultralight / crop duster / heli, canoe, fishing boat and boat dock, stronger fortifications and IEDs, and stealthy perimeter monitoring stations (a pole with webcams: real vision, small range, long appearance time). Units appear slower than Coalition's.
- 42 new models and portraits, with English and Ukrainian texts. All vehicles are detailed (wheel arches, bumpers, mirrors, door seams, roof racks, plates with rivets, spare tyres, antennas, weapon cradles).
- Every Insurgence engineer (organizer, foreman, master builder, the leader) also revives wrecks (right-click a wreck, or J and drag a circle): three times the work speed on a revival and a 40 % head start, so it is much cheaper and quicker. New `build.revive`, `revive_speed`, `revive_bonus` (also in the preset editor).
- Bomb truck: a remote-controlled delivery van packed with explosives. Give it an Attack order on a ground target: it races there and blows itself up (1500 damage, radius 14, bigger than a Coalition heavy bomb's 11.25), the Insurgence's answer to Coalition's missiles.
- New data fields: unit `convert`, `covert`; faction `start_units`, `last_stand`, `experimental`. New `LR_TEST=insurgence` combat test and `LR_CYCLES` for rendering models without OpenGL.

## v0.20.4

Visuals
- Themed map buildings: stand-in house models (stone, plaster, log, whitewashed, flat-roofed, town houses, Stalin-era blocks...) are now built per base building box, in a low (3x2x3) and a tall (3.4x3.4x3.4) variant, so every theme fits the hit box of the building it replaces. Stand-ins that no turning or stretching (0.6-1.4x) made fit were dropped. New unit names and descriptions in English and Ukrainian.
- Hit box drawing skips boxes with a corner nearer than the camera's near plane (giant planes across the view).

Performance
- Unit and debris transforms are written only when they change, so standing models no longer re-propagate every frame.
- Line of fire and shell flight skip ground samples that are surely above the terrain top and every water level (same answers as before).
- Wreck grid keeps its cell buffers between ticks instead of re-allocating them; units inside a transport or garrison come from a sorted index instead of whole-census scans.
- State hash is streamed instead of built in a full buffer, and the client reuses the hash snapshot as its confirmed state.
- Unit categories (infantry, armored, drone) are bit flags set at load, not string compares in hot loops.
- Menu keeps its data copy in an `Arc` (re-made only when the data hash changes); HUD shares order icons and copies weapon states for own units only; settings are saved when an edit ends, not every frame a slider moves.

Internal
- `main.rs` split into `lobby.rs`, `session.rs`, `menu.rs`, `presets.rs` and `selftest.rs`; the zone AI's `army()` and `eco()` split into phase functions. Moved code only, orders and simulation unchanged (state hashes equal).

## v0.20.3

Interface
- Menu buttons widen to fit their text (the Ukrainian restart button overflowed).

Site
- Unicode arrows removed from site text and the previous/next links.

## v0.20.2

Combat and movement
- A move order now clears any weapon hold, so shooting never delays a move.
- Only weapons that ask for a set-up time (`hold`, e.g. mortars) stop their unit for a shot or burst. Everything else fires on the move; move orders are never frozen.

Interface
- Repair lockout is shown as an orange running-out disc beside the health bar, with the seconds under the bar. The unit icon is no longer dimmed.
- Switching build tab or order mode now cancels an unfinished placement (including a mine circle) and any half-drawn line.
- New setting to draw the hit boxes of units in sight (translucent faces, bright edges); F2 toggles it. English and Ukrainian texts added.

Visuals
- Ruins: shell holes no longer cut wall feet, which left floating slabs. Damaged buildings now lose window panes.

## v0.20.1

Mines
- Mines are no longer laid on a regular grid. A circle order now scatters them at random inside the circle. The pattern is fixed by the circle's position, so the preview you see while dragging is exactly what gets laid, and the same circle always gives the same field.
- Mines may now be placed anywhere, not only on the 2-unit cell grid, and may sit inside another mine's free ring (before, the ring made every mine keep a whole cell of clearance from the next).
- Chain reactions: a mine that goes off sets off every mine within its blast radius, friend or foe, and so on outward. Only the first mine needs a victim; the rest blow in id order in the same tick, so the result is deterministic and identical on every machine (replays and netplay are unaffected).
- Density now has a range of -3 to +4 on the mouse wheel (it was 0 to 4 cells). 0, the default, spaces mines just beyond their own blast radius, so a single detonation does not reach its neighbour. Wheel up (negative values) packs them closer than the blast, which makes the field chain; wheel down spreads them out. Spacing is measured in world units from the mine's blast radius rather than in whole cells.
- One circle order can lay up to 300 mines (was 120), so dense fields fit in a single order.
- The placement hint shows the real spacing to one decimal and says that mines closer than the blast set each other off. English and Ukrainian texts both updated.

Tanks and movement
- Turrets keep their last aim when there is nothing to shoot. Before, every turret swung back to face forward as soon as its target was gone, which wasted traverse time on slow-turning guns and undid the aim you had set up before a fight. Weapons without a turret still point along the hull, as before.
- Turrets are carried round with the hull. When the chassis turns, each turret turns by the same amount in the same tick (on top of its own traverse), so a turret no longer lags behind or runs ahead of the hull while the tank is steering. A turret that is aimed at a target stays on it while the hull moves under it, within its own traverse limit.
- Switching between forward and reverse resets the unit's speed to zero. Before, a unit could flip its reverse decision back and forth while moving and keep its speed; it now has to brake and accelerate again each time. Heavy, slow-to-turn units feel this most.

Repair lockout
- The lockout after a unit takes damage is 15 seconds (was 30). Changed in `rules.json`, the built-in default and the preset editor's default. Presets that set their own `repair_lockout` keep it, and the lobby option "Repair under fire" still skips the lockout entirely.
- While a unit is locked out (hit lately and below full health), its icon is drawn greyer and darker: the strategic icon on the map and the portrait and corner icon of the lead unit in the selection panel. The orange health bar and countdown are unchanged.

Notes
- Simulation changed (mine chains, turret yaw, reverse speed, lockout length), so 0.20.1 and 0.20.0 players cannot be in the same game, and replays recorded on 0.20.0 may report a state mismatch where these rules came into play.
- No new data files, map changes or save format changes.

## v0.20.0

New
- Mines: anti-vehicle and anti-personnel mine structures; teams that spot a mine remember it and path round it.
- Crony Gun Emplacement structure.
- Surf support tank.
- Repair lockout: a unit under fire cannot be repaired until it has been left alone for a while.
- Radar tower jammers jam probabilistically.

Balance
- Drone operators rebalanced.
- Coalition medium tank costs more and has radar and upkeep.

Fixes
- Hotbuild tabs: T1 mobile AA and unarmed scouts are in the right category.
- Mortar hold: new orders interrupt the hold early.

## v0.19.2

Fixes
- DX12: GPU indirect drawing is off (shadow casters were drawn with other instances' transforms). `LR_INDIRECT=1` / `LR_NO_INDIRECT=1` switch it.
- The window opens fullscreen directly; switching right after start broke the DX12 swap chain (black screen).
- Trees: detailed and low-detail chunk meshes are switched by distance by the game itself, because Bevy's visibility ranges removed tree shadows on Vulkan.
- Drone operators garrisoned in buildings can launch drones.

Graphics
- Carpet floaters: raked, chamfered pontoons with struts, plated like the hull.

## v0.19.1

New
- Replays keep the post-game statistics: a replay has a Statistics button (greyed out for older replays that have no stats), and the replay list shows them without playing the game back.
- Filling stations explode like energy storages (600 damage, 6.25 radius).

Graphics
- Building and unit textures are shared: owner colour, variant paint and wear are done in a shader. Full-size model textures and building wear stages are used on every graphics card, so the 10 GB texture budget is gone. The video memory the shared textures take is logged.
- Building skirts reach the lowest ground under the walls as they stand.
- Rubble heap core follows the terrain and is rebuilt when the ground under it changes (no floating rim or hole).
- Model textures are block-compressed (BC3 / BC1 / BC5) when the card allows. Painted buildings bake the roof-paint weight into the roof map, so compression no longer blotches slate roofs.
- Ctrl+Shift reclaim view: spots lump together with camera distance, and icons grow with mass.

Statistics window
- Fills the whole screen with bigger graphs and stacked in/out histograms per player.
- The pause and game statistics buttons, the Esc menu and the settings window use the main menu's plate style.

Performance
- The host simulation runs on its own thread, so the frame no longer waits for ticks. Replays play on the simulation thread too.
- Visibility: per-cell viewer lists by reach; sight lines skip samples above ground and blockers.

Changes
- Land units ease into turns (`move.turn_accel`); the commander turns and accelerates smoothly.
- Infantry always dig in (lobby checkbox removed). The "infantry enter nearby buildings" setting and its behaviour are removed.
- The F1 key, its help hints and the help overlay are removed (the overlay could not be reached).

Tools
- `--replaytest FILE` plays a recorded replay headless and checks its state fingerprints.

## v0.19.0

New
- Game statistics: when a game is over (also for observers and in replays) a "Game statistics" button under the VICTORY / DEFEAT banner opens a window (Esc closes it): mass and energy graphs, column charts of earned, reclaimed, spent and wasted, built / killed / lost per player and per unit type. The numbers are kept by the simulation, so every player and replay shows the same.
- T3 Carpet: amphibious Overtaker (own model and portrait), a bit dearer.
- Abandoned building and revival sites lose hit points and fall apart (`rules.site_decay_secs`).
- Weapons lead turning targets, missiles home on the predicted point, bursts are re-laid each round. Anti-air never targets drones. T3 drone operators rebalanced (15 s drone cooldown, tiny hit boxes, faster drones, leash of 80).
- Planes may fly past the map edge (orders still clamped).

Graphics
- Window opens fullscreen directly (switching right after start broke the DX12 swap chain: black screen). DX12 no longer uses GPU indirect drawing (shadow casters were drawn with other instances' transforms); `LR_INDIRECT=1` / `LR_NO_INDIRECT=1` switch it.
- Huge dark shadow blocks round far models: parts drawn with their simplified far mesh no longer cast shadows (`LR_NO_FAR_LOD=1` debug switch).
- Rubble heaps have a solid core; ruins no longer lay a flat ash disc under their rubble. Building models are rebuilt when the building detail setting changes (wear skins no longer pair with another version's atlas). Distance blur 20% on High and Ultra. Infantry standing in a trench get a small shovel marker.

Changes
- Pike Mortar: spread 5 -> 8, reload 2 s -> 3.5 s (Relaxed preset follows).

Fixes
- Updater no longer doubles the download total when there is no exe patch.

## v0.18.14

Graphics
- Rubble heaps are bigger and no longer paint a rubble texture (cells and brick) on the ground under them: only the heap model is left.

Changes
- Heap size defaults: height 0.5 x the building's height (was 0.25), at most 5 (was 2.5), radius 1.8 x the footprint radius (was 1.3). Presets that set their own values keep them.

## v0.18.13

Graphics
- Rubble heaps are their own model, not part of the terrain: a stacked pile of grey concrete slabs and blocks, orange brick, lumps and a few beams sticking out, following the heap's profile, bigger pieces toward the middle. More pieces at higher effects levels.

Changes
- A collapsed ruin's heap no longer raises the ground. It blocks sight like trees, rocks and wrecks do (an object, not a hill), and craters no longer keep a dome floor under it. Units cross a heap as flat ground for now (steepness rules for heaps are still to come).

## v0.18.12

Graphics
- Texture budget: graphics cards with under 10 GB of video memory keep model textures at most 512 pixels a side at every detail level, Ultra included. Ultra keeps full-size textures, and the settings window warns when Ultra is on (with the card's memory, or a general warning when it is unknown). Below Ultra the settings window notes the budget.
- Worn textures are for buildings only: Ultra building detail keeps three damage stages, High shows one (battered), lower levels none. Units no longer get worn copies; their damage shows on the HUD and as sooty paint.
- Mounds: brick, beam and block shapes, orange brick and pale concrete, more pieces sticking out of the heap (view only).

Fixes
- Out of memory on 8 GB cards in long games: unit textures are no longer kept at full size and in worn copies by default there.

## v0.18.11

Graphics
- Mounds left by collapsed ruins look like the ruins: sooted concrete and brick, tinted by the ground under them, instead of a black disc of char. Chunks and running-bond brick show on the heap, and grass keeps off it.
- Mounds have a visible pile of slabs and lumps heaped round their big pieces (high and ultra effects). Purely visual: units still drive over them and the pieces can still be reclaimed.

## v0.18.10

Fixes
- Out of memory in long games on small graphics cards: unit textures no longer pile up per type/colour/wear (unused ones are freed after 60 s), GPU memory is taken in small 8-64 MiB blocks so freed memory is returned, model textures are at most 512 px under 3 GB of video memory and worn textures are skipped there. The GPU allocator is logged every 30 s (`LR_NOVRAMCAP=1` turns the cap off, `LR_VRAM_MB` overrides detection).
- Ultra: vehicles (Commander, Crony...) no longer show speckles; their steel was partly read as glass mirror. Steel shine now fades in smoothly.
- Ruins: the dark disc is no longer drawn under every destroyed building; the charred ground appears only when a ruin finally collapses into a mound, with a soft gradient edge.

## v0.18.9

Graphics memory
- Video memory is read from the graphics card itself: DXGI on Windows, amdgpu sysfs or nvidia-smi on Linux. The registry is only a fallback. Cards whose registry entry was missing (AMD RX 5700 XT, GeForce GT 730) no longer skip the Ultra memory cap.
- Video memory found for OpenGL adapters too (adapter names such as "GeForce GT 730/PCIe/SSE2").
- Small video memory (under 3 GB): model textures at most 512 pixels a side, and no worn textures.
- GPU memory is handed out in small blocks (8-64 MiB). Half-empty 256 MiB blocks no longer stay reserved.
- Unit materials that no model uses any more are freed, and only after 60 s unused. Baked textures no longer pile up per unit type, colour and wear, which ran out of memory late in big games.
- The GPU allocator is logged every 30 s with per-block usage.

Fixes
- Ruin meshes are reused while they are alive; normal maps are shared.
- Mesh log no longer panics on meshes that exist only in the render world.

## v0.18.8

Fixes
- Graphics card memory is found on older NVIDIA drivers too (the registry stores it as spaced bytes; a GeForce GT 730 showed "unknown", so the Ultra cap did not apply and mesh memory ran out: "Out of Memory" crash).
- Render scale 100%: the 3D view is drawn into an image like every other scale (on a GeForce GT 730 the 3D view stayed empty at exactly 100%, only the interface showed).
- Main menu scroll area no longer stays cropped after the window is resized or the interface scale changes (menu cropped and scrollable although there was room).

## v0.18.6

Fixes
- Ground no longer fails on OpenGL graphics cards that allow only 16 textures per shader (older Intel laptops): road textures share one array, so the terrain shader needs 16 instead of 18 ("Too many bindings of type SampledTextures").
- OpenGL on Linux: the ambient-occlusion shader that cannot compile there is no longer attempted (storage texture limit applied on this path too).
- OpenGL: the window's swap chain is configured once more after its size has been steady for a moment, in case the desktop resized the window right after start-up (interface shifted up and down).

## v0.18.5

Performance
- Wreck list uses a spatial grid: cover spots, line of fire, shell cover and reclaim lookups no longer scan thousands of wrecks per unit; reclaim/revive area orders use it too.
- Blocked units search for a firing spot only on their once-a-second slot (removes a late-game tick spike).
- Terrain LOD setting: far ground is shaded cheaper. Render scale setting: 3D view at a share of the window size, interface stays sharp. Low shadows use 2 cascades.

Fixes
- Ruins: smaller triangle cap and ruin cache limit (out of memory when zooming on wrecks); fallen ruin pieces lie flat; ultra sills skip shutters.
- Rubble mounds are lower and capped, thin buildings leave far less, ground is charred.
- Rubble chip panic fixed.
- Menus, settings windows and editor panel scroll when the screen is too short; pause button fits its text.
- Distance blur focuses a little closer.

## v0.18.4

Ferry points
- Ferry beacons work like SupCom's ferry points. More transports join a route: select them and right-click the beacon or a transport already flying it (or F and click the beacon). They take the same route and share the trips.
- Factories can rally onto a beacon: select the factory and right-click the beacon (or F and click it). Every unit it builds walks there and waits for the ferry; Shift-click further points and units go on with them once set down. Transports the factory builds join the route by themselves; aircraft that cannot ride fly to the beacon.
- Units heading for a beacon no transport serves any more walk to it and stop, instead of dropping the order where they are.

Other
- Slavuta (amphibious APC) description says it floats.
- Website: command reference, guides and unit wiki (English and Ukrainian), with a new ferry-point diagram.

## v0.18.3

Rubble and ruins
- Building, then ruin, then mound: a ruin shot down (rule `ruin_hp`) no longer just vanishes. It breaks down into a low mound of real terrain with a few big reclaimable pieces on it; land units drive over the mound, it blocks sight like a hill, and craters never dig it away. New rules `mound` (on/off, height, size, pieces; Wrecks section of the data form).
- Debris looks like debris: broken lumps, cracked slabs and tapering shards instead of boxes, also in the rubble round a ruin.
- Nothing floats any more: debris falls onto the real surface (slopes, mounds, craters) and rests with its lowest corner just in the ground; leaning ruins and wrecks settle on their low corner instead of standing on a tip.
- Rubble blocks paths again at exactly `rubble_climb` slope and steeper (0 = everywhere).

Fixes
- The mesh buffers the renderer packs meshes into are capped to the memory the machine has free (renderer crashed with "Out of Memory" while growing one).
- Models showing speckles of other textures (ground colours) right after the game started, seen on AMD Vulkan with ultra building detail: Bevy bug #26246 (meshes drawn with other meshes' materials before the renderer's compute pipelines finish compiling), fixed with a patched `bevy_pbr` (`vendor/`) until a Bevy release has it.
- Far (distance) meshes keep window sills and trim on their walls, and buildings no longer lift off the ground in the distance.
- Debug switch `LR_NO_BINDLESS=1` turns off the renderer's bindless textures.

## v0.18.2

AI
- Flanking goes by way cost: the army rounds enemies, crowds and bridges instead of walking into them. Air ferries carry units over rivers, more transports are built, rubble is cleared earlier and full lifts are safer.

Rubble and ruins
- Destroyed buildings turn mostly into debris (70% of the wreck in up to 14 pieces); ruins are rebuilt ragged, charred and leaning, with 8 shapes showing shell damage, and pieces left hanging fall and lie as rubble.
- Building ruins can be shot down: new rule `ruin_hp` (share of the building's hit points, default 0.15).
- Units cross rubble on gentle ground: new rule `rubble_climb` (steepest cell slope where rubble still blocks).

Graphics
- Worn look for damaged units and buildings: dents, scorch, rust and scratches by health stage.

Tests
- `--selftest` reports crowding: ground units with a dozen others within 8 (mean, worst, whole game).

## v0.18.1

Graphics
- DirectX 12 is back, and is the default on Windows again (Vulkan is still pickable in Settings; Wine keeps using Vulkan). MSVC builds link the DXC shader compiler in; the MinGW cross build ships `dxcompiler.dll` next to the exe.
## v0.18.0

Graphics
- Anti-aliasing (and shadows) now sit below the graphics preset in the settings, and the preset sets anti-aliasing too: off at Low, FXAA at Medium and High, MSAA 4x at Ultra.

## v0.17.13

Fixes
- Presets saved before an update, multiplayer games and replays now show units' current models, portraits and icons (the Maul showed as the old Bastion there). Custom art that came with a preset is kept.

## v0.17.12

AI
- Roads choked by wrecks: bridges and causeways piled with wrecks and debris no longer jam the army. The AI notices when the way to its target is cut, much longer or cluttered, builds scavengers (idle engineers if it has none) and sends them to reclaim the rubble, and has artillery and mortars in range shell the wrecks of units to shove them aside. `LR_AIOFF=choke` switches it off.
- Crossing rivers: with a river between the armies, and from 20 minutes in wherever the way to the enemy goes over water (bridges are chokepoints), the AI makes landings much likelier and ferries infantry across with amphibious carriers (Slavuta) to the far bank past the chokepoint, or lands them in buildings there. Land carriers no longer count on a bridge that is cut. `LR_AIOFF=ferry` switches the ferry off.
- Wrecks being destructible, the AI also bombs them out of the way: bombers go for unit wrecks that choke the road to the target, and artillery and mortars of the army in range shell them, alongside the scavengers (only while no enemy is near the wrecks).

## v0.17.11

Wrecks
- Wrecks of units can now be shot to pieces (twice the unit's own hit points by default, a new rule in the preset editor), taking their mass with them; wrecks of buildings and debris still only go by reclaiming.
- No limit on wrecks and debris by default: they stay until reclaimed or destroyed (the limits can still be set in the preset editor).

Units
- The T3 Bastion heavy tank is now the Maul («Колун» in Ukrainian), with a new model and portrait. Stats unchanged.

Fixes
- Field bunkers and watch towers can no longer be captured by infantry: like trenches, they belong to nobody once empty and whoever gets inside holds them (an occupied one is still stormed). The map's armed bunkers can still be captured.

AI
- AI players now raid more or less depending on type: the more aggressive ones (Rusher, Adaptive, an Overseer flying) send smaller raiding parties sooner and more often, lean towards faster tanks, keep a few bombers back for quick strikes, and land troops near the enemy more often; the more cautious ones (Turtle, a dug-in Overseer) hardly raid at all.
- AI players send their long-range guns and, once in a while, every spare bomber after a known enemy commander on their own, instead of waiting for the whole army to reach it. A rich AI late in a long game builds a satellite uplink behind its base to always know where the enemy commander is.
- AI players that expect their commander could be struck from the air (enemy aircraft seen, an enemy satellite uplink, or a long game) keep more anti-air up, build more fighters, and keep their own commander closer to home.
- AI players no longer box their own factories in with generators and the like: every factory keeps a clear ring round it and a wider exit lane, its rally point is kept well clear of the door, and an idle unit or an assisting engineer still standing in the way is walked out.
- AI players put mass to use instead of letting it float: engineers assist factories (spreading out, helping the dearest line first), build engineering stations and more factories (not capped as tightly as before) and more engineers, eased over about a minute so it does not flicker; in a deficit or while saving for a big project, factories build cheaper units instead and fewer lines queue at once.
- AI players send engineers to forward outposts and factories more readily (the thresholds were too strict, and mex duty always won out over them before), and a forward factory rallies towards the front instead of the main base.
- AI players build their satellite uplink earlier and more reliably: it is no longer crowded out by turrets and radar, makes sure of a tier 3 engineer to build it, and gets help from free engineers while it goes up.

## v0.17.10

AI
- Overseer no longer flips its strategy every few seconds: it keeps one for a minute at least, digs in only when clearly outgunned later in the game (and keeps growing its economy while dug in), and turns to teching only when well ahead. It used to fall behind every other AI type; now it holds its own.
- AI factories no longer turn out only engineers while there is no army.
- AI artillery fights as a battery: it keeps back at its own long range instead of marching in the ranks, and the guns fire together on the turret or gun that matters most. An army that comes up against turrets stops just out of their reach and lets its artillery shell them before going in, marches round ground covered by turrets where there is a way round, and goes for the least defended part of an enemy base first.
- AI players send small task forces to raid weakly held enemy zones and take buildings over there, instead of sending the whole army after every lone extractor.
- AI players that are clearly ahead press their advantage: attacks go sooner and with smaller waves, need less superiority, keep going through worse odds, and reinforcements stream in; they also build more factories and spend harder. Overseer no longer switches to growing its economy when its army is twice the enemy's. All AIs build somewhat more factories, and more artillery against an enemy that has dug in, so armies besiege turrets more often.
- AI players no longer let mass pile up in storage: while it does, they put up more factories, engineers and engineering stations.
- AI players pick a plan to win by once they are ahead: against a thin enemy army they build tanks and go straight for its bases, putting mass into units rather than extractor upgrades; against an enemy that has dug in they build artillery and besiege its turrets; against an enemy spread over many outposts they send more and faster raiding groups after its extractors.
- Rusher and Adaptive attack more readily: they set out with less of their army gathered and with smaller waves (tests showed their attacks came to no harm that way, while Zones' already end badly about half the time at its current numbers, so it and the others stay as they are).

## v0.17.8

Fixes
- Units no longer get trapped next to their factory: when buildings stood in front of the factory door, new units could be put into a one-cell gap walled in on every side, and stayed there for the rest of the game. They now always come out onto open ground (the same goes for units leaving transports and buildings). This was what made AI players (Adaptive above all) sit on huge armies for hours without attacking: the units they waited for never arrived.

AI
- Attacks are seen through: an army that sets out keeps going for a minute and only falls back if it is being cut to pieces or the odds stay bad for a while. Zone defence no longer takes units from the attacking army.
- After taking a zone, or when stuck in front of one, the army goes straight on to the next target instead of walking home first.
- Units that drop out of the attacking army catch up with it instead of walking back to the rally point.
- Every AI type (not only Overseer) goes all out for an enemy commander that is hurt or caught by its army.
- AI players build on the land they take: extractors wherever their army holds the ground, generators out in their own territory instead of all at home, and one or two forward factories (with a turret) in their zones nearest the front.
- AI players keep the ground in front of their factory doors free of buildings.
- Armies no longer swing to and fro on the march: they follow the way units can actually walk (round rivers and cliffs), and keep heading for the same next zone instead of changing their mind every second.

## v0.17.7

Multiplayer
- A player whose connection breaks no longer loses at once: the game pauses and waits up to 3 minutes for them. Their game reconnects by itself; after a crash or restart they can join again from the game browser ("In progress - can rejoin") under the same name. Any player can resume meanwhile and play on without them.
- A player or host who quits on purpose is still out at once; when the host quits, the others take over straight away.

## v0.17.6

Gameplay
- New lobby option "Speed slider" (off by default): every player gets the game speed slider (x0.25 to x20), and any of them can change the speed for everybody.

## v0.17.5

Gameplay
- New lobby option "Infantry dig in" (off by default): selected infantry get a shovel button and dig a trench piece under themselves, free of cost.
- Drones are spotted with a delay like infantry: 5 s while still, 0.5 s while moving.

Interface
- A selected occupied building shows its riders' weapon ranges.
- Order buttons and mouse cursors share the same few colours: movement green, attacks red, engineering amber, transport blue, the rest neutral. Button icons are sharper.

## v0.17.4

New models
- Own models and portraits for the Naval Yard (quay, boat shed with a slipway between two jetties, gantry crane), the recon and strike quadcopters (spinning rotors), the Trembita cruise missile, the Satellite Uplink (turning dish) and both drone operators (control station backpack, FPV rig). They used to borrow other units' looks.
- Portraits of their own for the Chaika and Shtorm boats.

## v0.17.3

Fixes
- Map editor: placing anything no longer crashes it. The editor now also shows buildings in the map's building theme.

## v0.17.2

New units
- Naval Yard (T2): built on a shore of any steepness, half on land and half over deep water. Builds the Chaika patrol boat (twin heavy machine guns) and the Shtorm gunboat (30 mm autocannon, own radar). Both ships fire at ground and air targets and sail on deep water only.
- Recon Drone Operator (T3 infantry): keeps a recon quadcopter flying well ahead within its range. The drone's camera locks onto enemies, and it keeps clear of known anti-air. A lost drone is replaced after 40 s.
- Strike Drone Operator (T3 infantry): its kamikaze quadcopter hits as hard as an anti-tank missile and flies over anything in the way to the operator's target. A new one is ready 40 s after the last.
- Both operators carry only a pistol and are weaker than troopers in a straight fight.
- Trembita cruise missile (T3 air factory): like a suicide drone, but much faster, with a far heavier warhead and a longer strike reach. Very expensive. Jammers do not affect it.
- Satellite Uplink (T4 experimental, built by Mk3 engineers): every enemy unit shows on radar anywhere on the map (infantry still hide) and everything around enemy commanders is in sight. Enormously expensive to build and run.

Gameplay
- Radar Tower Mk2 jams enemy drones within 45 (they fall after 2.5 s). Mk3 jams within 70 (1 s) and puts out four false radar echoes that wander around it. Enemy radar shows them and guns shoot at them, but nothing is there.
- The Relaxed preset follows the built-in data again (weather, new units).

Notes
- The ships have their own models. The other new units use stand-in models of existing units for now.

## v0.17.1

Gameplay
- Factory rally points take order queues: Shift adds move, attack-move or patrol points, and finished units leave with the whole route.
- Transports assisting a factory pick up what comes out, fly it along the rally route and set it down at the last move point, then come back for more. AI players do this too.
- Control points: infantry inside garrisoned buildings and trenches hold and capture points.

Graphics
- Ultra effects level: lit billboard smoke, dust and fireballs drifting with the wind instead of spheres.
- Falling rain and snow get their own graphics setting (off/low/medium/high); smaller snowflakes that thin out towards the camera.
- Land beyond the map border is textured near the edge, with weather and snow there too.

Fixes
- No red strips beside dormers on roofs.

## v0.17.0

Gameplay
- Weather in the lobby: clear, overcast, rain, storm, snow, blizzard, fog. It shortens vision and radar, scatters shots and slows land units; rain and snow fall, the ground gets wet or snowy and units leave tracks.
- Trees, rocks, wrecks and debris block the line of fire. A blocked tank steps aside to a spot with a clear shot.
- Reclaimables can no longer be destroyed; blasts shove rubble around. New lobby option: rubble blocks paths. Infantry capture is on by default.
- Attack circle: units that are not artillery share out the enemies in it.
- Ctrl-orders: units move in step at the slowest one's speed.
- Overtaker is cheaper (240 mass / 750 energy).
- Lobby: player list is a translucent table; option to show every player's income to all.

Graphics
- New interface theme: Play and Michroma fonts, flat square style, new main menu with title and a rendered backdrop.
- Grass receives shadows; buildings on slopes no longer stretch, plinths and lot slabs removed; flora streams in faster.
- Road markings: a single dashed centre line.

Updates
- Main menu "Check for updates": downloads only the files that changed and a small patch of the program instead of the whole game, installs and restarts. Works from the next release on (this one still has to be downloaded whole).

Fixes
- No crash in the Replays menu after deleting the last replay.

## v0.16.1

Graphics
- Roads redone: more road types - main asphalt, worn and patched asphalt for side streets, concrete slab roads, cobbled streets in old town centres - besides gravel and dirt tracks, and roads now vary in width.
- Sidewalks beside town roads, with a kerb and gutter where they meet the road.
- Lane markings on main asphalt roads: a dashed centre line (solid on wide roads and between the two halves of a divided road) and edge lines where there is no sidewalk; none where main roads cross.
- No roads drawn under water any more.

Maps
- The real-life maps' roads restyled to match: road types by class and by how built up the area is (villages get no sidewalks), sidewalks only as wide as the room to the houses, roads cut off at the waterline.

Map editor
- Road tool: a sidewalk width slider, and the new road types in its list.
- `--editor --roads NAME ..` restyles a saved map's roads the same way (only map.json changes).

## v0.16.0

Gameplay
- Ground attack orders now end after a few volleys (one run for a bomber), so orders queued after them are carried out.
- Blasts now throw trees down and shatter rocks instead of just wearing them away: a blast doing at least `tree_fall` (new rule, 0.25) of a tree's or rock's hit points fells the tree away from the blast, or breaks the rock into rubble. A tree shot through by gunfire falls the way the shot flew. Felled trees lie as charred logs and rubble stays as a low heap: they no longer block sight, give little cover (too low for infantry to hide behind), keep at least a third of their value for reclaiming and are destroyed by further hits. Bushes are still simply shredded.

Graphics
- Trees thrown down by a blast fly: flung up and toppling outwards, stripped and charred, landing as logs pointing away from the blast. Shattered rocks send splinters flying.
- Scorch marks: char darkest at the centre and fading out smoothly, with a singed ring of thrown-out earth round it (darker than the ground, lighter than the char).
- Grass redone: dense blades in clumps that share height and lean, lit with the ground's normal and rooted in the ground's colour so they blend into the terrain, thinning out smoothly with the distance from the view point (no popping), swaying in wind gusts. No grass on roads, asphalt/paving/sand layers, blocked cells or under water, and none where blasts scorched the ground (withered at the edges). Grass no longer rebuilds everywhere whenever a crater is dug (that made it reload every few frames in battles): only the chunks where the ground changed are remade.

## v0.15.11

Graphics
- Scorch marks redone in the style of SupCom / BAR: a soft, lumpy decal with a ragged edge and a faint ash skirt instead of a black disc; the ground texture shows through the char, repeated blasts build up gradually, and the scorch map has twice the resolution.

## v0.15.10

Graphics
- Buildings on slopes: the walls now continue down to the ground on the low side (the model is stretched down to the lowest ground under it) instead of a separate foundation block.

## v0.15.9

Fixes
- OpenGL: the game crashed at start-up at Ultra graphics ("Could not lock adapter context") after Bevy's unused ambient-occlusion shader failed to compile. The OpenGL renderer now asks for fewer storage textures per stage, so Bevy leaves that pass out. 
- Graphics cards with less than 3 GB of video memory (read on Windows) can no longer use the Ultra options: trees, buildings, water and grass are limited to High, with a note in the settings window. On a GT 730 Ultra ran the card out of memory (lost device, "Buffer ... is invalid", then a crash). `LR_NOVRAMCAP=1` lifts the limit; `LR_VRAM_MB=n` overrides the detected size.

## v0.15.8

Graphics
- Buildings on slopes get a foundation block under them, so the low side no longer hangs in the air.

## v0.15.7

Graphics
- Water: the shoreline is a smooth curve at every water setting, with the water thinning out to nothing at the edge
  instead of a hard, stepped line where it met the ground. Foam laps along every shore in a band that follows the coast,
  with a thinner line running in behind it. Shallow water is lighter and clearer, deep water nearly opaque.
- New water level Ultra (also in the Ultra preset): real reflections of the land, units, buildings and sky in the sea and
  lakes, distorted by the waves. It renders the scene a second time at half resolution, so it costs GPU time.
- Building detail Ultra: window glass and bare metal reflect the sky when the camera is close in (they look as before
  from further out).
- The benchmark (`--bench`) measures the water levels too.
- Trees and rocks (Ultra, also in the Ultra preset): branching trees with single leaves and needle sprays, angular rocks;
  grass (Ultra): bent blades and wildflowers. Every unit and building model also gets a simplified mesh shown from further away.

Fixes
- High tree and rock detail lost the graphics device on small GPUs (Vulkan): the detailed meshes are now streamed in
  around the camera only.
- Distance blur stays off under OpenGL, where its shader cannot be built (the 3D view went black).
- Trees and rocks standing under water are removed when a map loads.

## v0.15.6

Graphics
- Twelve new city buildings: shopping mall, hospital and railway station (big), school, hotel, office tower, theatre,
  parking garage, market hall and fire station (medium), police station and filling station (small). The real-life maps
  (Dubrovnik, Liberec, Jablonec, Mostyska, Sudzha, Tokmachka, Frankivsk) got some of them in place of existing buildings
  of the same size (`tools/urbanize.py`): dense centres get malls, towers and hotels, the rest schools, stations and shops.
- Churches differ by theme: Orthodox with gold domes for the village and Soviet maps, a baroque church with a campanile
  for Dubrovnik and a Gothic spire church for Liberec and Jablonec. Grocery stores and apartment buildings got theme
  versions too (four shops, seaside and city tenements, two large apartment blocks).
- Low-poly versions of all the new and themed buildings (flat windows, no balconies, shutters or small props) are used at
  low and medium building detail; High and Ultra show the full models.
- New setting "Distance blur" (a slider, off by default; High preset 40%, Ultra 70%): depth of field that softens what
  lies far beyond the point the camera looks at.

## v0.15.5

Graphics
- Map themes (High): each premade map has a building theme (`assets/data/themes.json`, `"theme"` in map.json): wall and
  roof paints that suit the place (Adriatic terracotta and ochre, Central European pastels, village whitewash, industrial
  greys, Soviet) and the set of house models it uses. Walls are repainted instead of just tinted, so no more white boxes.
- Buildings (Ultra): houses get overhanging eaves and a sill under every window.
- Nine new building models made for the themes (`art/models_themed.py`): Adriatic stone house and town house; plaster house
  and stepped-gable townhouse; log house and whitewashed thatched house; Stalin-era block and a five-storey panel block;
  a flat-roofed block-and-brick house. Maps use them at High building detail through their theme (Sudzha is now Soviet).
- The map editor has a Buildings (theme) dropdown next to the sky.

## v0.15.4

- The Sparky field engineer is gone. Engineer Mk2 now does what it did: it builds sandbags, trenches, field bunkers and
  watch towers (the "Fortifications" category, `built_by: "fortification"`) and carries its riot gun and short-range
  radar. Price up a little (mass 160 -> 190, energy 840 -> 1000, time 800 -> 900). Engineer Mk3 builds fortifications
  too and has the same gun and radar with twice the hit points. The Relaxed preset keeps its plain engineers and still
  has no fortifications.
- Fortifications are listed in the Defence tab of the engineer build menu, with the turrets (the separate tab is gone).
- Bohdana has its own model and portrait.

## v0.15.3

Graphics
- New "Graphics preset" dropdown (Low, Medium, High, Ultra; shows Custom when you change one option). It sets shadows,
  trees and rocks, effects, terrain, sky, buildings, grass and water together.
- New settings Buildings, Grass and Water. The new looks below only apply at High, so the defaults look as before.
- Buildings (High): every neutral building of a type differs in colour, wear and height; textures have mipmaps and
  anisotropic filtering (sharp up close, no shimmer far away). Destroyed buildings leave broken, burnt-out ruins with the
  top knocked off, holes through the walls and soot, instead of a sunk brown wreck.
- Grass (High / Ultra): tufts of grass on grassy ground near where the camera looks (nothing is built while zoomed out).
- Water (High): drifting wave ripples with sun glints, and foam lapping along every shore.
- Trees and rocks (High): shading by height and facing, moss on rocks, trees differ in hue.
- Buildings (High), more: walls and roofs are painted separately (plaster, brick and roof tones within reason), and
  ruins come in six shapes (low and flat, one corner standing, gutted, half collapsed, ragged) with scattered rubble,
  burnt beams and an ash patch.
- Explosions (High effects): hot core and red fireball, a shock ring over the ground, sparks that fall, tumbling chunks,
  and a lingering black smoke column.

## v0.15.2

Rules
- Control points mode: the default starting points per team are now 8000 (were 10000); the lobby field and presets still override it.
- Hailstorm («Град»): new model (radar mast, ammo drums, armoured mantlets, finned barrels with muzzle brakes) and a
  new 3/4 portrait. It now also shoots at ground units and infantry, hits a little harder (14 -> 16 per shell) and its
  guns slew faster (120 -> 180 deg/s, the SAM Trooper's turn 150) with no aim delay (the SAM Trooper's is 0.6 s).
Graphics
- Maps have a sky (map.json `"sky"`, picked in the editor's Ground section): clear day, hazy, overcast, sunset, night,
  cold sky. It is drawn as a skybox, tints the distance haze and sets the sun and ambient light. Every premade map got one.
- Clouds: a drifting layer that only shows when the camera is far up and never covers icons.
- New graphics settings: Sky, Haze, Clouds, and Terrain (bare rock on steep slopes, broad colour variation, wet shoreline).
- Trees and rocks at the highest detail are much richer (pines 86, broadleaf 480, rocks up to 1300 triangles).
Multiplayer
- Games over slow links (Radmin VPN and the like) no longer drop a player as the game starts: the map and starting
  state of a big map are megabytes, and a write that took longer than 5 s broke the connection (on Windows a timed-out
  send leaves the socket unusable). Frames now go out in 16 KB pieces, and only a link that makes no progress for 30 s
  counts as dead.
- A client's messages are written by a background thread: a busy link no longer freezes the game for up to 3 s per
  message.
- A client whose state diverged gets the host's full state once, not again with every fingerprint it sent before that
  state arrived (each one queued hundreds of KB behind the last).
- The lobby sends the map picture (256 KB) only when it changes, not with every change of a slot or an option.

## v0.15.1

Maps
- New map: Mostyska (Lviv oblast), made from Overture Maps data and terrain tiles for the area 49.755-49.833 N,
  23.087-23.213 E. The Sichna runs through the town as a thin river (2.5-3.5 units wide) with 17 crossings: every road
  over it keeps its bridge, and fords are added where crossings would be more than 140 units apart, so no stretch of
  the river is a long wall. 4 players, ~2000 buildings, lakes and ponds, 9 control points (6 in the towns).
- Maps no longer have to be square: a map is any number of cells wide and deep (map.json `n` and `ny`). The map
  editor's "New" row has a depth next to the width ("square" by default); generated maps that are not square are for
  2 players, Flat takes any number. The lobby and game browser pictures and the minimap show such a map centred.
  `--editor --generate NAME 256x160 SEED 2` makes one from the command line. Square maps play exactly as before.

Tools
- `tools/osm_map.py`: `--river-roads` (every road over the river is a crossing, not only those mapped as bridges) and
  `--river-ford-every D` (fords so crossings are at most D apart along the river).

## v0.15.0

Transports
- The T3 Swift is now a winged cargo plane (new model, twin turboprops) that airdrops on the go: Unload (K) over a spot or a dragged circle and it flies straight through without stopping; the cargo falls spread over the circle, each unit let go as the plane passes over its spot, and lands about 2.5 s later (helpless while falling). It scoops up units it flies close over when loading.
- A dragged Unload circle (APC, Stork or Swift) sends the infantry that come out into the free buildings in it, nearest first; those left over, or all of them where there is no building, stay spread out over the circle. A plain click unloads as before.

Units and balance
- The Crony is a tier 1 unit.
- Unit categories: anti-air, artillery and transport tags.
- AT troopers fire from inside buildings (a weapon hold no longer counts them as unsettled).

Maps
- Jablonec has about twice the buildings (Overture data; `tools/graft_buildings.py`); the lobby lists an adaptive map once, as its variant with the most starts; Tokmachka's control points were rebalanced (a home point per start, one between each pair of neighbours, one in the centre).

Interface
- Camera: pan at the screen edges, a slightly faster wheel zoom.
- Icons for every unit in the mod's style (3/4 view, white glow); F1 help wraps lines to the box so long translations fit.
- The lobby lists an adaptive map once, as its variant with the most starts (Jablonec 8 players, Liberec 8, Frankivsk 10, Frankivsk mini 6), not once per player count. With fewer players, leave slots empty: the deposits of empty starts are still dropped.
- Jablonec has about three times the buildings (about 1830 instead of 600 plus landmarks), most of all downtown, which is now packed block by block like the real centre. Buildings come from Overture Maps data for the same area, and the streets are rebuilt: side streets in town are narrow lanes between the buildings instead of wide empty strips. Terrain, deposits, starts and control points are unchanged (`tools/graft_buildings.py --roads`, `tools/fill_town.py`, `osm_map.py --town-streets`).

## v0.14.1

Performance (late game, maps with towns)
- Working out who sees whom, the costliest part of each simulation tick on town maps, is about 40% cheaper over a game
  on Liberec and Jablonec (8 players): radar sight lines skip ground they pass high above, radar sight lines between two
  ends that stay put are kept longer, and who sees a neutral building is worked out every half second instead of every
  tick (a town building can show up to 0.4 s later). Building the per-tick unit list is about 30% cheaper.
- Remembered buildings' models are only updated when something changes, not every frame; the HUD no longer checks
  every unit against every unit inside a transport or building each frame.

## v0.14.0

Maps
- Adaptive maps (SupCom style): Frankivsk, Frankivsk mini, Liberec and Jablonec are one map each, with a way to play per player count; deposits belong to a start and are only there when that slot is played. The lobby lists each variant.
- Small village houses (khata, cottage, dacha, farmhouse...), used on real-life maps, mostly Tokmachka.

Units
- The Slavuta floats and crosses water of any depth.
- The Zaporozhets and Hetman take MediumTank armor (the APC armor class is gone).
- Scavengers: wrecks of revived units, and of killed revival sites, cannot be revived again for 60 s.

Combat
- Direct-fire units with no line of fire step to a spot with a clear shot, and recheck the lane right before firing.
- Scorch marks are a solid charred core, charcoal at up to 90% opacity.

Infantry capture
- Infantry cannot capture buildings with no function (pylons, towers); turrets and empty bunkers can be taken, and field bunkers and watch towers act like map buildings.

AI
- Idle transports lift units on long walks, parked transports count as free, and captures go for turrets and empty bunkers.

Interface
- The host can change the game speed with a slider in games of AIs only.
- Benchmark / `LR_PROFILE`: no GPU pass timing on DX12 unless `LR_BENCH_GPU=1` (the device was lost on an RX 5700 XT).

## v0.13.1

Maps
- New map Tokmachka (up to 4 players): the Mala Tokmachka - Robotyne - Verbove area of the Zaporizhzhia front, from real terrain, roads and buildings, without rivers, with neutral trench lines, sandbags and four bunkers after the real positions (hostile ones made neutral, more trenches in the north). `tools/tokmachka_works.py` adds the field works.

## v0.13.0

Controls
- Pings and map drawing: with nothing selected, right double-click pings and right-drag draws on the map, in your colour, shown to your team.
- Attack circle: infantry storm every enemy-held building in it, the rest shell the area; area ground fire now covers the circle evenly.
- Enter-building orders (click and circle) also work on buildings in the fog.
- Move orders spread out planes too.
- Land transports can be queued pre-filled: a loadout picker, and the factory builds the riders into the carrier.
- Factory build menu has tabs by unit kind (troopers, tanks, AA, radar, engineers, others).

Combat
- Machine-gun vehicles (tanks too) keep moving on attack-move, and gunships and machine guns no longer freeze for the salvo after a shot; a new order cuts a weapon hold short.
- Idle armed planes keep attacking targets around them (bombers take ground targets first).

Interface
- Lobby: slot, team and colour dropdowns, move players between slots, 10000 default points, "AI reclaims trees and rocks" is a preset switch.
- Interface scale setting for menus, HUD and editor; the replay bar sits at the bottom right of the minimap.
- Anti-tank icons use a horizontal line, the Sniper Trooper a scope; neutral building icons are drawn beneath unit icons.
- Preset editor: player colours in one wrapping row.

Sound
- The game has its own audio output on a thread that reopens the device after it fails; no more ALSA error spam on Linux.

## v0.12.9

Performance
- Late-game lag on maps with towns: working out who sees and who has whom on radar was most of each simulation tick.
  Radar sight lines between two ends that stay put (radar towers, buildings, parked units) are now worked out once
  instead of every tick (most of them went to the neutral town buildings), and every unit only looks at the viewers that
  can reach it. That part of the tick is 40-60% cheaper on the town maps (Ivano-Frankivsk City, Liberec 8 players), with
  exactly the same results.
- Bevy's fixed timestep, which nothing in the game uses, no longer runs several times a frame when the frame rate drops.

Tools
- `longrange --bench [minutes]`: a benchmark. AIs play every slot, the game runs flat out to that minute (25 by default),
  then the camera goes to the biggest crowd of units and every graphics setting is measured in turn: frame rate, frame
  time and its slowest 1%, main and render thread time, GPU time per render pass (Vulkan / DX12). The report is written to
  `bench-*.txt` in the settings folder; the settings themselves are not changed. `LR_MAP=name` benchmarks a premade map.
- `LR_PROFILE=1` in a game writes a `profile:` line to `longrange.log` every 30 seconds (frame rate, where the frame time
  goes, the costliest simulation parts); with `--selftest` it now prints the cost of every report interval as well.

## v0.12.8

The Sudzha duel map now has its river: the Sudzha runs north to south through the town and its winding course, with the
town's three road bridges (Lenin Street, 1 May Street and the northern main road) as the only crossings, so the two
bases lie on opposite banks. The other streams (Loknya, Smerditsa) stay dry: a map has one water level.

Tools
- `tools/osm_map.py --river NAME` works with the Overture source too (rivers, streams and canals as named lines, flagged
  road and rail bridges as land crossings).
- A river that leaves the map is cut at the map edge. It used to stop at the last vertex inside, which left a land strip
  round its end that units could walk round.

## v0.12.7

New map: Dubrovnik 1991 (4 players): the city as it stood before the Franjo Tudman Bridge, from Lapad in the west to
Ploce in the east with Srdj and Fort Imperial above it. Two bases at each end, every control point in the city.

Tools
- `tools/osm_map.py --source overture` makes maps from Overture Maps data when the Overpass servers are not available
  (`tools/overture_src.py`). New options: `--sea` (coasts), `--drop-bridges` / `--drop-names` (maps of the past),
  `--cp-area`, `--cp-town`, `--outpost`.

New map: Sudzha (duel): the Russian border town on the Psel with the villages around it, made from real map data
(8 km, the whole town from its west end to its eastern quarter). Bases on the west and east sides, control points in the
town and the villages. Where the open data had streets but no buildings (the north and west), small houses were added.

Tools
- `tools/osm_map.py --infill S,W,N,E` adds made-up small houses along residential streets where no real building stands.

## v0.12.6

The last box models are gone. Hit boxes of the changed buildings follow their models, so everybody in a multiplayer
game needs the same version.

Changed
- New models for the Faust SAM site (a trainable four-canister launcher with its own search radar), the radar towers
  (lattice masts with rotating antennas, one more per level), the watch tower (timber legs, ladder, planked cabin),
  sandbags, trench pieces and the field bunker (a sandbagged concrete pillbox), and for the map's refinery, fuel tank,
  power pylon, communications mast, water tower and old bunker.

## v0.12.5

New models in the style of the Long Range Tank units and the Mining Town buildings. Hit boxes changed with them, so
everybody in a multiplayer game needs the same version.

Changed
- New models in the style of the Long Range Tank units and the Mining Town buildings replace everything the game borrowed
  from stock Supreme Commander: factories (corrugated sheds and hangars with landing pads), mass extractors (oil
  pumpjacks that nod while they work), power plant, storages, AA gun, engineers, Sparky, engineering station (a tower
  crane), all aircraft, and the city buildings (panel apartment block, research institute, town hall, palace of
  culture, office tower, farm, brick works). The armoured carriers have real models instead of boxes.
- Units that were another unit's model scaled up now look their own: the T3 factories, Phalanx, Cyclone, Harrier, Dove,
  scavenger, Bastion, Hailstorm, Skylance, UC-02R/03R, AT/Sniper/SAM Trooper and Commander.
- Reactive armour is visible: bolted bricks on the Bastion and the Hetman.
- Hit boxes follow the new models (most buildings now fill their footprint).

Added
- Map editor: buildings and units can be placed for a player slot (the owner picker shows the slot colours); they
  belong to whoever plays that slot and are left out when the slot is empty.

## v0.12.4

One download per platform: the map editor is now inside the game program. The simulation is unchanged from v0.12.3.

Changed
- The map editor is part of the game program: "Map editor" in the main menu opens it in its own window
  (or `longrange --editor`; the command-line jobs are `longrange --editor --generate/--scatter/--points ...`).
  A release now has one archive per platform instead of two, with one copy of the program and of `assets`,
  about half the download and disk space. The separate `lr-editor` program is gone.

Fixed
- The Windows release build failed while packing the archive.

## v0.12.3

Infantry now take buildings by themselves when the lobby option "Infantry capture buildings" is on. The simulation changed
(only with that option on), so everybody in a multiplayer game needs the same version.

Changed
- With "Infantry capture buildings" on, no order is needed: idle infantry, and infantry on a move, attack-move or patrol
  that are not shooting, take an unguarded capturable building within 12 by themselves (houses, bunkers and trenches keep
  working as before: stormed or entered, never captured). Attack-moving infantry no longer stop to shoot down a building
  they could take. New rule `infantry_capture_reach` (12) is in the preset form.

Fixed
- A crash when infantry riding a garrison or armoured carrier died in the same moment as the building or vehicle they were
  being thrown out of.

## v0.12.2

Your own presets and downloaded maps now survive new versions, and settings are safer against damage. The simulation is unchanged.

Changed
- Game data presets you make or keep from a host's game, and premade maps downloaded from a host, are stored in the user
  folder next to `settings.json` (`presets`, `maps`), so a new version keeps them. Presets shipped with the game stay in `assets`.
- A damaged `settings.json`, or one setting of a type another version changed, no longer resets every setting: only that
  one is dropped. Settings are written through a side file so a crash cannot leave half a file.
- Release bundles contain `uninstall.sh` (Linux) / `uninstall.bat` (Windows): they delete the user folder (settings,
  replays, presets, downloaded maps) after asking and say which game folder to delete.

## v0.12.1

Replays, a tabbed settings window, settings that survive new versions, and a fix for queued buildings. The simulation changed slightly (queued buildings), so everybody in a multiplayer game needs the same version.

Added
- Replays: every game is recorded (setting "Save a replay of every game", on by default) to the `replays` folder
  next to `settings.json`. Main menu - Replays lists them (date, map, players, length, result, version); Watch plays
  one back with pause, a speed slider (x0.25 to x32), a time line to jump forwards and back, and a choice of seeing everything
  or what one player saw. Replays of another game version may play back differently (shown in the list and
  during playback).
- Double-clicking an occupied house selects every occupied building on screen.
- Lobby option "Infantry capture buildings" (off by default): infantry take over enemy and neutral buildings other than
  factories, garrisons and field works (right-click, or the Capture button), free of energy, in 20 s per man (several
  men share it), but not while an armed enemy unit stands within 15 of the building. The zone AI captures unguarded
  buildings with up to 4 infantry. Rules `infantry_capture_secs` and `infantry_capture_guard` are in the preset form.

Changed
- Settings and logs are kept in your user folder (`%APPDATA%\LongRange`, `~/.config/longrange`, `~/Library/Application
  Support/LongRange`; `LR_CONFIG` overrides it) instead of next to `assets`, so they persist across versions. An old
  `settings.json` is imported on the first start.
- The settings window is split into General, Graphics, Interface and Sound tabs.

Fixed
- Engineers skip a queued building whose site was destroyed instead of rebuilding it.

## v0.12.0

New ways to order infantry and find idle units, and many balance changes. Unit data and game rules changed, so
everybody in a multiplayer game needs the same version.

Added
- Dragging a Load circle with infantry selected sends them into every building in it: own and empty buildings
  are filled, the nearest man to the nearest building, and buildings enemy infantry hold are stormed first.
- Idle factories button (next to the idle engineers one), with a list of factory types: click selects one,
  double-click selects all.
- Setting "Infantry enter nearby buildings" (off by default): idle infantry walks into an empty or own
  garrisonable building close by.

Changed
- Weapons shoot enemy engineers (and other mobile builders) before buildings: a gun shooting a building switches
  to an engineer that comes into reach.
- The hotkey preset setting is back: the default keys are the default again, the FAF alternative keymap can be
  chosen in the settings.
- Idle engineers button: click selects one, double-click selects all.
- Land transports (APCs) take infantry only. In air transports a vehicle takes 4 slots and a trooper 1, so a
  Stork lifts 2 vehicles or 8 men.
- Terraforming is off by default (in the built-in data and the Relaxed preset); presets can switch it back on.
- AT Trooper and SAM Trooper carry 6 rounds (were 3 and 4).
- Pike Mortar shells scatter much more (spread 0.6 -> 5 degrees).
- Engineers (T1-T3, Sparky) and the Buggy are bigger, about the size of their tier's tanks; their hit boxes grew
  with them.

## v0.11.3

The skirmish AIs use buildings, transports and amphibious carriers far more, and artillery can be found by radar.
The game rules changed (a new switch), so everybody in a multiplayer game needs the same version.

Added
- Counter-battery radar (rule switch, on by default): while a mortar or howitzer shell flies inside an enemy's
  radar range, the gun that fired it shows on that enemy's radar, so long guns can fire back. Mortar spam now
  gives itself away.
- Hovering a transport or a garrison building in sight shows how many of its slots are taken.

Changed
- AI infantry that is outnumbered, hurt or under artillery fire takes shelter in the nearest building.
- AI landings: a party of infantry is flown or driven to buildings near the enemy or ahead of the attack and holds
  them. On maps with rivers the AI builds an amphibious carrier and crosses the water instead of using the bridges.
  The Rusher lands most often.
- The AI runs down enemy artillery that shells its zones, rally point or army.
- The AI no longer tries to build again and again on a spot where building failed (the engineer could not build
  there, died there, or the site was destroyed); such spots are left alone for a while.
- AI factories no longer keep producing in a full mass stall.

## v0.11.2

Transports get ferry routes, and the Pike-G Gauss Turret is retuned. Unit data changed, so everybody in a
multiplayer game needs the same version.

Added
- Ferry routes for transports (SupCom style, key F): the route is a loop with a pick-up beacon and a drop point.
  Units right-clicked onto a beacon wait there, the transports load them and carry them across, over and over.

Changed
- Units keep their queued orders through a transport ride: what was queued behind boarding is carried out after
  they are set down.
- The Gauss Turret is now the Pike-G Gauss Turret (derived from the Pike Mortar), range 90 -> 105.

## v0.11.0

The skirmish AIs (every type except Simple) play with the newer game features and fight as one army. The game
rules and unit data are unchanged, but everybody in a multiplayer game still needs the same version.

Changed
- Attacks advance in bounds: the army waits at each step until most of it has arrived, so fast units no longer
  run ahead of slow ones, and spotters with binoculars walk in front. A lone scout no longer halts the march.
- In a fight the army forms a crescent round the enemy (the wings hit side armour), and direct-fire guns
  concentrate on one target at a time, only as many as it takes to kill it quickly.
- Production answers what the enemy fields: damage against its armour classes, how little of its damage the
  unit's own armour takes, reactive armour against missile users. Infantry is built in proportion to how useful
  it is against the enemy.
- The AI garrisons buildings: near its rally point, and in the towns its attack passes through (before, it
  only looked near its base and almost never garrisoned anything).
- A field engineer digs a trench line with sandbags and a bunker at the rally point; waiting infantry uses them.
- APCs and infantry fighting vehicles ferry waiting infantry up to the attacking army.
- Infantry storms enemy-held buildings and trenches it clearly outnumbers.
- Suicide drones are sent at the most valuable enemy vehicles, as many as each kill takes.
- No extractor upgrades while the enemy army is much bigger.

## v0.10.3

Balance changes to the standard game. Not compatible with v0.10.2 in multiplayer: everybody needs this version.

Changed
- Overtaker M1 moved from T1 to T2.
- Crony M1: 530 hp (was 500), reloads in 3.5 s (4), aims in 0.8 s (1), turret turns 22 deg/s (15).
- Bastion is now a Crony with reactive armor and marginally better stats: 620 mass (1300) but 6000 energy, 680 hp,
  220 damage at range 85, the Crony's speed and turret, a slightly smaller model.
- Robin: its guided missile does 900 damage (500), enough to kill a Crony or an Overtaker head on in one hit.
- Dragoon ARV: armour-piercing autocannon.
- Faust SAM: reloads in 12 s (25).
- Hetman: close to the Zaporozhets but a little dearer, 330 mass / 4000 energy (650 / 6500), 750 hp (1000), a
  lighter twin machine gun; keeps its reactive armor.
- Pike Mortar: 300 mass / 1500 energy (220 / 1200), blast radius 4 (5).
- Power Plant: 300 mass / 2400 energy (450 / 3600), Solar Field: 800 / 6000 (1200 / 9000): T2 and T3 power now give
  clearly more energy for the mass than windmills.
- Finished sandbags and trench pieces belong to nobody: cover for every side.
- Crony and Bastion icons carry a bar (heavy tank), the Overtaker keeps the plain one.

## v0.10.1

Only the Relaxed data preset changes; the standard game is the same as v0.10.0. Everybody in a multiplayer
game still needs the same version.

Changed (Relaxed preset)
- No armour: every unit takes every damage type in full, armoured vehicles take splash like anything else, and
  where a shot hits the hull (front, side, rear) no longer matters.
- No reactive armour on the Bastion and the Hetman.
- No combat engineer: the Sparky is gone, and with it everything only it built (sandbags, trenches, the field
  bunker and the watch tower).
- Infantry can no longer enter buildings (houses, civic and industrial buildings, bunkers). Carriers and air
  transports still take them.

## v0.10.0

Not compatible with v0.9.0 in multiplayer: everybody needs this version.

New
- Three more armoured carriers alongside the Tavria, built at the land factory:
  - Tavria (T1): now a light, fast, cheap carrier for 4 units, 220 hp;
  - Slavuta (T2): amphibious carrier for 6 units - drives along the bottom of rivers and lakes up to 4 deep,
    where shells and guns cannot reach it (slower under water);
  - Zaporozhets (T2): infantry fighting vehicle for 8 units, 700 hp of heavy armour, with a roof machine gun;
  - Hetman (T3): heavy infantry fighting vehicle for 10 units, 1000 hp, reactive armor like the Bastion's
    (its first four missile hits lose three quarters of their damage) and a twin machine gun.
- Infantry riding a land carrier bail out alive (hurt) when it is destroyed.
- Unit tooltips show "Amphibious"; the preset editor has an "Amphibious" switch for land units.

Changed
- Armour shrugs off small arms: rifles and machine guns (new damage type SmallArms) do a tenth of their damage to
  every armoured vehicle. They also do less to buildings (0.6) and the commander (0.5), like machine guns did before.

## v0.9.0

Not compatible with v0.8.0 in multiplayer: everybody needs this version.

New
- T2 Dove suicide drone: a cheap flying bomb (70 mass, 40 hp) that dives into its target with a 180-damage
  warhead. Four kill an Overtaker; anti-air with radar cover shoots most of them down on the way in.
- Sandbags and trenches can be built along a line of any shape: draw it with the right mouse button.
- Right-clicking a trench with infantry selected spreads them over all of it.
- Troopers heal by themselves, back to full health in about two minutes.
- "Relaxed" data preset, for a calmer game (pick it in the lobby under the data preset). It keeps the core -
  long range, slow aim, scouting and radar decide who shoots - but drops the hidden rules and softens the rest:
  - no friendly fire; trees, rocks, wrecks and buildings no longer block sight (hills still do), and units see
    everything within 12 (was 6); troopers are seen as soon as they are in view (no spotting delay);
  - mobile units have 1.3x hp, the commander 1.6x;
  - armor angle matters less (front 0.75, rear 1.25 instead of 0.6 / 1.5);
  - unlimited missiles for the AT and SAM Troopers (no rearming); shorter set-up times: AT Trooper none, Pike
    Mortar 1.5 s, Bohdana 3 s;
  - start with 1000 mass / 6000 energy (was 650 / 4000); an energy stall slows mass much less; radar costs half
    the upkeep and blips stay 25 s (was 10);
  - falling debris hurts nobody, units thrown out of a destroyed building take less damage, and control points
    drain at half the rate.
- Hotkeys: Ctrl+R shares the selection's queued orders out among the selected units (as in FAF); `/` selects
  the nearest extractor of the lowest tier, Shift+`/` adds the next one.

Changed
- Direct-fire guns follow the shell's real arc: they aim higher at hull-down targets and hold fire instead of
  shooting into a hill, a building, a neutral unit or (with friendly fire) an own unit in the way; they then
  pick another target in the clear. Units on an attack order or attack-move close in when none of their guns
  has a clear shot. Shells also fly the arc they were laid for (they used to drop a little short).
- Splash damage: a shell does full damage only to the unit it hits. Others in the blast take less, fading to
  nothing at its edge: 40% at the centre for direct-fire guns, all of it for artillery, bombs and missiles.
  Armored units take half of any splash, death blasts included.
- Hit boxes follow the models: every unit is hit as a box of its model's shape (without gun barrels) instead of
  a padded cylinder, so low, long tanks are harder to hit from the front. Aircraft are at least 0.6 in every
  direction.
- Sandbags: 1000 hp (was 250). They now shelter from shots coming from any side, and infantry take cover
  behind anybody's sandbags.
- Bastion: 800 hp (was 1400), 12000 energy (was 6000).
- Porter interceptor: damage 22 (was 25), turn rate 80 (was 85), so Harrier fighter-bombers beat as many
  Porters; three Porters (the same mass) still beat two Harriers.

Under the hood
- `tools/blend.py` exports Blender models for the game (parts, animations, team/light/dark/metal materials,
  `--watch` re-exports on every save); see `tools/README.md`.
- Releases are built and published by GitHub Actions when a version tag is pushed (`.github/workflows/release.yml`).
- `tools/relaxed_preset.py` makes the Relaxed preset from the built-in data; run it again after the data changes.
- `tools/model_bounds.py` compares model bounds with the units' JSON size and hit box.
- Preset editor: new unit setting "Regeneration (hp/s)", rules `splash_direct` / `splash_armored`, weapon
  settings `splash` and `suicide`.

## v0.8.0

Not compatible with v0.7.1 in multiplayer: everybody needs this version. The game list does not show games of
older versions, and older versions do not see 0.8.0 games.

New
- Game browser: "Join game" lists the games on your network in a table with the map picture, players, preset,
  host and ping. A game of another version shows as such. Joining by address is on the same screen.
- After joining a game you keep the host's map and preset: the map goes to your maps, the preset to your presets
  (with a number added when you already have a different one of that name). The lobby says whether the map and
  data are already here or will be downloaded.
- Ukrainian translation. Pick the language in Settings; it switches at once. Every text in the game and the
  map editor now comes from `assets/lang/en.json` / `uk.json`, so more languages can be added.
- New units (thanks to Sadsaltan):
  - T3 Bastion heavy tank with explosive reactive armor: its first four missile hits lose three quarters of
    their damage, and a full repair replaces the tiles.
  - T2 Hailstorm (flak, aircraft only) and T3 Skylance (SAM with its own radar, aircraft only): mobile
    anti-air beyond the T1 MBFAG.
- Armor depends on the angle a shot hits from (thanks to Sadsaltan). Armored units take 0.6x damage head on,
  1x from the side and 1.5x from behind. The steeper a shell falls, the less the angle counts.
- Limited ammunition (thanks to Sadsaltan): the AT Trooper carries 3 missiles, the SAM Trooper 4. Spent rounds
  come back one a minute and cost mass (25 / 20 per round). The selection panel shows the rounds left.
- Storming (thanks to Sadsaltan): an attack order on a building held by enemy infantry storms it, like a
  right-click does. Trenches held by enemy infantry can be stormed the same way.
- Buildings block sight (new switch "Buildings block sight", on by default). Infantry inside a building still
  look out from its roof.
- Holding Shift shows the order queues of all your units.
- Right-click the ground with an occupied building selected: its infantry leave and move there.
- Mass overflow makes the mass bar blink, with a warning sound.
- Graphics setting "Units under icons": where a unit shows as its strategic icon, its model is not drawn.
  Faster with big armies. Trees and rocks now switch to a simpler model in the distance.
- Ivano-Frankivsk maps, ported from the Forged Alliance adaptive map: 8 and 10 players, and the city map for
  4 and 6 players.

Changed
- Longer tank guns: Overtaker 60 (was 45), Crony 80 (was 60), Bastion 90 (was 70). AT Trooper 95 (was 70).
- The AT Trooper sets up before firing (3 s) and holds still after each shot.
- Swift assault transport moves to T3 and carries 8, like the Stork (thanks to Sadsaltan).
- The Hornet gunship shoots infantry first (thanks to Sadsaltan).
- Renamed units: Mule APC -> Tavria, Cyclone-L -> Porter, Cyclone-H -> Cyclone, DA1 Railgun -> Dart Railgun,
  Skyspear SAM -> Faust SAM, DA3 Railgun Battery -> Phalanx Railgun Battery, M1 Heavy Battery -> Bertha
  Heavy Battery.
- The "Compatible" renderer option is gone; the full renderer is always used (thanks to Sadsaltan).

Bug fixes
- A building can no longer be placed on a queued build site.

Under the hood
- `tools/scmap_map.py` ports Supreme Commander maps (`.scmap` + `_save.lua`).

## v0.7.1

Not compatible with v0.7.0 in multiplayer: everybody needs this version.

New
- Weapon target priority. Cannons and anti-tank missiles shoot armored units (tanks and other heavy vehicles)
  first. Machine guns, rifles and riot guns shoot infantry first. If nothing of that kind is in range, they
  take the nearest enemy as before. Presets can set this per weapon ("Target priority") and give units the
  new `armored` category.
- Lobby observer slots (up to 8). Use "Watch instead" to watch, and "Take a slot" to play again. A player who
  loses their slot when the host picks a smaller map now becomes an observer instead of being kicked.
- Graphics setting "Neutral buildings: Show icons". Off, neutral map buildings show only their models at any
  zoom. A building someone garrisons still shows that player's icon.

Changed
- AT Trooper and SAM Trooper no longer have binoculars (the Trooper and Sniper Trooper keep theirs).
- Infantry hitbox is back to the size of the model (0.625 x 1.5 instead of 0.3 x 1.3), so infantry is
  easier to hit.

Bug fixes
- Shots and blasts never hurt the unit that fired them or its garrison. With friendly fire on, every tank
  shell used to hit its own tank, because the muzzle sits inside the tank's hitbox. Shots also pass
  through your own units close to the muzzle.
- AI: attacks no longer turn back at the rally point when a long-range battery covers it. Units stuck on
  attack-move far from the rally point are called back.
- AI: when an enemy is defeated, the AI now expands into that enemy's half of the map.

Under the hood
- `--combattest LR_TEST=tanks`: equal-mass duels of tanks against their counters, in the open and in woods.
- Log files are no longer tracked by git (thanks to Sadsaltan).

## v0.6.1

Bug fixes:

- Host no longer resigns when a client left (main.rs, session_update). Commands left over when no tick was due were put back into LocalCommands, which made them the host’s own. A leaver’s Resign then killed the host’s commander — most frames have no tick due. They are now held in Session.held with their player.
- Capturing engineer no longer repairs its target (systems.rs, build_progress). Builder.work is also the capture target, so a damaged enemy got repaired, and an upgrading enemy building got its upgrade paid for. Builders now only work for their own team; Assist on another team’s unit pops.
- Missiles no longer follow targets indoors. A missile with no blast radius still hit a unit that had boarded a transport or building. Missiles now lose such a target, and an Attack order on it ends.
- Fixed platform-dependent maths. MapData::generate used std sin_cos (while scatter_features already used fm for this reason), and brain.rs used std powf. Both now go through libm, so a seed gives the same map and AI choices on Linux and Windows.
- Simple AI no longer iterates in ECS order (ai.rs) while drawing from its RNG. It now goes by unit id like everything else.
- Fixed data loader gaps (data.rs). The loader now rejects:
 - a playable faction without a commander (it could never be defeated, and Resign did nothing);
 - an upgrade to a different footprint or a non-structure (the host’s occupancy grid would differ from a client’s after rollback);
 - hp or cost.time of 0 or less.

## v0.6

Not compatible with v0.5.4 in multiplayer: everybody needs this version.

New
- Five new AI types, built on ideas from the Forged Alliance AI mods M27, M28 and RNG. Click an AI slot in
  the lobby to go through them (hover it to read what the type does):
  - Zones (after M28): takes and holds the map zone by zone, keeps scouts on every zone, sends help to
    allies' zones.
  - Overseer (after M27): changes its strategy with the situation - early rush, eco and tech, air, turtle,
    all-in on a hurt commander.
  - Adaptive (after RNG): expands wide, raids extractors, builds what counters the army it has seen.
  - Rusher: many factories, cheap units, early and constant attacks.
  - Turtle: turrets, radar and long range guns; techs up and attacks late.
  The old AI is still there as "Simple".
- The new AIs play by what their team sees and has on radar (they remember buildings like your ghosts), scout,
  build radar and bring mobile radar with the army, gather before attacking and fall back from fights they
  are losing, keep longer guns out of reach of shorter ones, shell remembered buildings with artillery, raid
  with fast units, defend zones under attack, answer aircraft with anti-air, upgrade extractors and radars,
  and reclaim wrecks.
- They also use scavengers (reviving the wrecks in the zones they hold), put waiting infantry into buildings
  near their front and their base, and fly air transports: engineers to islands with free deposits, army
  units to an enemy they cannot reach by land, raiders to far-away extractors. Cut off by water, they switch
  to aircraft.
- `--skirmish` starts against three different AI types.
- Graphics setting "Remembered buildings: Show models in the fog". Off, buildings you have lost sight of
  show only their icons, no models.

Changed
- The "Map icons from zoom" slider goes much further out (camera distance 100 to 2500, steps of 100).

Performance
- The simulation tick is much faster: a 10-AI test game went from 2.2 ms to 0.8 ms per tick, and the
  slowest tick from 17 ms to 10-12 ms (sight lines and path searches now use several cores, with the same
  results on any number of threads).

Under the hood
- A unit's components are now listed once (`unit_state!`) and snapshots, rollback and joining are generated
  from that list, so a new component can no longer be forgotten in one place and desync netplay. (Thanks to
  Sadsaltan for this and the speed-up.)
- `--selftest` knows `LR_AI`, `LR_TEAMS`, `LR_POINTS`, `LR_COMP`, `LR_MOAT` and `LR_PROFILE=1` (time per
  system).

## v0.5.4

Not compatible with v0.5.3 in multiplayer: everybody needs this version.

New
- Control points are part of the map now, like the start positions. The map editor has a "Control point"
  tool (left click places one, right click removes it, "Auto place" puts them where a game would) and
  `lr-editor --points NAME` gives a saved map its points. All premade maps come with their own points;
  a map that has none still gets them placed automatically.
- The lobby map picture shows the control points in control points mode.

Changed
- The starting points of a control points game are typed in the lobby (any number) instead of picked
  from a list. Default raised from 400 to 1200.

## v0.5.3

Not compatible with v0.5.2 in multiplayer: everybody needs this version.

New
- Scavengers can assist: they help another scavenger revive or reclaim, and help build a revived wreck. On
  area reclaim and revive orders they gang up on nearby targets a teammate is already working on.
- A remembered enemy building that was destroyed while nobody on your team could see it looks dim, with a
  faded icon. Preset switch "Dim destroyed remembered buildings" (on by default).

Changed
- Engineers can no longer help build a revived wreck (only scavengers can).

## v0.5.2

Compatible with v0.5.1 in multiplayer (the host sends the map, so v0.5.1 players can join a game on the
new map).

New
- Enemy buildings you have seen keep their 3D model when they go out of sight, shown as last seen.
- New map: Liberec and Jablonec, the two towns and the land between them made from real map data, for 4
  players (512 cells). The towns' streets, the river with its bridges and culverts, and the villages
  around them.
- `tools/osm_map.py` (maps of real places): `--river`, bridges and culverts where roads cross water,
  `--village`, and better town streets.

## v0.5.1

Not compatible with v0.5.0 in multiplayer: everybody needs this version.

New
- Radar levels and stealth. Radars come in three levels and units have a stealth level: T2 aircraft
  (Harrier, Hornet, Stork, Swift) are found only by T2 radar or better, the Delivery Boy and the Cyclone-H
  only by T3 radar, and infantry never show on radar. Radar Tower Mk2 and Mk3 (build them, or upgrade a
  tower with U) and the UC-02R and UC-03R mobile radars reach further and find stealthier units, at a
  much higher running cost. The Skyspear SAM's own radar is T2. Range rings are drawn per level (blue,
  violet, orange).
- New units: Cyclone-H (T3 heavy interceptor with its own T3 radar), DA3 Railgun Battery (T3 anti-air
  battery with its own T3 radar) and Swift (T2 fast assault transport: twice the Stork's speed, four slots).
- Binoculars: troopers, AT and SAM troopers see 140 far in a narrow 20-degree cone beyond their round
  vision. The cone scans the front, turns to a radar contact in range, and locks onto an enemy and follows
  it. Selected units show their cone (brighter while locked).
- Storming buildings: infantry sent into a building held by enemy infantry fight them at the door and move
  in once it is cleared. Riflemen beat AT and SAM troopers inside; in an even fight the defenders win.
- Garrisoned infantry see 1.3x further and all round from the roof, and take 4% of every hit on their
  building.
- Ground textures: maps are painted in layers (grass, meadow, forest floor, dirt, mud, sand, snow, ice,
  stone, gravel, paving, asphalt and more) with ragged borders, plus roads. Random maps get a terrain type
  (lobby option "Terrain") and dirt tracks; generated towns get paving and asphalt roads. Explosions scorch
  the ground. The map editor has a Ground section (layers, painting, auto paint) and a Road tool.
- Host migration: when the host leaves, the game goes on. The next player takes over as host and the
  others reconnect to them. A player who leaves resigns and the others play on.
- Model animations from the mod: troopers and the commander walk, engineers unfold to build, factories and
  pumps play their upgrade, pumps work, the engineering station opens its doors, the Bohdana unpacks, the
  Stork folds its legs, the air factory platform rolls off.
- The Stork uses the mod's transport model.
- Everything the game and the editor log goes to `longrange.log` / `lr-editor.log` next to
  `settings.json` (the run before as `*-previous.log`), crashes with a backtrace: send it along with a
  crash report.

Changed
- The Pike Mortar and the Bohdana fire only when standing still, and stay put for 3 s / 5 s after each
  shot.
- The Bohdana costs 1400 mass / 12000 energy (was 4500 / 40000).
- Mass Pump Mk2 and Mk3 can be built directly by T2 / T3 engineers (upgrading still works).
- The Flak Trooper is gone.
- The AI leaves out units and buildings whose upkeep its income cannot carry.

Fixed
- Windows: Alt+Tab out of the game could stop it drawing or crash it (DirectX 12).

## v0.5.0

Not compatible with v0.4.1 in multiplayer: everybody needs this version.

New
- Debris: buildings that take a hard hit drop pieces of debris next to their walls, and a destroyed
  building spills more around its wreck. Pieces fall, hurt units they land on, can be reclaimed like wrecks
  and are worn down by shells; big ones block sight. Their mass comes out of the building's wreck, so
  nothing is gained by damaging and repairing a building.
- Settings: Effects (Low / Medium / High). Low is for slow graphics cards: debris appears where it lands
  instead of falling, explosions are smaller and give no light.
- Cover: trees, rocks and wrecks soak up part of every shot that passes through them, and wear away under
  fire. Infantry move into cover on their own, on the far side from the enemy.
- Garrisons: infantry can occupy most civilian buildings and the bunker (right-click it), fire from the
  roof and see from it. A map building belongs to whoever holds it; when it falls, the troops are thrown
  out hurt.
- New units: Flak Trooper (T1, anti-air), AT Trooper and SAM Trooper (T2), the Harrier fighter-bomber and
  the Skyspear SAM site.
- Bombers aim like in SupCom: the stick is released so it lands on the target, moving targets are led,
  and a bomber flies on and comes round for another run.
- New map: Jablonec, made from a real town (`tools/osm_map.py` makes maps of real places).
- Mouse cursors show what a click will do (move, attack, reclaim, capture, load...).
- While giving a reclaim or revive order, the HUD shows what the circle or the thing under the pointer yields.
- Lobby: option "Neutral and hostile buildings known from the start"; the lobby lists the rules a preset
  switches off.
- Game data presets: a form with a field and a tooltip for every setting (the raw JSON is still there),
  and switches to turn off terraforming, craters, wrecks and the sight and radar blocking.
- Settings: camera distance at which units turn into strategic icons.

Changed
- Scavengers also reclaim trees and rocks. Area reclaim collects wrecks, debris, trees and rocks.
- Civilian map buildings are twice as large, and towns are packed with narrow streets.
- Shells stay visible from far away (a yellow square of a size you set in the settings).
- The land beyond the map edge is a blurred mirror of the map; the map edge is a dashed line.
- A commander riding in a transport dies with it, and its side is defeated.
- Engineer icons show a wrench.
- Balance changes for bombers and anti-air.

Fixed
- Water looked uneven.
- A blank map could crash the HUD.
- Lobby and preset editor layout at small window sizes.
- Linux: OpenGL works (also under WSL with GPU support).

## v0.4.1

Not compatible with v0.4.0 in multiplayer: everybody needs this version.

New
- Trees and rocks. Random maps and all premade maps now have forests and rock fields. Engineers reclaim
  them (click one, or drag a circle): rocks give mass, trees energy. They block sight, not radar, and
  never block movement or shots. A building placed on them clears its footprint.
- Wrecks block sight as well, up to the height of the wreck.
- Pause: any player can pause the whole game (Pause key, Ctrl+P, or the menu) and anyone resumes it.
- Lobby redesigned: players on the left; the map preview with numbered start positions, a Game options tab
  and a Map tab with thumbnails on the right. A random map is made when you pick it, so the game is played
  on the map the preview shows ("New random map" rolls another). Clients see the preview too.
- Lobby: click a slot to switch it between Open, AI and Closed; the host can remove a player; option
  "AI reclaims trees and rocks".
- New neutral town buildings: houses, apartments, a church, shops, containers, a factory and more.
- Settings: detail level for trees and rocks (Low turns off their shadows).
- Map editor: Brush tool for trees and rocks (left paints, right removes), Scatter for a whole map, Erase
  works while held, Clear all. From the command line: `lr-editor --scatter NAME [SEED] [AMOUNT]`.
- Windows: the game and the editor have their own program icon (the mod's icon), also in the title bar
  and the taskbar while running.

Changed
- Control points: every team starts with a pool of points (400, or what the host picks in the lobby). A team
  holding fewer control points than its strongest opponent loses points; a team at 0 is defeated.
- The mod's own models (tanks, trooper and commander, buggy, radar car, windmill, solar, heavy battery,
  turrets...) are 2.5 times bigger, as in the mod. Some buildings take more ground because of it:
  Windmill 3x3, Solar Field 6x6, M1 Heavy Battery 3x3, HMG and Gauss Turret 2x2.
- The map editor is now a separate download (`longrange-editor-...`), each archive with its own assets.

Good to know
- Game data presets made with v0.4.0 have no tree and rock types: maps then show no trees or rocks.
  Make a new preset to get them.
- The minimap does not show trees and rocks.

## v0.4.0

Not compatible with earlier versions in multiplayer: everybody needs this version.

New
- Control points mode (lobby: Mode). Hold the marked positions with ground units to score; the first team
  to 400 wins. Destroying all enemy commanders still wins as well.
- Shells and bombs leave craters, and engineers can terraform: drag a circle to level it, or turn the mouse
  wheel to raise or lower it instead. Craters never block the way; earthworks can.
- Transports: the Mule (APC, 6 units) and the Stork (aircraft, 8 units). L loads (click a unit or drag a
  circle), K unloads over a circle, right-clicking a transport boards it.
- Engineers capture neutral and enemy units. The Scavenger reclaims wrecks or revives them as your own
  units; Revive (J) is its own button and takes a dragged circle.
- Reclaim, clicked on a standing building (yours or the enemy's), takes it apart for its mass.
- Game data presets (main menu): named copies of all unit stats and rules that you can edit in the game.
  The host picks one in the lobby and everybody else receives it. Different data files no longer keep a
  player out of a game: the host's are used.
- Sound: weapons and explosions, and units that answer when selected (tracks, engines, radar beeps...).
  Volume in the settings; `assets/sounds/<name>.wav` replaces any of them.
- Strategic icons redrawn in SupCom's manner: wide factory blocks showing what they build, a funnel for
  mass extractors, storages with their resource in a tray, tiers as ticks under the icon. Setting for
  bigger icons.
- HUD: icons for mass, energy, time and build power; an idle-engineers button; the factory queue as a row
  of icons that can be reordered by dragging; hovering an enemy shows what it is and its hit points.
- Building: Shift-drag a row at any angle, Ctrl-drag a filled block; Ctrl+Shift shows the mass lying around.
- Camera: hold Space and move the mouse to turn and tilt (tap Space to reset). The land continues beyond
  the map border instead of ending in a void.

Changed
- A selection box takes the army only: the commander, engineers and scavengers are selected only when no
  fighting unit is in the box. Ctrl+X and Ctrl+C leave them out too.
- Sight is blocked by hills, like radar. Infantry does not show on radar.
- Wrecks hold a share of the mass that actually went into the unit (half-built = less).
- Factories have fewer hit points (T3: 6000 instead of 16000). Anti-air range rings are blue.
- The player name is remembered. Overlapping strategic icons no longer flicker.

Good to know
- The AI does not use scavengers, transports or terraforming.
- The minimap picture does not show craters and earthworks.
- Linux: building with sound needs `libasound2-dev`.

## v0.3.0

Netcode
- Multiplayer now sends only commands instead of the whole game state ten times a second (about 20 bytes per
  tick instead of about 30 KB with 250 units). Every machine runs the same simulation.
- Rollback: your own orders take effect immediately on your screen. The game shows a prediction a few ticks
  ahead of the host and corrects it when the other players' orders arrive.
- If a machine ever computes a different result, the host notices within two seconds and sends it the full
  state, so games repair themselves instead of drifting apart.
- Not compatible with earlier versions in multiplayer: everybody needs this version.

Good to know
- An effect shown from a wrong prediction (a muzzle flash, an explosion) is not taken back when the game
  corrects itself.
- Every player's machine now holds the whole game state, so fog of war is not cheat-proof.
- Rejoining a running game is not possible yet.

Internals
- The simulation is deterministic across Linux and Windows (`--selftest` prints state hashes to compare,
  `--nettest` plays a host against a predicting client and checks that they agree).

## v0.2.3

Fixes
- Black 3D view (UI and minimap visible, no terrain or units) on Windows with DirectX 12: the game fell
  back to the old FXC shader compiler when `dxcompiler.dll` was not present. The DXC compiler now always
  comes with the game: built into the executables, or as `dxcompiler.dll` next to them (keep that file).
- Minimap flickering in game (its fog overlay was a texture re-uploaded twice a second).
- The whole map flickering in the editor while sculpting terrain: brushes now update only the touched
  terrain pieces in place.

New
- Settings window (main menu and Esc menu): graphics API (Automatic / DirectX 12 / Vulkan / OpenGL),
  renderer (Compatible / Full), shadows, anti-aliasing (Off / FXAA / MSAA 4x), v-sync, fullscreen and
  hotkey preset. API and renderer changes apply after a restart ("Restart now" button).
- Graphics errors are written to `render-errors.log` next to the game and shown in the settings window.
  If the 3D view is black or broken, try another graphics API and send that file.

## v0.2.2

Fixes
- Start-up crash on older Intel integrated graphics (HD 520 / HD 530 class) on Windows. The fix shipped in
  v0.2.1 did not work - that build closed right after starting - and this one replaces it:
  - Windows uses DirectX 12 instead of Vulkan (the Intel Vulkan driver crashed in `igvk64.dll`).
  - Only GPU occlusion culling is switched off, so the depth-pyramid passes these GPUs reject are never
    created. Everything else in the renderer is left as it was.
  - No MSAA (multisampled depth was the other thing the drivers rejected).
  - A render validation error is now written to the log and the game keeps running, instead of the window
    going black and closing.
- Terrain disappearing towards the left and right of the screen when zoomed out. The camera's aspect ratio
  was reset every frame, so visibility culling used a square view.
- Running the Windows build under Wine: it now picks Vulkan there, because Wine's DirectX 12 layer fails
  inside the graphics library.

Changes
- `longrange.exe` keeps a console window. It carries the log, which is what you need to send if the game
  does not start on your machine (`longrange.exe > log.txt 2>&1`).
- Graphics overrides in `settings.json` next to the `assets` folder, or as environment variables:
  `"backend"` / `LR_BACKEND` = `dx12`, `vulkan`, `gl` or `auto`; `"renderer"` / `LR_RENDERER` = `full` turns
  occlusion culling and MSAA back on for hardware that handles them.

Other
- The release scripts build the game and the editor one after the other; linking both at once ran an
  8 GB machine out of memory.

Known issues
- Not yet confirmed on a native Windows machine with Intel HD 530; it was tested on Linux and under Wine on
  an HD 520. If it still fails, please attach the console log.
- AI-only matches tend to end in a stalemate.

## v0.2.1

Note: the Intel graphics fix in this version did not work (the game still closed at start-up); it is
fixed in v0.2.2.

Fixes
- Start-up crash or black window on older Intel integrated graphics (HD 520 / HD 530 class) on Windows.
  The game and the editor now use DirectX 12 instead of Vulkan on Windows, no longer use GPU
  occlusion culling (its depth-pyramid compute passes failed on these GPUs) and render without MSAA. Set `"renderer": "full"` or `"backend": "vulkan"` in `settings.json` (or `LR_RENDERER` /
  `LR_BACKEND`) to get the previous behaviour back on hardware that handles it.
- An economy whose energy upkeep exceeded its income could no longer build anything. Construction, pumps
  and radars now share the available energy proportionally, so a stalled base slows down instead of
  locking up.
- Assisted pump and factory upgrades no longer repeat.
- Dark polygons and rectangular seams around the map edges and on water.

New
- Pause / resume (Tab): builders and factories stop working, pumps and radars switch off and stop drawing energy.
- Hotkey preset modelled on FAF's "alternative" layout, with hotbuild keys (Esc menu -> Hotkeys).
- More selection shortcuts: Ctrl+A/D/B/X/C/Z/H, Ctrl+Shift+D/A, Shift+0-9, Ctrl+K self-destruct.
- 2-10 players. Maps carry their own start positions; random maps take a player count; the editor can add
  and remove starts. New maps: `duel` (2 players) and `ring_of_ten` (10 players).
- Order buttons with icons and hotkey hints instead of text buttons.
- Mortars and howitzers pick a charge for a steep arc instead of always firing at full power.

Other
- Release scripts (`scripts/release.sh`, `scripts/release.ps1`) and this changelog.
- `tools/README.md` documents the model converter.

## v0.2.0

- Rewrite on the Bevy engine: 3D terrain, the mod's models with working turrets, simulated projectiles,
  three tiers, engineering stations, fog of war with terrain-blocked radar and remembered contacts,
  JSON-defined units and rules, map editor, LAN multiplayer.
