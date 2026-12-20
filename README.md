# Long Range

A standalone 3D real-time strategy game in Rust (Bevy), based on the *Long Range Tank* mod:
unwieldy tanks with long guns, slow turrets and long reloads, where scouting and radar decide who gets to shoot.

- Real 3D terrain with hills, cliffs and water; the mod's models with rotating turrets and team colours
- Shots are simulated projectiles: they arc, miss moving targets, fall short and hit hills
- Flow economy (mass + energy), assisting, repair, reclaim (wrecks and standing buildings), engineering stations
- Shells leave craters; engineers level, raise and lower the ground
- Transport aircraft and APCs; capturing; scavengers that revive wrecks
- Two game modes: annihilation, and control points (every team has a pool of points; holding fewer positions than the enemy drains it)
- Three tiers of factories, engineers and extractors (upgrade in place)
- Fog of war, radar blocked by terrain, radar blips that fade, remembered enemy buildings
- Command queues, attack-move, patrol, ground fire, area reclaim, area extractor placement,
  drag a line to spread units along it
- Four skirmish AI types (turtle, rusher, strategy-switching adaptive, simple)
  and LAN multiplayer for 2-10 players (free-for-all or teams)
- Units, weapons, factions and rules are JSON files; maps are a JSON file plus a heightmap PNG
- Map editor (main menu "Map editor", or `longrange --editor`) with neutral and hostile pre-placed buildings

## Download and update

Website with downloads, unit wiki, commands and guides: <https://monk1mmmmm.github.io/long-range/>

Take the archive for your system from [Releases](https://github.com/Monk1mmmmm/long-range/releases/latest):
`longrange-<version>-windows-x86_64.zip` or `longrange-<version>-linux-x86_64.tar.gz`. Unpack it and start
`longrange` (`longrange.exe`). The `*.zst` files in a release are for the updater, not for you.

**Check for updates** in the main menu downloads what changed since your version and restarts the game
(it needs `curl`, part of Windows 10+ and nearly every Linux). It is off in builds run through `cargo run`.

To uninstall, run `uninstall.bat` / `uninstall.sh` (removes settings, replays, presets and downloaded maps
after asking), then delete the game folder.

## Building

Install Rust from <https://rustup.rs> (on Windows accept the default MSVC toolchain and the Visual Studio
C++ Build Tools it offers). On Debian / Ubuntu also install the development libraries:

    sudo apt install build-essential pkg-config libasound2-dev libudev-dev libx11-dev libxkbcommon-dev libwayland-dev

Then in this folder:

    cargo build --release

The first build compiles the Bevy engine and takes a while; later builds are quick.
You get `target/release/longrange` (`.exe` on Windows); it holds the map editor too.
`cargo run --release` builds and starts the game in one step.

**The executable needs the `assets` folder next to it** (or run them through `cargo run`).
To give the game to someone else, copy the exe together with `assets/`.

A Vulkan, DirectX 12 or OpenGL capable GPU is required. **Settings** (main menu or Esc menu) lets you pick
the graphics API, shadows, anti-aliasing, v-sync and fullscreen; if the 3D view is black or broken, try
another graphics API there. Graphics errors are written to `render-errors.log` in the settings folder.

Settings (`settings.json`) and logs live in your user folder, so they survive updates and a moved game folder:
`%APPDATA%\LongRange` on Windows, `~/Library/Application Support/LongRange` on macOS, `~/.config/longrange` on
Linux (`LR_CONFIG=<folder>` overrides it). A `settings.json` left next to `assets` by an older version is taken over
on the first start.

## LAN play

One player clicks **Host game / Skirmish vs AI**; the others see it under **LAN games** in the main menu or
type the host's IP (shown in the lobby) into **Or by IP**. Allow the game through Windows Firewall on private
networks (TCP 47800, UDP 47801). The game data (`assets/data`) is the host's: a player whose files differ
receives the host's rules and units for that game.

In the lobby the host clicks a slot to switch it between Open / the AI types / Closed (hover an AI slot to read
what that type does), sets teams (same number = allies),
factions and the map: random (three sizes, 2-10 players) or any map from `assets/maps`, which brings its own
number of start positions. **Mode** switches between annihilation and control points; **Game data** picks the
built-in values or one of your presets.

## Controls

| Input | Action |
|---|---|
| Left click / drag | Select / box select (a box takes the army; engineers and the commander only when no fighting unit is inside). Double-click: all of that type on screen. Shift: add |
| Right click | Move; enemy: attack; friend: assist / repair / guard; wreck: reclaim |
| Right-drag a line | Spread the selected units along the line (Alt: attack-move) |
| Shift + order | Queue |
| A | Attack-move (click, or drag a line) |
| P | Patrol |
| G | Ground fire: click a spot, or drag a circle to shell an area |
| E | Reclaim: click a wreck or a building (yours or the enemy's), or drag a circle to collect every wreck inside |
| J | Revive (scavengers): click a wreck, or drag a circle to bring back everything inside |
| L / K | Load / unload a transport: click, or drag a circle. Right-clicking a transport boards it |
| Terraform button | Engineers: drag a circle to level it; the mouse wheel sets how far to raise or lower instead |
| S | Stop (also cancels factory queues and upgrades) |
| Tab | Pause / resume: builders and factories stop working, pumps and radars switch off and cost no energy |
| U | Upgrade (pumps and factories go up a tier) |
| R | Factory repeat on/off |
| Build menu | Click a structure, then the map. Drag for a row. Pumps: drag a circle to queue every deposit in it |
| Factory menu | Left click queues (Shift = 5), right click removes |
| Selection panel | Click a unit type to keep only that type, Shift-click to drop it |
| Ctrl+0-9 / 0-9 | Set / recall control group (double tap centres the camera) |
| . / , | Next idle builder / Commander |
| Wheel, arrows, middle-drag, minimap | Camera |
| F1 / F6 / F11 / Esc | Help / shadows / fullscreen / menu |

### FAF alternative hotkeys

Esc menu -> **Hotkeys** switches between the default keys above and a preset modelled on FAF's
"alternative" layout (saved in `settings.json`). In that preset:

| Key | Action |
|---|---|
| W / Alt+W | Move / patrol |
| R | Attack: click a unit, click the ground to shell it, drag a circle for an area |
| Q | Reclaim (drag for an area) |
| I, T | Assist / repair |
| Esc | Stop (cancels a pending command first; the menu moves to F10) |
| O / ` | Upgrade / factory repeat |
| Z X C V | Hotbuild: builders and factories / mass / power / radar and scouts |
| G S D Y M | Hotbuild: direct fire / artillery / anti-air / missiles / engineering station |

Hotbuild keys work on a selected engineer (starts placing that building) or factory (queues that unit, Shift = 5).
Pressing the same key again within a second cycles to the next unit of that class; the letter is shown on each
build button.

Both presets: J revive, L load, K unload.
Ctrl+A air, Ctrl+D land army, Ctrl+B engineers, Ctrl+X the whole army, Ctrl+C the army on screen,
Ctrl+Z all of the selected types, Ctrl+H factories on screen, Ctrl+Shift+D / A nearest land / air factory,
Shift+0-9 add a group to the selection, Ctrl+K self-destruct.

Energy is shared: when you cannot pay for everything, construction, pumps and radars all slow down together
(radars drop out below half power) - pause what you can spare to get the rest moving.

Things to know: most guns out-range their unit's sight, so they only fire at what a scout or radar reveals.
Radar does not see through hills. Enemy buildings you have seen stay marked on the map until you look at the
spot again. The bars over a unit are health (green), main gun reload (orange, blue when ready) and
construction (cyan).

## Modding

- `assets/data/rules.json` - gravity, economy constants, armor table, colours.
- `assets/data/factions/*.json` - one file per faction. Each unit has stats, `tier`, `built_by` (build
  category), `build` (what it can construct, up to which tier), `weapons` (kind `direct`, `arc`, `high_arc`,
  `missile` or `bomb`, turret speeds, aim time, spread, salvo), a `model` (a `.glb` with optional textures,
  or a list of coloured `boxes`) and an `icon` (shape + glyphs; every unit needs a unique one).
  Set `"playable": true` on a new faction file to make it selectable in the lobby.
- Presets: **Game data presets** in the main menu makes named copies of all of the above in
  `assets/data/presets/<name>/` and edits them (JSON text, checked before saving). The host chooses one in the
  lobby and the other players receive it, so nobody has to copy files around.
- Sounds are synthesised; `assets/sounds/<name>.wav` or `.ogg` replaces one (weapons: cannon, mg, artillery,
  missile, bomb, blast, death; interface: select_tank, select_vehicle, select_infantry, select_air,
  select_radar, select_building, select_engineer, select_commander, ack).
- `assets/maps/<name>/` - `map.json` (deposits, start positions, pre-placed neutral/hostile objects, water
  level) and `height.png` (16-bit greyscale). Make them with the map editor.

The editor: "Map editor" in the main menu, or `cargo run --release -- --editor`. Raise/lower/smooth/flatten terrain, set the water level,
place deposits, start positions and buildings or units for the neutral or hostile side, then Save.
Start positions are placed with the **Start** tool (2 to 10 per map; pick the next number to add one).
`longrange --editor --generate NAME CELLS SEED [PLAYERS]` writes a generated map with towns without opening a window.

## Releases

A release is a tag `vX.Y.Z` with a GitHub release holding, per platform, the archive
`longrange-<version>-<platform>` (program and `assets/`) and the in-game updater's files
`...-exe.zst` (whole program) and `...-from-<previous version>.zst` (patch).

**Prepare (both ways):** set `version` in `Cargo.toml` and run `cargo check` so `Cargo.lock` follows; in
`CHANGELOG.md` rename `## Unreleased` to `## vX.Y.Z` (that section is the release text); commit all three and push to
`main` with a clean `git status`.

**GitHub Actions (recommended).** Workflow **Release** (`.github/workflows/release.yml`) builds both platforms and
publishes at once (no draft). Start it with a tag (`git tag vX.Y.Z && git push origin vX.Y.Z`) or without one:
`gh workflow run Release --ref main [-f tag=vX.Y.Z]` (tag defaults to `v<Cargo version>`; it must match `Cargo.toml`).
Use one way, not both. A run takes 15-26 minutes: `gh run list --workflow Release --limit 3`, `gh run watch <id>`.
On failure read `gh run view <id> --log-failed`. A passing problem (network, runner): `gh run rerun <id> --failed`.
A code or workflow problem needs a fix and a new commit; if no release exists yet, move the tag
(`git push origin --delete vX.Y.Z; git tag -f vX.Y.Z; git push origin vX.Y.Z`), otherwise take a new version number.
Re-running for an existing release replaces its files, not its text (`gh release edit vX.Y.Z --notes-file <file>`).
The manual workflow **Delete merged branches** removes `claude/*` branches already in `main`.

**From your PC, Linux or WSL:** `scripts/release.sh [--no-upload] [--only linux|windows] [--tag vX.Y.Z] [--draft]`
builds both platforms (Windows cross-compiled with MinGW) and uploads with `gh`. Needs the libraries under
[Building](#building) plus `sudo apt install mingw-w64 zstd zip unzip curl`, the GitHub CLI (`gh auth login`) and
`rustup target add x86_64-pc-windows-gnu`.
- The end is slow: it downloads the previous release's archives and runs `zstd -19` for the updater files (minutes,
  about 700 MB of memory, `--no-upload` included), then uploads about 300 MB. `pgrep -af "zstd|gh release"` shows it lives.
- Commit and push **before** starting: the clean-tree check runs only after the builds. Each run empties `dist/` of
  other versions' files. Without `zstd` or `gh` the updater files are skipped with a warning.
- Publishing creates the tag, which can start the Release workflow too and replace your files: `gh run cancel <id>` if unwanted.
- After a stopped run, start again (compiled code is reused). With complete archives in `dist/` finish by hand:
  `scripts/exe_updates.sh vX.Y.Z`, then `gh release create vX.Y.Z dist/*.zip dist/*.tar.gz dist/*.zst --target "$(git rev-parse HEAD)" --title "Long Range vX.Y.Z" --generate-notes`
  (or `gh release upload vX.Y.Z ... --clobber` if it exists).

**From your PC, Windows PowerShell:** `scripts\release.ps1 [-Only windows] [-NoUpload] [-Tag vX.Y.Z] [-Draft]` (the Linux
archive needs WSL set up as above). It **does not upload updater files**: publish with Actions, or add them with
`exe_updates.sh` in Git Bash (needs `zstd`, `unzip`).

## Website

`site/` and `tools/build_site.py` make the GitHub Pages site: the unit wiki and the mechanics page are generated
from `assets/data` and `assets/lang`, the guides and the command reference are Markdown in `site/content/<lang>/`,
interface texts in `site/content/strings.json`. Build and look at it locally:

    python3 tools/build_site.py          # -> _site/ (--offline: no GitHub API call for the newest release)
    python3 -m http.server -d _site 8000

Workflow **Pages** (`.github/workflows/pages.yml`) publishes it on pushes to `main` that touch the site or the data,
and after every Release run. A gameplay clip `site/clips/<demo id>.webm` (or `.mp4`) is shown next to that
demo's animated diagram (ids: the `DEMOS` list in `tools/build_site.py`).

## Command line

`--skirmish` (straight into a game against three AIs), `--selftest`, `--combattest`, `--nettest`
(headless checks that print their results; on Windows run them through `cargo run --` to see the output),
`--icons FILE.png` (draws every strategic and order icon into one picture).
See `CLAUDE.md` for the architecture and the debug environment variables.
