# Long Range

Standalone 3D RTS in Rust/Bevy, based on *Long Range Tank* Supreme Commander: FA mod
(`~/My Games/Gas Powered Games/Supreme Commander Forged Alliance/mods/LongRangeTank`).
Core idea: unwieldy tanks, long range, slow reload, slow aim, high damage. Units out-range own sight, so scouting
and radar decide who shoots. SupCom-style flow economy and controls, BAR/Zero-K-style spread and area commands.
User (monx94) and friend made the mod; friend's models and icons are reusable here. Do not copy stock SupCom names
or art beyond what is in the mod folder.

## Stack

- Rust, **Bevy 0.20** (`default-features = false, features = ["3d"]`), **bevy_egui 0.43** (egui 0.36) for menus
  and all HUD painting, `serde_json` game data, `bincode` network, `image` (PNG), `gltf` (models).
- Bevy 0.20 / egui 0.36 are newer than most docs: read `~/.cargo/registry/src/*/bevy-0.20.1/examples` first.
  Input events are `MessageReader<T>`, lights `shadow_maps_enabled`, ambient `GlobalAmbientLight`, non-send
  `insert_non_send`/`remove_non_send`; egui `Panel` (not `TopBottomPanel`), `ctx.content_rect()`,
  `ctx.is_pointer_over_egui()`, `rect_stroke(.., StrokeKind)`.
- glam serde feature off; serializable vectors are `map::V2` / `map::V3`.
- Nested system tuples are NOT ordered by outer `.chain()`: every inner tuple needs its own `.chain()`.
- Dev machine: Linux, 2 cores / 8 GB, Intel HD 520 (cold Bevy build very slow; never put `target/` on `/tmp`).
  User builds release binaries on Windows. Game needs `assets/` next to the exe (`data::asset_root`, `LR_ASSETS`).
- One binary, `longrange` (map editor included, `--editor`). Compiling the crate itself takes ~1 minute.

## Commands

```
cargo run [--release] [--features dev]   # game (dev: Bevy linked dynamically, fast rebuilds, never for releases)
cargo run -- --skirmish                  # straight into a game vs 3 AIs
cargo run -- --selftest                  # headless AI match: economy/tier stats, state hashes
cargo run -- --combattest                # headless duels (LR_TEST=tanks|tactics|aa|infantry|mines|ferry|newunits|insurgence...)
cargo run -- --replaytest FILE.lrr       # replay headless, check fingerprints
cargo run -- --nettest                   # loopback netplay, host/client hashes must match (LR_TICKS, LR_AI, LR_CLIENT_AI, LR_MAP, LR_PLAYERS)
cargo run --release -- --bench [MIN]     # benchmark every graphics setting -> bench-*.txt in config folder (view/bench.rs)
cargo run -- --icons out.png | --ground out.png | --skies out.png   # icon / ground texture / sky sheets
cargo run -- --editor [--generate NAME CELLS[xDEPTH] SEED [PLAYERS] [BIOME] | --scatter NAME | --roads NAME | --points NAME]
scripts/release.sh [--only linux|windows] [--no-upload] [--tag vX] [--draft]   # release bundles (+ gh upload)
.venv/bin/python art/build.py [NAME ...]        # our own models -> assets/models (needs bpy)
.venv/bin/python art/render.py out.png NAME ... # contact sheet of exported models
.venv/bin/python tools/render_icons.py [id ..]  # unit portraits from our models
.venv/bin/python tools/convert_assets.py "<mod folder>" [--only x] | --props "<map>"   # mod models/textures/portraits
python3 tools/gen_insurgence.py                  # Insurgence faction JSON + its en/uk texts
python3 tools/relaxed_preset.py | tools/dump_mod.py | tools/model_bounds.py
.venv/bin/python tools/osm_map.py NAME --bbox S,W,N,E | tools/scmap_map.py ...   # real-place / SupCom maps (tools/README.md)
```

Debug env vars: `LR_SPEED`, `LR_WATCH=1` (AI plays local slot), `LR_HOST=1` / `LR_JOIN=<ip>` (two windows play
without clicking), `LR_REPLAY=<file>`, `LR_PRESET=<name>` (headless tests play a data preset), `LR_REVEAL=1`, `LR_MAP=<name>`, `LR_DUEL=1`, `LR_SHOT=file.png,secs,...`,
`LR_PROFILE=1`, `LR_THREADS=n` (1 runs `par_map` inline: hashes must not change), `LR_CUT=secs`, `LR_BACKEND`,
`LR_SIMTHREAD=0`, `LR_NOREPLAY=1`, `LR_SURFACE_DEBUG=n`, `LR_CYCLES=n` (art renders with Cycles when no OpenGL).
`--selftest` only: `LR_AI=turtle,simple,...`, `LR_PLAYERS`, `LR_SEED` (one game proves little, compare a few),
`LR_TEAMS`, `LR_POINTS`, `LR_COMP=1`, `LR_MOAT=1`, `LR_INFCAP=0`, `LR_RUBBLE`, `LR_EVERY=ticks`, `LR_TICKS`,
`LR_AIDEBUG=n`, `LR_AIOFF=part,...`. Generated maps have no neutral buildings: test town play on premade maps.

Window testing without a desktop: Xvfb cannot present Vulkan. Use headless sway
(`WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c <cfg>`), game on its Xwayland `DISPLAY` with
`WAYLAND_DISPLAY` unset, xdotool for input (first move lands at centre: throw one away), `grim` for screenshots.

## Renderer compatibility

`src/settings.rs` (`render_plugin`, `tolerate_render_errors`, `apply_settings`, `Settings` saved in
`settings::base_dir()`: `%APPDATA%\LongRange`, `~/.config/longrange`, override `LR_CONFIG`; logs `longrange.log`
there - read first on crash reports). Windows defaults to DX12 (Intel Vulkan crashes on HD 520/530), MSAA off,
validation errors logged, not fatal. Do NOT zero compute limits (atmosphere fails). MSVC links DXC statically,
MinGW build ships `dxcompiler.dll`. OpenGL needs `synchronous_pipeline_compilation`; Linux GL builds its own
renderer on X11 (`settings::linux_gl`; WSL uses Mesa d3d12). `settings::keep_surface` survives Alt+Tab minimise.
Wine: `LR_BACKEND=vulkan`. Never replace camera `Projection` wholesale (edit fields in place). wgpu GL makes 6/12-layer
2D arrays cube maps: ground layer array is padded.

## Conventions

- World units = SupCom units (tank ~0.7 wide, ranges 15-300). Y up, model forward -Z. Unit yaw `a` = facing
  `(cos a, sin a)` in XZ; `view::yaw_quat`. Build/nav cell = 2 units (`map::CELL`), footprints in cells.
- **Maps may be rectangular** (`nx` x `ny` cells): never assume square; use `world_x/z`, `size`, `dims`, `idx`,
  `cells`, `vx`, `inside`, `on_map`, `clamp`, `extent()` (side of same-area square, for "share of map" distances).
- **Simulation**: 10 ticks/s in schedule `SimTick`, run on every machine; only commands cross the network (host
  bundles each tick into a `Turn`; clients predict `lead` ticks ahead and roll back to the last confirmed state).
- **Determinism** (Linux and Windows alike; `--selftest` hashes, `--nettest`):
  - loops that allocate ids, use `SimRng`, spend budget or queue effects iterate `.sort_by_key::<&Unit, _>(|u| u.id)`;
  - `sin/cos/atan2/acos/powf...` only through `map::fm` (libm); `sqrt`, `+ - * /`, `floor` are fine;
  - never iterate `HashMap`, read `Entity` values, wall-clock time or view state in the sim;
  - parallel work only via `sim::par_map` where each result depends only on its item (no RNG, ids, budgets,
    effects); check `LR_THREADS=1` vs default. `SimTick` runs single-threaded, all systems chained;
  - anything surviving a tick is in `sim::Snapshot` (`make_snapshot`/`restore`);
  - unit components go in the `unit_state!` list in `sim/mod.rs` only (`cargo test --release --lib sim::tests`,
    `tests::full_unit` needs new components too);
  - create sim objects with `spawn_unit` / `spawn_projectile` / `spawn_wreck`, never `commands.spawn`;
  - terrain heights change only through `sim::Ground::set`.
- **Simulation thread** (`src/simrun.rs`): a windowed host and replays run the sim in a forked world on a worker
  thread in batches (`session.rs::host_ticks`, `replay_ticks`); the app world is the view's mirror (`sim::mirror`).
  Everything that reads or changes the game in `session_frame` goes through `sw!()`. Not used headless.
- AI runs on the host only; its commands reach clients in turns. AI state is not sim state (rebuilt after host migration).
- Replays (`replay.rs`): join data + confirmed commands + fingerprints every `HASH_EVERY` ticks, `replays/*.lrr`.
- Leaving resigns; a broken connection is `Away` and may rejoin; host migration in `session.rs::take_over`.
  Network writes go in 16 KB chunks (`net.rs`). Details in those files.
- Units refer to each other by network id (`u32`), never `Entity`. Systems read others through `Census` and queue
  cross-entity changes in `Effects`.
- **Localisation** (`src/i18n.rs`): every player-visible text by key, `tr!("group.key")` / `tx!` in const tables;
  texts in `assets/lang/en.json` (reference) and `uk.json`. `cargo test --lib i18n` fails on missing, extra or
  mismatched keys: new or changed text (unit names/descriptions in faction JSON too) needs en and uk lines in the
  same commit. Ukrainian unit nicknames translated, in «». Never translate in the sim, ids or network data.
- All content is JSON under `assets/data`: never hard-code unit stats or names in Rust; AI finds units by role.
  `Defs` = data the current game uses (built-in, preset, or host's). JSON files there keep CRLF line endings.
- Owners 250/251 are neutral and hostile (teams 14/15); neutral units are never auto-targeted. 2-10 players.
- Hotkeys: two presets in `view/hud.rs` (default and FAF "alternative").
- **Commits**: commit every finished change right away (one per change, short message). Stage only files you
  changed (`git add <paths>`, never `-A` / `.`): other sessions may have uncommitted work in the tree. Push only to
  the session's own `claude/...` branch, never main. Do not tag or release unless asked.
  Releases: `scripts/release.sh` / CI on tag `v*` (bump `Cargo.toml`, `## vX.Y.Z` CHANGELOG section);
  in-game updater `src/update.rs` needs assets byte-identical to git.
- Use sub-agents on cheaper models where they help (searching, test batches, baselines); keep design and edits of
  shared files in the main session.

## Source map

| Path | Contents |
|---|---|
| `src/data.rs` | JSON schema (`UnitDef`, `WeaponDef`, `Rules`...), `DataPack`, loading, validation, data hash |
| `src/map.rs` | `V2`/`V3`, heightmap `MapData`, generator, save/load, line of sight, A* |
| `src/surface.rs`, `src/view/surface.rs` | ground textures (view only): layers, masks, biomes, roads; terrain material |
| `src/sim/mod.rs` | components, resources, `Order`/`Command`, spawning, `Ground`, snapshots |
| `src/sim/systems.rs` | tick systems: commands, visibility, economy, orders (`think`), factories, build, movement, transports, weapons, projectiles, reclaim, capture, deaths, terrain, control points, victory |
| `src/sim/tactics.rs` | kiting and giving way of units without orders (design in its header) |
| `src/ai.rs`, `src/ai/brain.rs` | AI types (`AiKind`), `Simple`, dispatch; zone AI behind most types (design in comment above `Brain`) |
| `src/ai/insurgent.rs` | Insurgence AI (Cells, Partisans, Saboteurs): start ride, fit-outs, cells, raids, revival (design in its header) |
| `src/net.rs`, `src/netplay.rs`, `src/simrun.rs`, `src/replay.rs` | network, host/client sim, sim thread, replays |
| `src/session.rs`, `src/lobby.rs`, `src/menu.rs`, `src/presets.rs` | frame loop and host migration; lobby; menus; preset editor |
| `src/main.rs`, `src/selftest.rs` | start-up and CLI; headless tests |
| `src/view/mod.rs`, `hud.rs`, `intel.rs` | unit visuals; camera, selection, orders, HUD; fog, radar, contact memory |
| `src/view/models.rs`, `terrain.rs`, `water.rs`, `sky.rs` | models and `UnitMaterial`; terrain chunks, apron; water; skies |
| `src/view/fx.rs`, `smoke.rs`, `debris.rs`, `grass.rs`, `flora.rs` | effects, smoke, debris, grass, trees/rocks |
| `src/view/sound.rs`, `marks.rs`, `icons.rs`, `cursor.rs`, `stats.rs`, `scale.rs` | sounds, pings, icons, cursor, post-game stats, render scale |
| `src/theme.rs`, `src/i18n.rs`, `src/preset_form.rs`, `src/editor.rs`, `src/update.rs` | UI look (flat, square, no shadows/gradients: requested), localisation, preset form, map editor, updater |
| `site/`, `tools/build_site.py` | GitHub Pages wiki/site (`static/js/icons.js` ports `view/icons.rs`: keep in step) |

## Game rules (details in the code comment named)

- Ballistics: every shot is a projectile (`systems::projectiles`); leading `systems::ahead`; line of fire `systems::Lane`.
- Engineers before buildings as targets (`Census::pick_enemy`); bombers `bomb_drop`.
- `rules.json` switches need a `Field` in `preset_form.rs`. Armor angle `armor_angle`; splash `Rules.splash_direct`.
- Spotting: weapons fire only at what the team sees or has on radar; radar needs line of sight; counter-battery,
  binoculars, spotting delay, radar levels/stealth (`UnitDef::radar_vs`), sight blocked by features and buildings.
- Contact memory (`intel.rs`); reclaimables (trees, rocks, wrecks) are never destroyed by weapons, give cover
  (`soak_cover`), debris (`Wreck`), rubble blocks paths (`rubble_cells`).
- Infantry cover (`cover_spot`), garrisons (`garrisons`; empty ones fall to the neutral side, `assaults`),
  infantry capture (`apply_capture`, `sim::can_seize_def`).
- Tiers (`UnitDef.tier`); in-place upgrades (`upgrade`, same footprint). Energy stall shares energy
  (`build_progress`); repair lockout (`sim::Hurt`); engineering stations; ammo (`WeaponState`); hold (`Mover`);
  reactive armor (`Reactive`); suicide drones/weapons (`fire`).
- Units without orders kite / give way by themselves and stay where they end up (`sim::tactics`, `rules.tactics`, `Command::HoldGround`; `LR_TACTICS=0` off in headless tests).
- Movement `locomotion`; Ctrl orders add `Command::Pace`. Adaptive maps `MapData::adapt`.
- Small arms do 0.1x to armored classes (requested). Mines `MineDef`. Transports `fits`, `carry`, ferries,
  factory lifts `factory_lifts`, airdrops `drop_spot`. Navy (`map::WAY_SEA`, shore buildings). Drones, jammers,
  decoys, satellite (`DroneDef`...). Control points `control_points`. Reclaim/revive `systems::TEAMWORK`.
- **Insurgence** (experimental faction, generated by `tools/gen_insurgence.py`, models `art/models_insurgence.py`):
  no base; builders fit out buildings (`UnitDef.convert`, `covert`, `Disguise`; covert buildings never
  auto-targeted); flags `last_stand`, `start_units`, `experimental`, `reclaim_bonus` (`Faction::reclaim_mult`, capped
  so wrecks never give more than their unit cost); builders with `build.revive` revive wrecks. Town maps suit it;
  maps without towns are allowed to be hard for it (requested).
- Bohdana nerfed on request (40 s reload, 3 s aim, 10 deg/s, 5 s hold, 1400 / 12000). Mobile speeds ~1.25x the mod's.

## Data and assets

- `assets/data/rules.json` (start resources, wreck/reclaim rates, armor table...); `factions/*.json` with
  `"playable": true` show in the lobby (`coalition.json` = mod roster, `civilian.json` = map buildings).
- Presets: `assets/data/presets/<name>/`; user presets and kept maps in the config folder. Host and clients play
  identical data (client gets host's `DataPack`).
- Maps: `assets/maps/<name>/map.json` + `height.png` + `layerN.png` (+ `lakes.png`); `props` are pre-placed units.
- Models: `tools/convert_assets.py` (mod `.scm`/`.sca`), `tools/blend.py` (Blender), `art/` scripts (ours, world
  units at scale 1). Animations `models::AnimKind`. Icons `IconDef` (loader rejects duplicates among playable factions).

## Not done yet

No music, air staging or shields. Hostile side has no AI. Fog of war is not cheat-proof. Mispredicted effects are
not undone. Minimap ignores craters/terraforming. Balance numbers are first-pass. Friendly fire is on by default.
