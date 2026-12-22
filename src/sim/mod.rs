//! The simulation as ECS data: components, resources, commands and snapshots.
//! Systems live in `systems.rs`. Every machine runs schedule `SimTick` for the same ticks with the
//! same commands (see `netplay.rs`); a `Snapshot` is the complete state, used to join a game, to
//! roll a client back to the last tick the host confirmed, and to repair a diverged client.
use crate::data::{DefId, Defs, MoveKind};
use crate::map::*;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy::tasks::ParallelSlice;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub mod systems;
pub mod tactics;

pub const DT: f32 = 0.1;
/// Owner ids of the two non-player sides.
pub const NEUTRAL: u8 = 250;
pub const HOSTILE: u8 = 251;
/// The "player" of someone who only watches (lobby observer slots): owns nothing, gives no
/// commands, sees everything.
pub const OBSERVER: u8 = 249;
/// Most players a game can have.
pub const MAX_PLAYERS: usize = 10;
pub const TEAM_NEUTRAL: u8 = 14;
pub const TEAM_HOSTILE: u8 = 15;

#[derive(ScheduleLabel, Debug, Hash, PartialEq, Eq, Clone)]
pub struct SimTick;

// ---------------------------------------------------------------------------- orders & commands

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
pub enum Order {
    Move(V2),
    AttackMove(V2),
    Patrol(V2),
    Attack(u32),
    /// Shell a spot; with a radius, shots are spread over the area.
    AttackGround { pos: V2, radius: f32 },
    Build { def: DefId, pos: V2 },
    /// Help build, repair or guard.
    Assist(u32),
    Reclaim(u32),
    ReclaimArea { pos: V2, radius: f32 },
    /// Engineers: take over a neutral or enemy unit.
    Capture(u32),
    /// Scavengers: rebuild a wreck as a unit of their own side.
    Revive(u32),
    /// Scavengers: revive every wreck in the circle, nearest first.
    ReviveArea { pos: V2, radius: f32 },
    /// Engineers: bring the ground inside the circle to `height`.
    Terraform { pos: V2, radius: f32, height: f32 },
    /// For a transport: pick that unit up. For anything else: board that transport.
    Load(u32),
    /// Transports: pick up own units inside the circle until full.
    LoadArea { pos: V2, radius: f32 },
    /// Transports: set the cargo down spread over the circle. With `occupy` (a dragged circle) the
    /// infantry set down are sent into the free garrisonable buildings in it, nearest first; the
    /// rest, or all of them where there are none, stay spread over the circle.
    Unload { pos: V2, radius: f32, occupy: bool },
    /// Ferry route (SupCom). For a transport, one point of a route it flies round and round, like a
    /// patrol: at the `pick` point (the beacon) it loads own units waiting there, at the point before
    /// it on the loop it sets them down, the points between are waypoints. For any other unit: go to
    /// the beacon at `pos` and wait for a ferry; once carried, it goes on with its next orders.
    Ferry { pos: V2, pick: bool },
    /// Infantry (lobby option "infantry dig in", `Game.dig_in`): stop and dig a trench piece
    /// (`Defs::dig_in_work`) in the cell the man stands in, free; done once it is finished.
    DigIn,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum Command {
    /// `orders` holds either one order for everybody or one order per unit.
    Orders { ids: Vec<u32>, orders: Vec<Order>, queue: bool },
    Stop { ids: Vec<u32> },
    Produce { factory: u32, def: DefId, count: i16 },
    /// Queues `count` land transports of type `def` that come out filled with `cargo` (riders this
    /// factory builds; their prices are paid on top of the transport's).
    ProduceLoaded { factory: u32, def: DefId, cargo: Vec<DefId>, count: i16 },
    /// Moves `len` queue entries starting at `from` so that they begin at index `to` of what is left.
    QueueMove { factory: u32, from: u16, len: u16, to: u16 },
    /// Takes one entry out of a factory queue.
    Dequeue { factory: u32, index: u16 },
    Repeat { ids: Vec<u32>, on: bool },
    Upgrade { ids: Vec<u32> },
    SelfDestruct { ids: Vec<u32> },
    /// Pause or resume: builders stop working, extractors and radars switch off and stop drawing energy.
    Pause { ids: Vec<u32>, on: bool },
    Resign,
    /// Sent after `Orders` given with Ctrl held: the mobile units among `ids` (planes aside) move no
    /// faster (nor speed up quicker) than the slowest of them until they run out of orders or get a new order.
    Pace { ids: Vec<u32> },
    /// Mobile ground units and ships: stand where they are told, no tactics of their own (`sim::tactics`), or allow them again.
    HoldGround { ids: Vec<u32>, on: bool },
}

#[derive(Resource, Default)]
pub struct CommandQueue(pub Vec<(u8, Command)>);

/// Host only: the commands the last tick applied, AI orders included, for sending to the clients.
#[derive(Resource, Default)]
pub struct TurnLog(pub Vec<(u8, Command)>);

// ---------------------------------------------------------------------------- components

/// Identity of every unit and structure. `id` is the stable network id.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub struct Unit {
    pub id: u32,
    pub def: DefId,
    pub owner: u8,
}

/// Position on the ground plane, height, facing and velocity.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug, Default)]
pub struct Body {
    pub pos: V2,
    pub y: f32,
    pub yaw: f32,
    pub vel: V2,
}
impl Body {
    pub fn p3(&self) -> Vec3 {
        self.pos.at(self.y)
    }
}

#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Health(pub f32);

/// Present while a unit is still being built; value is progress 0..1.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct UnderConstruction(pub f32);

/// A construction site made by reviving the wreck with this id: only scavengers work on it.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Revival(pub u32);

/// Present on a unit somebody is capturing: who, and how far along (0..1).
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Capture {
    pub by: u8,
    pub progress: f32,
}

/// Present while a structure upgrades to its `upgrade` definition.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Upgrading(pub f32);

#[derive(Component, Clone, Serialize, Deserialize, Debug, Default)]
pub struct Orders(pub Vec<Order>);

// **Ammunition** (weapon `ammo`, rounds; 0 = unlimited): `WeaponState.fired` counts rounds missing (snapshotted);
// weapon with rounds spent stops firing (AT Trooper 3, SAM Trooper 4). A salvo is cut to rounds left.
// Rearming, SupCom tactical missile style (`rearm` s per round, `rearm_mass` per round; troopers 60 s, 25 / 20 mass):
// one round at time (`WeaponState.rearm` progress), paid as mass flow at top of `weapons` in id order, slowed
// by mass stall, stopped while paused. HUD shows rounds left; `--combattest` infantry "Ammunition" line.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, Default)]
pub struct WeaponState {
    /// World yaw and pitch the weapon currently points at.
    pub yaw: f32,
    pub pitch: f32,
    /// Seconds until reloaded.
    pub cd: f32,
    /// How long the gun has been steady on target.
    pub aim: f32,
    pub burst: u8,
    pub burst_cd: f32,
    pub target: u32,
    /// Muzzle speed of the current firing solution (indirect weapons vary their charge).
    pub speed: f32,
    /// Bombs: sideways push given to every bomb of the current stick so that it lands on the
    /// target (the bomber is never lined up exactly).
    #[serde(default)]
    pub fix: V2,
    /// Rounds missing from a weapon with limited `ammo` (fired and not yet rearmed).
    #[serde(default)]
    pub fired: u16,
    /// Rearming progress of the next round (0..1, weapons with `rearm`).
    #[serde(default)]
    pub rearm: f32,
    /// Direct fire: height above the target's centre the gun aims at so the shell clears the
    /// ground in front of it (a hull-down target is shot at its top), and whether no part of
    /// the target can be hit without the shell hitting the ground first.
    #[serde(default)]
    pub lift: f32,
    #[serde(default)]
    pub blocked: bool,
    /// Turrets: seconds since the gun last had a target (it swings back to the front after
    /// `systems::TURRET_HOLD`).
    #[serde(default)]
    pub idle: f32,
}

impl WeaponState {
    /// Rounds left of a weapon with limited ammunition (`None`: unlimited).
    pub fn ammo_left(&self, w: &crate::data::WeaponDef) -> Option<u16> {
        (w.ammo > 0).then(|| w.ammo.saturating_sub(self.fired))
    }
}

#[derive(Component, Clone, Serialize, Deserialize, Debug, Default)]
pub struct Weapons {
    pub list: Vec<WeaponState>,
    /// Target requested by an attack order.
    pub focus: u32,
    /// Ground-attack point and scatter radius.
    pub ground: Option<(V2, f32)>,
    /// Volleys fired at the current ground-attack order (it ends after enough of them).
    #[serde(default)]
    pub ground_shots: u16,
}

/// Anything with build power. `work` is the unit or wreck being worked on.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug, Default)]
pub struct Builder {
    pub work: u32,
    /// Where the front `Build` order's site stood while this unit worked on it: if the site is
    /// gone later (destroyed), the order is dropped instead of placing the building again.
    pub site: Option<V2>,
}

#[derive(Component, Clone, Serialize, Deserialize, Debug, Default)]
pub struct Factory {
    pub queue: Vec<Job>,
    pub repeat: bool,
    /// The orders every finished unit leaves with (Move / AttackMove / Patrol, or a ferry beacon
    /// `Ferry { pick: true }`; Shift adds more): the first one's point is the rally point. Empty = a
    /// spot just outside the exit.
    pub rally: Vec<Order>,
    /// Unit currently under construction inside.
    pub building: u32,
    /// A finished transport still inside, being filled with the riders of its job (0 = none).
    pub carrier: u32,
    /// The riders still to be built for `carrier`, in order.
    pub cargo: Vec<DefId>,
}

/// One entry of a factory queue: the unit, and for a land transport the riders it comes with
/// (built one after another inside the factory once the transport is done, each at its own price).
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
pub struct Job {
    pub def: DefId,
    pub cargo: Vec<DefId>,
}

impl Job {
    pub fn plain(def: DefId) -> Self {
        Job { def, cargo: vec![] }
    }
}

impl Factory {
    /// Is `building` the front queue entry (and not a rider for `carrier`)?
    pub fn front_in_works(&self) -> bool {
        self.building != 0 && self.carrier == 0
    }
    /// Where finished units go first.
    pub fn rally_point(&self) -> Option<V2> {
        self.rally.iter().find_map(order_point)
    }
}

/// The point of a move-type order (a factory's rally orders are these; a ferry beacon too).
pub fn order_point(o: &Order) -> Option<V2> {
    match o {
        Order::Move(p) | Order::AttackMove(p) | Order::Patrol(p) | Order::Ferry { pos: p, pick: true } => Some(*p),
        _ => None,
    }
}

/// A converted building (`UnitDef::convert`): the def it was before. Its size, hit box, model and
/// strategic icon (to every side but its own) stay those of that building.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Disguise(pub DefId);

/// The unit is inside the factory (while being built) or the transport with this id.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Hosted(pub u32);

/// Team bitmasks (bit = team number, up to 14 player teams plus neutral and hostile):
/// who sees this unit, who has it on radar. Units with binoculars also keep where those look.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug, Default)]
pub struct Intel {
    pub seen: u16,
    pub radar: u16,
    /// Direction of the binoculars (yaw, like `Body::yaw`).
    pub look: f32,
    /// The enemy the binoculars follow (0 = none: scanning).
    pub lock: u32,
    /// Units with a `spot_time`: how far each team has got with spotting it (`SPOTTED` = seen).
    #[serde(default)]
    pub spot: [u16; 16],
}
/// `Intel.spot` of a team that has made the unit out.
pub const SPOTTED: u16 = u16::MAX;

/// Switched off by the player: no construction work, no production, no upkeep, no radar.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Paused;

/// Told to stand its ground: no kiting, giving way or going back on its own (`sim::tactics`).
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct HoldGround;

#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Structure;

// **Hold** (weapon `hold`, seconds; Pike Mortar 3, Bohdana 5, AT Trooper 3): weapon fires only while its unit has no movement goal
// and is stopped, its `aim_time` counts only from then (set-up time; AT Trooper 3 s), each shot sets `Mover.hold`, during which `locomotion` keeps land/hover unit in place
// (move order given meanwhile starts when hold runs out).
/// Movement state.
#[derive(Component, Clone, Serialize, Deserialize, Default)]
pub struct Mover {
    pub goal: Option<V2>,
    pub path: Vec<V2>,
    pub path_goal: V2,
    pub speed: f32,
    pub reversing: bool,
    pub stuck: u16,
    /// Planes: fly straight for this long before turning back.
    pub extend: f32,
    /// Planes circle here when idle.
    pub anchor: V2,
    /// Infantry: the spot behind a tree, rock or wreck they are taking cover at (re-chosen every
    /// few ticks, cleared by a new order).
    #[serde(default)]
    pub cover: Option<V2>,
    /// Seconds left that the unit must stay put after firing a weapon with a `hold` (mortars).
    #[serde(default)]
    pub hold: f32,
    /// Armoured turret units: the enemy the guns are on this tick; a standing hull turns to face it
    /// (set by `weapons`, used and cleared by `locomotion`).
    #[serde(default)]
    pub face: Option<V2>,
    /// Seconds left of an airdrop fall (`systems::DROP_SECS` at the start): the unit glides from
    /// `drop_from` to `drop_to`, `drop_h` above the ground at first, and does nothing until it lands.
    #[serde(default)]
    pub drop: f32,
    #[serde(default)]
    pub drop_from: V2,
    #[serde(default)]
    pub drop_to: V2,
    #[serde(default)]
    pub drop_h: f32,
    /// Top speed and acceleration while moving in step with a group (`Command::Pace`); 0 = its own.
    #[serde(default)]
    pub pace: f32,
    #[serde(default)]
    pub pace_accel: f32,
    /// How fast the way it moves turned last tick (rad/s, + = towards +yaw): guns lead a circling
    /// plane round its turn (`systems::ahead`).
    #[serde(default)]
    pub spin: f32,
    /// Land units with `move.turn_accel`: how fast the hull turns now (rad/s, + = towards +yaw).
    #[serde(default)]
    pub yaw_rate: f32,
    /// Kiting or giving way on its own.
    #[serde(default)]
    pub tactic: tactics::Tactic,
}

// **Debris** (`rules.debris`): single hit of at least `min_hit` of finished building's hp, and its
// destruction, drop debris pieces. A piece is `Wreck` with `piece` > 0 (its size; never revived) that
// first falls (`falling`, `vel`, moved by `systems::rubble_motion`; not in `WreckList` until it lands, then it
// hurts units it lands on). Mass comes out of building's wreck value: unit's `Shed`
// component (snapshot field `shed`) counts what it dropped, wreck and reclaiming standing building
// give that much less, so damage + repair makes no mass. Pieces have own cap (`debris.max`), are thrown and
// shoved by blasts like wrecks, and those at least `sight_size` big block sight (`Wreck::shape`).
// View: `Settings::effects` 0 low (pieces appear on landing, boxes without shadows, fewer explosion
// puffs, no flash lights), 1 medium, 2 high (dust where pieces land, `FX_DEBRIS`).
/// A unit's wreck, or a piece of debris a building dropped (`piece` > 0).
#[derive(Component, Clone, Serialize, Deserialize, Debug, Default)]
pub struct Wreck {
    pub id: u32,
    /// The unit it is (a piece of): model, armor and how much mass each hit point is worth.
    pub def: DefId,
    pub mass: f32,
    pub pos: V2,
    pub y: f32,
    pub yaw: f32,
    /// Debris: size of the piece in world units (0 = a unit's whole wreck). Pieces are reclaimed
    /// like wrecks but never revived.
    pub piece: f32,
    /// Debris still falling (`vel` its velocity): not reclaimable or in `WreckList` until it lands.
    pub falling: bool,
    pub vel: V3,
    /// Game tick before which scavengers may not revive it: the wreck of a revived unit or of
    /// an unfinished revival site (`rules.revive_cooldown`), so one unit is not brought back
    /// over and over where it keeps getting killed.
    #[serde(default)]
    pub revive_at: u32,
    /// Damage a unit's or building's wreck has taken; destroyed at `Wreck::max_hp`. Debris takes none.
    #[serde(default)]
    pub hurt: f32,
    /// A big reclaimable piece of a rubble mound (`rules.mound`): debris like any other (never
    /// destroyed by weapons, still shoved and thrown), but it never blocks paths (`rubble_cells`)
    /// or sight (`sight_block`) wherever it ends up - the mound itself does, and never moves.
    #[serde(default)]
    pub heap: bool,
    /// How the unit died (`DEATH_*`, `death_style`): the pose its wreck lies in and how it burns. 0 = slumped.
    #[serde(default)]
    pub style: u8,
    /// Game tick the unit died on (the view plays its death animation while the wreck is young).
    #[serde(default)]
    pub born: u32,
}

// **Death styles** (`death_style`, chosen from the unit's id: nothing random, nothing in the hash but
// `Wreck::style`/`born`): every vehicle and ship (not foot soldiers, buildings or aircraft, which leave
// no wreck) dies one of a few ways, picked by unit class. The sim only decides the style and drops
// the pieces it flings (`systems::deaths`: cook-off throws the turret and bits, shatter many lumps);
// the view throws the hull about (`view::wreck_visuals`: flips, tips on its side, noses over, rears up),
// burns it (`view::fx::wreck_burn`) and leaves the wreck lying in that pose.
pub const DEATH_SLUMP: u8 = 0;
/// Thrown clear and landing upside down.
pub const DEATH_FLIP: u8 = 1;
/// Tipped over onto its side.
pub const DEATH_SIDE: u8 = 2;
/// Nose driven into the ground.
pub const DEATH_NOSE: u8 = 3;
/// Rear blown down, nose up.
pub const DEATH_REAR: u8 = 4;
/// Ammunition cooks off: shakes, throws its turret and burns for a long time.
pub const DEATH_COOKOFF: u8 = 5;
/// Blown to bits: low heap of metal, lumps flung all round.
pub const DEATH_SHATTER: u8 = 6;

/// How a unit dies: one of the styles its class allows, by its id. Entries repeat to weigh them.
pub fn death_style(d: &crate::data::UnitDef, id: u32) -> u8 {
    if d.is_structure() || d.is_air() || d.is_infantry() {
        return DEATH_SLUMP;
    }
    let table: &[u8] = if d.is_naval() {
        &[DEATH_SLUMP, DEATH_SIDE, DEATH_SIDE, DEATH_NOSE, DEATH_REAR, DEATH_COOKOFF, DEATH_SHATTER, DEATH_FLIP]
    } else if d.is_armored() {
        &[DEATH_SLUMP, DEATH_SLUMP, DEATH_SIDE, DEATH_NOSE, DEATH_REAR, DEATH_COOKOFF, DEATH_COOKOFF, DEATH_SHATTER, DEATH_FLIP]
    } else {
        &[DEATH_SLUMP, DEATH_FLIP, DEATH_FLIP, DEATH_SIDE, DEATH_NOSE, DEATH_REAR, DEATH_COOKOFF, DEATH_SHATTER]
    };
    table[(id.wrapping_mul(2654435761) >> 11) as usize % table.len()]
}

impl Wreck {
    /// Hit points of a unit's wreck (`rules.wreck_hp` x the unit's own; a building's ruin
    /// `rules.ruin_hp` x its own); 0 = cannot be destroyed (debris, or the rule off).
    pub fn max_hp(defs: &Defs, def: DefId, piece: f32) -> f32 {
        let d = defs.get(def);
        if piece > 0.0 {
            return 0.0;
        }
        if d.is_structure() {
            return d.hp * defs.rules.ruin_hp.max(0.0);
        }
        d.hp * defs.rules.wreck_hp.max(0.0)
    }

    /// Footprint radius and height above the ground (what blocks sight, takes hits and gives cover).
    pub fn shape(defs: &Defs, def: DefId, piece: f32) -> (f32, f32) {
        if piece > 0.0 {
            return (piece * 0.5, piece * 0.45);
        }
        let d = defs.get(def);
        (d.radius() * 0.7, d.height() * if d.is_structure() { 0.35 } else { 0.8 })
    }
}

// **Reactive armor** (`reactive: {charges, block}` in unit JSON; T3 Maul, id `bastion`, was named Bastion: 4, 0.75): missile hitting the
// unit directly (`projectiles`, `PROJ_MISSILE`) uses up charge and loses `block` of its damage, with small blast.
// Charges left are `Reactive` component (in `unit_state!`); `build_progress` restores all when repair
// brings unit to full health. `--combattest` infantry "Reactive armor" line. Maul (requested T3 tank against
// AT infantry) = Crony with reactive armor and marginally better stats (Crony mesh at 1.1x, 680 hp vs 530, 220 damage
// at 85 vs 200 at 80, same speed and turret), about Crony's mass (620 vs 560) but 4x its energy (6000), MediumTank armor.
// Robin's 900-damage missile kills Crony or Overtaker head on in one hit; Maul's charges stop that.
/// Reactive armor charges left (units whose type has `reactive`).
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Reactive(pub u8);

/// Drones or decoys a unit keeps out (`UnitDef::drone`, `UnitDef::decoys`): their ids, and seconds
/// until the next one is ready.
#[derive(Component, Clone, Serialize, Deserialize, Debug, Default)]
pub struct Bay {
    pub out: Vec<u32>,
    pub cd: f32,
    /// Drones launched and not yet restored to the stock (`DroneDef::capacity`).
    #[serde(default)]
    pub used: u16,
    /// Recharge progress of the next drone (0..1).
    #[serde(default)]
    pub recharge: f32,
}

/// A drone or decoy: the unit that keeps it out.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Tether(pub u32);

/// A drone (category `drone`): how far an enemy jammer has got with cutting its link (0..1).
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Jam(pub f32);

/// Seconds left until a unit that took damage may be repaired again (`rules.repair_lockout`): present
/// while it is under fire, reset by every hit, counted down and removed by `build_progress`.
/// Engineers, commanders and engineering stations do no repair work on a unit that has it.
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Hurt(pub f32);
/// A mine: the teams (bits) that have spotted it at some time. They remember it while it lies
/// there and their units path round it (`MineDef`).
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug, Default)]
pub struct Known(pub u16);

/// Mass of its wreck value a building has already dropped as debris (taken off its wreck and
/// off what reclaiming it gives).
#[derive(Component, Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Shed(pub f32);

pub const PROJ_SHELL: u8 = 0;
pub const PROJ_MISSILE: u8 = 1;
pub const PROJ_BOMB: u8 = 2;

#[derive(Component, Clone, Serialize, Deserialize, Debug)]
pub struct Projectile {
    pub id: u32,
    pub pos: V3,
    pub vel: V3,
    pub kind: u8,
    pub owner: u8,
    pub damage: f32,
    pub dtype: u8,
    pub radius: f32,
    pub life: f32,
    pub target: u32,
    pub turn: f32,
    pub hits_land: bool,
    pub hits_air: bool,
    /// Where it was fired from (on the ground plane): cover right next to the shooter does not
    /// stop its own shots (`rules.cover_grace`).
    #[serde(default)]
    pub from: V2,
    /// Sniper round: kills a rider of the garrison it hits instead of damaging the building.
    #[serde(default)]
    pub snipe: bool,
    /// The unit that fired it: never hit by its own shot or blast (nor the building it fires from).
    #[serde(default)]
    pub shooter: u32,
    /// Share of `damage` the blast does to units it did not hit directly (`WeaponDef.splash`).
    #[serde(default = "one")]
    pub splash: f32,
}

fn one() -> f32 {
    1.0
}

// ---------------------------------------------------------------------------- resources

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Player {
    pub name: String,
    pub team: u8,
    pub color: u8,
    pub faction: u8,
    pub is_ai: bool,
    /// AI players: `ai::AiKind::id` (a new host restarts the AIs as what they were).
    #[serde(default)]
    pub ai_kind: u8,
    pub alive: bool,
    pub mass: f32,
    pub energy: f32,
    pub max_mass: f32,
    pub max_energy: f32,
    pub income_m: f32,
    pub income_e: f32,
    pub spend_m: f32,
    pub spend_e: f32,
    pub power_out: bool,
    /// Energy upkeep asked for by running extractors, radars...
    #[serde(default)]
    pub upkeep: f32,
    /// Share of the energy demand that was met last tick (1 = no stall).
    #[serde(default)]
    pub power: f32,
    pub start: V2,
    /// A last stand side (`Faction::last_stand`) with few units left: ticks until it is beaten (0 = no countdown).
    #[serde(default)]
    pub doom: u32,
    /// A last stand side that has lost its commander: nothing of it hides any more (no stealth, no spotting delay).
    #[serde(default)]
    pub exposed: bool,
    /// The countdown can start: the side has had more units and buildings than the last stand limit, or has lost its commander
    /// (a side that has only just started is not on the brink).
    #[serde(default)]
    pub armed: bool,
    /// Ladder mass pumps (`Rules.pump_ladder`): the level of most of them (0 = off) and how many run one level higher.
    /// View only (unit info); derived from the economy every tick.
    #[serde(default)]
    pub pump_level: u8,
    #[serde(default)]
    pub pump_extra: u32,
}

#[derive(Resource, Clone, Serialize, Deserialize, Default)]
pub struct Game {
    pub tick: u32,
    pub players: Vec<Player>,
    pub winner: Option<u8>,
    pub next_id: u32,
    /// `MODE_ANNIHILATION` or `MODE_POINTS`.
    #[serde(default)]
    pub mode: u8,
    /// Control points mode: the positions to hold and the points every team has left (by team).
    #[serde(default)]
    pub points: Vec<ControlPoint>,
    #[serde(default)]
    pub scores: Vec<f32>,
    /// Points every team started with (the full length of the HUD bars).
    #[serde(default)]
    pub cp_start: f32,
    /// Lobby option: every player knows the map's neutral and hostile buildings from the start
    /// (the view puts them into its contact memory; the simulation's intel is unchanged).
    #[serde(default)]
    pub reveal_props: bool,
    /// Lobby option: infantry capture enemy buildings other than factories (`seizable`), Cossacks
    /// style: free, while no armed unit of the building's side stands near it.
    #[serde(default)]
    pub infantry_capture: bool,
    /// Infantry dig trenches under themselves (`Order::DigIn`). On by default; the lobby checkbox
    /// is commented out in `lobby.rs`, so this is only switched off by `LR_DIGIN=0` for tests.
    #[serde(default)]
    pub dig_in: bool,
    /// Lobby option (off by default): every player gets the game speed slider; any of them may
    /// change the speed (the host passes it on, `S2C::Speed`). Not read by the simulation.
    #[serde(default)]
    pub speed_control: bool,
    /// Lobby option: the player list shows every player's mass and energy income to everyone
    /// (off: only observers see it). View only.
    #[serde(default)]
    pub eco_public: bool,
    /// Lobby option (its default from `rules.rubble_blocks_paths`): wrecks, ruins and big pieces of
    /// debris block land units' paths (`map::OCC_RUBBLE` cells in `Nav.occ`) until reclaimed.
    #[serde(default)]
    pub rubble_blocks: bool,
    /// Lobby option (off by default): the old behaviour, units and buildings under fire are repaired at
    /// once. Off: a hit blocks repairs for `rules.repair_lockout` seconds (`Hurt`).
    #[serde(default)]
    pub repair_under_fire: bool,
    /// Lobby option: the weather (index into `rules.weather`; 0 = the first, clear). It shortens
    /// vision, binoculars and radar, slows spotting and land units and scatters shots by the
    /// numbers of `data::WeatherDef`.
    #[serde(default)]
    pub weather: u8,
    /// Rubble heaps left where a building's ruin broke down (`rules.mound`, `sim::mound_add`):
    /// centre, radius, height. Objects, not terrain: they block sight (`sight_block`).
    #[serde(default)]
    pub mounds: Vec<(V2, f32, f32)>,
    /// What the players earned, spent, wasted, built, killed and lost (post-game statistics).
    #[serde(default)]
    pub stats: Stats,
}

/// Ticks between two samples of the earned-resources graph (`Stats.series`): 10 s.
pub const STATS_EVERY: u32 = 100;

/// One player's resource flow over the whole game (cumulative).
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Tally {
    /// Produced by extractors and generators.
    pub mass_in: f64,
    pub energy_in: f64,
    /// Taken from wrecks, buildings, trees and rocks.
    pub mass_reclaimed: f64,
    pub energy_reclaimed: f64,
    /// Put into construction, upgrades, repairs' upkeep and ammunition.
    pub mass_spent: f64,
    pub energy_spent: f64,
    /// Lost to a full store: income and reclaim that found no room.
    pub mass_wasted: f64,
    pub energy_wasted: f64,
}

/// Units of one type a player built, destroyed (of the enemy's) and lost.
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Count {
    pub built: u32,
    pub killed: u32,
    pub lost: u32,
}

/// Post-game statistics, part of the simulation state (snapshots, rollback, hash): every number is
/// worked out by the tick systems, in the same order on every machine.
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Stats {
    /// By player.
    pub total: Vec<Tally>,
    /// By player, one entry every `STATS_EVERY` ticks: cumulative [mass, energy] produced.
    pub series: Vec<Vec<[f32; 2]>>,
    /// (player, unit type of the one built / destroyed / lost) -> counts. A `BTreeMap`: ordered.
    pub units: BTreeMap<(u8, DefId), Count>,
}

impl Stats {
    pub fn tally(&mut self, p: u8) -> &mut Tally {
        if self.total.len() <= p as usize {
            self.total.resize(p as usize + 1, Tally::default());
        }
        &mut self.total[p as usize]
    }
    pub fn count(&mut self, p: u8, def: DefId) -> &mut Count {
        self.units.entry((p, def)).or_default()
    }
    /// Adds a point to the earned-resources graph of every player.
    pub fn sample(&mut self, players: usize) {
        self.total.resize(self.total.len().max(players), Tally::default());
        self.series.resize(players, vec![]);
        for (p, s) in self.series.iter_mut().enumerate() {
            let t = &self.total[p];
            s.push([t.mass_in as f32, t.energy_in as f32]);
        }
    }
}

/// A building infantry may capture when `Game.infantry_capture` is on: not a factory or a field
/// work, and of the garrisons only armed ones (the map's bunkers), once empty (`systems::can_seize`;
/// a held one is stormed first). Every turret can be taken; houses, field bunkers and watch towers
/// are entered or stormed instead: like trenches they belong to nobody once empty (requested).
pub fn seizable(d: &crate::data::UnitDef) -> bool {
    d.is_structure() && !d.is_factory() && !d.is_fieldwork() && (!d.is_garrison() || d.armed()) && has_function(d)
}

/// Can a unit of type `by` (`None`: infantry acting on their own, without an order) capture building type `t`?
/// Everything `seizable`, plus factories for units with `seize_factories` (Insurgence infantry), only when ordered.
pub fn can_seize_def(by: Option<&crate::data::UnitDef>, t: &crate::data::UnitDef) -> bool {
    seizable(t) || by.is_some_and(|b| b.seize_factories) && t.is_structure() && t.is_factory() && !t.is_fieldwork()
}

/// A building that does something for its owner (economy, guns, radar, building, sight): pylons,
/// towers and tanks that only stand there are not worth taking.
pub fn has_function(d: &crate::data::UnitDef) -> bool {
    let e = &d.eco;
    e.mass != 0.0 || e.energy != 0.0 || e.upkeep != 0.0 || e.store_mass != 0.0 || e.store_energy != 0.0
        || !d.weapons.is_empty() || d.radar > 0.0 || d.radar2 > 0.0 || d.radar3 > 0.0
        || d.build.is_some() || d.vision > 0.0
}

/// Damage to deal: (unit id, raw damage, damage type, owner of the weapon, `NOBODY` when none).
/// The one whose hit brings a unit down gets the kill (`Stats`).
pub type Hit = (u32, f32, usize, u8);

pub const MODE_ANNIHILATION: u8 = 0;
pub const MODE_POINTS: u8 = 1;
/// `ControlPoint::owner` of a point nobody holds.
pub const NOBODY: u8 = 255;

/// A position teams fight over in control points mode.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub struct ControlPoint {
    pub pos: V2,
    /// Team holding it, or `NOBODY`.
    pub owner: u8,
    /// Team currently taking it and how far along it is (0..1).
    pub by: u8,
    pub progress: f32,
}

impl Game {
    /// Mass and energy reclaimed by player `p`: into the store, what does not fit is wasted.
    pub fn reclaim_gain(&mut self, p: u8, mass: f32, energy: f32) {
        let Some(pl) = self.players.get_mut(p as usize) else { return };
        let (m, e) = ((pl.mass + mass).min(pl.max_mass.max(1.0)), (pl.energy + energy).min(pl.max_energy.max(1.0)));
        let (wm, we) = ((pl.mass + mass - m).max(0.0) as f64, (pl.energy + energy - e).max(0.0) as f64);
        (pl.mass, pl.energy) = (m, e);
        let t = self.stats.tally(p);
        t.mass_reclaimed += mass as f64;
        t.energy_reclaimed += energy as f64;
        t.mass_wasted += wm;
        t.energy_wasted += we;
    }
    /// A unit of `def` (owned by `owner`) was destroyed by a weapon of player `killer` (or by
    /// nobody: `NOBODY`): counted as lost by its owner and, when the killer is an enemy player's,
    /// as killed by them.
    pub fn count_death(&mut self, owner: u8, def: DefId, killer: u8) {
        let np = self.players.len();
        if (owner as usize) < np {
            self.stats.count(owner, def).lost += 1;
        }
        if (killer as usize) < np && ((owner as usize) < np || owner == HOSTILE) && hostile(self.team_of(killer), self.team_of(owner)) {
            self.stats.count(killer, def).killed += 1;
        }
    }
    pub fn team_of(&self, owner: u8) -> u8 {
        match owner {
            NEUTRAL => TEAM_NEUTRAL,
            HOSTILE => TEAM_HOSTILE,
            o => self.players.get(o as usize).map_or(TEAM_NEUTRAL, |p| p.team),
        }
    }
    pub fn alloc(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }
}

/// Would units of team `a` shoot at team `b` on their own?
pub fn hostile(a: u8, b: u8) -> bool {
    a != b && a != TEAM_NEUTRAL && b != TEAM_NEUTRAL
}

pub const FX_BLAST: u8 = 0;
pub const FX_MUZZLE: u8 = 1;
pub const FX_DEATH: u8 = 2;
/// A piece of debris hit the ground (dust; drawn at the high effects level only).
pub const FX_DEBRIS: u8 = 3;
/// A building fell or its ruin broke down into a mound (always next to an `FX_DEATH`, which draws the blast): the
/// view throws loose chips from it (`view::rubble`, high effects). Never drawn by itself.
pub const FX_COLLAPSE: u8 = 4;
/// A ruin's last collapse: the mound is raised here (the view chars the ground under it). Only this, never a standing ruin.
pub const FX_MOUND: u8 = 5;

#[derive(Clone, Copy, Serialize, Deserialize, Debug)]
pub struct Fx {
    pub pos: V3,
    pub kind: u8,
    pub size: f32,
    /// Muzzle flashes: which sound the shot makes (index into `SOUNDS`).
    pub snd: u8,
}

/// Sound names. A weapon picks one with `"sound"` in its JSON; without it the weapon kind decides.
/// The last two belong to explosions and dying units.
pub const SOUNDS: [&str; 7] = ["cannon", "mg", "artillery", "missile", "bomb", "blast", "death"];

/// Visual events. `tick` holds this tick's events, `pending` is drained by the view.
#[derive(Resource, Default)]
pub struct FxLog {
    pub tick: Vec<Fx>,
    pub pending: Vec<Fx>,
}
impl FxLog {
    pub fn push(&mut self, pos: Vec3, kind: u8, size: f32) {
        self.push_snd(pos, kind, size, 0);
    }
    /// `snd`: index into `SOUNDS` for the shot's sound.
    pub fn push_snd(&mut self, pos: Vec3, kind: u8, size: f32, snd: u8) {
        let f = Fx { pos: pos.into(), kind, size, snd };
        self.tick.push(f);
        self.pending.push(f);
    }
}

/// Occupancy grid for building and pathfinding: 0 free, 1 terrain, 2 structure,
/// 3 field work (`map::OCC_WORK`: taken for building, open to traffic).
#[derive(Resource, Default)]
pub struct Nav {
    pub occ: Vec<u8>,
    pub dirty: bool,
    /// Cells marked `OCC_RUBBLE` (sorted), redone every tick from the wrecks (`begin_tick`).
    pub rubble: Vec<u32>,
    /// Path searches left this tick (`locomotion` plans them).
    pub paths_left: i32,
}

impl Nav {
    pub fn stamp(&mut self, map: &MapData, pos: V2, foot: i32, value: u8) {
        let (x0, y0) = foot_origin(pos, foot);
        for y in y0..y0 + foot {
            for x in x0..x0 + foot {
                if map.inside(x, y) {
                    self.occ[map.idx(x, y)] = value;
                }
            }
        }
    }
    /// Marks the cells of a building of type `d` standing at `pos`.
    pub fn stamp_def(&mut self, map: &MapData, d: &crate::data::UnitDef, pos: V2) {
        match &d.mine {
            Some(m) if d.is_structure() => stamp_mine(&mut self.occ, map, pos, d.footprint, m.clear),
            _ => self.stamp(map, pos, d.footprint, if d.is_fieldwork() { crate::map::OCC_WORK } else { 2 }),
        }
    }
    pub fn at(&self, map: &MapData, p: V2) -> u8 {
        let (cx, cy) = map.cell_of(p);
        if map.inside(cx, cy) {
            self.occ[map.idx(cx, cy)]
        } else {
            1
        }
    }
}

/// Marks a mine of footprint `foot` at `pos` and `clear` cells round it as `map::OCC_MINE`: open to
/// traffic, closed to building (another mine included). The ring only takes free cells.
pub fn stamp_mine(occ: &mut [u8], map: &MapData, pos: V2, foot: i32, clear: i32) {
    let (x0, y0) = foot_origin(pos, foot);
    for y in y0 - clear..y0 + foot + clear {
        for x in x0 - clear..x0 + foot + clear {
            if map.inside(x, y) {
                let i = map.idx(x, y);
                let core = x >= x0 && y >= y0 && x < x0 + foot && y < y0 + foot;
                if core || occ[i] == 0 {
                    occ[i] = crate::map::OCC_MINE;
                }
            }
        }
    }
}

/// Snaps a build position to the grid (and to the nearest deposit for extractors).
pub fn snap(defs: &Defs, map: &MapData, d: DefId, p: V2) -> V2 {
    let df = defs.get(d);
    if df.needs_deposit {
        let mut best = (f32::MAX, p);
        for dep in &map.deposits {
            let dd = dep.dist(p);
            if dd < best.0 {
                best = (dd, *dep);
            }
        }
        if best.0 < 8.0 {
            return best.1;
        }
    }
    if df.mine.is_some() && df.is_structure() {
        // Mines lie where they are put (scattered, not on the cell grid).
        return p;
    }
    if df.footprint % 2 == 1 {
        v2(((p.x / CELL).floor() + 0.5) * CELL, ((p.y / CELL).floor() + 0.5) * CELL)
    } else {
        v2((p.x / CELL).round() * CELL, (p.y / CELL).round() * CELL)
    }
}

pub fn can_place(defs: &Defs, map: &MapData, occ: &[u8], d: DefId, p: V2) -> bool {
    let df = defs.get(d);
    let f = df.footprint;
    if f <= 0 || occ.is_empty() {
        return false;
    }
    let (x0, y0) = foot_origin(p, f);
    if df.shore {
        // A shipyard: on the waterline, half on land and half over water deep enough for ships,
        // however steep the bank. Deposits stay free.
        let (mut wet, mut cells) = (0, 0);
        for y in y0..y0 + f {
            for x in x0..x0 + f {
                if !map.inside(x, y) {
                    return false;
                }
                let o = occ[map.idx(x, y)];
                let ground = map.blocked.get(map.idx(x, y)).copied().unwrap_or(1);
                if !matches!(o, 0 | 1 | crate::map::OCC_DEEP | crate::map::OCC_RUBBLE) {
                    return false;
                }
                wet += (ground == crate::map::OCC_DEEP) as i32;
                cells += 1;
            }
        }
        let half = f as f32 * CELL * 0.5;
        let on_dep = map.deposits.iter().any(|dp| (dp.x - p.x).abs() < half && (dp.y - p.y).abs() < half);
        return !on_dep && wet * 5 >= cells && wet * 5 <= cells * 4 && shore_exit(map, occ, p, f).is_some();
    }
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for y in y0..y0 + f {
        for x in x0..x0 + f {
            // A mine may lie in another mine's free ring (dense fields set each other off).
            let ok = |o: u8| matches!(o, 0 | crate::map::OCC_RUBBLE) || (df.mine.is_some() && o == crate::map::OCC_MINE);
            if !map.inside(x, y) || !ok(occ[map.idx(x, y)]) {
                return false;
            }
        }
    }
    for y in y0..=y0 + f {
        for x in x0..=x0 + f {
            let h = map.vertex(x.max(0) as usize, y.max(0) as usize);
            lo = lo.min(h);
            hi = hi.max(h);
        }
    }
    // Big buildings need reasonably level ground. (Extractors go on their deposit whatever shells
    // have done to it.)
    if !df.needs_deposit && hi - lo > 1.2 + f as f32 * 0.5 {
        return false;
    }
    let half = f as f32 * CELL * 0.5;
    let on_dep = map.deposits.iter().any(|dp| (dp.x - p.x).abs() < half && (dp.y - p.y).abs() < half);
    if df.needs_deposit {
        map.deposits.iter().any(|dp| dp.dist(p) < 0.5)
    } else {
        !on_dep
    }
}

/// The way a building on a shore (`UnitDef::shore`) of footprint `f` at `p` faces: towards the
/// water in its footprint, in steps of a quarter turn (its model's front is the open water side).
pub fn shore_yaw(map: &MapData, p: V2, f: i32) -> f32 {
    let (x0, y0) = foot_origin(p, f);
    let mut sum = v2(0.0, 0.0);
    for y in y0..y0 + f {
        for x in x0..x0 + f {
            if map.inside(x, y) && map.blocked[map.idx(x, y)] == crate::map::OCC_DEEP {
                sum = sum + (v2((x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL) - p);
            }
        }
    }
    let a = if sum.len2() > 1e-6 { sum.angle() } else { 0.0 };
    let q = std::f32::consts::FRAC_PI_2;
    wrap((a / q).round() * q)
}

/// Where ships leave a shipyard at `p` (footprint `f`): the nearest cell of open water outside it,
/// on the side it faces. `None`: no water to sail out onto.
pub fn shore_exit(map: &MapData, occ: &[u8], p: V2, f: i32) -> Option<V2> {
    let dir = V2::from_angle(shore_yaw(map, p, f));
    let out = p + dir * (f as f32 * CELL * 0.5 + CELL * 1.5);
    let (cx, cy) = map.cell_of(out);
    let (x, y) = crate::map::nearest_free_for(occ, map.dims(), cx, cy, crate::map::WAY_SEA)?;
    let e = v2((x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL);
    (e.dist(out) < CELL * 6.0).then_some(e)
}

/// Can this unit ride in a transport?
pub fn carriable(d: &crate::data::UnitDef) -> bool {
    !d.is_structure() && !d.is_air() && d.cargo > 0 && d.transport.is_none()
}

// **Transports** (`transport: {capacity}` in unit JSON; `cargo` = slots unit takes, 0 = not carriable):
// land transports (APCs) take infantry only; air transports take any land unit, but vehicle (engineers, commander,
// tanks, cars: `cargo` 4 in JSON) takes 4 slots where trooper takes 1, so Stork (8) lifts 2 vehicles or 8 men
// (`sim::fits(host, rider)` decides who may get in, `carriable` only whether unit can ride at all);
// riders get `Hosted(transport)`, same as units inside factory, so every system
// already skips them. Orders: `Load(id)` (transport fetches that unit / unit boards that transport),
// `LoadArea`, `Unload`. Riders die with their transport (commander inside: its side is defeated), except infantry in
// land transport (Tavria APC): `deaths` throws them out like garrison's (`garrison_eject_damage`).
// Riders keep their orders: what is queued behind boarding is carried out after they are set down (`carry` only
// drops `Load` of their own transport and leading `Ferry`).
/// Can `rider` get into the transport `host`? Land transports (APCs) take infantry only; air
/// transports take any carriable unit (vehicles cost more slots through their `cargo`).
pub fn fits(host: &crate::data::UnitDef, rider: &crate::data::UnitDef) -> bool {
    carriable(rider) && (host.is_air() || rider.is_infantry())
}

// **Loaded carriers** (requested): clicking land transport in factory's build menu opens loadout picker above
// queue (`ViewState.loadout`, `hud::loadout_options`: infantry that factory builds that fit; left-click adds,
// Shift fills, right-click removes, Queue / Shift+Queue x5, stays open to queue more, last loadout per type remembered).
// It sends `Command::ProduceLoaded { cargo }` (checked by `sim::loadout_ok`); queue holds `Job { def, cargo }`.
// `factories` builds transport, keeps it inside (`Factory.carrier`), builds each rider (`Factory.cargo` left)
// at its own price straight into it (`Hosted(carrier)`), then releases it; Stop sends it out with whoever is aboard.
// `--combattest` (`LR_TEST=apc`) "queued with N riflemen" line.
/// Can the factory `fac` turn out its land transport `host` filled with `cargo`? Every rider must be
/// something the factory builds and that fits, within the transport's capacity.
pub fn loadout_ok(defs: &Defs, fac: DefId, host: DefId, cargo: &[DefId]) -> bool {
    let (f, h) = (defs.get(fac), defs.get(host));
    let Some(tr) = &h.transport else { return false };
    if h.is_air() || h.is_structure() || !f.builds.contains(&host) || cargo.is_empty() {
        return false;
    }
    let mut used = 0i32;
    for r in cargo {
        if *r as usize >= defs.units.len() || !f.builds.contains(r) || !fits(h, defs.get(*r)) {
            return false;
        }
        used += defs.get(*r).cargo as i32;
    }
    used <= tr.capacity as i32
}

/// Can this unit type fly or drive a ferry route (`Order::Ferry`)? Mobile transports only.
pub fn ferries(d: &crate::data::UnitDef) -> bool {
    d.transport.is_some() && !d.is_structure()
}

/// Per-tick read-only view of every unit, so systems can look at other units
/// without fighting over component borrows.
/// How far below its base a unit's hit box reaches: its body height is the ground at its centre,
/// and on a slope the hull dips below that at one end.
pub const HIT_BELOW: f32 = 0.3;

#[derive(Clone, Copy, Debug)]
pub struct Cen {
    pub e: Entity,
    pub id: u32,
    pub def: DefId,
    pub owner: u8,
    pub team: u8,
    pub pos: V2,
    pub y: f32,
    pub yaw: f32,
    pub vel: V2,
    pub hp: f32,
    pub max_hp: f32,
    pub done: bool,
    pub hosted: bool,
    /// Id of the factory or transport the unit is inside (0 = none).
    pub host: u32,
    pub air: bool,
    pub structure: bool,
    pub radius: f32,
    pub height: f32,
    /// The box shots and blasts hit (`UnitDef::hit_box`): half its width and half its length
    /// (across and along `face`), its height above `y`.
    pub hit_w: f32,
    pub hit_l: f32,
    pub hit_h: f32,
    /// Half the larger of width and length: a circle around the box, for rough tests.
    pub hit_r: f32,
    /// The way the unit faces (`yaw`).
    pub face: V2,
    pub seen: u16,
    pub radar: u16,
    pub work: u32,
    pub building: u32,
    pub upgrading: bool,
    pub paused: bool,
    /// A weapon is reloading: it has fired a moment ago.
    pub firing: bool,
    /// Wreck id this unit is being revived from (0 = not a revival site, or finished).
    pub revival: u32,
    /// Sandbags, a trench: cover, not a target (`UnitDef::is_fieldwork`).
    pub fieldwork: bool,
    /// A unit waiting for a ferry: the beacon its first order (`Order::Ferry`) sends it to.
    pub ferry_wait: Option<V2>,
    /// A transport on a ferry route: the route's beacon (pickup point).
    pub beacon: Option<V2>,
    /// A mobile constructor (engineer, commander, scavenger): shot before buildings.
    pub engineer: bool,
    /// A false radar echo (`UnitDef::is_decoy`): shots and blasts pass through it.
    pub decoy: bool,
    /// A drone (`UnitDef::is_drone`): anti-air never picks it as a target (too small and fast to try).
    pub drone: bool,
    /// A mine (`UnitDef::is_mine`): no target, shots fly over it.
    pub mine: bool,
    /// A mine: the teams that have spotted it (`Known`).
    pub known: u16,
    /// How fast its course turns (`Mover.spin`, rad/s).
    pub spin: f32,
    /// Took damage recently: nobody repairs it (`Hurt`).
    pub hurt: bool,
    /// A converted building passing for a neutral one (`UnitDef::covert`): never picked as a target.
    pub covert: bool,
    /// A converted building: what it was (its size and looks).
    pub disguise: Option<DefId>,
}
impl Cen {
    /// An unfinished revival site: scavengers build it, engineers do not.
    pub fn reviving(&self) -> bool {
        self.revival != 0 && !self.done
    }
    pub fn p3(&self) -> Vec3 {
        self.pos.at(self.y)
    }
    pub fn center(&self) -> Vec3 {
        self.pos.at(self.y + self.hit_h * 0.5)
    }
    /// `p` in the hit box's frame: (across, above the base, along the facing).
    fn hit_local(&self, p: Vec3) -> Vec3 {
        let rel = V2 { x: p.x - self.pos.x, y: p.z - self.pos.y };
        Vec3::new(rel.dot(self.face.perp()), p.y - self.y, rel.dot(self.face))
    }
    /// Distance from `p` to the hit box (0 inside).
    pub fn hit_dist(&self, p: Vec3) -> f32 {
        let l = self.hit_local(p);
        let dx = (l.x.abs() - self.hit_w).max(0.0);
        let dz = (l.z.abs() - self.hit_l).max(0.0);
        let dy = if l.y < -HIT_BELOW { -HIT_BELOW - l.y } else { (l.y - self.hit_h).max(0.0) };
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
    /// Where along `a`..`b` (0..1) the segment enters the hit box, if it does.
    pub fn hit_seg(&self, a: Vec3, b: Vec3) -> Option<f32> {
        let (la, lb) = (self.hit_local(a), self.hit_local(b));
        let d = lb - la;
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for (o, d, lo, hi) in [(la.x, d.x, -self.hit_w, self.hit_w), (la.y, d.y, -HIT_BELOW, self.hit_h), (la.z, d.z, -self.hit_l, self.hit_l)] {
            if d.abs() < 1e-9 {
                if o < lo || o > hi {
                    return None;
                }
            } else {
                let (u, v) = ((lo - o) / d, (hi - o) / d);
                let (u, v) = if u < v { (u, v) } else { (v, u) };
                t0 = t0.max(u);
                t1 = t1.min(v);
                if t0 > t1 {
                    return None;
                }
            }
        }
        Some(t0)
    }
    pub fn known_to(&self, team: u8) -> bool {
        (self.seen | self.radar) & (1 << team) != 0
    }
}

#[derive(Resource, Default)]
pub struct Census {
    pub list: Vec<Cen>,
    /// Only looked up, never iterated: the faster (not keyed) hasher changes nothing.
    pub index: bevy::platform::collections::HashMap<u32, usize>,
    grid: bevy::platform::collections::HashMap<(i32, i32), Vec<u32>>,
    /// (host id, index in `list`) of every unit inside another, sorted (`finish`): `riders`.
    inside: Vec<(u32, u32)>,
}

const GRID: f32 = 16.0;

impl Census {
    pub fn clear(&mut self) {
        self.list.clear();
        self.index.clear();
        self.inside.clear();
        // The cells keep their buffers from tick to tick (clearing them in any order is the same).
        for v in self.grid.values_mut() {
            v.clear();
        }
    }
    /// After the last `push`: indexes who is inside whom (hosts do not change during a tick).
    pub fn finish(&mut self) {
        self.inside.clear();
        self.inside.extend(self.list.iter().enumerate().filter(|(_, c)| c.host != 0).map(|(i, c)| (c.host, i as u32)));
        self.inside.sort_unstable();
    }
    /// The units inside `host` (a transport, garrison or trench holder), in id order: the same as
    /// walking `list` for `host == id`, without walking it. Nothing for 0.
    pub fn riders(&self, host: u32) -> impl Iterator<Item = &Cen> {
        let from = self.inside.partition_point(|r| r.0 < host);
        self.inside[from..].iter().take_while(move |r| r.0 == host && host != 0).map(|r| &self.list[r.1 as usize])
    }
    pub fn push(&mut self, c: Cen) {
        let i = self.list.len();
        self.index.insert(c.id, i);
        self.grid.entry(((c.pos.x / GRID) as i32, (c.pos.y / GRID) as i32)).or_default().push(i as u32);
        self.list.push(c);
    }
    /// Index in `list` of an entry `near` handed out (saves a lookup by id).
    fn slot(&self, c: &Cen) -> usize {
        (c as *const Cen as usize - self.list.as_ptr() as usize) / std::mem::size_of::<Cen>()
    }
    pub fn get(&self, id: u32) -> Option<&Cen> {
        if id == 0 {
            return None;
        }
        self.index.get(&id).map(|i| &self.list[*i])
    }
    /// Calls `f` for every unit whose centre is within `r` of `p` (2D).
    pub fn near(&self, p: V2, r: f32, mut f: impl FnMut(&Cen)) {
        if r > 80.0 {
            let r2 = r * r;
            for c in &self.list {
                if (c.pos - p).len2() <= r2 {
                    f(c);
                }
            }
            return;
        }
        let (x0, x1) = (((p.x - r) / GRID) as i32, ((p.x + r) / GRID) as i32);
        let (y0, y1) = (((p.y - r) / GRID) as i32, ((p.y + r) / GRID) as i32);
        let r2 = r * r;
        for gy in y0..=y1 {
            for gx in x0..=x1 {
                if let Some(v) = self.grid.get(&(gx, gy)) {
                    for i in v {
                        let c = &self.list[*i as usize];
                        if (c.pos - p).len2() <= r2 {
                            f(c);
                        }
                    }
                }
            }
        }
    }
    pub fn valid_target(&self, c: &Cen, team: u8, land: bool, air: bool) -> bool {
        c.hp > 0.0 && !c.hosted && !c.fieldwork && !c.mine && !c.covert && hostile(team, c.team) && c.known_to(team) && if c.air { air && !c.drone } else { land }
    }
    // **Engineers before buildings**: while enemy engineer (any mobile builder: engineers, commander, scavengers;
    // `Cen::engineer`) is in weapon's reach, enemy buildings rank below every other enemy (`Census::pick_enemy`,
    // `Lane::pick`, bomber's line-up choice), and gun on building drops it every 5 ticks for one. A weapon's
    // `prefer` class still comes first, attack order still wins, and building in clear still beats engineer
    // with no line of fire. `--combattest` "Engineers first" line.
    /// Like `nearest_enemy`, but an enemy for which `preferred` holds beats any other, however far,
    /// and while an engineer is among the candidates, every other enemy beats a building.
    pub fn pick_enemy(&self, pos: V2, team: u8, range: f32, min_range: f32, land: bool, air: bool, preferred: impl Fn(&Cen) -> bool) -> Option<&Cen> {
        let mut list: Vec<(bool, bool, f32, u32, usize)> = vec![];
        let m2 = min_range * min_range;
        self.near(pos, range, |c| {
            let d2 = (c.pos - pos).len2();
            if d2 >= m2 && self.valid_target(c, team, land, air) {
                list.push((!preferred(c), c.structure, d2, c.id, self.slot(c)));
            }
        });
        let eng = list.iter().any(|e| self.list[e.4].engineer);
        list.iter()
            .min_by(|a, b| a.0.cmp(&b.0).then((eng && a.1).cmp(&(eng && b.1))).then(a.2.total_cmp(&b.2)).then(a.3.cmp(&b.3)))
            .map(|e| &self.list[e.4])
    }
    /// An enemy engineer the weapon could take instead of a building.
    pub fn engineer_near(&self, pos: V2, team: u8, range: f32, min_range: f32, land: bool, air: bool) -> bool {
        let m2 = min_range * min_range;
        let mut found = false;
        self.near(pos, range, |c| {
            found = found || (c.engineer && (c.pos - pos).len2() >= m2 && self.valid_target(c, team, land, air));
        });
        found
    }
    pub fn nearest_enemy(&self, pos: V2, team: u8, range: f32, min_range: f32, land: bool, air: bool) -> Option<&Cen> {
        let mut best: Option<(f32, usize)> = None;
        let m2 = min_range * min_range;
        self.near(pos, range, |c| {
            let d2 = (c.pos - pos).len2();
            if d2 >= m2 && best.map_or(true, |b| d2 < b.0) && self.valid_target(c, team, land, air) {
                best = Some((d2, self.slot(c)));
            }
        });
        best.map(|b| &self.list[b.1])
    }
}

/// Wrecks and landed debris at the start of the tick, for reclaim orders:
/// (id, position, mass, def, piece size; 0 = a whole wreck, tick from which it may be revived, mound piece).
#[derive(Resource, Default)]
pub struct WreckList(pub Vec<(u32, V2, f32, DefId, f32, u32, bool)>, WreckGrid);

pub type WreckRow = (u32, V2, f32, DefId, f32, u32, bool);

/// Lookup grid over `WreckList` (cells of `WRECK_CELL`, indices ascending); lookup only, never iterated.
#[derive(Default)]
struct WreckGrid(bevy::platform::collections::HashMap<(i32, i32), Vec<u32>>);

const WRECK_CELL: f32 = 16.0;

impl WreckList {
    /// Sort by id and rebuild the grid (call after filling `.0`).
    pub fn finish(&mut self) {
        self.0.sort_by_key(|w| w.0);
        // The cells keep their buffers from tick to tick (rebuilt every tick: re-allocating them showed).
        for v in self.1 .0.values_mut() {
            v.clear();
        }
        for (i, w) in self.0.iter().enumerate() {
            let k = ((w.1.x / WRECK_CELL).floor() as i32, (w.1.y / WRECK_CELL).floor() as i32);
            self.1 .0.entry(k).or_default().push(i as u32);
        }
    }

    /// The wreck with this id (list is sorted by id).
    pub fn get(&self, id: u32) -> Option<&WreckRow> {
        let i = self.0.partition_point(|w| w.0 < id);
        self.0.get(i).filter(|w| w.0 == id)
    }

    /// Wrecks whose position lies in the box, in id order, same as walking the whole list.
    pub fn near_box(&self, x0: f32, x1: f32, z0: f32, z1: f32, mut f: impl FnMut(&WreckRow)) {
        let (cx0, cx1) = ((x0 / WRECK_CELL).floor() as i32, (x1 / WRECK_CELL).floor() as i32);
        let (cz0, cz1) = ((z0 / WRECK_CELL).floor() as i32, (z1 / WRECK_CELL).floor() as i32);
        let mut idx: Vec<u32> = vec![];
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                if let Some(v) = self.1 .0.get(&(cx, cz)) {
                    idx.extend_from_slice(v);
                }
            }
        }
        idx.sort_unstable();
        for i in idx {
            f(&self.0[i as usize]);
        }
    }

    pub fn near(&self, c: V2, r: f32, f: impl FnMut(&WreckRow)) {
        self.near_box(c.x - r, c.x + r, c.y - r, c.y + r, f);
    }
}

/// A whole wreck that may be revived at `tick` (not debris, not cooling down after a revival).
pub fn revivable(w: &(u32, V2, f32, DefId, f32, u32, bool), tick: u32) -> bool {
    w.4 <= 0.0 && !w.6 && tick >= w.5
}

/// Effects on other entities are queued and applied by dedicated systems.
#[derive(Resource, Default)]
pub struct Effects {
    pub damage: Vec<Hit>,
    /// (wreck id, amount, player)
    pub reclaim: Vec<(u32, f32, u8)>,
    /// Sites created this tick: (def, position).
    pub sites: Vec<(DefId, V2, u32)>,
    /// Capture work done this tick: (target id, build power x time, player).
    pub capture: Vec<(u32, f32, u8)>,
    /// Infantry capturing this tick (`Game.infantry_capture`): (target id, player), one per man.
    pub seize: Vec<(u32, u8)>,
    /// Infantry digging in this tick (`Order::DigIn`): trench site id, one entry per man.
    pub dig: Vec<u32>,
    /// Wrecks turned back into units this tick: (wreck id, new unit id).
    pub revived: Vec<(u32, u32)>,
    /// Reclaim work on live buildings this tick: (unit id, mass, player).
    pub reclaim_unit: Vec<(u32, f32, u8)>,
    /// Buildings reclaimed down to nothing this tick: they leave no wreck.
    pub reclaimed: Vec<u32>,
    /// Shell holes to dig this tick: (centre, radius, depth).
    pub craters: Vec<(V2, f32, f32)>,
    /// Rubble heaps to leave this tick (a ruin's final collapse, `rules.mound`): centre, radius, height.
    pub mounds: Vec<(V2, f32, f32)>,
    /// Terraforming work this tick: (centre, radius, wanted height, volume, player).
    pub terraform: Vec<(V2, f32, f32, f32, u8)>,
    /// Units taken aboard a transport this tick: (unit, transport).
    pub loaded: Vec<(u32, u32)>,
    /// Infantry at the door of an enemy-held building this tick, fighting for it: (unit, building).
    pub assault: Vec<(u32, u32)>,
    /// Buildings being stormed this tick (their defenders do not fire out).
    pub stormed: Vec<u32>,
    /// Reclaim work on trees and rocks this tick: (feature id, mass-equivalent amount, player).
    pub reclaim_feature: Vec<(u32, f32, u8)>,
    /// Buildings to convert this tick: (building id, def to turn it into, player).
    pub convert: Vec<(u32, DefId, u8)>,
}

// ---------------------------------------------------------------------------- trees and rocks

/// Ids of map features (trees, rocks) start here: feature `i` of the map is `FEATURE_ID0 + i`.
/// Unit and wreck ids count up from 1 and never get this far.
pub const FEATURE_ID0: u32 = 0xF000_0000;

pub fn is_feature(id: u32) -> bool {
    id >= FEATURE_ID0
}

/// One tree or rock of the map.
#[derive(Clone, Copy, Debug)]
pub struct FeatureState {
    /// Index into `rules.features`; `u16::MAX` for a type this data set does not know.
    pub def: u16,
    pub pos: V2,
    /// Share of its value still there (1 = untouched, 0 = gone).
    pub left: f32,
    /// Height above the ground: it blocks sight up to there.
    pub height: f32,
    /// Footprint radius on the ground.
    pub radius: f32,
    /// Hit points when untouched; damage takes `left` down by its share of them.
    pub hp: f32,
    /// Map cell it stands in.
    pub cell: u32,
    /// 0 standing; a felled tree or shattered rock (rubble): 1 + the direction it lies towards in 255 steps of a turn (`fall_yaw`).
    pub fall: u8,
    /// Height while standing (`height` drops to `FALLEN_HEIGHT` when it falls).
    pub tall: f32,
}

/// Height a felled tree or a rock's rubble still blocks sight to and gives cover up to: below what infantry hide behind.
pub const FALLEN_HEIGHT: f32 = 0.45;
/// Share of its value a tree keeps when a blast throws it down (it lies there as a log).
pub const FALLEN_KEEP: f32 = 0.35;

/// The direction (yaw, radians) a felled tree lies towards.
pub fn fall_yaw(fall: u8) -> f32 {
    (fall.max(1) - 1) as f32 / 255.0 * std::f32::consts::TAU
}

/// What blocks sight besides the terrain (radar passes all of it): standing trees and rocks plus
/// wrecks (a wreck blocks up to the height of its collapsed model), each switched by
/// `sight_blocked_by_reclaimables`, and finished buildings (`sight_blocked_by_buildings`): every
/// cell of the footprint up to the building's height. `buildings`: (id, type, position) of the
/// finished, standing structures, in id order. Sandbags and trenches do not block.
pub fn sight_block<'a>(features: &'a Features, wrecks: &WreckList, mounds: &[(V2, f32, f32)], buildings: impl Iterator<Item = (u32, DefId, V2)>, defs: &Defs, map: &MapData) -> crate::map::SightBlock<'a> {
    use std::borrow::Cow;
    let mut h: Cow<'a, [f32]> = Cow::Borrowed(&[]);
    // A bound of `h` per `TOP_BLOCK` block (`SightBlock::tall`): raised with every cell set below.
    let mut tall = vec![0.0f32; map.top_len()];
    if defs.rules.sight_blocked_by_reclaimables && features.sight.len() == map.cells() {
        h = Cow::Borrowed(&features.sight[..]);
        if features.sight_tall.len() == tall.len() {
            tall.copy_from_slice(&features.sight_tall);
        } else {
            tall.clear();
        }
        if !wrecks.0.is_empty() || !mounds.is_empty() {
            let mut v = features.sight.clone();
            for w in &wrecks.0 {
                // Small pieces of debris do not block sight; nor do mound pieces (their mound does).
                if w.6 || (w.4 > 0.0 && w.4 < defs.rules.debris.sight_size) {
                    continue;
                }
                let wh = Wreck::shape(defs, w.3, w.4).1;
                let (cx, cy) = map.cell_of(w.1);
                if map.inside(cx, cy) {
                    let c = map.idx(cx, cy);
                    v[c] = v[c].max(wh);
                    if let Some(t) = tall.get_mut(map.top_index(cx as usize, cy as usize)) {
                        *t = t.max(wh);
                    }
                }
            }
            // A rubble mound is an object too: every cell under it blocks sight at the mound's height there.
            for &(c, r, mh) in mounds {
                let (x0, y0) = map.cell_of(v2(c.x - r, c.y - r));
                let (x1, y1) = map.cell_of(v2(c.x + r, c.y + r));
                for cy in y0..=y1 {
                    for cx in x0..=x1 {
                        if !map.inside(cx, cy) {
                            continue;
                        }
                        let p = v2((cx as f32 + 0.5) * CELL, (cy as f32 + 0.5) * CELL);
                        let k = map.idx(cx, cy);
                        let mh = mound_add(r, mh, p.dist(c));
                        v[k] = v[k].max(mh);
                        if let Some(t) = tall.get_mut(map.top_index(cx as usize, cy as usize)) {
                            *t = t.max(mh);
                        }
                    }
                }
            }
            h = Cow::Owned(v);
        }
    }
    let mut id = vec![];
    if defs.rules.sight_blocked_by_buildings {
        for (uid, def, pos) in buildings {
            let d = defs.get(def);
            if d.footprint <= 0 || d.is_fieldwork() || d.height() <= 0.0 {
                continue;
            }
            if id.is_empty() {
                id = vec![0u32; map.cells()];
                if h.is_empty() {
                    h = Cow::Owned(vec![0.0; map.cells()]);
                }
            }
            let hv = h.to_mut();
            let (x0, y0) = foot_origin(pos, d.footprint);
            for y in y0..y0 + d.footprint {
                for x in x0..x0 + d.footprint {
                    if map.inside(x, y) {
                        let c = map.idx(x, y);
                        hv[c] = hv[c].max(d.height());
                        id[c] = uid;
                        if let Some(t) = tall.get_mut(map.top_index(x as usize, y as usize)) {
                            *t = t.max(d.height());
                        }
                    }
                }
            }
        }
    }
    crate::map::SightBlock { h, id, tall }
}

/// Size of a cell of the features' spatial grid, in world units.
const FEATURE_GRID: f32 = 16.0;

// **Trees and rocks** (map "features"): types in `rules.json: features` (class tree/rock, shape, mass,
// energy, size, weight); map holds `feature_kinds` + `features` (saved as one line each, "kind x z yaw
// scale"). Random lobby maps, `--generate` and editor's Scatter call `MapData::scatter_features`
// (symmetric, keeps bases/deposits/water clear). In sim, `sim::Features` keeps share left of each
// one (snapshot field `features` is diff against map); feature `i` has id `FEATURE_ID0 + i`, so
// `Reclaim(id)` and `ReclaimArea` take them (engineers and scavengers). A new building site
// flattens what stands on its footprint. They never block movement or shots. Reclaim work =
// mass + energy / `reclaim_energy_factor`. Idle AI engineers reclaim nearby rocks/trees when low.
/// The map's reclaimable trees and rocks. The map lists them; this keeps what reclaiming and
/// building took of them as the difference to the map (`changed`), which is what a snapshot holds.
#[derive(Resource, Default)]
pub struct Features {
    pub list: Vec<FeatureState>,
    /// Touched features: index -> share left.
    pub changed: BTreeMap<u32, f32>,
    /// Felled trees: index -> `FeatureState::fall`.
    pub fallen: BTreeMap<u32, u8>,
    /// Counts up whenever a feature disappears or comes back (the view redraws then).
    pub version: u64,
    /// Per map cell: height of the tallest standing feature (blocks sight, see `sight_block`).
    pub sight: Vec<f32>,
    /// Per `map::TOP_BLOCK` block: the tallest of `sight` at the start. Features only fall or go,
    /// and one coming back is as tall as before, so `sight` never exceeds it (`SightBlock::tall`).
    sight_tall: Vec<f32>,
    grid: Vec<Vec<u32>>,
    /// Grid cells across and deep.
    gn: usize,
    gny: usize,
}

impl Features {
    pub fn new(map: &MapData, defs: &Defs) -> Features {
        let kinds: Vec<u16> = map.feature_kinds.iter().map(|k| defs.feature_id(k).unwrap_or(u16::MAX)).collect();
        let gn = (map.world_x() / FEATURE_GRID).ceil().max(1.0) as usize;
        let gny = (map.world_z() / FEATURE_GRID).ceil().max(1.0) as usize;
        let mut f = Features { gn, gny, grid: vec![vec![]; gn * gny], sight: vec![0.0; map.cells()], ..default() };
        let (last, last_y) = (map.nx.saturating_sub(1) as i32, map.ny.saturating_sub(1) as i32);
        for (i, m) in map.features.iter().enumerate() {
            let def = kinds.get(m.kind as usize).copied().unwrap_or(u16::MAX);
            let fd = defs.rules.features.get(def as usize);
            let height = fd.map_or(0.0, |d| d.height() * m.scale);
            let radius = fd.map_or(0.0, |d| d.radius() * m.scale);
            let hp = fd.map_or(1.0, |d| (d.max_hp() * m.scale).max(1.0));
            let (cx, cy) = map.cell_of(m.pos);
            let cell = (cy.clamp(0, last_y) as usize * map.nx + cx.clamp(0, last) as usize) as u32;
            f.list.push(FeatureState { def, pos: m.pos, left: if def == u16::MAX { 0.0 } else { 1.0 }, height, radius, hp, cell, fall: 0, tall: height });
            let c = f.cell(m.pos);
            f.grid[c].push(i as u32);
            if def != u16::MAX {
                if let Some(s) = f.sight.get_mut(cell as usize) {
                    *s = s.max(height);
                }
            }
        }
        f.sight_tall = vec![0.0; map.top_len()];
        for cy in 0..map.ny {
            for cx in 0..map.nx {
                let t = &mut f.sight_tall[map.top_index(cx, cy)];
                *t = t.max(f.sight[cy * map.nx + cx]);
            }
        }
        f
    }
    /// Recomputes the sight blocker of one map cell from the features standing in it.
    fn resight(&mut self, cell: u32, pos: V2) {
        let mut h = 0.0f32;
        for &i in &self.grid[self.cell(pos)] {
            let s = &self.list[i as usize];
            if s.cell == cell && s.left > 0.0 {
                h = h.max(s.height);
            }
        }
        if let Some(v) = self.sight.get_mut(cell as usize) {
            *v = h;
        }
    }
    fn cell(&self, p: V2) -> usize {
        let x = ((p.x / FEATURE_GRID).floor().max(0.0) as usize).min(self.gn - 1);
        let y = ((p.y / FEATURE_GRID).floor().max(0.0) as usize).min(self.gny - 1);
        y * self.gn + x
    }
    pub fn alive(&self, idx: usize) -> bool {
        self.list.get(idx).map_or(false, |f| f.left > 0.0)
    }
    /// A standing feature by id.
    pub fn get(&self, id: u32) -> Option<&FeatureState> {
        if !is_feature(id) {
            return None;
        }
        self.list.get((id - FEATURE_ID0) as usize).filter(|f| f.left > 0.0)
    }
    pub fn set_left(&mut self, idx: usize, left: f32) {
        let Some(f) = self.list.get_mut(idx) else { return };
        if f.def == u16::MAX {
            return;
        }
        let left = if left <= 1e-4 { 0.0 } else { left.min(1.0) };
        let flip = (f.left > 0.0) != (left > 0.0);
        f.left = left;
        let (cell, pos) = (f.cell, f.pos);
        if flip {
            self.version += 1;
            self.resight(cell, pos);
        }
        if left >= 1.0 {
            self.changed.remove(&(idx as u32));
        } else {
            self.changed.insert(idx as u32, left);
        }
    }
    // **Felling** (`rules.tree_fall`, 0.25): one hit (blast, or shot through it soaking that much) doing that share of a
    // tree's (not bush's) or rock's `hp` (`rules.json: features`, times map scale) calls `Features::fell`:
    // `FeatureState.fall` (1 + direction in 255 steps, `sim::fall_yaw`; snapshot field `fallen`) and height drops to
    // `FALLEN_HEIGHT`; it keeps its value. View: `flora::ruin` / `fallen_pose` (charred log along fall, rocks rubble heap),
    // `flora::launch` / `fly` (tree flies and topples, rock splinters), only for falls seen happening.
    /// Throws a standing tree down towards `dir` (from where the blast came), or shatters a rock into
    /// rubble thrown that way; it keeps `left` of
    /// its value, at least `FALLEN_KEEP`.
    pub fn fell(&mut self, idx: usize, dir: V2, left: f32) {
        let Some(f) = self.list.get(idx) else { return };
        if f.def == u16::MAX || f.left <= 0.0 || f.fall != 0 {
            return;
        }
        let a = crate::map::fm::atan2(dir.y, dir.x).rem_euclid(std::f32::consts::TAU);
        let fall = 1 + ((a / std::f32::consts::TAU * 255.0).round() as u32 % 255) as u8;
        self.set_fall(idx, fall);
        self.set_left(idx, left.max(FALLEN_KEEP).min(1.0));
    }
    fn set_fall(&mut self, idx: usize, fall: u8) {
        let Some(f) = self.list.get_mut(idx) else { return };
        if f.fall == fall {
            return;
        }
        f.fall = fall;
        f.height = if fall == 0 { f.tall } else { f.tall.min(FALLEN_HEIGHT) };
        let (cell, pos) = (f.cell, f.pos);
        self.version += 1;
        self.resight(cell, pos);
        if fall == 0 {
            self.fallen.remove(&(idx as u32));
        } else {
            self.fallen.insert(idx as u32, fall);
        }
    }
    /// Felled trees in index order, for a snapshot.
    pub fn save_fallen(&self) -> Vec<(u32, u8)> {
        self.fallen.iter().map(|(k, v)| (*k, *v)).collect()
    }
    /// Makes the felled trees match a saved list.
    pub fn load_fallen(&mut self, to: &[(u32, u8)]) {
        let stale: Vec<u32> = self.fallen.keys().copied().filter(|k| to.binary_search_by_key(k, |e| e.0).is_err()).collect();
        for k in stale {
            self.set_fall(k as usize, 0);
        }
        for (k, v) in to {
            self.set_fall(*k as usize, *v);
        }
    }
    /// Calls `f(index, feature)` for every standing feature within `r` of `p`, in index order
    /// per grid cell and cells in a fixed order (deterministic).
    pub fn near(&self, p: V2, r: f32, mut f: impl FnMut(usize, &FeatureState)) {
        if self.gn == 0 {
            return;
        }
        let g = FEATURE_GRID;
        let (x0, x1) = (((p.x - r) / g).floor().max(0.0) as usize, (((p.x + r) / g).floor().max(0.0) as usize).min(self.gn - 1));
        let (y0, y1) = (((p.y - r) / g).floor().max(0.0) as usize, (((p.y + r) / g).floor().max(0.0) as usize).min(self.gny - 1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                for &i in &self.grid[y * self.gn + x] {
                    let s = &self.list[i as usize];
                    if s.left > 0.0 && s.pos.dist(p) <= r {
                        f(i as usize, s);
                    }
                }
            }
        }
    }
    /// The standing feature inside the circle that is nearest to `from`: (id, position).
    pub fn nearest(&self, c: V2, radius: f32, from: V2) -> Option<(u32, V2)> {
        let mut best: Option<(f32, usize)> = None;
        self.near(c, radius, |i, s| {
            let d = s.pos.dist(from);
            if best.map_or(true, |b| d < b.0 || (d == b.0 && i < b.1)) {
                best = Some((d, i));
            }
        });
        best.map(|b| (FEATURE_ID0 + b.1 as u32, self.list[b.1].pos))
    }
    /// Removes what stands inside a square of `foot` cells around `pos` (a building goes up there).
    pub fn clear_square(&mut self, pos: V2, foot: i32) {
        let half = foot as f32 * CELL * 0.5 + 0.3;
        let mut hit = vec![];
        self.near(pos, half * 1.5, |i, s| {
            if (s.pos.x - pos.x).abs() <= half && (s.pos.y - pos.y).abs() <= half {
                hit.push(i);
            }
        });
        for i in hit {
            self.set_left(i, 0.0);
        }
    }
    /// The touched features in index order, for a snapshot.
    pub fn save(&self) -> Vec<(u32, f32)> {
        self.changed.iter().map(|(k, v)| (*k, *v)).collect()
    }
    /// Makes the features match a saved list.
    pub fn load(&mut self, to: &[(u32, f32)]) {
        let stale: Vec<u32> = self.changed.keys().copied().filter(|k| to.binary_search_by_key(k, |e| e.0).is_err()).collect();
        for k in stale {
            self.set_left(k as usize, 1.0);
        }
        for (k, v) in to {
            self.set_left(*k as usize, *v);
        }
    }
}

// ---------------------------------------------------------------------------- changing terrain

/// The terrain as changed during the game (shell craters, terraforming), kept as the difference
/// to the map everybody started with. `MapData::heights` always holds the current heights; this
/// resource remembers which vertices differ so a state can be saved, restored and hashed cheaply.
#[derive(Resource, Default)]
pub struct Ground {
    /// Heights of the map as it was loaded.
    pub base: Vec<f32>,
    /// Changed vertices: index into `MapData::heights` -> current height.
    pub changed: BTreeMap<u32, f32>,
    /// Order-independent fingerprint of `changed`.
    pub hash: u64,
    /// World positions whose terrain changed since the view last looked (drained by the view).
    pub touched: Vec<V2>,
    /// Too many changes to list (or nobody is looking): the view redraws all of the terrain.
    pub touched_all: bool,
    saved: Option<(u64, Arc<Vec<(u32, f32)>>)>,
    /// The highest the ground has been in each block of `map::TOP_BLOCK` x `TOP_BLOCK` cells (`MapData::top_grid`).
    /// It only ever rises (a crater does not lower it), so it is never below the ground: `MapData::los_top`
    /// skips the height samples of a ray that passes above it. Derived from the heights, not part of the state.
    pub top: Vec<f32>,
}

fn ground_mix(idx: u32, h: f32) -> u64 {
    let mut x = (idx as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15) ^ (h.to_bits() as u64).wrapping_mul(0xC2B2AE3D27D4EB4F);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^ (x >> 32)
}

impl Ground {
    pub fn new(map: &MapData) -> Ground {
        Ground { base: map.heights.clone(), top: map.top_grid(), ..default() }
    }

    /// Sets one vertex and keeps the passability of the cells around it up to date.
    pub fn set(&mut self, map: &mut MapData, idx: usize, h: f32) {
        if idx >= map.heights.len() || map.heights[idx] == h {
            return;
        }
        let key = idx as u32;
        if let Some(old) = self.changed.get(&key) {
            self.hash ^= ground_mix(key, *old);
        }
        if self.base.get(idx).copied() == Some(h) {
            self.changed.remove(&key);
        } else {
            self.changed.insert(key, h);
            self.hash ^= ground_mix(key, h);
        }
        map.heights[idx] = h;
        let (x, y) = (idx % map.vx(), idx / map.vx());
        map.raise_top(&mut self.top, x, y, h);
        map.reblock_around(x, y);
        let p = v2(x as f32 * CELL, y as f32 * CELL);
        if self.touched.len() >= 2048 {
            self.touched.clear();
            self.touched_all = true;
        }
        if !self.touched_all && self.touched.last().map_or(true, |l| l.dist(p) > 6.0) {
            self.touched.push(p);
        }
    }

    /// The changed vertices in index order, for a snapshot. Shared until the terrain changes again.
    pub fn save(&mut self) -> Arc<Vec<(u32, f32)>> {
        match &self.saved {
            Some((h, v)) if *h == self.hash && v.len() == self.changed.len() => v.clone(),
            _ => {
                let v = Arc::new(self.changed.iter().map(|(k, h)| (*k, *h)).collect::<Vec<_>>());
                self.saved = Some((self.hash, v.clone()));
                v
            }
        }
    }

    /// Makes the terrain match a saved list of changed vertices.
    pub fn load(&mut self, map: &mut MapData, to: &Arc<Vec<(u32, f32)>>) {
        if let Some((h, v)) = &self.saved {
            if *h == self.hash && Arc::ptr_eq(v, to) {
                return;
            }
        }
        // Vertices changed here but not in the saved state go back to the original map.
        let stale: Vec<u32> = self.changed.keys().copied().filter(|k| to.binary_search_by_key(k, |e| e.0).is_err()).collect();
        for k in stale {
            let h = self.base[k as usize];
            self.set(map, k as usize, h);
        }
        for (k, h) in to.iter() {
            self.set(map, *k as usize, *h);
        }
        self.saved = Some((self.hash, to.clone()));
    }
}

/// True for vertices that must keep their height: the map border (it joins the land beyond the
/// map) and the corners of cells a building stands on.
fn ground_locked(map: &MapData, occ: &[u8], x: usize, y: usize) -> bool {
    let n = map.nx;
    if x == 0 || y == 0 || x >= n || y >= map.ny {
        return true;
    }
    for (cx, cy) in [(x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y)] {
        if occ.get(cy * n + cx).copied() == Some(2) {
            return true;
        }
    }
    false
}

/// The vertices inside a circle, as (index, distance from the centre), in index order.
fn ground_circle(map: &MapData, occ: &[u8], pos: V2, radius: f32) -> Vec<(usize, f32)> {
    let (n, ny) = (map.nx as i32, map.ny as i32);
    let (x0, x1) = (((pos.x - radius) / CELL).floor() as i32, ((pos.x + radius) / CELL).ceil() as i32);
    let (y0, y1) = (((pos.y - radius) / CELL).floor() as i32, ((pos.y + radius) / CELL).ceil() as i32);
    let mut out = vec![];
    for y in y0.max(0)..=y1.min(ny) {
        for x in x0.max(0)..=x1.min(n) {
            let d = v2(x as f32 * CELL, y as f32 * CELL).dist(pos);
            if d <= radius && !ground_locked(map, occ, x as usize, y as usize) {
                out.push((y as usize * map.vx() + x as usize, d));
            }
        }
    }
    out
}

// **Terrain**: ground hits of `crater_min_damage` or more dig craters; `Order::Terraform {pos, radius, height}`
// moves circle towards `height` for energy. Vertices under buildings and on map border are locked.
// Craters are limited so they never block cell or dig below water (`sim::dig_crater`), which keeps
// pathfinding and AI out of trouble. Terraforming may build walls and pits.
/// Digs a bowl-shaped hole, never deeper than `max_depth` below the original ground.
///
/// Craters dent the ground but never close it to traffic: a vertex is not lowered further than
/// `CRATER_STEP` below its highest neighbour (the passability limit is 1.7 across a cell, see
/// `MapData::cell_blocked`), and dry land is not dug down to the water. Heavy shelling therefore
/// makes holes wider rather than steeper.
pub fn dig_crater(map: &mut MapData, ground: &mut Ground, occ: &[u8], pos: V2, radius: f32, depth: f32, max_depth: f32) {
    const CRATER_STEP: f32 = 1.4;
    // At least one vertex has to lie inside, whatever the size of the blast.
    let radius = radius.max(CELL * 1.3);
    let side = map.vx();
    for (i, d) in ground_circle(map, occ, pos, radius) {
        let t = d / radius;
        let k = (1.0 - t * t) * (1.0 - t * t);
        let h = map.heights[i];
        let mut floor = ground.base[i] - max_depth;
        // Locked vertices are never inside the circle, so all eight neighbours exist.
        let (x, y) = (i % side, i / side);
        let water = map.water_vertex(x, y);
        if ground.base[i] > water + 0.1 {
            floor = floor.max(water + 0.1);
        }
        for (nx, ny) in [(x - 1, y - 1), (x, y - 1), (x + 1, y - 1), (x - 1, y), (x + 1, y), (x - 1, y + 1), (x, y + 1), (x + 1, y + 1)] {
            floor = floor.max(map.heights[ny * side + nx] - CRATER_STEP);
        }
        let new = (h - depth * k).max(floor).min(h);
        ground.set(map, i, new);
    }
}

// **Rubble mounds** (`rules.mound`, `systems::ruins`): the last collapse of a building's ruin leaves a heap in
// `Game.mounds` (centre, radius, height). It is not terrain: the ground stays as it was, the heap pieces sit on
// top of it, and `sight_block` treats the heap as an object that blocks sight like trees and wrecks do.
/// Height one mound (radius, full height at the centre) adds at distance `d` from its centre (0 past it).
pub fn mound_add(radius: f32, height: f32, d: f32) -> f32 {
    if radius <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let t = (d / radius).min(1.0);
    height * (1.0 - t * t) * (1.0 - t * t)
}

/// Digs a trench piece: the four corners of the cell at `pos` go down to `depth` below the
/// original ground (never up, so shell holes stay). Like craters it keeps every cell passable,
/// stays above the water and leaves the corners of other buildings' cells alone.
pub fn dig_trench(map: &mut MapData, ground: &mut Ground, occ: &[u8], pos: V2, depth: f32) {
    const STEP: f32 = 1.4;
    let side = map.vx();
    let (cx, cy) = map.cell_of(pos);
    if !map.inside(cx, cy) {
        return;
    }
    for (x, y) in [(cx, cy), (cx + 1, cy), (cx, cy + 1), (cx + 1, cy + 1)] {
        let (x, y) = (x as usize, y as usize);
        if ground_locked(map, occ, x, y) {
            continue;
        }
        let i = y * side + x;
        let h = map.heights[i];
        let mut floor = ground.base[i] - depth;
        let water = map.water_vertex(x, y);
        if ground.base[i] > water + 0.1 {
            floor = floor.max(water + 0.1);
        }
        for (nx, ny) in [(x - 1, y - 1), (x, y - 1), (x + 1, y - 1), (x - 1, y), (x + 1, y), (x - 1, y + 1), (x, y + 1), (x + 1, y + 1)] {
            floor = floor.max(map.heights[ny * side + nx] - STEP);
        }
        if floor < h {
            ground.set(map, i, floor);
        }
    }
}

/// Where a terraforming order wants each vertex of its circle: (index, wanted height).
/// Heights stay within `limit` of the original ground.
pub fn terraform_targets(map: &MapData, ground: &Ground, occ: &[u8], pos: V2, radius: f32, height: f32, limit: f32) -> Vec<(usize, f32)> {
    ground_circle(map, occ, pos, radius.max(CELL * 0.8)).into_iter().map(|(i, _)| (i, height.clamp(ground.base[i] - limit, ground.base[i] + limit))).collect()
}

/// Height difference still to be moved by a terraforming order (sum over its vertices).
pub fn terraform_left(map: &MapData, ground: &Ground, occ: &[u8], pos: V2, radius: f32, height: f32, limit: f32) -> f32 {
    terraform_targets(map, ground, occ, pos, radius, height, limit).iter().map(|(i, t)| (t - map.heights[*i]).abs()).sum()
}

/// Switches a freshly set up game to control points mode; every team starts with `start` points.
pub fn enable_control_points(world: &mut World, start: f32) {
    let start = start.max(1.0);
    let spots = world.resource::<MapData>().control_points();
    let mut game = world.resource_mut::<Game>();
    game.mode = MODE_POINTS;
    game.points = spots.into_iter().map(|pos| ControlPoint { pos, owner: NOBODY, by: NOBODY, progress: 0.0 }).collect();
    game.scores = vec![start; 16];
    game.cp_start = start;
}

#[derive(Resource)]
pub struct SimRng(pub Rng);

// ---------------------------------------------------------------------------- parallel work

/// Maps `items` to results on Bevy's compute threads, results in the order of `items`.
/// `min_chunk`: fewest items worth handing to a thread (about 1 for work of a millisecond, like a
/// path search; tens for small per-unit work, which otherwise costs more to share out than to do).
///
/// Only for work where each result depends on its own item and on shared data nobody writes
/// meanwhile (no `SimRng`, id allocation, budgets or queued effects inside `f`): then the outcome is
/// bit for bit the one a plain loop gives, on any number of threads, and the simulation stays
/// deterministic. Apply the results in a sequential loop afterwards. Short lists run inline.
pub fn par_map<T: Sync, R: Send + 'static>(items: &[T], min_chunk: usize, f: impl Fn(&T) -> R + Send + Sync) -> Vec<R> {
    let min_chunk = min_chunk.max(1);
    let pool = compute_pool();
    if items.len() < min_chunk * 2 || pool.thread_num() < 2 {
        return items.iter().map(f).collect();
    }
    // A few chunks per thread, so that a chunk of expensive items does not hold up the rest.
    let chunk = (items.len() / (pool.thread_num() * 4)).max(min_chunk);
    let parts = items.par_chunk_map(pool, chunk, |_, c| c.iter().map(&f).collect::<Vec<R>>());
    let mut out = Vec::with_capacity(items.len());
    for p in parts {
        out.extend(p);
    }
    out
}

/// Bevy's compute task pool (the game's `TaskPoolPlugin`, or the schedule executor, sets it up).
pub fn compute_pool() -> &'static bevy::tasks::TaskPool {
    bevy::tasks::ComputeTaskPool::get_or_init(bevy::tasks::TaskPool::default)
}

/// Headless tests: makes the compute pool before anything else does, `LR_THREADS=n` threads
/// (`LR_THREADS=1` runs `par_map` inline: the state hashes must not change).
pub fn init_headless_pool() {
    bevy::tasks::ComputeTaskPool::get_or_init(|| {
        let mut b = bevy::tasks::TaskPoolBuilder::new().thread_name("sim compute".into());
        if let Some(n) = std::env::var("LR_THREADS").ok().and_then(|s| s.parse::<usize>().ok()) {
            b = b.num_threads(n.max(1));
        }
        b.build()
    });
}

// ---------------------------------------------------------------------------- spawning

#[derive(Clone)]
pub struct PlayerSetup {
    pub name: String,
    pub team: u8,
    pub is_ai: bool,
    pub slot: usize,
    /// Index into `rules.player_colors`.
    pub color: u8,
    pub faction: u8,
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_unit(commands: &mut Commands, defs: &Defs, game: &mut Game, map: &MapData, def: DefId, owner: u8, pos: V2, yaw: f32, complete: bool, hosted: u32) -> u32 {
    spawn_unit_built(commands, defs, game, map, def, owner, pos, yaw, if complete { None } else { Some(0.0) }, hosted)
}

/// `built`: `None` for a finished unit, otherwise how far its construction already is (0..1).
#[allow(clippy::too_many_arguments)]
pub fn spawn_unit_built(commands: &mut Commands, defs: &Defs, game: &mut Game, map: &MapData, def: DefId, owner: u8, pos: V2, yaw: f32, built: Option<f32>, hosted: u32) -> u32 {
    spawn_site(commands, defs, game, map, def, owner, pos, yaw, built, hosted, 0)
}

/// `spawn_unit_built`, for a construction site revived from wreck `revival` (0 = none).
#[allow(clippy::too_many_arguments)]
pub fn spawn_site(commands: &mut Commands, defs: &Defs, game: &mut Game, map: &MapData, def: DefId, owner: u8, pos: V2, yaw: f32, built: Option<f32>, hosted: u32, revival: u32) -> u32 {
    spawn_full(commands, defs, game, map, def, owner, pos, yaw, built, hosted, revival, 0)
}

/// A finished drone or decoy of unit `tether`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_tethered(commands: &mut Commands, defs: &Defs, game: &mut Game, map: &MapData, def: DefId, owner: u8, pos: V2, yaw: f32, tether: u32) -> u32 {
    spawn_full(commands, defs, game, map, def, owner, pos, yaw, None, 0, 0, tether)
}

#[allow(clippy::too_many_arguments)]
fn spawn_full(commands: &mut Commands, defs: &Defs, game: &mut Game, map: &MapData, def: DefId, owner: u8, pos: V2, yaw: f32, built: Option<f32>, hosted: u32, revival: u32, tether: u32) -> u32 {
    let d = defs.get(def);
    let id = game.alloc();
    let team = game.team_of(owner);
    // Shipyards stand at the waterline (on the ground where it is higher), ships on the water.
    let y = if d.shore || d.floats() { map.surface(pos) } else { map.h(pos) } + d.mv.altitude;
    let yaw = if d.shore && d.is_structure() { shore_yaw(map, pos, d.footprint) } else { yaw };
    let hp = d.hp * built.map_or(1.0, |b| 0.05 + 0.95 * b.clamp(0.0, 1.0));
    let weapons = d.armed().then(|| Weapons { list: d.weapons.iter().map(|_| WeaponState { yaw, ..default() }).collect(), ..default() });
    let (builder, factory, structure) = (d.build.is_some(), d.is_factory(), d.mv.kind == MoveKind::None);
    // Every field of the state is spelt out (no `..default()`): a component added to `unit_state!`
    // does not compile until it is given its starting value here.
    let state = UnitSnap {
        unit: Unit { id, def, owner },
        body: Body { pos, y, yaw, vel: v2(0.0, 0.0) },
        health: Health(hp),
        orders: Orders::default(),
        intel: Intel { seen: 1 << team, radar: 1 << team, look: yaw, lock: 0, spot: [0; 16] },
        built: built.map(UnderConstruction),
        upgrading: None,
        capture: None,
        weapons,
        builder: builder.then(Builder::default),
        factory: factory.then(Factory::default),
        hosted: (hosted != 0).then_some(Hosted(hosted)),
        paused: None,
        structure: structure.then_some(Structure),
        mover: (!structure).then(|| Mover { anchor: pos, path_goal: pos, ..default() }),
        shed: None,
        revival: (revival != 0).then_some(Revival(revival)),
        reactive: d.reactive.map(|r| Reactive(r.charges)),
        bay: (d.drone.is_some() || d.decoys.is_some()).then(Bay::default),
        tether: (tether != 0).then_some(Tether(tether)),
        jam: d.is_drone().then_some(Jam(0.0)),
        hurt: None,
        known: d.is_mine().then_some(Known(1 << team)),
        disguise: None,
        hold_ground: None,
    };
    commands.queue(move |world: &mut World| {
        let e = claim(world, KIND_UNIT, id);
        state.write(&mut world.entity_mut(e));
    });
    id
}

/// Sets up a fresh game world: resources, commanders and map props.
pub fn setup_game(world: &mut World, mut map: MapData, setup: &[PlayerSetup]) {
    clear_game(world);
    // Deposits attached to the starts of empty slots do not exist in this game (no-op when already done).
    map.adapt(&setup.iter().map(|p| p.slot).collect::<Vec<_>>());
    let defs = world.resource::<Defs>().clone();
    let mut game = Game::default();
    let mut nav = Nav { occ: map.blocked.clone(), ..default() };
    let center = map.center();
    let mut spawns: Vec<(DefId, u8, V2, f32)> = vec![];
    for (i, p) in setup.iter().enumerate() {
        let start = map.starts[p.slot % map.starts.len().max(1)];
        game.players.push(Player {
            name: p.name.clone(),
            team: p.team,
            color: p.color,
            faction: p.faction,
            is_ai: p.is_ai,
            alive: true,
            mass: defs.rules.start_mass,
            energy: defs.rules.start_energy,
            max_mass: defs.rules.start_mass,
            max_energy: defs.rules.start_energy,
            power: 1.0,
            start,
            ..default()
        });
        if let Some(c) = defs.factions[p.faction as usize].commander {
            let yaw = (center - start).angle();
            spawns.push((c, i as u8, start, yaw));
            // Units that start beside the commander (Insurgence's car), side by side.
            for (k, s) in defs.factions[p.faction as usize].start_units.iter().enumerate() {
                let side = V2::from_angle(yaw + std::f32::consts::FRAC_PI_2) * (3.0 + 3.0 * k as f32);
                spawns.push((*s, i as u8, map.clamp(start + side), yaw));
            }
        }
    }
    let mut features = Features::new(&map, &defs);
    for prop in &map.props {
        if let Some(d) = defs.id(&prop.def) {
            let owner = match prop.owner {
                PROP_NEUTRAL => NEUTRAL,
                PROP_HOSTILE => HOSTILE,
                // Pre-assigned to a lobby slot: the player there owns it; an empty slot leaves it out.
                o => match setup.iter().position(|p| p.slot == (o - PROP_SLOT0) as usize) {
                    Some(i) => i as u8,
                    None => continue,
                },
            };
            let pos = if defs.get(d).is_structure() { snap(&defs, &map, d, prop.pos) } else { prop.pos };
            if defs.get(d).is_structure() {
                nav.stamp_def(&map, defs.get(d), pos);
                features.clear_square(pos, defs.get(d).footprint);
            }
            spawns.push((d, owner, pos, prop.yaw));
        }
    }
    let seed = map.seed;
    {
        let mut commands = world.commands();
        for (d, owner, pos, yaw) in spawns {
            spawn_unit(&mut commands, &defs, &mut game, &map, d, owner, pos, yaw, true, 0);
        }
    }
    world.flush();
    world.insert_resource(game);
    world.insert_resource(nav);
    world.insert_resource(Ground::new(&map));
    world.insert_resource(features);
    world.insert_resource(map);
    world.insert_resource(SimRng(Rng(seed ^ 0xABCDEF123 | 1)));
    world.insert_resource(Census::default());
    world.insert_resource(WreckList::default());
    world.insert_resource(Effects::default());
    world.insert_resource(FxLog::default());
    world.insert_resource(CommandQueue::default());
    world.insert_resource(Limbo::default());
}

/// Removes every simulation entity (used when leaving a game).
pub fn clear_game(world: &mut World) {
    let mut doomed: Vec<Entity> = world.query_filtered::<Entity, Or<(With<Unit>, With<Wreck>, With<Projectile>)>>().iter(world).collect();
    for e in doomed.drain(..) {
        world.despawn(e);
    }
}

// ---------------------------------------------------------------------------- state save / restore

/// Declares the simulation components of a unit, once: the snapshot record `UnitSnap` (one field
/// per component) and how it is read from an entity, written to one and stripped off one. Snapshots,
/// rollback, joining, the state hash and `spawn_site` all go through these, so a new unit
/// component added to the list is saved and restored everywhere with nothing else to keep in step
/// (and `spawn_site` fails to compile until it sets it).
///
/// `required`: every unit has these. `optional`: present or not (`Option` in the record); also the
/// marker and state components such as `UnderConstruction` or `Paused`. The order is the order of
/// the serialized record (part of the network format and the state hash).
macro_rules! unit_state {
    (required { $($(#[$rm:meta])* $req:ident: $rty:ty),* $(,)? } optional { $($(#[$om:meta])* $opt:ident: $oty:ty),* $(,)? }) => {
        /// One unit's complete simulation state, as kept in a `Snapshot`. Made by `unit_state!`.
        #[derive(Clone, Serialize, Deserialize)]
        pub struct UnitSnap {
            $($(#[$rm])* pub $req: $rty,)*
            $($(#[$om])* pub $opt: Option<$oty>,)*
        }

        impl UnitSnap {
            /// The state of a unit entity (`None` if it lacks a required component).
            pub fn read(e: &EntityRef) -> Option<UnitSnap> {
                Some(UnitSnap {
                    $($req: e.get::<$rty>()?.clone(),)*
                    $($opt: e.get::<$oty>().cloned(),)*
                })
            }

            /// Makes the entity hold exactly this state: sets every component it lists and removes
            /// the optional ones it does not have. Other components (the view's) stay.
            pub fn write(&self, em: &mut EntityWorldMut) {
                em.insert(($(self.$req.clone(),)*));
                $(put(em, self.$opt.clone());)*
            }

            /// Takes every simulation component of a unit off the entity (it goes to `Limbo`).
            pub fn strip(em: &mut EntityWorldMut) {
                $(em.remove::<$rty>();)*
                $(em.remove::<$oty>();)*
            }
        }
    };
}

unit_state! {
    required {
        unit: Unit,
        body: Body,
        health: Health,
        orders: Orders,
        intel: Intel,
    }
    optional {
        built: UnderConstruction,
        upgrading: Upgrading,
        capture: Capture,
        weapons: Weapons,
        builder: Builder,
        factory: Factory,
        hosted: Hosted,
        paused: Paused,
        structure: Structure,
        mover: Mover,
        /// Mass dropped as debris.
        shed: Shed,
        /// Revival site: the wreck it came from.
        revival: Revival,
        /// Reactive armor charges left.
        reactive: Reactive,
        /// Drones or decoys kept out.
        bay: Bay,
        /// A drone's or decoy's keeper.
        tether: Tether,
        /// A drone's jamming.
        jam: Jam,
        /// Under fire: no repairs for a while.
        hurt: Hurt,
        /// A mine's spotters.
        known: Known,
        /// What a converted building was.
        disguise: Disguise,
        /// No tactics of its own.
        hold_ground: HoldGround,
    }
}

/// The complete simulation state between two ticks, in id order. It is what a joining or
/// diverged client receives, what a client rolls back to, and what the state hash is taken of.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub game: Game,
    pub rng: u64,
    /// Damage queued for the next tick (death blasts).
    pub damage: Vec<Hit>,
    pub units: Vec<UnitSnap>,
    pub projectiles: Vec<Projectile>,
    pub wrecks: Vec<Wreck>,
    /// Terrain vertices that differ from the map the game started on: (index, height).
    pub ground: Arc<Vec<(u32, f32)>>,
    /// Trees and rocks partly or completely reclaimed: (feature index, share left).
    pub features: Vec<(u32, f32)>,
    /// Felled trees: (feature index, `FeatureState::fall`).
    pub fallen: Vec<(u32, u8)>,
}

pub fn make_snapshot(world: &mut World) -> Snapshot {
    let mut s = Snapshot { game: world.resource::<Game>().clone(), rng: world.get_resource::<SimRng>().map_or(1, |r| r.0 .0), damage: world.get_resource::<Effects>().map(|e| e.damage.clone()).unwrap_or_default(), ..default() };
    let mut q = world.query_filtered::<EntityRef, With<Unit>>();
    s.units = q.iter(world).filter_map(|e| UnitSnap::read(&e)).collect();
    s.units.sort_by_key(|u| u.unit.id);
    let mut q = world.query::<&Projectile>();
    s.projectiles = q.iter(world).cloned().collect();
    s.projectiles.sort_by_key(|p| p.id);
    let mut q = world.query::<&Wreck>();
    s.wrecks = q.iter(world).cloned().collect();
    s.wrecks.sort_by_key(|w| w.id);
    if let Some(mut g) = world.get_resource_mut::<Ground>() {
        s.ground = g.save();
    }
    if let Some(f) = world.get_resource::<Features>() {
        s.features = f.save();
        s.fallen = f.save_fallen();
    }
    s
}

/// Fingerprint of a state; machines that simulated the same ticks get the same value.
/// FNV-1a over the bincode bytes, streamed: the whole state is never held as one buffer.
pub fn state_hash(s: &Snapshot) -> u64 {
    struct Fnv(u64);
    impl std::io::Write for Fnv {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            for b in buf {
                self.0 = (self.0 ^ *b as u64).wrapping_mul(0x100000001b3);
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut h = Fnv(0xcbf29ce484222325);
    if bincode::serialize_into(&mut h, s).is_err() {
        // The old code hashed an empty buffer on failure.
        return 0xcbf29ce484222325;
    }
    h.0
}

/// Entities that exist in the world but not in the state a client just rolled back to. They are
/// kept (without their simulation components) while the client re-simulates: a unit or shell that
/// is created again with the same id takes its old entity back, so its model does not flicker.
#[derive(Resource, Default)]
pub struct Limbo {
    pub units: HashMap<u32, Entity>,
    pub projectiles: HashMap<u32, Entity>,
    pub wrecks: HashMap<u32, Entity>,
}

const KIND_UNIT: u8 = 0;
const KIND_PROJECTILE: u8 = 1;
const KIND_WRECK: u8 = 2;

/// The entity a new simulation object should use: its old one from `Limbo`, or a fresh one.
fn claim(world: &mut World, kind: u8, id: u32) -> Entity {
    let old = world.get_resource_mut::<Limbo>().and_then(|mut l| match kind {
        KIND_UNIT => l.units.remove(&id),
        KIND_PROJECTILE => l.projectiles.remove(&id),
        _ => l.wrecks.remove(&id),
    });
    match old.filter(|e| world.get_entity(*e).is_ok()) {
        Some(e) => e,
        None => world.spawn_empty().id(),
    }
}

pub fn spawn_projectile(commands: &mut Commands, p: Projectile) {
    commands.queue(move |world: &mut World| {
        let e = claim(world, KIND_PROJECTILE, p.id);
        world.entity_mut(e).insert(p);
    });
}

pub fn spawn_wreck(commands: &mut Commands, w: Wreck) {
    commands.queue(move |world: &mut World| {
        let e = claim(world, KIND_WRECK, w.id);
        world.entity_mut(e).insert(w);
    });
}

/// Despawns what a re-simulation did not create again.
pub fn flush_limbo(world: &mut World) {
    let Some(mut limbo) = world.get_resource_mut::<Limbo>() else { return };
    let limbo = &mut *limbo;
    let doomed: Vec<Entity> = limbo.units.drain().chain(limbo.projectiles.drain()).chain(limbo.wrecks.drain()).map(|(_, e)| e).collect();
    for e in doomed {
        if world.get_entity(e).is_ok() {
            world.despawn(e);
        }
    }
}

fn put<C: Component>(em: &mut EntityWorldMut, c: Option<C>) {
    match c {
        Some(c) => {
            em.insert(c);
        }
        None => {
            em.remove::<C>();
        }
    }
}

/// Makes the world match a saved state. Existing entities are updated in place (they keep their
/// models), missing ones are created, and surplus ones go to `Limbo` until `flush_limbo`.
pub fn restore(world: &mut World, s: &Snapshot) {
    let mut limbo = world.remove_resource::<Limbo>().unwrap_or_default();
    let mut q = world.query::<(Entity, &Unit)>();
    let mut have: HashMap<u32, Entity> = q.iter(world).map(|(e, u)| (u.id, e)).collect();
    for u in &s.units {
        let e = have.remove(&u.unit.id).or_else(|| limbo.units.remove(&u.unit.id)).filter(|e| world.get_entity(*e).is_ok()).unwrap_or_else(|| world.spawn_empty().id());
        u.write(&mut world.entity_mut(e));
    }
    for (id, e) in have {
        UnitSnap::strip(&mut world.entity_mut(e));
        limbo.units.insert(id, e);
    }
    let mut q = world.query::<(Entity, &Projectile)>();
    let mut have: HashMap<u32, Entity> = q.iter(world).map(|(e, p)| (p.id, e)).collect();
    for p in &s.projectiles {
        let e = have.remove(&p.id).or_else(|| limbo.projectiles.remove(&p.id)).filter(|e| world.get_entity(*e).is_ok()).unwrap_or_else(|| world.spawn_empty().id());
        world.entity_mut(e).insert(p.clone());
    }
    for (id, e) in have {
        world.entity_mut(e).remove::<Projectile>();
        limbo.projectiles.insert(id, e);
    }
    let mut q = world.query::<(Entity, &Wreck)>();
    let mut have: HashMap<u32, Entity> = q.iter(world).map(|(e, w)| (w.id, e)).collect();
    for w in &s.wrecks {
        let e = have.remove(&w.id).or_else(|| limbo.wrecks.remove(&w.id)).filter(|e| world.get_entity(*e).is_ok()).unwrap_or_else(|| world.spawn_empty().id());
        world.entity_mut(e).insert(w.clone());
    }
    for (id, e) in have {
        world.entity_mut(e).remove::<Wreck>();
        limbo.wrecks.insert(id, e);
    }
    world.insert_resource(limbo);
    // Terrain: undo the craters and earthworks the saved state does not have, redo the ones it has.
    world.resource_scope(|world, mut map: Mut<MapData>| {
        if let Some(mut g) = world.get_resource_mut::<Ground>() {
            g.load(&mut map, &s.ground);
        }
    });
    if let Some(mut f) = world.get_resource_mut::<Features>() {
        f.load(&s.features);
        f.load_fallen(&s.fallen);
    }
    world.insert_resource(s.game.clone());
    world.insert_resource(SimRng(Rng(s.rng)));
    world.insert_resource(Effects { damage: s.damage.clone(), ..default() });
    world.resource_mut::<CommandQueue>().0.clear();
    // The occupancy grid is rebuilt from the structures at the start of the next tick.
    world.resource_mut::<Nav>().dirty = true;
}

/// Client side: sets up the simulation for `map` and loads the host's state into it.
pub fn join_game(world: &mut World, mut map: MapData, s: &Snapshot) {
    clear_game(world);
    map.rebuild_blocked();
    world.insert_resource(Nav { occ: map.blocked.clone(), ..default() });
    world.insert_resource(Ground::new(&map));
    let defs = world.resource::<Defs>().clone();
    world.insert_resource(Features::new(&map, &defs));
    world.insert_resource(map);
    world.insert_resource(Census::default());
    world.insert_resource(WreckList::default());
    world.insert_resource(FxLog::default());
    world.insert_resource(CommandQueue::default());
    world.insert_resource(Limbo::default());
    restore(world, s);
    flush_limbo(world);
}

/// A world of its own for the simulation going on in `world`, which keeps its copy for the view
/// (`mirror` brings it up to date): the same state, data and map, set up the way a client joining
/// the game is (so it simulates exactly as `world` would), with its own `SimTick` schedule. The
/// host's AIs and turn log move over: only the world that simulates has them.
pub fn fork_world(world: &mut World) -> World {
    world.flush();
    let snap = make_snapshot(world);
    let mut map = world.resource::<MapData>().clone();
    if let Some(g) = world.get_resource::<Ground>() {
        map.heights = g.base.clone();
    }
    let mut w = World::new();
    w.insert_resource(world.resource::<Defs>().clone());
    w.init_resource::<systems::RadarLosCache>();
    join_game(&mut w, map, &snap);
    if let Some(a) = world.remove_resource::<crate::ai::Ais>() {
        w.insert_resource(a);
    }
    if let Some(t) = world.remove_resource::<TurnLog>() {
        w.insert_resource(t);
    }
    if world.contains_resource::<systems::SimProfile>() {
        w.insert_resource(systems::SimProfile::default());
    }
    let mut s = Schedule::new(SimTick);
    s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    systems::add_to(&mut s);
    w.add_schedule(s);
    w
}

/// Brings the view's copy of the game (`view`) up to the state of the world that simulates it
/// (`sim`, made by `fork_world`): units, shells, wrecks, terrain, trees, the game, plus the visual
/// events of the ticks since the last time and what the view reads that is not state (wreck list,
/// tick timings).
pub fn mirror(view: &mut World, sim: &mut World) {
    let snap = make_snapshot(sim);
    restore(view, &snap);
    flush_limbo(view);
    let fx = sim.get_resource_mut::<FxLog>().map(|mut f| std::mem::take(&mut f.pending)).unwrap_or_default();
    if let Some(mut f) = view.get_resource_mut::<FxLog>() {
        f.pending.extend(fx);
    }
    let mut q = view.query::<&Wreck>();
    let rows: Vec<WreckRow> = q.iter(view).filter(|w| !w.falling).map(|w| (w.id, w.pos, w.mass, w.def, w.piece, w.revive_at, w.heap)).collect();
    if let Some(mut list) = view.get_resource_mut::<WreckList>() {
        list.0 = rows;
        list.finish();
    }
    if let Some(mut p) = sim.get_resource_mut::<systems::SimProfile>() {
        let ran = std::mem::take(&mut *p);
        if let Some(mut mine) = view.get_resource_mut::<systems::SimProfile>() {
            mine.add(&ran);
        }
    }
}

/// Registers the simulation schedule and its systems.
pub struct SimPlugin;
impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.init_schedule(SimTick);
        // The tick's systems run strictly one after another (`systems::register` chains them all), so
        // the multi-threaded executor has nothing to overlap and only adds the cost of handing every
        // system to a worker thread: that doubled the tick time on a 20-thread machine. Work inside
        // a system that can be shared out goes through `par_map`.
        app.edit_schedule(SimTick, |s| {
            s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.init_resource::<CommandQueue>().init_resource::<FxLog>().init_resource::<Limbo>().init_resource::<Features>().init_resource::<WreckList>().init_resource::<systems::RadarLosCache>();
        systems::register(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit with every optional component of `unit_state!` present (and none of them default).
    fn full_unit() -> UnitSnap {
        let p = v2(10.0, 20.0);
        UnitSnap {
            unit: Unit { id: 7, def: 3, owner: 1 },
            body: Body { pos: p, y: 1.5, yaw: 0.3, vel: v2(0.1, 0.2) },
            health: Health(55.0),
            orders: Orders(vec![Order::Move(p)]),
            intel: Intel { seen: 3, radar: 5, look: 0.7, lock: 9, spot: [7; 16] },
            built: Some(UnderConstruction(0.4)),
            upgrading: Some(Upgrading(0.2)),
            capture: Some(Capture { by: 2, progress: 0.5 }),
            weapons: Some(Weapons { focus: 4, ..default() }),
            builder: Some(Builder { work: 11, site: Some(p) }),
            factory: Some(Factory { queue: vec![Job::plain(1), Job { def: 2, cargo: vec![3, 3] }], repeat: true, rally: vec![Order::Move(p), Order::Patrol(p)], building: 12, carrier: 13, cargo: vec![3] }),
            hosted: Some(Hosted(13)),
            paused: Some(Paused),
            structure: Some(Structure),
            mover: Some(Mover { goal: Some(p), anchor: p, ..default() }),
            shed: Some(Shed(8.0)),
            revival: Some(Revival(14)),
            reactive: Some(Reactive(3)),
            bay: Some(Bay { out: vec![15], cd: 2.0, used: 2, recharge: 0.3 }),
            tether: Some(Tether(16)),
            jam: Some(Jam(0.5)),
            hurt: Some(Hurt(12.0)),
            known: Some(Known(5)),
            disguise: Some(Disguise(2)),
            hold_ground: Some(HoldGround),
        }
    }

    fn bytes(s: &UnitSnap) -> Vec<u8> {
        bincode::serialize(s).unwrap()
    }

    #[test]
    fn unit_state_round_trip() {
        let mut world = World::new();
        let e = world.spawn_empty().id();
        let full = full_unit();
        full.write(&mut world.entity_mut(e));
        let back = UnitSnap::read(&world.entity(e).into()).expect("a unit");
        assert_eq!(bytes(&back), bytes(&full), "a component was lost between write and read");

        // Writing a state without the optional components takes them off again.
        let bare = UnitSnap {
            built: None,
            upgrading: None,
            capture: None,
            weapons: None,
            builder: None,
            factory: None,
            hosted: None,
            paused: None,
            structure: None,
            mover: None,
            shed: None,
            revival: None,
            reactive: None,
            bay: None,
            tether: None,
            jam: None,
            known: None,
            hold_ground: None,
            ..full_unit()
        };
        bare.write(&mut world.entity_mut(e));
        let back = UnitSnap::read(&world.entity(e).into()).expect("a unit");
        assert_eq!(bytes(&back), bytes(&bare), "an optional component stayed behind");

        // Stripping leaves an entity that is no unit at all (what `Limbo` keeps).
        full.write(&mut world.entity_mut(e));
        UnitSnap::strip(&mut world.entity_mut(e));
        assert!(UnitSnap::read(&world.entity(e).into()).is_none());
        assert_eq!(world.entity(e).archetype().component_count(), 0, "a simulation component was not stripped");
    }

    /// The mass pump ladder: levels rise with the spare energy, even out over the pumps, drop when energy goes.
    #[test]
    fn pump_ladder_levels() {
        let rules: crate::data::Rules = serde_json::from_slice(&std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/data/rules.json")).unwrap()).unwrap();
        let ladder = &rules.pump_ladder;
        assert_eq!(ladder.len(), 6);
        let at = |n: u32, spare: f32| systems::pump_levels(&rules, n, spare / rules.pump_ladder_share);
        assert_eq!(at(0, 1e6), (0, 0, 0.0, 0.0));
        assert_eq!(at(4, 0.0), (0, 0, 0.0, 0.0));
        // 12 spare energy: two of four pumps run level 1.
        assert_eq!(at(4, 12.0), (0, 2, 2.0 * ladder[0][0], 2.0 * ladder[0][1]));
        // Exactly enough for every pump on level 3.
        let (l, x, m, u) = at(4, 4.0 * ladder[2][1]);
        assert_eq!((l, x), (3, 0));
        assert_eq!((m, u), (4.0 * ladder[2][0], 4.0 * ladder[2][1]));
        // Between level 3 and 4: some pumps one level up, never more energy than there is.
        let (l, x, _, u) = at(4, 4.0 * ladder[2][1] + 400.0);
        assert!(l == 3 && x > 0 && x < 4 && u <= 4.0 * ladder[2][1] + 400.0);
        // Top of the ladder: surplus beyond it is not used.
        let top = at(2, 1.0e9);
        assert_eq!((top.0 as usize, top.1), (ladder.len(), 0));
        // Energy lost: the level falls back.
        assert!(at(4, 4.0 * ladder[2][1] / 2.0).2 < at(4, 4.0 * ladder[2][1]).2);
        // More energy never gives less mass.
        let mut last = 0.0;
        for k in 0..2000 {
            let m = at(5, k as f32 * 20.0).2;
            assert!(m >= last);
            last = m;
        }
    }
}
