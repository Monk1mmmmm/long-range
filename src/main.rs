//! Long Range - game executable: window, main menu, lobby and the host/client session loop.
// Note: no `windows_subsystem = "windows"`: the console window carries the log, which is what
// people need when the game fails to start on their GPU (`longrange.exe > log.txt 2>&1`).

use bevy::prelude::*;
use bevy_egui::egui;
use longrange::ai::{Ai, AiKind, Ais, AI_KINDS};
use longrange::data::{asset_root, DataPack, Defs};
use longrange::i18n::tr;
use longrange::{tr, tx};
use longrange::map::*;
use longrange::net::*;
use longrange::netplay::{ClientSim, HostSim};
use longrange::replay::{self, Playback, Recorder, ReplayInfo, ReplayStart};
use longrange::sim::*;
use longrange::sim::Command;
use longrange::simrun::SimRun;
use longrange::view::{self, bench::Bench, terrain::MainCamera, LocalCommands, ViewState};

mod selftest;
use selftest::*;

const SIZES: [(usize, &str); 3] = [(192, tx!("lobby.size_small")), (256, tx!("lobby.size_medium")), (384, tx!("lobby.size_large"))];

struct Slot {
    kind: u8,
    name: String,
    team: u8,
    faction: u8,
    /// Index into `rules.player_colors`; every slot has its own.
    color: u8,
    /// AI slots: which AI plays it.
    ai: AiKind,
    conn: u32,
    /// Fingerprint of that player's game data (from `Hello`).
    hash: u64,
}

/// Someone in the lobby who only watches the game (`conn` 0: the host).
struct Observer {
    name: String,
    conn: u32,
    hash: u64,
}

/// Most observers a lobby takes.
const MAX_OBSERVERS: usize = 8;

struct HostLobby {
    host: Host,
    slots: Vec<Slot>,
    observers: Vec<Observer>,
    /// 0..SIZES.len() are random maps, the rest index into `maps`.
    map_choice: usize,
    maps: Vec<String>,
    /// Player count for random maps (premade maps bring their own start positions).
    players: usize,
    dirty: bool,
    lan_ip: String,
    /// `MODE_ANNIHILATION` or `MODE_POINTS`.
    mode: u8,
    /// Control points mode: points every team starts with; 0 = the value in the game data.
    cp_start: u32,
    /// Game data: 0 = built-in, k = `presets[k - 1]`.
    preset: usize,
    presets: Vec<String>,
    /// Seed of the random map (re-rolled from the Game options tab).
    seed: u64,
    /// The chosen map, made for the current choice (see `map_key`), and its preview picture.
    map: Option<(MapKey, MapData)>,
    preview: Vec<u8>,
    starts: Vec<(f32, f32)>,
    /// The control points the game will use (0..1 across, see `MapData::control_points`).
    points: Vec<(f32, f32)>,
    tex: Option<egui::TextureHandle>,
    /// Thumbnails of the premade maps for the Map tab (made one per frame).
    thumbs: Vec<Option<egui::TextureHandle>>,
    /// Right-hand tab: 0 = game options, 1 = map.
    tab: u8,
    /// The map's neutral and hostile buildings are known from the start.
    reveal_props: bool,
    /// Infantry capture enemy buildings other than factories (`Game.infantry_capture`).
    infantry_capture: bool,
    /// Infantry dig trenches under themselves (`Game.dig_in`, on by default; no lobby checkbox).
    dig_in: bool,
    /// Every player gets the game speed slider (`Game.speed_control`, off by default).
    speed_control: bool,
    /// Everyone sees every player's mass and energy income in the player list (`Game.eco_public`).
    eco_public: bool,
    /// Wrecks and ruins block land units' paths (`Game.rubble_blocks`); set from the data
    /// (`rules.rubble_blocks_paths`) whenever the game data changes.
    rubble_blocks: bool,
    /// The old behaviour: repairs go on while a unit is under fire (`Game.repair_under_fire`, off by default).
    repair_under_fire: bool,
    /// Weather: k = `rules.weather[k]`, the length of the list = random (`Game.weather`).
    weather: usize,
    /// Start positions of each premade map.
    counts: Vec<usize>,
    /// Ground of random maps: 0 = picked by the seed, k = `surface::BIOMES[k - 1]`.
    biome: usize,
    /// The map picture each connection was sent last (its hash), so it is sent only when it changes.
    sent_preview: Vec<(u32, u64)>,
}

/// What a lobby's map depends on: (choice, players, seed, data hash, biome).
type MapKey = (usize, usize, u64, u64, usize);
const PREVIEW: usize = 256;

impl HostLobby {
    fn mode_label(&self) -> &'static str {
        if self.mode == MODE_POINTS {
            tr!("lobby.mode_points")
        } else {
            tr!("lobby.mode_annihilation")
        }
    }
    /// Starting points of a control points game: the lobby's choice or the game data's value.
    fn cp_points(&self, defs: &Defs) -> f32 {
        if self.cp_start == 0 { defs.rules.cp_start_points } else { self.cp_start as f32 }
    }
    fn weather_label(&self, defs: &Defs) -> String {
        match defs.rules.weather.get(self.weather) {
            Some(w) => longrange::i18n::weather_name(w).to_string(),
            None => tr!("lobby.weather_random").to_string(),
        }
    }
    /// The weather the game is played in (a random choice is made at the start).
    fn weather_index(&self, defs: &Defs) -> u8 {
        let n = defs.rules.weather.len().max(1);
        if self.weather < n {
            return self.weather as u8;
        }
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        ((t ^ self.seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 33) as u8 % n as u8
    }
    fn preset_label(&self) -> String {
        match self.preset {
            0 => tr!("lobby.built_in").to_string(),
            k => self.presets.get(k - 1).cloned().unwrap_or_default(),
        }
    }
    fn map_label(&self) -> String {
        match SIZES.get(self.map_choice) {
            Some((n, name)) => tr!("lobby.random_size", tr(name), *n as f32 * CELL, *n as f32 * CELL),
            None => self.maps.get(self.map_choice - SIZES.len()).map(|m| longrange::data::split_map(m).0.to_string()).unwrap_or_default(),
        }
    }
    /// Number of start positions of the chosen map.
    fn start_count(&self) -> usize {
        match SIZES.get(self.map_choice) {
            Some(_) => self.players,
            None => self.counts.get(self.map_choice - SIZES.len()).copied().unwrap_or(0),
        }
        .clamp(2, MAX_PLAYERS)
    }
    /// Makes the slot list match the map: one slot per start position. Players whose slot is
    /// removed become observers.
    fn resize_slots(&mut self, faction: u8) {
        let n = self.start_count();
        while self.slots.len() > n {
            if let Some(s) = self.slots.pop() {
                if s.kind == 2 {
                    self.observers.push(Observer { name: s.name, conn: s.conn, hash: s.hash });
                }
            }
        }
        while self.slots.len() < n {
            let k = self.slots.len() as u8;
            let color = (0u8..).find(|c| self.slots.iter().all(|s| s.color != *c)).unwrap_or(k);
            self.slots.push(Slot { kind: 0, name: String::new(), team: k, faction, color, ai: AI_KINDS[0], conn: 0, hash: 0 });
        }
        self.dirty = true;
    }
    fn map_key(&self, defs: &Defs) -> MapKey {
        let random = self.map_choice < SIZES.len();
        (self.map_choice, if random { self.players } else { 0 }, if random { self.seed } else { 0 }, defs.hash, if random { self.biome } else { 0 })
    }
    // **Lobby**: players on left, observers under them (up to 8: "Watch instead" / "Take slot", `C2S::Observe`; joiners
    // find no open slot and players whose slot smaller map removes become observers). Observer plays as `sim::OBSERVER`
    // (no player: sees everything, gives no commands, not in `S2C::Peers`, so never takes over as host); on right map preview (`terrain::map_preview`, start numbers drawn
    // on top) and tabs Game options (mode, points, data preset, players / re-roll for random maps, "AI
    // reclaims trees and rocks" -> `Ai.reclaim`, "Neutral and hostile buildings known from start" -> `Game.reveal_props`: `intel.rs` puts
    // them into contact memory once as remembered (stale) buildings, view only) and Map (list with thumbnails). Random map is made when
    // chosen (`HostLobby::ensure_map`, seed `HostLobby.seed`), so game uses previewed map; clients get
    // picture in `LobbyInfo.preview`.
    /// Makes (or loads) the chosen map if the choice changed, with its preview picture.
    fn ensure_map(&mut self, defs: &Defs) -> Result<(), String> {
        let key = self.map_key(defs);
        if self.map.as_ref().map_or(false, |m| m.0 == key) {
            return Ok(());
        }
        let map = match SIZES.get(self.map_choice) {
            Some((n, _)) => {
                let mut m = MapData::generate(*n, self.seed, self.slots.len());
                if let Some(b) = self.biome.checked_sub(1).and_then(|k| longrange::surface::BIOMES.get(k)) {
                    m.paint_ground(*b);
                }
                m.scatter_features(&defs.rules.features, self.seed, 1.0);
                m
            }
            None => longrange::data::load_map(&self.maps[self.map_choice - SIZES.len()])?,
        };
        self.preview = view::terrain::map_preview(&map, defs, PREVIEW);
        self.starts = map.starts.iter().map(|s| map.pic_uv(*s)).collect();
        self.points = map.control_points().iter().map(|s| map.pic_uv(*s)).collect();
        self.tex = None;
        self.map = Some((key, map));
        self.dirty = true;
        Ok(())
    }
    fn options_text(&self, defs: &Defs) -> String {
        let mut t = tr!("lobby.mode_button", self.mode_label());
        if self.mode == MODE_POINTS {
            t += &tr!("lobby.summary_points", self.cp_points(defs));
        }
        t += &tr!("lobby.summary_data", self.preset_label());
        let off = defs.rules.switched_off();
        if !off.is_empty() {
            t += &tr!("lobby.summary_switched_off", off.join(", "));
        }
        t += &tr!("lobby.summary_props", if self.reveal_props { tr!("lobby.yes") } else { tr!("lobby.no") });
        if self.infantry_capture {
            t += &tr!("lobby.summary_infantry_capture", tr!("lobby.yes"));
        }
        // Infantry dig-in is always on now, so the summary does not list it (lobby checkbox below).
        // if self.dig_in {
        //     t += &tr!("lobby.summary_dig_in", tr!("lobby.yes"));
        // }
        if self.speed_control {
            t += &tr!("lobby.summary_speed_control", tr!("lobby.yes"));
        }
        t += &tr!("lobby.summary_eco_public", if self.eco_public { tr!("lobby.yes") } else { tr!("lobby.no") });
        t += &tr!("lobby.summary_rubble_blocks", if self.rubble_blocks { tr!("lobby.yes") } else { tr!("lobby.no") });
        if self.repair_under_fire {
            t += &tr!("lobby.summary_repair_under_fire", tr!("lobby.yes"));
        }
        t += &tr!("lobby.summary_weather", self.weather_label(defs));
        if self.map_choice < SIZES.len() {
            let b = self.biome.checked_sub(1).and_then(|k| longrange::surface::BIOMES.get(k).copied()).unwrap_or(longrange::surface::Biome::from_seed(self.seed));
            t += &tr!("lobby.summary_terrain", longrange::i18n::biome_name(b));
        }
        t
    }
    /// Gives slot `k` that colour; whoever had it gets the colour slot `k` had.
    fn set_color(&mut self, k: usize, c: u8) {
        if let Some(j) = self.slots.iter().position(|s| s.color == c) {
            self.slots[j].color = self.slots[k].color;
        }
        self.slots[k].color = c;
        self.dirty = true;
    }
    /// Moves that connection's player (`conn` 0: the host), or an observer, into the open slot `to`.
    fn take_slot(&mut self, conn: u32, to: usize) -> bool {
        if self.slots.get(to).map_or(true, |s| s.kind != 0) {
            return false;
        }
        if let Some(from) = self.slot_of(conn) {
            self.slots.swap(from, to);
        } else if let Some(o) = self.observers.iter().position(|o| o.conn == conn) {
            let o = self.observers.remove(o);
            let s = &mut self.slots[to];
            (s.kind, s.name, s.conn, s.hash) = (2, o.name, o.conn, o.hash);
        } else {
            return false;
        }
        self.dirty = true;
        true
    }
    /// The slot of that connection's player (`conn` 0: the host), if it has one.
    fn slot_of(&self, conn: u32) -> Option<usize> {
        self.slots.iter().position(|s| s.kind == 2 && s.conn == conn)
    }
    /// Moves that connection's player (`conn` 0: the host) to the observers, or from them to the
    /// first open slot. Returns false when that is not possible.
    fn observe(&mut self, conn: u32, watch: bool, faction: u8) -> bool {
        if watch {
            let Some(k) = self.slot_of(conn) else { return false };
            if self.observers.len() >= MAX_OBSERVERS {
                return false;
            }
            let s = &mut self.slots[k];
            self.observers.push(Observer { name: std::mem::take(&mut s.name), conn, hash: s.hash });
            s.kind = 0;
            s.conn = 0;
            s.faction = faction;
        } else {
            let Some(o) = self.observers.iter().position(|o| o.conn == conn) else { return false };
            let Some(s) = self.slots.iter_mut().find(|s| s.kind == 0) else { return false };
            let o = self.observers.remove(o);
            (s.kind, s.name, s.conn, s.hash) = (2, o.name, o.conn, o.hash);
        }
        self.dirty = true;
        true
    }
    /// Lobby state as that connection (`conn` 0: the host) sees it.
    fn info(&self, conn: u32, defs: &Defs) -> LobbyInfo {
        let you = self.slot_of(conn).map_or(-1, |k| k as i8);
        LobbyInfo {
            slots: self.slots.iter().map(|s| SlotInfo { kind: s.kind, name: s.name.clone(), team: s.team, faction: s.faction, ai: s.ai.id(), color: s.color }).collect(),
            map_name: self.map_label(),
            you,
            extra: self.options_text(defs),
            preview: self.preview.clone(),
            preview_side: PREVIEW as u16,
            preview_same: false,
            starts: self.starts.clone(),
            points: if self.mode == MODE_POINTS { self.points.clone() } else { vec![] },
            observers: self.observers.iter().map(|o| o.name.clone()).collect(),
            observing: self.observers.iter().any(|o| o.conn == conn),
            map_file: self.map_file(),
            preset: self.preset_name(),
            data_hash: defs.hash,
        }
    }
    /// Folder name of the chosen premade map; empty for a random map.
    fn map_file(&self) -> String {
        self.map_choice.checked_sub(SIZES.len()).and_then(|k| self.maps.get(k)).cloned().unwrap_or_default()
    }
    /// The chosen data preset; empty for the built-in data.
    fn preset_name(&self) -> String {
        self.preset.checked_sub(1).and_then(|k| self.presets.get(k)).cloned().unwrap_or_default()
    }
    /// What the game browser shows of this lobby.
    fn ad(&self, defs: &Defs) -> GameAd {
        let count = |k: u8| self.slots.iter().filter(|s| s.kind == k).count() as u8;
        GameAd {
            host: String::new(),
            map: self.map_file(),
            cells: SIZES.get(self.map_choice).map_or(0, |s| s.0 as u16),
            preview: ad_preview(&self.preview, PREVIEW),
            starts: self.starts.iter().map(|(x, y)| ((x * 255.0).round().clamp(0.0, 255.0) as u8, (y * 255.0).round().clamp(0.0, 255.0) as u8)).collect(),
            humans: count(2),
            ais: count(3),
            slots: self.slots.len() as u8 - count(1),
            observers: self.observers.len() as u8,
            can_watch: self.observers.len() < MAX_OBSERVERS,
            mode: self.mode,
            preset: self.preset_name(),
            data_hash: defs.hash,
            started: false,
            away: 0,
        }
    }
}

struct ClientLobby {
    client: Client,
    info: Option<LobbyInfo>,
    pending: Option<(MapData, u8)>,
    /// The map preview the host sent (keyed by a checksum of its pixels).
    tex: Option<(u64, egui::TextureHandle)>,
    /// Whether the host's premade map (folder name) is on this computer.
    have_map: Option<(String, bool)>,
}

/// Two maps are the same map (a saved copy may differ from the original by rounding).
fn same_map(a: &MapData, b: &MapData) -> bool {
    a.dims() == b.dims()
        && a.heights.len() == b.heights.len()
        && a.heights.iter().zip(&b.heights).all(|(x, y)| (x - y).abs() < 0.01)
        && a.starts == b.starts
        && a.deposits.len() == b.deposits.len()
        && a.props.len() == b.props.len()
        && a.features.len() == b.features.len()
        && a.layers.len() == b.layers.len()
        && a.masks == b.masks
        && a.lake_of == b.lake_of
}

/// Keeps the map a host sent in `assets/maps`: under its folder name, or (when another map has
/// that name here) the first free `name_2`, `name_3`... Nothing is written when the same map is
/// already there. Returns the folder it is in.
fn keep_map(map: &MapData, file: &str) -> Result<String, String> {
    let base = longrange::data::clean_name(file).replace(' ', "_");
    if base.is_empty() {
        return Err("the map has no usable name".into());
    }
    for k in 1..100 {
        let name = if k == 1 { base.clone() } else { format!("{base}_{k}") };
        let dir = longrange::data::map_dir(&name);
        if !dir.join("map.json").exists() {
            let dir = longrange::data::user_maps_dir().join(&name);
            map.save(&dir)?;
            return Ok(name);
        }
        if MapData::load(&dir).map_or(false, |m| same_map(&m, map)) {
            return Ok(name);
        }
    }
    Err("too many maps of that name".into())
}

/// Keeps the host's data preset among the presets: under its name, or `name 2`, `name 3`... when
/// a different preset has that name here. Nothing is written when the same one is already there.
fn keep_preset(pack: &DataPack) -> Result<Option<String>, String> {
    let root = asset_root();
    let base = longrange::data::clean_name(&pack.name);
    if base.is_empty() {
        return Ok(None);
    }
    for k in 1..100 {
        let name = if k == 1 { base.clone() } else { longrange::data::clean_name(&format!("{} {k}", base.chars().take(28).collect::<String>())) };
        if !DataPack::exists(&root, &name) {
            let mut p = pack.clone();
            p.name = name.clone();
            p.files.clear();
            p.save()?;
            return Ok(Some(name));
        }
        if DataPack::preset(&root, &name).map_or(false, |h| h.rules == pack.rules && h.factions == pack.factions) {
            return Ok(Some(name));
        }
    }
    Err("too many presets of that name".into())
}

// **Downloads**: host's map and data already travel in `S2C::Start`; client then keeps them
// (`keep_downloads`, background thread): premade map goes to `assets/maps/<folder>` (or `<folder>_2`... when a
// different map has that name, `same_map`), named preset to presets (`name 2`... likewise), model/icon files via
// `store_assets` as before. Client lobby says whether map and data are here or will be downloaded
// (`LobbyInfo.map_file/preset/data_hash`).
/// Saves what the host sent for this game (its premade map, its data preset) so this player has
/// them from now on, in the background.
fn keep_downloads(map: Option<(MapData, String)>, pack: Option<DataPack>) {
    std::thread::spawn(move || {
        if let Some((map, file)) = map {
            match keep_map(&map, &file) {
                Ok(name) => info!("the host's map is in assets/maps/{name}"),
                Err(e) => warn!("could not save the host's map {file}: {e}"),
            }
        }
        if let Some(pack) = pack {
            match keep_preset(&pack) {
                Ok(Some(name)) => info!("the host's game data is the preset '{name}'"),
                Ok(None) => {}
                Err(e) => warn!("could not save the host's game data '{}': {e}", pack.name),
            }
        }
    });
}

enum Role {
    /// `away`: players whose connection broke (or who are expected back after this machine took
    /// over as host). `quiet`: seconds since each connection was last heard from. `ai_reclaim`:
    /// the lobby's AI option, passed on to whoever takes over next.
    /// `run`: the simulation on its own thread (`sim_thread`; none: it runs in the app's world, as
    /// for the benchmark). `idle`: seconds of frames that went by while it was busy.
    Host { host: Host, remote: Vec<(u32, u8)>, sim: HostSim, away: Away, quiet: Vec<(u32, f32)>, ai_reclaim: bool, run: Option<SimRun>, idle: f32 },
    /// `heard`: seconds since the last frame from the host. `rejoin`: the connection being made
    /// again, to the same host or to the player taking over. `skip`: players who could not take
    /// over. `verify`: reconnected to the same host, its full state has not come yet (a host that
    /// turns us away from its lobby or menu has left the game: someone else takes over).
    Client { client: Client, sim: ClientSim, heard: f32, rejoin: Option<Rejoin>, skip: Vec<u8>, verify: bool },
    /// Playing back a replay: no network, the commands come from the file.
    Replay(Box<ReplayRun>),
}

/// A replay being watched: the controls' state. Its `replay::Playback` is a resource of the world that
/// simulates it: the simulation thread's (`run`, as a host's), or the app's world without one.
struct ReplayRun {
    /// The replay's first and last tick, and where it first differed from the recording.
    first: u32,
    end: u32,
    desync: Option<u32>,
    speed: f32,
    paused: bool,
    /// Jumping to this tick.
    seek: Option<u32>,
    run: Option<SimRun>,
    /// Frame time that passed while the simulation thread was busy.
    idle: f32,
}

/// A host that sends nothing for this long (turns arrive ten times a second, pongs every
/// second even while paused) is taken for gone.
const HOST_SILENT_SECS: f32 = 10.0;
/// A client that sends nothing for this long (it pings every second) is taken for gone: a
/// connection that died without a word (cable, Wi-Fi, VPN) never reports an error to the reader.
const CLIENT_SILENT_SECS: f32 = 20.0;
/// How long the player taking over as host waits for the others to reconnect.
const REJOIN_WAIT_SECS: f32 = 20.0;
/// How long a host waits for a player whose connection broke (the game pauses meanwhile; any
/// player may resume it without them). Then that player resigns.
const DROP_WAIT_SECS: f32 = 180.0;
/// How long a client whose connection to the host broke tries to reach that host again before
/// it takes the host for gone (host migration). A host that refuses the connection (its game has
/// ended) or says it quits (`S2C::Leaving`) is given up on at once.
const RECONNECT_SECS: u64 = 45;

/// **Dropped players** (host side): a player whose connection breaks does not resign. The game
/// pauses (`pause`), every machine shows who it waits for (`S2C::Away`), and that player can
/// come back for `DROP_WAIT_SECS`: their client reconnects by itself (`C2S::Rejoin`, `RECONNECT_SECS`),
/// or after a crash or restart they join again from the game browser under the same name
/// (`C2S::Hello`, answered with `S2C::Start` and the current state). Any player may resume the
/// game meanwhile and play on without them; the wait still runs out. A player who quits on
/// purpose sends `C2S::Leave` and resigns at once; a host that quits sends `S2C::Leaving`, so
/// the others take over at once instead of trying to reconnect.
#[derive(Default)]
struct Away {
    /// Players and the seconds left to come back.
    list: Vec<(u8, f32)>,
    /// The game was paused because of them (not by a player): it resumes once nobody is away.
    pause: bool,
}

/// A connection being made again (`Role::Client`): to player `to` (the host, or the player
/// taking over), `back`: to the host this client lost (not one that took over).
struct Rejoin {
    to: u8,
    rx: std::sync::mpsc::Receiver<Result<Client, String>>,
    back: bool,
}

/// The line shown while players are away: their names and the seconds left of the shortest wait.
fn away_note(game: &Game, away: &[(u8, f32)]) -> Option<String> {
    if away.is_empty() {
        return None;
    }
    let names: Vec<String> = away.iter().map(|&(p, _)| game.players.get(p as usize).map_or(tr!("connection.player_fallback", p), |pl| pl.name.clone())).collect();
    let left = away.iter().map(|a| a.1).fold(f32::MAX, f32::min).max(0.0);
    Some(tr!("connection.waiting_for", names.join(", "), left.ceil()))
}

fn send_all(host: &Host, remote: &[(u32, u8)], m: &S2C) {
    for (conn, _) in remote {
        host.send_msg(*conn, m);
    }
}

/// Tells every client (and the game browser) who is away.
fn send_away(host: &Host, remote: &[(u32, u8)], away: &Away) {
    send_all(host, remote, &S2C::Away(away.list.iter().map(|&(p, t)| (p, t.max(0.0).ceil() as u16)).collect()));
    host.set_away(away.list.len() as u8);
}

/// The map a player joining a game in progress starts from: the one the game began on (the
/// state carries the changes to the ground).
fn start_map(world: &World) -> MapData {
    let mut map = world.resource::<MapData>().clone();
    map.heights = world.resource::<Ground>().base.clone();
    map
}

/// Our game data for a player whose own differs, with the model and picture files the standard
/// game does not have.
fn data_for_others(defs: &Defs) -> DataPack {
    let mut p = (*defs.pack).clone();
    if let Ok(standard) = Defs::load(&asset_root()) {
        p.attach_assets(&asset_root(), defs, &standard);
    }
    p
}

/// The host left and this client is next in line: it becomes the host, from the last state the
/// old host confirmed. The AIs start again there (their few own variables are not part of the
/// game state), the old host's player resigns, and the game pauses while the other players get
/// `REJOIN_WAIT_SECS` to reconnect (they are `Away`).
fn take_over(world: &mut World, sim: &mut ClientSim, me: u8, name: &str) -> Result<Role, String> {
    let host = Host::start(name)?;
    info!("the host left; this machine takes over as host");
    let snap = sim.host_lost().clone();
    restore(world, &snap);
    flush_limbo(world);
    let seed = (snap.game.tick as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let ais = world.resource::<Game>().players.iter().enumerate().filter(|(_, pl)| pl.is_ai && pl.alive).map(|(k, pl)| {
        let mut ai = Ai::with_kind(k as u8, seed, AiKind::from_id(pl.ai_kind));
        ai.reclaim = sim.ai_reclaim;
        ai
    });
    let ais = Ais(ais.collect());
    world.insert_resource(ais);
    let mut hsim = HostSim::new(world);
    if let Some(old) = sim.host_player {
        hsim.command(world, old, 0, 0, Command::Resign);
    }
    host.set_started(&world.resource::<MapData>().name);
    let list: Vec<(u8, f32)> = sim.peers.iter().map(|p| p.0).filter(|&p| p != me).map(|p| (p, REJOIN_WAIT_SECS)).collect();
    host.set_away(list.len() as u8);
    let away = Away { pause: !list.is_empty(), list };
    let run = sim_thread(world);
    Ok(Role::Host { host, remote: vec![], sim: hsim, away, quiet: vec![], ai_reclaim: sim.ai_reclaim, run, idle: 0.0 })
}

/// Tells every client who would take over if this host left.
fn send_peers(host: &Host, remote: &[(u32, u8)], me: u8, ai_reclaim: bool) {
    // Observers never take over: they are not in the list (they still get it).
    let peers: Vec<(u8, Option<std::net::IpAddr>)> = remote.iter().filter(|r| r.1 != OBSERVER).map(|&(conn, p)| (p, host.peer_ip(conn))).collect();
    for (conn, _) in remote {
        host.send_msg(*conn, &S2C::Peers { host: me, peers: peers.clone(), ai_reclaim });
    }
}

/// A player (re)joins the game in progress on connection `id`: they get the full state, the
/// pause, the game speed and who is away. (`S2C::Start` comes first for one who joins anew.)
#[allow(clippy::too_many_arguments)]
fn welcome(world: &mut World, host: &Host, remote: &mut Vec<(u32, u8)>, quiet: &mut Vec<(u32, f32)>, paused: Option<u8>, speed: f32, id: u32, player: u8) {
    remote.push((id, player));
    quiet.push((id, 0.0));
    if let Ok(data) = bincode::serialize(&make_snapshot(world)) {
        host.send(id, &frame(TAG_SNAP, data));
    }
    if paused.is_some() {
        host.send_msg(id, &S2C::Paused(paused));
    }
    if speed != 1.0 {
        host.send_msg(id, &S2C::Speed(speed));
    }
}

/// The host's simulation on a thread of its own (`simrun`), with the app's world kept as the view's
/// copy. None without a view (headless tests), for the benchmark (it times the ticks in the frame)
/// and with `LR_SIMTHREAD=0`.
fn sim_thread(world: &mut World) -> Option<SimRun> {
    if !world.contains_resource::<ViewState>() || world.contains_resource::<Bench>() || std::env::var("LR_SIMTHREAD").is_ok_and(|v| v == "0") {
        return None;
    }
    Some(SimRun::new(fork_world(world)))
}

/// What a batch of ticks on the simulation thread left behind (a resource of the simulation world
/// until the session collects it): the host's scheduler, each tick's turn with the replay's state
/// fingerprint when one is due, and the ticks it had no time for.
#[derive(Resource)]
struct Ran {
    sim: HostSim,
    turns: Vec<(S2C, Option<(u64, replay::StatsSheet)>)>,
    left: u32,
}

/// Most wall time a batch of ticks on the simulation thread runs for before the view gets the state
/// (at a high game speed; at normal speed a batch is the one tick due).
const BATCH_SECS: f32 = 0.05;

/// Runs up to `n` host ticks on `w`, the first with `cmds`, until `stop` says to stop.
fn host_ticks(w: &mut World, sim: &mut HostSim, cmds: Vec<(u8, Command)>, n: u32, hashing: bool, rec: bool, mut stop: impl FnMut(&mut World) -> bool) -> (Vec<(S2C, Option<(u64, replay::StatsSheet)>)>, u32) {
    let mut cmds = Some(cmds);
    let mut turns = vec![];
    for k in 0..n {
        if k > 0 && stop(w) {
            return (turns, n - k);
        }
        let turn = sim.tick(w, cmds.take().unwrap_or_default(), hashing);
        let hash = match &turn {
            // The fingerprint and the post-game statistics (so a replay that ends early still has them).
            S2C::Turn { tick, .. } if rec && tick % replay::HASH_EVERY == 0 => Some((
                // Replay fingerprints fall on network ones: the host took it already when hashing.
                sim.hash_of(*tick).unwrap_or_else(|| state_hash(&make_snapshot(w))),
                replay::StatsSheet::new(w.resource::<Game>(), w.resource::<Defs>()),
            )),
            _ => None,
        };
        turns.push((turn, hash));
    }
    (turns, 0)
}

/// A host tick's turn goes to the clients and into the replay (with the state fingerprint `hash`).
fn deliver(host: &Host, remote: &[(u32, u8)], rec: Option<&mut Recorder>, turn: &S2C, hash: Option<(u64, replay::StatsSheet)>) {
    if let (Some(rec), S2C::Turn { tick, cmds }) = (rec, turn) {
        rec.push(*tick, cmds.iter().map(|(p, _, c)| (*p, c.clone())).collect());
        if let Some((h, sheet)) = hash {
            rec.hash(*tick, h);
            rec.stats(sheet);
        }
    }
    if !remote.is_empty() {
        if let Ok(data) = bincode::serialize(turn) {
            let f = frame(TAG_MSG, data);
            for (conn, _) in remote {
                host.send(*conn, &f);
            }
        }
    }
}

struct Session {
    role: Role,
    acc: f32,
    /// Host: the game is paused, by that player.
    paused: Option<u8>,
    /// Host: commands (with their player) that came in while no tick was due; the next tick takes them.
    held: Vec<(u8, Command)>,
    /// Host: the game speed last sent to the clients (lobby option "speed slider").
    speed_sent: f32,
    /// The replay being recorded (`Settings::save_replays`).
    rec: Option<Recorder>,
}

/// Starts recording a game that begins with `map` and `state`, as player `me` sees it
/// (none when replays are switched off in the settings, or `LR_NOREPLAY` is set).
fn start_recording(world: &World, map: &MapData, state: &Snapshot, me: u8) -> Option<Recorder> {
    if !world.resource::<longrange::settings::Settings>().save_replays || std::env::var("LR_NOREPLAY").is_ok() || world.contains_resource::<Bench>() {
        return None;
    }
    let pack = (*world.resource::<Defs>().pack).clone();
    let info = ReplayInfo::new(&state.game, &map.name, &pack.name, me);
    let start = ReplayStart { map: map.clone(), pack, state: state.clone() };
    match Recorder::start(&replay::dir(), &info, &start) {
        Ok(r) => Some(r),
        Err(e) => {
            warn!("cannot record a replay in {}: {e}", replay::dir().display());
            None
        }
    }
}

/// Opens a replay file for watching: its game data, the map and the starting state, seen by everybody.
fn start_replay(world: &mut World, path: &std::path::Path, base: &Defs) -> Result<Session, String> {
    let l = replay::load(path)?;
    let defs = Defs::from_pack(l.start.pack.clone())?;
    // Model and picture files a preset brought along (a client's recording of a host's preset).
    if !l.start.pack.files.is_empty() {
        l.start.pack.store_assets(&asset_root());
    }
    world.insert_resource(if defs.hash == base.hash { base.clone() } else { defs });
    let pb = Playback::begin(world, l);
    let (first, end) = (pb.first, pb.end);
    view::start_view(world, OBSERVER, true);
    let mut run = sim_thread(world);
    match run.as_mut() {
        Some(r) => r.world().insert_resource(pb),
        None => world.insert_resource(pb),
    }
    // LR_SPEED: the speed it starts at (as the slider sets it, x0.25-x32).
    let speed = std::env::var("LR_SPEED").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(1.0).clamp(0.25, 32.0);
    let r = ReplayRun { first, end, desync: None, speed, paused: false, seek: None, run, idle: 0.0 };
    Ok(Session { role: Role::Replay(Box::new(r)), acc: 0.0, paused: None, held: vec![], speed_sent: 1.0, rec: None })
}

/// The preset editor: a preset is a named copy of the game data that can be changed freely.
#[derive(Default)]
struct PresetUi {
    names: Vec<String>,
    /// The preset being edited (with changes that may not be saved yet).
    pack: Option<DataPack>,
    new_name: String,
    /// 0 = rules.json, k = faction file k - 1.
    file: usize,
    /// Units of the open faction file: (id, name).
    units: Vec<(String, String)>,
    unit: usize,
    /// The JSON being edited: the rules file, or one unit.
    text: String,
    msg: String,
    confirm_delete: bool,
    /// Edit the raw JSON instead of the form.
    raw: bool,
    /// `text` parsed, for the form (`Null` when it does not parse).
    value: serde_json::Value,
    /// Names the form's drop-down lists offer.
    ctx: longrange::preset_form::FormCtx,
}

impl PresetUi {
    fn new() -> PresetUi {
        PresetUi { names: DataPack::list(&asset_root()), ..Default::default() }
    }
    fn open(&mut self, name: &str) {
        match DataPack::preset(&asset_root(), name) {
            Ok(p) => {
                self.pack = Some(p);
                self.file = 0;
                self.unit = 0;
                self.msg.clear();
                self.show();
            }
            Err(e) => self.msg = e,
        }
        self.confirm_delete = false;
    }
    /// Puts the selected file or unit into the text box.
    fn show(&mut self) {
        let Some(pack) = &self.pack else { return };
        self.units.clear();
        self.ctx = longrange::preset_form::FormCtx::from_pack(pack);
        if self.file == 0 || self.file > pack.factions.len() {
            self.file = 0;
            self.text = pack.rules.clone();
            self.value = serde_json::from_str(&self.text).unwrap_or_default();
            return;
        }
        let v: serde_json::Value = serde_json::from_str(&pack.factions[self.file - 1].1).unwrap_or_default();
        let list = v["units"].as_array().cloned().unwrap_or_default();
        self.units = list.iter().map(|u| (u["id"].as_str().unwrap_or("?").to_string(), u["name"].as_str().unwrap_or("").to_string())).collect();
        self.unit = self.unit.min(list.len().saturating_sub(1));
        self.text = list.get(self.unit).map(|u| serde_json::to_string_pretty(u).unwrap_or_default()).unwrap_or_default();
        self.value = serde_json::from_str(&self.text).unwrap_or_default();
    }
    /// The form changed `value`: the text follows it (that is what `edited` and saving read).
    fn form_changed(&mut self) {
        self.text = serde_json::to_string_pretty(&self.value).unwrap_or_default();
        if self.file > 0 {
            if let Some(u) = self.units.get_mut(self.unit) {
                *u = (self.value["id"].as_str().unwrap_or("?").to_string(), self.value["name"].as_str().unwrap_or("").to_string());
            }
        }
    }
    /// The pack with the text box written back into it.
    fn edited(&self) -> Result<DataPack, String> {
        let mut pack = self.pack.clone().ok_or("no preset open")?;
        if self.file == 0 {
            serde_json::from_str::<serde_json::Value>(&self.text).map_err(|e| format!("rules.json: {e}"))?;
            pack.rules = self.text.clone();
        } else {
            let f = pack.factions.get_mut(self.file - 1).ok_or("no such file")?;
            let mut v: serde_json::Value = serde_json::from_str(&f.1).map_err(|e| e.to_string())?;
            let u: serde_json::Value = serde_json::from_str(&self.text).map_err(|e| format!("unit JSON: {e}"))?;
            let list = v["units"].as_array_mut().ok_or("the faction file has no units")?;
            match list.get_mut(self.unit) {
                Some(slot) => *slot = u,
                None => list.push(u),
            }
            f.1 = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        }
        Ok(pack)
    }
    /// Checks the edited data the way the game loads it, and writes the preset if it is sound.
    fn save(&mut self) {
        let done = self.edited().and_then(|pack| {
            Defs::from_pack(pack.clone())?;
            pack.save()?;
            Ok(pack)
        });
        match done {
            Ok(pack) => {
                self.msg = tr!("preset_editor.saved", pack.name);
                self.pack = Some(pack);
                self.show();
            }
            Err(e) => self.msg = tr!("preset_editor.not_saved", e),
        }
    }
    /// Adds a copy of the open unit behind it, or removes the open unit (kept in memory until saved).
    fn change_units(&mut self, copy: bool) {
        let Ok(mut pack) = self.edited() else {
            self.msg = tr!("preset_editor.fix_json_text").into();
            return;
        };
        let Some(f) = pack.factions.get_mut(self.file.wrapping_sub(1)) else { return };
        let mut v: serde_json::Value = serde_json::from_str(&f.1).unwrap_or_default();
        let Some(list) = v["units"].as_array_mut() else { return };
        if self.unit >= list.len() {
            return;
        }
        if copy {
            let mut u = list[self.unit].clone();
            u["id"] = format!("{}_copy", u["id"].as_str().unwrap_or("unit")).into();
            u["name"] = format!("{} copy", u["name"].as_str().unwrap_or("Unit")).into();
            list.insert(self.unit + 1, u);
            self.unit += 1;
            self.msg = tr!("preset_editor.unit_copied").into();
        } else {
            list.remove(self.unit);
            self.msg = tr!("preset_editor.unit_removed").into();
        }
        f.1 = serde_json::to_string_pretty(&v).unwrap_or_default();
        self.pack = Some(pack);
        self.show();
    }
}

enum Screen {
    Menu,
    Presets(PresetUi),
    HostLobby(HostLobby),
    ClientLobby(ClientLobby),
    /// The list of games to join.
    Browse(Browser),
    /// The saved replays.
    Replays(ReplayList),
    Game(Session),
}

/// The game browser: games hosts on the network announce, refreshed every second.
struct Browser {
    disc: Discovery,
    selected: Option<std::net::IpAddr>,
    /// Map pictures by host (keyed by a checksum of the pixels).
    thumbs: std::collections::HashMap<std::net::IpAddr, (u64, egui::TextureHandle)>,
    /// Whether a premade map is on this computer, by folder name (asked again on refresh).
    have_map: std::collections::HashMap<String, bool>,
}

impl Browser {
    fn new() -> Browser {
        Browser { disc: Discovery::new(), selected: None, thumbs: Default::default(), have_map: Default::default() }
    }
    fn has_map(&mut self, name: &str) -> bool {
        *self.have_map.entry(name.to_string()).or_insert_with(|| longrange::data::map_dir(name).join("map.json").exists())
    }
}

/// The replay browser: the files in `replay::dir()`, newest first.
struct ReplayList {
    items: Vec<replay::Summary>,
    selected: Option<usize>,
    /// The delete button was pressed once: the next press deletes.
    confirm: bool,
    /// The statistics window: the sheet shown (with the game's name), and its state.
    stats: Option<(replay::StatsSheet, String)>,
    stats_ui: view::stats::StatsUi,
}

impl ReplayList {
    fn new() -> ReplayList {
        let items = replay::list(&replay::dir());
        ReplayList { selected: (!items.is_empty()).then_some(0), items, confirm: false, stats: None, stats_ui: Default::default() }
    }
}

enum ReplayAction {
    Watch(std::path::PathBuf),
    Back,
}

/// "3 min ago", or the date (UTC) for anything older than a week.
fn replay_age(date: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let ago = now.saturating_sub(date);
    if ago < 60 {
        tr!("replays.just_now").into()
    } else if ago < 3600 {
        tr!("replays.minutes_ago", ago / 60)
    } else if ago < 86400 {
        tr!("replays.hours_ago", ago / 3600)
    } else if ago < 7 * 86400 {
        tr!("replays.days_ago", ago / 86400)
    } else {
        let (y, m, d, h, mi, _) = replay::utc(date);
        format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}")
    }
}

/// The players of a replay, team by team: "A, B vs C".
fn replay_players(info: &replay::ReplayInfo) -> String {
    let mut teams: Vec<u8> = info.players.iter().map(|p| p.team).collect();
    teams.sort();
    teams.dedup();
    teams.iter().map(|&t| info.players.iter().filter(|p| p.team == t).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join(tr!("replays.versus"))
}

fn replays_ui(ui: &mut egui::Ui, l: &mut ReplayList, message: &str, width: f32, height: f32) -> Option<ReplayAction> {
    use egui::Color32;
    let mut act = None;
    ui.label(egui::RichText::new(tr!("replays.title")).size(34.0).color(Color32::from_rgb(255, 215, 100)));
    ui.label(egui::RichText::new(tr!("replays.folder", replay::dir().display())).size(12.0).weak());
    ui.add_space(8.0);
    if l.items.is_empty() {
        ui.add_space(30.0);
        ui.label(tr!("replays.none"));
        ui.add_space(30.0);
    } else {
        let clock = |t: u32| {
            let s = t / 10;
            if s >= 3600 {
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            } else {
                format!("{}:{:02}", s / 60, s % 60)
            }
        };
        egui::ScrollArea::vertical().max_height((height - 170.0).max(200.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(width);
            egui::Grid::new("replays").striped(true).num_columns(6).spacing([16.0, 6.0]).show(ui, |ui| {
                for h in [tr!("replays.col_date"), tr!("replays.col_map"), tr!("replays.col_players"), tr!("replays.col_length"), tr!("replays.col_result"), tr!("replays.col_version")] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (k, r) in l.items.iter().enumerate() {
                    let (y, m, d, h, mi, _) = replay::utc(r.info.date);
                    let resp = ui.selectable_label(l.selected == Some(k), replay_age(r.info.date)).on_hover_text(format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02} UTC\n{}", r.name()));
                    if resp.clicked() {
                        l.selected = Some(k);
                        l.confirm = false;
                    }
                    if resp.double_clicked() {
                        act = Some(ReplayAction::Watch(r.path.clone()));
                    }
                    ui.label(&r.info.map);
                    ui.add(egui::Label::new(replay_players(&r.info)).truncate()).on_hover_text(replay_players(&r.info));
                    ui.label(clock(r.ticks));
                    match r.winner {
                        Some(w) => {
                            let names: Vec<&str> = r.info.players.iter().filter(|p| p.team == w).map(|p| p.name.as_str()).collect();
                            ui.label(tr!("replays.won_by", names.join(", ")));
                        }
                        None if !r.finished => {
                            ui.label(egui::RichText::new(tr!("replays.cut_off")).weak()).on_hover_text(tr!("replays.cut_off_tip"));
                        }
                        None => {
                            ui.label("-");
                        }
                    }
                    if r.same_version() {
                        ui.label(&r.info.version);
                    } else {
                        ui.colored_label(Color32::from_rgb(255, 170, 90), &r.info.version).on_hover_text(tr!("replays.other_version_tip"));
                    }
                    ui.end_row();
                }
            });
        });
    }
    ui.add_space(10.0);
    let sel = l.selected.filter(|&k| k < l.items.len());
    ui.horizontal(|ui| {
        if ui.add_enabled(sel.is_some(), egui::Button::new(egui::RichText::new(tr!("replays.watch")).size(17.0)).min_size(egui::vec2(180.0, 38.0))).clicked() {
            if let Some(k) = sel {
                act = Some(ReplayAction::Watch(l.items[k].path.clone()));
            }
        }
        let del = if l.confirm { tr!("replays.delete_confirm") } else { tr!("replays.delete") };
        if ui.add_enabled(sel.is_some(), egui::Button::new(del).min_size(egui::vec2(150.0, 38.0))).clicked() {
            if let Some(k) = sel {
                if l.confirm {
                    let _ = std::fs::remove_file(&l.items[k].path);
                    l.items.remove(k);
                    l.selected = if l.items.is_empty() { None } else { Some(k.min(l.items.len() - 1)) };
                    l.confirm = false;
                } else {
                    l.confirm = true;
                }
            }
        }
        let has = sel.map_or(false, |k| l.items[k].has_stats);
        let b = ui.add_enabled(has, egui::Button::new(tr!("replays.stats")).min_size(egui::vec2(150.0, 38.0)));
        if b.clicked() {
            if let Some(k) = sel {
                let r = &l.items[k];
                match replay::stats(&r.path) {
                    Ok(sheet) => {
                        l.stats = Some((sheet, format!("{} - {}", r.info.map, replay_age(r.info.date))));
                        l.stats_ui.open = true;
                    }
                    Err(e) => warn!("replay statistics {}: {e}", r.path.display()),
                }
            }
        }
        if sel.is_some() && !has {
            b.on_disabled_hover_text(tr!("replays.no_stats_tip"));
        }
        if ui.add(egui::Button::new(tr!("replays.refresh")).min_size(egui::vec2(120.0, 38.0))).clicked() {
            *l = ReplayList::new();
        }
        if ui.add(egui::Button::new(tr!("common.back")).min_size(egui::vec2(120.0, 38.0))).clicked() {
            act = Some(ReplayAction::Back);
        }
    });
    // Delete / Refresh above may have shrunk the list: look the selection up again.
    if let Some(r) = l.selected.and_then(|k| l.items.get(k)) {
        if !r.same_version() {
            ui.colored_label(Color32::from_rgb(255, 170, 90), tr!("replays.other_version", &r.info.version));
        }
    }
    if !message.is_empty() {
        ui.add_space(8.0);
        ui.colored_label(Color32::from_rgb(255, 120, 105), message);
    }
    if let Some((sheet, title)) = &l.stats {
        let ctx = ui.ctx().clone();
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        view::stats::stats_window(&ctx, &mut l.stats_ui, sheet, title, esc);
        if !l.stats_ui.open {
            l.stats = None;
        }
    }
    act
}

/// Top-level application state (kept off the ECS threads: it owns sockets).
struct AppState {
    screen: Screen,
    name: String,
    ip: String,
    message: String,
    skirmish: bool,
    settings_open: bool,
    /// The "Check for updates" window (main menu), with its check or download running in the background.
    update: Option<longrange::update::Updater>,
    /// The built-in game data; a lobby or a host may put a preset in its place for one game.
    base_defs: Defs,
    /// The menu backdrop picture (`assets/ui/menu_bg.png`), loaded on the first menu frame.
    backdrop: Option<Option<egui::TextureHandle>>,
    /// The menu's copy of the current `Defs` (the menu needs it while it changes the world), made
    /// again only when the data (its hash) changes: cloning it every frame was a deep copy.
    menu_defs: Option<std::sync::Arc<Defs>>,
}

/// Back to the built-in game data (after a game or lobby that used a preset or the host's data).
fn restore_defs(world: &mut World, base: &Defs) {
    if world.resource::<Defs>().hash != base.hash {
        world.insert_resource(base.clone());
    }
}

fn local_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.168.255.255:9")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "unknown".into())
}

fn new_lobby(name: &str, defs: &Defs) -> Result<HostLobby, String> {
    let host = Host::start(name)?;
    let faction = defs.playable_factions().first().copied().unwrap_or(0) as u8;
    let mut slots: Vec<Slot> = (0..4).map(|k| Slot { kind: 0, name: String::new(), team: k, faction, color: k, ai: AI_KINDS[0], conn: 0, hash: 0 }).collect();
    slots[0].kind = 2;
    slots[0].name = name.to_string();
    slots[2].kind = 3;
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1) | 1;
    let (maps, counts): (Vec<String>, Vec<usize>) = longrange::data::map_entries(&asset_root()).into_iter().unzip();
    let thumbs = vec![None; maps.len()];
    let mut l = HostLobby {
        host,
        slots,
        observers: vec![],
        map_choice: 1,
        maps,
        players: 4,
        dirty: true,
        sent_preview: vec![],
        lan_ip: local_ip(),
        mode: MODE_ANNIHILATION,
        cp_start: 0,
        preset: 0,
        presets: DataPack::list(&asset_root()),
        seed,
        map: None,
        preview: vec![],
        starts: vec![],
        points: vec![],
        tex: None,
        thumbs,
        tab: 0,
        reveal_props: true,
        infantry_capture: true,
        dig_in: true,
        speed_control: false,
        eco_public: false,
        rubble_blocks: defs.rules.rubble_blocks_paths,
        repair_under_fire: false,
        weather: 0,
        counts,
        biome: 0,
    };
    let _ = l.ensure_map(defs);
    Ok(l)
}

/// `LR_WEATHER=<id>`: the weather of a test or skirmish game, by its id in `rules.weather`.
fn env_weather(defs: &Defs) -> Option<u8> {
    let id = std::env::var("LR_WEATHER").ok()?;
    let k = defs.rules.weather.iter().position(|w| w.id == id);
    if k.is_none() {
        eprintln!("LR_WEATHER: no weather '{id}' (have: {})", defs.rules.weather.iter().map(|w| w.id.as_str()).collect::<Vec<_>>().join(", "));
    }
    k.map(|k| k as u8)
}

fn start_game(world: &mut World, mut l: HostLobby) -> Result<Session, String> {
    // The map the lobby showed (made again if the choice changed since).
    let defs = world.resource::<Defs>().clone();
    l.ensure_map(&defs)?;
    let map = l.map.take().map(|m| m.1).ok_or("no map")?;
    let seed = if l.map_choice < SIZES.len() { l.seed } else { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1) | 1 };
    let mut setup = vec![];
    let mut remote = vec![];
    let mut hashes = vec![];
    let mut ais = vec![];
    let ai_reclaim = defs.rules.ai_reclaim;
    for (k, s) in l.slots.iter().enumerate() {
        if s.kind < 2 || k >= map.starts.len() {
            continue;
        }
        let idx = setup.len() as u8;
        // LR_WATCH=1 lets an AI play the local slot too (spectating / testing).
        // So does the benchmark (`--bench`).
        if s.kind == 3 || (s.conn == 0 && (std::env::var("LR_WATCH").is_ok() || world.contains_resource::<Bench>())) {
            let mut ai = Ai::with_kind(idx, seed, s.ai);
            ai.reclaim = ai_reclaim;
            ais.push(ai);
        } else if s.conn != 0 {
            remote.push((s.conn, idx));
            hashes.push((s.conn, s.hash));
        }
        let name = if s.kind == 3 { format!("AI {} ({})", k + 1, s.ai.name()) } else { s.name.clone() };
        setup.push(PlayerSetup { name, team: s.team, is_ai: s.kind == 3, slot: k, color: s.color, faction: s.faction });
    }
    // The host's own player, or `OBSERVER` when the host only watches.
    let me = l.slots.iter().enumerate().filter(|(k, s)| s.kind >= 2 && *k < map.starts.len()).position(|(_, s)| s.kind == 2 && s.conn == 0).map_or(OBSERVER, |k| k as u8);
    for o in l.observers.iter().filter(|o| o.conn != 0) {
        remote.push((o.conn, OBSERVER));
        hashes.push((o.conn, o.hash));
    }
    // Deposits attached to starts nobody plays on are left out (the same in every copy of the game).
    let mut map = map;
    map.adapt(&setup.iter().map(|p| p.slot).collect::<Vec<_>>());
    let sent_map = map.clone();
    setup_game(world, map, &setup);
    if l.mode == MODE_POINTS {
        let start = l.cp_points(world.resource::<Defs>());
        enable_control_points(world, start);
    }
    world.resource_mut::<Game>().reveal_props = l.reveal_props;
    world.resource_mut::<Game>().infantry_capture = l.infantry_capture;
    world.resource_mut::<Game>().dig_in = l.dig_in;
    world.resource_mut::<Game>().speed_control = l.speed_control;
    world.resource_mut::<Game>().eco_public = l.eco_public;
    world.resource_mut::<Game>().rubble_blocks = l.rubble_blocks;
    world.resource_mut::<Game>().repair_under_fire = l.repair_under_fire;
    let weather = env_weather(world.resource::<Defs>()).unwrap_or_else(|| l.weather_index(world.resource::<Defs>()));
    world.resource_mut::<Game>().weather = weather;
    for ai in &ais {
        world.resource_mut::<Game>().players[ai.player as usize].ai_kind = ai.kind.id();
    }
    world.insert_resource(Ais(ais));
    // LR_DUEL=1 stages a tank fight next to the first start (visual testing of combat).
    if std::env::var("LR_DUEL").is_ok() {
        let defs = world.resource::<Defs>().clone();
        let map = world.resource::<MapData>().clone();
        let mut game = world.resource::<Game>().clone();
        let at = game.players[0].start;
        {
            let mut commands = world.commands();
            let mut put = |name: &str, owner: u8, pos: V2, yaw: f32| {
                if let Some(d) = defs.id(name) {
                    spawn_unit(&mut commands, &defs, &mut game, &map, d, owner, pos, yaw, true, 0);
                }
            };
            for k in 0..4 {
                put("crony", 0, at + v2(8.0, k as f32 * 2.5 - 4.0), 0.0);
                put("overtaker", 1, at + v2(52.0, k as f32 * 2.5 - 4.0), 3.14);
                put("trooper", 1, at + v2(40.0, k as f32 * 2.0 - 10.0), 3.14);
            }
            put("radar_car", 0, at + v2(5.0, 6.0), 0.0);
            put("pike", 0, at + v2(2.0, -8.0), 0.0);
            put("mbfag", 0, at + v2(4.0, 9.0), 0.0);
            put("bomber", 1, at + v2(70.0, 0.0), 3.14);
            put("gunship", 1, at + v2(60.0, 12.0), 3.14);
        }
        world.flush();
        world.insert_resource(game);
    }
    let start_state = make_snapshot(world);
    let rec = start_recording(world, &sent_map, &start_state, me);
    // Clients get the map and the complete starting state; from then on only commands travel.
    if !remote.is_empty() {
        let state = frame(TAG_SNAP, bincode::serialize(&start_state).map_err(|e| e.to_string())?);
        // Players whose game data differs from ours (a preset, another version) get ours,
        // together with the model and picture files the standard game does not have.
        let defs = world.resource::<Defs>().clone();
        let mut pack: Option<DataPack> = None;
        for (conn, idx) in &remote {
            let differs = hashes.iter().any(|h| h.0 == *conn && h.1 != defs.hash);
            if differs && pack.is_none() {
                pack = Some(data_for_others(&defs));
            }
            l.host.send_msg(*conn, &S2C::Start { map: sent_map.clone(), you: *idx, data: if differs { pack.clone() } else { None } });
            l.host.send(*conn, &state);
        }
    }
    send_peers(&l.host, &remote, me, ai_reclaim);
    let sim = HostSim::new(world);
    l.host.set_started("");
    view::start_view(world, me, true);
    let quiet = remote.iter().map(|r| (r.0, 0.0)).collect();
    let run = sim_thread(world);
    Ok(Session { role: Role::Host { host: l.host, remote, sim, away: Away::default(), quiet, ai_reclaim, run, idle: 0.0 }, acc: 0.0, paused: None, held: vec![], speed_sent: 1.0, rec })
}

/// Most wall time a batch of a replay's jump runs for on the simulation thread.
const SEEK_BATCH_SECS: f32 = 0.25;

/// What a batch of replay ticks on the simulation thread left behind: how many ticks it played.
#[derive(Resource)]
struct Played(u32);

/// Plays the replay on `w` (its `Playback` resource): to tick `seek` (quietly, going back to a kept
/// state first when it lies behind), otherwise up to `n` ticks; before each tick `stop` may end it.
/// Returns the ticks played.
fn replay_ticks(w: &mut World, seek: Option<u32>, n: u32, stop: impl Fn() -> bool) -> u32 {
    w.resource_scope(|w, mut pb: Mut<Playback>| {
        let mut played = 0;
        if let Some(t) = seek {
            pb.rewind(w, t);
            while Playback::tick(w) < t && !stop() {
                pb.step(w, true);
                played += 1;
            }
        } else {
            while played < n && Playback::tick(w) < pb.end && !stop() {
                pb.step(w, false);
                played += 1;
            }
        }
        played
    })
}

/// One frame of a replay: plays on at its speed, jumps where the time line asks, and keeps the
/// HUD's replay bar up to date. With the simulation thread (`r.run`), the ticks run there in
/// batches as a host's do, and the view gets the state (`mirror`) once a batch is done; `busy`: one
/// still runs, so this frame only draws.
fn replay_update(world: &mut World, r: &mut ReplayRun, acc: &mut f32, toggle: bool, busy: bool) {
    // Simulation time per frame is limited, so a fast speed in a big game slows down instead of freezing.
    const BUDGET: std::time::Duration = std::time::Duration::from_millis(40);
    if busy {
        return;
    }
    let dt = world.resource::<Time>().delta_secs().min(0.25) + std::mem::take(&mut r.idle);
    // The batch the simulation thread finished: the view gets its state.
    if let Some(run) = r.run.as_mut() {
        if let Some(Played(n)) = run.world().remove_resource::<Played>() {
            mirror(world, run.world());
            *acc -= n as f32 * DT;
            if *acc > DT * 3.0 {
                *acc = 0.0;
            }
        }
    }
    // The simulation world: the thread's (home now) or the app's.
    macro_rules! sw {
        () => {
            match r.run.as_mut() {
                Some(run) => run.world(),
                None => &mut *world,
            }
        };
    }
    let tick = Playback::tick(sw!());
    r.desync = sw!().resource::<Playback>().desync;
    if r.seek.is_some_and(|t| tick >= t) {
        r.seek = None;
    }
    if r.seek.is_none() && !r.paused && tick >= r.end {
        r.paused = true;
        *acc = 0.0;
    }
    if toggle {
        r.paused = !r.paused;
        // Play at the end: from the start again.
        if !r.paused && tick >= r.end {
            r.seek = Some(r.first);
        }
    }
    let mut vision = None;
    if let Some(mut v) = world.get_resource_mut::<ViewState>() {
        if let Some(bar) = v.replay.as_mut() {
            if let Some(t) = bar.want_seek.take() {
                r.seek = Some(t.clamp(r.first, r.end));
            }
            if let Some(sp) = bar.want_speed.take() {
                r.speed = sp;
            }
            vision = bar.want_vision.take();
        }
    }
    if let Some(p) = vision {
        // Another player's view: their fog, radar and what they remember (from now on).
        let n = world.resource::<MapData>().dims();
        {
            let mut v = world.resource_mut::<ViewState>();
            v.me = p;
            v.sel.clear();
        }
        world.insert_resource(view::intel::IntelMemory::default());
        world.insert_resource(view::intel::FogGrid::new(n));
    }
    let seek = r.seek;
    let mut n = 0;
    if seek.is_some() {
        *acc = 0.0;
    } else if !r.paused {
        *acc += dt * r.speed;
        n = (*acc / DT).floor().max(0.0) as u32;
    }
    if seek.is_some() || n > 0 {
        match r.run.as_mut() {
            Some(run) => run.launch(move |w, stop| {
                // A jump shows nothing on the way, so its batches may run longer (fewer pauses
                // waiting for a frame to collect them).
                let secs = if seek.is_some() { SEEK_BATCH_SECS } else { BATCH_SECS };
                let clock = std::time::Instant::now();
                let played = replay_ticks(w, seek, n, || stop.load(std::sync::atomic::Ordering::Relaxed) || clock.elapsed().as_secs_f32() > secs);
                w.insert_resource(Played(played));
            }),
            None => {
                let clock = std::time::Instant::now();
                let played = replay_ticks(world, seek, n, || clock.elapsed() >= BUDGET);
                *acc -= played as f32 * DT;
                if *acc > DT * 3.0 {
                    *acc = 0.0;
                }
                flush_limbo(world);
            }
        }
    }
    // The view's tick: what was played up to the last batch done.
    let tick = world.resource::<Game>().tick;
    if r.run.is_none() {
        r.desync = world.resource::<Playback>().desync;
        if r.seek.is_some_and(|t| tick >= t) {
            r.seek = None;
        }
    }
    if let Some(mut v) = world.get_resource_mut::<ViewState>() {
        v.paused = r.paused.then_some(OBSERVER);
        let bar = v.replay.get_or_insert_with(Default::default);
        bar.tick = tick;
        bar.first = r.first;
        bar.end = r.end;
        bar.speed = r.speed;
        bar.paused = r.paused;
        bar.seeking = r.seek.is_some();
        bar.desync = r.desync;
    }
}

fn leave_game(world: &mut World) {
    view::stop_view(world);
    clear_game(world);
    world.remove_resource::<Ais>();
    world.remove_resource::<ClientAi>();
    world.remove_resource::<TurnLog>();
    world.remove_resource::<Playback>();
}

/// Runs the simulation once per frame before rendering: the host at its own pace, a client
/// predicting ahead of the turns the host confirms (`netplay.rs`).
/// The benchmark's fast-forward: every 5 game minutes, what the ticks cost (`SimProfile`).
fn bench_ff_report(world: &mut World) {
    let tick = world.resource::<Game>().tick;
    if tick % 3000 != 0 {
        return;
    }
    let units = world.query::<&Unit>().iter(world).count();
    let wrecks = world.query::<&Wreck>().iter(world).count();
    let shells = world.query::<&Projectile>().iter(world).count();
    let Some(mut p) = world.get_resource_mut::<longrange::sim::systems::SimProfile>() else { return };
    let line = format!("{:2} min, {units} units, {wrecks} wrecks, {shells} shells: {}", tick / 600, p.short(5));
    *p = Default::default();
    println!("bench: {line}");
    world.resource_mut::<Bench>().ff_lines.push(line);
}

fn session_update(world: &mut World) {
    let t0 = std::time::Instant::now();
    session_frame(world);
    if let Some(mut p) = world.get_resource_mut::<view::perf::FrameProfile>() {
        p.add(view::perf::SESSION, t0.elapsed());
    }
}

fn session_frame(world: &mut World) {
    let Some(mut app) = world.remove_non_send::<AppState>() else { return };
    let mut over: Option<String> = None;
    let mut promoted: Option<Role> = None;
    let mut quitting = false;
    if let Screen::Game(s) = &mut app.screen {
        let me = world.get_resource::<ViewState>().map_or(0, |v| v.me);
        // The host's simulation thread is still busy with its ticks: this frame only draws (the
        // commands, pause clicks and marks wait for the next frame that finds it done).
        let busy = match &mut s.role {
            Role::Host { run: Some(run), idle, .. } => {
                let busy = !run.ready();
                if busy {
                    *idle += world.resource::<Time>().delta_secs().min(0.25);
                }
                busy
            }
            Role::Replay(r) => {
                let busy = r.run.as_mut().is_some_and(|run| !run.ready());
                if busy {
                    r.idle += world.resource::<Time>().delta_secs().min(0.25);
                }
                busy
            }
            _ => false,
        };
        let local: Vec<Command> = if busy { vec![] } else { world.get_resource_mut::<LocalCommands>().map(|mut c| c.0.drain(..).collect()).unwrap_or_default() };
        let toggle = !busy && world.get_resource_mut::<ViewState>().map_or(false, |mut v| std::mem::take(&mut v.pause_toggle));
        // Pings and drawings: the local player's go out, the others' are shown (`view::marks`).
        let my_marks: Vec<Mark> = if busy { vec![] } else { world.get_resource_mut::<view::marks::Marks>().map(|mut m| std::mem::take(&mut m.out)).unwrap_or_default() };
        let mut heard_marks: Vec<(u8, Mark)> = vec![];
        match &mut s.role {
            Role::Host { host, remote, sim, away, quiet, ai_reclaim, run, idle } => 'host: {
                if busy {
                    break 'host;
                }
                let dt = world.resource::<Time>().delta_secs().min(0.25) + std::mem::take(idle);
                // The simulation world: on the simulation thread's run, home now, or the app's world.
                macro_rules! sw {
                    () => {
                        match run.as_mut() {
                            Some(r) => r.world(),
                            None => &mut *world,
                        }
                    };
                }
                // The ticks the simulation thread ran since the last frame: the turns go out (in
                // order, before anything this frame adds), and the view gets the new state.
                if let Some(r) = run.as_mut() {
                    if let Some(ran) = r.world().remove_resource::<Ran>() {
                        *sim = ran.sim;
                        s.acc += ran.left as f32 * DT;
                        let ticked = !ran.turns.is_empty();
                        for (turn, hash) in ran.turns {
                            deliver(host, remote, s.rec.as_mut(), &turn, hash);
                        }
                        if ticked {
                            mirror(world, r.world());
                        }
                    }
                }
                let mut cmds: Vec<(u8, Command)> = std::mem::take(&mut s.held);
                if me != OBSERVER {
                    cmds.extend(local.into_iter().map(|c| (me, c)));
                }
                if me != OBSERVER {
                    for m in &my_marks {
                        for (conn, _) in remote.iter() {
                            host.send_msg(*conn, &S2C::Mark(me, m.clone()));
                        }
                    }
                }
                // Pause requests: (player, pause or resume).
                let mut pause: Vec<(u8, bool)> = vec![];
                // A player's game speed (lobby option "speed slider").
                let mut asked_speed: Option<f32> = None;
                if toggle {
                    pause.push((me, s.paused.is_none()));
                }
                // Connections that broke, players who came back (the list of who is away changed),
                // the peer list changed.
                let mut dropped: Vec<u32> = vec![];
                let (mut away_changed, mut peers_changed) = (false, false);
                while let Ok(ev) = host.events.try_recv() {
                    if let HostEvent::Msg(id, _) = &ev {
                        if let Some(q) = quiet.iter_mut().find(|q| q.0 == *id) {
                            q.1 = 0.0;
                        }
                    }
                    match ev {
                        HostEvent::Msg(id, C2S::Cmd { tick, seq, cmd }) => {
                            if let Some((_, p)) = remote.iter().find(|r| r.0 == id && r.1 != OBSERVER) {
                                sim.command(sw!(), *p, tick, seq, cmd);
                            }
                        }
                        HostEvent::Msg(id, C2S::Ping(t)) => host.send_msg(id, &S2C::Pong(t)),
                        HostEvent::Msg(id, C2S::Mark(m)) => {
                            if let Some(m) = remote.iter().find(|r| r.0 == id && r.1 != OBSERVER).and_then(|r| Some((r.1, view::marks::sanitize(m, world.resource::<MapData>())?))) {
                                for (conn, _) in remote.iter().filter(|r| r.0 != id) {
                                    host.send_msg(*conn, &S2C::Mark(m.0, m.1.clone()));
                                }
                                heard_marks.push(m);
                            }
                        }
                        HostEvent::Msg(id, C2S::Pause(on)) => {
                            if let Some((_, p)) = remote.iter().find(|r| r.0 == id && r.1 != OBSERVER) {
                                pause.push((*p, on));
                            }
                        }
                        HostEvent::Msg(id, C2S::Speed(v)) => {
                            if world.resource::<Game>().speed_control && v.is_finite() && remote.iter().any(|r| r.0 == id && r.1 != OBSERVER) {
                                asked_speed = Some(v.clamp(0.25, 20.0));
                            }
                        }
                        HostEvent::Msg(id, C2S::Hash { tick, hash }) => {
                            if let Some((_, p)) = remote.iter().find(|r| r.0 == id) {
                                let now = sw!().resource::<Game>().tick;
                                if !sim.matches(tick, hash) && sim.repair_due(id, tick, now) {
                                    // That machine computed something else: hand it our state.
                                    warn!("player {p} diverged at tick {tick}; sending the full state");
                                    if let Ok(data) = bincode::serialize(&make_snapshot(sw!())) {
                                        host.send(id, &frame(TAG_SNAP, data));
                                    }
                                }
                            }
                        }
                        HostEvent::Msg(id, C2S::Rejoin { player }) => {
                            // A player of this game whose connection broke, or who was a client of the
                            // host this machine took over from. Its old connection may not have been
                            // noticed as broken yet: the new one replaces it. Observers are not waited
                            // for, but welcome back.
                            let back = away.list.iter().position(|a| a.0 == player);
                            let old = remote.iter().position(|r| r.1 == player && r.1 != OBSERVER && r.0 != id);
                            if back.is_some() || old.is_some() || player == OBSERVER {
                                if let Some(k) = back {
                                    away.list.remove(k);
                                    away_changed = true;
                                }
                                if let Some(k) = old {
                                    let (conn, _) = remote.remove(k);
                                    host.kick(conn);
                                }
                                info!("player {player} reconnected");
                                welcome(sw!(), host, remote, quiet, s.paused, s.speed_sent, id, player);
                                peers_changed = true;
                            } else {
                                host.send_msg(id, &S2C::Kicked(tx!("connection.kicked_not_in_game").into()));
                            }
                        }
                        HostEvent::Msg(id, C2S::Hello { name, data_hash }) => {
                            // Someone joining the game in progress: a player whose connection broke and
                            // whose game was restarted, back under the same name, gets the game as it is now.
                            let name: String = name.chars().take(16).collect();
                            let game = world.resource::<Game>();
                            match away.list.iter().position(|a| game.players.get(a.0 as usize).map_or(false, |pl| !pl.is_ai && pl.name == name)) {
                                Some(k) => {
                                    let (player, _) = away.list.remove(k);
                                    away_changed = true;
                                    info!("player {player} ({name}) joined again");
                                    let defs = world.resource::<Defs>();
                                    let data = (data_hash != defs.hash).then(|| data_for_others(defs));
                                    host.send_msg(id, &S2C::Start { map: start_map(world), you: player, data });
                                    welcome(sw!(), host, remote, quiet, s.paused, s.speed_sent, id, player);
                                    peers_changed = true;
                                }
                                None => host.send_msg(id, &S2C::Kicked(tx!("connection.kicked_started").into())),
                            }
                        }
                        HostEvent::Msg(id, C2S::Leave) => {
                            if let Some(k) = remote.iter().position(|r| r.0 == id) {
                                let (_, p) = remote.remove(k);
                                if p != OBSERVER {
                                    info!("player {p} left; the game goes on without them");
                                    cmds.push((p, Command::Resign));
                                }
                                host.kick(id);
                                peers_changed = true;
                            }
                        }
                        HostEvent::Left(id) => dropped.push(id),
                        _ => {}
                    }
                }
                // A connection silent for long is as good as broken.
                for q in quiet.iter_mut() {
                    q.1 += dt;
                    if q.1 > CLIENT_SILENT_SECS {
                        warn!("connection {} silent for {:.0} s", q.0, q.1);
                        host.kick(q.0);
                        dropped.push(q.0);
                    }
                }
                // A player whose connection broke is waited for (the game pauses); observers just go.
                for id in dropped {
                    let Some(k) = remote.iter().position(|r| r.0 == id) else { continue };
                    let (_, p) = remote.remove(k);
                    host.kick(id);
                    peers_changed = true;
                    if p == OBSERVER || !world.resource::<Game>().players.get(p as usize).map_or(false, |pl| pl.alive) {
                        continue;
                    }
                    warn!("player {p}'s connection broke; waiting up to {DROP_WAIT_SECS:.0} s for them to come back");
                    away.list.push((p, DROP_WAIT_SECS));
                    away_changed = true;
                    if s.paused.is_none() {
                        s.paused = Some(p);
                        away.pause = true;
                        send_all(host, remote, &S2C::Paused(s.paused));
                    }
                }
                quiet.retain(|q| remote.iter().any(|r| r.0 == q.0));
                // Those who do not come back in time resign.
                for a in away.list.iter_mut() {
                    a.1 -= dt;
                }
                for &(p, _) in away.list.iter().filter(|a| a.1 <= 0.0) {
                    warn!("player {p} did not come back");
                    cmds.push((p, Command::Resign));
                    away_changed = true;
                }
                away.list.retain(|a| a.1 > 0.0);
                // Any player may pause or resume the whole game. Clients hear of it after the last
                // turn simulated before it, so they stop on exactly the same tick.
                for (p, on) in pause {
                    let now = if on { s.paused.or(Some(p)) } else { None };
                    if now != s.paused {
                        s.paused = now;
                        away.pause = false;
                        send_all(host, remote, &S2C::Paused(now));
                    }
                }
                if away_changed {
                    if away.list.is_empty() && away.pause {
                        away.pause = false;
                        if s.paused.is_some() {
                            s.paused = None;
                            send_all(host, remote, &S2C::Paused(None));
                        }
                    }
                    send_away(host, remote, away);
                }
                if peers_changed {
                    send_peers(host, remote, me, *ai_reclaim);
                }
                if let Some(mut v) = world.get_resource_mut::<ViewState>() {
                    v.paused = s.paused;
                }
                // LR_SPEED=4 fast-forwards a hosted game (testing, watching AIs).
                let mut speed = std::env::var("LR_SPEED").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(1.0).clamp(0.1, 20.0);
                // A game of AIs only: the host sets the speed in the HUD. Lobby option "speed
                // slider": every player does, and the host passes the speed on.
                let ai_only = world.resource::<Game>().players.iter().all(|p| p.is_ai);
                let shared = world.resource::<Game>().speed_control;
                if let Some(mut v) = world.get_resource_mut::<ViewState>() {
                    v.host_speed_ui = ai_only || shared;
                    v.speed_changed = false;
                    if let Some(a) = asked_speed {
                        v.host_speed = a;
                    }
                    if ai_only || shared {
                        speed *= v.host_speed;
                    }
                    if shared && v.host_speed != s.speed_sent {
                        s.speed_sent = v.host_speed;
                        for (conn, _) in remote.iter() {
                            host.send_msg(*conn, &S2C::Speed(v.host_speed));
                        }
                    }
                }
                s.acc += dt * speed;
                if s.paused.is_some() {
                    s.acc = 0.0;
                }
                let note = away_note(world.resource::<Game>(), &away.list);
                if let Some(mut v) = world.get_resource_mut::<ViewState>() {
                    v.net_note = note;
                }
                let mut cap = (3.0 * speed).ceil() as i32;
                // The benchmark: ticks flat out for up to 100 ms a frame, or none at all.
                let (ff, hold) = world.get_resource::<Bench>().map_or((false, false), |b| (b.ff, b.hold));
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(100);
                if hold {
                    s.acc = 0.0;
                } else if ff {
                    s.acc = DT * 1e6;
                    cap = i32::MAX;
                }
                let mut n = 0;
                while s.acc >= DT && n < cap {
                    s.acc -= DT;
                    n += 1;
                }
                if n == cap {
                    s.acc = 0.0;
                }
                let (hashing, rec) = (!remote.is_empty(), s.rec.is_some());
                if n > 0 {
                    let cmds = std::mem::take(&mut cmds);
                    match run.as_mut() {
                        // Off to the simulation thread; the next frame that finds it done sends the turns.
                        Some(r) => {
                            let mut hs = std::mem::take(sim);
                            r.launch(move |w, stop| {
                                let clock = std::time::Instant::now();
                                let (turns, left) = host_ticks(w, &mut hs, cmds, n as u32, hashing, rec, |_| stop.load(std::sync::atomic::Ordering::Relaxed) || clock.elapsed().as_secs_f32() > BATCH_SECS);
                                w.insert_resource(Ran { sim: hs, turns, left });
                            });
                        }
                        None => {
                            // The benchmark's fast-forward: a report after each tick, no more than 100 ms a frame.
                            let (turns, left) = host_ticks(world, sim, cmds, n as u32, hashing, rec, |w| {
                                if ff {
                                    bench_ff_report(w);
                                }
                                ff && std::time::Instant::now() > deadline
                            });
                            if left > 0 {
                                s.acc = 0.0;
                            } else if ff {
                                bench_ff_report(world);
                            }
                            for (turn, hash) in turns {
                                deliver(host, remote, s.rec.as_mut(), &turn, hash);
                            }
                        }
                    }
                }
                // Commands given while no tick was due wait for the next one, each still under its
                // own player (a leaver's `Resign` must not become the host's).
                s.held = cmds;
            }
            Role::Client { client, sim, heard, rejoin, skip, verify } => {
                // Lobby option "speed slider": this player's change goes to the host, otherwise
                // the slider shows the speed the host runs at.
                let shared = world.resource::<Game>().speed_control && me != OBSERVER;
                if let Some(mut v) = world.get_resource_mut::<ViewState>() {
                    v.host_speed_ui = shared;
                    if shared && v.speed_changed && rejoin.is_none() {
                        client.send(&C2S::Speed(v.host_speed));
                        sim.speed = v.host_speed;
                    } else {
                        v.host_speed = sim.speed;
                    }
                    v.speed_changed = false;
                }
                let dt = world.resource::<Time>().delta_secs().min(0.25);
                // `lost`: the connection broke, the same host is tried again. `gone`: the host has
                // left the game, the player next in line takes over.
                let (mut lost, mut gone) = (false, false);
                let mut note = None;
                if let Some(r) = rejoin {
                    // Reconnecting: to the same host, or (it left) to the player who takes over.
                    let name = world.resource::<Game>().players.get(r.to as usize).map_or(String::new(), |p| p.name.clone());
                    note = Some(if r.back { tr!("connection.reconnecting").to_string() } else { tr!("connection.host_left_reconnecting_to", name) });
                    match r.rx.try_recv() {
                        Ok(Ok(c)) => {
                            info!("connected again (to player {})", r.to);
                            *client = c;
                            *heard = 0.0;
                            *verify = r.back;
                            *rejoin = None;
                        }
                        res @ (Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                            let e = match res {
                                Ok(Err(e)) => e,
                                _ => "no answer".to_string(),
                            };
                            if r.back {
                                warn!("could not reach the host again ({e}); someone takes over");
                            } else {
                                warn!("player {} did not take over as host ({e})", r.to);
                                skip.push(r.to);
                            }
                            *rejoin = None;
                            gone = true;
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    }
                } else {
                    if toggle && me != OBSERVER {
                        client.send(&C2S::Pause(sim.paused.is_none()));
                    }
                    let mut local = if me == OBSERVER { vec![] } else { local };
                    // LR_WATCH=1 on a client: an AI plays this player too (testing).
                    if me != OBSERVER && std::env::var("LR_WATCH").is_ok() {
                        let mut st = world.remove_resource::<ClientAi>().unwrap_or(ClientAi(Some(Ai::with_kind(me, 7, AI_KINDS[0])), u32::MAX));
                        local.extend(client_ai(world, &mut st.0, &mut st.1));
                        world.insert_resource(st);
                    }
                    for m in sim.issue(world, local) {
                        client.send(&m);
                    }
                    if me != OBSERVER {
                        for m in my_marks {
                            client.send(&C2S::Mark(m));
                        }
                    }
                    *heard += dt;
                    // LR_CUT=secs: the connection breaks once at that game time (testing reconnection).
                    static CUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                    if let Some(t) = std::env::var("LR_CUT").ok().and_then(|v| v.parse::<f32>().ok()) {
                        if world.resource::<Game>().tick as f32 * DT >= t && !CUT.swap(true, std::sync::atomic::Ordering::Relaxed) {
                            warn!("LR_CUT: cutting the connection to the host");
                            client.cut();
                        }
                    }
                    loop {
                        match client.frames.try_recv() {
                            Ok(Some((tag, data))) => {
                                *heard = 0.0;
                                if tag == TAG_SNAP {
                                    *verify = false;
                                }
                                if let Err(why) = sim.receive(tag, &data) {
                                    // Turned away by the host reconnected to: dropped from the game for
                                    // good (it went on without us), or the game there is over (its
                                    // lobby or menu answered) and someone else takes over.
                                    if *verify && why != "connection.kicked_not_in_game" {
                                        gone = true;
                                    } else {
                                        over = Some(tr(&why).to_string());
                                    }
                                    break;
                                }
                            }
                            Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                lost = true;
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    if *heard > HOST_SILENT_SECS || client.broken() {
                        lost = true;
                    }
                    // The host quit, or closed the connection before taking us back.
                    if (lost && *verify) || sim.host_leaving {
                        gone = true;
                    }
                    if lost || gone {
                        warn!("lost the connection to the host{}", if sim.host_leaving { " (it left the game)" } else { "" });
                        sim.host_lost();
                        sim.host_leaving = false;
                        *verify = false;
                    }
                    if over.is_none() && !lost && !gone {
                        match sim.update(world, dt) {
                            Ok(out) => {
                                for m in out {
                                    client.send(&m);
                                }
                            }
                            Err(why) => over = Some(why),
                        }
                    }
                    // The turns the host confirmed go into the replay.
                    if let Some(rec) = s.rec.as_mut() {
                        if let Some(t) = sim.rewound.take() {
                            rec.rewind(t);
                        }
                        for (t, c) in sim.log.drain(..) {
                            rec.push(t, c);
                        }
                        let hashed = !sim.log_hashes.is_empty();
                        for (t, h) in sim.log_hashes.drain(..) {
                            rec.hash(t, h);
                        }
                        if hashed {
                            rec.stats(replay::StatsSheet::new(world.resource::<Game>(), world.resource::<Defs>()));
                        }
                    } else {
                        sim.log.clear();
                        sim.log_hashes.clear();
                    }
                    heard_marks.extend(sim.marks.drain(..));
                }
                // The connection broke: reach the same host again (it waits for us, the game paused).
                if lost && !gone && over.is_none() {
                    let to = sim.host_player.unwrap_or(OBSERVER);
                    info!("reconnecting to the host at {}", client.addr);
                    *rejoin = Some(Rejoin { to, rx: Client::rejoin(client.addr, me, std::time::Duration::from_secs(RECONNECT_SECS), true), back: true });
                    note = Some(tr!("connection.reconnecting").to_string());
                }
                // Who takes over: the human player with the lowest number who has not failed
                // to already. Every client works it out from the same list, so they agree.
                if gone && over.is_none() {
                    match sim.peers.iter().find(|p| !skip.contains(&p.0)).copied() {
                        None => over = Some(tr!("connection.host_lost").into()),
                        Some((p, _)) if p == me => match take_over(world, sim, me, &app.name) {
                            Ok(role) => promoted = Some(role),
                            Err(e) => over = Some(tr!("connection.host_left_takeover_failed", e)),
                        },
                        Some((p, ip)) => {
                            let ip = ip.unwrap_or(client.addr.ip());
                            info!("the host left; reconnecting to player {p} at {ip}");
                            *rejoin = Some(Rejoin { to: p, rx: Client::rejoin(std::net::SocketAddr::new(ip, TCP_PORT), me, std::time::Duration::from_secs(15), false), back: false });
                            note = Some(tr!("connection.host_left_reconnecting").into());
                        }
                    }
                }
                // Players the host waits for.
                for a in sim.away.iter_mut() {
                    a.1 -= dt;
                }
                if note.is_none() {
                    note = away_note(world.resource::<Game>(), &sim.away);
                }
                if let Some(mut v) = world.get_resource_mut::<ViewState>() {
                    v.paused = sim.paused;
                    v.net_note = note;
                }
            }
            Role::Replay(r) => replay_update(world, r, &mut s.acc, toggle, busy),
        }
        view::marks::heard(world, heard_marks);
        if let Some(role) = promoted {
            // Paused while the others reconnect: by the host who left.
            let waits = matches!(&role, Role::Host { away, .. } if away.pause);
            let old_host = match &s.role {
                Role::Client { sim, .. } => sim.host_player,
                _ => None,
            };
            s.role = role;
            s.paused = waits.then(|| old_host.unwrap_or(me));
            s.held.clear();
            s.acc = 0.0;
        }
        if world.get_resource::<ViewState>().map_or(false, |v| v.quit) {
            over = Some(String::new());
            quitting = true;
        }
    }
    if let Some(msg) = over {
        if let Screen::Game(s) = &mut app.screen {
            if let Some(rec) = s.rec.as_mut() {
                if let (Some(g), Some(d)) = (world.get_resource::<Game>(), world.get_resource::<Defs>()) {
                    rec.stats(replay::StatsSheet::new(g, d));
                }
                rec.finish(world.get_resource::<Game>().and_then(|g| g.winner));
            }
        }
        // Back from watching a replay: to the replay list.
        let watched = matches!(&app.screen, Screen::Game(s) if matches!(s.role, Role::Replay(_)));
        // Quitting on purpose: the others are told, so they do not wait for this machine.
        if quitting {
            if let Screen::Game(s) = std::mem::replace(&mut app.screen, Screen::Menu) {
                match s.role {
                    Role::Host { host, remote, .. } => send_all(&host, &remote, &S2C::Leaving),
                    Role::Client { client, rejoin: None, .. } => client.close_with(&C2S::Leave),
                    _ => {}
                }
            }
        }
        leave_game(world);
        restore_defs(world, &app.base_defs);
        app.message = msg;
        app.screen = if watched { Screen::Replays(ReplayList::new()) } else { Screen::Menu };
    }
    world.insert_non_send(app);
}

enum ObserverClick {
    /// Move yourself to the observers (`true`) or into an open slot.
    Watch(bool),
    /// The host removes that observer.
    Remove(usize),
}

/// The observers under the slots, with the button that moves you between a slot and them.
/// `playing` / `watching`: where you are now; `open`: a slot is free.
fn observer_rows(ui: &mut egui::Ui, names: &[String], playing: bool, watching: bool, open: bool, host: bool, width: f32) -> Option<ObserverClick> {
    let mut clicked = None;
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tr!("lobby.observers", names.len(), MAX_OBSERVERS)).size(16.0));
        if playing && names.len() < MAX_OBSERVERS && ui.button(tr!("lobby.watch_instead")).on_hover_text(tr!("lobby.watch_tip")).clicked() {
            clicked = Some(ObserverClick::Watch(true));
        }
        if watching && ui.add_enabled(open, egui::Button::new(tr!("lobby.take_a_slot"))).on_hover_text(tr!("lobby.take_slot_tip")).on_disabled_hover_text(tr!("lobby.no_slot_is_open")).clicked() {
            clicked = Some(ObserverClick::Watch(false));
        }
    });
    if names.is_empty() {
        ui.label(egui::RichText::new(tr!("lobby.nobody")).weak());
    }
    for (k, n) in names.iter().enumerate() {
        let b = ui.add_sized([(width * 0.5).max(200.0), 26.0], egui::Button::new(n));
        if host && b.on_hover_text(tr!("lobby.remove_tip")).clicked() {
            clicked = Some(ObserverClick::Remove(k));
        }
    }
    clicked
}

/// What a slot's entry list can do.
#[derive(Clone, Copy, PartialEq)]
enum SlotChoice {
    Open,
    Closed,
    Ai(u8),
    /// Swap this slot's player with slot `j`.
    Move(usize),
    /// Move yourself into this open slot.
    Take,
}

enum SlotEdit {
    Choice(SlotChoice),
    Team(u8),
    Color(u8),
    Faction,
}

fn rgb8(c: [f32; 3]) -> egui::Color32 {
    egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

/// The slot list: per slot its entry (open / closed / AI / player, with moves), team, colour and
/// faction. `host` may change everything; others only their own team, colour and faction, and
/// move into open slots.
fn slot_rows(ui: &mut egui::Ui, defs: &Defs, slots: &[SlotInfo], you: i8, observing: bool, host: bool, width: f32) -> Option<(usize, SlotEdit)> {
    let mut clicked = None;
    let team_w = 56.0;
    let color_w = 70.0;
    let faction_w = (width * 0.2).max(120.0);
    let name_w = (width - team_w - color_w - faction_w - 130.0).max(160.0);
    let palette = &defs.rules.player_colors;
    egui::Grid::new("slots").num_columns(5).spacing([10.0, 8.0]).show(ui, |ui| {
        for (k, s) in slots.iter().enumerate() {
            let mine = k as i8 == you;
            let c = palette[s.color as usize % palette.len()];
            ui.colored_label(rgb8(c), tr!("lobby.start_n", k + 1));
            // The slot's entry list.
            let label = match s.kind {
                0 => tr!("lobby.open").to_string(),
                1 => tr!("lobby.closed").to_string(),
                2 => format!("{}{}", s.name, if mine { tr!("lobby.you_suffix") } else { "" }),
                _ => tr!("lobby.slot_ai", longrange::i18n::ai_name(AiKind::from_id(s.ai))),
            };
            let mut entries: Vec<(String, SlotChoice, bool)> = vec![];
            if host && !mine {
                entries.push((tr!("lobby.open").to_string(), SlotChoice::Open, s.kind == 0));
                entries.push((tr!("lobby.closed").to_string(), SlotChoice::Closed, s.kind == 1));
                for a in AI_KINDS.iter() {
                    entries.push((tr!("lobby.slot_ai", longrange::i18n::ai_name(*a)), SlotChoice::Ai(a.id()), s.kind == 3 && s.ai == a.id()));
                }
            }
            if s.kind >= 2 && (host || mine) {
                for (j, o) in slots.iter().enumerate().filter(|(j, o)| *j != k && if host { o.kind != 1 } else { o.kind == 0 }) {
                    let _ = o;
                    entries.push((tr!("lobby.move_to_slot", j + 1), SlotChoice::Move(j), false));
                }
            }
            if s.kind == 0 && (you >= 0 || observing || host) {
                entries.push((tr!("lobby.take_slot").to_string(), SlotChoice::Take, false));
            }
            let tip = if s.kind == 3 { Some(longrange::i18n::ai_desc(AiKind::from_id(s.ai))) } else { None };
            if entries.is_empty() {
                let b = ui.add_sized([name_w, 30.0], egui::Button::new(label).sense(egui::Sense::hover()));
                if let Some(t) = tip {
                    b.on_hover_text(t);
                }
            } else {
                let r = egui::ComboBox::from_id_salt(("slot_entry", k)).width(name_w).selected_text(label).show_ui(ui, |ui| {
                    for (text, choice, on) in &entries {
                        if ui.selectable_label(*on, text).clicked() {
                            clicked = Some((k, SlotEdit::Choice(*choice)));
                        }
                    }
                });
                if let Some(t) = tip {
                    r.response.on_hover_text(t);
                }
            }
            let can_edit = host || mine;
            ui.add_enabled_ui(can_edit, |ui| {
                egui::ComboBox::from_id_salt(("slot_team", k)).width(team_w).selected_text(format!("{}", s.team + 1)).show_ui(ui, |ui| {
                    for t in 0..slots.len() as u8 {
                        if ui.selectable_label(s.team == t, format!("{}", t + 1)).clicked() {
                            clicked = Some((k, SlotEdit::Team(t)));
                        }
                    }
                })
                .response
                .on_hover_text(tr!("lobby.team_tip"));
                egui::ComboBox::from_id_salt(("slot_color", k))
                    .width(color_w)
                    .selected_text(egui::RichText::new("\u{25A0}\u{25A0}\u{25A0}\u{25A0}").color(rgb8(c)))
                    .show_ui(ui, |ui| {
                        for (ci, col) in palette.iter().enumerate() {
                            let text = egui::RichText::new("\u{25A0}\u{25A0}\u{25A0}\u{25A0}\u{25A0}\u{25A0}").color(rgb8(*col));
                            if ui.selectable_label(s.color as usize == ci, text).clicked() {
                                clicked = Some((k, SlotEdit::Color(ci as u8)));
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr!("lobby.color_tip"));
            });
            let fname = defs.factions.get(s.faction as usize).map_or("?", |f| f.name.as_str());
            if ui.add_sized([faction_w, 30.0], egui::Button::new(fname)).clicked() && can_edit {
                clicked = Some((k, SlotEdit::Faction));
            }
            ui.end_row();
        }
    });
    clicked
}

/// The lobby's map picture with numbered start positions in the players' colours.
fn map_picture(ui: &mut egui::Ui, tex: Option<&egui::TextureHandle>, starts: &[(f32, f32)], colors: &[u8], points: &[(f32, f32)], defs: &Defs, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter_at(rect);
    match tex {
        Some(t) => {
            p.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        None => {
            p.rect_filled(rect, 4.0, egui::Color32::from_rgb(30, 34, 40));
            p.text(rect.center(), egui::Align2::CENTER_CENTER, tr!("lobby.no_preview"), egui::FontId::proportional(16.0), egui::Color32::GRAY);
        }
    }
    p.rect_stroke(rect.shrink(0.5), 0.0, egui::Stroke::new(1.0, egui::Color32::from_gray(90)), egui::StrokeKind::Inside);
    // Start markers grow with the picture.
    let r = (size / 35.0).clamp(9.0, 16.0);
    // Control points: white diamonds.
    for (x, y) in points {
        let at = rect.min + egui::vec2(x * size, y * size);
        let d = r * 0.6;
        let shape = vec![at + egui::vec2(0.0, -d), at + egui::vec2(d, 0.0), at + egui::vec2(0.0, d), at + egui::vec2(-d, 0.0)];
        p.add(egui::Shape::convex_polygon(shape, egui::Color32::from_rgb(235, 235, 235), egui::Stroke::new(1.5, egui::Color32::BLACK)));
    }
    for (k, (x, y)) in starts.iter().enumerate() {
        let c = defs.rules.player_colors[colors.get(k).map_or(k, |c| *c as usize) % defs.rules.player_colors.len()];
        let at = rect.min + egui::vec2(x * size, y * size);
        p.circle_filled(at, r, egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
        p.circle_stroke(at, r, egui::Stroke::new(1.5, egui::Color32::BLACK));
        p.text(at, egui::Align2::CENTER_CENTER, format!("{}", k + 1), egui::FontId::proportional(r * 1.35), egui::Color32::BLACK);
    }
}

enum BrowserAction {
    Join(String),
    Back,
}

/// Columns of the game browser after the map picture: (heading, share of the width).
const BROWSER_COLS: [(&str, f32); 8] = [
    (tx!("browser.col_host"), 0.16),
    (tx!("browser.col_map"), 0.22),
    (tx!("browser.col_players"), 0.11),
    (tx!("browser.col_mode"), 0.12),
    (tx!("browser.col_data"), 0.15),
    (tx!("browser.col_version"), 0.08),
    (tx!("browser.col_ping"), 0.06),
    (tx!("browser.col_status"), 0.10),
];

/// The game browser: a row per game found (map picture, host, map, players, mode, game data,
/// version, ping, state), Refresh, Join, and joining by address.
#[allow(clippy::too_many_arguments)]
fn browser_ui(ui: &mut egui::Ui, ctx: &egui::Context, b: &mut Browser, defs: &Defs, ip: &mut String, message: &str, width: f32, height: f32) -> Option<BrowserAction> {
    use egui::{pos2, vec2, Align2, Color32, FontId, Rect};
    let mut act = None;
    ui.label(egui::RichText::new(tr!("browser.title")).size(34.0).color(Color32::from_rgb(255, 215, 100)));
    ui.label(egui::RichText::new(tr!("browser.hint")).size(13.0).weak());
    ui.add_space(10.0);
    let pic = 56.0;
    let row_h = 66.0;
    let cols_w = width - pic - 40.0;
    let col_x = |left: f32, k: usize| left + pic + 16.0 + BROWSER_COLS[..k].iter().map(|c| c.1).sum::<f32>() * cols_w;
    let (head, _) = ui.allocate_exact_size(vec2(width, 22.0), egui::Sense::hover());
    for (k, (name, _)) in BROWSER_COLS.iter().enumerate() {
        ui.painter().text(pos2(col_x(head.min.x, k), head.center().y), Align2::LEFT_CENTER, tr(name), FontId::proportional(14.0), Color32::from_gray(160));
    }
    ui.separator();
    let amber = Color32::from_rgb(240, 200, 110);
    let red = Color32::from_rgb(255, 120, 105);
    let list_h = (height - 200.0).max(240.0);
    let mut joinable_sel: Option<std::net::IpAddr> = None;
    egui::ScrollArea::vertical().max_height(list_h).min_scrolled_height(list_h).show(ui, |ui| {
        if b.disc.found.is_empty() {
            ui.add_space(24.0);
            ui.label(egui::RichText::new(tr!("browser.searching")).size(16.0).weak());
        }
        for k in 0..b.disc.found.len() {
            let f = &b.disc.found[k];
            let (addr, ad, version, ping) = (f.ip, f.ad.clone(), f.version.clone(), f.ping_ms);
            let compatible = version == longrange::net::version();
            let open = ad.humans + ad.ais < ad.slots;
            // A started game takes back players whose connection broke (by name, `C2S::Hello`).
            let joinable = compatible && if ad.started { ad.away > 0 } else { open || ad.can_watch };
            let (rect, resp) = ui.allocate_exact_size(vec2(width, row_h), egui::Sense::click());
            let selected = b.selected == Some(addr);
            if selected && joinable {
                joinable_sel = Some(addr);
            }
            let fill = if selected {
                Color32::from_rgb(52, 68, 92)
            } else if resp.hovered() {
                Color32::from_rgb(36, 43, 53)
            } else if k % 2 == 0 {
                Color32::from_rgb(25, 29, 35)
            } else {
                Color32::from_rgb(20, 23, 28)
            };
            ui.painter().rect_filled(rect, 3.0, fill);
            // The map picture with the start positions.
            let pr = Rect::from_min_size(rect.min + vec2(8.0, (row_h - pic) / 2.0), vec2(pic, pic));
            let side = AD_PREVIEW;
            let sum = ad.preview.iter().step_by(31).fold(ad.preview.len() as u64, |h, v| h.wrapping_mul(31).wrapping_add(*v as u64));
            if ad.preview.len() == side * side * 3 && b.thumbs.get(&addr).map_or(true, |t| t.0 != sum) {
                let t = ctx.load_texture(format!("browse_{addr}"), egui::ColorImage::from_rgb([side, side], &ad.preview), egui::TextureOptions::LINEAR);
                b.thumbs.insert(addr, (sum, t));
            }
            match b.thumbs.get(&addr).filter(|_| !ad.preview.is_empty()) {
                Some((_, t)) => {
                    ui.painter().image(t.id(), pr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    ui.painter().rect_filled(pr, 3.0, Color32::from_rgb(40, 46, 54));
                    ui.painter().text(pr.center(), Align2::CENTER_CENTER, "?", FontId::proportional(22.0), Color32::GRAY);
                }
            }
            for (j, (x, y)) in ad.starts.iter().enumerate() {
                let c = defs.rules.player_colors[j % defs.rules.player_colors.len().max(1)];
                let at = pr.min + vec2(*x as f32 / 255.0 * pic, *y as f32 / 255.0 * pic);
                ui.painter().circle(at, 3.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8), egui::Stroke::new(1.0, Color32::BLACK));
            }
            // One or two lines of text per column, clipped to it.
            let cell = |col: usize, top: String, top_col: Color32, sub: Option<(String, Color32)>| {
                let x0 = col_x(rect.min.x, col);
                let clip = Rect::from_min_max(pos2(x0, rect.min.y), pos2(x0 + BROWSER_COLS[col].1 * cols_w - 8.0, rect.max.y));
                let p = ui.painter().with_clip_rect(clip);
                let dy = if sub.is_some() { -9.0 } else { 0.0 };
                p.text(pos2(x0, rect.center().y + dy), Align2::LEFT_CENTER, top, FontId::proportional(16.0), top_col);
                if let Some((t, c)) = sub {
                    p.text(pos2(x0, rect.center().y + 11.0), Align2::LEFT_CENTER, t, FontId::proportional(12.5), c);
                }
            };
            let text = Color32::from_gray(225);
            let weak = Color32::from_gray(140);
            let host = if ad.host.is_empty() { "?".to_string() } else { ad.host.clone() };
            cell(0, host, Color32::WHITE, Some((addr.to_string(), weak)));
            let map = match SIZES.iter().find(|s| s.0 == ad.cells as usize) {
                Some((n, name)) if ad.map.is_empty() => tr!("lobby.random_size", tr(name), *n as f32 * CELL, *n as f32 * CELL),
                _ => ad.map.clone(),
            };
            let map_sub = (!ad.map.is_empty() && !b.has_map(&ad.map)).then(|| (tr!("browser.map_download").to_string(), amber));
            cell(1, map, text, map_sub);
            let mut extra = vec![];
            if ad.ais > 0 {
                extra.push(tr!("browser.ais", ad.ais));
            }
            if ad.observers > 0 {
                extra.push(tr!("browser.watching", ad.observers));
            }
            cell(2, format!("{} / {}", ad.humans + ad.ais, ad.slots), text, (!extra.is_empty()).then(|| (extra.join(", "), weak)));
            cell(3, if ad.mode == MODE_POINTS { tr!("browser.mode_points") } else { tr!("browser.mode_annihilation") }.to_string(), text, None);
            let data = if ad.preset.is_empty() { tr!("lobby.built_in").to_string() } else { ad.preset.clone() };
            let data_sub = (compatible && ad.data_hash != defs.hash).then(|| (tr!("browser.data_download").to_string(), amber));
            cell(4, data, text, data_sub);
            cell(5, version.clone(), if compatible { text } else { red }, None);
            cell(6, tr!("browser.ms", ping), if ping < 60 { text } else { amber }, None);
            let (status, status_col) = if !compatible {
                (tr!("browser.status_other_version"), red)
            } else if ad.started && ad.away > 0 {
                (tr!("browser.status_rejoin"), amber)
            } else if ad.started {
                (tr!("browser.status_started"), weak)
            } else if open {
                (tr!("browser.status_open"), Color32::from_rgb(140, 220, 130))
            } else if ad.can_watch {
                (tr!("browser.status_watch"), amber)
            } else {
                (tr!("browser.status_full"), red)
            };
            cell(7, status.to_string(), status_col, None);
            let resp = if compatible { resp } else { resp.on_hover_text(tr!("browser.other_version_tip", version, longrange::net::version())) };
            if resp.clicked() {
                b.selected = Some(addr);
            }
            if resp.double_clicked() && joinable {
                act = Some(BrowserAction::Join(std::net::SocketAddr::new(addr, TCP_PORT).to_string()));
            }
            ui.add_space(2.0);
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.add_sized([150.0, 34.0], egui::Button::new(tr!("browser.refresh"))).clicked() || ui.input(|i| i.key_pressed(egui::Key::F5)) {
            b.disc.refresh();
            b.have_map.clear();
        }
        if ui.add_enabled(joinable_sel.is_some(), egui::Button::new(egui::RichText::new(tr!("browser.join")).size(16.0)).min_size(vec2(170.0, 34.0))).clicked() {
            if let Some(addr) = joinable_sel {
                act = Some(BrowserAction::Join(std::net::SocketAddr::new(addr, TCP_PORT).to_string()));
            }
        }
        ui.add_space(30.0);
        ui.label(tr!("browser.by_address"));
        let r = ui.add(egui::TextEdit::singleline(ip).desired_width(200.0).hint_text("192.168.1.20"));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_sized([110.0, 34.0], egui::Button::new(tr!("browser.join_address"))).clicked() || enter) && !ip.trim().is_empty() {
            act = Some(BrowserAction::Join(ip.trim().to_string()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_sized([150.0, 34.0], egui::Button::new(tr!("common.back"))).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                act = Some(BrowserAction::Back);
            }
        });
    });
    if !message.is_empty() {
        ui.add_space(8.0);
        ui.colored_label(Color32::from_rgb(255, 120, 105), message);
    }
    act
}

/// Main menu and lobbies.
/// The updater window; true when closed.
fn update_ui(ctx: &egui::Context, u: &longrange::update::Updater) -> bool {
    use longrange::update::{mb, State};
    let mut close = false;
    egui::Window::new(tr!("update.title")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(tr!("update.running", env!("CARGO_PKG_VERSION")));
        ui.add_space(6.0);
        match u.state() {
            State::Busy(t) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t);
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            State::UpToDate => {
                ui.label(tr!("update.up_to_date"));
            }
            State::Ready(p) => {
                ui.label(egui::RichText::new(tr!("update.available", p.tag)).strong());
                ui.label(tr!("update.size", p.files, p.removed, mb(p.bytes)));
                ui.add_space(4.0);
                ui.label(egui::RichText::new(tr!("update.changes")).strong());
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (k, (tag, body)) in p.notes.iter().enumerate() {
                        egui::CollapsingHeader::new(egui::RichText::new(tag).strong()).default_open(k == 0).show(ui, |ui| {
                            // The CHANGELOG section: category lines ("Graphics") and "- " bullets.
                            for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
                                if let Some(b) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("•");
                                        ui.label(egui::RichText::new(b).size(12.5));
                                    });
                                } else {
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new(line.trim_start_matches('#').trim()).strong());
                                }
                            }
                            if body.is_empty() {
                                ui.label(egui::RichText::new(tr!("update.no_notes")).weak());
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                if ui.button(tr!("update.install")).clicked() {
                    u.install(p.clone());
                }
            }
            State::Done(tag) => {
                ui.label(tr!("update.done", tag));
                if ui.button(tr!("update.restart")).clicked() {
                    match longrange::update::restart() {
                        Ok(()) => std::process::exit(0),
                        Err(e) => {
                            ui.colored_label(egui::Color32::from_rgb(255, 120, 105), e);
                        }
                    }
                }
            }
            State::Failed(e) => {
                ui.colored_label(egui::Color32::from_rgb(255, 120, 105), e);
                ui.hyperlink_to(tr!("update.releases_page"), format!("https://github.com/{}/releases", longrange::update::REPO));
            }
        }
        // No closing while a check or download runs.
        if !u.busy() {
            ui.add_space(6.0);
            if ui.button(tr!("update.close")).clicked() {
                close = true;
            }
        }
    });
    close
}

fn menu_ui(world: &mut World) {
    let Some(mut app) = world.remove_non_send::<AppState>() else { return };
    if matches!(app.screen, Screen::Game(_)) {
        world.insert_non_send(app);
        return;
    }
    let ctx = {
        let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
        match q.single_mut(world) {
            Ok(mut c) => c.get_mut().clone(),
            Err(_) => {
                world.insert_non_send(app);
                return;
            }
        }
    };
    let defs = {
        let now = world.resource::<Defs>();
        match &app.menu_defs {
            Some(d) if d.hash == now.hash => d.clone(),
            _ => {
                let d = std::sync::Arc::new(now.clone());
                app.menu_defs = Some(d.clone());
                d
            }
        }
    };
    let dt = world.resource::<Time>().delta_secs();
    let mut next: Option<Screen> = None;
    let playable = defs.playable_factions();
    let next_faction = |f: u8| -> u8 {
        let k = playable.iter().position(|x| *x == f as usize).unwrap_or(0);
        playable.get((k + 1) % playable.len().max(1)).copied().unwrap_or(0) as u8
    };
    // LR_HOST=1 opens a host lobby at once (it starts with an AI once a player joined), LR_JOIN=<ip>
    // joins that host at once: testing multiplayer without clicking through the menus. LR_REPLAY=<file>
    // watches that replay at once.
    static AUTO_NET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    if matches!(app.screen, Screen::Menu) && AUTO_NET.swap(false, std::sync::atomic::Ordering::Relaxed) {
        if std::env::var("LR_HOST").is_ok() {
            match new_lobby(&app.name, &defs) {
                Ok(l) => next = Some(Screen::HostLobby(l)),
                Err(e) => app.message = e,
            }
        } else if let Ok(addr) = std::env::var("LR_JOIN") {
            match Client::connect(&addr, &app.name, defs.hash) {
                Ok(client) => next = Some(Screen::ClientLobby(ClientLobby { client, info: None, pending: None, tex: None, have_map: None })),
                Err(e) => app.message = e.to_string(),
            }
        } else if let Ok(path) = std::env::var("LR_REPLAY") {
            match start_replay(world, std::path::Path::new(&path), &app.base_defs) {
                Ok(s) => next = Some(Screen::Game(s)),
                Err(e) => {
                    restore_defs(world, &app.base_defs);
                    app.message = tr!("replays.load_failed", e);
                }
            }
        }
    }
    if app.skirmish {
        // `--skirmish`: straight into a game against three AIs.
        app.skirmish = false;
        match new_lobby(&app.name, &defs) {
            Ok(mut l) => {
                for (k, s) in l.slots.iter_mut().skip(1).enumerate() {
                    s.kind = 3;
                    s.ai = AI_KINDS[k % 3];
                }
                // LR_MAP=<name> picks a premade map for --skirmish.
                if let Ok(m) = std::env::var("LR_MAP") {
                    if let Some(k) = l.maps.iter().position(|x| *x == m) {
                        l.map_choice = SIZES.len() + k;
                        l.resize_slots(0);
                        for (k, s) in l.slots.iter_mut().skip(1).enumerate() {
                            s.kind = 3;
                            s.ai = AI_KINDS[k % 3];
                        }
                    }
                }
                match start_game(world, l) {
                    Ok(s) => next = Some(Screen::Game(s)),
                    Err(e) => app.message = e,
                }
            }
            Err(e) => app.message = e,
        }
    }
    let backdrop = app.backdrop.get_or_insert_with(|| longrange::theme::load_backdrop(&ctx)).clone();
    // The picture shows in full behind the main menu; the busier screens darken it to keep their text legible.
    longrange::theme::backdrop(&ctx, backdrop.as_ref(), if matches!(app.screen, Screen::Menu) { 0 } else { 215 });
    // The lobby fills the screen like the preset editor: the players column and the map column share the
    // width, the map picture (kept small) grows with the height and the map list takes what is left under it.
    let screen = ctx.content_rect();
    let lobby_w = (screen.width() - 48.0).max(960.0);
    let lobby_h = (screen.height() - 120.0).max(560.0);
    let left_w = ((lobby_w - 36.0) * 0.52).floor();
    let right_w = lobby_w - 36.0 - left_w;
    let pic = ((right_w - 20.0).min(lobby_h * 0.6) * 0.45).max(160.0);
    let list_h = (lobby_h - pic - 100.0).max(300.0);
    // An area forced to the whole window's size: an Area's room is its own size from the last frame, so a
    // scroll area inside it stayed as short as the window was in the first frames (menu cropped, scrollable) after
    // the window or the interface scale changed. Scrolls when the screen is too short for the menu.
    egui::Area::new(egui::Id::new("menu")).fixed_pos(screen.min).constrain(false).show(&ctx, |ui| {
        ui.set_min_size(screen.size());
        ui.set_max_size(screen.size());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            let lobby = matches!(app.screen, Screen::HostLobby(_) | Screen::ClientLobby(_) | Screen::Browse(_) | Screen::Replays(_));
            ui.set_max_width(if lobby { lobby_w } else { 560.0 });
            match &mut app.screen {
                Screen::Menu => {
                    use longrange::theme;
                    ui.add_space(40.0);
                    theme::title(ui, tr!("main_menu.title"), 62.0);
                    ui.add_space(34.0);
                    // A plate behind the column, drawn once the column's height is known.
                    let slot = ui.painter().add(egui::Shape::Noop);
                    let top = ui.cursor().min.y;
                    let bw = 440.0;
                    let big = egui::vec2(bw, 46.0);
                    let small = egui::vec2(bw, 36.0);
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(egui::vec2(bw, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(tr!("common.name").to_uppercase()).font(theme::bold_font(ui.ctx(), 14.0)).color(theme::TEXT_DIM));
                        ui.add_space(6.0);
                        let edit = egui::TextEdit::singleline(&mut app.name).desired_width(ui.available_width()).char_limit(16).font(egui::FontId::proportional(16.0));
                        let r = ui.add(edit);
                        if r.changed() {
                            world.resource_mut::<longrange::settings::Settings>().name = app.name.clone();
                        }
                        if r.lost_focus() {
                            // Remembered for the next start (saved once typing is over).
                            world.resource::<longrange::settings::Settings>().save();
                        }
                    });
                    ui.add_space(14.0);
                    if theme::menu_button(ui, tr!("main_menu.host_game"), big, true).clicked() {
                        match new_lobby(&app.name, &defs) {
                            Ok(l) => {
                                next = Some(Screen::HostLobby(l));
                                app.message.clear();
                            }
                            Err(e) => app.message = e,
                        }
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("main_menu.join_game"), big, true).clicked() {
                        next = Some(Screen::Browse(Browser::new()));
                        app.message.clear();
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("main_menu.replays"), small, false).clicked() {
                        next = Some(Screen::Replays(ReplayList::new()));
                        app.message.clear();
                    }
                    ui.add_space(16.0);
                    if theme::menu_button(ui, tr!("main_menu.game_data_presets"), small, false).clicked() {
                        next = Some(Screen::Presets(PresetUi::new()));
                        app.message.clear();
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("main_menu.map_editor"), small, false).clicked() {
                        // The editor is this same program started with --editor, in its own window and process.
                        let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("--editor").spawn());
                        match started {
                            Ok(_) => app.message.clear(),
                            Err(e) => app.message = tr!("main_menu.editor_failed", e),
                        }
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("common.settings"), small, false).clicked() {
                        app.settings_open = true;
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("update.check"), small, false).clicked() && app.update.is_none() {
                        app.update = Some(longrange::update::Updater::check());
                    }
                    ui.add_space(16.0);
                    if theme::menu_button(ui, tr!("main_menu.quit"), small, false).clicked() {
                        world.write_message(AppExit::Success);
                    }
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(tr!("main_menu.fullscreen_hint")).size(13.0).color(theme::TEXT_DIM));
                    if !app.message.is_empty() {
                        ui.add_space(8.0);
                        ui.colored_label(egui::Color32::from_rgb(236, 120, 105), &app.message);
                    }
                    ui.add_space(16.0);
                    let cx = ui.max_rect().center().x;
                    let r = egui::Rect::from_min_max(egui::pos2(cx - bw * 0.5 - 20.0, top), egui::pos2(cx + bw * 0.5 + 20.0, ui.cursor().min.y));
                    ui.painter().set(slot, theme::plate_shape(r, 14.0, egui::Color32::from_rgba_unmultiplied(12, 16, 21, 215), theme::LINE));
                }
                Screen::HostLobby(l) => {
                    let first_faction = playable.first().copied().unwrap_or(0) as u8;
                    while let Ok(ev) = l.host.events.try_recv() {
                        match ev {
                            HostEvent::Msg(id, C2S::Hello { name, data_hash }) => {
                                // Different game data is fine: that player gets ours when the game starts.
                                // No open slot: they watch.
                                let name: String = name.chars().take(16).collect();
                                if let Some(s) = l.slots.iter_mut().find(|s| s.kind == 0) {
                                    s.kind = 2;
                                    s.name = name;
                                    s.conn = id;
                                    s.hash = data_hash;
                                } else if l.observers.len() < MAX_OBSERVERS {
                                    l.observers.push(Observer { name, conn: id, hash: data_hash });
                                } else {
                                    l.host.send_msg(id, &S2C::Kicked(tx!("connection.kicked_full").into()));
                                    l.host.kick(id);
                                }
                                l.dirty = true;
                            }
                            HostEvent::Msg(id, C2S::Faction(f)) => {
                                if let Some(s) = l.slots.iter_mut().find(|s| s.conn == id) {
                                    if playable.contains(&(f as usize)) {
                                        s.faction = f;
                                    }
                                }
                                l.dirty = true;
                            }
                            HostEvent::Msg(id, C2S::Observe(watch)) => {
                                l.observe(id, watch, first_faction);
                            }
                            HostEvent::Msg(id, C2S::Slot(to)) => {
                                l.take_slot(id, to as usize);
                            }
                            HostEvent::Msg(id, C2S::Team(t)) => {
                                let n = l.slots.len() as u8;
                                if let Some(s) = l.slots.iter_mut().find(|s| s.kind == 2 && s.conn == id) {
                                    s.team = t.min(n - 1);
                                    l.dirty = true;
                                }
                            }
                            HostEvent::Msg(id, C2S::Color(c)) => {
                                if let Some(k) = l.slot_of(id) {
                                    l.set_color(k, c % defs.rules.player_colors.len() as u8);
                                }
                            }
                            HostEvent::Left(id) => {
                                l.observers.retain(|o| o.conn != id);
                                for s in l.slots.iter_mut().filter(|s| s.conn == id) {
                                    s.kind = 0;
                                    s.name.clear();
                                    s.conn = 0;
                                }
                                l.dirty = true;
                            }
                            _ => {}
                        }
                    }
                    ui.label(egui::RichText::new(tr!("lobby.game_lobby")).size(34.0).color(egui::Color32::from_rgb(255, 215, 100)));
                    ui.label(tr!("lobby.lan_address", l.lan_ip, TCP_PORT));
                    ui.add_space(12.0);
                    let cur = world.resource::<Defs>().clone();
                    if let Err(e) = l.ensure_map(&cur) {
                        app.message = e;
                    }
                    let (mut start, mut back) = (false, false);
                    ui.horizontal_top(|ui| {
                        // Left: the players.
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            let me = l.slot_of(0);
                            let watching = l.observers.iter().any(|o| o.conn == 0);
                            if let Some((k, edit)) = slot_rows(ui, &cur, &l.info(0, &cur).slots, me.map_or(-1, |k| k as i8), watching, true, left_w) {
                                match edit {
                                    SlotEdit::Team(t) => l.slots[k].team = t,
                                    SlotEdit::Color(c) => l.set_color(k, c),
                                    SlotEdit::Faction => l.slots[k].faction = next_faction(l.slots[k].faction),
                                    SlotEdit::Choice(SlotChoice::Move(j)) => l.slots.swap(k, j),
                                    SlotEdit::Choice(SlotChoice::Take) => {
                                        l.take_slot(0, k);
                                    }
                                    SlotEdit::Choice(choice) => {
                                        let s = &mut l.slots[k];
                                        if s.kind == 2 {
                                            l.host.send_msg(s.conn, &S2C::Kicked(tx!("connection.kicked_removed").into()));
                                            l.host.kick(s.conn);
                                            s.name.clear();
                                            s.conn = 0;
                                        }
                                        match choice {
                                            SlotChoice::Open => s.kind = 0,
                                            SlotChoice::Closed => s.kind = 1,
                                            SlotChoice::Ai(id) => (s.kind, s.ai) = (3, AiKind::from_id(id)),
                                            _ => {}
                                        }
                                    }
                                }
                                l.dirty = true;
                            }
                            ui.label(egui::RichText::new(tr!("lobby.slots_hint")).size(12.0).weak());
                            let names: Vec<String> = l.observers.iter().map(|o| if o.conn == 0 { tr!("lobby.observer_you", o.name) } else { o.name.clone() }).collect();
                            match observer_rows(ui, &names, me.is_some(), l.observers.iter().any(|o| o.conn == 0), l.slots.iter().any(|s| s.kind == 0), true, left_w) {
                                Some(ObserverClick::Watch(w)) => {
                                    l.observe(0, w, first_faction);
                                }
                                Some(ObserverClick::Remove(k)) => {
                                    let o = &l.observers[k];
                                    if o.conn != 0 {
                                        l.host.send_msg(o.conn, &S2C::Kicked(tx!("connection.kicked_removed").into()));
                                        l.host.kick(o.conn);
                                        l.observers.remove(k);
                                        l.dirty = true;
                                    }
                                }
                                None => {}
                            }
                            if !app.message.is_empty() {
                                ui.colored_label(egui::Color32::from_rgb(255, 120, 105), &app.message);
                            }
                            ui.add_space(14.0);
                            start = ui.add_sized([left_w - 20.0, 50.0], egui::Button::new(egui::RichText::new(tr!("lobby.start_button")).size(22.0))).clicked();
                            back = ui.add_sized([left_w - 20.0, 34.0], egui::Button::new(tr!("common.back"))).clicked();
                        });
                        ui.add_space(20.0);
                        // Right: the map and the tabs with the game settings.
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            if l.tex.is_none() && l.preview.len() == PREVIEW * PREVIEW * 4 {
                                l.tex = Some(ctx.load_texture("lobby_map", egui::ColorImage::from_rgba_unmultiplied([PREVIEW, PREVIEW], &l.preview), egui::TextureOptions::LINEAR));
                            }
                            map_picture(ui, l.tex.as_ref(), &l.starts, &l.slots.iter().map(|s| s.color).collect::<Vec<_>>(), if l.mode == MODE_POINTS { &l.points } else { &[] }, &cur, pic);
                            ui.label(egui::RichText::new(l.map_label()).strong());
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut l.tab, 0, egui::RichText::new(tr!("lobby.game_options")).size(16.0));
                                ui.selectable_value(&mut l.tab, 1, egui::RichText::new(tr!("lobby.map")).size(16.0));
                            });
                            ui.separator();
                            if l.tab == 0 {
                                if ui.add_sized([right_w - 20.0, 30.0], egui::Button::new(tr!("lobby.mode_button", l.mode_label()))).clicked() {
                                    l.mode = if l.mode == MODE_POINTS { MODE_ANNIHILATION } else { MODE_POINTS };
                                    l.dirty = true;
                                }
                                if l.mode == MODE_POINTS {
                                    // Typed in by hand; 0 = the game data's value until the host changes it.
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(tr!("lobby.starting_points")).size(15.0));
                                        let mut v = l.cp_points(&cur).round().max(1.0) as u32;
                                        if ui.add(egui::DragValue::new(&mut v).range(1..=1_000_000).speed(10.0)).changed() {
                                            l.cp_start = v;
                                            l.dirty = true;
                                        }
                                        if l.cp_start == 0 {
                                            ui.label(egui::RichText::new(tr!("lobby.points_default")).weak());
                                        } else if ui.button(tr!("common.default")).on_hover_text(tr!("lobby.default_points_tip", cur.rules.cp_start_points)).clicked() {
                                            l.cp_start = 0;
                                            l.dirty = true;
                                        }
                                    });
                                    let own = l.map.as_ref().map_or(false, |m| !m.1.points.is_empty());
                                    ui.label(egui::RichText::new(tr!("lobby.points_count", l.points.len(), if own { tr!("lobby.points_by_map") } else { tr!("lobby.points_auto") })).weak());
                                }
                                // Game data: the built-in values or one of the presets (main menu -> Game data presets).
                                if ui.add_sized([right_w - 20.0, 30.0], egui::Button::new(tr!("lobby.game_data_button", l.preset_label()))).clicked() && !l.presets.is_empty() {
                                    let k = (l.preset + 1) % (l.presets.len() + 1);
                                    let name = if k == 0 { String::new() } else { l.presets[k - 1].clone() };
                                    match Defs::load_preset(&asset_root(), &name) {
                                        Ok(d) => {
                                            l.preset = k;
                                            l.rubble_blocks = d.rules.rubble_blocks_paths;
                                            let f = d.playable_factions().first().copied().unwrap_or(0) as u8;
                                            for s in l.slots.iter_mut() {
                                                s.faction = f;
                                            }
                                            world.insert_resource(d);
                                            l.dirty = true;
                                            app.message.clear();
                                        }
                                        Err(e) => app.message = tr!("lobby.preset_unusable", name, e),
                                    }
                                }
                                if l.map_choice < SIZES.len() {
                                    ui.horizontal(|ui| {
                                        if ui.add_sized([(right_w - 28.0) / 2.0, 30.0], egui::Button::new(tr!("lobby.players_button", l.players))).clicked() {
                                            l.players = if l.players >= MAX_PLAYERS { 2 } else { l.players + 1 };
                                            l.resize_slots(first_faction);
                                        }
                                        if ui.add_sized([(right_w - 28.0) / 2.0, 30.0], egui::Button::new(tr!("lobby.new_random_map"))).clicked() {
                                            l.seed = l.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) | 1;
                                        }
                                    });
                                    let biome_label = |k: usize| match k.checked_sub(1).and_then(|k| longrange::surface::BIOMES.get(k)) {
                                        Some(b) => longrange::i18n::biome_name(*b).to_string(),
                                        None => tr!("lobby.random_biome", longrange::i18n::biome_name(longrange::surface::Biome::from_seed(l.seed))),
                                    };
                                    if ui.add_sized([right_w - 20.0, 30.0], egui::Button::new(tr!("lobby.terrain_button", biome_label(l.biome)))).on_hover_text(tr!("lobby.terrain_tip")).clicked() {
                                        l.biome = (l.biome + 1) % (longrange::surface::BIOMES.len() + 1);
                                    }
                                }
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(tr!("lobby.weather_label")).size(15.0));
                                    let tip = cur.rules.weather.get(l.weather).map_or_else(|| tr!("lobby.weather_random_tip").to_string(), |w| longrange::i18n::weather_desc(w).to_string());
                                    egui::ComboBox::from_id_salt("weather").width(right_w - 120.0).selected_text(l.weather_label(&cur)).show_ui(ui, |ui| {
                                        for (k, w) in cur.rules.weather.iter().enumerate() {
                                            if ui.selectable_value(&mut l.weather, k, longrange::i18n::weather_name(w)).on_hover_text(longrange::i18n::weather_desc(w)).changed() {
                                                l.dirty = true;
                                            }
                                        }
                                        let random = cur.rules.weather.len();
                                        if ui.selectable_value(&mut l.weather, random, tr!("lobby.weather_random")).on_hover_text(tr!("lobby.weather_random_tip")).changed() {
                                            l.dirty = true;
                                        }
                                    }).response.on_hover_text(tip);
                                });
                                if ui.checkbox(&mut l.reveal_props, tr!("lobby.reveal_props")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.infantry_capture, tr!("lobby.infantry_capture")).on_hover_text(tr!("lobby.infantry_capture_tip")).changed() {
                                    l.dirty = true;
                                }
                                // Infantry dig-in is a default now: no checkbox (`HostLobby.dig_in` stays true).
                                // if ui.checkbox(&mut l.dig_in, tr!("lobby.dig_in")).on_hover_text(tr!("lobby.dig_in_tip")).changed() {
                                //     l.dirty = true;
                                // }
                                if ui.checkbox(&mut l.speed_control, tr!("lobby.speed_control")).on_hover_text(tr!("lobby.speed_control_tip")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.eco_public, tr!("lobby.eco_public")).on_hover_text(tr!("lobby.eco_public_tip")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.rubble_blocks, tr!("lobby.rubble_blocks")).on_hover_text(tr!("lobby.rubble_blocks_tip")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.repair_under_fire, tr!("lobby.repair_under_fire")).on_hover_text(tr!("lobby.repair_under_fire_tip")).changed() {
                                    l.dirty = true;
                                }
                            } else {
                                // One thumbnail per frame, so opening the tab does not stall.
                                if let Some(k) = l.thumbs.iter().position(|t| t.is_none()) {
                                    let px = longrange::data::load_map(&l.maps[k]).map(|m| view::terrain::map_preview(&m, &cur, 64)).unwrap_or_else(|_| vec![60; 64 * 64 * 4]);
                                    l.thumbs[k] = Some(ctx.load_texture(format!("thumb_{k}"), egui::ColorImage::from_rgba_unmultiplied([64, 64], &px), egui::TextureOptions::LINEAR));
                                }
                                let mut pick = None;
                                egui::ScrollArea::vertical().max_height(list_h).min_scrolled_height(list_h).show(ui, |ui| {
                                    for c in 0..SIZES.len() + l.maps.len() {
                                        ui.horizontal(|ui| {
                                            let (rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
                                            match c.checked_sub(SIZES.len()).and_then(|k| l.thumbs.get(k)).and_then(|t| t.as_ref()) {
                                                Some(t) => {
                                                    ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                                                }
                                                None => {
                                                    ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(40, 46, 54));
                                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(22.0), egui::Color32::GRAY);
                                                }
                                            }
                                            let label = match SIZES.get(c) {
                                                Some((n, name)) => tr!("lobby.random_size", tr(name), *n as f32 * CELL, *n as f32 * CELL),
                                                None => {
                                                    let k = c - SIZES.len();
                                                    let starts = l.counts.get(k).copied().unwrap_or(0);
                                                    tr!("lobby.map_players", longrange::data::split_map(&l.maps[k]).0, starts)
                                                }
                                            };
                                            if ui.add_sized([right_w - 80.0, 48.0], egui::Button::selectable(l.map_choice == c, label)).clicked() {
                                                pick = Some(c);
                                            }
                                        });
                                    }
                                });
                                if let Some(c) = pick {
                                    if c != l.map_choice {
                                        l.map_choice = c;
                                        l.resize_slots(first_faction);
                                    }
                                }
                            }
                        });
                    });
                    if std::env::var("LR_HOST").is_ok() && l.slots.iter().any(|s| s.conn != 0) {
                        // Some seconds in the lobby first, the way people start.
                        static JOINED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
                        start = JOINED.get_or_init(std::time::Instant::now).elapsed().as_secs() >= 8;
                    }
                    if start && !l.slots.iter().any(|s| s.kind >= 2) {
                        app.message = tr!("lobby.nobody_plays").into();
                        start = false;
                    }
                    if l.dirty {
                        l.dirty = false;
                        let conns: Vec<u32> = l.slots.iter().map(|s| s.conn).chain(l.observers.iter().map(|o| o.conn)).filter(|c| *c != 0).collect();
                        let sum = {
                            use std::hash::{Hash, Hasher};
                            let mut h = std::collections::hash_map::DefaultHasher::new();
                            l.preview.hash(&mut h);
                            h.finish()
                        };
                        for c in conns {
                            let mut info = l.info(c, world.resource::<Defs>());
                            if l.sent_preview.contains(&(c, sum)) {
                                info.preview = vec![];
                                info.preview_same = true;
                            } else {
                                l.sent_preview.retain(|s| s.0 != c);
                                l.sent_preview.push((c, sum));
                            }
                            l.host.send_msg(c, &S2C::Lobby(info));
                        }
                        l.host.advertise(l.ad(world.resource::<Defs>()));
                    }
                    if start {
                        if let Screen::HostLobby(l) = std::mem::replace(&mut app.screen, Screen::Menu) {
                            match start_game(world, l) {
                                Ok(s) => next = Some(Screen::Game(s)),
                                Err(e) => app.message = e,
                            }
                        }
                    } else if back {
                        next = Some(Screen::Menu);
                    }
                }
                Screen::ClientLobby(l) => {
                    let mut lost: Option<String> = None;
                    let mut started: Option<(ClientSim, Option<Recorder>)> = None;
                    loop {
                        match l.client.frames.try_recv() {
                            Ok(Some((TAG_MSG, data))) => match bincode::deserialize::<S2C>(&data) {
                                Ok(S2C::Lobby(mut i)) => {
                                    if i.preview_same {
                                        i.preview = l.info.as_mut().map(|o| std::mem::take(&mut o.preview)).unwrap_or_default();
                                    }
                                    l.info = Some(i);
                                }
                                Ok(S2C::Start { map, you, data }) => {
                                    // The host plays with other game data than ours: use the host's for this game.
                                    let mut keep_pack = None;
                                    if let Some(pack) = data {
                                        match Defs::from_pack(pack.clone()) {
                                            Ok(d) => {
                                                pack.store_assets(&asset_root());
                                                world.insert_resource(d);
                                                keep_pack = Some(pack);
                                            }
                                            Err(e) => lost = Some(tr!("connection.host_data_unusable", e)),
                                        }
                                    }
                                    // A premade map or a preset this player lacks is theirs from now on.
                                    let file = l.info.as_ref().map(|i| i.map_file.clone()).unwrap_or_default();
                                    // (A variant of a map with several is the host's file; ours is the whole map.)
                                    let keep = (!file.is_empty() && longrange::data::split_map(&file).1.is_none()).then(|| (map.clone(), file));
                                    keep_downloads(keep, keep_pack);
                                    l.pending = Some((map, you));
                                }
                                Ok(S2C::Kicked(why)) => lost = Some(tr(&why).to_string()),
                                Ok(_) => {}
                                Err(_) => lost = Some(tr!("connection.protocol_mismatch").into()),
                            },
                            Ok(Some((_, data))) => {
                                if let (Some((map, you)), Ok(snap)) = (l.pending.take(), bincode::deserialize::<Snapshot>(&data)) {
                                    let rec = start_recording(world, &map, &snap, you);
                                    join_game(world, map, &snap);
                                    view::start_view(world, you, true);
                                    started = Some((ClientSim::new(you, snap), rec));
                                    break;
                                }
                            }
                            Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                lost.get_or_insert(tr!("connection.disconnected").into());
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    ui.label(egui::RichText::new(tr!("lobby.game_lobby")).size(34.0).color(egui::Color32::from_rgb(255, 215, 100)));
                    ui.add_space(12.0);
                    let mut back = false;
                    match l.info.clone() {
                        Some(i) => {
                            let side = i.preview_side as usize;
                            let sum = i.preview.iter().step_by(97).fold(i.preview.len() as u64, |h, b| h.wrapping_mul(31).wrapping_add(*b as u64));
                            if l.tex.as_ref().map_or(true, |t| t.0 != sum) && side > 0 && i.preview.len() == side * side * 4 {
                                l.tex = Some((sum, ctx.load_texture("lobby_map", egui::ColorImage::from_rgba_unmultiplied([side, side], &i.preview), egui::TextureOptions::LINEAR)));
                            }
                            ui.horizontal_top(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(left_w);
                                    if let Some((k, edit)) = slot_rows(ui, &defs, &i.slots, i.you, i.observing, false, left_w) {
                                        match edit {
                                            SlotEdit::Faction => l.client.send(&C2S::Faction(next_faction(i.slots[k].faction))),
                                            SlotEdit::Team(t) => l.client.send(&C2S::Team(t)),
                                            SlotEdit::Color(c) => l.client.send(&C2S::Color(c)),
                                            SlotEdit::Choice(SlotChoice::Move(j)) => l.client.send(&C2S::Slot(j as u8)),
                                            SlotEdit::Choice(SlotChoice::Take) => l.client.send(&C2S::Slot(k as u8)),
                                            SlotEdit::Choice(_) => {}
                                        }
                                    }
                                    if let Some(ObserverClick::Watch(w)) = observer_rows(ui, &i.observers, i.you >= 0, i.observing, i.slots.iter().any(|s| s.kind == 0), false, left_w) {
                                        l.client.send(&C2S::Observe(w));
                                    }
                                    ui.add_space(8.0);
                                    ui.label(tr!("lobby.waiting_for_host"));
                                    ui.add_space(14.0);
                                    back = ui.add_sized([left_w - 20.0, 34.0], egui::Button::new(tr!("lobby.leave"))).clicked();
                                });
                                ui.add_space(20.0);
                                ui.vertical(|ui| {
                                    ui.set_width(right_w);
                                    map_picture(ui, l.tex.as_ref().map(|t| &t.1), &i.starts, &i.slots.iter().map(|s| s.color).collect::<Vec<_>>(), &i.points, &defs, pic);
                                    ui.label(egui::RichText::new(&i.map_name).strong());
                                    // What the game will download from the host.
                                    if !i.map_file.is_empty() {
                                        if l.have_map.as_ref().map_or(true, |h| h.0 != i.map_file) {
                                            l.have_map = Some((i.map_file.clone(), longrange::data::map_dir(&i.map_file).join("map.json").exists()));
                                        }
                                        let have = l.have_map.as_ref().map_or(false, |h| h.1);
                                        ui.label(egui::RichText::new(if have { tr!("lobby.map_here") } else { tr!("lobby.map_download") }).weak());
                                    }
                                    let preset = if i.preset.is_empty() { tr!("lobby.built_in").to_string() } else { i.preset.clone() };
                                    if i.data_hash == defs.hash {
                                        ui.label(egui::RichText::new(tr!("lobby.data_same", preset)).weak());
                                    } else {
                                        ui.label(egui::RichText::new(tr!("lobby.data_download", preset)).color(egui::Color32::from_rgb(240, 200, 110)));
                                    }
                                    ui.add_space(6.0);
                                    ui.label(egui::RichText::new(tr!("lobby.game_options")).size(16.0));
                                    ui.separator();
                                    ui.label(&i.extra);
                                });
                            });
                        }
                        None => {
                            ui.label(tr!("lobby.connecting"));
                            ui.add_space(10.0);
                            back = ui.add_sized([left_w - 20.0, 34.0], egui::Button::new(tr!("lobby.leave"))).clicked();
                        }
                    }
                    if let Some((sim, rec)) = started {
                        if let Screen::ClientLobby(l) = std::mem::replace(&mut app.screen, Screen::Menu) {
                            next = Some(Screen::Game(Session { role: Role::Client { client: l.client, sim, heard: 0.0, rejoin: None, skip: vec![], verify: false }, acc: 0.0, paused: None, held: vec![], speed_sent: 1.0, rec }));
                        }
                    } else if let Some(why) = lost {
                        app.message = why;
                        next = Some(Screen::Browse(Browser::new()));
                    } else if back {
                        next = Some(Screen::Browse(Browser::new()));
                    }
                }
                Screen::Browse(b) => {
                    b.disc.poll(dt);
                    let join = browser_ui(ui, &ctx, b, &defs, &mut app.ip, &app.message, lobby_w, lobby_h);
                    match join {
                        Some(BrowserAction::Join(addr)) => match Client::connect(&addr, &app.name, defs.hash) {
                            Ok(client) => {
                                next = Some(Screen::ClientLobby(ClientLobby { client, info: None, pending: None, tex: None, have_map: None }));
                                app.message.clear();
                            }
                            Err(e) => app.message = e,
                        },
                        Some(BrowserAction::Back) => {
                            next = Some(Screen::Menu);
                            app.message.clear();
                        }
                        None => {}
                    }
                }
                Screen::Replays(r) => match replays_ui(ui, r, &app.message, lobby_w, lobby_h) {
                    Some(ReplayAction::Watch(path)) => match start_replay(world, &path, &app.base_defs) {
                        Ok(s) => {
                            next = Some(Screen::Game(s));
                            app.message.clear();
                        }
                        Err(e) => {
                            restore_defs(world, &app.base_defs);
                            app.message = tr!("replays.load_failed", e);
                        }
                    },
                    Some(ReplayAction::Back) => {
                        next = Some(Screen::Menu);
                        app.message.clear();
                    }
                    None => {}
                },
                Screen::Game(_) | Screen::Presets(_) => {}
            }
        });
        });
    });
    if let Screen::Presets(p) = &mut app.screen {
        if presets_ui(&ctx, p) {
            next = Some(Screen::Menu);
        }
    }
    if app.settings_open && next.is_none() {
        use longrange::settings::{settings_ui, RenderErrors, Settings, StartSettings};
        let mut s = world.resource::<Settings>().clone();
        let started = world.resource::<StartSettings>().0.clone();
        let errors = world.get_resource::<RenderErrors>().map(|e| e.0.clone()).unwrap_or_default();
        let adapter = longrange::settings::adapter_line(world);
        let mut close = false;
        egui::Window::new("settings").title_bar(false).resizable(false).frame(egui::Frame::NONE).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
            longrange::theme::panel(ui, egui::Color32::from_rgba_unmultiplied(12, 16, 21, 240), |ui| {
                egui::ScrollArea::vertical().max_height((screen.height() - 40.0).max(100.0)).auto_shrink([true, true]).show(ui, |ui| {
                    close = settings_ui(ui, &mut s, &started, &adapter, &errors, false);
                });
            });
        });
        if s != *world.resource::<Settings>() {
            world.insert_resource(s);
        }
        if close {
            app.settings_open = false;
        }
    }
    if matches!(app.screen, Screen::Menu) && next.is_none() {
        if let Some(u) = &app.update {
            if update_ui(&ctx, u) {
                app.update = None;
            }
        }
    }
    if let Some(n) = next {
        if matches!(n, Screen::Menu | Screen::Browse(_)) {
            restore_defs(world, &app.base_defs);
        }
        app.screen = n;
    }
    world.insert_non_send(app);
}

/// The preset editor. Returns true when the player goes back to the main menu.
fn presets_ui(ctx: &egui::Context, p: &mut PresetUi) -> bool {
    let mut back = false;
    let open_name = p.pack.as_ref().map(|k| k.name.clone());
    // Fill the screen: the text column takes whatever width is left, the lists the height.
    let screen = ctx.content_rect();
    let total_w = (screen.width() - 48.0).max(1040.0);
    let body_h = (screen.height() - 150.0).max(400.0);
    let list_w = 260.0;
    let text_w = total_w - 230.0 - list_w - 2.0 * 8.0;
    egui::Area::new(egui::Id::new("presets")).anchor(egui::Align2::CENTER_TOP, [0.0, 16.0]).show(ctx, |ui| {
        ui.set_width(total_w);
        ui.label(egui::RichText::new(tr!("preset_editor.title")).size(30.0).color(egui::Color32::from_rgb(255, 215, 100)));
        ui.label(tr!("preset_editor.intro"));
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            // --- the presets
            ui.vertical(|ui| {
                ui.set_width(230.0);
                ui.label(egui::RichText::new(tr!("preset_editor.presets")).strong());
                let mut open: Option<String> = None;
                for n in &p.names {
                    if ui.add_sized([220.0, 26.0], egui::Button::selectable(open_name.as_deref() == Some(n.as_str()), n.as_str())).clicked() {
                        open = Some(n.clone());
                    }
                }
                if p.names.is_empty() {
                    ui.label(egui::RichText::new(tr!("preset_editor.none_yet")).weak());
                }
                if let Some(n) = open {
                    p.open(&n);
                }
                ui.add_space(10.0);
                ui.label(tr!("preset_editor.new_preset"));
                ui.add(egui::TextEdit::singleline(&mut p.new_name).desired_width(214.0).char_limit(32).hint_text("name"));
                let from = open_name.clone().unwrap_or_default();
                if ui.add_sized([220.0, 26.0], egui::Button::new(if from.is_empty() { tr!("preset_editor.create_from_the_built_in_data").to_string() } else { tr!("preset_editor.create_as_a_copy_of", from) })).clicked() {
                    let name = longrange::data::clean_name(&p.new_name);
                    let made = if name.is_empty() {
                        Err(tr!("preset_editor.name_needed").to_string())
                    } else if p.names.contains(&name) {
                        Err(tr!("preset_editor.name_taken", name))
                    } else {
                        // Unsaved edits of the open preset are part of the copy.
                        p.edited().or_else(|_| DataPack::preset(&asset_root(), &from)).and_then(|mut pack| {
                            pack.name = name.clone();
                            pack.save()
                        })
                    };
                    match made {
                        Ok(()) => {
                            p.names = DataPack::list(&asset_root());
                            p.new_name.clear();
                            p.open(&name);
                            p.msg = tr!("preset_editor.created", name);
                        }
                        Err(e) => p.msg = e,
                    }
                }
                if let Some(n) = open_name.clone() {
                    ui.add_space(10.0);
                    if ui.add_sized([220.0, 26.0], egui::Button::new(if p.confirm_delete { tr!("preset_editor.really_delete", n) } else { tr!("preset_editor.delete", n) })).clicked() {
                        if p.confirm_delete {
                            p.msg = match DataPack::delete(&asset_root(), &n) {
                                Ok(()) => tr!("preset_editor.deleted", n),
                                Err(e) => e,
                            };
                            p.names = DataPack::list(&asset_root());
                            p.pack = None;
                            p.confirm_delete = false;
                        } else {
                            p.confirm_delete = true;
                        }
                    }
                }
                ui.add_space(14.0);
                if ui.add_sized([220.0, 32.0], egui::Button::new(tr!("common.back"))).clicked() {
                    back = true;
                }
            });
            let Some(pack) = p.pack.clone() else {
                ui.label(tr!("preset_editor.pick_preset"));
                return;
            };
            // --- its files and units
            ui.vertical(|ui| {
                ui.set_width(list_w);
                ui.label(egui::RichText::new(tr!("preset_editor.files")).strong());
                let mut pick: Option<usize> = None;
                if ui.add_sized([list_w - 10.0, 24.0], egui::Button::selectable(p.file == 0, "rules.json")).clicked() {
                    pick = Some(0);
                }
                for (k, f) in pack.factions.iter().enumerate() {
                    if ui.add_sized([list_w - 10.0, 24.0], egui::Button::selectable(p.file == k + 1, f.0.as_str())).clicked() {
                        pick = Some(k + 1);
                    }
                }
                let mut pick_unit: Option<usize> = None;
                if p.file > 0 {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(tr!("preset_editor.units")).strong());
                    let units_h = (body_h - 60.0 - 28.0 * (pack.factions.len() + 1) as f32).max(150.0);
                    egui::ScrollArea::vertical()
                        .id_salt("preset_units")
                        .auto_shrink([false, false])
                        .min_scrolled_height(units_h)
                        .max_height(units_h)
                        .show(ui, |ui| {
                        for (k, (id, name)) in p.units.iter().enumerate() {
                            let label = if name.is_empty() { id.clone() } else { format!("{name}  ({id})") };
                            if ui.add_sized([list_w - 22.0, 22.0], egui::Button::selectable(p.unit == k, label)).clicked() {
                                pick_unit = Some(k);
                            }
                        }
                    });
                }
                // Switching keeps what was typed, as long as it is valid JSON.
                if pick.is_some() || pick_unit.is_some() {
                    match p.edited() {
                        Ok(e) => {
                            p.pack = Some(e);
                            p.file = pick.unwrap_or(p.file);
                            p.unit = pick_unit.unwrap_or(if pick.is_some() { 0 } else { p.unit });
                            p.msg.clear();
                            p.show();
                        }
                        Err(e) => p.msg = tr!("preset_editor.fix_before_switching", e),
                    }
                }
            });
            // --- the text
            ui.vertical(|ui| {
                ui.set_width(text_w);
                ui.horizontal(|ui| {
                    if ui.add_sized([150.0, 28.0], egui::Button::new(tr!("preset_editor.check_and_save"))).on_hover_text(tr!("preset_editor.check_and_save_tip")).clicked() {
                        p.save();
                    }
                    let label = if p.raw { tr!("preset_editor.form_view") } else { tr!("preset_editor.json_view") };
                    let tip = if p.raw { tr!("preset_editor.form_view_tip") } else { tr!("preset_editor.json_view_tip") };
                    if ui.add_sized([110.0, 28.0], egui::Button::new(label)).on_hover_text(tip).clicked() {
                        if p.raw {
                            match serde_json::from_str(&p.text) {
                                Ok(v) => {
                                    p.value = v;
                                    p.raw = false;
                                    p.msg.clear();
                                }
                                Err(e) => p.msg = tr!("preset_editor.fix_the_json_first", e),
                            }
                        } else {
                            p.raw = true;
                        }
                    }
                    if p.file > 0 {
                        if ui.add_sized([110.0, 28.0], egui::Button::new(tr!("preset_editor.copy_unit"))).clicked() {
                            p.change_units(true);
                        }
                        if ui.add_sized([110.0, 28.0], egui::Button::new(tr!("preset_editor.remove_unit"))).clicked() {
                            p.change_units(false);
                        }
                    }
                });
                if !p.msg.is_empty() {
                    ui.colored_label(egui::Color32::from_rgb(255, 210, 100), &p.msg);
                }
                let text_h = body_h - 40.0 - if p.msg.is_empty() { 0.0 } else { 20.0 };
                egui::ScrollArea::vertical()
                    .id_salt("preset_text")
                    .auto_shrink([false, false])
                    .min_scrolled_height(text_h)
                    .max_height(text_h)
                    .show(ui, |ui| {
                        if p.raw {
                            ui.add(egui::TextEdit::multiline(&mut p.text).code_editor().desired_width(text_w - 14.0).min_size(egui::vec2(text_w - 14.0, text_h - 4.0)));
                        } else if !p.value.is_object() {
                            ui.label(tr!("preset_editor.not_json"));
                        } else {
                            ui.set_width(text_w - 14.0);
                            let changed = if p.file == 0 {
                                longrange::preset_form::rules_form(ui, &mut p.value, &p.ctx)
                            } else {
                                longrange::preset_form::unit_form(ui, &mut p.value, &p.ctx)
                            };
                            if changed {
                                p.form_changed();
                            }
                        }
                    });
            });
        });
    });
    back
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Msaa::Off,
        Transform::from_xyz(0.0, 50.0, 50.0).looking_at(Vec3::ZERO, Vec3::Y),
        DistanceFog { color: Color::srgb(0.55, 0.62, 0.7), falloff: FogFalloff::Linear { start: 900.0, end: 4000.0 }, ..default() },
        MainCamera,
    ));
}

/// Developer aid: `LR_SHOT=<file.png>,<game seconds>[,<unit id>[,<camera distance>]]` saves one
/// screenshot of a running game and quits. With a unit id ("land_factory"), the local player's
/// units of that type are selected first, so the selection panel is in the picture. `esc` or `settings`
/// in that field opens the Esc menu or the settings window instead. A fifth field
/// `shore` points the camera at a steep shore near the map centre (water checks), `x:z` at that point.
#[allow(clippy::too_many_arguments)]
fn dev_screenshot(mut commands: Commands, game: Option<Res<Game>>, view: Option<ResMut<ViewState>>, defs: Res<Defs>, units: Query<&Unit>, time: Res<Time>, map: Option<Res<MapData>>, mut state: Local<(u8, f32)>, mut exit: MessageWriter<AppExit>) {
    static SPEC: std::sync::OnceLock<Option<(String, f32, String, f32)>> = std::sync::OnceLock::new();
    static SHORE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let shore = *SHORE.get_or_init(|| std::env::var("LR_SHOT").is_ok_and(|v| v.split(',').nth(4) == Some("shore")));
    // Or `x:z`, a point to look at.
    static AT: std::sync::OnceLock<Option<(f32, f32)>> = std::sync::OnceLock::new();
    let look = *AT.get_or_init(|| {
        let v = std::env::var("LR_SHOT").ok()?;
        let (x, z) = v.split(',').nth(4)?.split_once(':')?;
        Some((x.parse().ok()?, z.parse().ok()?))
    });
    let spec = SPEC.get_or_init(|| {
        let v = std::env::var("LR_SHOT").ok()?;
        let mut it = v.split(',');
        Some((it.next()?.to_string(), it.next().and_then(|s| s.parse().ok()).unwrap_or(5.0), it.next().unwrap_or("").to_string(), it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0)))
    });
    // `LR_SHOT=<file.png>,<seconds>,menu`: the main menu after that many seconds.
    if let (Some((path, at, select, _)), None) = (spec, &game) {
        if select == "menu" {
            match state.0 {
                0 if time.elapsed_secs() >= *at => {
                    commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path.clone()));
                    *state = (1, time.elapsed_secs());
                }
                1 if time.elapsed_secs() > state.1 + 1.0 => {
                    exit.write(AppExit::Success);
                }
                _ => {}
            }
            return;
        }
    }
    let (Some((path, at, select, dist)), Some(game), Some(mut view)) = (spec, game, view) else { return };
    match state.0 {
        0 if game.tick as f32 * DT >= *at => {
            if let Some(d) = defs.id(select) {
                view.sel = units.iter().filter(|u| u.owner == view.me && u.def == d).map(|u| u.id).collect();
            }
            // `esc` / `settings` open the in-game menu or its settings window instead of selecting.
            match select.as_str() {
                "esc" => view.menu_open = true,
                "settings" => view.settings_open = true,
                _ => {}
            }
            if *dist > 0.0 {
                view.cam_dist = *dist;
            }
            if let Some((x, z)) = look {
                view.cam_target = longrange::map::v2(x, z);
            }
            if let (true, Some(map)) = (shore, &map) {
                let (n, ny) = map.dims();
                let c = map.center();
                let wet = |x: usize, y: usize| map.vertex(x, y) < map.water_cell(x.min(n - 1), y.min(ny - 1));
                // A shore away from the border with high ground right behind it, so reflections show.
                let rise = |x: usize, y: usize| {
                    let mut h = f32::MIN;
                    for j in y.saturating_sub(4)..(y + 5).min(ny) {
                        for i in x.saturating_sub(4)..(x + 5).min(n) {
                            h = h.max(map.vertex(i, j));
                        }
                    }
                    h - map.water_cell(x, y)
                };
                let best = (8..ny.saturating_sub(8)).flat_map(|y| (8..n.saturating_sub(8)).map(move |x| (x, y))).filter(|&(x, y)| wet(x, y) != wet(x + 1, y + 1)).max_by(|a, b| {
                    let score = |p: (usize, usize)| rise(p.0, p.1).min(12.0) - (longrange::map::v2(p.0 as f32 * CELL, p.1 as f32 * CELL) - c).len() * 0.01;
                    score(*a).total_cmp(&score(*b))
                });
                if let Some((x, y)) = best {
                    view.cam_target = longrange::map::v2(x as f32 * CELL, y as f32 * CELL);
                }
            }
            *state = (1, time.elapsed_secs());
        }
        1 if time.elapsed_secs() > state.1 + 0.5 => {
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path.clone()));
            *state = (2, time.elapsed_secs());
        }
        2 if time.elapsed_secs() > state.1 + 1.5 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn fullscreen_toggle(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<longrange::settings::Settings>) {
    if keys.just_pressed(KeyCode::F11) {
        settings.fullscreen = !settings.fullscreen;
        settings.save();
    }
}

fn load_defs() -> Defs {
    match Defs::load(&asset_root()) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Cannot load game data from {}: {e}", asset_root().display());
            std::process::exit(1);
        }
    }
}

/// Headless world with just the simulation.
fn headless(defs: Defs) -> App {
    init_headless_pool();
    let mut app = App::new();
    app.insert_resource(defs);
    app.add_plugins(SimPlugin);
    app
}

#[derive(Resource)]
struct ClientAi(Option<Ai>, u32);

/// An AI playing a client's own player (testing): it thinks on the client's shown state and its
/// commands go the way a human's do (`ClientSim::issue`: predicted at once, sent to the host).
/// Runs at most once per shown tick (`last`).
fn client_ai(world: &mut World, ai: &mut Option<Ai>, last: &mut u32) -> Vec<Command> {
    use bevy::ecs::system::RunSystemOnce;
    let tick = world.resource::<Game>().tick;
    if tick == *last {
        return vec![];
    }
    *last = tick;
    let Some(a) = ai.take() else { return vec![] };
    world.insert_resource(Ais(vec![a]));
    let before = world.resource::<CommandQueue>().0.len();
    let _ = world.run_system_once(longrange::ai::ai_system);
    let cmds = world.resource_mut::<CommandQueue>().0.drain(before..).map(|(_, c)| c).collect();
    *ai = world.remove_resource::<Ais>().and_then(|mut a| a.0.pop());
    cmds
}

/// Developer aid: `--icons FILE.png` draws every strategic icon, order icon and mouse cursor
/// (at 64 and 32 px) into one picture.
fn icon_sheet(path: &str) {
    use longrange::view::{cursor, icons};
    let defs = load_defs();
    let orders = ["move", "attack_move", "patrol", "ground", "reclaim", "revive", "capture", "terraform", "load", "unload", "ferry", "assist", "stop", "pause", "resume", "repeat", "upgrade", "mass", "energy", "time", "power", "flag", "dig"];
    let (cell, cols) = (icons::ICON + 8, 12);
    let n0 = defs.units.len() + orders.len();
    let cur0 = (n0 + cols - 1) / cols * cols;
    let ncur = cursor::CursorKind::ALL.len();
    let n = cur0 + 2 * ncur;
    let rows = (n + cols - 1) / cols;
    let mut img = image::RgbaImage::from_pixel((cols * cell) as u32, (rows * cell) as u32, image::Rgba([40, 60, 45, 255]));
    let mut blit_sized = |k: usize, px: &[u8], tint: [f32; 3], size: usize| {
        let (ox, oy) = ((k % cols) * cell + 4, (k / cols) * cell + 4);
        for y in 0..size {
            for x in 0..size {
                let s = &px[(y * size + x) * 4..];
                let a = s[3] as f32 / 255.0;
                let dst = img.get_pixel_mut((ox + x) as u32, (oy + y) as u32);
                for c in 0..3 {
                    dst.0[c] = (dst.0[c] as f32 * (1.0 - a) + s[c] as f32 * tint[c] * a) as u8;
                }
            }
        }
    };
    for (k, d) in defs.units.iter().enumerate() {
        blit_sized(k, &icons::render(&d.icon, d.tier), [0.3, 0.6, 1.0], icons::ICON);
    }
    for (k, o) in orders.iter().enumerate() {
        blit_sized(defs.units.len() + k, &icons::render_order(o), icons::order_tint(o), icons::ICON);
    }
    for (k, c) in cursor::CursorKind::ALL.iter().enumerate() {
        blit_sized(cur0 + k, &c.pixels(64), [1.0, 1.0, 1.0], 64);
        blit_sized(cur0 + ncur + k, &c.pixels(32), [1.0, 1.0, 1.0], 32);
    }
    match img.save(path) {
        Ok(()) => println!("wrote {path}: {} unit icons in data order, {} order icons, then the {ncur} cursors at 64 and at 32 px", defs.units.len(), orders.len()),
        Err(e) => eprintln!("{path}: {e}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    longrange::update::cleanup();
    if args.iter().any(|a| a == "--editor") {
        return longrange::editor::run();
    }
    if args.iter().any(|a| a == "--selftest") {
        return selftest();
    }
    if args.iter().any(|a| a == "--combattest") {
        if std::env::var("LR_TEST").as_deref() == Ok("infantry") {
            return infantry_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("fieldworks") {
            return fieldwork_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("mines") {
            return mine_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("binoculars") {
            return binocular_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("air") {
            return air_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("turns") {
            return turn_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("aa") {
            return lead_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("tanks") {
            return tank_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("scavenger") {
            return scavenger_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("ferry") {
            return ferry_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("apc") {
            return apc_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("newunits") {
            return new_unit_tests(&load_defs());
        }
        return combattest();
    }
    if args.iter().any(|a| a == "--nettest") {
        return nettest();
    }
    if let Some(k) = args.iter().position(|a| a == "--replaytest") {
        return replaytest(args.get(k + 1).map_or("", |s| s.as_str()));
    }
    if let Some(k) = args.iter().position(|a| a == "--ground") {
        // Every ground texture side by side, with its measured average colour.
        let out = args.get(k + 1).map_or("ground.png", |s| s.as_str());
        for g in longrange::surface::KINDS {
            let m = view::surface::measured_color(g.id);
            println!("{:<13} table {:.2?}  measured [{:.2}, {:.2}, {:.2}]", g.id, g.color, m[0], m[1], m[2]);
        }
        match view::surface::ground_sheet(std::path::Path::new(out)) {
            Ok(()) => println!("wrote {out}"),
            Err(e) => eprintln!("failed: {e}"),
        }
        return;
    }
    if let Some(k) = args.iter().position(|a| a == "--skies") {
        return longrange::view::sky::preview_sheet(args.get(k + 1).map_or("skies.png", |s| s.as_str()));
    }
    if let Some(k) = args.iter().position(|a| a == "--icons") {
        return icon_sheet(args.get(k + 1).map_or("icons.png", |s| s.as_str()));
    }
    let defs = load_defs();
    let mut name = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "Player".into());
    name.truncate(16);
    let settings = longrange::settings::Settings::load();
    longrange::i18n::set_language(&settings.language);
    if !settings.name.trim().is_empty() {
        name = settings.name.clone();
    }
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        // Fullscreen from the start: switching right after the window opened made DX12's ResizeBuffers fail
        // ("window is in use") and the surface stayed unusable (black screen).
        primary_window: Some(Window {
            title: "Long Range".into(),
            resolution: bevy::window::WindowResolution::new(1280, 720),
            mode: if settings.fullscreen { bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary) } else { bevy::window::WindowMode::Windowed },
            ..default()
        }),
        ..default()
    }).set(longrange::settings::render_plugin(&settings)).set(longrange::settings::log_plugin()))
    // The egui context sits on `view::scale::UiCamera` (always full size), not on the first camera.
    .insert_resource(bevy_egui::EguiGlobalSettings { auto_create_primary_context: false, ..default() })
    .add_plugins(bevy_egui::EguiPlugin::default())
    // Nothing runs in Bevy's fixed timestep (the simulation has its own clock): at the default
    // 64 Hz its empty schedules ran several times a frame when the frame rate dropped late in a game.
    .insert_resource(Time::<bevy::time::Fixed>::from_seconds(1.0))
    .insert_resource(ClearColor(Color::srgb(0.06, 0.07, 0.09)))
    .insert_resource(defs.clone())
    .insert_resource(longrange::settings::StartSettings(settings.clone()))
    .insert_resource(settings)
    .insert_non_send(AppState { screen: Screen::Menu, name, ip: String::new(), message: String::new(), skirmish: args.iter().any(|a| a == "--skirmish" || a == "--bench"), settings_open: false, update: None, base_defs: defs, backdrop: None, menu_defs: None })
    .add_plugins((SimPlugin, view::ViewPlugin))
    .add_systems(Startup, setup)
    .add_systems(PreUpdate, session_update)
    .add_systems(Update, (fullscreen_toggle, longrange::settings::apply_settings).chain())
    .add_systems(Update, dev_screenshot)
    .add_systems(bevy_egui::EguiPrimaryContextPass, (longrange::settings::apply_ui_scale, longrange::theme::apply_theme, menu_ui));
    // `--bench [minutes]`: the benchmark (view/bench.rs). LR_PROFILE=1: frame and tick times in the log.
    let bench = args.iter().position(|a| a == "--bench").map(|k| args.get(k + 1).and_then(|s| s.parse::<f32>().ok()).unwrap_or(25.0));
    if bench.is_some() || std::env::var("LR_PROFILE").is_ok() {
        // GPU time per render pass (timestamp queries). Off on DirectX 12 unless LR_BENCH_GPU=1: an
        // RX 5700 XT lost the device ("GPU device instance has been suspended") with them on.
        let dx12 = app.world().resource::<longrange::settings::Settings>().effective_backend() == "dx12";
        let gpu = match std::env::var("LR_BENCH_GPU").as_deref() {
            Ok("0") => false,
            Ok(_) => true,
            Err(_) => !dx12,
        };
        view::perf::add_profiling(&mut app, gpu);
        app.insert_resource(view::perf::FrameProfile::default()).insert_resource(longrange::sim::systems::SimProfile::default());
    }
    if let Some(minutes) = bench {
        app.insert_resource(Bench::new(minutes)).insert_resource(view::perf::Benching).add_systems(Update, view::bench::bench_system);
    }
    longrange::settings::tolerate_render_errors(&mut app);
    longrange::settings::add_window_icon(&mut app);
    longrange::settings::gl_window_display(&mut app);
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map the host sent, saved here and loaded again, is still the same map: the next game on
    /// it must not store another copy.
    #[test]
    fn kept_map_counts_as_same() {
        let root = asset_root();
        let dir = std::env::temp_dir().join(format!("lr_keep_map_{}", std::process::id()));
        for name in ["duel", "liberec"] {
            let m = MapData::load(&root.join("maps").join(name)).unwrap();
            m.save(&dir).unwrap();
            let back = MapData::load(&dir).unwrap();
            assert!(same_map(&m, &back), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
