//! Headless tests of the game executable: `--selftest`, `--combattest` (and the `*_tests` it runs),
//! `--nettest`, `--replaytest`. Moved out of `main.rs`; they use its helpers (`headless`, `load_defs`,
//! `client_ai`...) through `super`.

use super::*;

pub(super) fn selftest() {
    let defs = load_defs();
    println!("loaded {} unit definitions in {} factions", defs.units.len(), defs.factions.len());
    let mut app = headless(defs.clone());
    // LR_PLAYERS=10 runs the self-test with that many AIs (2-10).
    let n = std::env::var("LR_PLAYERS").ok().and_then(|s| s.parse::<usize>().ok()).unwrap_or(4).clamp(2, MAX_PLAYERS);
    // LR_SEED=n plays another map and AI seed (to tell an effect from the luck of one game).
    let seed = std::env::var("LR_SEED").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    // LR_MAP=<name> plays a premade map instead (one AI per start position).
    let (map, n) = match std::env::var("LR_MAP") {
        Ok(name) => {
            let map = longrange::data::load_map(&name).unwrap_or_else(|e| panic!("map {name}: {e}"));
            let k = map.starts.len().clamp(2, MAX_PLAYERS);
            (map, k)
        }
        Err(_) => {
            let mut map = MapData::generate(if n > 4 { 256 } else { 192 }, 12345 + seed, n);
            // LR_MOAT=1 digs water around the second start: nobody reaches the other by land.
            if std::env::var("LR_MOAT").is_ok() {
                let (c, water, side) = (map.starts[1], map.water, map.vx());
                for k in 0..map.heights.len() {
                    let d = v2((k % side) as f32 * CELL, (k / side) as f32 * CELL).dist(c);
                    if d > 46.0 && d < 56.0 {
                        map.heights[k] = water - 3.0;
                    }
                }
                map.deposits.retain(|d| d.dist(c) <= 44.0 || d.dist(c) >= 58.0);
                map.rebuild_blocked();
            }
            map.scatter_features(&defs.rules.features, 12345 + seed, 1.0);
            (map, n)
        }
    };
    println!("map: {} ({}x{} cells), {} trees and rocks, {} props", map.name, map.nx, map.ny, map.features.len(), map.props.len());
    let faction = defs.playable_factions()[0] as u8;
    // LR_AI=turtle,adaptive,simple,... picks the AI of every player in turn (default: one of each type).
    let kinds: Vec<AiKind> = std::env::var("LR_AI").ok().map(|s| s.split(',').filter_map(AiKind::parse).collect()).filter(|v: &Vec<AiKind>| !v.is_empty()).unwrap_or(AI_KINDS.to_vec());
    let kind = |i: usize| kinds[i % kinds.len()];
    // LR_TEAMS=2 puts the players into that many teams (player i in team i % n).
    let teams = std::env::var("LR_TEAMS").ok().and_then(|s| s.parse::<usize>().ok()).unwrap_or(n).clamp(2, n);
    // The Insurgence AIs play the Insurgence, everyone else the first playable faction.
    let insurgence = defs.factions.iter().position(|f| f.id == "insurgence").map(|f| f as u8);
    let setup: Vec<PlayerSetup> = (0..n).map(|i| PlayerSetup { name: format!("AI {i} {}", kind(i).name()), team: (i % teams) as u8, is_ai: true, slot: i, color: i as u8, faction: if kind(i).insurgent() { insurgence.unwrap_or(faction) } else { faction } }).collect();
    let world = app.world_mut();
    setup_game(world, map, &setup);
    for i in 0..n {
        world.resource_mut::<Game>().players[i].ai_kind = kind(i).id();
    }
    // LR_POINTS=n plays control points mode with that many starting points.
    if let Some(points) = std::env::var("LR_POINTS").ok().and_then(|s| s.parse::<f32>().ok()) {
        enable_control_points(world, points);
    }
    // The lobby options "infantry capture buildings" (on by default, LR_INFCAP=0: off) and
    // "rubble blocks paths" (from the data, LR_RUBBLE=0/1 overrides).
    world.resource_mut::<Game>().infantry_capture = std::env::var("LR_INFCAP").as_deref() != Ok("0");
    // "Infantry dig in" is on by default (no lobby checkbox; LR_DIGIN=0 switches it off).
    world.resource_mut::<Game>().dig_in = std::env::var("LR_DIGIN").as_deref() != Ok("0");
    let rubble = std::env::var("LR_RUBBLE").map_or(world.resource::<Defs>().rules.rubble_blocks_paths, |v| v != "0");
    world.resource_mut::<Game>().rubble_blocks = rubble;
    // LR_WEATHER=rain (an id of `rules.weather`).
    if let Some(w) = env_weather(world.resource::<Defs>()) {
        world.resource_mut::<Game>().weather = w;
    }
    world.insert_resource(Ais((0..n).map(|i| Ai::with_kind(i as u8, 99 + seed, kind(i))).collect()));
    // LR_PROFILE=1 prints how long each tick system took at the end.
    if std::env::var("LR_PROFILE").is_ok() {
        world.insert_resource(longrange::sim::systems::SimProfile::default());
    }
    let t0 = std::time::Instant::now();
    let mut whole = longrange::sim::systems::SimProfile::default();
    let mut alive = vec![true; n];
    // LR_EVERY=600 prints the report every that many ticks (default 3000: every five minutes).
    let every = std::env::var("LR_EVERY").ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(3000).max(1);
    // Clutter: ground units with a dozen others (any side) within 8, sampled every 10 s; a jam of armies
    // on a bridge or in a town shows here (report `crowded`: mean since the last report, and the worst sample).
    let (mut crowd_sum, mut crowd_n, mut crowd_max) = (0u64, 0u64, 0u32);
    let (mut crowd_all, mut crowd_all_n) = (0u64, 0u64);
    for t in 0..36000u32 {
        world.run_schedule(SimTick);
        if t % 100 == 0 {
            let census = world.resource::<Census>();
            let mut grid: std::collections::BTreeMap<(i32, i32), Vec<V2>> = Default::default();
            let ground: Vec<V2> = census.list.iter().filter(|c| !c.structure && !c.air && !c.hosted && c.hp > 0.0).map(|c| c.pos).collect();
            for q in &ground {
                grid.entry(((q.x / 8.0).floor() as i32, (q.y / 8.0).floor() as i32)).or_default().push(*q);
            }
            let mut crowded = 0u32;
            for q in &ground {
                let (gx, gy) = ((q.x / 8.0).floor() as i32, (q.y / 8.0).floor() as i32);
                let mut k = 0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if let Some(v) = grid.get(&(gx + dx, gy + dy)) {
                            k += v.iter().filter(|o| o.dist(*q) < 8.0).count();
                        }
                    }
                }
                crowded += (k > 12) as u32;
            }
            crowd_sum += crowded as u64;
            crowd_n += 1;
            crowd_all += crowded as u64;
            crowd_all_n += 1;
            crowd_max = crowd_max.max(crowded);
        }
        let game = world.resource::<Game>().clone();
        for (k, p) in game.players.iter().enumerate() {
            if !p.alive && alive[k] {
                alive[k] = false;
                println!("   -- {} is out after {}s", p.name, t / 10);
            }
        }
        if t % every == 0 || game.winner.is_some() {
            let snap = make_snapshot(world);
            let bytes = bincode::serialize(&snap).map(|b| b.len()).unwrap_or(0);
            println!("t={:5}s units={} projectiles={} wrecks={} features touched={} fallen={} state={}B hash={:016x} wall={:?} crowded {} (max {}, game {})", t / 10, snap.units.len(), snap.projectiles.len(), snap.wrecks.len(), snap.features.len(), snap.fallen.len(), bytes, state_hash(&snap), t0.elapsed(), crowd_sum / crowd_n.max(1), crowd_max, crowd_all / crowd_all_n.max(1));
            (crowd_sum, crowd_n, crowd_max) = (0, 0, 0);
            // With LR_PROFILE=1: what the ticks since the last report cost (the lag late in a game).
            if let Some(mut p) = world.get_resource_mut::<longrange::sim::systems::SimProfile>() {
                if p.ticks > 0 {
                    println!("   profile {}", p.short(6));
                    let part = std::mem::take(&mut *p);
                    whole.add(&part);
                }
            }
            for (k, p) in game.players.iter().enumerate() {
                let mine: Vec<&UnitSnap> = snap.units.iter().filter(|u| u.unit.owner as usize == k).collect();
                let top = mine.iter().map(|u| defs.get(u.unit.def).tier).max().unwrap_or(0);
                let army: f32 = mine.iter().map(|u| defs.get(u.unit.def)).filter(|d| !d.is_structure() && d.armed() && d.build.is_none()).map(|d| d.cost.mass).sum();
                let strategy = world.resource::<Ais>().0.iter().find(|a| a.player as usize == k).map_or(String::new(), |a| format!("\n        {}", a.debug()));
                let com = mine.iter().find(|u| defs.factions[p.faction as usize].commander == Some(u.unit.def)).map_or(String::new(), |u| format!(" commander hp {:.0} at {:.0} from start", u.health.0, u.body.pos.dist(p.start)));
                // LR_COMP=1 lists what every player has.
                if std::env::var("LR_COMP").is_ok() {
                    let mut n: std::collections::BTreeMap<&str, u32> = Default::default();
                    for u in &mine {
                        *n.entry(defs.get(u.unit.def).id.as_str()).or_default() += 1;
                    }
                    println!("        {}", n.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "));
                }
                println!("   {} alive={} mass {:.0}/{:.0} +{:.1} -{:.1}  energy {:.0}/{:.0} +{:.0} -{:.0}  units={} army={:.0} top tier={}{}{}", p.name, p.alive, p.mass, p.max_mass, p.income_m, p.spend_m, p.energy, p.max_energy, p.income_e, p.spend_e, mine.len(), army, top, com, strategy);
            }
        }
        if game.winner.is_some() || t == 35999 {
            println!("winner: team {:?} after {}s", game.winner, t / 10);
            // Post-game statistics (`Game.stats`), what the stats window shows.
            for (k, p) in game.players.iter().enumerate() {
                let tl = game.stats.total.get(k).copied().unwrap_or_default();
                let (mut b, mut kl, mut l) = (0, 0, 0);
                let (mut km, mut lm) = (0.0f32, 0.0f32);
                for ((_, def), c) in game.stats.units.range((k as u8, 0)..=(k as u8, longrange::data::DefId::MAX)) {
                    (b, kl, l) = (b + c.built, kl + c.killed, l + c.lost);
                    km += c.killed as f32 * defs.get(*def).cost.mass;
                    lm += c.lost as f32 * defs.get(*def).cost.mass;
                }
                println!("   exchange {}: killed {km:.0} mass, lost {lm:.0} mass", p.name);
                println!("   stats {}: mass in {:.0} reclaimed {:.0} spent {:.0} wasted {:.0} | energy in {:.0} reclaimed {:.0} spent {:.0} wasted {:.0} | built {b} killed {kl} lost {l} | {} graph points", p.name, tl.mass_in, tl.mass_reclaimed, tl.mass_spent, tl.mass_wasted, tl.energy_in, tl.energy_reclaimed, tl.energy_spent, tl.energy_wasted, game.stats.series.get(k).map_or(0, |s| s.len()));
            }
            break;
        }
    }
    if let Some(p) = world.get_resource::<longrange::sim::systems::SimProfile>() {
        whole.add(p);
        print!("{}", whole.report());
    }
}

/// Scripted duels and manoeuvres that print what happened: accuracy, misses, reverse driving,
/// radar shadowing and the assisted-upgrade regression.
pub(super) fn combattest() {
    let defs = load_defs();
    let faction = defs.playable_factions()[0] as u8;
    let run = |title: &str, n: usize, place: &dyn Fn(&mut World, &MapData), ticks: u32, report: &dyn Fn(&mut World, u32)| {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(n, 4242, 2);
        // A flat test range.
        for h in map.heights.iter_mut() {
            *h = 2.0;
        }
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        let world = app.world_mut();
        setup_game(world, map.clone(), &setup);
        place(world, &map);
        world.flush();
        println!("== {title}");
        for t in 0..ticks {
            world.run_schedule(SimTick);
            report(world, t);
        }
    };
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let defs = world.resource::<Defs>().clone();
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, &defs, &mut game, map, defs.id(name).expect("unit"), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        id
    };
    let hp_of = |world: &mut World, owner: u8| -> (usize, f32) {
        let mut q = world.query::<(&Unit, &Health)>();
        let v: Vec<f32> = q.iter(world).filter(|(u, _)| u.owner == owner && u.def != 0).map(|(_, h)| h.0).collect();
        (v.len(), v.iter().sum())
    };
    // 1. Tank duel against stationary and moving targets.
    for moving in [false, true] {
        run(
            if moving { "5 Crony vs 5 Overtakers driving across at range 50" } else { "5 Crony vs 5 parked Overtakers at range 50" },
            128,
            &|world, map| {
                let mut ids = vec![];
                for k in 0..5 {
                    spawn(world, map, "crony", 0, v2(100.0, 100.0 + k as f32 * 3.0), 0.0);
                    ids.push(spawn(world, map, "overtaker", 1, v2(150.0, 100.0 + k as f32 * 3.0), 3.14));
                }
                // Tanks see 30-35 but shoot 45-60: without spotters nobody fires.
                spawn(world, map, "radar_car", 0, v2(96.0, 106.0), 0.0);
                spawn(world, map, "radar_car", 1, v2(154.0, 106.0), 0.0);
                for p in world.resource_mut::<Game>().players.iter_mut() {
                    p.energy = 4000.0;
                    p.max_energy = 4000.0;
                }
                if moving {
                    let orders = vec![Order::Patrol(v2(150.0, 60.0))];
                    world.resource_mut::<CommandQueue>().0.push((1, Command::Orders { ids, orders, queue: false }));
                }
            },
            300,
            &|world, t| {
                if t % 100 == 99 {
                    let shells = world.query::<&Projectile>().iter(world).count();
                    let fired = world.resource::<Game>().next_id;
                    println!("   t={}s  team 0 (units, hp) {:?}  team 1 {:?}  shells in flight {}  ids used {}", (t + 1) / 10, hp_of(world, 0), hp_of(world, 1), shells, fired);
                }
            },
        );
    }
    // 2. Reverse driving: a short hop backwards should not turn the hull around.
    run(
        "Crony ordered 6 units straight back, then 80 units back",
        128,
        &|world, map| {
            let a = spawn(world, map, "crony", 0, v2(100.0, 100.0), 0.0);
            let b = spawn(world, map, "crony", 0, v2(100.0, 140.0), 0.0);
            let q = &mut world.resource_mut::<CommandQueue>().0;
            q.push((0, Command::Orders { ids: vec![a], orders: vec![Order::Move(v2(94.0, 100.0))], queue: false }));
            q.push((0, Command::Orders { ids: vec![b], orders: vec![Order::Move(v2(20.0, 140.0))], queue: false }));
        },
        120,
        &|world, t| {
            if t == 20 || t == 119 {
                let mut q = world.query::<(&Unit, &Body, &Mover)>();
                for (u, b, m) in q.iter(world).filter(|(u, ..)| u.def != 0) {
                    println!("   t={:.0}s unit {} at ({:.1},{:.1}) heading {:.0} deg reversing={} speed {:.2}", (t + 1) as f32 / 10.0, u.id, b.pos.x, b.pos.y, b.yaw.to_degrees(), m.reversing, m.speed);
                }
            }
        },
    );
    // 3. Assisted pump upgrade must happen exactly once.
    run(
        "Pump upgrade assisted by 3 engineers",
        128,
        &|world, map| {
            let dep = map.deposits[0];
            let pump = spawn(world, map, "pump", 0, dep, 0.0);
            let mut eng = vec![];
            for k in 0..3 {
                eng.push(spawn(world, map, "engineer", 0, dep + v2(3.0, k as f32 * 1.5 - 1.5), 0.0));
            }
            for p in world.resource_mut::<Game>().players.iter_mut() {
                p.mass = 100000.0;
                p.energy = 1000000.0;
                p.max_mass = 100000.0;
            }
            let q = &mut world.resource_mut::<CommandQueue>().0;
            q.push((0, Command::Upgrade { ids: vec![pump] }));
            q.push((0, Command::Orders { ids: eng, orders: vec![Order::Assist(pump)], queue: false }));
        },
        900,
        &|world, t| {
            for p in world.resource_mut::<Game>().players.iter_mut() {
                p.mass = 5000.0;
                p.energy = 50000.0;
            }
            if t % 150 == 149 {
                let defs = world.resource::<Defs>().clone();
                let mut q = world.query::<(&Unit, Option<&Upgrading>)>();
                for (u, up) in q.iter(world).filter(|(u, _)| defs.get(u.def).needs_deposit) {
                    println!("   t={}s pump is '{}' upgrading={:?}", (t + 1) / 10, defs.get(u.def).id, up.map(|x| (x.0 * 100.0).round()));
                }
            }
        },
    );
    // 3b. Engineering station, area reclaim and ground fire.
    run(
        "Station finishes a nearby site; engineer reclaims an area; mortar shells the ground",
        128,
        &|world, map| {
            let defs = world.resource::<Defs>().clone();
            spawn(world, map, "eng_station", 0, v2(101.0, 101.0), 0.0);
            let mut game = world.resource::<Game>().clone();
            {
                let mut commands = world.commands();
                spawn_unit(&mut commands, &defs, &mut game, map, defs.id("windmill").unwrap(), 0, v2(107.0, 101.0), 0.0, false, 0);
                for k in 0..4 {
                    let id = game.alloc();
                    commands.spawn(Wreck { id, def: defs.id("crony").unwrap(), mass: 300.0, pos: v2(140.0 + k as f32 * 3.0, 140.0), y: 2.0, yaw: 0.0, ..Default::default() });
                }
            }
            world.insert_resource(game);
            let eng = spawn(world, map, "engineer", 0, v2(130.0, 140.0), 0.0);
            let pike = spawn(world, map, "pike", 0, v2(100.0, 180.0), 0.0);
            for p in world.resource_mut::<Game>().players.iter_mut() {
                p.mass = 0.0;
            }
            let q = &mut world.resource_mut::<CommandQueue>().0;
            q.push((0, Command::Orders { ids: vec![eng], orders: vec![Order::ReclaimArea { pos: v2(145.0, 140.0), radius: 12.0 }], queue: false }));
            q.push((0, Command::Orders { ids: vec![pike], orders: vec![Order::AttackGround { pos: v2(170.0, 180.0), radius: 6.0 }], queue: false }));
        },
        900,
        &|world, t| {
            if t % 300 == 299 {
                let defs = world.resource::<Defs>().clone();
                let wrecks = world.query::<&Wreck>().iter(world).count();
                let shells = world.query::<&Projectile>().iter(world).count();
                let mut q = world.query::<(&Unit, Option<&UnderConstruction>)>();
                let mill = q.iter(world).find(|(u, _)| defs.get(u.def).id == "windmill").map(|(_, uc)| uc.map(|x| (x.0 * 100.0).round()));
                let blasts = world.resource::<FxLog>().pending.iter().filter(|f| f.kind == FX_BLAST).count();
                let mass = world.resource::<Game>().players[0].mass;
                println!("   t={}s windmill under construction: {:?}  wrecks left {}  mass {:.0}  shells in flight {}  impacts so far {}", (t + 1) / 10, mill, wrecks, mass, shells, blasts);
            }
        },
    );
    // 3c. Energy stall: upkeep above income and an empty bank must not lock construction up.
    run(
        "Energy stall: 8 pumps (upkeep 32) on +20 income, empty bank, commander builds a windmill; then pumps paused",
        128,
        &|world, map| {
            let defs = world.resource::<Defs>().clone();
            for k in 0..8 {
                spawn(world, map, "pump", 0, map.deposits[k], 0.0);
            }
            for p in world.resource_mut::<Game>().players.iter_mut() {
                p.energy = 0.0;
            }
            let mut q = world.query::<(&Unit, &Body)>();
            let (com, at) = q.iter(world).find(|(u, _)| u.owner == 0 && Some(u.def) == defs.factions[defs.playable_factions()[0]].commander).map(|(u, b)| (u.id, b.pos)).unwrap();
            let site = longrange::sim::snap(&defs, map, defs.id("windmill").unwrap(), at + v2(6.0, 9.0));
            world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![com], orders: vec![Order::Build { def: defs.id("windmill").unwrap(), pos: site }], queue: false }));
        },
        1200,
        &|world, t| {
            let defs = world.resource::<Defs>().clone();
            if t == 800 {
                let mut q = world.query::<&Unit>();
                let pumps: Vec<u32> = q.iter(world).filter(|u| defs.get(u.def).needs_deposit).map(|u| u.id).collect();
                world.resource_mut::<CommandQueue>().0.push((0, Command::Pause { ids: pumps, on: true }));
            }
            if t % 200 == 199 {
                let mut q = world.query::<(&Unit, Option<&UnderConstruction>)>();
                let mill = q.iter(world).find(|(u, _)| defs.get(u.def).id == "windmill").map(|(_, uc)| uc.map_or("complete".to_string(), |x| format!("{:.0}%", x.0 * 100.0)));
                let p = &world.resource::<Game>().players[0];
                println!("   t={}s windmill: {:?}  energy {:.0}  +{:.0} -{:.0}  power {:.2}  mass income {:.1}", (t + 1) / 10, mill, p.energy, p.income_e, p.spend_e, p.power, p.income_m);
            }
        },
    );
    // 4. Radar line of sight: a ridge between the radar and the target hides it.
    for ridge in [false, true] {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(128, 4242, 2);
        let side = map.vx();
        for (i, h) in map.heights.iter_mut().enumerate() {
            let x = (i % side) as f32 * CELL;
            *h = if ridge && (x - 125.0).abs() < 6.0 { 22.0 } else { 2.0 };
        }
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        let world = app.world_mut();
        setup_game(world, map.clone(), &setup);
        spawn(world, &map, "radar_tower", 0, v2(101.0, 101.0), 0.0);
        let t = spawn(world, &map, "crony", 1, v2(160.0, 101.0), 0.0);
        world.flush();
        for _ in 0..5 {
            world.run_schedule(SimTick);
        }
        let mut q = world.query::<(&Unit, &Intel)>();
        let intel = q.iter(world).find(|(u, _)| u.id == t).map(|(_, i)| *i).unwrap();
        println!("== Radar tower, target 59 away, ridge between: {ridge} -> on radar: {}, seen: {}", intel.radar & 1 != 0, intel.seen & 1 != 0);
    }
    // 4b. Radar levels against stealth: each radar tower tier, targets of each stealth level at two
    //     distances on flat ground ("+" = on radar).
    println!("== Radar levels vs stealth (targets at 140 / 200)");
    for tower in ["radar_tower", "radar_tower2", "radar_tower3", "radar_car3"] {
        if defs.id(tower).is_none() {
            continue;
        }
        let mut line = format!("   {tower:13}");
        for target in ["crony", "gunship", "delivery_boy", "trooper"] {
            let mut app = headless(defs.clone());
            let mut map = MapData::generate(192, 4242, 2);
            map.heights.iter_mut().for_each(|h| *h = 2.0);
            map.rebuild_blocked();
            let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
            let world = app.world_mut();
            setup_game(world, map.clone(), &setup);
            spawn(world, &map, tower, 0, v2(60.0, 190.0), 0.0);
            let ids = [140.0, 200.0].map(|dist| spawn(world, &map, target, 1, v2(60.0 + dist, 190.0), 0.0));
            world.flush();
            for _ in 0..3 {
                world.run_schedule(SimTick);
            }
            let mut q = world.query::<(&Unit, &Intel)>();
            let marks: Vec<&str> = ids.iter().map(|id| if q.iter(world).any(|(u, i)| u.id == *id && i.radar & 1 != 0) { "+" } else { "-" }).collect();
            line += &format!("  {target} {}", marks.join(""));
        }
        println!("{line}");
    }
    // 5. Firing at radar contacts: every armed land unit that out-ranges its own sight gets a radar
    //    tower next to it and an enemy building just inside its range, on flat ground.
    println!("== Shooting at radar contacts beyond vision (flat ground, radar tower alongside)");
    let names: Vec<String> = defs.units.iter().filter(|d| d.armed() && !d.is_structure() && !d.is_air() && d.weapons[0].hits_land && d.max_range() > d.vision + 8.0).map(|d| d.id.clone()).collect();
    for name in names {
        let d = defs.get(defs.id(&name).unwrap()).clone();
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        let world = app.world_mut();
        setup_game(world, map.clone(), &setup);
        let dist = (d.max_range() * 0.9).min(160.0).max(d.vision + 6.0);
        spawn(world, &map, "radar_tower", 0, v2(100.0, 110.0), 0.0);
        spawn(world, &map, &name, 0, v2(100.0, 100.0), 0.0);
        let t = spawn(world, &map, "windmill", 1, v2(100.0 + dist, 100.0), 0.0);
        world.flush();
        let (mut shots, mut intel) = (0, Intel::default());
        for _ in 0..(d.weapons[0].reload * 10.0) as u32 + 250 {
            world.run_schedule(SimTick);
            shots += world.resource::<FxLog>().tick.iter().filter(|f| f.kind == FX_MUZZLE).count();
            let mut q = world.query::<(&Unit, &Intel)>();
            if let Some((_, i)) = q.iter(world).find(|(u, _)| u.id == t) {
                intel = *i;
            }
        }
        println!("   {name:10} range {:5.0} vision {:4.0} target at {dist:5.0}: on radar {}, seen {}, shots fired {shots}", d.max_range(), d.vision, intel.radar & 1 != 0, intel.seen & 1 != 0);
    }
    // 6. Capture and revive on flat ground.
    {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        let world = app.world_mut();
        setup_game(world, map.clone(), &setup);
        world.resource_mut::<Game>().players[0].energy = 4000.0;
        let eng = spawn(world, &map, "engineer", 0, v2(100.0, 100.0), 0.0);
        let mill = spawn(world, &map, "windmill", NEUTRAL, v2(112.0, 100.0), 0.0);
        let scav = spawn(world, &map, "scavenger", 0, v2(100.0, 120.0), 0.0);
        let tank = spawn(world, &map, "crony", 1, v2(112.0, 120.0), 0.0);
        world.flush();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![eng], orders: vec![Order::Capture(mill)], queue: false }));
        world.resource_mut::<CommandQueue>().0.push((1, Command::SelfDestruct { ids: vec![tank] }));
        let (mut captured, mut revived, mut wreck_mass) = (None, None, 0.0);
        for t in 0..1500u32 {
            world.run_schedule(SimTick);
            if t == 5 {
                let mut q = world.query::<&Wreck>();
                if let Some(w) = q.iter(world).next() {
                    wreck_mass = w.mass;
                    let wid = w.id;
                    world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![scav], orders: vec![Order::Revive(wid)], queue: false }));
                }
            }
            let mut q = world.query::<(&Unit, Has<UnderConstruction>)>();
            for (u, uc) in q.iter(world) {
                if u.id == mill && u.owner == 0 && captured.is_none() {
                    captured = Some(t);
                }
                if defs.get(u.def).id == "crony" && u.owner == 0 && !uc && revived.is_none() {
                    revived = Some(t);
                }
            }
        }
        let wrecks_left = world.query::<&Wreck>().iter(world).count();
        let p = &world.resource::<Game>().players[0];
        println!("== Capture: neutral windmill taken over after {:?} ticks.  Revive: wreck ({wreck_mass:.0} mass) back as our tank after {:?} ticks, wrecks left {wrecks_left}.  Energy left {:.0}, mass {:.0}", captured, revived, p.energy, p.mass);
    }
    // A flat two-player world for the scenarios below.
    let flat_world = |n: usize| -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(n, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        for p in app.world_mut().resource_mut::<Game>().players.iter_mut() {
            p.energy = 100000.0;
            p.max_energy = 100000.0;
        }
        (app, map)
    };
    let order = |world: &mut World, ids: Vec<u32>, o: Order| world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids, orders: vec![o], queue: false }));
    // 7. Reclaiming a standing building, and reviving every wreck in a circle.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        let eng = spawn(world, &map, "engineer", 0, v2(100.0, 100.0), 0.0);
        let mill = spawn(world, &map, "windmill", 0, v2(107.0, 101.0), 0.0);
        let scav = spawn(world, &map, "scavenger", 0, v2(100.0, 140.0), 0.0);
        let mut game = world.resource::<Game>().clone();
        {
            let mut commands = world.commands();
            for k in 0..3 {
                let id = game.alloc();
                spawn_wreck(&mut commands, Wreck { id, def: defs.id("crony").unwrap(), mass: 200.0, pos: v2(110.0 + k as f32 * 4.0, 140.0), y: 2.0, yaw: 0.0, ..Default::default() });
            }
        }
        world.insert_resource(game);
        world.flush();
        // The commander's storage holds 650; keep the bank empty so the reclaimed mass shows.
        world.resource_mut::<Game>().players[0].mass = 0.0;
        order(world, vec![eng], Order::Reclaim(mill));
        let mut gone = None;
        let mut gained = 0.0;
        for t in 0..2500u32 {
            world.run_schedule(SimTick);
            let alive = world.query::<&Unit>().iter(world).any(|u| u.id == mill);
            if !alive && gone.is_none() {
                gone = Some(t);
                // (The commander's own income of 1 mass per second is in there too.)
                gained = world.resource::<Game>().players[0].mass - (t + 1) as f32 * 0.1;
                order(world, vec![scav], Order::ReviveArea { pos: v2(114.0, 140.0), radius: 10.0 });
            }
            // Reviving costs mass: keep the bank filled once the reclaim result has been read.
            if gone.is_some() {
                world.resource_mut::<Game>().players[0].mass = 600.0;
            }
        }
        let wrecks = world.query::<&Wreck>().iter(world).count();
        let tanks = world.query::<(&Unit, Has<UnderConstruction>)>().iter(world).filter(|(u, uc)| u.owner == 0 && !uc && defs.get(u.def).id == "crony").count();
        let worth = defs.get(defs.id("windmill").unwrap()).cost.mass * defs.rules.wreck_mass_fraction;
        println!("== Reclaim of a standing windmill: gone after {gone:?} ticks, {gained:.0} mass gained (worth {worth:.0}), wrecks left behind {wrecks}.  Area revive: {tanks} of 3 wrecks back as our tanks");
        assert!(gone.is_some() && (gained - worth).abs() < 2.0 && wrecks == 0 && tanks == 3, "reclaim / area revive");
    }
    // 7b. Trees and rocks: one area order clears a grove and a rock for their energy and mass, a
    // rollback brings them back, and a building put on a rock flattens it.
    {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let (pine, rock) = (map.feature_kind("pine"), map.feature_kind("rock"));
        for k in 0..5 {
            map.features.push(Feature { kind: pine, pos: v2(110.0 + k as f32 * 2.5, 125.0), yaw: 0.0, scale: 1.0 });
        }
        map.features.push(Feature { kind: rock, pos: v2(114.0, 129.0), yaw: 0.0, scale: 1.0 });
        // (The spot test 7 builds a windmill on.)
        let mill_at = snap(&defs, &map, defs.id("windmill").unwrap(), v2(107.0, 101.0));
        map.features.push(Feature { kind: rock, pos: mill_at + v2(0.5, -0.5), yaw: 0.0, scale: 1.0 });
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        let world = app.world_mut();
        let eng = spawn(world, &map, "engineer", 0, v2(100.0, 100.0), 0.0);
        world.flush();
        world.run_schedule(SimTick);
        let (inc_m, inc_e) = {
            let p = &mut world.resource_mut::<Game>().players[0];
            p.max_mass = 1.0e6;
            p.max_energy = 1.0e6;
            p.mass = 0.0;
            p.energy = 0.0;
            (p.income_m, p.income_e)
        };
        let before = make_snapshot(world);
        order(world, vec![eng], Order::ReclaimArea { pos: v2(115.0, 127.0), radius: 8.0 });
        let mut done = None;
        for t in 0..1500u32 {
            world.run_schedule(SimTick);
            if (0..6).all(|i| !world.resource::<Features>().alive(i)) {
                done = Some(t + 1);
                break;
            }
        }
        let ticks = done.unwrap_or(1500) as f32;
        let p = world.resource::<Game>().players[0].clone();
        let (gm, ge) = (p.mass - inc_m * DT * ticks, p.energy - inc_e * DT * ticks);
        let fd = |id: &str| defs.rules.features[defs.feature_id(id).unwrap() as usize].clone();
        let (want_m, want_e) = (5.0 * fd("pine").mass + fd("rock").mass, 5.0 * fd("pine").energy + fd("rock").energy);
        let after = make_snapshot(world);
        restore(world, &before);
        let back = (0..6).filter(|i| world.resource::<Features>().alive(*i)).count();
        restore(world, &after);
        let again = (0..6).filter(|i| world.resource::<Features>().alive(*i)).count();
        let same = state_hash(&make_snapshot(world)) == state_hash(&after);
        order(world, vec![eng], Order::Build { def: defs.id("windmill").unwrap(), pos: mill_at });
        let mut flat = None;
        for t in 0..600u32 {
            world.run_schedule(SimTick);
            if !world.resource::<Features>().alive(6) {
                flat = Some(t + 1);
                break;
            }
        }
        println!("== Trees and rocks: area reclaim done after {done:?} ticks, {gm:.1} mass / {ge:.1} energy gained (worth {want_m:.1} / {want_e:.1}).  Rollback: {back} of 6 back, {again} after redo, hash equal {same}.  Rock under a new windmill gone after {flat:?} ticks");
        assert!(done.is_some() && (gm - want_m).abs() < 1.0 && (ge - want_e).abs() < 2.0 && back == 6 && again == 0 && same && flat.is_some(), "trees and rocks");
    }
    // 7c. A tree line blocks sight (not radar); once it is reclaimed the enemy is seen again.
    {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let pine = map.feature_kind("pine");
        let vision = defs.get(defs.id("crony").unwrap()).vision;
        let (a, b) = (v2(150.0, 200.0), v2(150.0 + vision * 0.8, 200.0));
        let mid = (a.x + b.x) * 0.5;
        for k in 0..16 {
            map.features.push(Feature { kind: pine, pos: v2(mid, 188.0 + k as f32 * 1.5), yaw: 0.0, scale: 1.0 });
        }
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        let world = app.world_mut();
        spawn(world, &map, "crony", 0, a, 0.0);
        let enemy = spawn(world, &map, "crony", 1, b, std::f32::consts::PI);
        world.flush();
        let seen_by_0 = |world: &mut World| world.query::<(&Unit, &Intel)>().iter(world).any(|(u, i)| u.id == enemy && i.seen & 1 != 0);
        for _ in 0..3 {
            world.run_schedule(SimTick);
        }
        let behind_trees = seen_by_0(world);
        for i in 0..16 {
            world.resource_mut::<Features>().set_left(i, 0.0);
        }
        for _ in 0..3 {
            world.run_schedule(SimTick);
        }
        let in_the_open = seen_by_0(world);
        println!("== Sight through a tree line: enemy {:.0} away seen behind the trees: {behind_trees}, after they are gone: {in_the_open}", a.dist(b));
        assert!(!behind_trees && in_the_open, "trees block sight");
    }
    // 7d. Weapons never destroy reclaimables, only unfinished buildings: a Pike shells a grove with
    // a rock and a wreck in it (the pines fall, the rock shatters, the wreck is shoved about, all
    // keep their worth), a Crony shoots an enemy windmill left half built.
    {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let (pine, rock) = (map.feature_kind("pine"), map.feature_kind("rock"));
        let spot = v2(170.0, 180.0);
        for k in 0..4 {
            map.features.push(Feature { kind: pine, pos: spot + V2::from_angle(k as f32 * 1.57) * 2.0, yaw: 0.0, scale: 1.0 });
        }
        map.features.push(Feature { kind: rock, pos: spot, yaw: 0.0, scale: 1.0 });
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        let world = app.world_mut();
        let pike = spawn(world, &map, "pike", 0, v2(100.0, 180.0), 0.0);
        spawn(world, &map, "crony", 0, v2(100.0, 100.0), 0.0);
        spawn(world, &map, "radar_car", 0, v2(96.0, 106.0), 0.0);
        let mut game = world.resource::<Game>().clone();
        let wreck_at = spot + v2(1.0, -2.5);
        let crony = defs.id("crony").unwrap();
        let wreck_mass = defs.get(crony).cost.mass * defs.rules.wreck_mass_fraction;
        let (wreck, site) = {
            let mut commands = world.commands();
            let id = game.alloc();
            spawn_wreck(&mut commands, Wreck { id, def: crony, mass: wreck_mass, pos: wreck_at, y: 2.0, yaw: 0.0, ..Default::default() });
            // A small piece of debris next to it (`id + 1`, allocated right after).
            let piece = game.alloc();
            spawn_wreck(&mut commands, Wreck { id: piece, def: crony, mass: 3.0, pos: spot + v2(-1.5, 1.5), y: 2.0, yaw: 0.0, piece: 0.6, ..Default::default() });
            let site = longrange::sim::spawn_unit_built(&mut commands, &defs, &mut game, &map, defs.id("windmill").unwrap(), 1, v2(140.0, 100.0), 0.0, Some(0.5), 0);
            (id, site)
        };
        world.insert_resource(game);
        for p in world.resource_mut::<Game>().players.iter_mut() {
            p.energy = 4000.0;
            p.max_energy = 4000.0;
        }
        world.flush();
        let before = make_snapshot(world);
        order(world, vec![pike], Order::AttackGround { pos: spot, radius: 3.0 });
        let mut site_gone = None;
        let (mut felled, mut moved, mut slid, mut thrown, mut flew) = (None, 0.0f32, false, 0.0f32, false);
        let piece_at = spot + v2(-1.5, 1.5);
        for t in 0..900u32 {
            world.run_schedule(SimTick);
            if site_gone.is_none() && !world.query::<&Unit>().iter(world).any(|u| u.id == site) {
                site_gone = Some(t + 1);
            }
            if felled.is_none() && (0..4).all(|i| world.resource::<Features>().list[i].fall != 0) {
                felled = Some(t + 1);
            }
            if let Some(w) = world.query::<&Wreck>().iter(world).find(|w| w.id == wreck) {
                moved = moved.max(w.pos.dist(wreck_at));
                slid |= w.vel.v().length() > 0.0;
            }
            if let Some(w) = world.query::<&Wreck>().iter(world).find(|w| w.id == wreck + 1) {
                thrown = thrown.max(w.pos.dist(piece_at));
                flew |= w.falling;
            }
        }
        let fs = world.resource::<Features>();
        let standing = (0..5).filter(|i| fs.alive(*i)).count();
        let worth = (0..5).map(|i| fs.list[i].left).fold(1.0f32, f32::min);
        let kept = world.query::<&Wreck>().iter(world).find(|w| w.id == wreck).map(|w| w.mass);
        let after = make_snapshot(world);
        restore(world, &before);
        let back = (0..5).all(|i| world.resource::<Features>().list[i].fall == 0) && world.query::<&Wreck>().iter(world).any(|w| w.id == wreck && w.pos == wreck_at);
        restore(world, &after);
        let same = state_hash(&make_snapshot(world)) == state_hash(&after);
        println!("== Weapons vs reclaimables: 4 pines felled after {felled:?} ticks (rock shattered: {}), {standing} of 5 still there ({:.0}% worth at least), wreck {} ({kept:?} of {wreck_mass:.0} mass) shoved {moved:.2} away (slid: {slid}), a small piece {thrown:.1} (thrown: {flew}).  Half-built enemy windmill destroyed after {site_gone:?} ticks.  Rollback restores them: {back}, hash equal {same}", world.resource::<Features>().list[4].fall != 0, worth * 100.0, if kept.is_some() { "kept" } else { "GONE" });
        assert!(felled.is_some() && standing == 5 && worth >= 1.0 && kept == Some(wreck_mass) && thrown > 1.0 && site_gone.is_some() && back && same, "weapons vs reclaimables and sites");
    }
    // 7d2. Rubble blocks paths (lobby option): a tank drives past a line of wrecks lying across its
    // way; with the option on it goes round them and never enters a cell they lie on.
    {
        let mut res = [(false, None::<u32>); 2];
        for (k, on) in [false, true].into_iter().enumerate() {
            let (mut app, map) = flat_world(192);
            let world = app.world_mut();
            world.resource_mut::<Game>().rubble_blocks = on;
            world.resource_mut::<Defs>().rules.rubble_climb = 0.0; // flat ground: only 0 makes it block
            let tank = spawn(world, &map, "overtaker", 0, v2(120.0, 99.0), 0.0);
            let crony = defs.id("crony").unwrap();
            let mut game = world.resource::<Game>().clone();
            {
                let mut commands = world.commands();
                for j in 0..7 {
                    let at = v2(151.0, 93.0 + j as f32 * 2.0);
                    let id = game.alloc();
                    spawn_wreck(&mut commands, Wreck { id, def: crony, mass: 300.0, pos: at, y: map.h(at), yaw: 1.57, ..Default::default() });
                }
            }
            world.insert_resource(game);
            world.flush();
            order(world, vec![tank], Order::Move(v2(180.0, 99.0)));
            let lying: Vec<(i32, i32)> = (0..7).map(|j| map.cell_of(v2(151.0, 93.0 + j as f32 * 2.0))).collect();
            for t in 0..600u32 {
                world.run_schedule(SimTick);
                let p = world.query::<(&Unit, &Body)>().iter(world).find(|(u, _)| u.id == tank).map(|(_, b)| b.pos).unwrap();
                let (nav, map) = (world.resource::<Nav>(), world.resource::<MapData>());
                let (cx, cy) = map.cell_of(p);
                res[k].0 |= lying.contains(&(cx, cy)) || nav.occ[map.idx(cx, cy)] == longrange::map::OCC_RUBBLE;
                if res[k].1.is_none() && p.dist(v2(180.0, 99.0)) < 2.0 {
                    res[k].1 = Some(t + 1);
                }
            }
        }
        println!("== Rubble blocks paths: off - drove over a wreck: {}, there after {:?} ticks; on - drove over one: {}, there after {:?} ticks", res[0].0, res[0].1, res[1].0, res[1].1);
        assert!(res[0].0 && res[0].1.is_some() && !res[1].0 && res[1].1.is_some(), "rubble blocks paths");
    }
    // 7d3. Ruin to mound (`rules.mound`): a house's ruin hurt (as shelling would hurt it) up to its hit
    // points breaks down for good into big heap pieces on a raised mound of real terrain; it no longer
    // blocks paths, and a tank then drives over the spot. With the rule off no mound is raised.
    {
        let mut res = vec![];
        for on in [true, false] {
            let (mut app, map) = flat_world(192);
            let world = app.world_mut();
            world.resource_mut::<Defs>().rules.mound.enabled = on;
            let house = defs.id("khata").expect("khata");
            let hd = defs.get(house);
            let (house_mass, house_height) = (hd.cost.mass, hd.height());
            let spot = v2(140.0, 100.0);
            let mut game = world.resource::<Game>().clone();
            let wid = {
                let mut commands = world.commands();
                let id = game.alloc();
                spawn_wreck(&mut commands, Wreck { id, def: house, mass: house_mass * defs.rules.wreck_mass_fraction, pos: spot, y: map.h(spot), yaw: 0.0, ..Default::default() });
                id
            };
            world.insert_resource(game);
            let tank = spawn(world, &map, "overtaker", 0, v2(140.0, 60.0), 1.57);
            world.flush();
            order(world, vec![tank], Order::Move(v2(140.0, 140.0)));
            let max_hp = Wreck::max_hp(&defs, house, 0.0);
            let mut gone = None::<u32>;
            let mut mound_h = 0.0f32;
            let mut crossed = false;
            for t in 0..500u32 {
                if t == 1 {
                    if let Some(mut w) = world.query::<&mut Wreck>().iter_mut(world).find(|w| w.id == wid) {
                        w.hurt = max_hp;
                    }
                }
                world.run_schedule(SimTick);
                if t >= 1 && gone.is_none() && !world.query::<&Wreck>().iter(world).any(|w| w.id == wid) {
                    gone = Some(t + 1);
                    mound_h = world.resource::<Game>().mounds.iter().find(|m| m.0.dist(spot) < 1.0).map_or(0.0, |m| m.2);
                }
                if let Some((_, b)) = world.query::<(&Unit, &Body)>().iter(world).find(|(u, _)| u.id == tank) {
                    crossed |= b.pos.dist(spot) < 6.0;
                }
            }
            let pieces = world.query::<&Wreck>().iter(world).filter(|w| w.heap).count();
            let (cx, cy) = map.cell_of(spot);
            let blocks = world.resource::<Nav>().occ[map.idx(cx, cy)] == longrange::map::OCC_RUBBLE;
            let raised = world.resource::<MapData>().h(spot) - map.h(spot);
            println!("== Ruin to mound (rule {}): ruin gone after {gone:?} ticks, {pieces} heap pieces, mound height {mound_h:.2} (house height {house_height:.2}), ground raised {raised:.2}, still blocks paths: {blocks}, land unit drove over the spot: {crossed}", if on { "on" } else { "off" });
            res.push((gone.is_some(), pieces, mound_h, raised, blocks, crossed));
        }
        let (on, off) = (res[0], res[1]);
        assert!(on.0 && on.1 > 0 && on.2 > 0.0 && on.3 == 0.0 && !on.4 && on.5, "ruin to mound");
        // (hurt is set by hand, so with the rule off nothing removes the ruin here: it only has to raise nothing.)
        assert!(off.1 == 0 && off.2 == 0.0 && off.3 == 0.0, "no mound with the rule off");
    }
    // 7e. Debris: hard hits on a finished enemy factory break pieces off, which drop next to its
    // walls; a rollback while they fall brings them back in the air. Destroyed, it spills more
    // around its wreck, and wreck plus debris are worth exactly its wreck value. An engineer then
    // reclaims every piece.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        let at = v2(120.0, 120.0);
        let fac = spawn(world, &map, "land_factory", 1, at, 0.0);
        let eng = spawn(world, &map, "engineer", 0, v2(104.0, 104.0), 0.0);
        world.flush();
        let d = defs.get(defs.id("land_factory").unwrap()).clone();
        let value = d.cost.mass * defs.rules.wreck_mass_fraction;
        let hit = |world: &mut World, share: f32| world.resource_mut::<Effects>().damage.push((fac, d.hp * share, 0, NOBODY));
        let pieces = |world: &mut World| -> Vec<Wreck> { world.query::<&Wreck>().iter(world).filter(|w| w.piece > 0.0).cloned().collect() };
        world.run_schedule(SimTick);
        hit(world, 0.15);
        world.run_schedule(SimTick);
        let first = pieces(world);
        let falling = first.iter().all(|w| w.falling);
        let mid = make_snapshot(world);
        for _ in 0..40 {
            world.run_schedule(SimTick);
        }
        let landed = pieces(world);
        let all_down = landed.len() == first.len() && landed.iter().all(|w| !w.falling);
        let near = landed.iter().map(|w| (w.pos - at).len2().sqrt()).fold((f32::MAX, 0.0f32), |(lo, hi), r| (lo.min(r), hi.max(r)));
        let later = state_hash(&make_snapshot(world));
        restore(world, &mid);
        let back_in_air = pieces(world).iter().all(|w| w.falling);
        for _ in 0..40 {
            world.run_schedule(SimTick);
        }
        let replay_same = state_hash(&make_snapshot(world)) == later;
        let shed = world.query::<(&Unit, &Shed)>().iter(world).find(|(u, _)| u.id == fac).map_or(0.0, |(_, s)| s.0);
        let first_mass: f32 = first.iter().map(|w| w.mass).sum();
        // Hit and repaired again and again: what it drops stops at its share of the wreck value.
        for k in 0..12 {
            hit(world, 0.15);
            for _ in 0..(if k == 11 { 60 } else { 5 }) {
                world.run_schedule(SimTick);
            }
            for (u, mut h) in world.query::<(&Unit, &mut Health)>().iter_mut(world) {
                if u.id == fac {
                    h.0 = d.hp;
                }
            }
        }
        let shed_all = world.query::<(&Unit, &Shed)>().iter(world).find(|(u, _)| u.id == fac).map_or(0.0, |(_, s)| s.0);
        hit(world, 20.0);
        for _ in 0..60 {
            world.run_schedule(SimTick);
        }
        let gone = !world.query::<&Unit>().iter(world).any(|u| u.id == fac);
        let total: f32 = world.query::<&Wreck>().iter(world).map(|w| w.mass).sum();
        let n_pieces = pieces(world).len();
        world.resource_mut::<Game>().players[0].mass = 0.0;
        let mass0 = 0.0;
        order(world, vec![eng], Order::ReclaimArea { pos: at, radius: 16.0 });
        let mut cleared = None;
        for t in 0..3000u32 {
            world.run_schedule(SimTick);
            if world.query::<&Wreck>().iter(world).count() == 0 {
                cleared = Some(t + 1);
                break;
            }
        }
        // (Includes the commander's income meanwhile.)
        let gained = world.resource::<Game>().players[0].mass - mass0;
        println!(
            "== Debris: a 15% hit dropped {} pieces ({first_mass:.1} mass, factory shed {shed:.1}), falling {falling}, all landed {all_down} {:.1}-{:.1} from the centre (walls at {:.0}); rollback puts them back in the air {back_in_air}, replay hash equal {replay_same}.  After 13 hits shed {shed_all:.0} of {value:.0} (cap {:.0}); destroyed: {gone}, wreck + {n_pieces} pieces worth {total:.1}.  Engineer reclaimed it all after {cleared:?} ticks, +{gained:.0} mass",
            first.len(),
            near.0,
            near.1,
            d.radius(),
            value * defs.rules.debris.max_shed
        );
        assert!(!first.is_empty() && falling && all_down && near.0 > d.radius() * 0.8 && near.1 < d.radius() * 1.5 + 4.0, "debris drops next to the walls");
        assert!(back_in_air && replay_same && (shed - first_mass).abs() < 0.01, "debris rollback");
        assert!(gone && (total - value).abs() < 0.05 && (value * defs.rules.debris.max_shed - shed_all).clamp(-0.01, defs.rules.debris.min_mass) == value * defs.rules.debris.max_shed - shed_all && cleared.is_some() && gained >= total - 0.5, "debris mass and reclaim");
    }
    // 8. Craters and terraforming, and a state that is saved and restored with them.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        world.resource_mut::<Defs>().rules.terraforming = true; // off in the default data
        let pike = spawn(world, &map, "pike", 0, v2(100.0, 180.0), 0.0);
        let eng = spawn(world, &map, "engineer", 0, v2(100.0, 100.0), 0.0);
        world.flush();
        order(world, vec![pike], Order::AttackGround { pos: v2(150.0, 180.0), radius: 5.0 });
        order(world, vec![eng], Order::Terraform { pos: v2(110.0, 100.0), radius: 5.0, height: 5.0 });
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        let mid = make_snapshot(world);
        let mid_heights = world.resource::<MapData>().heights.clone();
        for _ in 0..600 {
            world.run_schedule(SimTick);
        }
        let end = make_snapshot(world);
        let end_heights = world.resource::<MapData>().heights.clone();
        let (changed, lowest) = (end.ground.len(), end_heights.iter().cloned().fold(f32::MAX, f32::min));
        let plateau = world.resource::<MapData>().h(v2(110.0, 100.0));
        let idle = world.query::<(&Unit, &Orders)>().iter(world).find(|(u, _)| u.id == eng).map_or(false, |(_, o)| o.0.is_empty());
        // Roll back to the middle, and forward again: the terrain has to follow both ways.
        restore(world, &mid);
        let back_ok = world.resource::<MapData>().heights == mid_heights && state_hash(&make_snapshot(world)) == state_hash(&mid);
        restore(world, &end);
        let fwd_ok = world.resource::<MapData>().heights == end_heights && state_hash(&make_snapshot(world)) == state_hash(&end);
        // The blocked-cell grid kept up to date cell by cell must equal a full rebuild.
        let mut fresh = world.resource::<MapData>().clone();
        fresh.rebuild_blocked();
        let blocked_ok = fresh.blocked == world.resource::<MapData>().blocked;
        println!("== Terrain: {changed} vertices changed, deepest crater {:.2} below the ground; terraformed plateau at {plateau:.2} (asked for 5.00), engineer done: {idle}", 2.0 - lowest);
        println!("   state restored backwards: {back_ok}, forwards: {fwd_ok}, passability grid consistent: {blocked_ok}; changed vertices after 30 s: {}, after 90 s: {}", mid.ground.len(), end.ground.len());
        assert!(changed > 0 && lowest < 1.9 && (plateau - 5.0).abs() < 0.05 && idle && back_ok && fwd_ok && blocked_ok, "terrain");
    }
    // 9. Transports: an aircraft picks up an area and sets it down elsewhere; tanks board an APC.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        let stork = spawn(world, &map, "air_transport", 0, v2(90.0, 100.0), 0.0);
        let apc = spawn(world, &map, "apc", 0, v2(100.0, 140.0), 0.0);
        let tanks: Vec<u32> = (0..10).map(|k| spawn(world, &map, "crony", 0, v2(100.0 + (k % 5) as f32 * 2.5, 100.0 + (k / 5) as f32 * 2.5), 0.0)).collect();
        let riders: Vec<u32> = (0..3).map(|k| spawn(world, &map, "trooper", 0, v2(110.0 + k as f32 * 2.5, 146.0), 0.0)).collect();
        world.flush();
        order(world, vec![stork], Order::LoadArea { pos: v2(105.0, 101.0), radius: 12.0 });
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![stork], orders: vec![Order::Unload { pos: v2(220.0, 220.0), radius: 6.0, occupy: false }], queue: true }));
        order(world, riders.clone(), Order::Load(apc));
        // Orders queued behind boarding are kept for after the ride.
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: riders.clone(), orders: vec![Order::Move(v2(166.0, 148.0))], queue: true }));
        let (mut most, mut in_apc) = (0, 0);
        for t in 0..900u32 {
            world.run_schedule(SimTick);
            let mut q = world.query::<&Hosted>();
            most = most.max(q.iter(world).filter(|h| h.0 == stork).count());
            in_apc = in_apc.max(q.iter(world).filter(|h| h.0 == apc).count());
            if t == 200 {
                world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![apc], orders: vec![Order::Unload { pos: v2(150.0, 150.0), radius: 4.0, occupy: false }], queue: false }));
            }
        }
        let mut q = world.query::<(&Unit, &Body, Has<Hosted>)>();
        let moved = q.iter(world).filter(|(u, b, h)| tanks.contains(&u.id) && !h && b.pos.dist(v2(220.0, 220.0)) < 8.0).count();
        let left = q.iter(world).filter(|(u, b, h)| tanks.contains(&u.id) && !h && b.pos.dist(v2(105.0, 101.0)) < 14.0).count();
        let out = q.iter(world).filter(|(u, b, h)| riders.contains(&u.id) && !h && b.pos.dist(v2(166.0, 148.0)) < 7.0).count();
        let cap = defs.get(defs.id("air_transport").unwrap()).transport.as_ref().map_or(0, |t| t.capacity);
        println!("== Transport aircraft (capacity {cap}, a tank takes 4 slots) offered 10 tanks: carried {most}, set down at the target {moved}, left behind {left}.  APC: {in_apc} of 3 boarded, {out} set down and drove on to their queued goal");
        assert!(most == cap as usize / 4 && moved == most && left == 10 - most && in_apc == 3 && out == 3, "transports");
    }
    // 9a. Swift transport plane: scoops up troopers it flies over, then drops them over a dragged circle
    // without stopping; they fall spread over it and land about 2.5 s later.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        let swift = spawn(world, &map, "fast_transport", 0, v2(60.0, 100.0), 0.0);
        let men: Vec<u32> = (0..8).map(|k| spawn(world, &map, "trooper", 0, v2(100.0 + (k % 4) as f32 * 1.5, 100.0 + (k / 4) as f32 * 1.5), 0.0)).collect();
        world.flush();
        let (target, radius) = (v2(220.0, 100.0), 14.0);
        let house = spawn(world, &map, "house", NEUTRAL, v2(224.0, 104.0), 0.0);
        order(world, vec![swift], Order::LoadArea { pos: v2(101.0, 100.7), radius: 10.0 });
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![swift], orders: vec![Order::Unload { pos: target, radius, occupy: true }], queue: true }));
        let (mut most, mut slowest, mut first_fall, mut landed, mut high) = (0, f32::MAX, None, None, 0.0f32);
        let mut last = v2(0.0, 0.0);
        for t in 0..1500u32 {
            world.run_schedule(SimTick);
            let mut q = world.query::<&Hosted>();
            most = most.max(q.iter(world).filter(|h| h.0 == swift).count());
            let mut q = world.query::<(&Unit, &Body)>();
            let plane = q.iter(world).find(|(u, _)| u.id == swift).map(|(_, b)| b.pos).unwrap();
            let mut q = world.query::<(&Unit, &Body, &Mover)>();
            let falling = q.iter(world).filter(|(u, _, m)| men.contains(&u.id) && m.drop > 0.0).count();
            if falling > 0 {
                first_fall.get_or_insert(t);
                if t > 0 {
                    slowest = slowest.min(plane.dist(last) / 0.1);
                }
                for (u, b, _) in q.iter(world).filter(|(u, _, m)| men.contains(&u.id) && m.drop > 0.0) {
                    let _ = u;
                    high = high.max(b.y);
                }
            }
            if first_fall.is_some() && falling == 0 && landed.is_none() {
                landed = Some(t);
            }
            last = plane;
        }
        let mut q = world.query::<(&Unit, &Body, Has<Hosted>)>();
        let spots: Vec<V2> = q.iter(world).filter(|(u, _, h)| men.contains(&u.id) && !h).map(|(_, b, _)| b.pos).collect();
        let inside = spots.iter().filter(|p| p.dist(target) <= radius + 2.0).count();
        let in_house = world.query::<&Hosted>().iter(world).filter(|h| h.0 == house).count();
        let spread = spots.iter().map(|p| p.dist(target)).fold(0.0, f32::max);
        let secs = landed.zip(first_fall).map_or(0.0, |(l, f)| (l - f) as f32 * 0.1);
        println!("== Swift airdrop: {most} of 8 scooped up, {inside} landed in the circle and {in_house} walked into the house there (widest {spread:.1} of {radius}), first fall at tick {first_fall:?}, all down {secs:.1} s after, plane never slower than {slowest:.1}, highest rider {high:.1}");
        assert!(most == 8 && inside + in_house == 8 && in_house > 0 && spread > radius * 0.5 && slowest > 15.0 && (2.0..4.0).contains(&secs) && high > 4.0, "swift airdrop");
    }
    ferry_tests(&defs);
    // 10. Control points: the team that holds fewer points loses its score and then the game.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        enable_control_points(world, 400.0);
        let points: Vec<V2> = world.resource::<Game>().points.iter().map(|p| p.pos).collect();
        spawn(world, &map, "crony", 0, points[0] + v2(2.0, 0.0), 0.0);
        spawn(world, &map, "crony", 0, points[1] + v2(2.0, 0.0), 0.0);
        spawn(world, &map, "crony", 1, points[2] + v2(-3.0, 0.0), 0.0);
        world.flush();
        let mut taken = None;
        let mut won = None;
        for t in 0..6000u32 {
            world.run_schedule(SimTick);
            let g = world.resource::<Game>();
            if g.points[0].owner == 0 && taken.is_none() {
                taken = Some(t);
            }
            if g.winner.is_some() {
                won = Some((t, g.winner));
                break;
            }
        }
        let g = world.resource::<Game>();
        println!("== Control points: {} on the map; point 1 taken after {taken:?} ticks; points left team 1: {:.0}, team 2: {:.0}; game ended: {won:?}", points.len(), g.scores[0], g.scores[1]);
        assert!(points.len() >= 3 && taken.is_some() && won.map_or(false, |w| w.1 == Some(0)) && g.scores[0] > 0.0 && g.scores[1] <= 0.0, "control points");
    }
    air_tests(&defs);
    infantry_tests(&defs);
    fieldwork_tests(&defs);
    mine_tests(&defs);
    binocular_tests(&defs);
    scavenger_tests(&defs);
    apc_tests(&defs);
    tactics_tests(&defs);
    new_unit_tests(&defs);
    insurgence_tests(&defs);
}

/// Ferry routes, transports joining them, factories rallied to a beacon, and factory lifts
/// (`--combattest`, or alone with `LR_TEST=ferry`).
pub(super) fn ferry_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    let flat_world = |n: usize| -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(n, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        for p in app.world_mut().resource_mut::<Game>().players.iter_mut() {
            p.energy = 100000.0;
            p.max_energy = 100000.0;
        }
        (app, map)
    };
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let defs = world.resource::<Defs>().clone();
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, &defs, &mut game, map, defs.id(name).expect("unit"), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        id
    };
    let order = |world: &mut World, ids: Vec<u32>, o: Order| world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids, orders: vec![o], queue: false }));
    // 9b. Ferry route: a transport shuttles between its beacon and the drop point until everybody
    // waiting at the beacon is across; they then go on with the orders queued behind the ferry.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        let stork = spawn(world, &map, "air_transport", 0, v2(60.0, 60.0), 0.0);
        let tanks: Vec<u32> = (0..6).map(|k| spawn(world, &map, "crony", 0, v2(70.0 + (k % 4) as f32 * 2.5, 48.0 + (k / 4) as f32 * 2.5), 0.0)).collect();
        world.flush();
        let (beacon, drop, on) = (v2(64.0, 56.0), v2(250.0, 250.0), v2(262.0, 236.0));
        order(world, vec![stork], Order::Ferry { pos: beacon, pick: true });
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![stork], orders: vec![Order::Ferry { pos: drop, pick: false }], queue: true }));
        order(world, tanks.clone(), Order::Ferry { pos: beacon, pick: true });
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: tanks.clone(), orders: vec![Order::Move(on)], queue: true }));
        let (mut trips, mut was_full, mut done) = (0, false, None);
        for t in 0..4000u32 {
            world.run_schedule(SimTick);
            let mut q = world.query::<&Hosted>();
            let n = q.iter(world).filter(|h| h.0 == stork).count();
            if n > 0 && !was_full {
                trips += 1;
            }
            was_full = n > 0;
            let mut q = world.query::<(&Unit, &Body, Has<Hosted>)>();
            if done.is_none() && q.iter(world).filter(|(u, b, h)| tanks.contains(&u.id) && !h && b.pos.dist(on) < 9.0).count() == tanks.len() {
                done = Some(t);
            }
        }
        let route = world.query::<(&Unit, &Orders)>().iter(world).find(|(u, _)| u.id == stork).map_or(false, |(_, o)| o.0.iter().any(|o| matches!(o, Order::Ferry { pick: true, .. })));
        println!("== Ferry: 6 tanks waiting at the beacon, all across and at their queued goal after {done:?} ticks in {trips} trips; route kept: {route}");
        assert!(done.is_some() && trips >= 2 && route, "ferry");
    }
    // 9c. A transport assisting a factory carries what comes out along the factory's queued rally
    // orders (through the waypoint, set down at the last move) and comes back for more; the units
    // set down go on with the rest (a patrol).
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        let fac = spawn(world, &map, "land_factory", 0, v2(60.0, 60.0), 0.0);
        let stork = spawn(world, &map, "air_transport", 0, v2(60.0, 85.0), 0.0);
        world.flush();
        let (via, drop, beat) = (v2(140.0, 60.0), v2(250.0, 250.0), v2(280.0, 250.0));
        order(world, vec![fac], Order::Move(via));
        for o in [Order::Move(drop), Order::Patrol(beat)] {
            world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![fac], orders: vec![o], queue: true }));
        }
        order(world, vec![stork], Order::Assist(fac));
        let crony = defs.id("crony").unwrap();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Produce { factory: fac, def: crony, count: 4 }));
        let (mut trips, mut was_full, mut most, mut through, mut done) = (0, false, 0, false, None);
        for t in 0..9000u32 {
            // Plenty to build with (the test range has no economy).
            let p = &mut world.resource_mut::<Game>().players[0];
            (p.mass, p.energy) = (p.max_mass, p.max_energy);
            world.run_schedule(SimTick);
            let n = world.query::<&Hosted>().iter(world).filter(|h| h.0 == stork).count();
            if n > 0 && !was_full {
                trips += 1;
            }
            was_full = n > 0;
            most = most.max(n);
            let mut q = world.query::<(&Unit, &Body)>();
            through |= n > 0 && q.iter(world).any(|(u, b)| u.id == stork && b.pos.dist(via) < 12.0);
            let mut q = world.query::<(&Unit, &Body, &Orders, Has<Hosted>)>();
            let there = q.iter(world).filter(|(u, b, o, h)| u.def == crony && !h && b.pos.dist(beat) < 45.0 && b.pos.dist(drop) < 45.0 && o.0.iter().all(|o| matches!(o, Order::Patrol(_)))).count();
            if there == 4 && done.is_none() {
                done = Some(t);
                break;
            }
        }
        let rally = world.query::<(&Unit, &Factory)>().iter(world).find(|(u, _)| u.id == fac).map(|(_, f)| f.rally.clone()).unwrap();
        println!("== Factory lift: rally {} orders, 4 tanks carried in {trips} trips (up to {most} at once, through the waypoint: {through}), all patrolling at the far end after {done:?} ticks", rally.len());
        assert!(rally.len() == 4 && done.is_some() && trips >= 2 && through, "factory lift");
    }
    // 9d. Ferry point fed by a factory: the land factory rallies to the beacon (then on to a spot past
    // the drop point), a second transport joins the route by assisting the first, and a transport
    // out of the air factory, rallied to the same beacon, joins it too. Every tank comes out, waits,
    // is carried across and goes on.
    {
        let (mut app, map) = flat_world(192);
        let world = app.world_mut();
        let fac = spawn(world, &map, "land_factory", 0, v2(40.0, 60.0), 0.0);
        let air = spawn(world, &map, "air_factory2", 0, v2(40.0, 100.0), 0.0);
        let a = spawn(world, &map, "air_transport", 0, v2(70.0, 60.0), 0.0);
        let b = spawn(world, &map, "air_transport", 0, v2(90.0, 30.0), 0.0);
        world.flush();
        let (beacon, drop, on) = (v2(75.0, 75.0), v2(250.0, 250.0), v2(262.0, 236.0));
        let push = |world: &mut World, ids: Vec<u32>, o: Order, queue: bool| world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids, orders: vec![o], queue }));
        push(world, vec![a], Order::Ferry { pos: beacon, pick: true }, false);
        push(world, vec![a], Order::Ferry { pos: drop, pick: false }, true);
        push(world, vec![fac], Order::Ferry { pos: beacon, pick: true }, false);
        push(world, vec![fac], Order::Move(on), true);
        push(world, vec![air], Order::Ferry { pos: beacon, pick: true }, false);
        push(world, vec![b], Order::Assist(a), false);
        let crony = defs.id("crony").unwrap();
        let stork = defs.id("air_transport").unwrap();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Produce { factory: fac, def: crony, count: 6 }));
        world.resource_mut::<CommandQueue>().0.push((0, Command::Produce { factory: air, def: stork, count: 1 }));
        let mut carriers: Vec<u32> = vec![];
        let mut done = None;
        let mut joined_b = false;
        for t in 0..12000u32 {
            let p = &mut world.resource_mut::<Game>().players[0];
            (p.mass, p.energy) = (p.max_mass, p.max_energy);
            world.run_schedule(SimTick);
            for h in world.query::<&Hosted>().iter(world) {
                if h.0 != fac && h.0 != air && !carriers.contains(&h.0) {
                    carriers.push(h.0);
                }
            }
            joined_b |= world.query::<(&Unit, &Orders)>().iter(world).any(|(u, o)| u.id == b && o.0.iter().any(|o| matches!(o, Order::Ferry { pick: false, .. })));
            let mut q = world.query::<(&Unit, &Body, Has<Hosted>)>();
            if q.iter(world).filter(|(u, b, h)| u.def == crony && !h && b.pos.dist(on) < 12.0).count() == 6 {
                done = Some(t);
                break;
            }
        }
        // The Stork from the air factory may be built after the tanks are across: give it time.
        for _ in 0..1500 {
            world.run_schedule(SimTick);
        }
        let mut q = world.query::<(&Unit, &Orders)>();
        let routes = q.iter(world).filter(|(u, o)| u.def == stork && o.0.iter().any(|o| matches!(o, Order::Ferry { pos, pick: true } if pos.dist(beacon) < 1.0))).count();
        let rally = world.query::<(&Unit, &Factory)>().iter(world).find(|(u, _)| u.id == fac).map(|(_, f)| f.rally.clone()).unwrap();
        carriers.sort_unstable();
        println!("== Ferry point: factory rally {rally:?}; 6 tanks across and on after {done:?} ticks, carried by {} transports {carriers:?}; assisting transport joined: {joined_b}; transports on the route: {routes}", carriers.len());
        assert!(done.is_some() && joined_b && routes == 3 && carriers.len() >= 2 && matches!(rally.first(), Some(Order::Ferry { pick: true, .. })), "ferry point");
    }
}

/// Ships and the naval yard, drone operators, jammers, radar decoys, the cruise missile and the
/// satellite uplink (`--combattest`, or alone with `LR_TEST=newunits`).
pub(super) fn new_unit_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    // A 192-cell range; with `sea`: low land west of x = 150 (a bank ships' guns clear), sea east of it
    // (water level 0, sea floor at -5).
    let world_for = |sea: bool| -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.water = 0.0;
        let vx = map.vx();
        for (i, h) in map.heights.iter_mut().enumerate() {
            let x = (i % vx) as f32 * CELL;
            *h = if sea && x > 150.0 { -5.0 } else if sea { 0.6 } else { 2.0 };
        }
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        for p in app.world_mut().resource_mut::<Game>().players.iter_mut() {
            p.mass = 1.0e6;
            p.energy = 1.0e7;
            p.max_mass = 1.0e6;
            p.max_energy = 1.0e7;
        }
        (app, map)
    };
    let put = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, map, defs.id(name).unwrap_or_else(|| panic!("no unit {name}")), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        id
    };
    let hp = |world: &mut World, id: u32| world.query::<(&Unit, &Health)>().iter(world).find(|(u, _)| u.id == id).map_or(0.0, |(_, h)| h.0);
    let of = |world: &mut World, name: &str, owner: u8| -> Vec<(u32, V2)> {
        let d = defs.id(name).unwrap();
        let mut v: Vec<(u32, V2)> = world.query::<(&Unit, &Body)>().iter(world).filter(|(u, _)| u.def == d && u.owner == owner).map(|(u, b)| (u.id, b.pos)).collect();
        v.sort_by_key(|x| x.0);
        v
    };
    // Storage caps what a side holds: refill both every tick, so only the units are tested.
    let step = |world: &mut World| {
        for p in world.resource_mut::<Game>().players.iter_mut() {
            p.mass = p.mass.max(1.0e5);
            p.energy = p.energy.max(1.0e6);
        }
        world.run_schedule(SimTick);
    };
    let tick = |world: &mut World, n: u32| {
        for _ in 0..n {
            step(world);
        }
    };

    // --- naval yard on the shore, ships out of it
    {
        let (mut app, map) = world_for(true);
        let world = app.world_mut();
        let yard = defs.id("naval_factory").unwrap();
        let occ = world.resource::<Nav>().occ.clone();
        let inland = can_place(defs, &map, &occ, yard, snap(defs, &map, yard, v2(120.0, 190.0)));
        let offshore = can_place(defs, &map, &occ, yard, snap(defs, &map, yard, v2(190.0, 190.0)));
        let spot = snap(defs, &map, yard, v2(150.0, 190.0));
        let shore = can_place(defs, &map, &occ, yard, spot);
        let f = put(world, &map, "naval_factory", 0, spot, 0.0);
        world.resource_mut::<Nav>().dirty = true;
        for name in ["patrol_boat", "gunboat"] {
            world.resource_mut::<CommandQueue>().0.push((0, Command::Produce { factory: f, def: defs.id(name).unwrap(), count: 1 }));
        }
        tick(world, 1300);
        let boats: Vec<(u32, V2)> = of(world, "patrol_boat", 0).into_iter().chain(of(world, "gunboat", 0)).collect();
        let wet = boats.iter().all(|(_, p)| p.x > 150.0);
        println!("== Naval yard: inland {inland}, offshore {offshore}, on the shore {shore}; ships out {} (all on water {wet})", boats.len());
        assert!(!inland && !offshore && shore && boats.len() == 2 && wet, "naval yard");
        // Ships sail on the sea only: a move order inland stops them at the shore.
        let ids: Vec<u32> = boats.iter().map(|b| b.0).collect();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: ids.clone(), orders: vec![Order::Move(v2(60.0, 190.0))], queue: false }));
        tick(world, 300);
        let west = of(world, "patrol_boat", 0).into_iter().chain(of(world, "gunboat", 0)).map(|b| b.1.x).fold(f32::MAX, f32::min);
        println!("   ordered inland: westmost ship at x = {west:.0} (shore at 150)");
        assert!(west > 146.0, "ships stay on water");
        // They fire at ground and air: a tank on the beach and a gunship overhead.
        let tank = put(world, &map, "overtaker", 1, v2(140.0, 230.0), 0.0);
        let heli = put(world, &map, "gunship", 1, v2(165.0, 215.0), 0.0);
        let (t0, h0) = (hp(world, tank), hp(world, heli));
        tick(world, 300);
        let (t1, h1) = (hp(world, tank), hp(world, heli));
        println!("   vs tank on the shore: hp {t0:.0} -> {t1:.0}; vs gunship: hp {h0:.0} -> {h1:.0}");
        assert!(t1 < t0 && h1 < h0, "ships hit ground and air");
    }

    // --- drone operators
    // A jammer brings down only its share of drones (`JammerDef.success`, fixed per drone and jammer pair),
    // so the guarded strike is run eight times, each with a different number of dummy troopers spawned
    // first: that shifts the unit ids and so the pairs.
    let cases: Vec<(&str, &str, usize)> = [("strike_operator", "", 0), ("drone_operator", "", 0)].into_iter().chain((0..8).map(|k| ("strike_operator", "radar_tower2", k))).collect();
    let (mut guarded_total, mut guarded_stopped) = (0, 0);
    for (op, guard, extra) in cases {
        let (mut app, map) = world_for(false);
        let world = app.world_mut();
        for k in 0..extra {
            put(world, &map, "trooper", 0, v2(20.0, 20.0 + 4.0 * k as f32), 0.0);
        }
        let me = put(world, &map, op, 0, v2(100.0, 190.0), 0.0);
        let tank = put(world, &map, "overtaker", 1, v2(190.0, 190.0), std::f32::consts::PI);
        // Strike drones need their target known: a radar shows the tank to the operator's side.
        if op == "strike_operator" {
            put(world, &map, "radar_tower", 0, v2(95.0, 200.0), 0.0);
        }
        if !guard.is_empty() {
            // On the flight path, so a drone has to cross the whole radius (not just reach the tank inside it).
            put(world, &map, guard, 1, v2(162.0, 180.0), 0.0);
        }
        let h0 = hp(world, tank);
        let mut furthest = 0.0f32;
        let mut seen_at: Option<u32> = None;
        let mut drones_seen = 0;
        let drone_name = if op == "strike_operator" { "strike_drone" } else { "recon_drone" };
        for t in 0..900 {
            step(world);
            let me_pos = world.query::<(&Unit, &Body)>().iter(world).find(|(u, _)| u.id == me).map(|(_, b)| b.pos).unwrap_or_default();
            let ds = of(world, drone_name, 0);
            if ds.first().is_some_and(|d| drones_seen == 0 || d.0 != 0) && !ds.is_empty() {
                drones_seen = drones_seen.max(ds[0].0);
            }
            for d in &ds {
                furthest = furthest.max(d.1.dist(me_pos));
            }
            if seen_at.is_none() && world.query::<(&Unit, &Intel)>().iter(world).any(|(u, i)| u.id == tank && i.seen & 1 != 0) {
                seen_at = Some(t);
            }
            if op == "strike_operator" && t == 5 {
                // Attack order on the tank: the strike drone flies at it.
                world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![me], orders: vec![Order::Attack(tank)], queue: false }));
            }
        }
        let h1 = hp(world, tank);
        let now = of(world, drone_name, 0).len();
        println!("== {op}{}: tank hp {h0:.0} -> {h1:.0}; drone furthest {furthest:.0} from its operator; tank seen after {:?} s; drones up now {now}",
            if guard.is_empty() { String::new() } else { format!(" vs a tank guarded by a {guard}") }, seen_at.map(|t| t as f32 / 10.0));
        match (op, guard) {
            ("strike_operator", "") => assert!(h1 < h0 - 150.0, "strike drone hits"),
            ("strike_operator", _) => {
                guarded_total += 1;
                guarded_stopped += (h1 >= h0 - 1.0) as usize;
            }
            _ => assert!(furthest > 40.0 && furthest <= 111.0 && seen_at.is_some(), "recon drone scouts on its leash"),
        }
    }
    println!("== Jammer vs strike drones: {guarded_stopped} of {guarded_total} stopped (radar tower Mk2, 85 % success)");
    assert!(guarded_stopped >= 4, "jammer stops most strike drones");

    // --- radar decoys
    {
        let (mut app, map) = world_for(false);
        let world = app.world_mut();
        put(world, &map, "radar_tower3", 0, v2(80.0, 190.0), 0.0);
        put(world, &map, "radar_tower3", 1, v2(300.0, 190.0), 0.0);
        put(world, &map, "pike", 1, v2(220.0, 190.0), std::f32::consts::PI);
        tick(world, 900);
        let decoys = of(world, "decoy", 0);
        let ids: Vec<u32> = decoys.iter().map(|d| d.0).collect();
        let on_radar = world.query::<(&Unit, &Intel)>().iter(world).filter(|(u, i)| ids.contains(&u.id) && i.radar & 2 != 0 && i.seen & 2 == 0).count();
        let shells = world.query::<&Projectile>().iter(world).count();
        println!("== Radar decoys: {} out (want 4), {on_radar} on the enemy's radar, never seen; shells in the air now {shells}", decoys.len());
        assert!(decoys.len() == 4 && on_radar > 0, "decoys");
    }

    // --- cruise missile
    {
        let (mut app, map) = world_for(false);
        let world = app.world_mut();
        let m = put(world, &map, "cruise_missile", 0, v2(40.0, 190.0), 0.0);
        let targets: Vec<u32> = (0..3).map(|k| put(world, &map, "overtaker", 1, v2(300.0, 186.0 + k as f32 * 4.0), 0.0)).collect();
        put(world, &map, "radar_tower3", 1, v2(310.0, 170.0), 0.0);
        put(world, &map, "radar_tower", 0, v2(260.0, 120.0), 0.0);
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![m], orders: vec![Order::Attack(targets[1])], queue: false }));
        let mut hit = None;
        for t in 0..600 {
            step(world);
            if hit.is_none() && hp(world, targets[1]) <= 0.0 {
                hit = Some(t);
            }
        }
        let alive = targets.iter().filter(|id| hp(world, **id) > 0.0).count();
        println!("== Cruise missile at 3 Overtakers 260 away (jammer near them): target gone after {:?} s, {alive}/3 left", hit.map(|t| t as f32 / 10.0));
        assert!(hit.is_some(), "cruise missile");
    }

    // --- satellite uplink
    {
        let (mut app, map) = world_for(false);
        let world = app.world_mut();
        let enemy_cmd = world.query::<(&Unit, &Body)>().iter(world).find(|(u, _)| u.owner == 1 && Some(u.def) == defs.factions[faction as usize].commander).map(|(u, b)| (u.id, b.pos)).unwrap();
        let far = put(world, &map, "overtaker", 1, v2(30.0, 360.0), 0.0);
        let near = put(world, &map, "trooper", 1, enemy_cmd.1 + v2(10.0, 0.0), 0.0);
        put(world, &map, "satellite_uplink", 0, v2(60.0, 60.0), 0.0);
        tick(world, 20);
        let intel = |world: &mut World, id: u32| world.query::<(&Unit, &Intel)>().iter(world).find(|(u, _)| u.id == id).map_or((0, 0), |(_, i)| (i.seen, i.radar));
        let (cs, _) = intel(world, enemy_cmd.0);
        let (_, fr) = intel(world, far);
        let (ns, _) = intel(world, near);
        println!("== Satellite uplink: enemy commander seen {}, far tank on radar {}, trooper by the commander seen {}", cs & 1 != 0, fr & 1 != 0, ns & 1 != 0);
        assert!(cs & 1 != 0 && fr & 1 != 0 && ns & 1 != 0, "satellite uplink");
    }
}

/// The armoured carriers (Tavria, Slavuta, Zaporozhets): small arms barely scratch them, their
/// infantry bail out of the wreck, and the Slavuta floats over water of any depth where
/// other vehicles stop (`--combattest`, or alone with `LR_TEST=apc`).
pub(super) fn apc_tests(defs: &Defs) {
    let carriers: Vec<&str> = ["apc", "apc_amph", "apc_heavy", "apc_heavy3"].into_iter().filter(|c| defs.id(c).is_some()).collect();
    if carriers.is_empty() {
        return;
    }
    let faction = defs.playable_factions()[0] as u8;
    // A flat range, with a river across it (bed `bed` under the water) when given.
    let world_with = |bed: Option<f32>| -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(128, 4242, 2);
        map.water = 0.0;
        map.lakes.clear();
        map.lake_of.clear();
        map.feature_kinds = vec![];
        map.features = vec![];
        let side = map.vx();
        for (i, h) in map.heights.iter_mut().enumerate() {
            let x = (i % side) as f32 * CELL;
            *h = match bed {
                Some(bed) => ((x - 130.0).abs() * 0.7 - 6.0).clamp(bed, 2.0),
                None => 2.0,
            };
        }
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        (app, map)
    };
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, map, defs.id(name).expect("unit"), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        world.resource_mut::<Nav>().dirty = true;
        id
    };
    let order = |world: &mut World, owner: u8, ids: Vec<u32>, o: Order| world.resource_mut::<CommandQueue>().0.push((owner, Command::Orders { ids, orders: vec![o], queue: false }));
    let hp = |world: &mut World, id: u32| -> f32 { world.query::<(&Unit, &Health)>().iter(world).find(|(u, _)| u.id == id).map_or(0.0, |(_, h)| h.0) };
    let set_hp = |world: &mut World, id: u32, v: f32| {
        if let Some((_, mut h)) = world.query::<(&Unit, &mut Health)>().iter_mut(world).find(|(u, _)| u.id == id) {
            h.0 = v;
        }
    };
    let body = |world: &mut World, id: u32| -> Option<(V2, f32, bool)> { world.query::<(&Unit, &Body, Has<Hosted>)>().iter(world).find(|(u, ..)| u.id == id).map(|(_, b, h)| (b.pos, b.y, h)) };
    // 1. Six riflemen and an HMG tower fire at each carrier for 30 s; then an Overtaker's gun.
    for &name in &carriers {
        let full = defs.get(defs.id(name).unwrap()).hp;
        let (mut app, map) = world_with(None);
        let world = app.world_mut();
        let apc = spawn(world, &map, name, 0, v2(130.0, 128.0), 3.14);
        for i in 0..6 {
            spawn(world, &map, "trooper", 1, v2(118.0, 120.0 + i as f32 * 3.0), 0.0);
        }
        spawn(world, &map, "hmg_turret", 1, v2(150.0, 128.0), 3.14);
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        let left = hp(world, apc);
        let (mut app, map) = world_with(None);
        let world = app.world_mut();
        let apc = spawn(world, &map, name, 0, v2(130.0, 128.0), 1.57);
        spawn(world, &map, "overtaker", 1, v2(130.0, 110.0), 1.57);
        // On its own it would drive out of the gun's reach (`sim::tactics`).
        world.resource_mut::<CommandQueue>().0.push((0, Command::HoldGround { ids: vec![apc], on: true }));
        let mut killed = None;
        for t in 0..1200u32 {
            world.run_schedule(SimTick);
            if hp(world, apc) <= 0.0 {
                killed = Some(t as f32 / 10.0);
                break;
            }
        }
        println!("== {name} ({full:.0} hp) under small arms: 6 riflemen + an HMG tower for 30 s leave it {left:.0} hp; an Overtaker kills it in {killed:?} s");
        assert!(left > full * 0.2 && killed.is_some(), "small arms barely scratch an armoured carrier, a tank gun does not");
    }

    // 1b. Two AT troopers fire missiles at each heavy carrier for 60 s: reactive armor takes the edge off.
    //     And its roof machine gun against three riflemen.
    for &name in carriers.iter().filter(|c| !defs.get(defs.id(c).unwrap()).weapons.is_empty()) {
        let (mut app, map) = world_with(None);
        let world = app.world_mut();
        let apc = spawn(world, &map, name, 0, v2(135.0, 129.0), 3.14);
        set_hp(world, apc, 1.0e5);
        for i in 0..2 {
            let at = spawn(world, &map, "at_trooper", 1, v2(100.0, 125.0 + i as f32 * 6.0), 0.0);
            set_hp(world, at, 1.0e6);
        }
        for _ in 0..600 {
            world.run_schedule(SimTick);
        }
        let lost = 1.0e5 - hp(world, apc);
        let (mut app, map) = world_with(None);
        let world = app.world_mut();
        spawn(world, &map, name, 0, v2(130.0, 128.0), 3.14);
        let men: Vec<u32> = (0..3).map(|i| spawn(world, &map, "trooper", 1, v2(112.0, 124.0 + i as f32 * 4.0), 0.0)).collect();
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        let dead = men.iter().filter(|&&m| hp(world, m) <= 0.0).count();
        println!("== {name}: 2 AT troopers in 60 s take {lost:.0} hp (reactive armor: {}); its machine gun kills {dead} of 3 riflemen in 30 s", defs.get(defs.id(name).unwrap()).reactive.is_some());
        assert!(dead > 0, "a carrier's machine gun kills riflemen");
    }

    // 2. Destroyed with four riflemen inside: they bail out, hurt.
    let (mut app, map) = world_with(None);
    let world = app.world_mut();
    let apc = spawn(world, &map, carriers[0], 0, v2(130.0, 128.0), 0.0);
    let men: Vec<u32> = (0..4).map(|i| spawn(world, &map, "trooper", 0, v2(124.0, 124.0 + i as f32 * 2.5), 0.0)).collect();
    order(world, 0, men.clone(), Order::Load(apc));
    for _ in 0..300 {
        world.run_schedule(SimTick);
        if men.iter().all(|&m| body(world, m).is_some_and(|b| b.2)) {
            break;
        }
    }
    let boarded = men.iter().filter(|&&m| body(world, m).is_some_and(|b| b.2)).count();
    world.resource_mut::<CommandQueue>().0.push((0, Command::SelfDestruct { ids: vec![apc] }));
    for _ in 0..20 {
        world.run_schedule(SimTick);
    }
    let out = men.iter().filter(|&&m| body(world, m).is_some_and(|b| !b.2)).count();
    println!("== {} destroyed with {boarded} riflemen inside: {out} bail out", carriers[0]);
    assert!(boarded == 4 && out == 4, "infantry bail out of a destroyed carrier");

    // 2b. A land factory queues the carrier with a loadout: the riders are built after it, inside,
    //     and it leaves with them aboard; the whole job is paid (transport + riders).
    let (mut app, map) = world_with(None);
    let world = app.world_mut();
    let fac = spawn(world, &map, "land_factory", 0, v2(100.0, 100.0), 0.0);
    {
        let mut game = world.resource_mut::<Game>();
        let p = &mut game.players[0];
        p.mass = 5000.0;
        p.energy = 50000.0;
        p.max_mass = 5000.0;
        p.max_energy = 50000.0;
    }
    let fac_def = defs.id("land_factory").unwrap();
    let host = defs.id(carriers[0]).unwrap();
    let cap = defs.get(host).transport.as_ref().map_or(0, |t| t.capacity) as usize;
    let rider = defs.id("trooper").unwrap();
    let cargo = vec![rider; cap];
    assert!(loadout_ok(defs, fac_def, host, &cargo), "the land factory fills its own carrier with riflemen");
    assert!(!loadout_ok(defs, fac_def, host, &vec![rider; cap + 1]), "no more riders than the carrier holds");
    world.run_schedule(SimTick);
    let mut paid = 0.0;
    let mut last_mass = world.resource::<Game>().players[0].mass;
    world.resource_mut::<CommandQueue>().0.push((0, Command::ProduceLoaded { factory: fac, def: host, cargo: cargo.clone(), count: 1 }));
    let mut out_at = None;
    for t in 0..6000 {
        world.run_schedule(SimTick);
        // Real mass taken (income added back; `spend_m` shows demand during a stall).
        let pl = &world.resource::<Game>().players[0];
        paid += last_mass - pl.mass + pl.income_m * DT;
        last_mass = pl.mass;
        let left = world.query::<(&Unit, Has<Hosted>)>().iter(world).find(|(u, h)| u.def == host && !h).map(|(u, _)| u.id);
        if let Some(c) = left {
            out_at = Some((c, t));
            break;
        }
    }
    let (c, t) = out_at.expect("the filled carrier leaves the factory");
    let aboard = world.query::<(&Unit, &Hosted)>().iter(world).filter(|(u, h)| h.0 == c && u.def == rider).count();
    let want = defs.get(host).cost.mass + cap as f32 * defs.get(rider).cost.mass;
    println!("== {} queued with {cap} riflemen: out after {:.0} s with {aboard} aboard, ~{paid:.0} mass paid (job {want:.0})", carriers[0], t as f32 * DT);
    assert!(aboard == cap, "the carrier comes out with its loadout aboard");
    assert!(paid > want * 0.9 && paid < want * 1.1, "the job costs the transport and its riders");

    // 3. Rivers 2.5 and 6 deep: the Slavuta floats across both, an Overtaker cannot.
    let Some(&amph) = carriers.iter().find(|c| defs.get(defs.id(c).unwrap()).mv.amphibious) else { return };
    for (bed, crosses) in [(-2.5f32, true), (-6.0, true)] {
        let (mut app, map) = world_with(Some(bed));
        let world = app.world_mut();
        let apc = spawn(world, &map, amph, 0, v2(100.0, 128.0), 0.0);
        let tank = spawn(world, &map, "overtaker", 0, v2(100.0, 140.0), 0.0);
        order(world, 0, vec![apc], Order::Move(v2(160.0, 128.0)));
        order(world, 0, vec![tank], Order::Move(v2(160.0, 140.0)));
        let mut lowest = f32::MAX;
        for _ in 0..600 {
            world.run_schedule(SimTick);
            lowest = lowest.min(body(world, apc).map_or(f32::MAX, |b| b.1));
        }
        let (ax, tx) = (body(world, apc).unwrap().0.x, body(world, tank).unwrap().0.x);
        println!("== River with its bed at {bed}: {amph} at x {ax:.0} (lowest {lowest:.1}, water 0), Overtaker at x {tx:.0} (goal 160)");
        assert!(tx < 130.0, "an Overtaker does not drive into the river");
        if crosses {
            assert!(ax > 155.0 && lowest > -0.1, "an amphibious carrier floats across the river on its surface");
        } else {
            assert!(ax < 130.0, "a river 6 deep stops an amphibious carrier");
        }
    }
    // 4. Ctrl-orders (`Command::Pace`): a carrier, a tank and a trooper side by side move in step.
    {
        let (mut app, map) = world_with(None);
        let world = app.world_mut();
        let ids: Vec<u32> = ["apc", "overtaker", "trooper"].iter().enumerate().map(|(i, n)| spawn(world, &map, n, 0, v2(60.0, 110.0 + i as f32 * 10.0), 0.0)).collect();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: ids.clone(), orders: (0..3).map(|i| Order::Move(v2(200.0, 110.0 + i as f32 * 10.0))).collect(), queue: false }));
        world.resource_mut::<CommandQueue>().0.push((0, Command::Pace { ids: ids.clone() }));
        for _ in 0..150 {
            world.run_schedule(SimTick);
        }
        let xs: Vec<f32> = ids.iter().map(|id| body(world, *id).unwrap().0.x).collect();
        let spread = xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min);
        println!("== Pace: after 15 s carrier / Overtaker / trooper at x {:.0} / {:.0} / {:.0} (spread {spread:.1})", xs[0], xs[1], xs[2]);
        assert!(spread < 3.0 && xs[2] > 70.0, "units ordered with Ctrl move at the slowest one's speed");
        for _ in 0..1200 {
            world.run_schedule(SimTick);
        }
        let paces: Vec<f32> = world.query::<(&Unit, &Mover)>().iter(world).filter(|(u, _)| ids.contains(&u.id)).map(|(_, m)| m.pace).collect();
        assert!(paces.iter().all(|p| *p == 0.0), "the pace ends with the orders");
    }
}

/// Scavengers on every kind of reclaimable, reviving a building, and a commander killed inside a
/// transport (`--combattest`, or alone with `LR_TEST=scavenger`).
pub(super) fn scavenger_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    let mut app = headless(defs.clone());
    let mut map = MapData::generate(128, 4242, 2);
    map.heights.iter_mut().for_each(|h| *h = 2.0);
    map.feature_kinds = vec!["pine".into(), "rock".into()];
    map.features = vec![];
    for k in 0..4 {
        map.features.push(Feature { kind: 0, pos: v2(150.0 + k as f32 * 2.5, 100.0), yaw: 0.0, scale: 1.0 });
    }
    map.features.push(Feature { kind: 1, pos: v2(154.0, 104.0), yaw: 0.0, scale: 1.0 });
    map.rebuild_blocked();
    let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
    setup_game(app.world_mut(), map.clone(), &setup);
    let world = app.world_mut();
    for p in world.resource_mut::<Game>().players.iter_mut() {
        p.energy = 100000.0;
        p.max_energy = 100000.0;
        p.max_mass = 100000.0;
    }
    let spawn = |world: &mut World, name: &str, owner: u8, pos: V2| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, &map, defs.id(name).expect("unit"), owner, pos, 0.0, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        world.resource_mut::<Nav>().dirty = true;
        id
    };
    let order = |world: &mut World, ids: Vec<u32>, o: Order| world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids, orders: vec![o], queue: false }));
    let mill = spawn(world, "windmill", 1, v2(100.0, 60.0));
    let tank = spawn(world, "crony", 1, v2(110.0, 60.0));
    let scav = spawn(world, "scavenger", 0, v2(100.0, 80.0));
    world.resource_mut::<CommandQueue>().0.push((1, Command::SelfDestruct { ids: vec![mill, tank] }));
    for _ in 0..40 {
        world.run_schedule(SimTick);
    }
    let wrecks: Vec<(u32, longrange::data::DefId, f32)> = world.query::<&Wreck>().iter(world).filter(|w| w.piece <= 0.0).map(|w| (w.id, w.def, w.mass)).collect();
    let pieces = world.query::<&Wreck>().iter(world).filter(|w| w.piece > 0.0).count();
    let wid = |name: &str| wrecks.iter().find(|w| w.1 == defs.id(name).unwrap()).map(|w| w.0);
    // 1. Revive the windmill's wreck, then the tank's.
    let (mw, tw) = (wid("windmill").expect("windmill wreck"), wid("crony").expect("tank wreck"));
    order(world, vec![scav], Order::Revive(mw));
    world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![scav], orders: vec![Order::Revive(tw)], queue: true }));
    let mut back: [Option<u32>; 2] = [None; 2];
    for t in 0..3000u32 {
        world.run_schedule(SimTick);
        world.resource_mut::<Game>().players[0].mass = 5000.0;
        for (u, uc) in world.query::<(&Unit, Has<UnderConstruction>)>().iter(world) {
            for (k, name) in ["windmill", "crony"].iter().enumerate() {
                if u.owner == 0 && !uc && defs.get(u.def).id == *name && back[k].is_none() {
                    back[k] = Some(t);
                }
            }
        }
        if back.iter().all(|b| b.is_some()) {
            break;
        }
    }
    // 2. One area reclaim takes the debris, the trees and the rock.
    world.resource_mut::<Game>().players[0].mass = 0.0;
    let mass0 = 0.0;
    order(world, vec![scav], Order::ReclaimArea { pos: v2(125.0, 85.0), radius: 45.0 });
    let mut cleared = None;
    for t in 0..4000u32 {
        world.run_schedule(SimTick);
        let left_f = world.resource::<Features>().list.iter().filter(|f| f.left > 0.0).count();
        let left_w = world.query::<&Wreck>().iter(world).count();
        if left_f == 0 && left_w == 0 {
            cleared = Some(t);
            break;
        }
    }
    let gained = world.resource::<Game>().players[0].mass - mass0;
    println!("== Scavenger: windmill wreck revived after {:?} ticks, tank wreck after {:?} (wrecks {}, debris pieces {pieces}).  Area reclaim of debris + 4 pines + a rock done after {cleared:?} ticks, {gained:.0} mass", back[0], back[1], wrecks.len());
    assert!(back.iter().all(|b| b.is_some()) && cleared.is_some(), "scavenger");

    // 3. Teamwork: two scavengers on one area revive work on the same wreck when it is close, a
    // third one assisting the first helps with whatever it does, an engineer cannot help revive.
    let t1 = spawn(world, "crony", 1, v2(60.0, 150.0));
    let t2 = spawn(world, "crony", 1, v2(67.0, 150.0));
    world.resource_mut::<CommandQueue>().0.push((1, Command::SelfDestruct { ids: vec![t1, t2] }));
    for _ in 0..40 {
        world.run_schedule(SimTick);
    }
    let sa = spawn(world, "scavenger", 0, v2(58.0, 170.0));
    let sb = spawn(world, "scavenger", 0, v2(72.0, 172.0));
    let sc = spawn(world, "scavenger", 0, v2(50.0, 175.0));
    let eng = spawn(world, "engineer", 0, v2(64.0, 170.0));
    order(world, vec![sa, sb], Order::ReviveArea { pos: v2(63.0, 150.0), radius: 10.0 });
    order(world, vec![sc], Order::Assist(sa));
    let work_of = |world: &mut World, id: u32| world.query::<(&Unit, &Builder)>().iter(world).find(|(u, _)| u.id == id).map_or(0, |(_, b)| b.work);
    let (mut shared, mut helped, mut eng_worked, mut eng_order) = (false, false, false, false);
    let mut revived = None;
    for t in 0..3000u32 {
        world.run_schedule(SimTick);
        world.resource_mut::<Game>().players[0].mass = 5000.0;
        let (wa, wb, wc) = (work_of(world, sa), work_of(world, sb), work_of(world, sc));
        shared |= wa != 0 && wa == wb;
        helped |= wa != 0 && wa == wc;
        // The engineer is told to assist whatever revival site exists.
        let site = world.query::<(&Unit, Has<UnderConstruction>)>().iter(world).find(|(u, uc)| u.owner == 0 && *uc && defs.get(u.def).id == "crony").map(|(u, _)| u.id);
        if let (Some(s), false) = (site, eng_order) {
            order(world, vec![eng], Order::Assist(s));
            eng_order = true;
        }
        eng_worked |= site.map_or(false, |s| work_of(world, eng) == s);
        let n = world.query::<(&Unit, Has<UnderConstruction>)>().iter(world).filter(|(u, uc)| u.owner == 0 && !*uc && defs.get(u.def).id == "crony").count();
        if n >= 3 {
            revived = Some(t);
            break;
        }
    }
    println!("== Scavenger teamwork: both wrecks revived after {revived:?} ticks; two on one revival: {shared}, assisting scavenger helped: {helped}, engineer helped revive: {eng_worked}");
    assert!(revived.is_some() && shared && helped && !eng_worked, "scavenger teamwork");

    // 4. A commander riding in a transport aircraft dies with it, and so does its side.
    let com = world.query::<&Unit>().iter(world).find(|u| u.owner == 0 && defs.factions[faction as usize].commander == Some(u.def)).map(|u| u.id).expect("commander");
    let cpos = world.query::<(&Unit, &Body)>().iter(world).find(|(u, _)| u.id == com).map(|(_, b)| b.pos).unwrap();
    let apc = spawn(world, "air_transport", 0, cpos + v2(4.0, 0.0));
    order(world, vec![com], Order::Load(apc));
    let mut boarded = false;
    for _ in 0..300u32 {
        world.run_schedule(SimTick);
        boarded = world.query::<&Hosted>().iter(world).any(|h| h.0 == apc);
        if boarded {
            break;
        }
    }
    world.resource_mut::<CommandQueue>().0.push((0, Command::SelfDestruct { ids: vec![apc] }));
    for _ in 0..20 {
        world.run_schedule(SimTick);
    }
    let alive = world.resource::<Game>().players[0].alive;
    let com_left = world.query::<&Unit>().iter(world).any(|u| u.id == com);
    println!("== Commander in a transport aircraft: boarded {boarded}; APC destroyed -> commander still there: {com_left}, player alive: {alive}");
    assert!(boarded && !com_left && !alive, "commander in a transport");
}

/// Cover behind trees, rocks and wrecks, infantry looking for it, and infantry in buildings
/// (`--combattest`, or alone with `LR_TEST=infantry`); also the mortar hold.
pub(super) fn infantry_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    // A flat test range with the given trees and rocks: (feature type, position).
    let world_with = |features: &[(&str, V2)]| -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(128, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.feature_kinds = vec![];
        map.features = vec![];
        for (kind, pos) in features {
            let k = match map.feature_kinds.iter().position(|x| x == kind) {
                Some(k) => k,
                None => {
                    map.feature_kinds.push(kind.to_string());
                    map.feature_kinds.len() - 1
                }
            };
            map.features.push(Feature { kind: k as u16, pos: *pos, yaw: 0.0, scale: 1.0 });
        }
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        for p in app.world_mut().resource_mut::<Game>().players.iter_mut() {
            p.energy = 100000.0;
            p.max_energy = 100000.0;
        }
        (app, map)
    };
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, map, defs.id(name).expect("unit"), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        world.resource_mut::<Nav>().dirty = true;
        id
    };
    let order = |world: &mut World, owner: u8, ids: Vec<u32>, o: Order| world.resource_mut::<CommandQueue>().0.push((owner, Command::Orders { ids, orders: vec![o], queue: false }));
    let hp = |world: &mut World, id: u32| -> f32 { world.query::<(&Unit, &Health)>().iter(world).find(|(u, _)| u.id == id).map_or(0.0, |(_, h)| h.0) };
    let set_hp = |world: &mut World, id: u32, v: f32| {
        if let Some((_, mut h)) = world.query::<(&Unit, &mut Health)>().iter_mut(world).find(|(u, _)| u.id == id) {
            h.0 = v;
        }
    };
    let body = |world: &mut World, id: u32| -> Option<(V2, bool)> { world.query::<(&Unit, &Body, Has<Hosted>)>().iter(world).find(|(u, ..)| u.id == id).map(|(_, b, h)| (b.pos, h)) };
    let owner_of = |world: &mut World, id: u32| -> Option<u8> { world.query::<&Unit>().iter(world).find(|u| u.id == id).map(|u| u.owner) };

    // 0. Reactive armor: two AT troopers fire at a Maul for 60 s, with its charges and with them
    // used up; then an engineer repairs it to full and the charges come back.
    if defs.id("bastion").is_some() {
        let charges = |world: &mut World, id: u32| world.query::<(&Unit, &Reactive)>().iter(world).find(|(u, _)| u.id == id).map(|(_, r)| r.0);
        let mut lost = [0.0f32; 2];
        let mut left = [0u8; 2];
        for (k, era) in [true, false].into_iter().enumerate() {
            let (mut app, map) = world_with(&[]);
            let world = app.world_mut();
            let tank = spawn(world, &map, "bastion", 1, v2(135.0, 129.0), 3.14);
            set_hp(world, tank, 1.0e5);
            if !era {
                for (u, mut r) in world.query::<(&Unit, &mut Reactive)>().iter_mut(world) {
                    if u.id == tank {
                        r.0 = 0;
                    }
                }
            }
            for i in 0..2 {
                let at = spawn(world, &map, "at_trooper", 0, v2(100.0, 125.0 + i as f32 * 6.0), 0.0);
                set_hp(world, at, 1.0e6);
            }
            for _ in 0..600 {
                world.run_schedule(SimTick);
            }
            lost[k] = 1.0e5 - hp(world, tank);
            left[k] = charges(world, tank).unwrap_or(0);
        }
        // Repair: a damaged Maul with no charges left, an engineer next to it.
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let tank = spawn(world, &map, "bastion", 0, v2(130.0, 129.0), 0.0);
        let full = defs.get(defs.id("bastion").unwrap()).reactive.map_or(0, |r| r.charges);
        let start_hp = defs.get(defs.id("bastion").unwrap()).hp * 0.6;
        set_hp(world, tank, start_hp);
        for (u, mut r) in world.query::<(&Unit, &mut Reactive)>().iter_mut(world) {
            if u.id == tank {
                r.0 = 0;
            }
        }
        let eng = spawn(world, &map, "engineer2", 0, v2(124.0, 129.0), 0.0);
        order(world, 0, vec![eng], Order::Assist(tank));
        for _ in 0..1500 {
            world.run_schedule(SimTick);
        }
        let (hp_after, back) = (hp(world, tank), charges(world, tank).unwrap_or(0));
        println!("== Reactive armor: 2 AT troopers on a Maul for 60 s take {:.0} hp with its {full} charges ({} left), {:.0} without; repaired from {start_hp:.0} to {hp_after:.0} hp, charges back to {back}", lost[0], left[0], lost[1]);
        assert!(left[0] == 0 && lost[0] < lost[1], "reactive armor stops part of the missile damage");
        assert!(hp_after >= defs.get(defs.id("bastion").unwrap()).hp && back == full, "a full repair replaces the reactive armor");
    }

    // Repair lockout: an engineer repairs a damaged Maul; one hit stops that for `rules.repair_lockout`
    // seconds (and starts the time again with every further hit); with the lobby option
    // `Game.repair_under_fire` the repair goes on at once.
    if let Some(tank_def) = defs.id("bastion") {
        let lockout = defs.rules.repair_lockout;
        let mut report = String::new();
        for under_fire in [false, true] {
            let (mut app, map) = world_with(&[]);
            let world = app.world_mut();
            world.resource_mut::<Game>().repair_under_fire = under_fire;
            let tank = spawn(world, &map, "bastion", 0, v2(130.0, 129.0), 0.0);
            set_hp(world, tank, defs.get(tank_def).hp * 0.5);
            let eng = spawn(world, &map, "engineer2", 0, v2(124.0, 129.0), 0.0);
            order(world, 0, vec![eng], Order::Assist(tank));
            for _ in 0..30 {
                world.run_schedule(SimTick);
            }
            let before = hp(world, tank);
            world.resource_mut::<Effects>().damage.push((tank, 20.0, 0, NOBODY));
            for _ in 0..2 {
                world.run_schedule(SimTick);
            }
            let hit = hp(world, tank);
            // Just inside the lockout (a second of margin each side), then just after it.
            let ticks = (lockout / DT) as usize;
            for _ in 0..ticks - 12 {
                world.run_schedule(SimTick);
            }
            let inside = hp(world, tank);
            // A second hit restarts the lockout.
            world.resource_mut::<Effects>().damage.push((tank, 20.0, 0, NOBODY));
            for _ in 0..ticks - 12 {
                world.run_schedule(SimTick);
            }
            let again = hp(world, tank);
            for _ in 0..30 {
                world.run_schedule(SimTick);
            }
            let after = hp(world, tank);
            report += &format!("; repair under fire {}: hp {before:.0} -> hit {hit:.0} -> {inside:.0} inside the lockout -> {again:.0} after second hit -> {after:.0} once over", if under_fire { "on" } else { "off" });
            assert!(before > defs.get(tank_def).hp * 0.5, "the engineer repairs before the hit");
            if under_fire {
                assert!(inside > hit + 1.0, "with repair under fire on, repairs go on while hit");
            } else {
                assert!(inside <= hit + 0.01, "no repair inside the lockout after a hit ({hit} -> {inside})");
                assert!(again <= inside - 0.5, "a second hit restarts the lockout ({inside} -> {again})");
                assert!(after > again + 1.0, "repair resumes once the lockout is over ({again} -> {after})");
            }
        }
        println!("== Repair lockout ({lockout:.0} s){report}");
    }

    // Counter-battery radar: a Pike shells a tank 90 away; the tank's side has a radar car 80
    // beyond it, out of reach of the Pike itself but covering where its shells come down.
    if defs.id("pike").is_some() && defs.id("radar_car").is_some() {
        let mut found = [None; 2];
        for (k, on) in [true, false].into_iter().enumerate() {
            let (mut app, map) = world_with(&[]);
            let world = app.world_mut();
            world.resource_mut::<Defs>().rules.counter_battery = on;
            let pike = spawn(world, &map, "pike", 0, v2(30.0, 128.0), 0.0);
            spawn(world, &map, "radar_car", 0, v2(34.0, 134.0), 0.0);
            let tank = spawn(world, &map, "overtaker", 1, v2(120.0, 128.0), 3.14);
            set_hp(world, tank, 1.0e6);
            spawn(world, &map, "radar_car", 1, v2(200.0, 128.0), 3.14);
            for t in 0..600 {
                world.run_schedule(SimTick);
                let traced = world.query::<(&Unit, &Intel)>().iter(world).any(|(u, i)| u.id == pike && i.radar & 2 != 0);
                if traced && found[k].is_none() {
                    found[k] = Some(t as f32 / 10.0);
                }
            }
        }
        println!("== Counter-battery: a Pike firing into enemy radar cover is found after {}; with the rule off {}", found[0].map_or("never".to_string(), |s| format!("{s:.1} s")), found[1].map_or("never".to_string(), |s| format!("after {s:.1} s")));
        assert!(found[0].is_some() && found[1].is_none(), "counter-battery radar finds the gun only with the rule on");
    }

    // 1. A boulder between a tank and its target 10 in front of it: the tank does not shoot
    // through it (line of fire) but steps aside a little to get a clear shot, and shells sent through it
    // anyway (ground fire at the target) lose part of their damage to it, which never wears it away.
    let mut lost = [0.0f32; 4];
    let mut left = 1.0;
    let (mut stepped, mut gap) = (0.0f32, 0.0f32);
    for (k, (rock, ground)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
        // (Ground fire: right in front of the target, so every shell flies through it.)
        let boulder = [("boulder", v2(if ground { 146.0 } else { 140.0 }, 100.0))];
        let (mut app, map) = world_with(if rock { &boulder[..] } else { &[] });
        let world = app.world_mut();
        let tank = spawn(world, &map, "crony", 0, v2(100.0, 100.0), 0.0);
        // Radar sees through the rock (sight does not).
        spawn(world, &map, "radar_car", 0, v2(96.0, 106.0), 0.0);
        let target = spawn(world, &map, "overtaker", 1, v2(150.0, 100.0), 3.14);
        set_hp(world, target, 1.0e6);
        if ground {
            order(world, 0, vec![tank], Order::AttackGround { pos: v2(150.0, 100.0), radius: 0.5 });
        }
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        lost[k] = 1.0e6 - hp(world, target);
        if rock && ground {
            left = world.resource::<Features>().list[0].left;
        }
        if rock && !ground {
            let p = world.query::<(&Unit, &Body)>().iter(world).find(|(u, _)| u.id == tank).map(|(_, b)| b.pos).unwrap();
            (stepped, gap) = (p.dist(v2(100.0, 100.0)), p.dist(v2(150.0, 100.0)));
        }
    }
    println!("== Cover: a Crony with an Overtaker 50 away for 30 s does {:.0} damage in the open, {:.0} with a boulder in between (stepped {:.1} aside, {:.0} from the target); ground fire at it {:.0} in the open, {:.0} through the boulder ({:.0}% of the boulder left)", lost[0], lost[1], stepped, gap, lost[2], lost[3], left * 100.0);
    assert!(lost[0] > 0.0 && lost[1] > lost[0] * 0.3 && stepped > 1.0 && stepped < 30.0 && gap > 30.0, "a tank behind cover steps aside to shoot");
    assert!(lost[2] > 0.0 && lost[3] > 0.0 && lost[3] < lost[2] * 0.7 && left >= 1.0, "cover soaks shots and is not worn away");

    // 1b. Armor angle: a Crony shelling an Overtaker for 30 s that faces it, shows it its side, or
    // turns its back on it.
    {
        let mut lost = [0.0f32; 3];
        for (k, yaw) in [std::f32::consts::PI, std::f32::consts::FRAC_PI_2, 0.0].into_iter().enumerate() {
            let (mut app, map) = world_with(&[]);
            let world = app.world_mut();
            let gun = spawn(world, &map, "crony", 0, v2(100.0, 129.0), 0.0);
            set_hp(world, gun, 1.0e6);
            spawn(world, &map, "radar_car", 0, v2(96.0, 135.0), 0.0);
            let target = spawn(world, &map, "overtaker", 1, v2(150.0, 129.0), yaw);
            set_hp(world, target, 1.0e6);
            for _ in 0..300 {
                world.run_schedule(SimTick);
            }
            lost[k] = 1.0e6 - hp(world, target);
        }
        let r = &defs.rules;
        println!("== Armor angle: a Crony shelling an Overtaker for 30 s does {:.0} head on, {:.0} to its side, {:.0} from behind (rules {}/{}/{})", lost[0], lost[1], lost[2], r.armor_front, r.armor_side, r.armor_rear);
        assert!(lost[0] > 0.0 && lost[0] < lost[1] && lost[1] < lost[2], "armor angle");
    }

    // 1b2. Splash: a Crony (its blast widened to 4 for the test) shelling an Overtaker with another
    // Overtaker and a Trooper 2.5 away on either side.
    {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let crony = defs.id("crony").unwrap();
        world.resource_mut::<Defs>().units[crony as usize].weapons[0].radius = 4.0;
        let gun = spawn(world, &map, "crony", 0, v2(100.0, 129.0), 0.0);
        set_hp(world, gun, 1.0e6);
        spawn(world, &map, "radar_car", 0, v2(96.0, 135.0), 0.0);
        let target = spawn(world, &map, "overtaker", 1, v2(150.0, 129.0), std::f32::consts::FRAC_PI_2);
        let tank = spawn(world, &map, "overtaker", 1, v2(150.0, 131.5), std::f32::consts::FRAC_PI_2);
        let man = spawn(world, &map, "trooper", 1, v2(150.0, 126.5), 0.0);
        for id in [target, tank, man] {
            set_hp(world, id, 1.0e6);
        }
        order(world, 0, vec![gun], Order::Attack(target));
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        let [a, b, c] = [target, tank, man].map(|id| 1.0e6 - hp(world, id));
        let r = &defs.rules;
        println!("== Splash: a Crony (blast 4) shelling an Overtaker for 30 s does {a:.0} to it, {b:.0} to the Overtaker beside it, {c:.0} to the Trooper beside it (rules splash {} / armored {})", r.splash_direct, r.splash_armored);
        assert!(a > 0.0 && c > 0.0 && c < a * 0.4 && b < c, "splash is much less than a direct hit, and less again on armor");
    }

    // 1c. Line of fire: a Crony does not shell a neutral house, nor (with friendly fire) an own
    // tank, standing between it and the nearest enemy; it shoots another enemy in the clear.
    for (blocker, owner) in [("house", NEUTRAL), ("overtaker", 0)] {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        world.resource_mut::<Defs>().rules.friendly_fire = owner == 0;
        // The staged targets stay put (`sim::tactics` would have them run from the gun).
        world.resource_mut::<Defs>().rules.tactics = false;
        let gun = spawn(world, &map, "crony", 0, v2(100.0, 129.0), 0.0);
        set_hp(world, gun, 1.0e6);
        spawn(world, &map, "radar_car", 0, v2(96.0, 135.0), 0.0);
        let wall = spawn(world, &map, blocker, owner, v2(125.0, 129.0), 0.0);
        set_hp(world, wall, 1.0e6);
        let hidden = spawn(world, &map, "radar_car", 1, v2(150.0, 129.0), 0.0);
        let open = spawn(world, &map, "radar_car", 1, v2(140.0, 170.0), 0.0);
        set_hp(world, hidden, 1.0e6);
        set_hp(world, open, 1.0e6);
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        let (lost_wall, lost_hidden, lost_open) = (1.0e6 - hp(world, wall), 1.0e6 - hp(world, hidden), 1.0e6 - hp(world, open));
        println!(
            "== Line of fire: a Crony with {blocker} (owner {owner}) in front of the nearest enemy, 30 s: {blocker} lost {lost_wall:.0}, enemy behind it {lost_hidden:.0}, enemy in the clear {lost_open:.0}"
        );
        assert!(lost_wall < 1.0 && lost_open > 0.0, "line of fire past a {blocker}");
    }

    // 1d. Engineers before buildings: a Crony shelling a windmill switches to an engineer that
    // comes into reach further away, and leaves the windmill alone while the engineer is there.
    {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let gun = spawn(world, &map, "crony", 0, v2(100.0, 129.0), 0.0);
        set_hp(world, gun, 1.0e6);
        spawn(world, &map, "radar_car", 0, v2(96.0, 135.0), 0.0);
        // Shell holes would sink the engineer out of the line of fire.
        world.resource_mut::<Defs>().rules.craters = false;
        let mill = spawn(world, &map, "windmill", 1, v2(135.0, 129.0), 0.0);
        set_hp(world, mill, 1.0e6);
        for _ in 0..150 {
            world.run_schedule(SimTick);
        }
        let before = 1.0e6 - hp(world, mill);
        let eng = spawn(world, &map, "engineer", 1, v2(150.0, 150.0), 0.0);
        set_hp(world, eng, 1.0e6);
        // A shell already in the air may still land on the windmill.
        for _ in 0..40 {
            world.run_schedule(SimTick);
        }
        let mid = 1.0e6 - hp(world, mill);
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        let (mill_lost, eng_lost) = (1.0e6 - hp(world, mill) - mid, 1.0e6 - hp(world, eng));
        println!("== Engineers first: a Crony did {before:.0} to a windmill in 15 s; with an engineer further off, 30 s: windmill {mill_lost:.0}, engineer {eng_lost:.0}");
        assert!(before > 0.0 && mill_lost < 1.0 && eng_lost > 0.0, "engineers are shot before buildings");
    }

    // 2. An idle trooper moves behind the nearest tree, away from the enemy it can see.
    {
        let tree = v2(128.0, 104.0);
        let (mut app, map) = world_with(&[("oak", tree)]);
        let world = app.world_mut();
        let t = spawn(world, &map, "trooper", 0, v2(130.0, 100.0), 0.0);
        let enemy = spawn(world, &map, "crony", 1, v2(166.0, 100.0), 3.14);
        set_hp(world, t, 1.0e6);
        set_hp(world, enemy, 1.0e6);
        for _ in 0..150 {
            world.run_schedule(SimTick);
        }
        let (p, _) = body(world, t).unwrap();
        let behind = (tree - v2(166.0, 100.0)).norm().dot((p - tree).norm());
        println!("== Infantry cover: trooper went from (130,100) to ({:.1},{:.1}), {:.1} from the oak, on its far side: {:.2} (1 = straight behind)", p.x, p.y, p.dist(tree), behind);
        assert!(p.dist(tree) < 3.0 && behind > 0.9, "infantry cover");
    }

    // 3b. Storming an occupied house: infantry fight the enemy infantry inside at the door and walk
    // in when it is cleared. Riflemen beat AT/SAM troopers inside; the defenders win an even fight.
    // `from`: how far west of the house the stormers start (6 = at the door, so only the
    // close-quarters fight counts; further out the defenders shoot at them on the way in).
    // `attack`: the stormers get an attack order on the house instead of a load order (they storm it all the same).
    // A field bunker or watch tower the enemy built is held and stormed the same way.
    for (inside, storm, n_in, n_out, from, want_taken, attack, building) in [
        ("at_trooper", "trooper", 1, 1, 6.0, Some(true), false, "house"),
        ("at_trooper", "trooper", 2, 2, 6.0, Some(true), false, "house"),
        ("sam_trooper", "trooper", 2, 2, 6.0, Some(true), false, "house"),
        ("trooper", "at_trooper", 1, 1, 6.0, Some(false), false, "house"),
        ("trooper", "trooper", 1, 1, 6.0, Some(false), false, "house"),
        ("trooper", "trooper", 1, 2, 6.0, Some(true), false, "house"),
        ("at_trooper", "trooper", 2, 3, 40.0, None, false, "house"),
        ("at_trooper", "trooper", 2, 2, 6.0, Some(true), true, "house"),
        ("at_trooper", "trooper", 2, 2, 6.0, Some(true), false, "field_bunker"),
        ("at_trooper", "trooper", 1, 2, 6.0, Some(true), true, "watch_tower"),
    ] {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let house = spawn(world, &map, building, if building == "house" { NEUTRAL } else { 1 }, v2(129.0, 129.0), 0.0);
        let held: Vec<u32> = (0..n_in).map(|k| spawn(world, &map, inside, 1, v2(140.0, 126.0 + k as f32 * 2.0), 3.14)).collect();
        order(world, 1, held.clone(), Order::Load(house));
        for _ in 0..80 {
            world.run_schedule(SimTick);
        }
        let in_before = held.iter().filter(|id| body(world, **id).map_or(false, |b| b.1)).count();
        let men: Vec<u32> = (0..n_out).map(|k| spawn(world, &map, storm, 0, v2(129.0 - from, 127.0 + k as f32 * 1.5), 0.0)).collect();
        order(world, 0, men.clone(), if attack { Order::Attack(house) } else { Order::Load(house) });
        let mut done_at = None;
        for t in 0..400 {
            world.run_schedule(SimTick);
            if done_at.is_none() && owner_of(world, house) == Some(0) {
                done_at = Some(t);
            }
        }
        let left_in = held.iter().filter(|id| body(world, **id).is_some()).count();
        let ours_in = men.iter().filter(|id| body(world, **id).map_or(false, |b| b.1)).count();
        let hps: Vec<f32> = men.iter().map(|id| hp(world, *id)).collect();
        println!(
            "== Storm from {from}{}: {n_out} {storm} vs {in_before}/{n_in} {inside} in a {building}: defenders left {left_in}, stormers inside {ours_in} (hp {hps:.0?}), house owner {:?} after {:?} s",
            if attack { " (attack order)" } else { "" },
            owner_of(world, house),
            done_at.map(|t| (t + 1) as f32 / 10.0)
        );
        assert!(in_before == n_in, "storm setup");
        match want_taken {
            Some(true) => assert!(left_in == 0 && ours_in > 0 && owner_of(world, house) == Some(0), "storm should take the house"),
            Some(false) => assert!(left_in > 0 && ours_in == 0 && owner_of(world, house) == Some(1), "storm should fail"),
            None => {}
        }
    }

    // 3b2. Infantry capture (lobby option, Cossacks style): troopers take an enemy building over
    // while no armed enemy stands near it; never a factory or an unarmed garrison (house: entered or
    // stormed), and nothing with the option off. Turrets are taken too, so is an empty bunker (a held
    // one is stormed first). No order is needed: idle troopers and
    // troopers on a plain move or attack-move take what they stand near (`how`: 0 Capture order, 1 idle,
    // 2 move past it, 3 attack-move past it).
    for (target, on, guard, how, want) in [
        ("radar_tower", false, false, 0, false),
        ("radar_tower", true, false, 0, true),
        ("land_factory", true, false, 0, false),
        ("radar_tower", true, true, 0, false),
        ("radar_tower", true, false, 1, true),
        ("radar_tower", false, false, 1, false),
        ("radar_tower", true, true, 1, false),
        ("radar_tower", true, false, 2, true),
        ("radar_tower", true, false, 3, true),
        ("land_factory", true, false, 1, false),
        ("house", true, false, 1, false),
        ("bunker", true, false, 1, true),
        ("bunker", true, false, 2, true),
        ("aa_turret", true, false, 0, true),
        ("gauss_turret", true, false, 1, true),
        ("crony_emplacement", true, false, 1, true),
    ] {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        world.resource_mut::<Game>().infantry_capture = on;
        let b = spawn(world, &map, target, 1, v2(129.0, 129.0), 0.0);
        if guard {
            spawn(world, &map, "overtaker", 1, v2(136.0, 129.0), 3.14);
        }
        let x0 = if how == 1 { 119.0 } else { 110.0 };
        let men: Vec<u32> = (0..3).map(|k| spawn(world, &map, "trooper", 0, v2(x0, 127.0 + k as f32 * 1.5), 0.0)).collect();
        match how {
            0 => order(world, 0, men.clone(), Order::Capture(b)),
            2 => order(world, 0, men.clone(), Order::Move(v2(160.0, 129.0))),
            3 => order(world, 0, men.clone(), Order::AttackMove(v2(160.0, 129.0))),
            _ => {}
        }
        let mut done_at = None;
        for t in 0..400 {
            world.run_schedule(SimTick);
            if done_at.is_none() && owner_of(world, b) == Some(0) {
                done_at = Some(t);
            }
        }
        let alive = men.iter().filter(|id| body(world, **id).is_some()).count();
        println!(
            "== Infantry capture ({}{}, {}): 3 troopers on a {target}: owner {:?} after {:?} s, {alive} troopers left",
            if on { "on" } else { "off" },
            if guard { ", guarded by an Overtaker" } else { "" },
            ["ordered", "idle", "moving", "attack-moving"][how],
            owner_of(world, b),
            done_at.map(|t| (t + 1) as f32 / 10.0)
        );
        assert!((owner_of(world, b) == Some(0)) == want, "infantry capture");
    }

    // 3c. Limited ammunition: an AT trooper with `ammo` missiles against five Pike mortars kills
    // that many at most, then falls silent while its side has no mass; given mass, it rearms one
    // round per `rearm` seconds and fires again (the round may only damage a tank, not kill it).
    if let Some(w) = defs.id("at_trooper").and_then(|d| defs.get(d).weapons.first()).filter(|w| w.ammo > 0) {
        let rounds = w.ammo;
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let set_mass = |world: &mut World, m: f32| {
            let p = &mut world.resource_mut::<Game>().players[0];
            p.mass = m;
            p.max_mass = m.max(1.0);
        };
        // The commander's income would pay for rearming: paused, it earns nothing.
        let own: Vec<u32> = world.query::<&Unit>().iter(world).filter(|u| u.owner == 0).map(|u| u.id).collect();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Pause { ids: own, on: true }));
        let at = spawn(world, &map, "at_trooper", 0, v2(100.0, 129.0), 0.0);
        set_hp(world, at, 1.0e6);
        let tanks: Vec<u32> = (0..5).map(|k| spawn(world, &map, "pike", 1, v2(132.0, 121.0 + k as f32 * 4.0), 3.14)).collect();
        for _ in 0..2000 {
            set_mass(world, 0.0);
            world.run_schedule(SimTick);
        }
        let killed = tanks.iter().filter(|id| body(world, **id).is_none()).count();
        let fired = world.query::<(&Unit, &Weapons)>().iter(world).find(|(u, _)| u.id == at).map_or(0, |(_, w)| w.list[0].fired);
        println!("== Ammunition: an AT trooper with {rounds} missiles vs 5 Pike mortars for 200 s, no mass: fired {fired}, killed {killed}");
        assert!(fired == rounds && killed <= rounds as usize, "limited ammunition");
        if w.rearm > 0.0 && killed < tanks.len() {
            let left_hp = |world: &mut World| -> f32 {
                let mut sum = 0.0;
                for id in &tanks {
                    if body(world, *id).is_some() {
                        sum += hp(world, *id);
                    }
                }
                sum
            };
            let hp_before = left_hp(world);
            let mut spent = 0.0;
            for _ in 0..((w.rearm * 10.0) as u32 + 300) {
                set_mass(world, 100.0);
                world.run_schedule(SimTick);
                let p = &world.resource::<Game>().players[0];
                spent += 100.0 + p.income_m * 0.1 - p.mass;
            }
            let killed2 = tanks.iter().filter(|id| body(world, **id).is_none()).count();
            let hp_after = left_hp(world);
            println!(
                "== Rearm: {:.0} s with mass: {spent:.0} mass spent ({:.0} per round), {} more killed, hp of the rest {hp_before:.0} -> {hp_after:.0}",
                w.rearm + 30.0,
                w.rearm_mass,
                killed2 - killed
            );
            assert!(spent >= w.rearm_mass * 0.99 && spent <= w.rearm_mass * 2.0 + 1.0 && (killed2 > killed || hp_after < hp_before - 1.0), "rearming");
        }
    }

    // 3. Troopers occupy a neutral house, fire from it, leave it, and are thrown out when it falls.
    {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let house = spawn(world, &map, "house", NEUTRAL, v2(129.0, 129.0), 0.0);
        let cap = defs.get(defs.id("house").unwrap()).transport.as_ref().map_or(0, |t| t.capacity) as usize;
        let men: Vec<u32> = (0..cap).map(|k| spawn(world, &map, "trooper", 0, v2(110.0 + k as f32 * 2.0, 120.0), 0.0)).collect();
        order(world, 0, men.clone(), Order::Load(house));
        for _ in 0..200 {
            world.run_schedule(SimTick);
        }
        let inside = men.iter().filter(|id| body(world, **id).map_or(false, |b| b.1)).count();
        let held = owner_of(world, house);
        // An enemy tank drives up: the infantry inside shoot it, the house takes the return fire.
        let tank = spawn(world, &map, "overtaker", 1, v2(140.0, 129.0), 3.14);
        set_hp(world, tank, 1.0e6);
        set_hp(world, house, 1.0e6);
        let house_hp = hp(world, house);
        for _ in 0..200 {
            world.run_schedule(SimTick);
        }
        let dealt = 1.0e6 - hp(world, tank);
        let men_hp: f32 = men.iter().map(|id| hp(world, *id)).sum();
        let house_lost = house_hp - hp(world, house);
        world.query::<(&Unit, &mut Health)>().iter_mut(world).filter(|(u, _)| u.id == tank).for_each(|(_, mut h)| h.0 = -1.0);
        set_hp(world, house, 1.0e6);
        // Out again, to a spot west of the house.
        order(world, 0, vec![house], Order::Unload { pos: v2(110.0, 129.0), radius: 4.0, occupy: false });
        for _ in 0..150 {
            world.run_schedule(SimTick);
        }
        let out = men.iter().filter(|id| body(world, **id).map_or(false, |b| !b.1 && b.0.dist(v2(110.0, 129.0)) < 7.0)).count();
        let freed = owner_of(world, house);
        // In again, then the house is destroyed.
        order(world, 0, men.clone(), Order::Load(house));
        for _ in 0..200 {
            world.run_schedule(SimTick);
        }
        let again = men.iter().filter(|id| body(world, **id).map_or(false, |b| b.1)).count();
        set_hp(world, house, -1.0);
        for _ in 0..20 {
            world.run_schedule(SimTick);
        }
        let out_now: Vec<u32> = men.iter().copied().filter(|id| body(world, *id).map_or(false, |b| !b.1)).collect();
        let thrown: Vec<f32> = out_now.iter().map(|id| hp(world, *id)).collect();
        println!("== Garrison: {inside} of {cap} troopers in the house (owner now {held:?}); in 20 s they did {dealt:.0} damage to a tank, the house lost {house_lost:.0} hp, troopers' hp {men_hp:.0}");
        println!("   unloaded {out} at the spot (house owner then {freed:?}); in again {again}; house destroyed: {} thrown out with hp {:?}", thrown.len(), thrown);
        let full = defs.get(defs.id("trooper").unwrap()).hp;
        // The men inside take a small share of the hits on the house (rules.garrison_damage).
        let all = full * cap as f32;
        assert!(inside == cap && held == Some(0) && dealt > 0.0 && house_lost > 0.0 && men_hp < all - 0.01 && men_hp > all * 0.5, "garrison");
        assert!(out == cap && freed == Some(NEUTRAL) && again == cap && thrown.len() == cap && thrown.iter().all(|h| *h > 0.0 && *h < full * 0.7), "garrison exit");
    }

    // 3c. AT Troopers (weapon `hold`) fire from inside a building: the set-up hold must not be blocked
    // by the speed and goal they had when they walked in.
    {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let house = spawn(world, &map, "house", NEUTRAL, v2(129.0, 129.0), 0.0);
        let men: Vec<u32> = (0..2).map(|k| spawn(world, &map, "at_trooper", 0, v2(110.0, 124.0 + k as f32 * 3.0), 0.0)).collect();
        order(world, 0, men.clone(), Order::Load(house));
        for _ in 0..200 {
            world.run_schedule(SimTick);
        }
        let inside = men.iter().filter(|id| body(world, **id).map_or(false, |b| b.1)).count();
        let tank = spawn(world, &map, "overtaker", 1, v2(150.0, 129.0), 3.14);
        set_hp(world, tank, 1.0e6);
        for _ in 0..300 {
            world.run_schedule(SimTick);
        }
        let dealt = 1.0e6 - hp(world, tank);
        println!("== AT from a building: {inside} of 2 AT troopers inside, {dealt:.0} damage to a tank in 30 s");
        assert!(inside == 2 && dealt > 0.0, "AT trooper fires from a building");
    }

    // 4. A mortar (weapon `hold`) stays put after firing and does not fire on the move; a new order cuts the
    // hold short, so it drives off at once.
    {
        let (mut app, map) = world_with(&[]);
        let world = app.world_mut();
        let pike = spawn(world, &map, "pike", 0, v2(100.0, 100.0), 0.0);
        spawn(world, &map, "radar_car", 0, v2(96.0, 106.0), 0.0);
        let target = spawn(world, &map, "overtaker", 1, v2(160.0, 100.0), 3.14);
        set_hp(world, target, 1.0e6);
        let hold = defs.get(defs.id("pike").unwrap()).weapons[0].hold;
        let state = |world: &mut World| -> (V2, f32) { world.query::<(&Unit, &Body, &Mover)>().iter(world).find(|(u, ..)| u.id == pike).map(|(_, b, m)| (b.pos, m.hold)).unwrap() };
        let mut fired = None;
        for t in 0..300 {
            world.run_schedule(SimTick);
            if state(world).1 > 0.0 {
                fired = Some(t);
                break;
            }
        }
        // Ordered away right after the first shot; the target stays in range the whole drive.
        let dest = v2(100.0, 160.0);
        order(world, 0, vec![pike], Order::Move(dest));
        let (start, _) = state(world);
        let (mut waited, mut on_move, mut arrived, mut prev) = (None::<u32>, 0, None, state(world).1);
        for t in 0..600 {
            world.run_schedule(SimTick);
            let (pos, h) = state(world);
            if waited.is_none() && pos.dist(start) > 0.05 {
                waited = Some(t);
            }
            if h > prev && arrived.is_none() {
                on_move += 1;
            }
            prev = h;
            if arrived.is_none() && pos.dist(dest) < 1.0 {
                arrived = Some(t);
            }
            if arrived.map_or(false, |a| t > a + 100) {
                break;
            }
        }
        let after = prev > 0.0 || {
            let mut any = false;
            for _ in 0..50 {
                world.run_schedule(SimTick);
                any |= state(world).1 > 0.0;
            }
            any
        };
        println!("== Mortar hold ({hold}s): first shot after {fired:?} ticks, ordered away then, started moving after {waited:?} ticks; shots while driving {on_move}; arrived after {arrived:?}, firing again there: {after}");
        let w = waited.unwrap_or(u32::MAX) as f32 / 10.0;
        assert!(fired.is_some() && w < hold - 0.25 && on_move == 0 && arrived.is_some() && after, "mortar hold");
    }
}

/// Mines (`MineDef`): who lays them, spacing, damage, what sets them off, radar, paths round known
/// ones, sappers defusing them (`--combattest`, or alone with `LR_TEST=mines`).
pub(super) fn mine_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    let new_world = || -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(128, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.feature_kinds = vec![];
        map.features = vec![];
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        for p in app.world_mut().resource_mut::<Game>().players.iter_mut() {
            p.energy = 100000.0;
            p.max_energy = 100000.0;
            p.mass = 10000.0;
            p.max_mass = 10000.0;
        }
        (app, map)
    };
    let id_of = |name: &str| defs.id(name).expect("unit");
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, map, id_of(name), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        world.resource_mut::<Nav>().dirty = true;
        id
    };
    let hp = |world: &mut World, id: u32| -> f32 { world.query::<(&Unit, &Health)>().iter(world).find(|(u, _)| u.id == id).map_or(0.0, |(_, h)| h.0) };
    let pos_of = |world: &mut World, id: u32| -> V2 { world.query::<(&Unit, &Body)>().iter(world).find(|(u, _)| u.id == id).map_or(v2(0.0, 0.0), |(_, b)| b.pos) };
    let alive = |world: &mut World, id: u32| -> bool { world.query::<(&Unit, &Health)>().iter(world).any(|(u, h)| u.id == id && h.0 > 0.0) };
    let run = |world: &mut World, n: u32| (0..n).for_each(|_| world.run_schedule(SimTick));
    let order = |world: &mut World, id: u32, o: Order| world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![id], orders: vec![o], queue: false }));
    let (at, ap) = (id_of("at_mine"), id_of("ap_mine"));

    // 1. Who lays them.
    let layers = |d: longrange::data::DefId| -> Vec<&str> { defs.units.iter().filter(|u| u.builds.contains(&d)).map(|u| u.id.as_str()).collect() };
    println!("== Mines: AT laid by {:?}, AP by {:?}", layers(at), layers(ap));
    assert!(layers(at).contains(&"engineer2") && !layers(at).contains(&"engineer") && layers(ap).contains(&"engineer"), "who lays mines");

    // 2. Spacing: nothing else is built next to a mine, but another mine may lie in its ring (scattered fields, chain
    // explosions, `can_place`); units cross the cells.
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let m = spawn(world, &map, "at_mine", 1, v2(121.0, 101.0), 0.0);
        run(world, 1);
        let occ = world.resource::<Nav>().occ.clone();
        let next = can_place(defs, &map, &occ, at, v2(123.0, 101.0));
        let two = can_place(defs, &map, &occ, at, v2(125.0, 101.0));
        let bags = can_place(defs, &map, &occ, id_of("sandbags"), v2(121.0, 103.0));
        let open = [v2(121.0, 101.0), v2(123.0, 103.0)].iter().all(|p| passable(world.resource::<Nav>().at(&map, *p)));
        println!("== Mine spacing: next cell {next}, two cells on {two}, sandbags beside it {bags}, cells passable {open}");
        assert!(next && two && !bags && open && alive(world, m), "mine spacing");
    }

    // 3. Damage: an AT mine takes about half a Crony and most of an Overtaker; infantry walk over it.
    // An AP mine takes about half a trooper and hurts the men beside him; tanks drive over it.
    let drive = |name: &str, mine: &str, extra: Option<&str>| -> (f32, f32, bool, f32) {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let m = spawn(world, &map, mine, 1, v2(121.0, 101.0), 0.0);
        let u = spawn(world, &map, name, 0, v2(110.0, 101.0), 0.0);
        let mate = extra.map(|e| spawn(world, &map, e, 0, v2(110.0, 102.6), 0.0));
        run(world, 1);
        order(world, u, Order::Move(v2(135.0, 101.0)));
        if let Some(x) = mate {
            order(world, x, Order::Move(v2(135.0, 102.6)));
        }
        // Lowest hit points seen (troopers heal by themselves).
        let (mut low, mut low_mate) = (f32::MAX, f32::MAX);
        for _ in 0..200 {
            run(world, 1);
            low = low.min(hp(world, u));
            low_mate = low_mate.min(mate.map_or(f32::MAX, |x| hp(world, x)));
        }
        let full = defs.get(id_of(name)).hp;
        (low / full, mate.map_or(1.0, |_| low_mate / defs.get(id_of(extra.unwrap())).hp), alive(world, m), pos_of(world, u).x)
    };
    let crony = drive("crony", "at_mine", None);
    let over = drive("overtaker", "at_mine", None);
    let walk = drive("trooper", "at_mine", None);
    let men = drive("trooper", "ap_mine", Some("trooper"));
    let tank_ap = drive("crony", "ap_mine", None);
    println!("== Mine damage: Crony {:.2} left (mine gone {}), Overtaker {:.2}, trooper over AT {:.2} (mine there {}), trooper on AP {:.2} + mate {:.2}, Crony over AP {:.2} (mine there {})", crony.0, !crony.2, over.0, walk.0, walk.2, men.0, men.1, tank_ap.0, tank_ap.2);
    assert!((0.4..0.6).contains(&crony.0) && !crony.2, "AT mine on a Crony");
    assert!(over.0 > 0.0 && over.0 < 0.25 && !over.2, "AT mine on an Overtaker");
    assert!(walk.0 >= 1.0 && walk.2 && walk.3 > 130.0, "infantry do not set off AT mines");
    assert!((0.4..0.6).contains(&men.0) && men.1 < 1.0 && tank_ap.0 >= 1.0 && tank_ap.2, "AP mine");

    // 4. Never on radar; seen from close by only, after a second.
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let m = spawn(world, &map, "at_mine", 1, v2(121.0, 101.0), 0.0);
        spawn(world, &map, "radar_tower", 0, v2(121.0, 140.0), 0.0);
        let car = spawn(world, &map, "overtaker", 0, v2(121.0, 113.0), 0.0);
        run(world, 30);
        let intel = |world: &mut World| world.query::<(&Unit, &Intel)>().iter(world).find(|(u, _)| u.id == m).map(|(_, i)| (i.seen & 1 != 0, i.radar & 1 != 0)).unwrap();
        let far = intel(world);
        // Up to 4 from it (5 seen from), still: seen after the spotting second.
        world.query::<(&Unit, &mut Body)>().iter_mut(world).find(|(u, _)| u.id == car).unwrap().1.pos = v2(121.0, 105.0);
        run(world, 4);
        let first = intel(world);
        run(world, 12);
        let later = intel(world);
        let known = world.query::<(&Unit, &Known)>().iter(world).find(|(u, _)| u.id == m).map_or(0, |(_, k)| k.0);
        println!("== Mine spotting: from 12 seen/radar {far:?}, from 4 at once {first:?}, after 1.6 s {later:?}, remembered by {known:b}");
        assert!(!far.0 && !far.1 && !first.0 && later.0 && !later.1 && known & 1 != 0, "mine spotting");
    }

    // 5. A side that knows a mine paths round it (and never sets it off); one that does not drives onto it.
    for knows in [false, true] {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let m = spawn(world, &map, "at_mine", 1, v2(121.0, 101.0), 0.0);
        if knows {
            world.query::<(&Unit, &mut Known)>().iter_mut(world).find(|(u, _)| u.id == m).unwrap().1 .0 |= 1;
        }
        let u = spawn(world, &map, "crony", 0, v2(105.0, 101.0), 0.0);
        run(world, 1);
        order(world, u, Order::Move(v2(137.0, 101.0)));
        run(world, 250);
        let (h, p) = (hp(world, u), pos_of(world, u));
        println!("== Mine known {knows}: Crony at {:.1},{:.1} with {:.0} hp, mine there {}", p.x, p.y, h, alive(world, m));
        assert!(p.dist(v2(137.0, 101.0)) < 2.0, "arrives");
        assert!(if knows { h >= defs.get(id_of("crony")).hp && alive(world, m) } else { !alive(world, m) }, "paths round known mines");
    }

    // 6. Sappers: an idle engineer walks up to an enemy mine it sees and defuses it, unharmed; an area
    // reclaim takes the mine before the wreck beside it.
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let m = spawn(world, &map, "at_mine", 1, v2(121.0, 101.0), 0.0);
        let e = spawn(world, &map, "engineer2", 0, v2(114.0, 101.0), 0.0);
        run(world, 150);
        let gone = !alive(world, m);
        println!("== Sapper: idle engineer defused the mine {gone}, engineer hp {:.0}", hp(world, e));
        assert!(gone && hp(world, e) >= defs.get(id_of("engineer2")).hp, "idle sapper defuses");

        let m2 = spawn(world, &map, "ap_mine", 1, v2(131.0, 111.0), 0.0);
        let mut game = world.resource::<Game>().clone();
        {
            let mut commands = world.commands();
            let id = game.alloc();
            spawn_wreck(&mut commands, Wreck { id, def: id_of("crony"), mass: 50.0, pos: v2(127.0, 109.0), y: 2.0, yaw: 0.0, ..Default::default() });
        }
        world.insert_resource(game);
        world.flush();
        // A tank beside it makes the mine out (AP mines do not go off under tanks).
        spawn(world, &map, "overtaker", 0, v2(131.0, 108.0), 0.0);
        run(world, 20);
        order(world, e, Order::ReclaimArea { pos: v2(129.0, 110.0), radius: 6.0 });
        let mut first: Option<&str> = None;
        for _ in 0..300 {
            run(world, 1);
            let wreck = world.query::<&Wreck>().iter(world).count() > 0;
            if first.is_none() {
                if !alive(world, m2) {
                    first = Some("mine");
                } else if !wreck {
                    first = Some("wreck");
                }
            }
        }
        println!("== Area reclaim over a mine: first gone {first:?}");
        assert!(first == Some("mine"), "area reclaim defuses mines first");
    }
}


/// Field works: sandbags, trenches, the field bunker and the watch tower
/// (`--combattest`, or alone with `LR_TEST=fieldworks`).
pub(super) fn fieldwork_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    let new_world = || -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(128, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.feature_kinds = vec![];
        map.features = vec![];
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        for p in app.world_mut().resource_mut::<Game>().players.iter_mut() {
            p.energy = 100000.0;
            p.max_energy = 100000.0;
            p.mass = 10000.0;
            p.max_mass = 10000.0;
        }
        (app, map)
    };
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, map, defs.id(name).expect("unit"), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        world.resource_mut::<Nav>().dirty = true;
        id
    };
    let hp = |world: &mut World, id: u32| -> f32 { world.query::<(&Unit, &Health)>().iter(world).find(|(u, _)| u.id == id).map_or(0.0, |(_, h)| h.0) };
    let set_hp = |world: &mut World, id: u32, v: f32| {
        if let Some((_, mut h)) = world.query::<(&Unit, &mut Health)>().iter_mut(world).find(|(u, _)| u.id == id) {
            h.0 = v;
        }
    };
    let body = |world: &mut World, id: u32| -> Option<(V2, f32, bool)> { world.query::<(&Unit, &Body, Has<Hosted>)>().iter(world).find(|(u, ..)| u.id == id).map(|(_, b, h)| (b.pos, b.y, h)) };
    let run = |world: &mut World, n: u32| (0..n).for_each(|_| world.run_schedule(SimTick));
    let id_of = |name: &str| defs.id(name).expect("unit");

    // 1. Only the combat engineers (Mk2, Mk3) build them.
    let works = ["sandbags", "trench", "field_bunker", "watch_tower"];
    let builders: Vec<&str> = defs.units.iter().filter(|u| works.iter().all(|w| u.builds.contains(&id_of(w)))).map(|u| u.id.as_str()).collect();
    let some: Vec<&str> = defs.units.iter().filter(|u| works.iter().any(|w| u.builds.contains(&id_of(w)))).map(|u| u.id.as_str()).collect();
    println!("== Field works: built by {builders:?}");
    assert!(builders == ["engineer2", "engineer3"] && some == builders, "who builds field works");

    // 2. An Engineer Mk2 builds a line of trench; the ground goes down, stays passable, and stays down
    // when the trench is destroyed.
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let sparky = spawn(world, &map, "engineer2", 0, v2(120.0, 101.0), 0.0);
        let spots: Vec<V2> = (0..4).map(|k| v2(127.0 + k as f32 * 2.0, 101.0)).collect();
        for (k, p) in spots.iter().enumerate() {
            world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![sparky], orders: vec![Order::Build { def: id_of("trench"), pos: *p }], queue: k > 0 }));
        }
        run(world, 600);
        let trenches: Vec<(u32, V2, f32, bool)> = world.query::<(&Unit, &Body, Has<UnderConstruction>)>().iter(world).filter(|(u, ..)| u.def == id_of("trench")).map(|(u, b, uc)| (u.id, b.pos, b.y, !uc)).collect();
        let floor = world.resource::<MapData>().h(spots[1]);
        let free = spots.iter().all(|p| passable(world.resource::<Nav>().at(world.resource::<MapData>(), *p)));
        println!("== Trench: {} of 4 pieces built, floor {:.2} below the ground, pieces stand at {:.2}, cells passable: {free}", trenches.iter().filter(|t| t.3).count(), 2.0 - floor, 2.0 - trenches.first().map_or(0.0, |t| t.2));
        assert!(trenches.len() == 4 && trenches.iter().all(|t| t.3) && (2.0 - floor - 0.8).abs() < 0.01 && free, "trench line");
        assert!(trenches.iter().all(|t| (t.2 - floor).abs() < 0.01), "trench pieces follow the ground");
        assert!(world.query::<&Unit>().iter(world).filter(|u| u.def == id_of("trench")).all(|u| u.owner == NEUTRAL), "finished field works are neutral");
        // A second work cannot go on top of one.
        assert!(!can_place(defs, world.resource::<MapData>(), &world.resource::<Nav>().occ, id_of("sandbags"), spots[0]), "works do not stack");
        for t in &trenches {
            set_hp(world, t.0, -1.0);
        }
        run(world, 5);
        let left = world.query::<&Unit>().iter(world).filter(|u| u.def == id_of("trench")).count();
        let after = world.resource::<MapData>().h(spots[1]);
        let wrecks = world.query::<&Wreck>().iter(world).count();
        println!("== Trench destroyed: {left} pieces left, {wrecks} wrecks, the ground is still {:.2} lower", 2.0 - after);
        assert!(left == 0 && wrecks == 0 && (after - floor).abs() < 0.01, "a destroyed trench leaves its ditch");
    }

    // 2b. Lobby option "infantry dig in": two troopers in one cell and one alone dig trench pieces
    // under themselves, free; with the option off the order is refused.
    let mut spent_off = (0.0f32, 0.0f32);
    for on in [false, true] {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        world.resource_mut::<Game>().dig_in = on;
        let men = [spawn(world, &map, "trooper", 0, v2(121.0, 101.0), 0.0), spawn(world, &map, "trooper", 0, v2(121.6, 101.4), 0.0), spawn(world, &map, "trooper", 0, v2(131.0, 101.0), 0.0)];
        let (m0, e0) = { let p = &world.resource::<Game>().players[0]; (p.mass, p.energy) };
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: men.to_vec(), orders: vec![Order::DigIn], queue: false }));
        let secs = defs.rules.dig_in_secs;
        run(world, (secs * 10.0 * 0.5) as u32 + 15);
        let done = |world: &mut World| -> Vec<V2> { world.query::<(&Unit, &Body, Has<UnderConstruction>)>().iter(world).filter(|(u, _, uc)| u.def == id_of("trench") && !uc).map(|(_, b, _)| b.pos).collect() };
        let half = done(world);
        run(world, (secs * 10.0 * 0.5) as u32 + 10);
        let full = done(world);
        let idle = world.query::<(&Unit, &Orders)>().iter(world).filter(|(u, o)| men.contains(&u.id) && o.0.is_empty()).count();
        let (m1, e1) = { let p = &world.resource::<Game>().players[0]; (p.mass, p.energy) };
        println!("== Dig in (option {on}): {} piece(s) done at half time, {} at full time, {idle} of 3 men idle, mass {:+.0} energy {:+.0}", half.len(), full.len(), m1 - m0, e1 - e0);
        if on {
            assert!(half.len() == 1 && half[0].dist(v2(121.0, 101.0)) < 1.5 && full.len() == 2 && idle == 3, "infantry dig in");
            // (Storage clamps the start resources the same in both runs.)
            assert!((m1 - m0 - spent_off.0).abs() < 0.5 && (e1 - e0 - spent_off.1).abs() < 0.5, "digging in is free");
        } else {
            assert!(full.is_empty(), "dig in refused while the option is off");
            spent_off = (m1 - m0, e1 - e0);
        }
    }

    // 3. Cover: a trooper under fire from three enemy troopers for 30 s, in the open, in a trench
    // and behind sandbags. The work takes what the trooper does not, and wears down.
    let mut lost = [0.0f32; 3];
    let mut work_left = [1.0f32; 3];
    let mut fired = [0.0f32; 3];
    for (k, work) in [None, Some("trench"), Some("sandbags")].into_iter().enumerate() {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let at = v2(131.0, 101.0);
        // Sandbags stand between the trooper and the enemy to the east. They are the enemy's own:
        // sandbags shelter every side.
        let w = work.map(|n| if n == "sandbags" { spawn(world, &map, n, 1, at + v2(2.0, 0.0), 0.0) } else { spawn(world, &map, n, 0, at, 0.0) });
        if let Some(w) = w {
            set_hp(world, w, 1.0e5);
        }
        let t = spawn(world, &map, "trooper", 0, at, 0.0);
        set_hp(world, t, 1.0e6);
        let foes: Vec<u32> = (0..3).map(|i| spawn(world, &map, "trooper", 1, v2(142.0, 97.0 + i as f32 * 4.0), 3.14)).collect();
        for f in &foes {
            set_hp(world, *f, 1.0e6);
        }
        run(world, 300);
        lost[k] = 1.0e6 - hp(world, t);
        fired[k] = foes.iter().map(|f| 1.0e6 - hp(world, *f)).sum();
        if let Some(w) = w {
            work_left[k] = 1.0e5 - hp(world, w);
        }
        let (p, ..) = body(world, t).unwrap();
        assert!(p.dist(at) < 1.0, "the trooper stays in its cover ({:.1},{:.1})", p.x, p.y);
    }
    println!("== Field cover: a trooper shot at for 30 s loses {:.0} hp in the open, {:.0} in a trench (the trench {:.0}), {:.0} behind sandbags (the sandbags {:.0}); it deals {:.0} / {:.0} / {:.0}", lost[0], lost[1], work_left[1], lost[2], work_left[2], fired[0], fired[1], fired[2]);
    assert!(lost[0] > 0.0 && lost[1] > 0.0 && lost[1] < lost[0] * 0.6 && work_left[1] > 0.0, "trench cover");
    assert!(lost[2] > 0.0 && lost[2] < lost[0] * 0.7 && work_left[2] > 0.0, "sandbag cover");
    assert!(fired[1] > fired[0] * 0.7 && fired[2] > fired[0] * 0.7, "troopers fire out of their cover");

    // 3b. Fighting for a trench: 4 troopers hold a line of 4 trench pieces (or the same spot in the
    // open), riflemen attack-move onto them from 50 away. Prints who is left after 60 s.
    // `trench_fight(n, dug)` -> (defenders left, attackers left, attackers standing in the trench).
    let trench_fight = |n: usize, dug: bool, storm: bool| -> (usize, usize, usize) {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let line: Vec<V2> = (0..4).map(|k| v2(131.0, 97.0 + k as f32 * 2.0)).collect();
        if dug {
            for p in &line {
                spawn(world, &map, "trench", 1, *p, 0.0);
            }
        }
        let held: Vec<u32> = line.iter().map(|p| spawn(world, &map, "trooper", 1, *p, 3.14)).collect();
        let men: Vec<u32> = (0..n).map(|k| spawn(world, &map, "trooper", 0, v2(81.0, 92.0 + k as f32 * 2.5), 0.0)).collect();
        // Storming: every attacker gets an attack order on one of the defenders, in turn (in the
        // open that is just an attack order).
        let orders: Vec<Order> = if storm { (0..n).map(|k| Order::Attack(held[k % held.len()])).collect() } else { vec![Order::AttackMove(v2(150.0, 101.0))] };
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: men.clone(), orders, queue: false }));
        run(world, 600);
        let alive = |world: &mut World, ids: &[u32]| ids.iter().filter(|id| body(world, **id).is_some()).count();
        let (d, a) = (alive(world, &held), alive(world, &men));
        let inside = men.iter().filter_map(|id| body(world, *id)).filter(|b| line.iter().any(|p| (b.0.x - p.x).abs() <= 1.0 && (b.0.y - p.y).abs() <= 1.0)).count();
        (d, a, inside)
    };
    for n in [4, 6, 8] {
        let open = trench_fight(n, false, false);
        let dug = trench_fight(n, true, false);
        let stormed = trench_fight(n, true, true);
        println!(
            "== Trench fight: {n} riflemen attack 4 riflemen, defenders/attackers left: in the open {}/{}; in a trench on attack-move {}/{}, storming it {}/{} ({} attackers then hold the trench)",
            open.0, open.1, dug.0, dug.1, stormed.0, stormed.1, stormed.2
        );
        if n == 6 {
            assert!(open.0 == 0 && dug.0 > 0, "a trench holds against 6 on attack-move");
            assert!(stormed.0 == 0 && stormed.2 > 0, "6 riflemen storm a trench 4 hold and take it");
        }
    }

    // 4. Idle infantry walk into a trench near by, one per piece, enemy or not.
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let pieces = [v2(131.0, 101.0), v2(133.0, 101.0)];
        for p in pieces {
            spawn(world, &map, "trench", 0, p, 0.0);
        }
        let men: Vec<u32> = (0..2).map(|i| spawn(world, &map, "trooper", 0, v2(127.0, 99.0 + i as f32 * 3.0), 0.0)).collect();
        run(world, 150);
        let at: Vec<V2> = men.iter().map(|m| body(world, *m).unwrap().0).collect();
        let filled = pieces.iter().filter(|p| at.iter().any(|a| a.dist(**p) < 0.6)).count();
        println!("== Trench: 2 idle troopers near 2 pieces stand in {filled} of them");
        assert!(filled == 2, "infantry man the trench");
    }

    // 4b. An idle trooper with enemies in sight walks behind a sandbag piece near by (anybody's).
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let bags = v2(131.0, 101.0);
        spawn(world, &map, "sandbags", 1, bags, 0.0);
        let t = spawn(world, &map, "trooper", 0, v2(125.0, 103.0), 0.0);
        set_hp(world, t, 1.0e6);
        let foes: Vec<u32> = (0..2).map(|i| spawn(world, &map, "trooper", 1, v2(145.0, 99.0 + i as f32 * 4.0), 3.14)).collect();
        for f in &foes {
            set_hp(world, *f, 1.0e6);
        }
        run(world, 150);
        let p = body(world, t).unwrap().0;
        println!("== Sandbag cover: an idle trooper under fire moved to ({:.1}, {:.1}), the sandbags stand at ({:.0}, {:.0})", p.x, p.y, bags.x, bags.y);
        assert!(p.x < bags.x - 1.0 && p.dist(bags) < 2.5, "infantry hide behind sandbags");
    }

    // 5. Bombed out: a mortar shelling sandbags and a trench destroys both.
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let spot = v2(171.0, 101.0);
        spawn(world, &map, "sandbags", 1, spot, 0.0);
        spawn(world, &map, "trench", 1, spot + v2(2.0, 0.0), 0.0);
        let pike = spawn(world, &map, "pike", 0, v2(111.0, 101.0), 0.0);
        let mut gone_at = None;
        for t in 0..3000 {
            // A ground order is over after a few volleys, so the mortar is told again every 6 s (a hair to
            // the side, so that it is a new order).
            if t % 60 == 0 {
                let pos = spot + v2(1.0 + 0.1 * ((t / 60) % 2) as f32, 0.0);
                world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![pike], orders: vec![Order::AttackGround { pos, radius: 0.0 }], queue: false }));
            }
            world.run_schedule(SimTick);
            if world.query::<&Unit>().iter(world).filter(|u| u.owner == 1 && defs.get(u.def).is_fieldwork()).count() == 0 {
                gone_at = Some(t);
                break;
            }
        }
        let h = world.resource::<MapData>().h(spot + v2(2.0, 0.0));
        println!("== Bombed out: a Pike Mortar destroys a sandbag piece and a trench piece in {:?} s; the ditch is {:.2} deep", gone_at.map(|t| t / 10), 2.0 - h);
        assert!(gone_at.is_some() && h < 2.0 - 0.75, "bombing out field works");
    }

    // 6. Bunker and watch tower take infantry; from the tower they see further.
    {
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let bunker = spawn(world, &map, "field_bunker", 0, v2(130.0, 130.0), 0.0);
        let tower = spawn(world, &map, "watch_tower", 0, v2(131.0, 141.0), 0.0);
        let a: Vec<u32> = (0..5).map(|i| spawn(world, &map, "trooper", 0, v2(124.0, 126.0 + i as f32 * 1.5), 0.0)).collect();
        let b: Vec<u32> = (0..3).map(|i| spawn(world, &map, "trooper", 0, v2(125.0, 139.0 + i as f32 * 1.5), 0.0)).collect();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: a.clone(), orders: vec![Order::Load(bunker)], queue: false }));
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: b.clone(), orders: vec![Order::Load(tower)], queue: false }));
        run(world, 150);
        let inside = |world: &mut World, ids: &[u32]| ids.iter().filter(|id| body(world, **id).map_or(false, |x| x.2)).count();
        let (n_bunker, n_tower) = (inside(world, &a), inside(world, &b));
        // An enemy tank beyond a trooper's own sight, inside the tower's.
        let vision = defs.get(id_of("trooper")).vision;
        let gain = defs.get(id_of("watch_tower")).roof_vision(&defs.rules);
        let far = spawn(world, &map, "overtaker", 1, v2(131.0 + vision * (1.0 + gain) * 0.5, 141.0), 3.14);
        run(world, 20);
        let seen = world.query::<(&Unit, &Intel)>().iter(world).find(|(u, _)| u.id == far).map_or(false, |(_, i)| i.seen & 1 != 0);
        println!("== Garrisons: {n_bunker} of 5 troopers in the field bunker, {n_tower} of 3 in the watch tower; a tank at {:.0} (trooper vision {vision:.0}, x{gain} from the tower) is seen: {seen}", vision * (1.0 + gain) * 0.5);
        assert!(n_bunker == 4 && n_tower == 2 && seen, "bunker and watch tower");
    }

    // 7. Like any building of the map, an empty field bunker the enemy built is nobody's: our
    // troopers walk in and it is ours while they hold it.
    {
        let owner_of = |world: &mut World, id: u32| -> Option<u8> { world.query::<&Unit>().iter(world).find(|u| u.id == id).map(|u| u.owner) };
        let (mut app, map) = new_world();
        let world = app.world_mut();
        let bunker = spawn(world, &map, "field_bunker", 1, v2(130.0, 130.0), 0.0);
        run(world, 5);
        let empty_owner = owner_of(world, bunker);
        let men: Vec<u32> = (0..2).map(|i| spawn(world, &map, "trooper", 0, v2(122.0, 128.0 + i as f32 * 1.5), 0.0)).collect();
        world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: men.clone(), orders: vec![Order::Load(bunker)], queue: false }));
        run(world, 150);
        let inside = men.iter().filter(|id| body(world, **id).map_or(false, |x| x.2)).count();
        println!("== Abandoned field bunker: enemy-built and empty, owner {empty_owner:?}; {inside} of 2 troopers walked in, owner {:?}", owner_of(world, bunker));
        assert!(empty_owner == Some(NEUTRAL) && inside == 2 && owner_of(world, bunker) == Some(0), "abandoned field bunker");
    }
}

/// Binoculars, spotting delay, buildings blocking sight (`--combattest`, or alone with `LR_TEST=binoculars`).
pub(super) fn binocular_tests(defs: &Defs) {
    if !defs.id("trooper").map_or(false, |t| defs.get(t).binoculars.is_some()) {
        println!("== Binoculars: the trooper has none in this data, skipped");
        return;
    }
    let faction = defs.playable_factions()[0] as u8;
    let flat = || -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(128, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.feature_kinds = vec![];
        map.features = vec![];
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        // The commanders wait in the far corners, out of binocular range of the test.
        let world = app.world_mut();
        let mut q = world.query::<(&Unit, &mut Body)>();
        for (_, mut b) in q.iter_mut(world) {
            b.pos = v2(if b.pos.x < 128.0 { 5.0 } else { 250.0 }, 250.0);
        }
        (app, map)
    };
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2, yaw: f32| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, map, defs.id(name).expect("unit"), owner, pos, yaw, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        world.resource_mut::<Nav>().dirty = true;
        id
    };
    let order = |world: &mut World, owner: u8, ids: Vec<u32>, o: Order| world.resource_mut::<CommandQueue>().0.push((owner, Command::Orders { ids, orders: vec![o], queue: false }));
    let set_hp = |world: &mut World, id: u32, v: f32| {
        if let Some((_, mut h)) = world.query::<(&Unit, &mut Health)>().iter_mut(world).find(|(u, _)| u.id == id) {
            h.0 = v;
        }
    };
    let body = |world: &mut World, id: u32| -> Option<(V2, bool)> { world.query::<(&Unit, &Body, Has<Hosted>)>().iter(world).find(|(u, ..)| u.id == id).map(|(_, b, h)| (b.pos, h)) };
    // A trooper does not see an enemy behind it beyond its vision, scans its front
    // and finds one there, locks on and keeps it in sight while it drives round to its side.
    {
        let (mut app, map) = flat();
        let world = app.world_mut();
        let intel = |world: &mut World, id: u32| -> Intel { world.query::<(&Unit, &Intel)>().iter(world).find(|(u, _)| u.id == id).map_or(Intel::default(), |(_, i)| *i) };
        let t = spawn(world, &map, "trooper", 0, v2(120.0, 150.0), 0.0);
        let behind = spawn(world, &map, "overtaker", 1, v2(20.0, 150.0), 0.0);
        set_hp(world, t, 1.0e6);
        set_hp(world, behind, 1.0e6);
        let mut behind_seen = 0;
        for _ in 0..150 {
            world.run_schedule(SimTick);
            behind_seen += (intel(world, behind).seen & 1 != 0) as u32;
        }
        let ahead = spawn(world, &map, "overtaker", 1, v2(230.0, 150.0), 3.14);
        set_hp(world, ahead, 1.0e6);
        let mut found = None;
        for k in 0..200 {
            world.run_schedule(SimTick);
            if found.is_none() && intel(world, ahead).seen & 1 != 0 {
                found = Some(k);
            }
        }
        let locked = intel(world, t).lock == ahead;
        // It drives to the trooper's right, 90 degrees off where the trooper faces (outside the scan).
        order(world, 1, vec![ahead], Order::Move(v2(120.0, 40.0)));
        let (mut kept, mut ticks) = (0, 0);
        for _ in 0..500 {
            world.run_schedule(SimTick);
            ticks += 1;
            kept += (intel(world, ahead).seen & 1 != 0) as u32;
        }
        let (end, _) = body(world, ahead).unwrap();
        let i = intel(world, t);
        println!("== Binoculars: enemy behind seen {behind_seen} of 150 ticks; enemy 110 ahead found after {found:?} ticks, locked {locked}; driving round to ({:.0},{:.0}) it stayed in sight {kept} of {ticks} ticks, binoculars at {:.0} deg, still locked {}", end.x, end.y, i.look.to_degrees(), i.lock == ahead);
        assert!(behind_seen == 0 && found.is_some() && locked && i.lock == ahead && intel(world, ahead).seen & 1 != 0 && kept > ticks * 9 / 10, "binoculars");
    }
    // Spotting delay: a tank in view is seen at once, walking infantry quickly, infantry that
    // keeps still only after its `spot_time`; out of view the progress is lost again.
    {
        let (mut app, map) = flat();
        let world = app.world_mut();
        let seen = |world: &mut World, id: u32| -> bool { world.query::<(&Unit, &Intel)>().iter(world).find(|(u, _)| u.id == id).map_or(false, |(_, i)| i.seen & 1 != 0) };
        let td = defs.get(defs.id("trooper").unwrap());
        let watcher = spawn(world, &map, "overtaker", 0, v2(120.0, 150.0), 0.0);
        let tank = spawn(world, &map, "overtaker", 1, v2(150.0, 140.0), 3.14);
        let still = spawn(world, &map, "trooper", 1, v2(150.0, 150.0), 3.14);
        let walker = spawn(world, &map, "trooper", 1, v2(150.0, 160.0), 3.14);
        for id in [watcher, tank, still, walker] {
            set_hp(world, id, 1.0e6);
        }
        order(world, 1, vec![walker], Order::Move(v2(150.0, 175.0)));
        let mut first = [None; 3];
        for k in 1..=200 {
            world.run_schedule(SimTick);
            for (n, id) in [tank, still, walker].into_iter().enumerate() {
                if first[n].is_none() && seen(world, id) {
                    first[n] = Some(k);
                }
            }
        }
        println!("== Spotting (trooper: {} s hiding, {} s moving): at 30 from an Overtaker the tank is seen after {:?} ticks, the walking trooper after {:?}, the one keeping still after {:?}", td.spot_time, td.spot_time_moving, first[0], first[2], first[1]);
        if td.spot_time > td.spot_time_moving {
            let (t, s, w) = (first[0].unwrap_or(999), first[1].unwrap_or(999), first[2].unwrap_or(999));
            assert!(t <= 2 && w > t && s > w && s as f32 <= td.spot_time * 10.0 + 3.0, "spotting delay");
        }
    }
    // Buildings block sight: a tank hides behind a residential tower (which itself stays in view),
    // and a trooper that cannot see past it from the ground does from its roof once inside.
    if defs.id("residential_tower").is_some() && defs.rules.sight_blocked_by_buildings {
        let seen = |world: &mut World, id: u32| -> bool { world.query::<(&Unit, &Intel)>().iter(world).find(|(u, _)| u.id == id).map_or(false, |(_, i)| i.seen & 1 != 0) };
        let (hidden, open, tower_seen) = {
            let (mut app, map) = flat();
            let world = app.world_mut();
            let watcher = spawn(world, &map, "overtaker", 0, v2(110.0, 150.0), 0.0);
            let tower = spawn(world, &map, "residential_tower", NEUTRAL, v2(126.0, 150.0), 0.0);
            let behind = spawn(world, &map, "overtaker", 1, v2(138.0, 150.0), 3.14);
            let beside = spawn(world, &map, "overtaker", 1, v2(130.0, 170.0), 3.14);
            for id in [watcher, tower, behind, beside] {
                set_hp(world, id, 1.0e6);
            }
            let mut n = [0; 3];
            for _ in 0..30 {
                world.run_schedule(SimTick);
                for (k, id) in [behind, beside, tower].into_iter().enumerate() {
                    n[k] += seen(world, id) as u32;
                }
            }
            (n[0], n[1], n[2])
        };
        let (ground, roof, inside) = {
            let (mut app, map) = flat();
            let world = app.world_mut();
            let t = spawn(world, &map, "trooper", 0, v2(106.0, 150.0), 0.0);
            let tower = spawn(world, &map, "residential_tower", NEUTRAL, v2(126.0, 150.0), 0.0);
            let tank = spawn(world, &map, "overtaker", 1, v2(146.0, 150.0), 3.14);
            for id in [t, tower, tank] {
                set_hp(world, id, 1.0e6);
            }
            let mut ground = 0;
            for _ in 0..30 {
                world.run_schedule(SimTick);
                ground += seen(world, tank) as u32;
            }
            order(world, 0, vec![t], Order::Load(tower));
            for _ in 0..250 {
                world.run_schedule(SimTick);
                if body(world, t).map_or(false, |b| b.1) {
                    break;
                }
            }
            let inside = body(world, t).map_or(false, |b| b.1);
            let mut roof = 0;
            for _ in 0..30 {
                world.run_schedule(SimTick);
                roof += seen(world, tank) as u32;
            }
            (ground, roof, inside)
        };
        println!("== Buildings block sight: a tank behind a residential tower seen {hidden} of 30 ticks, one beside it {open}, the tower {tower_seen}; a trooper sees a tank past the tower {ground} of 30 ticks from the ground, {roof} of 30 from its roof (inside: {inside})");
        assert!(hidden == 0 && open > 25 && tower_seen > 25 && ground == 0 && inside && roof > 25, "buildings block sight");
    }
}

/// Anti-air against planes that turn (`--combattest` with `LR_TEST=turns`): circling at three distances,
/// zigzagging past and turning back inside range. Every round is followed: it counts as a hit when it is
/// gone next to the plane in a tick the plane lost hit points; rounds are split by whether the plane was
/// turning (more than 10 deg/s, worked out here from its velocity) when they were fired.
pub(super) fn turn_tests(defs: &Defs) {
    use std::collections::HashMap;
    let faction = defs.playable_factions()[0] as u8;
    let shooters = ["aa_turret", "aa_turret3", "mbfag", "flak_carrier", "sam_trooper", "sam", "mobile_sam", "interceptor"];
    let only = std::env::var("LR_AA").unwrap_or_default();
    // (name, plane, start, how): 0 circles where it starts, 1 zigzags past, 2 flies back and forth inside range.
    let courses: [(&str, &str, V2, u8); 6] = [
        ("circling at 30", "interceptor", v2(190.0, 160.0), 0),
        ("circling at 60", "interceptor", v2(190.0, 130.0), 0),
        ("circling at 90", "interceptor", v2(190.0, 100.0), 0),
        ("zigzag past", "interceptor", v2(30.0, 140.0), 1),
        ("back and forth", "interceptor", v2(150.0, 150.0), 2),
        ("bomber zigzag", "bomber", v2(30.0, 140.0), 1),
    ];
    let mut all = [[0u32; 2]; 2];
    for shooter in shooters {
        if !only.is_empty() && !only.split(',').any(|o| o == shooter) {
            continue;
        }
        let Some(sd) = defs.id(shooter) else { continue };
        let Some(w) = defs.get(sd).weapons.iter().find(|w| w.hits_air) else { continue };
        let mut line = vec![];
        let mut sum = [[0u32; 2]; 2];
        for (name, plane, start, how) in courses {
            let Some(td) = defs.id(plane) else { continue };
            let mut app = headless(defs.clone());
            let mut map = MapData::generate(192, 4242, 2);
            map.heights.iter_mut().for_each(|h| *h = 2.0);
            map.rebuild_blocked();
            let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
            let world = app.world_mut();
            setup_game(world, map.clone(), &setup);
            let mut game = world.resource::<Game>().clone();
            let at = v2(190.0, 190.0);
            let (sid, tid) = {
                let mut commands = world.commands();
                let s = spawn_unit(&mut commands, defs, &mut game, &map, sd, 1, if shooter == "interceptor" { v2(190.0, 250.0) } else { at }, 0.0, true, 0);
                let t = spawn_unit(&mut commands, defs, &mut game, &map, td, 0, start, 0.0, true, 0);
                if let Some(r) = defs.id("radar_tower") {
                    spawn_unit(&mut commands, defs, &mut game, &map, r, 1, v2(200.0, 205.0), 0.0, true, 0);
                }
                (s, t)
            };
            world.insert_resource(game);
            world.flush();
            for (u, mut h) in world.query::<(&Unit, &mut Health)>().iter_mut(world) {
                if u.id == tid {
                    h.0 = 1.0e6;
                }
            }
            let orders: Vec<Order> = match how {
                0 => vec![],
                // Legs about 50 long, swinging 30 to each side of a line 50 from the gun, there and back
                // again (shorter legs than the turning circle leave the plane orbiting a waypoint).
                1 => (0..60).map(|k| {
                    let leg = k % 8;
                    let x = if (k / 8) % 2 == 0 { 50.0 + leg as f32 * 40.0 } else { 330.0 - leg as f32 * 40.0 };
                    Order::Move(v2(x, if k % 2 == 0 { 110.0 } else { 170.0 }))
                }).collect(),
                _ => vec![Order::Patrol(v2(230.0, 150.0))],
            };
            // One order per command: the route is queued up waypoint by waypoint.
            for (k, o) in orders.into_iter().enumerate() {
                world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![tid], orders: vec![o], queue: k > 0 }));
            }
            if shooter == "interceptor" {
                world.resource_mut::<CommandQueue>().0.push((1, Command::Orders { ids: vec![sid], orders: vec![Order::Attack(tid)], queue: false }));
            }
            // Live rounds: id -> (where it was last tick, fired while the plane turned).
            let mut live: HashMap<u32, (Vec3, bool)> = HashMap::new();
            let mut count = [[0u32; 2]; 2]; // [straight, turning] x [fired, hit]
            let (mut prev_vel, mut spin, mut hp_prev) = (v2(0.0, 0.0), 0.0f32, 1.0e6f32);
            for _ in 0..1200 {
                world.run_schedule(SimTick);
                let (tpos, vel, hp) = world.query::<(&Unit, &Body, &Health)>().iter(world).find(|(u, ..)| u.id == tid).map(|(_, b, h)| (b.pos.at(b.y + 0.5), b.vel, h.0)).unwrap();
                if prev_vel.len() > 0.5 && vel.len() > 0.5 {
                    spin = wrap(vel.angle() - prev_vel.angle()) / 0.1;
                }
                prev_vel = vel;
                let turning = spin.abs() > 10f32.to_radians();
                let hurt = hp < hp_prev;
                hp_prev = hp;
                let now: HashMap<u32, (Vec3, f32)> = world.query::<&Projectile>().iter(world).filter(|p| p.shooter == sid && p.damage == w.damage).map(|p| (p.id, (p.pos.v(), p.vel.v().length()))).collect();
                for (id, (pos, _)) in live.iter().filter(|(id, _)| !now.contains_key(id)) {
                    let _ = id;
                    let reach = w.speed.max(5.0) * 0.1 * 1.5 + 4.0 + w.radius;
                    if hurt && pos.distance(tpos) < reach {
                        count[live[id].1 as usize][1] += 1;
                    }
                }
                live.retain(|id, _| now.contains_key(id));
                for (id, (pos, _)) in &now {
                    match live.get_mut(id) {
                        Some(l) => l.0 = *pos,
                        None => {
                            count[turning as usize][0] += 1;
                            live.insert(*id, (*pos, turning));
                        }
                    }
                }
            }
            let pct = |c: [u32; 2]| if c[0] == 0 { "-".to_string() } else { format!("{:.0}%", c[1] as f32 * 100.0 / c[0] as f32) };
            let tot = [count[0][0] + count[1][0], count[0][1] + count[1][1]];
            line.push(format!("{name}: {} of {} ({}; turning {} of {})", tot[1], tot[0], pct(tot), pct(count[1]), count[1][0]));
            for k in 0..2 {
                for j in 0..2 {
                    sum[k][j] += count[k][j];
                    all[k][j] += count[k][j];
                }
            }
        }
        let pct = |c: [u32; 2]| if c[0] == 0 { "-".to_string() } else { format!("{:.0}%", c[1] as f32 * 100.0 / c[0] as f32) };
        println!("== {shooter}: straight {} of {}, turning {} of {}", pct(sum[0]), sum[0][0], pct(sum[1]), sum[1][0]);
        for l in line {
            println!("     {l}");
        }
    }
    println!("   all: straight {:.0}% of {}, turning {:.0}% of {}", all[0][1] as f32 * 100.0 / all[0][0].max(1) as f32, all[0][0], all[1][1] as f32 * 100.0 / all[1][0].max(1) as f32, all[1][0]);
}

/// Anti-air (and moving-target) accuracy: a gun or missile launcher against a target that cannot
/// die, circling or flying past; share of the damage fired that landed (`--combattest`, or alone
/// with `LR_TEST=aa`). Tells whether weapons lead their target well.
pub(super) fn lead_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    // (shooter, target, how the target moves: 0 circles where it starts, 1 flies a patrol past, 2 drives a patrol past)
    let cases: [(&str, &str, u8); 14] = [
        ("aa_turret", "air_scout", 0),
        ("aa_turret", "interceptor", 0),
        ("aa_turret", "interceptor", 1),
        ("aa_turret3", "interceptor3", 0),
        ("aa_turret3", "cruise_missile", 1),
        ("mbfag", "interceptor", 0),
        ("mbfag", "bomber", 1),
        ("flak_carrier", "interceptor", 0),
        ("flak_carrier", "fighter_bomber", 1),
        ("sam", "bomber", 0),
        ("mobile_sam", "interceptor", 1),
        ("sam_trooper", "bomber", 0),
        ("interceptor", "bomber", 1),
        ("overtaker", "crony", 2),
    ];
    let mut total = 0.0;
    for (shooter, target, how) in cases {
        let (Some(sd), Some(td)) = (defs.id(shooter), defs.id(target)) else {
            println!("== {shooter} vs {target}: skipped (unit missing)");
            continue;
        };
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        let world = app.world_mut();
        setup_game(world, map.clone(), &setup);
        let mut game = world.resource::<Game>().clone();
        let (at, tat) = (v2(190.0, 190.0), if how == 0 { v2(190.0, 140.0) } else { v2(110.0, 140.0) });
        let (sid, tid, rid) = {
            let mut commands = world.commands();
            let s = spawn_unit(&mut commands, defs, &mut game, &map, sd, 1, at, 0.0, true, 0);
            let t = spawn_unit(&mut commands, defs, &mut game, &map, td, 0, tat, 0.0, true, 0);
            let r = defs.id("radar_tower").map(|r| spawn_unit(&mut commands, defs, &mut game, &map, r, 1, v2(200.0, 205.0), 0.0, true, 0));
            (s, t, r)
        };
        let _ = rid;
        world.insert_resource(game);
        world.flush();
        for (u, mut h) in world.query::<(&Unit, &mut Health)>().iter_mut(world) {
            if u.id == tid {
                h.0 = 1.0e6;
            }
        }
        if how > 0 {
            world.resource_mut::<CommandQueue>().0.push((0, Command::Orders { ids: vec![tid], orders: vec![Order::Patrol(v2(270.0, 140.0))], queue: false }));
        }
        if shooter == "interceptor" {
            world.resource_mut::<CommandQueue>().0.push((1, Command::Orders { ids: vec![sid], orders: vec![Order::Attack(tid)], queue: false }));
        }
        let air = defs.get(td).is_air();
        let Some(w) = defs.get(sd).weapons.iter().find(|w| if air { w.hits_air } else { w.hits_land }) else { continue };
        let mut shots: std::collections::HashSet<u32> = Default::default();
        for _ in 0..1200 {
            world.run_schedule(SimTick);
            for p in world.query::<&Projectile>().iter(world) {
                if p.shooter == sid && p.damage == w.damage {
                    shots.insert(p.id);
                }
            }
        }
        let hp = world.query::<(&Unit, &Health)>().iter(world).find(|(u, _)| u.id == tid).map_or(0.0, |(_, h)| h.0);
        let mult = defs.rules.armor.get(&defs.get(td).armor).and_then(|m| m.get(&w.damage_type)).copied().unwrap_or(1.0);
        let fired = shots.len() as f32 * w.damage * mult;
        let share = (1.0e6 - hp) / fired.max(1e-6);
        total += share;
        println!("== {shooter:12} vs {target:14} {:8}: {:4} shots, {:5.1} % of the damage landed", ["circling", "passing", "driving"][how as usize], shots.len(), share * 100.0);
    }
    println!("   mean {:.1} %", total * 100.0 / cases.len() as f32);
}

/// Bombing runs, fighter-bombers and the SAM site (`--combattest`, or alone with `LR_TEST=air`).
pub(super) fn air_tests(defs: &Defs) {
    use std::collections::HashMap;
    let faction = defs.playable_factions()[0] as u8;
    struct Side<'a> {
        name: &'a str,
        owner: u8,
        n: usize,
        at: V2,
        yaw: f32,
    }
    let run = |title: &str, sides: &[Side], orders: &dyn Fn(&HashMapIds) -> Vec<(u8, Vec<u32>, Order)>, ticks: u32| {
        if sides.iter().any(|s| defs.id(s.name).is_none()) {
            println!("== {title}: skipped (unit missing)");
            return;
        }
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(192, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        let world = app.world_mut();
        setup_game(world, map.clone(), &setup);
        for p in world.resource_mut::<Game>().players.iter_mut() {
            p.energy = 100000.0;
            p.max_energy = 100000.0;
        }
        let mut ids: HashMapIds = Default::default();
        for s in sides {
            for k in 0..s.n {
                let side = V2::from_angle(s.yaw).perp();
                let pos = s.at + side * ((k as f32 - (s.n as f32 - 1.0) * 0.5) * 4.0);
                let mut game = world.resource::<Game>().clone();
                let id = {
                    let mut commands = world.commands();
                    spawn_unit(&mut commands, defs, &mut game, &map, defs.id(s.name).unwrap(), s.owner, pos, s.yaw, true, 0)
                };
                world.insert_resource(game);
                ids.entry(s.name.to_string()).or_default().push(id);
            }
        }
        world.flush();
        for (owner, list, o) in orders(&ids) {
            world.resource_mut::<CommandQueue>().0.push((owner, Command::Orders { ids: list, orders: vec![o], queue: false }));
        }
        let all: Vec<(String, u32)> = ids.iter().flat_map(|(k, v)| v.iter().map(move |id| (k.clone(), *id))).collect();
        let hp0: HashMap<u32, f32> = world.query::<(&Unit, &Health)>().iter(world).map(|(u, h)| (u.id, h.0)).collect();
        let mut shots: std::collections::HashSet<u32> = Default::default();
        let mut first: Option<u32> = None;
        let trace = std::env::var("LR_TRACE").unwrap_or_default();
        for t in 0..ticks {
            world.run_schedule(SimTick);
            if !trace.is_empty() && t % 5 == 0 {
                if let Some(list) = ids.get(&trace) {
                    let mut q = world.query::<(&Unit, &Body, &Weapons, &Orders, &Mover)>();
                    for (u, b, wsn, o, m) in q.iter(world).filter(|(u, ..)| list.contains(&u.id)) {
                        println!("   t={:.1} #{} ({:.0},{:.0}) yaw {:.0} targets {:?} cd {:?} orders {} goal {:?} extend {:.1}", t as f32 / 10.0, u.id, b.pos.x, b.pos.y, b.yaw.to_degrees(), wsn.list.iter().map(|w| w.target).collect::<Vec<_>>(), wsn.list.iter().map(|w| w.cd.round()).collect::<Vec<_>>(), o.0.len(), m.goal.map(|g| (g.x.round(), g.y.round())), m.extend);
                    }
                }
            }
            for p in world.query::<&Projectile>().iter(world) {
                if p.kind != PROJ_SHELL && shots.insert(p.id) && first.is_none() {
                    first = Some(t);
                }
            }
        }
        let hp: HashMap<u32, f32> = world.query::<(&Unit, &Health)>().iter(world).map(|(u, h)| (u.id, h.0)).collect();
        println!("== {title}  ({}s; bombs/missiles released {}, first after {:.1}s)", ticks / 10, shots.len(), first.map_or(-1.0, |t| t as f32 / 10.0));
        for s in sides {
            let mine: Vec<u32> = all.iter().filter(|(n, _)| n == s.name).map(|a| a.1).collect();
            let alive = mine.iter().filter(|id| hp.contains_key(id)).count();
            let lost: f32 = mine.iter().map(|id| hp0[id] - hp.get(id).copied().unwrap_or(0.0)).sum();
            let total: f32 = mine.iter().map(|id| hp0[id]).sum();
            println!("   P{} {:12} {alive}/{} alive, hp lost {lost:.0} of {total:.0}", s.owner, s.name, s.n);
        }
    };
    type HashMapIds = HashMap<String, Vec<u32>>;
    let first = |ids: &HashMapIds, n: &str| ids[n][0];
    let every = |ids: &HashMapIds, n: &str| ids[n].clone();
    let e = 0.0;
    let w = std::f32::consts::PI;
    // Mobile anti-air: the T1 MBFAG, the T2 Hailstorm flak and the T3 Skylance SAM against two
    // Hornets (stealth 1) attack-moving onto them.
    for aa in ["mbfag", "flak_carrier", "mobile_sam"] {
        run(
            &format!("2 Hornets attack-move onto a {aa}"),
            &[Side { name: "gunship", owner: 0, n: 2, at: v2(60.0, 190.0), yaw: e }, Side { name: aa, owner: 1, n: 1, at: v2(190.0, 190.0), yaw: w }],
            &|ids| vec![(0, every(ids, "gunship"), Order::AttackMove(v2(200.0, 190.0)))],
            450,
        );
    }
    // Dove suicide drones: a workable payload, but slow and fragile, so even T1 anti-air stops them.
    run(
        "4 Doves attack-move onto 3 parked Overtakers",
        &[Side { name: "dove", owner: 0, n: 4, at: v2(80.0, 190.0), yaw: e }, Side { name: "overtaker", owner: 1, n: 3, at: v2(190.0, 190.0), yaw: w }],
        &|ids| vec![(0, every(ids, "dove"), Order::AttackMove(v2(200.0, 190.0)))],
        450,
    );
    for aa in ["mbfag", "aa_turret"] {
        run(
            &format!("6 Doves attack-move onto 2 Overtakers guarded by a {aa} (and a radar tower)"),
            &[
                Side { name: "dove", owner: 0, n: 6, at: v2(60.0, 190.0), yaw: e },
                Side { name: "overtaker", owner: 1, n: 2, at: v2(190.0, 190.0), yaw: w },
                Side { name: aa, owner: 1, n: 1, at: v2(196.0, 200.0), yaw: w },
                Side { name: "radar_tower", owner: 1, n: 1, at: v2(215.0, 190.0), yaw: w },
            ],
            &|ids| vec![(0, every(ids, "dove"), Order::AttackMove(v2(200.0, 190.0)))],
            600,
        );
    }
    run(
        "Hornet flies over 2 tanks with 4 troopers just behind them, all in range (target priority: infantry first)",
        &[Side { name: "gunship", owner: 0, n: 1, at: v2(110.0, 190.0), yaw: e }, Side { name: "crony", owner: 1, n: 2, at: v2(150.0, 190.0), yaw: w }, Side { name: "trooper", owner: 1, n: 4, at: v2(158.0, 190.0), yaw: w }],
        &|ids| vec![(0, every(ids, "gunship"), Order::Move(v2(146.0, 190.0)))],
        300,
    );
    run(
        "3 Firebrands, attack order on the middle one of 5 parked mortars",
        &[Side { name: "bomber", owner: 0, n: 3, at: v2(40.0, 190.0), yaw: e }, Side { name: "pike", owner: 1, n: 5, at: v2(190.0, 190.0), yaw: w }, Side { name: "radar_tower", owner: 0, n: 1, at: v2(130.0, 150.0), yaw: e }],
        &|ids| vec![(0, every(ids, "bomber"), Order::Attack(ids["pike"][2]))],
        900,
    );
    run(
        "3 Firebrands attack-move across 5 parked mortars",
        &[Side { name: "bomber", owner: 0, n: 3, at: v2(40.0, 190.0), yaw: e }, Side { name: "pike", owner: 1, n: 5, at: v2(190.0, 190.0), yaw: w }],
        &|ids| vec![(0, every(ids, "bomber"), Order::AttackMove(v2(330.0, 190.0)))],
        900,
    );
    run(
        "3 Firebrands, attack order on a driving mortar (5 driving)",
        &[Side { name: "bomber", owner: 0, n: 3, at: v2(40.0, 190.0), yaw: e }, Side { name: "pike", owner: 1, n: 5, at: v2(190.0, 190.0), yaw: w }, Side { name: "radar_tower", owner: 0, n: 1, at: v2(130.0, 150.0), yaw: e }],
        &|ids| vec![(0, every(ids, "bomber"), Order::Attack(ids["pike"][2])), (1, every(ids, "pike"), Order::Patrol(v2(190.0, 100.0)))],
        900,
    );
    run(
        "Delivery Boy, attack order on a land factory",
        &[Side { name: "delivery_boy", owner: 0, n: 1, at: v2(40.0, 190.0), yaw: e }, Side { name: "land_factory", owner: 1, n: 1, at: v2(190.0, 190.0), yaw: w }, Side { name: "radar_tower", owner: 0, n: 1, at: v2(130.0, 150.0), yaw: e }],
        &|ids| vec![(0, every(ids, "delivery_boy"), Order::Attack(first(ids, "land_factory")))],
        900,
    );
    run(
        "2 fighter-bombers attack-move: 2 Kestrels overhead, 5 parked mortars",
        &[
            Side { name: "fighter_bomber", owner: 0, n: 2, at: v2(40.0, 190.0), yaw: e },
            Side { name: "air_scout", owner: 1, n: 2, at: v2(150.0, 190.0), yaw: w },
            Side { name: "pike", owner: 1, n: 5, at: v2(190.0, 190.0), yaw: w },
        ],
        &|ids| vec![(0, every(ids, "fighter_bomber"), Order::AttackMove(v2(330.0, 190.0)))],
        900,
    );
    // T2 fighter-bombers should beat as many T1 interceptors.
    for n in 1..=4 {
        run(
            &format!("{n} fighter-bombers vs {n} interceptors, both attack-move to the same spot"),
            &[Side { name: "fighter_bomber", owner: 0, n, at: v2(60.0, 190.0), yaw: e }, Side { name: "interceptor", owner: 1, n, at: v2(200.0, 190.0), yaw: w }],
            &|ids| vec![(0, every(ids, "fighter_bomber"), Order::AttackMove(v2(130.0, 190.0))), (1, every(ids, "interceptor"), Order::AttackMove(v2(130.0, 190.0)))],
            1800,
        );
    }
    // About equal mass (720 against 750).
    run(
        "2 fighter-bombers vs 3 interceptors",
        &[Side { name: "fighter_bomber", owner: 0, n: 2, at: v2(60.0, 190.0), yaw: e }, Side { name: "interceptor", owner: 1, n: 3, at: v2(200.0, 190.0), yaw: w }],
        &|ids| vec![(0, every(ids, "fighter_bomber"), Order::AttackMove(v2(130.0, 190.0))), (1, every(ids, "interceptor"), Order::AttackMove(v2(130.0, 190.0)))],
        1800,
    );
    run(
        "SAM site, 4 Firebrands fly over it",
        &[Side { name: "sam", owner: 0, n: 1, at: v2(190.0, 190.0), yaw: e }, Side { name: "bomber", owner: 1, n: 4, at: v2(30.0, 200.0), yaw: e }],
        &|ids| vec![(1, every(ids, "bomber"), Order::Move(v2(360.0, 200.0)))],
        600,
    );
    run(
        "2 Cyclones vs 2 fighter-bombers",
        &[Side { name: "interceptor3", owner: 0, n: 2, at: v2(60.0, 190.0), yaw: e }, Side { name: "fighter_bomber", owner: 1, n: 2, at: v2(200.0, 190.0), yaw: w }],
        &|ids| vec![(0, every(ids, "interceptor3"), Order::AttackMove(v2(300.0, 190.0))), (1, every(ids, "fighter_bomber"), Order::AttackMove(v2(40.0, 190.0)))],
        600,
    );
    run(
        "Phalanx battery, a Delivery Boy and 3 Harriers fly over it",
        &[Side { name: "aa_turret3", owner: 0, n: 1, at: v2(190.0, 190.0), yaw: e }, Side { name: "delivery_boy", owner: 1, n: 1, at: v2(30.0, 200.0), yaw: e }, Side { name: "fighter_bomber", owner: 1, n: 3, at: v2(30.0, 180.0), yaw: e }],
        &|ids| vec![(1, every(ids, "delivery_boy"), Order::Move(v2(360.0, 200.0))), (1, every(ids, "fighter_bomber"), Order::Move(v2(360.0, 180.0)))],
        600,
    );
    run(
        "SAM site, 3 interceptors circle 60 away",
        &[Side { name: "sam", owner: 0, n: 1, at: v2(190.0, 190.0), yaw: e }, Side { name: "interceptor", owner: 1, n: 3, at: v2(250.0, 190.0), yaw: e }],
        &|_| vec![],
        900,
    );
}

/// Loopback check of discovery, the handshake and the netplay: a host with three AIs and a client
/// that predicts ahead play for ten minutes of game time (`LR_TICKS` to change); the client's
/// confirmed state must stay identical to the host's although the client rolls back and
/// re-simulates on every turn. In the second half the client predicts too little, so its commands
/// reach the host late and are corrected.
pub(super) fn nettest() {
    use longrange::netplay::{ClientSim, HostSim};
    use std::time::Duration;
    let defs = load_defs();
    let host = Host::start("testhost").expect("host");
    let mut disc = Discovery::new();
    for _ in 0..20 {
        disc.poll(1.1);
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("discovery found: {:?}", disc.found.iter().map(|f| (f.ip, f.version.clone(), f.ad.host.clone())).collect::<Vec<_>>());
    let mut client = Client::connect("127.0.0.1", "tester", defs.hash).expect("connect");
    let mut conn = 0;
    for _ in 0..2 {
        match host.events.recv_timeout(Duration::from_secs(2)).expect("event") {
            HostEvent::Joined(id) => conn = id,
            HostEvent::Msg(id, C2S::Hello { name, data_hash }) => println!("hello from {name} (conn {id}), data hash match: {}", data_hash == defs.hash),
            _ => panic!("unexpected event"),
        }
    }
    let mut happ = headless(defs.clone());
    let ticks: u32 = std::env::var("LR_TICKS").ok().and_then(|s| s.parse().ok()).unwrap_or(6000);
    // LR_MAP=<name>: a premade 4-player map (with its neutral buildings) instead of a generated one.
    let map = match std::env::var("LR_MAP") {
        Ok(name) => longrange::data::load_map(&name).unwrap_or_else(|e| panic!("map {name}: {e}")),
        Err(_) => {
            let mut map = MapData::generate(128, 7, 4);
            map.scatter_features(&defs.rules.features, 7, 1.0);
            map
        }
    };
    let faction = defs.playable_factions()[0] as u8;
    // LR_PLAYERS=3: fewer players than the map has starts (the lobby's default leaves slots open).
    let players = std::env::var("LR_PLAYERS").ok().and_then(|s| s.parse::<usize>().ok()).unwrap_or(4).clamp(2, map.starts.len());
    let setup: Vec<PlayerSetup> = (0..players).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: i != 1, slot: i, color: i as u8, faction }).collect();
    host.send_msg(conn, &S2C::Start { map: map.clone(), you: 1, data: None });
    let replay_map = map.clone();
    let hw = happ.world_mut();
    setup_game(hw, map, &setup);
    // LR_AI=turtle,adaptive,... picks the three AIs in turn (default: Simple, as before).
    let kinds: Vec<AiKind> = std::env::var("LR_AI").ok().map(|s| s.split(',').filter_map(AiKind::parse).collect()).filter(|v: &Vec<AiKind>| !v.is_empty()).unwrap_or(vec![AiKind::Simple]);
    let ais: Vec<Ai> = (0..players as u8).filter(|p| *p != 1).collect::<Vec<u8>>().iter().enumerate().map(|(k, &p)| Ai::with_kind(p, 7, kinds[k % kinds.len()])).collect();
    for ai in &ais {
        hw.resource_mut::<Game>().players[ai.player as usize].ai_kind = ai.kind.id();
    }
    hw.insert_resource(Ais(ais));
    let mut hsim = HostSim::new(hw);
    let replay_start = make_snapshot(hw);
    host.send(conn, &frame(TAG_SNAP, bincode::serialize(&replay_start).unwrap()));
    // What the host would record for its replay.
    let (mut host_turns, mut host_hashes): (Vec<replay::Turn>, Vec<(u32, u64)>) = (vec![], vec![]);

    let mut capp = headless(defs.clone());
    let cw = capp.world_mut();
    let mut start: Option<MapData> = None;
    let mut csim: Option<ClientSim> = None;
    while csim.is_none() {
        let (tag, data) = client.frames.recv_timeout(Duration::from_secs(5)).expect("frame").expect("open");
        if tag == TAG_MSG {
            if let Ok(S2C::Start { map, you, .. }) = bincode::deserialize::<S2C>(&data) {
                println!("client got Start: map {}x{} cells ({} bytes), you={you}", map.nx, map.ny, data.len());
                start = Some(map);
            }
        } else {
            let s: Snapshot = bincode::deserialize(&data).expect("state");
            println!("client got the starting state: tick {} with {} units ({} bytes)", s.game.tick, s.units.len(), data.len());
            join_game(cw, start.take().expect("Start first"), &s);
            csim = Some(ClientSim::new(1, s));
        }
    }
    let mut csim = csim.unwrap();
    csim.lead = 3;
    let com = cw.query::<(&Unit, &Body)>().iter(cw).find(|(u, _)| u.owner == 1).map(|(u, b)| (u.id, b.pos)).expect("own commander");

    let (mut mismatches, mut turn_bytes, mut late, mut shots, mut most_units) = (0, 0usize, 0, 0u32, 0usize);
    // LR_CLIENT_AI=zones: an AI of that type plays the client's player through the client's commands.
    let mut cai = std::env::var("LR_CLIENT_AI").ok().and_then(|s| AiKind::parse(&s)).map(|k| Ai::with_kind(1, 7, k));
    let mut cai_tick = u32::MAX;
    let mut cai_cmds = 0usize;
    for t in 0..ticks {
        csim.lead = if t < ticks / 2 { 3 } else { 1 };
        if cai.is_some() {
            let cmds = client_ai(cw, &mut cai, &mut cai_tick);
            cai_cmds += cmds.len();
            for m in csim.issue(cw, cmds) {
                client.send(&m);
            }
        } else if t % 50 == 7 {
            // The client orders its units around every few seconds.
            let to = com.1 + v2(15.0 * ((t / 50) % 3) as f32, 6.0 * ((t / 50) % 2) as f32);
            let ids: Vec<u32> = cw.query::<&Unit>().iter(cw).filter(|u| u.owner == 1).map(|u| u.id).collect();
            for m in csim.issue(cw, vec![Command::Orders { ids, orders: vec![Order::Move(to)], queue: false }]) {
                client.send(&m);
            }
        }
        std::thread::sleep(Duration::from_micros(300));
        while let Ok(ev) = host.events.try_recv() {
            match ev {
                HostEvent::Msg(_, C2S::Cmd { tick, seq, cmd }) => {
                    if tick <= hw.resource::<Game>().tick {
                        late += 1;
                    }
                    hsim.command(hw, 1, tick, seq, cmd)
                }
                HostEvent::Msg(_, C2S::Hash { tick, hash }) => {
                    if !hsim.matches(tick, hash) {
                        mismatches += 1;
                    }
                }
                _ => {}
            }
        }
        let turn = hsim.tick(hw, vec![], true);
        if let S2C::Turn { tick, cmds } = &turn {
            host_turns.push((*tick, cmds.iter().map(|(p, _, c)| (*p, c.clone())).collect()));
            if tick % replay::HASH_EVERY == 0 {
                host_hashes.push((*tick, state_hash(&make_snapshot(hw))));
            }
        }
        let turn = bincode::serialize(&turn).unwrap();
        shots += hw.resource::<FxLog>().tick.iter().filter(|f| f.kind == FX_MUZZLE).count() as u32;
        if t % 100 == 0 {
            most_units = most_units.max(hw.query::<&Unit>().iter(hw).count());
        }
        turn_bytes += turn.len();
        host.send(conn, &frame(TAG_MSG, turn));
        // Jitter: the client does not look at the network on every third tick; in the second half
        // it goes deaf for five ticks out of eight, so the orders above are stamped too early.
        if if t < ticks / 2 { t % 3 != 0 } else { t % 8 < 3 } {
            while let Ok(Some((tag, data))) = client.frames.recv_timeout(Duration::from_micros(300)) {
                csim.receive(tag, &data).expect("frame");
            }
        }
        for m in csim.update(cw, DT).expect("client update") {
            if !matches!(m, C2S::Ping(_)) {
                client.send(&m);
            }
        }
    }
    // Let the client catch up with everything the host sent.
    let end = hw.resource::<Game>().tick;
    while csim.confirmed_tick() < end {
        let (tag, data) = client.frames.recv_timeout(Duration::from_secs(5)).expect("frame").expect("open");
        csim.receive(tag, &data).expect("frame");
        csim.update(cw, 0.0).expect("client update");
    }
    let hs = make_snapshot(hw);
    println!("host tick {end}: {} units, {} projectiles; full state {} bytes, turns averaged {} bytes", hs.units.len(), hs.projectiles.len(), bincode::serialize(&hs).unwrap().len(), turn_bytes / ticks as usize);
    println!("during the game: {shots} shots fired, up to {most_units} units, next id {}", hs.game.next_id);
    if cai_cmds > 0 {
        println!("the client's AI gave {cai_cmds} commands");
    }
    println!("{late} of the client's commands reached the host late; its shown tick {} is {} ahead of the confirmed one", cw.resource::<Game>().tick, cw.resource::<Game>().tick - csim.confirmed_tick());
    println!("state hash host {:016x} client {:016x}, mismatches reported during the game: {mismatches}", state_hash(&hs), csim.confirmed_hash());
    // An AI playing the client gives its orders when it likes, not in the jittery second half.
    assert!(late > 0 || cai_cmds > 0, "the late-command path was not exercised");
    assert_eq!(state_hash(&hs), csim.confirmed_hash(), "host and client diverged");
    assert_eq!(mismatches, 0);
    // Replays: the host's and the client's recordings, written to files and played back, end in the same state.
    let client_turns = std::mem::take(&mut csim.log);
    let client_hashes = std::mem::take(&mut csim.log_hashes);
    let want = state_hash(&hs);
    check_replay(&defs, &replay_map, &replay_start, host_turns, host_hashes, end, want, "host");
    check_replay(&defs, &replay_map, &replay_start, client_turns, client_hashes, end, want, "client");

    // Divergence repair: change the host's state behind the client's back. The client's next
    // fingerprint is wrong, the host answers with its full state, and they agree again.
    hw.resource_mut::<Game>().players[0].mass += 1.0;
    for _ in 0..3 * longrange::netplay::HASH_EVERY {
        std::thread::sleep(Duration::from_micros(300));
        while let Ok(ev) = host.events.try_recv() {
            if let HostEvent::Msg(_, C2S::Hash { tick, hash }) = ev {
                if !hsim.matches(tick, hash) {
                    mismatches += 1;
                    host.send(conn, &frame(TAG_SNAP, bincode::serialize(&make_snapshot(hw)).unwrap()));
                }
            }
        }
        host.send(conn, &frame(TAG_MSG, bincode::serialize(&hsim.tick(hw, vec![], true)).unwrap()));
        while let Ok(Some((tag, data))) = client.frames.recv_timeout(Duration::from_micros(300)) {
            csim.receive(tag, &data).expect("frame");
        }
        for m in csim.update(cw, DT).expect("client update") {
            if !matches!(m, C2S::Ping(_)) {
                client.send(&m);
            }
        }
    }
    let end = hw.resource::<Game>().tick;
    while csim.confirmed_tick() < end {
        let (tag, data) = client.frames.recv_timeout(Duration::from_secs(5)).expect("frame").expect("open");
        csim.receive(tag, &data).expect("frame");
        csim.update(cw, 0.0).expect("client update");
    }
    println!("after tampering with the host: {mismatches} mismatch(es) reported, {} full state(s) sent, hashes equal again: {}", csim.resyncs, state_hash(&make_snapshot(hw)) == csim.confirmed_hash());
    assert!(mismatches > 0 && csim.resyncs > 0);
    assert_eq!(state_hash(&make_snapshot(hw)), csim.confirmed_hash(), "the full state did not repair the client");

    // Pause: the client asks, the host stops after its last turn. The client must drop its
    // prediction and stand on the host's tick; an order given while paused lands after resuming.
    fn net_step(host: &Host, conn: u32, client: &mut Client, hw: &mut World, cw: &mut World, csim: &mut ClientSim, hsim: &mut HostSim, paused: &mut bool, ticking: bool) {
        std::thread::sleep(Duration::from_micros(300));
        while let Ok(ev) = host.events.try_recv() {
            match ev {
                HostEvent::Msg(_, C2S::Pause(on)) if on != *paused => {
                    *paused = on;
                    host.send_msg(conn, &S2C::Paused(if on { Some(1) } else { None }));
                }
                HostEvent::Msg(_, C2S::Cmd { tick, seq, cmd }) => hsim.command(hw, 1, tick, seq, cmd),
                _ => {}
            }
        }
        if ticking && !*paused {
            host.send(conn, &frame(TAG_MSG, bincode::serialize(&hsim.tick(hw, vec![], true)).unwrap()));
        }
        while let Ok(Some((tag, data))) = client.frames.recv_timeout(Duration::from_micros(300)) {
            csim.receive(tag, &data).expect("frame");
        }
        for m in csim.update(cw, DT).expect("client update") {
            if !matches!(m, C2S::Ping(_) | C2S::Hash { .. }) {
                client.send(&m);
            }
        }
    }
    let mut paused = false;
    csim.lead = 3;
    for _ in 0..10 {
        net_step(&host, conn, &mut client, hw, cw, &mut csim, &mut hsim, &mut paused, true);
    }
    client.send(&C2S::Pause(true));
    for _ in 0..50 {
        net_step(&host, conn, &mut client, hw, cw, &mut csim, &mut hsim, &mut paused, true);
    }
    let at = hw.resource::<Game>().tick;
    assert!(paused && csim.paused == Some(1), "the pause did not reach the client");
    assert_eq!(cw.resource::<Game>().tick, at, "a paused client must show the host's tick");
    assert_eq!(state_hash(&make_snapshot(hw)), state_hash(&make_snapshot(cw)), "paused states differ");
    let ids: Vec<u32> = cw.query::<&Unit>().iter(cw).filter(|u| u.owner == 1).map(|u| u.id).collect();
    for m in csim.issue(cw, vec![Command::Orders { ids, orders: vec![Order::Move(com.1 + v2(-12.0, -8.0))], queue: false }]) {
        client.send(&m);
    }
    for _ in 0..20 {
        net_step(&host, conn, &mut client, hw, cw, &mut csim, &mut hsim, &mut paused, true);
    }
    assert_eq!(hw.resource::<Game>().tick, at, "the host simulated while paused");
    client.send(&C2S::Pause(false));
    for _ in 0..60 {
        net_step(&host, conn, &mut client, hw, cw, &mut csim, &mut hsim, &mut paused, true);
    }
    let end = hw.resource::<Game>().tick;
    while csim.confirmed_tick() < end {
        net_step(&host, conn, &mut client, hw, cw, &mut csim, &mut hsim, &mut paused, false);
    }
    println!("paused at tick {at} with the client on the same tick, resumed to {end}, hashes equal: {}", state_hash(&make_snapshot(hw)) == csim.confirmed_hash());
    assert!(!paused && csim.paused.is_none() && end > at);
    assert_eq!(state_hash(&make_snapshot(hw)), csim.confirmed_hash(), "host and client diverged after the pause");

    // Host migration: the host leaves; the client (player 1) takes over from the last state the
    // host confirmed, and the old host's machine comes back as a client of it (the way another
    // player would reconnect). They must go on in step, and the old host's player resigns.
    host.send_msg(conn, &S2C::Peers { host: 0, peers: vec![(1, None)], ai_reclaim: true });
    for _ in 0..5 {
        net_step(&host, conn, &mut client, hw, cw, &mut csim, &mut hsim, &mut paused, true);
    }
    assert!(csim.host_player == Some(0) && csim.peers == vec![(1, None)], "the peer list did not reach the client");
    let old_tick = hw.resource::<Game>().tick;
    drop(host);
    drop(client);
    std::thread::sleep(Duration::from_millis(300));
    let Role::Host { host: host2, sim: mut hsim2, away, .. } = take_over(cw, &mut csim, 1, "tester").expect("take over") else { unreachable!() };
    assert!(away.list.is_empty() && !away.pause);
    let taken_at = cw.resource::<Game>().tick;
    hw.remove_resource::<Ais>();
    hw.remove_resource::<TurnLog>();
    let mut rsim = ClientSim::new(0, make_snapshot(hw));
    let mut rclient = Client::rejoin(std::net::SocketAddr::new("127.0.0.1".parse().unwrap(), TCP_PORT), 0, Duration::from_secs(5), false).recv().expect("rejoin thread").expect("rejoin");
    let mut conn2 = 0;
    while conn2 == 0 {
        if let HostEvent::Msg(id, C2S::Rejoin { player: 0 }) = host2.events.recv_timeout(Duration::from_secs(2)).expect("rejoin event") {
            conn2 = id;
            host2.send(id, &frame(TAG_SNAP, bincode::serialize(&make_snapshot(cw)).unwrap()));
        }
    }
    let mut mismatches2 = 0;
    for t in 0..400u32 {
        if t % 50 == 7 {
            let ids: Vec<u32> = hw.query::<&Unit>().iter(hw).filter(|u| u.owner == 0).map(|u| u.id).collect();
            for m in rsim.issue(hw, vec![Command::Orders { ids, orders: vec![Order::Move(com.1)], queue: false }]) {
                rclient.send(&m);
            }
        }
        std::thread::sleep(Duration::from_micros(300));
        while let Ok(ev) = host2.events.try_recv() {
            match ev {
                HostEvent::Msg(_, C2S::Cmd { tick, seq, cmd }) => hsim2.command(cw, 0, tick, seq, cmd),
                HostEvent::Msg(_, C2S::Hash { tick, hash }) if !hsim2.matches(tick, hash) => mismatches2 += 1,
                _ => {}
            }
        }
        host2.send(conn2, &frame(TAG_MSG, bincode::serialize(&hsim2.tick(cw, vec![], true)).unwrap()));
        while let Ok(Some((tag, data))) = rclient.frames.recv_timeout(Duration::from_micros(300)) {
            rsim.receive(tag, &data).expect("frame");
        }
        for m in rsim.update(hw, DT).expect("client update") {
            if !matches!(m, C2S::Ping(_)) {
                rclient.send(&m);
            }
        }
    }
    let end = cw.resource::<Game>().tick;
    while rsim.confirmed_tick() < end {
        let (tag, data) = rclient.frames.recv_timeout(Duration::from_secs(5)).expect("frame").expect("open");
        rsim.receive(tag, &data).expect("frame");
        rsim.update(hw, 0.0).expect("client update");
    }
    let old_host_out = !cw.resource::<Game>().players[0].alive;
    println!("host left at tick {old_tick}; the client took over at tick {taken_at} and the old host rejoined; at tick {end} hashes equal: {}, mismatches {mismatches2}, old host's player resigned: {old_host_out}", state_hash(&make_snapshot(cw)) == rsim.confirmed_hash());
    assert_eq!(state_hash(&make_snapshot(cw)), rsim.confirmed_hash(), "new host and rejoined client diverged");
    assert_eq!(mismatches2, 0);
    assert!(old_host_out, "the old host's player did not resign");
    assert!(!cw.resource::<Ais>().0.is_empty(), "the new host runs no AI");

    drop(rclient);
    loop {
        match host2.events.recv_timeout(Duration::from_secs(2)).expect("left") {
            HostEvent::Left(id) => {
                println!("conn {id} left cleanly");
                break;
            }
            _ => {}
        }
    }
    println!("nettest OK");
}

/// `--nettest`: records `turns` the way a game does (through a file), plays the file back in a
/// fresh world and checks the state at `end` against `want`, also after jumping back half way.
fn check_replay(defs: &Defs, map: &MapData, start: &Snapshot, turns: Vec<replay::Turn>, hashes: Vec<(u32, u64)>, end: u32, want: u64, who: &str) {
    let dir = std::env::temp_dir().join(format!("lr-nettest-replays-{}", std::process::id()));
    let info = ReplayInfo::new(&start.game, &map.name, &defs.pack.name, 0);
    let mut rec = Recorder::start(&dir, &info, &ReplayStart { map: map.clone(), pack: (*defs.pack).clone(), state: start.clone() }).expect("replay file");
    let n = turns.iter().filter(|t| !t.1.is_empty()).count();
    for (t, c) in turns {
        rec.push(t, c);
    }
    for (t, h) in &hashes {
        rec.hash(*t, *h);
    }
    rec.finish(None);
    let path = rec.path.clone();
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    let l = replay::load(&path).expect("load replay");
    assert_eq!(l.end, end, "{who}'s replay ends early");
    let mut app = headless(Defs::from_pack(l.start.pack.clone()).expect("replay data"));
    let w = app.world_mut();
    let mut pb = Playback::begin(w, l);
    while Playback::tick(w) < end {
        pb.step(w, false);
    }
    let got = state_hash(&make_snapshot(w));
    pb.rewind(w, end / 2);
    let back = Playback::tick(w);
    while Playback::tick(w) < end {
        pb.step(w, true);
    }
    let again = state_hash(&make_snapshot(w));
    println!("{who}'s replay: {n} ticks with commands, {} fingerprints, {size} bytes; played back to tick {end}: same state {}, again from tick {back}: {}", hashes.len(), got == want, again == want);
    assert_eq!(got, want, "{who}'s replay plays back differently");
    assert_eq!(again, want, "{who}'s replay differs after jumping back");
    assert!(pb.desync.is_none() && !hashes.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--replaytest FILE.lrr`: plays a recorded replay to its end headless and checks it against the
/// state fingerprints it holds (a game recorded by another version, or a simulation that is not
/// deterministic, shows the first tick that differs).
pub(super) fn replaytest(path: &str) {
    let l = replay::load(std::path::Path::new(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    let (end, prints) = (l.end, l.hashes.len());
    let mut app = headless(Defs::from_pack(l.start.pack.clone()).expect("replay data"));
    let w = app.world_mut();
    let mut pb = Playback::begin(w, l);
    let clock = std::time::Instant::now();
    while Playback::tick(w) < end && pb.desync.is_none() {
        pb.step(w, false);
    }
    match pb.desync {
        None => println!("replay OK: {end} ticks, {prints} fingerprints all equal ({:.1} s)", clock.elapsed().as_secs_f32()),
        Some(t) => {
            println!("replay differs from tick {t} on ({end} ticks, {prints} fingerprints)");
            std::process::exit(1);
        }
    }
}

/// Equal-cost fights of tanks against their counters on open, flat ground, and in a wood
/// (`--combattest` with `LR_TEST=tanks`). Prints the mass each side has left.
pub(super) fn tank_tests(defs: &Defs) {
    let faction = defs.playable_factions()[0] as u8;
    let fights: &[(&str, usize, &str, usize)] = &[
        ("crony", 1, "trooper", 8),
        ("overtaker", 2, "trooper", 10),
        ("crony", 2, "trooper", 17),
        ("crony", 1, "at_trooper", 3),
        ("crony", 1, "sniper_trooper", 4),
        ("crony", 1, "robin", 1),
        ("overtaker", 2, "dragoon", 2),
        ("crony", 1, "mbfag", 3),
        ("crony", 1, "pike", 3),
    ];
    let custom: Vec<(String, usize, String, usize)> = std::env::var("LR_FIGHTS")
        .unwrap_or_default()
        .split(';')
        .filter_map(|f| {
            let p: Vec<&str> = f.split(':').collect();
            (p.len() == 4).then(|| (p[0].to_string(), p[1].parse().unwrap(), p[2].to_string(), p[3].parse().unwrap()))
        })
        .collect();
    let custom: Vec<(&str, usize, &str, usize)> = custom.iter().map(|(a, b, c, d)| (a.as_str(), *b, c.as_str(), *d)).collect();
    let fights: &[(&str, usize, &str, usize)] = if custom.is_empty() { fights } else { &custom };
    let woods: &[bool] = if std::env::var("LR_OPEN").is_ok() { &[false] } else { &[false, true] };
    for &wood in woods {
        println!("== Tanks, equal mass, {}", if wood { "trees scattered around" } else { "open ground" });
        for &(tank, nt, foe, nf) in fights {
            for seed in [1u64, 2, 3] {
                let mut app = headless(defs.clone());
                let mut map = MapData::generate(128, 4242 + seed, 2);
                map.heights.iter_mut().for_each(|h| *h = 2.0);
                map.feature_kinds = vec![];
                map.features = vec![];
                if wood {
                    map.feature_kinds.push("oak".into());
                    let mut r = seed.wrapping_mul(2654435761) as u32;
                    let mut rnd = || {
                        r ^= r << 13;
                        r ^= r >> 17;
                        r ^= r << 5;
                        (r % 10000) as f32 / 10000.0
                    };
                    for _ in 0..120 {
                        let p = v2(60.0 + rnd() * 140.0, 90.0 + rnd() * 80.0);
                        map.features.push(Feature { kind: 0, pos: p, yaw: 0.0, scale: 1.0 });
                    }
                }
                map.rebuild_blocked();
                let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
                setup_game(app.world_mut(), map.clone(), &setup);
                let world = app.world_mut();
                let mut game = world.resource::<Game>().clone();
                let mut tanks = vec![];
                let mut foes = vec![];
                {
                    let mut commands = world.commands();
                    for k in 0..nt {
                        tanks.push(spawn_unit(&mut commands, defs, &mut game, &map, defs.id(tank).unwrap(), 0, v2(80.0, 126.0 + k as f32 * 4.0), 0.0, true, 0));
                    }
                    for k in 0..nf {
                        let row = (k / 6) as f32;
                        let col = (k % 6) as f32;
                        foes.push(spawn_unit(&mut commands, defs, &mut game, &map, defs.id(foe).unwrap(), 1, v2(190.0 + row * 3.0, 118.0 + col * 3.0 + seed as f32), 3.14, true, 0));
                    }
                }
                world.insert_resource(game);
                world.flush();
                // The commanders wait in far corners, out of the fight.
                let fighters: Vec<u32> = tanks.iter().chain(foes.iter()).copied().collect();
                for (u, mut b) in world.query::<(&Unit, &mut Body)>().iter_mut(world) {
                    if !fighters.contains(&u.id) {
                        b.pos = if u.owner == 0 { v2(12.0, 12.0) } else { v2(244.0, 244.0) };
                    }
                }
                world.resource_mut::<Nav>().dirty = true;
                // Both sides attack-move into each other.
                let mut q = world.resource_mut::<CommandQueue>();
                q.0.push((0, Command::Orders { ids: tanks.clone(), orders: vec![Order::AttackMove(v2(200.0, 128.0))], queue: false }));
                q.0.push((1, Command::Orders { ids: foes.clone(), orders: vec![Order::AttackMove(v2(70.0, 128.0))], queue: false }));
                let mut end = 0;
                let left = |world: &mut World, owner: u8| -> (usize, f32) {
                    let ids = if owner == 0 { &tanks } else { &foes };
                    let mut n = 0;
                    let mut m = 0.0;
                    for (u, h) in world.query::<(&Unit, &Health)>().iter(world) {
                        let d = &defs.units[u.def as usize];
                        if ids.contains(&u.id) && h.0 > 0.0 {
                            n += 1;
                            m += d.cost.mass * h.0 / d.hp;
                        }
                    }
                    (n, m)
                };
                for t in 0..3000 {
                    world.run_schedule(SimTick);
                    end = t;
                    if t % 10 == 0 && (left(world, 0).0 == 0 || left(world, 1).0 == 0) {
                        break;
                    }
                }
                let (a, am) = left(world, 0);
                let (b, bm) = left(world, 1);
                let cost = |n: &str, k: usize| defs.units[defs.id(n).unwrap() as usize].cost.mass * k as f32;
                println!(
                    "  {nt} {tank} ({:.0}) vs {nf} {foe} ({:.0}) seed {seed}: {a} tanks left ({am:.0} mass worth), {b} {foe} left ({bm:.0}), {:.0} s",
                    cost(tank, nt),
                    cost(foe, nf),
                    end as f32 / 10.0
                );
            }
        }
    }
}

/// Units looking after themselves (`sim::tactics`): kiting, giving way, staying there, obeying orders
/// (`--combattest`, or alone with `LR_TEST=tactics`).
pub(super) fn tactics_tests(defs: &Defs) {
    if ["crony", "overtaker", "radar_car", "robin", "surf", "at_trooper", "gunboat", "fishing_boat", "radar_tower"].iter().any(|n| defs.id(n).is_none()) {
        return;
    }
    let faction = defs.playable_factions()[0] as u8;
    let leash = defs.rules.tactics_leash;
    let far = |i: u32| v2(16.0 + i as f32 * 224.0, 16.0 + i as f32 * 224.0);
    // Flat ground or open water, a radar tower that sees everything for each side, the commanders in far corners.
    // `units`: (type, owner, position, facing).
    let world_with = |sea: bool, units: &[(&str, u8, V2, f32)]| -> (App, Vec<u32>) {
        let mut d = defs.clone();
        let tower = d.id("radar_tower").unwrap() as usize;
        d.units[tower].radar = 400.0;
        let mut app = headless(d);
        let mut map = MapData::generate(128, 4242, 2);
        map.lakes.clear();
        map.lake_of.clear();
        map.feature_kinds = vec![];
        map.features = vec![];
        map.water = if sea { 10.0 } else { 0.0 };
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = (0..2).map(|i| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        let world = app.world_mut();
        let mut game = world.resource::<Game>().clone();
        let ids: Vec<u32> = {
            let mut commands = world.commands();
            for i in 0..2 {
                spawn_unit(&mut commands, defs, &mut game, &map, defs.id("radar_tower").unwrap(), i as u8, v2(40.0 + i as f32 * 180.0, 16.0 + i as f32 * 224.0), 0.0, true, 0);
            }
            units.iter().map(|&(n, o, p, yaw)| spawn_unit(&mut commands, defs, &mut game, &map, defs.id(n).unwrap(), o, p, yaw, true, 0)).collect()
        };
        world.insert_resource(game);
        world.flush();
        for (u, mut b) in world.query::<(&Unit, &mut Body)>().iter_mut(world) {
            if defs.factions.iter().any(|f| f.commander == Some(u.def)) {
                b.pos = far(u.owner as u32);
            }
        }
        world.resource_mut::<Nav>().dirty = true;
        (app, ids)
    };
    let order = |world: &mut World, owner: u8, ids: &[u32], o: Order| world.resource_mut::<CommandQueue>().0.push((owner, Command::Orders { ids: ids.to_vec(), orders: vec![o], queue: false }));
    let at = |world: &mut World, id: u32| -> Option<(V2, f32)> { world.query::<(&Unit, &Body, &Health)>().iter(world).find(|(u, ..)| u.id == id).map(|(_, b, h)| (b.pos, h.0)) };
    let secs = |world: &mut World, n: u32| (0..n * 10).for_each(|_| world.run_schedule(SimTick));

    // 1. Kiting: a unit that outranges what drives at it, with its own tactics and standing its ground.
    let fights: &[(bool, &str, usize, &str, usize)] = &[(false, "crony", 1, "overtaker", 2), (false, "robin", 2, "overtaker", 2), (false, "crony", 1, "surf", 5), (false, "at_trooper", 3, "overtaker", 2), (true, "gunboat", 1, "fishing_boat", 3)];
    let (mut better, mut strayed, mut cost) = (0, false, false);
    for &(sea, name, n, foe, nf) in fights {
        let mut worth = [0.0f32; 2];
        for hold in [true, false] {
            let start: Vec<V2> = (0..n).map(|k| v2(110.0, 124.0 + k as f32 * 6.0)).collect();
            let mut units: Vec<(&str, u8, V2, f32)> = start.iter().map(|p| (name, 0u8, *p, 0.0)).collect();
            units.extend((0..nf).map(|k| (foe, 1u8, v2(225.0, 118.0 + k as f32 * 6.0), 3.14)));
            // (Standing ones may still step behind cover or aside for a clear shot.)
            let (mut app, ids) = world_with(sea, &units);
            let world = app.world_mut();
            if hold {
                world.resource_mut::<CommandQueue>().0.push((0, Command::HoldGround { ids: ids[..n].to_vec(), on: true }));
            }
            order(world, 1, &ids[n..], Order::AttackMove(v2(30.0, 126.0)));
            let mut moved = 0.0f32;
            let mut end = 0;
            for t in 0..1800 {
                world.run_schedule(SimTick);
                end = t;
                if t % 10 == 0 && std::env::var("LR_TRACE").is_ok() {
                    for (u, b, h, m, w) in world.query::<(&Unit, &Body, &Health, &Mover, &Weapons)>().iter(world) {
                        if ids.contains(&u.id) {
                            println!("    {t} #{} at {:.0},{:.0} yaw {:.2} hp {:.0} rev {} to {:?} cd {:.1} aim {:.1} gun {:.2} target {} {:?}", u.id, b.pos.x, b.pos.y, b.yaw, h.0, m.reversing, m.goal, w.list[0].cd, w.list[0].aim, w.list[0].yaw, w.list[0].target, m.tactic);
                        }
                    }
                }
                for (k, id) in ids[..n].iter().enumerate() {
                    if let Some((p, _)) = at(world, *id) {
                        moved = moved.max(p.dist(start[k]));
                    }
                }
                if ids[..n].iter().all(|i| at(world, *i).is_none()) || ids[n..].iter().all(|i| at(world, *i).is_none()) {
                    break;
                }
            }
            let share = |world: &mut World, ids: &[u32], name: &str| ids.iter().filter_map(|i| at(world, *i)).map(|(_, h)| h).sum::<f32>() / (defs.get(defs.id(name).unwrap()).hp * ids.len() as f32);
            let (own, foes) = (share(world, &ids[..n], name), share(world, &ids[n..], foe));
            worth[hold as usize] = own - foes;
            println!("== Tactics: {n} {name} against {nf} {foe} driving at them, {}: {:.0}% of ours left, {:.0}% of theirs, {:.0} s, moved up to {moved:.0}", if hold { "standing their ground" } else { "on their own" }, own * 100.0, foes * 100.0, end as f32 / 10.0);
            strayed |= if hold { moved >= 11.0 } else { moved <= 3.0 || moved >= leash + 6.0 };
        }
        better += (worth[0] > worth[1]) as i32;
        cost |= worth[0] < worth[1] - 0.15;
    }
    assert!(!strayed, "units on their own back off within the leash, those told to stand stay");
    assert!(!cost, "backing off must not cost the fight");
    assert!(better >= 2, "kiting pays off where the guns outrange the enemy by much");

    // 2. An unarmed unit gets away from a tank coming at it, and stays where it ended up once it is gone.
    let post = v2(120.0, 128.0);
    let (mut app, ids) = world_with(false, &[("radar_car", 0, post, 0.0), ("overtaker", 1, v2(215.0, 128.0), 3.14)]);
    let world = app.world_mut();
    order(world, 1, &ids[1..], Order::Move(v2(178.0, 128.0)));
    secs(world, 25);
    let away = at(world, ids[0]).map(|p| p.0);
    world.resource_mut::<CommandQueue>().0.push((1, Command::SelfDestruct { ids: vec![ids[1]] }));
    secs(world, 40);
    let later = at(world, ids[0]).map(|p| p.0);
    println!("== Tactics: a radar car {:?} from its post with a tank closing in, {:?} long after it is gone", away.map(|p| p.dist(post)), later.map(|p| p.dist(post)));
    assert!(away.is_some_and(|p| p.dist(post) > 3.0) && later.zip(away).is_some_and(|(l, a)| l.dist(a) < 6.0 && l.dist(post) > 3.0), "gives way and stays there");

    // 3. A move order is obeyed, whatever is in the way.
    let (mut app, ids) = world_with(false, &[("crony", 0, v2(80.0, 128.0), 0.0), ("overtaker", 1, v2(200.0, 128.0), 3.14)]);
    let world = app.world_mut();
    order(world, 0, &ids[..1], Order::Move(v2(130.0, 128.0)));
    order(world, 1, &ids[1..], Order::Move(v2(150.0, 128.0)));
    let mut back = 0.0f32;
    let mut best = 0.0f32;
    for _ in 0..150 {
        world.run_schedule(SimTick);
        if let Some((p, _)) = at(world, ids[0]) {
            best = best.max(p.x);
            back = back.max(best - p.x);
        }
    }
    println!("== Tactics: a tank ordered to move at an enemy gets to {best:.0} (from 80) without turning back (gave up {back:.1})");
    assert!(best > 100.0 && back < 1.0, "a move order is obeyed");

    // 4. An enemy that stands still makes nobody shuffle about.
    let (mut app, ids) = world_with(false, &[("radar_car", 0, post, 0.0), ("overtaker", 1, v2(182.0, 128.0), 3.14)]);
    let world = app.world_mut();
    secs(world, 20);
    let d = at(world, ids[0]).map(|p| p.0.dist(post));
    println!("== Tactics: with a tank parked just outside its range a radar car moves {d:?}");
    assert!(d.is_some_and(|d| d < 0.5), "a parked enemy scares nobody");
}

/// Insurgence (`--combattest`, or alone with `LR_TEST=insurgence`): the leader starts with his car; an organizer fits a
/// neutral house out as a workshop that stays a covert, never-targeted house to the enemy and builds a militiaman; a
/// tier 1 builder cannot fit out a big building; the side does not fall with its leader but with its last unit.
pub(super) fn insurgence_tests(defs: &Defs) {
    let Some(fi) = defs.factions.iter().position(|f| f.id == "insurgence") else { return };
    let enemy = defs.playable_factions().into_iter().find(|f| *f != fi).unwrap_or(0) as u8;
    let world_with = |a: u8, b: u8| -> (App, MapData) {
        let mut app = headless(defs.clone());
        let mut map = MapData::generate(128, 4242, 2);
        map.heights.iter_mut().for_each(|h| *h = 2.0);
        map.feature_kinds = vec![];
        map.features = vec![];
        map.rebuild_blocked();
        let setup: Vec<PlayerSetup> = [a, b].iter().enumerate().map(|(i, f)| PlayerSetup { name: format!("P{i}"), team: i as u8, is_ai: false, slot: i, color: i as u8, faction: *f }).collect();
        setup_game(app.world_mut(), map.clone(), &setup);
        for p in app.world_mut().resource_mut::<Game>().players.iter_mut() {
            p.energy = 100000.0;
            p.max_energy = 100000.0;
            p.mass = 100000.0;
            p.max_mass = 100000.0;
        }
        (app, map)
    };
    let spawn = |world: &mut World, map: &MapData, name: &str, owner: u8, pos: V2| -> u32 {
        let mut game = world.resource::<Game>().clone();
        let id = {
            let mut commands = world.commands();
            spawn_unit(&mut commands, defs, &mut game, map, defs.id(name).expect("unit"), owner, pos, 0.0, true, 0)
        };
        world.insert_resource(game);
        world.flush();
        world.resource_mut::<Nav>().dirty = true;
        id
    };
    let info = |world: &mut World, id: u32| -> Option<(longrange::data::DefId, u8, f32, bool, bool)> {
        world.query::<(&Unit, &Health, Has<Disguise>, Has<UnderConstruction>)>().iter(world).find(|(u, ..)| u.id == id).map(|(u, h, d, uc)| (u.def, u.owner, h.0, d, uc))
    };
    let order = |world: &mut World, owner: u8, ids: Vec<u32>, o: Order| world.resource_mut::<CommandQueue>().0.push((owner, Command::Orders { ids, orders: vec![o], queue: false }));

    // 1. The leader starts with a car beside him.
    {
        let (mut app, _) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        let units: Vec<longrange::data::DefId> = world.query::<&Unit>().iter(world).filter(|u| u.owner == 0).map(|u| u.def).collect();
        let (leader, sedan) = (defs.id("leader").unwrap(), defs.id("sedan").unwrap());
        println!("== Insurgence start: {} units: leader {}, sedan {}", units.len(), units.contains(&leader), units.contains(&sedan));
        assert!(units.contains(&leader) && units.contains(&sedan), "leader and car at the start");
    }

    // 2. Fitting a house out; a big building needs a better builder; the neutral look.
    for (target, builder, want_def) in [("house", "organizer", Some("workshop2")), ("apartment", "organizer", None), ("apartment", "foreman", Some("workshop4")), ("khata", "organizer", None), ("pylon", "organizer", Some("workshop2")), ("refinery", "organizer", None), ("refinery", "master_builder", Some("workshop6"))] {
        let (mut app, map) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        let (pos, def) = (v2(129.0, 129.0), if target == "khata" { "generator1" } else { "workshop2" });
        let house = spawn(world, &map, target, NEUTRAL, pos);
        let org = spawn(world, &map, builder, 0, v2(118.0, 129.0));
        let lead = defs.id(def).unwrap();
        if target == "khata" {
            // (A small house: the one-cell variants of the generator.)
            let hp0 = info(world, house).map_or(0.0, |i| i.2);
            order(world, 0, vec![org], Order::Build { def: lead, pos: v2(129.0, 129.0) });
            for _ in 0..1500 {
                world.run_schedule(SimTick);
            }
            let i = info(world, house).unwrap();
            println!("== Insurgence fit-out (khata, generator): hp {hp0} -> {:.0}, def {}, owner {}", i.2, defs.get(i.0).id, i.1);
            assert!(defs.get(i.0).id == "generator1" && i.1 == 0 && i.3 && !i.4, "a one-cell house becomes the small generator");
            continue;
        }
        order(world, 0, vec![org], Order::Build { def: lead, pos });
        let mut done_at = None;
        for t in 0..2500 {
            world.run_schedule(SimTick);
            if done_at.is_none() && info(world, house).is_some_and(|i| !i.4 && i.3) {
                done_at = Some(t);
            }
        }
        let i = info(world, house).unwrap();
        println!("== Insurgence fit-out ({target} by {builder}): now {} of player {}, disguised {}, finished after {:?} ticks", defs.get(i.0).id, i.1, i.3, done_at);
        match want_def {
            Some(w) => assert!(defs.get(i.0).id == w && i.1 == 0 && i.3 && done_at.is_some(), "fit-out of {target}"),
            None => assert!(i.1 == NEUTRAL && !i.3, "{builder} must not fit out {target}"),
        }
        if target == "house" {
            // It builds a militiaman ...
            let ws = house;
            world.resource_mut::<CommandQueue>().0.push((0, Command::Produce { factory: ws, def: defs.id("militia").unwrap(), count: 1 }));
            let before = world.query::<&Unit>().iter(world).filter(|u| u.owner == 0 && u.def == defs.id("militia").unwrap()).count();
            for _ in 0..600 {
                world.run_schedule(SimTick);
            }
            let after = world.query::<&Unit>().iter(world).filter(|u| u.owner == 0 && u.def == defs.id("militia").unwrap()).count();
            println!("== Insurgence workshop: militiamen {before} -> {after}");
            assert!(after > before, "the workshop builds");
            // ... it upgrades in place to a higher tier, still disguised ...
            world.resource_mut::<CommandQueue>().0.push((0, Command::Upgrade { ids: vec![ws] }));
            let mut up_at = None;
            for t in 0..1500u32 {
                world.run_schedule(SimTick);
                if info(world, ws).is_some_and(|i| defs.get(i.0).id == "workshop2_t2" && !i.4) {
                    up_at = Some(t);
                    break;
                }
            }
            let i = info(world, ws).unwrap();
            println!("== Insurgence upgrade: workshop2 -> {} after {up_at:?} ticks, disguised {}", defs.get(i.0).id, i.3);
            assert!(up_at.is_some() && i.3 && i.1 == 0, "the fitted factory upgrades in place");
            // ... and is never shot at by itself (an enemy gun next to it keeps its fire).
            let gun = spawn(world, &map, "overtaker", 1, v2(140.0, 129.0));
            let hp = info(world, house).unwrap().2;
            for _ in 0..300 {
                world.run_schedule(SimTick);
            }
            let hp1 = info(world, house).unwrap().2;
            println!("== Insurgence covert: workshop hp {hp:.0} -> {hp1:.0} with an enemy tank 11 away");
            assert!(hp1 >= hp - 0.01, "a fitted building is not an automatic target");
            let _ = gun;
        }
    }

    // 2b. Every engineer revives wrecks, and does it quickly and cheaply.
    for builder in ["organizer", "foreman", "master_builder", "leader"] {
        let (mut app, map) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        let car = spawn(world, &map, "technical", 0, v2(129.0, 129.0));
        let eng = spawn(world, &map, builder, 0, v2(118.0, 129.0));
        world.resource_mut::<CommandQueue>().0.push((0, Command::SelfDestruct { ids: vec![car] }));
        for _ in 0..40 {
            world.run_schedule(SimTick);
        }
        let wid = world.query::<&Wreck>().iter(world).find(|w| w.piece <= 0.0 && w.def == defs.id("technical").unwrap()).map(|w| w.id);
        let Some(wid) = wid else { panic!("{builder}: the car left no wreck") };
        let mass0 = world.resource::<Game>().players[0].mass;
        order(world, 0, vec![eng], Order::Revive(wid));
        let mut back = None;
        for t in 0..2000u32 {
            world.run_schedule(SimTick);
            let n = world.query::<(&Unit, Has<UnderConstruction>)>().iter(world).filter(|(u, uc)| u.owner == 0 && !*uc && u.def == defs.id("technical").unwrap()).count();
            if n > 0 {
                back = Some(t);
                break;
            }
        }
        let paid = mass0 - world.resource::<Game>().players[0].mass;
        println!("== Insurgence revive ({builder}): technical back after {back:?} ticks, {paid:.0} mass paid (the car costs {})", defs.get(defs.id("technical").unwrap()).cost.mass);
        assert!(back.is_some(), "{builder} revives a wreck");
    }

    // 2c. The bomb truck races at a target, blows itself up and hurts it (near, far, a building, on hills, a ground order).
    for (case, foe_def, foe_at, hills, ground_order) in [
        ("near tank", "crony", v2(118.0, 129.0), false, false),
        ("far tank", "crony", v2(165.0, 129.0), false, false),
        ("building", "land_factory", v2(150.0, 129.0), false, false),
        ("tank on hills", "crony", v2(140.0, 129.0), true, false),
        ("ground order", "crony", v2(130.0, 129.0), false, true),
    ] {
        let (mut app, map) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        if hills {
            let mut m = world.resource::<MapData>().clone();
            let vx = m.vx();
            for (i, h) in m.heights.iter_mut().enumerate() {
                let (x, z) = ((i % vx) as f32, (i / vx) as f32);
                *h = 2.0 + 3.0 * (x * 0.35).sin() + 2.0 * (z * 0.3).cos();
            }
            world.insert_resource(m);
        }
        let truck = spawn(world, &map, "bomb_truck", 0, v2(100.0, 129.0));
        let foe = spawn(world, &map, foe_def, 1, foe_at);
        // A scout of ours that sees the target (the truck alone sees 22).
        let _scout = spawn(world, &map, "militia", 0, v2(foe_at.x - 8.0, foe_at.y + 10.0));
        let hp0 = info(world, foe).map_or(0.0, |i| i.2);
        if ground_order {
            order(world, 0, vec![truck], Order::AttackGround { pos: foe_at, radius: 0.0 });
        } else {
            order(world, 0, vec![truck], Order::Attack(foe));
        }
        let mut done = None;
        for t in 0..900u32 {
            world.run_schedule(SimTick);
            if info(world, truck).is_none() {
                done = Some(t);
                break;
            }
        }
        if done.is_none() {
            let st = world.query::<(&Unit, &Body, &Orders)>().iter(world).find(|(u, ..)| u.id == truck).map(|(_, b, o)| (b.pos, o.0.clone()));
            println!("   (truck still at {st:?}, target at {foe_at:?})");
        }
        for _ in 0..5 {
            world.run_schedule(SimTick);
        }
        let hp1 = info(world, foe).map_or(0.0, |i| i.2);
        println!("== Insurgence bomb truck ({case}): target hp {hp0:.0} -> {hp1:.0}, truck gone after {done:?} ticks");
        assert!(hp1 < hp0 * 0.6 && done.is_some(), "the bomb truck blows up on its target: {case}");
    }

    // 2d. Insurgence infantry take an enemy factory over when ordered (a minute of one man's work, shared by several);
    // the Coalition's own troopers cannot, and armed defenders next to it stop the capture.
    for (case, men, guard, by_enemy_trooper) in [("four militia", 4, false, false), ("guarded", 4, true, false), ("coalition trooper", 4, false, true)] {
        let (mut app, map) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        world.resource_mut::<Game>().infantry_capture = true;
        let (taker, from) = if by_enemy_trooper { ("trooper", 1u8) } else { ("militia", 0u8) };
        let at = v2(150.0, 129.0);
        let fac = spawn(world, &map, "land_factory", 1 - from, at);
        let mut ids = vec![];
        for k in 0..men {
            ids.push(spawn(world, &map, taker, from, v2(138.0, 126.0 + 1.5 * k as f32)));
        }
        if guard {
            spawn(world, &map, "crony", 1, v2(152.0, 133.0));
        }
        for id in &ids {
            order(world, from, vec![*id], Order::Capture(fac));
        }
        let mut done = None;
        for t in 0..900u32 {
            world.run_schedule(SimTick);
            if info(world, fac).map_or(false, |i| i.1 == from) {
                done = Some(t);
                break;
            }
        }
        println!("== Insurgence factory capture ({case}): taken after {done:?} ticks");
        assert!(done.is_some() == (case == "four militia"), "factory capture: {case}");
    }

    // 2e. The Cells AI itself takes an undefended enemy factory over with its infantry (instead of shooting it down).
    for (case, kind, guard) in [("cells", AiKind::Cells, false), ("partisans", AiKind::Partisans, false), ("saboteurs", AiKind::Saboteurs, false), ("cells, guarded", AiKind::Cells, true)] {
        let (mut app, map) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        world.resource_mut::<Game>().infantry_capture = true;
        world.resource_mut::<Game>().players[0].ai_kind = kind.id();
        world.insert_resource(Ais(vec![Ai::with_kind(0, 7, kind)]));
        spawn(world, &map, "workshop2", 0, v2(100.0, 129.0));
        for k in 0..7 {
            spawn(world, &map, if k % 2 == 0 { "militia" } else { "rpg" }, 0, v2(104.0 + 1.5 * k as f32, 126.0));
        }
        let fac = spawn(world, &map, "land_factory", 1, v2(150.0, 129.0));
        if guard {
            spawn(world, &map, "trooper", 1, v2(152.0, 133.0));
        }
        // A scout stands where it sees the factory, so the AI knows about it.
        spawn(world, &map, "militia", 0, v2(135.0, 129.0));
        let mut done = None;
        for t in 0..6000u32 {
            world.run_schedule(SimTick);
            if info(world, fac).map_or(false, |i| i.1 == 0) {
                done = Some(t);
                break;
            }
        }
        println!("== Insurgence AI factory capture ({case}): taken after {done:?} ticks | {}", world.resource::<Ais>().0[0].debug());
        assert!(done.is_some(), "the {case} AI takes the undefended factory");
    }

    // 3b. Last stand countdown: 20 or fewer units left (once the side was bigger or lost its leader) = two minutes to
    // defeat, cancelled by growing back; without the leader nothing hides any more.
    {
        let (mut app, map) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        for k in 0..30 {
            spawn(world, &map, "militia", 0, v2(110.0 + (k % 6) as f32 * 2.0, 100.0 + (k / 6) as f32 * 2.0));
        }
        for _ in 0..20 {
            world.run_schedule(SimTick);
        }
        let doom0 = world.resource::<Game>().players[0].doom;
        assert!(doom0 == 0 && world.resource::<Game>().players[0].armed, "a side with more than 20 units has no countdown");
        let ids: Vec<u32> = world.query::<&Unit>().iter(world).filter(|u| u.owner == 0 && u.def == defs.id("militia").unwrap()).map(|u| u.id).collect();
        for id in ids.iter().take(15) {
            world.resource_mut::<Effects>().damage.push((*id, 1.0e9, 0, NOBODY));
        }
        for _ in 0..30 {
            world.run_schedule(SimTick);
        }
        let doom1 = world.resource::<Game>().players[0].doom;
        println!("== Insurgence last stand countdown: doom {doom1} ticks with 17 left");
        assert!(doom1 > 1000 && doom1 <= 1200 && world.resource::<Game>().players[0].alive, "twenty or fewer start a two minute countdown");
        for k in 0..6 {
            spawn(world, &map, "militia", 0, v2(130.0 + k as f32 * 2.0, 100.0));
        }
        for _ in 0..5 {
            world.run_schedule(SimTick);
        }
        assert!(world.resource::<Game>().players[0].doom == 0, "growing back above 20 stops the countdown");
        for _ in 0..6 {
            let id = world.query::<&Unit>().iter(world).find(|u| u.owner == 0 && u.def == defs.id("militia").unwrap()).map(|u| u.id).unwrap();
            world.resource_mut::<Effects>().damage.push((id, 1.0e9, 0, NOBODY));
            for _ in 0..3 {
                world.run_schedule(SimTick);
            }
        }
        let leader = world.query::<&Unit>().iter(world).find(|u| u.owner == 0 && u.def == defs.id("leader").unwrap()).map(|u| u.id).unwrap();
        world.resource_mut::<Effects>().damage.push((leader, 1.0e9, 0, NOBODY));
        let mut over = None;
        for t in 0..1400u32 {
            world.run_schedule(SimTick);
            if !world.resource::<Game>().players[0].alive {
                over = Some(t);
                break;
            }
        }
        let g = world.resource::<Game>();
        println!("== Insurgence last stand countdown: beaten after {over:?} ticks, exposed {}, winner {:?}", g.players[0].exposed, g.winner);
        assert!(over.is_some_and(|t| (1100..=1300).contains(&t)) && g.players[0].exposed && g.winner == Some(1), "the countdown ends in defeat");
    }

    // 3. Losing the leader does not end the side; losing everything does.
    {
        let (mut app, _) = world_with(fi as u8, enemy);
        let world = app.world_mut();
        let ids: Vec<(u32, longrange::data::DefId)> = world.query::<&Unit>().iter(world).filter(|u| u.owner == 0).map(|u| (u.id, u.def)).collect();
        let leader = defs.id("leader").unwrap();
        for (id, d) in &ids {
            if *d == leader {
                world.resource_mut::<Effects>().damage.push((*id, 1.0e9, 0, NOBODY));
            }
        }
        for _ in 0..30 {
            world.run_schedule(SimTick);
        }
        let alive = world.resource::<Game>().players[0].alive;
        let winner = world.resource::<Game>().winner;
        println!("== Insurgence last stand: after the leader fell: alive {alive}, winner {winner:?}");
        assert!(alive && winner.is_none(), "a side without its leader fights on");
        for (id, _) in &ids {
            world.resource_mut::<Effects>().damage.push((*id, 1.0e9, 0, NOBODY));
        }
        for _ in 0..40 {
            world.run_schedule(SimTick);
        }
        let alive = world.resource::<Game>().players[0].alive;
        let winner = world.resource::<Game>().winner;
        println!("== Insurgence last stand: after everything fell: alive {alive}, winner {winner:?}");
        assert!(!alive && winner == Some(1), "a side with nothing left is beaten");
    }
}
