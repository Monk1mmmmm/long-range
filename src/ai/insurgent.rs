//! The Insurgence AIs (`AiKind::Cells`, `Partisans`, `Saboteurs`): asymmetric war with no base.
//!
//! What they do, in one engine and three sets of numbers (`Profile`):
//! - **Fit out, never build**: builders turn neutral (and their own) buildings into workshops, generators and
//!   recyclers, spread out over the map so that one raid never takes the whole network (`economy`). Where there is
//!   nothing to fit out, or when the type likes isolation (Partisans), they raise a hideout of shacks far from every
//!   enemy and fit that out (`found_hideout`).
//! - **Cells** (`Squad`): fighters gather in small squads around a fitted building and hide in it (the garrison
//!   sees and fires from the roof). A squad strikes only a target it beats on the spot, from a staging point out of
//!   the enemy's sight, together with other squads when there are some (`Mission`: stage, wait for each other, go at
//!   the same time at a common pace), then withdraws as soon as the odds turn and hides until the cooldown ran out
//!   (`war`). A raid prefers what costs the enemy most: its engineers, then its tech (radar, factories, artillery,
//!   extractors), never a fortress.
//! - **Scouting**: squads with nothing to hit walk to the enemy's start and expansions and look (`Mode::Recon`).
//! - **Factory capture**: a strike on an enemy factory with nobody armed beside it sends the squad's infantry to take it
//!   over (`Order::Capture`, when the lobby allows infantry capture); the factory then builds for us (`production`).
//! - **Bomb trucks and FPV** go for the dearest known buildings (`trucks`), as many as the building's hit points ask.
//! - **Revival** (`salvage`): engineers walk to wrecks (the enemy's most of all: a revived tank is the enemy's tank
//!   lost and ours gained) when nothing armed stands near, and after a won raid they come while the squad covers
//!   them. A revived unit that is not of our own faction is an asset: the squad that holds one backs off sooner
//!   when it is hurt.
//! - **Production** picks by what the enemy fields (`production`): rockets and mines against armour, machine guns
//!   against infantry, flak against aircraft, and cheap numbers over single dear units.
//!
//! Nothing here is simulation state; after a host migration a new `State` starts and learns the map again.
//! `LR_AIOFF=` parts: `fit` (no fit-outs), `raids` (no strikes), `revive` (no revival), `trucks`, `capture` (no factory capture).
use super::brain::{self, Info, Role};
use super::{find_spot_where, AiKind, Ctx, Mine};
use crate::data::{DefId, UnitDef};
use crate::map::*;
use crate::sim::Command;
use crate::sim::*;
use std::collections::BTreeMap;

/// Numbers that tell the three types apart.
#[derive(Clone, Copy)]
pub struct Profile {
    /// Largest squad, smallest squad that goes out.
    squad: usize,
    min_squad: usize,
    /// Builders wanted (grows with the minutes), workshops wanted.
    builders: usize,
    workshops: usize,
    /// Fitted buildings of one kind are kept this far apart.
    spread: f32,
    /// How much the fit-out prefers places far from the enemy (0 = none).
    remote: f32,
    /// Isolated hideouts to raise.
    hideouts: usize,
    /// How far a raid goes, share of the map's extent.
    reach: f32,
    /// A squad strikes when its power times this beats what it expects there.
    ambush: f32,
    /// Squads in one operation, staging distance, ticks of rest after a raid.
    ops: usize,
    stage: f32,
    cooldown: u32,
    /// Weights: bomb trucks / suicide, vehicles, infantry, indirect fire.
    trucks: f32,
    vehicles: f32,
    infantry: f32,
    arty: f32,
    /// Engineers on revival duty (share), value of enemy engineers and of tech as targets.
    salvage: f32,
    hunt_eng: f32,
    hunt_tech: f32,
}

pub fn profile(kind: AiKind) -> Profile {
    let base = Profile {
        squad: 6, min_squad: 3, builders: 6, workshops: 5, spread: 45.0, remote: 0.0, hideouts: 0, reach: 0.45, ambush: 1.5, ops: 3, stage: 52.0, cooldown: 450,
        trucks: 0.4, vehicles: 0.5, infantry: 1.0, arty: 0.5, salvage: 0.5, hunt_eng: 2.5, hunt_tech: 1.4,
    };
    match kind {
        // A net of small cells all over the town: many workshops, many small squads, local hunting.
        AiKind::Cells => Profile { squad: 6, min_squad: 4, builders: 8, workshops: 7, spread: 38.0, reach: 0.38, ops: 4, cooldown: 350, infantry: 1.2, ..base },
        // Isolated hideouts of slums, a few strong squads, ambushes from far out and revival of what falls.
        AiKind::Partisans => Profile { squad: 9, min_squad: 6, builders: 6, workshops: 4, spread: 60.0, remote: 1.0, hideouts: 3, reach: 0.6, ambush: 1.7, ops: 3, stage: 60.0, cooldown: 600, salvage: 0.7, arty: 0.8, vehicles: 0.35, ..base },
        // Fast vehicles and bomb trucks after the enemy's tech, anywhere on the map.
        AiKind::Saboteurs => Profile { squad: 6, min_squad: 4, builders: 5, workshops: 5, spread: 50.0, reach: 0.9, ambush: 1.3, ops: 2, stage: 45.0, cooldown: 300, trucks: 1.6, vehicles: 1.3, infantry: 0.6, arty: 0.3, hunt_tech: 2.2, salvage: 0.4, ..base },
        _ => base,
    }
}

#[derive(Clone, Copy, Debug)]
struct Foe {
    def: DefId,
    pos: V2,
    tick: u32,
    structure: bool,
    air: bool,
    hp: f32,
    max_hp: f32,
    known: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// At home, in the building.
    Hide,
    /// Walking to the staging point of a mission.
    Stage,
    /// Attacking.
    Strike,
    /// Covering the engineers that revive what the raid left.
    Cover,
    /// Going home.
    Withdraw,
    /// Looking at a point of the map.
    Recon,
}

#[derive(Clone, Debug)]
struct Squad {
    id: u32,
    ids: Vec<u32>,
    home: V2,
    mode: Mode,
    since: u32,
    /// Power when the strike began.
    power0: f32,
    mission: u32,
    /// Where the squad is going now.
    goal: V2,
    /// The cooldown after the last raid ends here.
    rest: u32,
}

#[derive(Clone, Copy, Debug)]
struct Mission {
    target: u32,
    tpos: V2,
    stage: V2,
    since: u32,
    go: bool,
}

#[derive(Default)]
pub struct State {
    info: Vec<Info>,
    /// How much of its damage a unit type of ours does to what the enemy fields (armour table over the units seen).
    eff: Vec<f32>,
    hash: u64,
    memory: BTreeMap<u32, Foe>,
    /// Neutral buildings once seen (id -> position, def): fit-out candidates stay known when out of sight.
    towns: BTreeMap<u32, (V2, DefId)>,
    squads: Vec<Squad>,
    missions: BTreeMap<u32, Mission>,
    next: u32,
    /// Buildings claimed for a fit-out (id -> builder, tick), wrecks claimed for a revival (id -> engineer, tick).
    fits: BTreeMap<u32, (u32, u32)>,
    revs: BTreeMap<u32, (u32, u32)>,
    /// Targets and spots given up on until a tick.
    bad: Vec<(V2, u32)>,
    /// Points looked at (recon) and when.
    looked: Vec<(V2, u32)>,
    /// Hideout sites founded (centre, tick).
    hideouts: Vec<(V2, u32)>,
    /// Bomb trucks sent (truck id -> target id).
    sent: BTreeMap<u32, u32>,
    /// Report: fit-outs ordered, raids launched, raids called off, revivals ordered, bomb trucks sent, hideouts, recon trips, operations, economy upgrades, factories captured.
    stats: [u32; 10],
    note: String,
    rejs: String,
    recon_next: u32,
    /// Build orders being watched for progress: builder -> (build position, tick first seen).
    jobs: BTreeMap<u32, (V2, u32)>,
    /// No builder is queued before this tick (the last one is still in the works).
    builder_next: u32,
    /// Scouting cars: car -> (point it is driving to, where it last moved, when). Points looked at lately (until a tick).
    scouts: BTreeMap<u32, (V2, V2, u32)>,
    scouted: Vec<(V2, u32)>,
    /// Mass of the wrecks worth reviving in reach at the last look (`salvage`).
    wreck_value: f32,
    /// The town the leader drove to at the start in the car the faction starts with (`ride`): home from then on.
    base: Option<V2>,
    /// Start ride: 0 not decided, 1 under way (car, town, tick started), 2 over.
    ride: u8,
    ride_to: (u32, V2, u32),
}

impl State {
    pub fn debug(&self) -> String {
        format!(
            "cells: {} squads ({} fighters), {} foes known | fit-outs {} raids {} (off {}) revivals {} trucks {} hideouts {} recon {} ops {} eco-ups {} captured {} ride {} base {:?} | {}",
            self.squads.len(),
            self.squads.iter().map(|s| s.ids.len()).sum::<usize>(),
            self.memory.len(),
            self.stats[0],
            self.stats[1],
            self.stats[2],
            self.stats[3],
            self.stats[4],
            self.stats[5],
            self.stats[6],
            self.stats[7],
            self.stats[8],
            self.stats[9],
            self.ride,
            self.base.map(|b| (b.x as i32, b.y as i32)),
            self.note
        )
    }
}

fn debug(me: u8) -> bool {
    static D: std::sync::OnceLock<Option<u8>> = std::sync::OnceLock::new();
    *D.get_or_init(|| std::env::var("LR_AIDEBUG").ok().and_then(|v| v.parse().ok())) == Some(me)
}

fn off(what: &str) -> bool {
    static OFF: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    OFF.get_or_init(|| std::env::var("LR_AIOFF").map(|v| v.split(',').map(|x| x.trim().to_string()).collect()).unwrap_or_default()).iter().any(|x| x == what)
}

/// What every phase reads.
struct W<'a> {
    cx: &'a Ctx<'a>,
    me: u8,
    team: u8,
    tick: u32,
    pf: Profile,
    mine: &'a [Mine],
}

impl W<'_> {
    fn d(&self, def: DefId) -> &UnitDef {
        self.cx.defs.get(def)
    }
    fn p(&self) -> &Player {
        &self.cx.game.players[self.me as usize]
    }
}

/// Orders given this round, one per unit; `queued` go after them.
#[derive(Default)]
struct Orders {
    now: BTreeMap<u32, Order>,
    queued: Vec<(u32, Order)>,
    pace: Vec<u32>,
    produce: Vec<(u32, DefId)>,
    upgrade: Vec<u32>,
}

impl Orders {
    fn give(&mut self, m: &Mine, o: Order) {
        if !same(m.order, m.orders, o) {
            self.now.insert(m.id, o);
        }
    }
    fn flush(self, out: &mut Vec<Command>) {
        // Same order for many units goes as one command; Move / AttackMove differ in position, so one each.
        for (id, o) in self.now {
            out.push(Command::Orders { ids: vec![id], orders: vec![o], queue: false });
        }
        for (id, o) in self.queued {
            out.push(Command::Orders { ids: vec![id], orders: vec![o], queue: true });
        }
        if !self.pace.is_empty() {
            out.push(Command::Pace { ids: self.pace });
        }
        for (f, d) in self.produce {
            out.push(Command::Produce { factory: f, def: d, count: 1 });
        }
        if !self.upgrade.is_empty() {
            out.push(Command::Upgrade { ids: self.upgrade });
        }
    }
}

fn same(cur: Option<Order>, n: usize, o: Order) -> bool {
    match (cur, o) {
        (Some(Order::Move(a)), Order::Move(b)) | (Some(Order::AttackMove(a)), Order::AttackMove(b)) => n == 1 && a.dist(b) < 6.0,
        (Some(Order::Attack(a)), Order::Attack(b)) => a == b,
        (Some(Order::Revive(a)), Order::Revive(b)) => a == b,
        (Some(Order::Load(a)), Order::Load(b)) => a == b,
        (Some(Order::Unload { pos: a, .. }), Order::Unload { pos: b, .. }) => a.dist(b) < 6.0,
        (Some(Order::Build { def: a, pos: p }), Order::Build { def: b, pos: q }) => a == b && p.dist(q) < 1.0,
        (Some(Order::AttackGround { pos: a, .. }), Order::AttackGround { pos: b, .. }) => a.dist(b) < 2.0,
        (Some(Order::ReclaimArea { pos: a, .. }), Order::ReclaimArea { pos: b, .. }) => a.dist(b) < 12.0,
        _ => false,
    }
}

pub fn run(st: &mut State, rng: &mut Rng, kind: AiKind, me: u8, cx: &Ctx, mine: &[Mine], out: &mut Vec<Command>) {
    let team = cx.game.players[me as usize].team;
    if st.info.len() != cx.defs.units.len() || st.hash != cx.defs.hash {
        st.info = cx.defs.units.iter().map(|d| brain::info(cx.defs, d, cx.defs.factions.iter().any(|f| f.commander == Some(d.idx)))).collect();
        st.hash = cx.defs.hash;
    }
    let w = W { cx, me, team, tick: cx.game.tick, pf: profile(kind), mine };
    observe(st, &w);
    let mut o = Orders::default();
    let mut busy: Vec<u32> = vec![];
    ride(st, &w, &mut o, &mut busy);
    salvage(st, &w, &mut o, &mut busy);
    economy(st, rng, &w, &mut o, &mut busy);
    production(st, &w, &mut o);
    scout(st, &w, &mut o, &busy);
    war(st, rng, &w, &mut o, &busy);
    trucks(st, &w, &mut o);
    o.flush(out);
}

// ---------------------------------------------------------------------------- what we know

fn observe(st: &mut State, w: &W) {
    let (cx, team, tick) = (w.cx, w.team, w.tick);
    let mut seen_now: Vec<u32> = vec![];
    for c in &cx.census.list {
        if c.hp <= 0.0 || c.hosted || c.mine || c.decoy || c.fieldwork {
            continue;
        }
        if c.owner == NEUTRAL && c.structure && c.done && !c.covert {
            if c.known_to(team) || st.towns.contains_key(&c.id) {
                st.towns.insert(c.id, (c.pos, c.def));
            }
            continue;
        }
        if c.owner == NEUTRAL || c.owner == HOSTILE || !hostile(team, c.team) || c.covert {
            continue;
        }
        let known = c.known_to(team);
        if known {
            st.memory.insert(c.id, Foe { def: c.def, pos: c.pos, tick, structure: c.structure, air: c.air, hp: c.hp, max_hp: c.max_hp, known: true });
            seen_now.push(c.id);
        }
    }
    // Forget the dead and the old.
    let census = &cx.census;
    st.memory.retain(|id, f| {
        let alive = census.get(*id).is_some_and(|c| c.hp > 0.0);
        let ttl = if f.structure { 30000 } else { 3000 };
        alive && tick.saturating_sub(f.tick) < ttl && census.get(*id).is_some_and(|c| hostile(team, c.team))
    });
    for f in st.memory.values_mut() {
        f.known = f.tick == tick;
    }
    st.towns.retain(|id, _| census.get(*id).is_some_and(|c| c.owner == NEUTRAL && c.hp > 0.0 && c.done));
    st.fits.retain(|_, (_, t)| tick < *t + 600);
    st.revs.retain(|_, (_, t)| tick < *t + 900);
    st.bad.retain(|b| tick < b.1);
    st.looked.retain(|b| tick < b.1);
    st.sent.retain(|t, _| census.get(*t).is_some());
    // Effect against the enemy's armour: rifles shrug off against tanks, rockets do not.
    let foes: Vec<(f32, usize)> = st.memory.values().filter(|f| !f.structure && !f.air && tick.saturating_sub(f.tick) < 3000).take(80).map(|f| (cx.defs.get(f.def).cost.mass.max(1.0), cx.defs.get(f.def).armor_id)).collect();
    let total: f32 = foes.iter().map(|f| f.0).sum();
    st.eff = cx
        .defs
        .units
        .iter()
        .map(|d| {
            let dps: f32 = d.weapons.iter().filter(|x| x.hits_land).map(|x| x.damage * x.salvo.max(1) as f32 / x.reload.max(0.1)).sum();
            if dps <= 0.0 {
                return 1.0;
            }
            if total <= 1.0 {
                // Nothing seen yet: assume half of it is armour.
                return d.weapons.iter().filter(|x| x.hits_land).map(|x| x.damage * x.salvo.max(1) as f32 / x.reload.max(0.1) * if x.damage_type == "SmallArms" { 0.55 } else { 1.0 }).sum::<f32>() / dps;
            }
            let mut e = 0.0;
            for (m, a) in &foes {
                let hit: f32 = d.weapons.iter().filter(|x| x.hits_land).map(|x| x.damage * x.salvo.max(1) as f32 / x.reload.max(0.1) * cx.defs.armor_mult(x.dtype, *a)).sum();
                e += m * hit / dps;
            }
            e / total
        })
        .collect();
}

/// Is this known enemy building a factory our infantry may take (`Game.infantry_capture`, a unit with `seize_factories`
/// among ours, and the building not yet taken)?
fn capturable(st: &State, w: &W, id: u32) -> bool {
    let cx = w.cx;
    cx.game.infantry_capture
        && !off("capture")
        && st.memory.get(&id).is_some_and(|f| f.structure)
        && cx.census.get(id).is_some_and(|t| t.hp > 0.0 && t.done && t.structure && hostile(w.team, t.team) && cx.defs.get(t.def).is_factory() && !cx.defs.get(t.def).is_fieldwork())
        && w.mine.iter().any(|m| w.d(m.def).is_infantry() && w.d(m.def).seize_factories)
}

/// The owner's faction has no infantry that could take a factory back (`seize_factories`).
fn cannot_retake(w: &W, id: u32) -> bool {
    let Some(t) = w.cx.census.get(id) else { return false };
    let f = w.cx.game.players.get(t.owner as usize).map(|p| p.faction);
    !w.cx.defs.units.iter().any(|d| d.seize_factories && Some(d.faction) == f)
}

/// Armed enemies seen lately beside `p`: the sim stops a capture while any stand within the guard radius.
fn guarded(st: &State, w: &W, p: V2) -> bool {
    let r = w.cx.defs.rules.infantry_capture_guard + 8.0;
    st.memory.values().any(|f| !f.structure && w.tick.saturating_sub(f.tick) <= 150 && f.pos.dist(p) <= r && w.d(f.def).armed())
}

/// Known enemy strength within `r` of `p` (units seen in the last `ttl` ticks, and every structure).
fn foes_near(st: &State, w: &W, p: V2, r: f32, ttl: u32) -> f32 {
    st.memory
        .values()
        .filter(|f| f.pos.dist(p) <= r && (f.structure || w.tick.saturating_sub(f.tick) <= ttl))
        .map(|f| st.info[f.def as usize].threat * (f.hp / f.max_hp.max(1.0)).clamp(0.2, 1.0) * if f.air { 0.3 } else { 1.0 })
        .sum()
}

fn my_power(st: &State, w: &W, ids: &[u32]) -> f32 {
    ids.iter().filter_map(|id| w.mine.iter().find(|m| m.id == *id)).map(|m| st.info[m.def as usize].threat * m.hp.clamp(0.2, 1.0) * st.eff.get(m.def as usize).copied().unwrap_or(1.0)).sum()
}

fn is_builder(d: &UnitDef) -> bool {
    d.is_engineer()
}

fn is_fitted(d: &UnitDef) -> bool {
    d.is_structure() && d.convert.is_some()
}

fn enemy_starts(w: &W) -> Vec<V2> {
    w.cx.game.players.iter().enumerate().filter(|(i, p)| *i as u8 != w.me && p.alive && hostile(w.team, p.team)).map(|(_, p)| p.start).collect()
}

// ---------------------------------------------------------------------------- economy

fn count_group(w: &W, group: &str) -> usize {
    w.mine.iter().filter(|m| !m.uc && w.d(m.def).convert.as_ref().is_some_and(|c| c.group == group)).count()
        + w.mine.iter().flat_map(|m| m.builds.iter()).filter(|(d, _)| w.d(*d).convert.as_ref().is_some_and(|c| c.group == group)).count()
        + w.mine.iter().filter(|m| m.uc && w.d(m.def).convert.as_ref().is_some_and(|c| c.group == group)).count()
}

fn economy(st: &mut State, rng: &mut Rng, w: &W, o: &mut Orders, busy: &mut Vec<u32>) {
    if off("fit") {
        return;
    }
    let (cx, tick) = (w.cx, w.tick);
    let minutes = tick as f32 / 600.0;
    let p = w.p();
    let starts = enemy_starts(w);
    let extent = cx.map.extent();
    let builders: Vec<&Mine> = w.mine.iter().filter(|m| !m.uc && !m.hosted && is_builder(w.d(m.def)) && !busy.contains(&m.id)).collect();
    if builders.is_empty() {
        return;
    }
    let ws = count_group(w, "workshop");
    let gen = count_group(w, "generator");
    let rec = count_group(w, "recycler");
    let aid = count_group(w, "aid_station");
    // A full bank is mass thrown away: more workshops, past the profile's number.
    let full = p.mass > p.max_mass * 0.8;
    let ws_want = ((1.0 + minutes * 0.5) as usize + usize::from(full)).min(w.pf.workshops + 3 + if full { (minutes / 4.0) as usize } else { 0 }).min(24);
    // Energy: units cost about eight times their mass in energy, so every mass a second we can make wants some
    // eight energy a second besides the upkeep of the recyclers and pumps (stalling slows everything).
    let (mut make_m, mut make_e, mut upkeep) = (0.0f32, 0.0f32, 0.0f32);
    for m in w.mine.iter() {
        let d = w.d(m.def);
        make_m += d.eco.mass;
        make_e += d.eco.energy;
        upkeep += d.eco.upkeep;
    }
    for (d, _) in w.mine.iter().flat_map(|m| m.builds.iter()) {
        make_e += w.d(*d).eco.energy;
    }
    let stall = p.power < 0.95 || (p.energy < p.max_energy * 0.2 && p.income_e < p.spend_e);
    let e_short = make_e < make_m * 7.0 + upkeep;
    // Pumps and recyclers upgrade in place: the most mass a second per mass first, one at a time (two later on),
    // only while energy keeps up (the generators follow from `e_short`).
    if !off("ecoup") && minutes > 4.0 && !stall && p.energy > p.max_energy * 0.4 {
        let running = w.mine.iter().filter(|m| m.upg && !w.d(m.def).is_factory()).count();
        if running < if minutes > 15.0 { 2 } else { 1 } {
            let mut best: Option<(u32, f32)> = None;
            for m in w.mine.iter().filter(|m| !m.uc && !m.upg && !w.d(m.def).is_factory() && w.d(m.def).eco.mass > 0.0) {
                let d = w.d(m.def);
                let Some(t) = d.upgrade_id.map(|t| w.d(t)) else { continue };
                let gain = t.eco.mass - d.eco.mass;
                if gain <= 0.0 || t.cost.mass > p.mass + p.income_m * 20.0 || (e_short && gen > 0) {
                    continue;
                }
                let v = gain / t.cost.mass.max(1.0);
                if best.map_or(true, |b| v > b.1) {
                    best = Some((m.id, v));
                }
            }
            if let Some((id, _)) = best {
                o.upgrade.push(id);
                st.stats[8] += 1;
            }
        }
    }
    // What to fit out next, most needed first.
    let mut needs: Vec<&str> = vec![];
    if ws == 0 {
        needs.push("workshop");
    }
    if stall || (e_short && gen < 1 + ws / 2 + rec / 3) {
        needs.push("generator");
    }
    needs.push(PUMP);
    if rec < 1 + ws {
        needs.push("recycler");
    }
    if e_short {
        needs.push("generator");
    }
    if ws < ws_want {
        needs.push("workshop");
    }
    if rec < 2 + ws * 2 && p.mass < 400.0 {
        needs.push("recycler");
    }
    if aid < ws / 3 && minutes > 4.0 {
        needs.push("aid_station");
    }
    // The fitted buildings already ours, for spacing.
    let fitted: Vec<(V2, String)> = w.mine.iter().filter(|m| is_fitted(w.d(m.def))).map(|m| (m.pos, w.d(m.def).convert.as_ref().map(|c| c.group.clone()).unwrap_or_default())).collect();
    let all_own: Vec<V2> = w.mine.iter().filter(|m| w.d(m.def).is_structure()).map(|m| m.pos).collect();
    // Sites in progress get help first.
    let sites: Vec<&Cen> = cx.census.list.iter().filter(|c| c.owner == w.me && c.structure && !c.done && c.revival == 0 && c.hp > 0.0).collect();
    let mut claimed_sites: Vec<u32> = vec![];
    let mut used: Vec<u32> = vec![];
    let mut need_i = 0;
    let mut no_ws_spot = false;
    // Deposits taken (by anyone) or about to be.
    let mut claimed: Vec<V2> = cx.census.list.iter().filter(|c| c.hp > 0.0 && cx.defs.get(c.def).needs_deposit).map(|c| c.pos).collect();
    claimed.extend(w.mine.iter().flat_map(|m| m.builds.iter()).filter(|(d, _)| w.d(*d).needs_deposit).map(|x| x.1));
    let home = st.base.unwrap_or(p.start);
    for b in &builders {
        // Idle only (a builder with a job keeps it, reclaiming is no job), except that a builder with armed enemies
        // close to him runs; the leader (his death unmasks the whole side and takes the energy store) sooner.
        let df = w.d(b.def);
        let is_leader = leader(w, b);
        let danger = foes_near(st, w, b.pos, if is_leader { 70.0 } else { 45.0 }, 200);
        if danger > if is_leader { 0.0 } else { 10.0 } {
            let away = if is_leader && b.pos.dist(home) > 30.0 { (home - b.pos).norm() } else { flee_dir(st, w, b.pos) };
            o.give(b, Order::Move(cx.map.clamp(b.pos + away * 40.0)));
            busy.push(b.id);
            continue;
        }
        // The leader stays at home: a job far out he drops and walks back.
        let leash = (extent * 0.2).min(90.0);
        if is_leader && b.pos.dist(home) > leash + 20.0 && !matches!(b.order, Some(Order::Move(_))) {
            o.give(b, Order::Move(home));
            continue;
        }
        // A build that never starts (the spot cannot be reached or built on) is given up after half a minute.
        let mut stuck = false;
        if let Some(Order::Build { pos, .. }) = b.order {
            let site = cx.census.list.iter().any(|c| c.owner == w.me && c.structure && c.pos.dist(pos) < 3.0 && !c.done);
            let e = st.jobs.entry(b.id).or_insert((pos, tick));
            if e.0.dist(pos) > 0.5 || site {
                *e = (pos, tick);
            } else if tick > e.1 + 300 {
                st.bad.push((pos, tick + 9000));
                st.jobs.remove(&b.id);
                stuck = true;
            }
        } else if let Some(Order::Move(_)) = b.order {
            // A walk that goes nowhere (an unreachable point) ends too.
            let e = st.jobs.entry(b.id).or_insert((b.pos, tick));
            if e.0.dist(b.pos) > 2.0 {
                *e = (b.pos, tick);
            } else if tick > e.1 + 200 {
                st.jobs.remove(&b.id);
                stuck = true;
            }
        } else {
            st.jobs.remove(&b.id);
        }
        if b.order.is_some() && !matches!(b.order, Some(Order::ReclaimArea { .. })) && !stuck {
            continue;
        }
        // Our side of the map: nearer our start than any enemy's (the remote types reach a little further). Builders
        // sent beyond that die on the way.
        let side = 0.85 + 0.25 * w.pf.remote;
        let far_ok = |q: V2| (!is_leader || q.dist(home) < leash) && q.dist(home) < starts.iter().map(|s| s.dist(q)).fold(f32::MAX, f32::min) * side;
        if let Some(s) = sites.iter().filter(|s| (!claimed_sites.contains(&s.id) || sites.len() == 1) && far_ok(s.pos)).min_by(|a, c| a.pos.dist(b.pos).partial_cmp(&c.pos.dist(b.pos)).unwrap()) {
            if s.pos.dist(b.pos) < 40.0 && claimed_sites.iter().filter(|x| **x == s.id).count() < 2 {
                claimed_sites.push(s.id);
                o.give(b, Order::Assist(s.id));
                continue;
            }
        }
        let mut order: Vec<&str> = vec![];
        for g in needs.iter().cycle().skip(need_i).take(needs.len()) {
            if !order.contains(g) {
                order.push(g);
            }
        }
        if order.is_empty() {
            continue;
        }
        let tier = df.build.as_ref().map_or(1, |x| x.tier);
        let mut chosen: Option<(DefId, (f32, u32, V2))> = None;
        for group in order {
        if group == PUMP {
            // Hand pumps on free deposits out of the enemy's way: the cheapest mass there is.
            let Some(&bd) = df.builds.iter().find(|d| w.d(**d).needs_deposit) else { continue };
            let pick = cx
                .map
                .deposits
                .iter()
                .copied()
                .filter(|q| !claimed.iter().any(|c| c.dist(*q) < 1.5) && q.dist(b.pos) < 150.0 && far_ok(*q) && can_place(cx.defs, cx.map, &cx.nav.occ, bd, *q))
                .filter(|q| starts.iter().all(|s| s.dist(*q) > extent * 0.25) && foes_near(st, w, *q, 55.0, 600) == 0.0 && !st.bad.iter().any(|x| x.0.dist(*q) < 8.0))
                .min_by(|a, c| a.dist(b.pos).total_cmp(&c.dist(b.pos)));
            if let Some(q) = pick {
                claimed.push(q);
                chosen = Some((bd, (0.0, 0, q)));
                break;
            }
            continue;
        }
        let Some(&bd) = df.builds.iter().find(|d| w.d(**d).convert.as_ref().is_some_and(|c| c.group == group)) else { continue };
        // The candidates: neutral buildings and own empty garrisons, nearest and best spread first.
        let mut best: Option<(f32, u32, V2)> = None;
        let mut rej = [0u32; 6];
        let own_garrison = |c: &Cen| c.owner == w.me && c.structure && c.done && cx.defs.get(c.def).is_garrison() && cx.defs.get(c.def).convert.is_none();
        let mut cands: Vec<(u32, V2, DefId)> = st.towns.iter().map(|(id, (p, d))| (*id, *p, *d)).collect();
        cands.extend(cx.census.list.iter().filter(|c| own_garrison(c)).map(|c| (c.id, c.pos, c.def)));
        for (id, pos, def) in cands {
            if used.contains(&id) || st.fits.get(&id).is_some_and(|f| f.0 != b.id) {
                continue;
            }
            let Some(c) = cx.census.get(id) else { rej[5] += 1; continue };
            // (A hideout of ours is marked bad only to keep the next one off it.)
            if st.bad.iter().any(|x| x.0.dist(pos) < 3.0) && !own_garrison(c) {
                continue;
            }
            // Hideouts we raised (empty, they fall to the neutral side) are for workshops while we lack them.
            if group != "workshop" && (own_garrison(c) || cx.defs.get(c.def).faction == df.faction) && ws < ws_want {
                rej[0] += 1;
                continue;
            }
            if c.hp <= 0.0 || !c.done || c.hosted || c.covert || c.fieldwork || !(c.owner == NEUTRAL || own_garrison(c)) {
                rej[0] += 1;
                continue;
            }
            if cx.census.riders(id).any(|r| r.owner != w.me) {
                rej[1] += 1;
                continue;
            }

            let fp = cx.defs.get(c.disguise.unwrap_or(def)).footprint;
            let Some(to) = cx.defs.convert_variant(bd, fp) else { rej[2] += 1; continue };
            if tier < cx.defs.get(to).tier {
                rej[2] += 1;
                continue;
            }
            // Never beside known enemies.
            if foes_near(st, w, pos, 55.0, 600) > 0.0 {
                rej[3] += 1;
                continue;
            }
            if !far_ok(pos) {
                rej[4] += 1;
                continue;
            }
            let dist = pos.dist(b.pos);
            let mut score = -dist * 0.6;
            // Spread: not next to a fitted building of the same function, a little away from any of ours.
            let same_g = fitted.iter().filter(|(_, g)| g == group).map(|(q, _)| q.dist(pos)).fold(f32::MAX, f32::min);
            if same_g < w.pf.spread {
                score -= (w.pf.spread - same_g) * 1.5;
            } else {
                score += 12.0;
            }
            // Keep the big ones for workshops (they upgrade), small for the rest.
            if group == "workshop" {
                score += fp as f32 * 4.0;
            }
            // Distance from every enemy start: remote types go far, the rest not into the lion's mouth.
            let nearest_enemy = starts.iter().map(|s| s.dist(pos)).fold(f32::MAX, f32::min);
            if nearest_enemy < extent * 0.12 {
                rej[4] += 1;
                continue;
            }
            score += (nearest_enemy / extent).min(1.0) * 30.0 * (0.3 + w.pf.remote);
            let near_own = all_own.iter().map(|q| q.dist(pos)).fold(f32::MAX, f32::min);
            if near_own > 140.0 && !all_own.is_empty() {
                score -= (near_own - 140.0) * 0.5;
            }
            if best.as_ref().map_or(true, |x| score > x.0) {
                best = Some((score, id, pos));
            }
        }
        if let Some(x) = best {
            chosen = Some((bd, x));
            break;
        }
        // No building to put a generator in: a scrap generator in the open, beside a fitted building of ours (or the
        // builder), out of the enemy's way.
        if group == "generator" {
            let free = df.builds.iter().copied().find(|d| {
                let d = w.d(*d);
                d.is_structure() && d.convert.is_none() && !d.needs_deposit && d.eco.energy > 0.0 && d.build.is_none()
            });
            if let Some(sg) = free {
                let near = fitted.iter().map(|f| f.0).filter(|q| far_ok(*q) && q.dist(b.pos) < 90.0).min_by(|a, c| a.dist(b.pos).total_cmp(&c.dist(b.pos))).unwrap_or(b.pos);
                let spot = find_spot_where(rng, cx.defs, cx.map, &cx.nav.occ, sg, near + V2::from_angle((b.id % 8) as f32 * 0.8) * 6.0, |_| true);
                if let Some(q) = spot.filter(|q| far_ok(*q) && foes_near(st, w, *q, 55.0, 600) == 0.0 && starts.iter().all(|s| s.dist(*q) > extent * 0.25)) {
                    chosen = Some((sg, (0.0, 0, q)));
                    break;
                }
            }
        }
        st.rejs = format!("rej {:?} group {group} bd {}", rej, w.d(bd).id);
        if group == "workshop" {
            no_ws_spot = true;
            // No workshop at all and nothing to fit out: raising one comes before anything else.
            if ws == 0 && !w.mine.iter().any(|m| m.uc || !m.builds.is_empty()) {
                break;
            }
        }
        }
        match chosen {
            Some((bd, (_, id, pos))) => {
                o.give(b, Order::Build { def: bd, pos });
                if id != 0 {
                    st.fits.insert(id, (b.id, tick));
                    used.push(id);
                }
                st.stats[0] += 1;
                need_i += 1;
            }
            None => {
                // Nothing to fit out in reach: raise a hideout, right here (not the leader far from home), else
                // gather what lies about.
                if far_ok(b.pos) && found_hideout(st, rng, w, o, b, true) {
                    continue;
                }
                reclaim(st, w, o, b, stall || p.energy < p.max_energy * 0.5);
            }
        }
    }
    // No building big enough for a workshop: raise one (a tenement) beside whoever is free.
    if no_ws_spot && ws < ws_want && (ws < w.pf.workshops.min(3) || p.mass > p.max_mass * 0.7) {
        if let Some(b) = builders.iter().find(|b| (b.order.is_none() || matches!(b.order, Some(Order::Assist(_)))) && !busy.contains(&b.id) && !o.now.contains_key(&b.id)) {
            found_hideout(st, rng, w, o, b, true);
        }
    }
    if debug(w.me) && tick % 300 == 0 {
        for f in w.mine.iter().filter(|m| w.d(m.def).is_factory()) {
            eprintln!("t{tick} factory {} {} at {:?} uc {} upg {} fq {:?} hp {:.2}", f.id, w.d(f.def).id, f.pos, f.uc, f.upg, f.fq, f.hp);
        }
        for b in &builders {
            let what = match b.order {
                Some(Order::Build { def, pos }) => {
                    let mut t = format!("{} ->", w.d(def).id);
                    cx.census.near(pos, 4.0, |c| t += &format!(" {}#{} owner {} fp {} done {} riders {}", cx.defs.get(c.def).id, c.id, c.owner, cx.defs.get(c.def).footprint, c.done, cx.census.riders(c.id).count()));
                    t
                }
                _ => String::new(),
            };
            eprintln!("t{tick} builder {} {} at {:?} hp {:.2} order {:?} ({}) {what} | needs {:?} {} ws {ws}/{ws_want}", b.id, w.d(b.def).id, b.pos, b.hp, b.order, b.orders, needs, st.rejs);
        }
    }
    st.note = format!("towns {} builders {} needs {:?} ws {ws} gen {gen} rec {rec} {}", st.towns.len(), builders.len(), needs, st.rejs);
    // Isolated hideouts for the types that like them, once the first workshop stands.
    if w.pf.hideouts > st.hideouts.len() && ws >= 1 && minutes > 1.5 + st.hideouts.len() as f32 * 3.0 {
        let leader = |m: &Mine| w.cx.defs.factions.iter().any(|f| f.commander == Some(m.def));
        if let Some(b) = builders.iter().find(|b| b.order.is_none() && !busy.contains(&b.id) && o.now.get(&b.id).is_none() && !leader(b)) {
            found_hideout(st, rng, w, o, b, false);
        }
    }
}

/// The side's leader (`Faction::commander`).
fn leader(w: &W, m: &Mine) -> bool {
    w.cx.defs.factions.iter().any(|f| f.commander == Some(m.def))
}

/// Pseudo group for hand pumps in the fit-out list.
const PUMP: &str = "pump";

/// Nothing to build: reclaim a safe wreck, else trees when energy is wanted or rocks when mass is.
fn reclaim(st: &State, w: &W, o: &mut Orders, b: &Mine, want_e: bool) {
    let cx = w.cx;
    let p = w.p();
    let want_m = p.mass < p.max_mass * 0.8;
    let safe = |q: V2| foes_near(st, w, q, 50.0, 300) == 0.0;
    let mut pile: Option<(f32, V2)> = None;
    if want_m {
        for r in cx.wrecks.0.iter().filter(|r| r.2 >= 10.0 && r.1.dist(b.pos) < 70.0) {
            let d = r.1.dist(b.pos);
            if pile.map_or(true, |q| d < q.0) && safe(r.1) {
                pile = Some((d, r.1));
            }
        }
    }
    if pile.is_none() && (want_m || want_e) {
        cx.features.near(b.pos, 45.0, |_, f| {
            let Some(fd) = cx.defs.rules.features.get(f.def as usize) else { return };
            let useful = (want_m && fd.mass >= 5.0) || (want_e && fd.energy >= 5.0);
            let d = f.pos.dist(b.pos);
            if useful && pile.map_or(true, |q| d < q.0) {
                pile = Some((d, f.pos));
            }
        });
        if pile.is_some_and(|q| !safe(q.1)) {
            pile = None;
        }
    }
    match pile {
        Some((_, at)) => o.give(b, Order::ReclaimArea { pos: at, radius: 10.0 }),
        None => {}
    }
}

fn flee_dir(st: &State, w: &W, p: V2) -> V2 {
    let mut s = v2(0.0, 0.0);
    for f in st.memory.values().filter(|f| f.pos.dist(p) < 60.0 && st.info[f.def as usize].threat > 0.0 && w.tick.saturating_sub(f.tick) < 300) {
        s = s + (p - f.pos).norm();
    }
    if s.len() < 0.01 {
        (p - w.cx.map.center()).norm()
    } else {
        s.norm()
    }
}

/// Tenements (the cheapest garrison building of a size a workshop fits that the builder can raise) in a lonely corner of the map; once standing they
/// are fitted out like any building of ours.
fn found_hideout(st: &mut State, rng: &mut Rng, w: &W, o: &mut Orders, b: &Mine, near: bool) -> bool {
    let (cx, tick) = (w.cx, w.tick);
    let df = w.d(b.def);
    let Some(shack) = df.builds.iter().copied().filter(|d| w.d(*d).is_garrison() && w.d(*d).convert.is_none() && !w.d(*d).is_fieldwork() && w.d(*d).footprint >= 2).min_by(|a, c| w.d(*a).cost.mass.partial_cmp(&w.d(*c).cost.mass).unwrap()) else { return false };
    // Not twice in a row within a minute and a half.
    if st.hideouts.last().is_some_and(|h| tick < h.1 + 900) || (near && st.hideouts.len() > 12) {
        return false;
    }
    let starts = enemy_starts(w);
    let extent = cx.map.extent();
    let own: Vec<V2> = w.mine.iter().filter(|m| w.d(m.def).is_structure()).map(|m| m.pos).collect();
    let mut best: Option<(f32, V2)> = None;
    for _ in 0..40 {
        let q = if near { cx.map.clamp(b.pos + V2::from_angle(rng.range(0.0, 6.28)) * rng.range(8.0, 30.0)) } else { v2(rng.range(0.1, 0.9) * cx.map.size().x, rng.range(0.1, 0.9) * cx.map.size().y) };
        let ns = starts.iter().map(|s| s.dist(q)).fold(f32::MAX, f32::min);
        if (!near && ns < extent * 0.3) || foes_near(st, w, q, 90.0, 3000) > 0.0 {
            continue;
        }
        if (!near && (st.hideouts.iter().any(|h| h.0.dist(q) < 90.0) || own.iter().any(|p| p.dist(q) < 60.0))) || st.bad.iter().any(|x| x.0.dist(q) < 25.0) {
            continue;
        }
        let Some(spot) = find_spot_where(rng, cx.defs, cx.map, &cx.nav.occ, shack, q, |_| true) else { continue };
        // Lonely and near enough: near our people, away from theirs.
        let d_me = spot.dist(b.pos);
        let score = ns / extent * 40.0 - d_me * 0.15 - own.iter().map(|p| p.dist(spot)).fold(f32::MAX, f32::min).min(400.0) * 0.05;
        if best.as_ref().map_or(true, |x| score > x.0) {
            best = Some((score, spot));
        }
    }
    let Some((_, spot)) = best else { return false };
    // One or two round the spot (queued), one builder; others help as they come idle.
    let mut first = true;
    for k in 0..if near { 1 } else { 2 } {
        let q = spot + V2::from_angle(k as f32 * 2.1) * (defs_step(cx, shack) * if k == 0 { 0.0 } else { 1.0 });
        let Some(p) = find_spot_where(rng, cx.defs, cx.map, &cx.nav.occ, shack, q, |_| true) else { continue };
        if first {
            o.now.insert(b.id, Order::Build { def: shack, pos: p });
            first = false;
        } else {
            o.queued.push((b.id, Order::Build { def: shack, pos: p }));
        }
    }
    if !first {
        st.hideouts.push((spot, tick));
        st.bad.push((spot, tick + 2400));
        st.stats[5] += 1;
    }
    !first
}

fn defs_step(cx: &Ctx, d: DefId) -> f32 {
    (cx.defs.get(d).footprint + 2) as f32 * CELL
}

// ---------------------------------------------------------------------------- production

fn production(st: &mut State, w: &W, o: &mut Orders) {
    let p = w.p();
    let minutes = w.tick as f32 / 600.0;
    let builders = w.mine.iter().filter(|m| is_builder(w.d(m.def)) && !w.d(m.def).is_structure()).count();
    // Wrecks lying about bring more engineers: reviving costs next to nothing.
    let want_builders = ((2.0 + minutes * 0.7) as usize).min(w.pf.builders) + ((st.wreck_value / 400.0) as usize).min(4) + if p.mass > p.max_mass * 0.8 { 3 } else { 0 };
    // A builder queued is not seen until it comes out: one at a time, then wait as long as one takes.
    let mut builder_due = builders < want_builders && w.tick >= st.builder_next;
    // Enemy mix, from what we have seen.
    let (mut armor, mut inf, mut air, mut total) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for f in st.memory.values().filter(|f| !f.structure) {
        let d = w.d(f.def);
        let m = d.cost.mass.max(1.0);
        total += m;
        if f.air {
            air += m;
        } else if d.is_armored() {
            armor += m;
        } else if d.is_infantry() {
            inf += m;
        }
    }
    let air = if total > 1.0 { air / total } else { 0.0 };
    let _ = (armor, inf);
    let targets_for_trucks = st.memory.values().filter(|f| f.structure && st.info[f.def as usize].mass >= 60.0).count();
    let queued_builders: usize = w.mine.iter().filter(|m| m.fq.is_some()).count();
    let _ = queued_builders;
    let mut have: BTreeMap<DefId, usize> = BTreeMap::new();
    for m in w.mine.iter().filter(|m| !w.d(m.def).is_structure()) {
        *have.entry(m.def).or_default() += 1;
    }
    for f in w.mine.iter().filter(|m| m.fq.is_some()) {
        for d in o.produce.iter().filter(|x| x.0 == f.id) {
            *have.entry(d.1).or_default() += 1;
        }
    }
    let total_have = have.values().sum::<usize>() as f32;
    let mut spent = 0.0;
    // The next workshop to upgrade (the lowest tier, then the lowest id): while the bank can pay for it, it takes no
    // new orders so that its queue runs dry and the upgrade can start.
    let piling = p.mass > p.max_mass * 0.7;
    let up_next: Option<(u32, f32)> = if minutes > 2.5 && !w.mine.iter().any(|m| m.upg && w.d(m.def).is_factory()) {
        w.mine.iter().filter(|m| !m.uc && w.d(m.def).is_factory()).filter_map(|m| w.d(m.def).upgrade_id.map(|u| (w.d(m.def).tier, m.id, w.d(u).cost.mass))).min_by_key(|x| (x.0, x.1)).map(|x| (x.1, x.2))
    } else {
        None
    };
    let n_fac = w.mine.iter().filter(|m| !m.uc && w.d(m.def).is_factory()).count();
    let draining = up_next.filter(|u| p.mass >= (u.1 * 0.8).min(p.max_mass * 0.9) && (piling || n_fac >= 2 || minutes > 8.0)).map(|u| u.0);
    let up_cost = up_next.map_or(0.0, |u| if draining.is_some() { 0.0 } else { u.1 * 0.5 });
    // Factories in id order.
    for f in w.mine.iter().filter(|m| !m.uc && !m.upg && w.d(m.def).is_factory() && m.fq.is_some()) {
        let fd = w.d(f.def);
        let len = f.fq.unwrap_or(0);
        if draining == Some(f.id) {
            continue;
        }
        // Mass piling up in the bank is mass wasted: queue deeper.
        let overflow = p.mass > p.max_mass * 0.6;
        if len >= if overflow { 5 } else { 2 } {
            continue;
        }
        // Builders first.
        let want_builder = builder_due;
        let cands: Vec<&UnitDef> = fd.builds.iter().map(|d| w.d(*d)).filter(|d| !d.is_structure() && !d.spawned && !d.is_air() || (!d.is_structure() && !d.spawned && st.info[d.idx as usize].threat > 0.0)).collect();
        if cands.is_empty() {
            continue;
        }
        let pick: Option<&UnitDef> = if want_builder {
            cands.iter().copied().filter(|d| is_builder(d)).max_by_key(|d| d.build.as_ref().map_or(0, |b| b.tier as i32) * 1000 - d.cost.mass as i32)
        } else {
            let mut best: Option<(f32, &UnitDef)> = None;
            for d in cands.iter().copied().filter(|d| !is_builder(d) && d.armed()) {
                let i = st.info[d.idx as usize];
                if i.mass <= 0.0 {
                    continue;
                }
                let mut wgt = 1.0;
                wgt *= if i.suicide {
                    if targets_for_trucks > 0 { w.pf.trucks } else { 0.05 }
                } else if i.infantry {
                    w.pf.infantry
                } else {
                    w.pf.vehicles
                };
                if i.indirect {
                    wgt *= w.pf.arty;
                }
                // Counters.
                // A mix, not a monoculture.
                let share = have.get(&d.idx).copied().unwrap_or(0) as f32 / (total_have + 6.0);
                wgt /= 1.0 + 7.0 * share;
                // What it does to the enemy's armour, squared: a rifle against tanks is mass thrown away.
                let e = st.eff.get(d.idx as usize).copied().unwrap_or(1.0).clamp(0.05, 1.5);
                wgt *= e * e * 2.0;
                if i.role == Role::Aa {
                    wgt *= if air > 0.02 { 0.5 + air * 6.0 } else { 0.03 };
                }
                // Cheap numbers over single dear units; a slow, dear unit is a poor ambusher.
                wgt /= (d.cost.mass / 45.0).max(0.6);
                wgt *= (i.speed / 5.0).clamp(0.6, 1.6);
                if d.is_air() {
                    wgt *= 0.4;
                }
                // A little noise by id keeps the mix varied without a random draw.
                wgt *= 0.9 + ((w.tick / 50 + f.id + d.idx as u32) % 7) as f32 * 0.04;
                if best.as_ref().map_or(true, |b| wgt > b.0) {
                    best = Some((wgt, d));
                }
            }
            best.map(|b| b.1)
        };
        let Some(d) = pick else { continue };
        // Pay for it: keep a little for fit-outs.
        let reserve = if want_builder { 0.0 } else { (40.0 + up_cost).min(p.max_mass * 0.3) };
        if p.mass < d.cost.mass + reserve + spent || p.power < 0.35 {
            continue;
        }
        spent += d.cost.mass;
        o.produce.push((f.id, d.idx));
        if want_builder && is_builder(d) {
            builder_due = false;
            st.builder_next = w.tick + (d.cost.time / fd.build.as_ref().map_or(10.0, |b| b.rate).max(1.0) * 10.0) as u32 + 50 + len as u32 * 150;
        }
    }
    // Upgrade a workshop in place (tier 2 and 3 bring rockets, trucks and the rest): one at a time, the others keep producing.
    if let Some(fid) = draining {
        if w.mine.iter().any(|m| m.id == fid && m.fq == Some(0)) {
            o.upgrade.push(fid);
        }
    }
}

// ---------------------------------------------------------------------------- revival

fn salvage(st: &mut State, w: &W, o: &mut Orders, busy: &mut Vec<u32>) {
    if off("revive") {
        return;
    }
    let (cx, tick) = (w.cx, w.tick);
    let p = w.p();
    let engineers: Vec<&Mine> = w.mine.iter().filter(|m| !m.uc && !m.hosted && is_builder(w.d(m.def)) && !w.d(m.def).is_structure() && w.d(m.def).can_revive()).collect();
    if engineers.is_empty() {
        return;
    }
    let rich = if p.mass > p.max_mass * 0.5 { 2.0 } else { 1.0 };
    let quota = ((engineers.len() as f32 * w.pf.salvage * rich).ceil() as usize).max(1);
    let active = engineers.iter().filter(|m| matches!(m.order, Some(Order::Revive(_)))).count();
    // Wrecks near what is ours (we never see the whole map's wrecks).
    let near_mine = |q: V2| w.mine.iter().any(|m| m.pos.dist(q) < 110.0 && !w.d(m.def).is_structure() || (w.d(m.def).is_structure() && m.pos.dist(q) < 70.0));
    let mut rows: Vec<(f32, u32, V2, f32)> = vec![];
    for r in &cx.wrecks.0 {
        let (id, pos, mass, def, piece, at, _) = *r;
        if piece > 0.0 || tick < at || mass < 5.0 || st.revs.contains_key(&id) || !near_mine(pos) {
            continue;
        }
        let d = cx.defs.get(def);
        if d.is_structure() || d.is_air() || !d.armed() && d.cost.mass < 40.0 {
            continue;
        }
        // Never into the enemy's guns: unless a squad of ours stands near.
        let guarded = st.squads.iter().any(|s| s.ids.len() >= 2 && s.goal.dist(pos) < 45.0 && matches!(s.mode, Mode::Cover | Mode::Strike | Mode::Hide));
        let danger = foes_near(st, w, pos, 50.0, 250);
        if danger > 0.0 && !guarded {
            continue;
        }
        let mut value = d.cost.mass;
        // A revived enemy machine is ours and no longer theirs.
        if d.faction != cx.defs.get(engineers[0].def).faction && d.armed() {
            value *= 1.5;
        }
        // What is left to pay: the wreck's mass and the reviver's bonus count as built already.
        let bonus = cx.defs.get(engineers[0].def).revive_bonus();
        let left = d.cost.mass * (1.0 - (mass / d.cost.mass.max(1.0) + bonus).clamp(0.05, 0.95));
        if p.mass < left {
            continue;
        }
        rows.push((value, id, pos, d.cost.mass));
    }
    // Wrecks worth reviving in reach: production adds engineers for them.
    st.wreck_value = rows.iter().map(|r| r.0).sum();
    rows.sort_by(|a, c| c.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&c.1)));
    let mut taken = 0usize;
    for b in &engineers {
        if busy.contains(&b.id) {
            continue;
        }
        let working = matches!(b.order, Some(Order::Revive(_)));
        if working {
            busy.push(b.id);
            continue;
        }
        if b.order.is_some() && !matches!(b.order, Some(Order::Assist(_)) | Some(Order::ReclaimArea { .. })) {
            continue;
        }
        // The best wreck for this one: value over distance, within reach of a walk.
        let lead = leader(w, b);
        let pick = rows.iter().filter(|r| !st.revs.contains_key(&r.1) && (!lead || r.2.dist(st.base.unwrap_or(p.start)) < (cx.map.extent() * 0.2).min(90.0))).map(|r| (r.0 / (60.0 + r.2.dist(b.pos)), r)).filter(|(_, r)| r.2.dist(b.pos) < 160.0).max_by(|a, c| a.0.partial_cmp(&c.0).unwrap());
        let Some((s, r)) = pick else { continue };
        // Over quota only for what is worth it (a tank).
        let over = active + taken >= quota;
        if over && r.0 < 80.0 {
            continue;
        }
        if s < 0.12 {
            continue;
        }
        o.give(b, Order::Revive(r.1));
        st.revs.insert(r.1, (b.id, tick));
        st.stats[3] += 1;
        taken += 1;
        busy.push(b.id);
    }
}

// ---------------------------------------------------------------------------- scouting

/// Unarmed fast cars (the leader's car first of all) drive round the deposits and the enemy's starts, so that raids
/// have targets: a pump or an engineer out in the open is what the cells live on. A car that meets armed enemies
/// turns back and that place is left alone for a while.
// ---------------------------------------------------------------------------- the start ride

/// The faction starts with a car: the leader boards it and is driven to the nearest town on our side with a
/// building big enough for a workshop, which is home from then on. A town at the start already: no ride.
fn ride(st: &mut State, w: &W, o: &mut Orders, busy: &mut Vec<u32>) {
    if st.ride == 2 || off("ride") {
        return;
    }
    let (cx, tick) = (w.cx, w.tick);
    let p = w.p();
    let Some(l) = w.mine.iter().find(|m| leader(w, m)) else { st.ride = 2; return };
    let car = |id: u32| w.mine.iter().find(|m| m.id == id);
    if st.ride == 0 {
        st.ride = 2;
        let Some(c) = w.mine.iter().find(|m| {
            let d = w.d(m.def);
            d.transport.is_some() && !d.is_structure() && !d.is_air() && !m.uc && crate::sim::fits(d, w.d(l.def))
        }) else {
            return;
        };
        let starts = enemy_starts(w);
        let side = |q: V2| q.dist(p.start) < starts.iter().map(|s| s.dist(q)).fold(f32::MAX, f32::min) * 0.75;
        let houses: Vec<(V2, i32)> = cx
            .census
            .list
            .iter()
            .filter(|c| c.owner == NEUTRAL && c.structure && c.done && c.hp > 0.0 && !c.covert && cx.defs.get(c.def).is_garrison())
            .map(|c| (c.pos, cx.defs.get(c.disguise.unwrap_or(c.def)).footprint))
            .collect();
        // A town: a workshop-sized building with many houses round it, near.
        let mut best: Option<(f32, V2)> = None;
        for &(q, fp) in houses.iter().filter(|h| h.1 >= 2 && side(h.0)) {
            let around = houses.iter().filter(|h| h.0.dist(q) < 40.0).count() as f32;
            let score = around.min(20.0) * 6.0 + fp as f32 * 4.0 - q.dist(p.start) * 0.4;
            if best.map_or(true, |b| score > b.0) {
                best = Some((score, q));
            }
        }
        let Some((_, to)) = best else { return };
        if to.dist(p.start) < 35.0 {
            st.base = Some(to);
            return;
        }
        st.ride = 1;
        st.ride_to = (c.id, to, tick);
    }
    let (cid, to, t0) = st.ride_to;
    let Some(c) = car(cid) else {
        st.ride = 2;
        return;
    };
    // Given up after three minutes or with enemies at the town.
    if tick > t0 + 1800 || foes_near(st, w, to, 50.0, 300) > 0.0 {
        st.ride = 2;
        if l.hosted {
            o.give(c, Order::Unload { pos: c.pos, radius: 4.0, occupy: false });
        }
        return;
    }
    busy.push(c.id);
    busy.push(l.id);
    if l.hosted {
        if c.pos.dist(to) < 12.0 {
            o.give(c, Order::Unload { pos: c.pos, radius: 4.0, occupy: false });
        } else {
            o.give(c, Order::Move(to));
        }
    } else if l.pos.dist(to) < 20.0 {
        // Set down: home is here.
        st.base = Some(to);
        st.ride = 2;
        busy.retain(|x| *x != l.id && *x != c.id);
    } else {
        o.give(l, Order::Load(c.id));
        o.give(c, Order::Load(l.id));
    }
}

fn scout(st: &mut State, w: &W, o: &mut Orders, busy: &[u32]) {
    let (cx, tick) = (w.cx, w.tick);
    st.scouted.retain(|x| tick < x.1);
    let cars: Vec<&Mine> = w
        .mine
        .iter()
        .filter(|m| {
            let d = w.d(m.def);
            !m.uc && !m.hosted && !busy.contains(&m.id) && !d.is_structure() && !d.is_air() && !d.is_naval() && !d.armed() && !is_builder(d) && !d.spawned && d.mv.speed >= 6.0
        })
        .collect();
    st.scouts.retain(|id, _| cars.iter().any(|c| c.id == *id));
    let starts = enemy_starts(w);
    let own: Vec<V2> = w.mine.iter().filter(|m| w.d(m.def).is_structure()).map(|m| m.pos).collect();
    for c in cars {
        if debug(w.me) && tick % 300 == 0 {
            eprintln!("t{tick} scout {} {} at {:?} goal {:?} order {:?}", c.id, w.d(c.def).id, c.pos, st.scouts.get(&c.id), c.order);
        }
        let danger = foes_near(st, w, c.pos, 40.0, 60);
        if let Some((goal, last, since)) = st.scouts.get(&c.id).copied() {
            // Not moved for 15 s: the point cannot be reached.
            let stuck = if c.pos.dist(last) > 3.0 {
                st.scouts.insert(c.id, (goal, c.pos, tick));
                false
            } else {
                tick > since + 150
            };
            if danger > 0.0 {
                st.scouted.push((goal, tick + 2400));
                st.scouted.push((c.pos, tick + 2400));
                st.scouts.remove(&c.id);
                let away = flee_dir(st, w, c.pos);
                o.give(c, Order::Move(cx.map.clamp(c.pos + away * 45.0)));
                continue;
            }
            if c.pos.dist(goal) > 12.0 && c.order.is_some() && !stuck {
                continue;
            }
            st.scouted.push((goal, tick + if stuck { 30000 } else { 1800 }));
            st.scouts.remove(&c.id);
        }
        if danger > 0.0 {
            continue;
        }
        let mut pts: Vec<V2> = cx.map.deposits.clone();
        pts.extend(starts.iter().copied());
        let pick = pts
            .into_iter()
            .filter(|q| !own.iter().any(|p| p.dist(*q) < 40.0) && !st.scouted.iter().any(|x| x.0.dist(*q) < 30.0) && !st.scouts.values().any(|g| g.0.dist(*q) < 60.0))
            .filter(|q| foes_near(st, w, *q, 50.0, 300) == 0.0 || starts.iter().any(|s| s.dist(*q) < 10.0))
            .min_by(|a, b| a.dist(c.pos).total_cmp(&b.dist(c.pos)));
        if let Some(q) = pick {
            // Enemy starts are looked at from beside, not driven into.
            let q = if starts.iter().any(|s| s.dist(q) < 10.0) { cx.map.clamp(q + (c.pos - q).norm() * 50.0) } else { q };
            st.scouts.insert(c.id, (q, c.pos, tick));
            o.give(c, Order::Move(q));
        }
    }
}

// ---------------------------------------------------------------------------- war

fn war(st: &mut State, rng: &mut Rng, w: &W, o: &mut Orders, busy: &[u32]) {
    let (cx, tick, pf) = (w.cx, w.tick, w.pf);
    let _ = rng;
    // Fighters: armed, mobile, not builders or trucks (those go alone), either free or in a building of ours.
    let fighter = |m: &Mine| -> bool {
        let d = w.d(m.def);
        if m.uc || d.is_structure() || d.is_air() || !d.armed() || is_builder(d) || st.info[m.def as usize].suicide || d.spawned {
            return false;
        }
        match cx.census.get(m.id) {
            Some(c) => c.done && (!c.hosted || cx.census.get(c.host).is_some_and(|h| h.structure && h.owner == w.me && cx.defs.get(h.def).is_garrison())),
            None => false,
        }
    };
    let fighters: Vec<&Mine> = w.mine.iter().filter(|m| fighter(m)).collect();
    let alive: Vec<u32> = fighters.iter().map(|m| m.id).collect();
    for s in st.squads.iter_mut() {
        s.ids.retain(|id| alive.contains(id));
    }
    // Squads too small to fight join the nearest one or disband.
    let small: Vec<Squad> = st.squads.iter().filter(|s| s.ids.len() < 2).cloned().collect();
    st.squads.retain(|s| s.ids.len() >= 2 || (s.mode == Mode::Hide && s.ids.len() >= 1));
    let _ = small;
    // New fighters join a squad at hand.
    let assigned: Vec<u32> = st.squads.iter().flat_map(|s| s.ids.iter().copied()).collect();
    let homes: Vec<(V2, u32)> = w.mine.iter().filter(|m| is_fitted(w.d(m.def)) && !m.uc).map(|m| (m.pos, m.id)).collect();
    for m in fighters.iter().filter(|m| !assigned.contains(&m.id)) {
        let pos = cx.census.get(m.id).map_or(m.pos, |c| c.pos);
        let k = st.squads.iter().position(|s| s.ids.len() < pf.squad && s.mode == Mode::Hide && s.home.dist(pos) < 60.0);
        match k {
            Some(k) => st.squads[k].ids.push(m.id),
            None => {
                st.next += 1;
                let home = homes.iter().min_by(|a, c| a.0.dist(pos).partial_cmp(&c.0.dist(pos)).unwrap()).map_or(pos, |h| h.0);
                st.squads.push(Squad { id: st.next, ids: vec![m.id], home, mode: Mode::Hide, since: tick, power0: 0.0, mission: 0, goal: home, rest: tick + 200 });
            }
        }
    }
    // Squads whose home building is gone take another.
    for s in st.squads.iter_mut() {
        if !homes.iter().any(|h| h.0.dist(s.home) < 2.0) {
            if let Some(h) = homes.iter().min_by(|a, c| a.0.dist(s.home).partial_cmp(&c.0.dist(s.home)).unwrap()) {
                s.home = h.0;
            }
        }
    }
    let by_id = |id: u32| w.mine.iter().find(|m| m.id == id);
    let centre = |s: &Squad| -> V2 {
        let ps: Vec<V2> = s.ids.iter().filter_map(|i| cx.census.get(*i).map(|c| c.pos)).collect();
        if ps.is_empty() { s.home } else { ps.iter().fold(v2(0.0, 0.0), |a, p| a + *p) * (1.0 / ps.len() as f32) }
    };
    let extent = cx.map.extent();
    let starts = enemy_starts(w);
    // Homes under attack: (home, enemy strength there). The squads resting near one either all come (together they beat
    // it) or the ones living there leave for the safest other home.
    let mut alarms: Vec<(V2, f32)> = vec![];
    for h in &homes {
        let foe = foes_near(st, w, h.0, 45.0, 80);
        if foe > 0.0 && !alarms.iter().any(|a| a.0.dist(h.0) < 30.0) {
            alarms.push((h.0, foe));
        }
    }
    let resting: Vec<(V2, f32)> = st.squads.iter().filter(|s| s.mode == Mode::Hide).map(|s| (s.home, my_power(st, w, &s.ids))).collect();
    let safest = |from: V2| -> Option<V2> {
        homes.iter().map(|h| h.0).filter(|q| q.dist(from) > 40.0 && !alarms.iter().any(|a| a.0.dist(*q) < 60.0)).max_by(|a, c| {
            let sa = alarms.iter().map(|x| x.0.dist(*a)).fold(f32::MAX, f32::min) - a.dist(from) * 0.3;
            let sc = alarms.iter().map(|x| x.0.dist(*c)).fold(f32::MAX, f32::min) - c.dist(from) * 0.3;
            sa.total_cmp(&sc)
        })
    };
    // --- running squads
    let n = st.squads.len();
    for k in 0..n {
        let (power, c0) = {
            let s = &st.squads[k];
            (my_power(st, w, &s.ids), centre(s))
        };
        let s = st.squads[k].clone();
        let asset_hurt = s.ids.iter().filter_map(|i| by_id(*i)).any(|m| w.d(m.def).faction != w.cx.defs.get(w.cx.census.get(s.ids[0]).map_or(0, |c| c.def)).faction && false || (cx.census.get(m.id).is_some_and(|c| w.d(c.def).faction != cx.game.players[w.me as usize].faction) && m.hp < 0.45));
        let local = foes_near(st, w, c0, 40.0, 150);
        match s.mode {
            Mode::Hide => {
                for id in &s.ids {
                    if let Some(m) = by_id(*id) {
                        let c = cx.census.get(m.id);
                        let inside = c.is_some_and(|c| c.hosted);
                        if inside {
                            continue;
                        }
                        // Free capacity in the home building: go in.
                        let home_b = homes.iter().find(|h| h.0.dist(s.home) < 2.0).map(|h| h.1);
                        if let Some(hb) = home_b {
                            let d = cx.census.get(hb).map(|h| cx.defs.get(h.def));
                            let cap = d.and_then(|d| d.transport.as_ref()).map_or(0, |t| t.capacity as usize);
                            let used = cx.census.riders(hb).count();
                            let pending = o.now.values().filter(|x| matches!(x, Order::Load(t) if *t == hb)).count();
                            if used + pending < cap && w.d(m.def).is_infantry() && c.is_some_and(|c| c.pos.dist(s.home) < 25.0) {
                                o.give(m, Order::Load(hb));
                                continue;
                            }
                        }
                        if m.order.is_none() && c.is_some_and(|c| c.pos.dist(s.home) > 14.0) {
                            let spot = s.home + V2::from_angle((m.id % 12) as f32 * 0.52) * 5.0;
                            o.give(m, Order::Move(spot));
                        }
                    }
                }
                // A home of ours under attack nearby: all come when together they beat it; the squad living there leaves
                // when they do not.
                if let Some(&(at, foe)) = alarms.iter().filter(|a| a.0.dist(s.home) < 110.0).min_by(|a, c| a.0.dist(s.home).total_cmp(&c.0.dist(s.home))) {
                    let together: f32 = resting.iter().filter(|r| r.0.dist(at) < 110.0).map(|r| r.1).sum();
                    if together * 1.2 > foe {
                        for id in &s.ids {
                            if let Some(m) = by_id(*id) {
                                o.give(m, Order::AttackMove(at));
                            }
                        }
                    } else if at.dist(s.home) < 45.0 {
                        if let Some(to) = safest(s.home) {
                            if debug(w.me) {
                                eprintln!("t{tick} squad {} leaves home {:?} (enemy {foe:.0} vs {together:.0}) for {:?}", s.id, s.home, to);
                            }
                            st.squads[k].home = to;
                            for id in &s.ids {
                                if let Some(m) = by_id(*id) {
                                    o.give(m, Order::Move(to));
                                }
                            }
                        }
                    }
                }
            }
            Mode::Stage => {
                let Some(ms) = st.missions.get(&s.mission).copied() else {
                    st.squads[k].mode = Mode::Withdraw;
                    st.squads[k].since = tick;
                    continue;
                };
                if tick > s.since + 900 || off("raids") {
                    st.squads[k].mode = Mode::Withdraw;
                    st.squads[k].since = tick;
                    continue;
                }
                for id in &s.ids {
                    if let Some(m) = by_id(*id) {
                        o.give(m, Order::Move(ms.stage));
                    }
                }
                o.pace.extend(s.ids.iter().copied());
            }
            Mode::Strike => {
                let Some(ms) = st.missions.get(&s.mission).copied() else {
                    st.squads[k].mode = Mode::Withdraw;
                    st.squads[k].since = tick;
                    continue;
                };
                // Called off: much of the squad lost, an asset hurt, or the enemy got reinforced.
                let weak = power < s.power0 * 0.7;
                let tgt_alive = cx.census.get(ms.target).is_some_and(|t| t.hp > 0.0 && hostile(w.team, t.team));
                let dang = foes_near(st, w, c0, 45.0, 120);
                // A factory raid is judged by what all its squads bring.
                let power_all: f32 = if capturable(st, w, ms.target) { st.squads.iter().filter(|x| x.mission == s.mission && x.mode == Mode::Strike).map(|x| my_power(st, w, &x.ids)).sum::<f32>().max(power) } else { power };
                if weak || asset_hurt || dang > power_all * 1.25 || tick > s.since + 1500 {
                    st.stats[2] += 1;
                    if debug(w.me) {
                        eprintln!("t{tick} squad {} calls off: weak {weak} asset {asset_hurt} danger {dang:.0} power {power:.0} (was {:.0}) timeout {} at {:?} target {:?}", s.id, s.power0, tick > s.since + 1500, c0, cx.census.get(ms.target).map(|c| cx.defs.get(c.def).id.clone()));
                    }
                    st.squads[k].mode = Mode::Withdraw;
                    st.squads[k].since = tick;
                    st.bad.push((ms.tpos, tick + if weak { 6000 } else { 2500 }));
                    continue;
                }
                if !tgt_alive {
                    if cx.census.get(ms.target).is_some_and(|t| t.hp > 0.0 && t.owner == w.me) {
                        st.stats[9] += 1;
                    }
                    // Won: the nearest known thing worth having, else cover the engineers, else home.
                    let next = best_target(st, w, c0, power * pf.ambush, 55.0, 4000.0, extent, &starts);
                    match next {
                        Some((id, pos, _)) if tick < s.since + 1200 => {
                            st.missions.insert(s.mission, Mission { target: id, tpos: pos, ..ms });
                            for i in &s.ids {
                                if let Some(m) = by_id(*i) {
                                    o.give(m, Order::AttackMove(pos));
                                }
                            }
                        }
                        _ => {
                            st.squads[k].mode = Mode::Cover;
                            st.squads[k].since = tick;
                            st.squads[k].goal = c0;
                        }
                    }
                    continue;
                }
                // An enemy factory with nobody armed beside it is taken over by the infantry (`Order::Capture`, the lobby
                // option permitting) while the rest hold the ground; a guarded one is attacked first.
                // Men with blast weapons would shoot the building and their own capturers: they wait at the staging point.
                let taker = |m: &Mine| w.d(m.def).is_infantry() && w.d(m.def).seize_factories && w.d(m.def).weapons.iter().all(|x| x.radius < 0.5);
                let cap = capturable(st, w, ms.target);
                // Guards of a factory we mean to take are shot first (an attack-move would raze the factory too).
                let gr = w.cx.defs.rules.infantry_capture_guard + 8.0;
                let guard: Option<u32> = if cap {
                    st.memory.iter().filter(|(_, f)| !f.structure && !f.air && w.tick.saturating_sub(f.tick) <= 150 && f.pos.dist(ms.tpos) <= gr && w.d(f.def).armed()).min_by(|a, b| a.1.pos.dist(c0).total_cmp(&b.1.pos.dist(c0)).then(a.0.cmp(b.0))).map(|(id, _)| *id)
                } else {
                    None
                };
                if let Some(g) = guard.filter(|g| cx.census.get(*g).is_some_and(|c| c.hp > 0.0)) {
                    for i in &s.ids {
                        if let Some(m) = by_id(*i) {
                            o.give(m, Order::Attack(g));
                        }
                    }
                    continue;
                }
                let take = cap && !guarded(st, w, ms.tpos) && s.ids.iter().filter_map(|i| by_id(*i)).any(|m| taker(m));
                for i in &s.ids {
                    if let Some(m) = by_id(*i) {
                        if take && taker(m) {
                            if m.order != Some(Order::Capture(ms.target)) {
                                o.now.insert(m.id, Order::Capture(ms.target));
                            }
                        } else if take {
                            o.give(m, Order::Move(ms.stage));
                        } else {
                            o.give(m, Order::AttackMove(ms.tpos));
                        }
                    }
                }
            }
            Mode::Cover => {
                // Hold the ground while engineers revive; leave when they are done or the enemy returns.
                let revivers = st.revs.values().filter(|(e, t)| tick < t + 900 && by_id(*e).is_some()).count();
                let dang = foes_near(st, w, c0, 50.0, 150);
                if tick > s.since + 600 || (revivers == 0 && tick > s.since + 150) || dang > power * 1.2 {
                    st.squads[k].mode = Mode::Withdraw;
                    st.squads[k].since = tick;
                    continue;
                }
                for i in &s.ids {
                    if let Some(m) = by_id(*i) {
                        if m.order.is_none() && cx.census.get(m.id).is_some_and(|c| c.pos.dist(s.goal) > 12.0) {
                            o.give(m, Order::Move(s.goal));
                        }
                    }
                }
            }
            Mode::Withdraw => {
                let near_home = c0.dist(s.home) < 18.0;
                if near_home || tick > s.since + 700 {
                    st.squads[k].mode = Mode::Hide;
                    st.squads[k].rest = tick + pf.cooldown;
                    st.squads[k].mission = 0;
                    continue;
                }
                for i in &s.ids {
                    if let Some(m) = by_id(*i) {
                        o.give(m, Order::Move(s.home));
                    }
                }
            }
            Mode::Recon => {
                if c0.dist(s.goal) < 20.0 || tick > s.since + 1200 || local > power * 0.9 {
                    st.looked.push((s.goal, tick + 3000));
                    st.squads[k].mode = Mode::Withdraw;
                    st.squads[k].since = tick;
                    continue;
                }
                for i in &s.ids {
                    if let Some(m) = by_id(*i) {
                        o.give(m, Order::Move(s.goal));
                    }
                }
            }
        }
    }
    // Operations: stage points reached, then go together.
    let ids: Vec<u32> = st.missions.keys().copied().collect();
    for mid in ids {
        let mut ms = st.missions[&mid];
        let members: Vec<usize> = (0..st.squads.len()).filter(|k| st.squads[*k].mission == mid).collect();
        if members.is_empty() || !st.squads.iter().any(|s| s.mission == mid && matches!(s.mode, Mode::Stage | Mode::Strike)) {
            st.missions.remove(&mid);
            continue;
        }
        if !ms.go {
            let ready = members.iter().all(|k| {
                let s = &st.squads[*k];
                let ps: Vec<V2> = s.ids.iter().filter_map(|i| cx.census.get(*i).map(|c| c.pos)).collect();
                !ps.is_empty() && ps.iter().filter(|p| p.dist(ms.stage) < 16.0).count() * 3 >= ps.len() * 2
            });
            if ready || tick > ms.since + 700 {
                ms.go = true;
                st.missions.insert(mid, ms);
                for k in &members {
                    let p0 = my_power(st, w, &st.squads[*k].ids.clone());
                    st.squads[*k].mode = Mode::Strike;
                    st.squads[*k].since = tick;
                    st.squads[*k].power0 = p0;
                    st.stats[1] += 1;
                    if debug(w.me) {
                        eprintln!("t{tick} squad {} strikes {:?} with {} units power {:.0}", st.squads[*k].id, ms.tpos, st.squads[*k].ids.len(), p0);
                    }
                }
                // A common pace for the final run, the attack-move order itself follows next round.
            }
        }
    }
    if off("raids") {
        return;
    }
    // --- new raids and recon from squads that rest at home
    let mut ready: Vec<usize> = (0..st.squads.len()).filter(|k| st.squads[*k].mode == Mode::Hide && tick >= st.squads[*k].rest && st.squads[*k].ids.len() >= pf.min_squad && st.squads[*k].ids.iter().all(|i| !busy.contains(i))).collect();
    ready.sort_by_key(|k| st.squads[*k].id);
    let mut used: Vec<usize> = vec![];
    for &k in &ready {
        if used.contains(&k) {
            continue;
        }
        let s = st.squads[k].clone();
        let power = my_power(st, w, &s.ids);
        let c0 = s.home;
        let reach = (extent * pf.reach).max(120.0);
        // No enemy factory known yet: a squad looks at the enemy's start first, so that there is something to take.
        let know_fac = st.memory.values().any(|f| f.structure && cx.defs.get(f.def).is_factory());
        if !know_fac && cx.game.infantry_capture && !off("capture") && tick > 1500 && tick >= st.recon_next && !st.squads.iter().any(|x| x.mode == Mode::Recon) {
            if let Some(pt) = recon_point(st, w, &starts, c0) {
                let sq = &mut st.squads[k];
                sq.mode = Mode::Recon;
                sq.goal = pt;
                sq.since = tick;
                st.stats[6] += 1;
                st.recon_next = tick + 1500;
                continue;
            }
        }
        // A factory the resting squads together can take: its guards are what stands close, not the whole base.
        let fac = factory_raid(st, w, &ready, &used, k, reach.max(extent * 1.1), &starts);
        let picked = match &fac {
            Some(f) => Some((f.0, f.1, 0.0)),
            None => best_target(st, w, c0, power * pf.ambush, reach, 3000.0, extent, &starts),
        };
        let Some((tid, tpos, _)) = picked else {
            // Nothing to hit: look. One scout squad at a time.
            if !st.squads.iter().any(|x| x.mode == Mode::Recon) && tick > 600 && tick >= st.recon_next {
                if let Some(pt) = recon_point(st, w, &starts, c0) {
                    let sq = &mut st.squads[k];
                    sq.mode = Mode::Recon;
                    sq.goal = pt;
                    sq.since = tick;
                    st.stats[6] += 1;
                    st.recon_next = tick + 1500;
                }
            }
            continue;
        };
        // A mission on the same target that has not gone yet takes this squad in.
        if let Some((mid, ms)) = st.missions.iter().find(|(_, m)| !m.go && m.target == tid).map(|(a, b)| (*a, *b)) {
            let n_in = st.squads.iter().filter(|x| x.mission == mid).count();
            if n_in < pf.ops {
                let sq = &mut st.squads[k];
                sq.mode = Mode::Stage;
                sq.mission = mid;
                sq.since = tick;
                sq.goal = ms.stage;
                used.push(k);
                continue;
            }
        }
        // Other resting squads within reach of the target join (an operation), up to the profile's number.
        let mut group = vec![k];
        if let Some(f) = &fac {
            group = f.2.clone();
        }
        for &j in &ready {
            if fac.is_none() && j != k && group.len() < pf.ops && !used.contains(&j) && st.squads[j].home.dist(tpos) < reach * 1.2 {
                let pj = my_power(st, w, &st.squads[j].ids);
                if power + pj > 0.0 {
                    group.push(j);
                }
            }
        }
        // More squads: the total must beat the need again, they are staged out of sight.
        let total: f32 = group.iter().map(|j| my_power(st, w, &st.squads[*j].ids)).sum();
        let dir = (c0 - tpos).norm();
        let stage = cx.map.clamp(tpos + dir * pf.stage);
        // Staging inside the enemy's weapons or sight: not that way.
        if foes_near(st, w, stage, 30.0, 200) > total * 0.5 {
            st.bad.push((tpos, tick + 600));
            continue;
        }
        st.next += 1;
        let mid = st.next;
        st.missions.insert(mid, Mission { target: tid, tpos, stage, since: tick, go: false });
        if debug(w.me) {
            eprintln!("t{tick} mission {mid}: target {} at {:?} (known {:?}), {} squads, power {:.0}", cx.census.get(tid).map(|c| cx.defs.get(c.def).id.clone()).unwrap_or_default(), tpos, st.memory.get(&tid).map(|f| tick - f.tick), group.len(), total);
        }
        for j in &group {
            let sq = &mut st.squads[*j];
            sq.mode = Mode::Stage;
            sq.mission = mid;
            sq.since = tick;
            sq.goal = stage;
            used.push(*j);
        }
        if group.len() > 1 {
            st.stats[7] += 1;
        }
    }
    let _ = rng;
}

/// A known enemy factory the resting squads can take together (`capturable`, no recapture by its owner needed): the
/// squads in reach of it must beat what stands close to it (its guards), not the whole base. Returns (id, position,
/// squads to send, the asking squad first).
fn factory_raid(st: &State, w: &W, ready: &[usize], used: &[usize], k: usize, reach: f32, starts: &[V2]) -> Option<(u32, V2, Vec<usize>)> {
    let cx = w.cx;
    if !cx.game.infantry_capture || off("capture") {
        return None;
    }
    let c0 = st.squads[k].home;
    let mut best: Option<(f32, u32, V2, Vec<usize>)> = None;
    for (id, f) in &st.memory {
        if !f.structure || !cx.defs.get(f.def).is_factory() || !capturable(st, w, *id) || f.pos.dist(c0) > reach || st.bad.iter().any(|b| b.0.dist(f.pos) < 8.0) {
            continue;
        }
        let mut group = vec![k];
        for &j in ready {
            if j != k && !used.contains(&j) && group.len() < w.pf.ops + 2 && st.squads[j].home.dist(f.pos) < reach * 1.2 {
                group.push(j);
            }
        }
        // Squads with fighters that can take factories at all.
        let takers = group.iter().filter(|j| st.squads[**j].ids.iter().filter_map(|i| w.mine.iter().find(|m| m.id == *i)).any(|m| w.d(m.def).is_infantry() && w.d(m.def).seize_factories)).count();
        if takers == 0 {
            continue;
        }
        let total: f32 = group.iter().map(|j| my_power(st, w, &st.squads[*j].ids)).sum();
        let near_base = starts.iter().map(|q| q.dist(f.pos)).fold(f32::MAX, f32::min) < cx.map.extent() * 0.22;
        let prior = if near_base { 40.0 } else { 15.0 };
        let danger = foes_near(st, w, f.pos, 38.0, 250) + prior;
        if danger * 1.3 > total || (cannot_retake(w, *id) == false && danger * 2.0 > total) {
            continue;
        }
        let score = total / danger - f.pos.dist(c0) / reach;
        if best.as_ref().map_or(true, |b| score > b.0) {
            best = Some((score, *id, f.pos, group));
        }
    }
    best.map(|b| (b.1, b.2, b.3))
}

/// The enemy thing worth the most to hit from `from` that `power` beats on the spot: (id, position, score).
#[allow(clippy::too_many_arguments)]
fn best_target(st: &State, w: &W, from: V2, power: f32, reach: f32, ttl: f32, extent: f32, starts: &[V2]) -> Option<(u32, V2, f32)> {
    let (cx, tick, pf) = (w.cx, w.tick, w.pf);
    let mut best: Option<(u32, V2, f32)> = None;
    for (id, f) in &st.memory {
        let d = cx.defs.get(f.def);
        let i = st.info[f.def as usize];
        if f.air || d.is_fieldwork() || i.mass <= 0.0 && !f.structure {
            continue;
        }
        let age = tick.saturating_sub(f.tick) as f32;
        if f.structure { if age > 30000.0 { continue } } else if age > 250.0 && age > ttl.min(600.0) { continue }
        let dist = f.pos.dist(from);
        if dist > reach || st.bad.iter().any(|b| b.0.dist(f.pos) < 8.0) {
            continue;
        }
        // What waits there: all the known strength near it, the target itself included, and what we cannot see: near an
        // enemy start a defended base, elsewhere a little (the longer the game, the more).
        let near_base = starts.iter().map(|s| s.dist(f.pos)).fold(f32::MAX, f32::min) < extent * 0.22;
        let minutes = tick as f32 / 600.0;
        let prior = if near_base { 100.0 + minutes * 25.0 } else { 20.0 + minutes * 2.0 };
        let danger = foes_near(st, w, f.pos, 45.0, 250) + prior;
        if danger * 1.2 > power {
            if debug(w.me) && tick % 300 == 0 {
                eprintln!("t{tick}   target {} at {:?} dist {dist:.0} danger {danger:.0} (prior {prior:.0}) vs power {power:.0}", d.id, f.pos);
            }
            continue;
        }
        let mut value = d.cost.mass.max(10.0);
        if d.is_engineer() && !d.is_structure() {
            value = value * pf.hunt_eng + 80.0;
        } else if f.structure {
            let tech = d.tier.max(1) as f32;
            let mut m = 0.5;
            if d.is_factory() && capturable(st, w, *id) && cannot_retake(w, *id) {
                // Taking it is better than razing it: its owner loses the line and cannot win it back.
                m = pf.hunt_tech * 2.2;
            } else if d.is_factory() || d.has_radar() || d.eco.mass > 0.0 || d.eco.energy > 0.0 || i.indirect {
                m = pf.hunt_tech * (0.8 + 0.3 * tech);
            }
            if i.threat > 0.0 && !d.is_factory() {
                m *= 0.4;
            }
            value *= m;
        } else if i.indirect {
            value *= 1.6;
        }
        if near_base && !(d.is_engineer() && !d.is_structure()) {
            value *= 0.5;
        }
        // Safer, nearer, and easier is better.
        let ease = (power / (danger + 20.0)).min(4.0);
        let score = value * ease / (70.0 + dist);
        if best.map_or(true, |b| score > b.2) {
            best = Some((*id, f.pos, score));
        }
    }
    best
}

/// Where to look next: enemy starts and the deposits round them, not looked at lately.
fn recon_point(st: &State, w: &W, starts: &[V2], from: V2) -> Option<V2> {
    let cx = w.cx;
    let mut pts: Vec<V2> = starts.to_vec();
    pts.extend(cx.map.deposits.iter().copied().filter(|d| starts.iter().any(|s| s.dist(*d) < cx.map.extent() * 0.45)));
    pts.retain(|p| !st.looked.iter().any(|l| l.0.dist(*p) < 40.0) && foes_near(st, w, *p, 60.0, 600) == 0.0);
    // Stand off: look from beside them, not on them.
    let p = pts.into_iter().min_by(|a, c| a.dist(from).partial_cmp(&c.dist(from)).unwrap())?;
    let dir = (from - p).norm();
    Some(cx.map.clamp(p + dir * 55.0))
}

// ---------------------------------------------------------------------------- bomb trucks

fn trucks(st: &mut State, w: &W, o: &mut Orders) {
    if off("trucks") {
        return;
    }
    let cx = w.cx;
    let tick = w.tick;
    let ready: Vec<&Mine> = w.mine.iter().filter(|m| !m.uc && !m.hosted && st.info[m.def as usize].suicide && !w.d(m.def).is_structure()).collect();
    if ready.is_empty() {
        return;
    }
    // Targets: known buildings that cost more than the truck, the dearest first, with the trucks it needs.
    let mut tg: Vec<(f32, u32, V2, f32)> = vec![];
    for (id, f) in &st.memory {
        let d = cx.defs.get(f.def);
        if !f.structure || d.is_fieldwork() || d.cost.mass < 120.0 || tick.saturating_sub(f.tick) > 9000 {
            continue;
        }
        let mut v = d.cost.mass;
        if d.is_factory() || d.has_radar() || st.info[f.def as usize].indirect {
            v *= 1.5;
        }
        tg.push((v, *id, f.pos, f.max_hp));
    }
    // Crowds of machines standing together: one blast (radius 14) takes many.
    let units: Vec<(&u32, &Foe)> = st.memory.iter().filter(|(_, f)| !f.structure && !f.air && tick.saturating_sub(f.tick) < 150).collect();
    for (id, f) in &units {
        let crowd: f32 = units.iter().filter(|(_, g)| g.pos.dist(f.pos) < 11.0).map(|(_, g)| cx.defs.get(g.def).cost.mass).sum();
        if crowd >= 260.0 {
            tg.push((crowd * 0.9, **id, f.pos, 900.0));
        }
    }
    tg.sort_by(|a, c| c.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&c.1)));
    for t in &tg {
        let aimed = st.sent.values().filter(|x| **x == t.1).count();
        let need = ((t.3 / 1100.0).ceil() as usize).clamp(1, 3);
        let free: Vec<&&Mine> = ready.iter().filter(|m| !st.sent.contains_key(&m.id)).collect();
        if aimed >= need || free.len() + aimed < need {
            continue;
        }
        // Fire only when the whole load is ready (surprise needs one big bang, not three small ones).
        let mut free = free;
        free.sort_by(|a, c| a.pos.dist(t.2).partial_cmp(&c.pos.dist(t.2)).unwrap().then(a.id.cmp(&c.id)));
        for m in free.into_iter().take(need - aimed) {
            let o2 = if cx.census.get(t.1).is_some_and(|c| c.known_to(w.team)) { Order::Attack(t.1) } else { Order::AttackGround { pos: t.2, radius: 2.0 } };
            o.give(m, o2);
            st.sent.insert(m.id, t.1);
            st.stats[4] += 1;
        }
    }
}
