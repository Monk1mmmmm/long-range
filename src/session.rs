//! The running game: host, client and replay roles, the simulation thread, recording, and the per-frame session loop.

use super::*;

pub(crate) enum Role {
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
pub(crate) struct ReplayRun {
    /// The replay's first and last tick, and where it first differed from the recording.
    pub(crate) first: u32,
    pub(crate) end: u32,
    pub(crate) desync: Option<u32>,
    pub(crate) speed: f32,
    pub(crate) paused: bool,
    /// Jumping to this tick.
    pub(crate) seek: Option<u32>,
    pub(crate) run: Option<SimRun>,
    /// Frame time that passed while the simulation thread was busy.
    pub(crate) idle: f32,
}

/// A host that sends nothing for this long (turns arrive ten times a second, pongs every
/// second even while paused) is taken for gone.
pub(crate) const HOST_SILENT_SECS: f32 = 10.0;
/// A client that sends nothing for this long (it pings every second) is taken for gone: a
/// connection that died without a word (cable, Wi-Fi, VPN) never reports an error to the reader.
pub(crate) const CLIENT_SILENT_SECS: f32 = 20.0;
/// How long the player taking over as host waits for the others to reconnect.
pub(crate) const REJOIN_WAIT_SECS: f32 = 20.0;
/// How long a host waits for a player whose connection broke (the game pauses meanwhile; any
/// player may resume it without them). Then that player resigns.
pub(crate) const DROP_WAIT_SECS: f32 = 180.0;
/// How long a client whose connection to the host broke tries to reach that host again before
/// it takes the host for gone (host migration). A host that refuses the connection (its game has
/// ended) or says it quits (`S2C::Leaving`) is given up on at once.
pub(crate) const RECONNECT_SECS: u64 = 45;

/// **Dropped players** (host side): a player whose connection breaks does not resign. The game
/// pauses (`pause`), every machine shows who it waits for (`S2C::Away`), and that player can
/// come back for `DROP_WAIT_SECS`: their client reconnects by itself (`C2S::Rejoin`, `RECONNECT_SECS`),
/// or after a crash or restart they join again from the game browser under the same name
/// (`C2S::Hello`, answered with `S2C::Start` and the current state). Any player may resume the
/// game meanwhile and play on without them; the wait still runs out. A player who quits on
/// purpose sends `C2S::Leave` and resigns at once; a host that quits sends `S2C::Leaving`, so
/// the others take over at once instead of trying to reconnect.
#[derive(Default)]
pub(crate) struct Away {
    /// Players and the seconds left to come back.
    pub(crate) list: Vec<(u8, f32)>,
    /// The game was paused because of them (not by a player): it resumes once nobody is away.
    pub(crate) pause: bool,
}

/// A connection being made again (`Role::Client`): to player `to` (the host, or the player
/// taking over), `back`: to the host this client lost (not one that took over).
pub(crate) struct Rejoin {
    pub(crate) to: u8,
    pub(crate) rx: std::sync::mpsc::Receiver<Result<Client, String>>,
    pub(crate) back: bool,
}

/// The line shown while players are away: their names and the seconds left of the shortest wait.
pub(crate) fn away_note(game: &Game, away: &[(u8, f32)]) -> Option<String> {
    if away.is_empty() {
        return None;
    }
    let names: Vec<String> = away.iter().map(|&(p, _)| game.players.get(p as usize).map_or(tr!("connection.player_fallback", p), |pl| pl.name.clone())).collect();
    let left = away.iter().map(|a| a.1).fold(f32::MAX, f32::min).max(0.0);
    Some(tr!("connection.waiting_for", names.join(", "), left.ceil()))
}

pub(crate) fn send_all(host: &Host, remote: &[(u32, u8)], m: &S2C) {
    for (conn, _) in remote {
        host.send_msg(*conn, m);
    }
}

/// Tells every client (and the game browser) who is away.
pub(crate) fn send_away(host: &Host, remote: &[(u32, u8)], away: &Away) {
    send_all(host, remote, &S2C::Away(away.list.iter().map(|&(p, t)| (p, t.max(0.0).ceil() as u16)).collect()));
    host.set_away(away.list.len() as u8);
}

/// The map a player joining a game in progress starts from: the one the game began on (the
/// state carries the changes to the ground).
pub(crate) fn start_map(world: &World) -> MapData {
    let mut map = world.resource::<MapData>().clone();
    map.heights = world.resource::<Ground>().base.clone();
    map
}

/// Our game data for a player whose own differs, with the model and picture files the standard
/// game does not have.
pub(crate) fn data_for_others(defs: &Defs) -> DataPack {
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
pub(crate) fn take_over(world: &mut World, sim: &mut ClientSim, me: u8, name: &str) -> Result<Role, String> {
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
pub(crate) fn send_peers(host: &Host, remote: &[(u32, u8)], me: u8, ai_reclaim: bool) {
    // Observers never take over: they are not in the list (they still get it).
    let peers: Vec<(u8, Option<std::net::IpAddr>)> = remote.iter().filter(|r| r.1 != OBSERVER).map(|&(conn, p)| (p, host.peer_ip(conn))).collect();
    for (conn, _) in remote {
        host.send_msg(*conn, &S2C::Peers { host: me, peers: peers.clone(), ai_reclaim });
    }
}

/// A player (re)joins the game in progress on connection `id`: they get the full state, the
/// pause, the game speed and who is away. (`S2C::Start` comes first for one who joins anew.)
#[allow(clippy::too_many_arguments)]
pub(crate) fn welcome(world: &mut World, host: &Host, remote: &mut Vec<(u32, u8)>, quiet: &mut Vec<(u32, f32)>, paused: Option<u8>, speed: f32, id: u32, player: u8) {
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
pub(crate) fn sim_thread(world: &mut World) -> Option<SimRun> {
    if !world.contains_resource::<ViewState>() || world.contains_resource::<Bench>() || std::env::var("LR_SIMTHREAD").is_ok_and(|v| v == "0") {
        return None;
    }
    Some(SimRun::new(fork_world(world)))
}

/// What a batch of ticks on the simulation thread left behind (a resource of the simulation world
/// until the session collects it): the host's scheduler, each tick's turn with the replay's state
/// fingerprint when one is due, and the ticks it had no time for.
#[derive(Resource)]
pub(crate) struct Ran {
    pub(crate) sim: HostSim,
    pub(crate) turns: Vec<(S2C, Option<(u64, replay::StatsSheet)>)>,
    pub(crate) left: u32,
}

/// Most wall time a batch of ticks on the simulation thread runs for before the view gets the state
/// (at a high game speed; at normal speed a batch is the one tick due).
pub(crate) const BATCH_SECS: f32 = 0.05;

/// Runs up to `n` host ticks on `w`, the first with `cmds`, until `stop` says to stop.
pub(crate) fn host_ticks(w: &mut World, sim: &mut HostSim, cmds: Vec<(u8, Command)>, n: u32, hashing: bool, rec: bool, mut stop: impl FnMut(&mut World) -> bool) -> (Vec<(S2C, Option<(u64, replay::StatsSheet)>)>, u32) {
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
pub(crate) fn deliver(host: &Host, remote: &[(u32, u8)], rec: Option<&mut Recorder>, turn: &S2C, hash: Option<(u64, replay::StatsSheet)>) {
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

pub(crate) struct Session {
    pub(crate) role: Role,
    pub(crate) acc: f32,
    /// Host: the game is paused, by that player.
    pub(crate) paused: Option<u8>,
    /// Host: commands (with their player) that came in while no tick was due; the next tick takes them.
    pub(crate) held: Vec<(u8, Command)>,
    /// Host: the game speed last sent to the clients (lobby option "speed slider").
    pub(crate) speed_sent: f32,
    /// The replay being recorded (`Settings::save_replays`).
    pub(crate) rec: Option<Recorder>,
}

/// Starts recording a game that begins with `map` and `state`, as player `me` sees it
/// (none when replays are switched off in the settings, or `LR_NOREPLAY` is set).
pub(crate) fn start_recording(world: &World, map: &MapData, state: &Snapshot, me: u8) -> Option<Recorder> {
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
pub(crate) fn start_replay(world: &mut World, path: &std::path::Path, base: &Defs) -> Result<Session, String> {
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

/// Most wall time a batch of a replay's jump runs for on the simulation thread.
pub(crate) const SEEK_BATCH_SECS: f32 = 0.25;

/// What a batch of replay ticks on the simulation thread left behind: how many ticks it played.
#[derive(Resource)]
pub(crate) struct Played(pub(crate) u32);

/// Plays the replay on `w` (its `Playback` resource): to tick `seek` (quietly, going back to a kept
/// state first when it lies behind), otherwise up to `n` ticks; before each tick `stop` may end it.
/// Returns the ticks played.
pub(crate) fn replay_ticks(w: &mut World, seek: Option<u32>, n: u32, stop: impl Fn() -> bool) -> u32 {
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
pub(crate) fn replay_update(world: &mut World, r: &mut ReplayRun, acc: &mut f32, toggle: bool, busy: bool) {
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

pub(crate) fn leave_game(world: &mut World) {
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
pub(crate) fn bench_ff_report(world: &mut World) {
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

pub(crate) fn session_update(world: &mut World) {
    let t0 = std::time::Instant::now();
    session_frame(world);
    if let Some(mut p) = world.get_resource_mut::<view::perf::FrameProfile>() {
        p.add(view::perf::SESSION, t0.elapsed());
    }
}

pub(crate) fn session_frame(world: &mut World) {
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
