//! Lobby state (host and client side), keeping a host's map and preset, and starting a game from a lobby.

use super::*;

pub(crate) const SIZES: [(usize, &str); 3] = [(192, tx!("lobby.size_small")), (256, tx!("lobby.size_medium")), (384, tx!("lobby.size_large"))];

pub(crate) struct Slot {
    pub(crate) kind: u8,
    pub(crate) name: String,
    pub(crate) team: u8,
    pub(crate) faction: u8,
    /// Index into `rules.player_colors`; every slot has its own.
    pub(crate) color: u8,
    /// AI slots: which AI plays it.
    pub(crate) ai: AiKind,
    pub(crate) conn: u32,
    /// Fingerprint of that player's game data (from `Hello`).
    pub(crate) hash: u64,
}

/// Someone in the lobby who only watches the game (`conn` 0: the host).
pub(crate) struct Observer {
    pub(crate) name: String,
    pub(crate) conn: u32,
    pub(crate) hash: u64,
}

/// Most observers a lobby takes.
pub(crate) const MAX_OBSERVERS: usize = 8;

pub(crate) struct HostLobby {
    pub(crate) host: Host,
    pub(crate) slots: Vec<Slot>,
    pub(crate) observers: Vec<Observer>,
    /// 0..SIZES.len() are random maps, the rest index into `maps`.
    pub(crate) map_choice: usize,
    pub(crate) maps: Vec<String>,
    /// Player count for random maps (premade maps bring their own start positions).
    pub(crate) players: usize,
    pub(crate) dirty: bool,
    pub(crate) lan_ip: String,
    /// `MODE_ANNIHILATION` or `MODE_POINTS`.
    pub(crate) mode: u8,
    /// Control points mode: points every team starts with; 0 = the value in the game data.
    pub(crate) cp_start: u32,
    /// Game data: 0 = built-in, k = `presets[k - 1]`.
    pub(crate) preset: usize,
    pub(crate) presets: Vec<String>,
    /// Seed of the random map (re-rolled from the Game options tab).
    pub(crate) seed: u64,
    /// The chosen map, made for the current choice (see `map_key`), and its preview picture.
    pub(crate) map: Option<(MapKey, MapData)>,
    pub(crate) preview: Vec<u8>,
    pub(crate) starts: Vec<(f32, f32)>,
    /// The control points the game will use (0..1 across, see `MapData::control_points`).
    pub(crate) points: Vec<(f32, f32)>,
    pub(crate) tex: Option<egui::TextureHandle>,
    /// Thumbnails of the premade maps for the Map tab (made one per frame).
    pub(crate) thumbs: Vec<Option<egui::TextureHandle>>,
    /// Right-hand tab: 0 = game options, 1 = map.
    pub(crate) tab: u8,
    /// The map's neutral and hostile buildings are known from the start.
    pub(crate) reveal_props: bool,
    /// Infantry capture enemy buildings other than factories (`Game.infantry_capture`).
    pub(crate) infantry_capture: bool,
    /// Infantry dig trenches under themselves (`Game.dig_in`, on by default; no lobby checkbox).
    pub(crate) dig_in: bool,
    /// Every player gets the game speed slider (`Game.speed_control`, off by default).
    pub(crate) speed_control: bool,
    /// Everyone sees every player's mass and energy income in the player list (`Game.eco_public`).
    pub(crate) eco_public: bool,
    /// Wrecks and ruins block land units' paths (`Game.rubble_blocks`); set from the data
    /// (`rules.rubble_blocks_paths`) whenever the game data changes.
    pub(crate) rubble_blocks: bool,
    /// The old behaviour: repairs go on while a unit is under fire (`Game.repair_under_fire`, off by default).
    pub(crate) repair_under_fire: bool,
    /// Weather: k = `rules.weather[k]`, the length of the list = random (`Game.weather`).
    pub(crate) weather: usize,
    /// Start positions of each premade map.
    pub(crate) counts: Vec<usize>,
    /// Ground of random maps: 0 = picked by the seed, k = `surface::BIOMES[k - 1]`.
    pub(crate) biome: usize,
    /// The map picture each connection was sent last (its hash), so it is sent only when it changes.
    pub(crate) sent_preview: Vec<(u32, u64)>,
}

/// What a lobby's map depends on: (choice, players, seed, data hash, biome).
pub(crate) type MapKey = (usize, usize, u64, u64, usize);
pub(crate) const PREVIEW: usize = 256;

impl HostLobby {
    pub(crate) fn mode_label(&self) -> &'static str {
        if self.mode == MODE_POINTS {
            tr!("lobby.mode_points")
        } else {
            tr!("lobby.mode_annihilation")
        }
    }
    /// Starting points of a control points game: the lobby's choice or the game data's value.
    pub(crate) fn cp_points(&self, defs: &Defs) -> f32 {
        if self.cp_start == 0 { defs.rules.cp_start_points } else { self.cp_start as f32 }
    }
    pub(crate) fn weather_label(&self, defs: &Defs) -> String {
        match defs.rules.weather.get(self.weather) {
            Some(w) => longrange::i18n::weather_name(w).to_string(),
            None => tr!("lobby.weather_random").to_string(),
        }
    }
    /// The weather the game is played in (a random choice is made at the start).
    pub(crate) fn weather_index(&self, defs: &Defs) -> u8 {
        let n = defs.rules.weather.len().max(1);
        if self.weather < n {
            return self.weather as u8;
        }
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        ((t ^ self.seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 33) as u8 % n as u8
    }
    pub(crate) fn preset_label(&self) -> String {
        match self.preset {
            0 => tr!("lobby.built_in").to_string(),
            k => self.presets.get(k - 1).cloned().unwrap_or_default(),
        }
    }
    pub(crate) fn map_label(&self) -> String {
        match SIZES.get(self.map_choice) {
            Some((n, name)) => tr!("lobby.random_size", tr(name), *n as f32 * CELL, *n as f32 * CELL),
            None => self.maps.get(self.map_choice - SIZES.len()).map(|m| longrange::data::split_map(m).0.to_string()).unwrap_or_default(),
        }
    }
    /// Number of start positions of the chosen map.
    pub(crate) fn start_count(&self) -> usize {
        match SIZES.get(self.map_choice) {
            Some(_) => self.players,
            None => self.counts.get(self.map_choice - SIZES.len()).copied().unwrap_or(0),
        }
        .clamp(2, MAX_PLAYERS)
    }
    /// Makes the slot list match the map: one slot per start position. Players whose slot is
    /// removed become observers.
    pub(crate) fn resize_slots(&mut self, faction: u8) {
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
    pub(crate) fn map_key(&self, defs: &Defs) -> MapKey {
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
    pub(crate) fn ensure_map(&mut self, defs: &Defs) -> Result<(), String> {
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
    pub(crate) fn options_text(&self, defs: &Defs) -> String {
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
    pub(crate) fn set_color(&mut self, k: usize, c: u8) {
        if let Some(j) = self.slots.iter().position(|s| s.color == c) {
            self.slots[j].color = self.slots[k].color;
        }
        self.slots[k].color = c;
        self.dirty = true;
    }
    /// Moves that connection's player (`conn` 0: the host), or an observer, into the open slot `to`.
    pub(crate) fn take_slot(&mut self, conn: u32, to: usize) -> bool {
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
    pub(crate) fn slot_of(&self, conn: u32) -> Option<usize> {
        self.slots.iter().position(|s| s.kind == 2 && s.conn == conn)
    }
    /// Moves that connection's player (`conn` 0: the host) to the observers, or from them to the
    /// first open slot. Returns false when that is not possible.
    pub(crate) fn observe(&mut self, conn: u32, watch: bool, faction: u8) -> bool {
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
    pub(crate) fn info(&self, conn: u32, defs: &Defs) -> LobbyInfo {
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
    pub(crate) fn map_file(&self) -> String {
        self.map_choice.checked_sub(SIZES.len()).and_then(|k| self.maps.get(k)).cloned().unwrap_or_default()
    }
    /// The chosen data preset; empty for the built-in data.
    pub(crate) fn preset_name(&self) -> String {
        self.preset.checked_sub(1).and_then(|k| self.presets.get(k)).cloned().unwrap_or_default()
    }
    /// What the game browser shows of this lobby.
    pub(crate) fn ad(&self, defs: &Defs) -> GameAd {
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

pub(crate) struct ClientLobby {
    pub(crate) client: Client,
    pub(crate) info: Option<LobbyInfo>,
    pub(crate) pending: Option<(MapData, u8)>,
    /// The map preview the host sent (keyed by a checksum of its pixels).
    pub(crate) tex: Option<(u64, egui::TextureHandle)>,
    /// Whether the host's premade map (folder name) is on this computer.
    pub(crate) have_map: Option<(String, bool)>,
}

/// Two maps are the same map (a saved copy may differ from the original by rounding).
pub(crate) fn same_map(a: &MapData, b: &MapData) -> bool {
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
pub(crate) fn keep_map(map: &MapData, file: &str) -> Result<String, String> {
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
pub(crate) fn keep_preset(pack: &DataPack) -> Result<Option<String>, String> {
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
pub(crate) fn keep_downloads(map: Option<(MapData, String)>, pack: Option<DataPack>) {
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

pub(crate) fn local_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.168.255.255:9")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "unknown".into())
}

pub(crate) fn new_lobby(name: &str, defs: &Defs) -> Result<HostLobby, String> {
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
pub(crate) fn env_weather(defs: &Defs) -> Option<u8> {
    let id = std::env::var("LR_WEATHER").ok()?;
    let k = defs.rules.weather.iter().position(|w| w.id == id);
    if k.is_none() {
        eprintln!("LR_WEATHER: no weather '{id}' (have: {})", defs.rules.weather.iter().map(|w| w.id.as_str()).collect::<Vec<_>>().join(", "));
    }
    k.map(|k| k as u8)
}

pub(crate) fn start_game(world: &mut World, mut l: HostLobby) -> Result<Session, String> {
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
        // The AIs cannot play an experimental faction (Insurgence): they take the first other one.
        let faction = {
            let defs = world.resource::<Defs>();
            if s.kind == 3 && s.ai.insurgent() {
                // The Insurgence AIs play only that faction.
                defs.factions.iter().position(|f| f.id == "insurgence").unwrap_or(s.faction as usize) as u8
            } else if s.kind == 3 && defs.factions.get(s.faction as usize).is_some_and(|f| f.experimental) {
                defs.playable_factions().into_iter().find(|f| !defs.factions[*f].experimental).unwrap_or(s.faction as usize) as u8
            } else {
                s.faction
            }
        };
        setup.push(PlayerSetup { name, team: s.team, is_ai: s.kind == 3, slot: k, color: s.color, faction });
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
