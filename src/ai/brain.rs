//! The zone-based skirmish AI behind every AI type except `Simple`.
//!
//! The ideas come from three Supreme Commander: FA AI mods, rebuilt for this game's rules:
//! - **M28** (land zones): the map is cut into zones around groups of deposits; every zone keeps
//!   what both sides have there, when it was last seen and what it is worth. Units are handed to
//!   zones by need, armies travel zone by zone and fall back to a rally zone when outmatched.
//! - **M27** (overseer): one grand strategy at a time (rush, main, eco and tech, air, turtle,
//!   commander kill) picked from the threat balance, initial raiders, kiting with the longer gun,
//!   upgrade manager for extractors.
//! - **RNG** (intel manager): scouts keep every zone's intel fresh, production follows what the
//!   enemy was seen to field, expansions get their own defences, zones are scored by
//!   value / distance / enemy strength.
//!
//! The AI only uses what its team sees or has on radar, plus a memory of what it saw before
//! (`Brain::memory`, the counterpart of a player's ghosts and blips). Nothing here is part of the
//! simulation state: after a host migration a fresh brain rebuilds itself from the world.
use super::{find_spot_where, AiKind, Ctx, Mine, Tries};
use crate::data::{DefId, Defs, UnitDef, WeaponKind};
use crate::map::*;
use crate::sim::Command;
use crate::sim::*;
use std::collections::{BTreeMap, VecDeque};

// ---------------------------------------------------------------------------- unit roles

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    None,
    Engineer,
    Scout,
    /// Unarmed mobile radar.
    Radar,
    /// Direct-fire ground unit.
    Tank,
    /// Long range or indirect fire.
    Arty,
    Aa,
    Fighter,
    /// Aircraft that hit the ground (bombers, gunships).
    Bomber,
    /// Revives and reclaims wrecks.
    Scavenger,
    /// Air transport.
    Transport,
    /// Unarmed land transport (APC): ferries infantry to the army.
    Carrier,
    Other,
}

const ROLES: usize = 13;

/// What the AI needs to know about a unit type, worked out from its JSON definition.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub role: Role,
    /// Strength against ground units, in mass.
    pub threat: f32,
    /// Strength against aircraft, in mass.
    pub aa: f32,
    /// Reach of its weapons against ground targets.
    pub range: f32,
    pub speed: f32,
    pub mass: f32,
    /// Foot soldier (takes cover, garrisons buildings, storms them if `assault` > 0).
    pub infantry: bool,
    pub assault: f32,
    /// How far it sees enemies for the guns behind it: binoculars, else its vision.
    pub eyes: f32,
    /// Fires only when it stands still (set-up weapons: mortars, guided missiles).
    pub hold: bool,
    /// Indirect fire (arcs over hills: may shell remembered buildings).
    pub indirect: bool,
    /// Dives at its target and is gone (suicide drone).
    pub suicide: bool,
    /// Builds sandbags and trenches.
    pub works: bool,
    /// Land transport capacity (APCs, infantry fighting vehicles).
    pub carry: u8,
    /// Land-weapon damage per second, and its share by damage type (for counters).
    pub dps: f32,
    pub dtypes: [f32; 8],
}

pub(super) fn info(defs: &Defs, d: &UnitDef, commander: bool) -> Info {
    let dps = |land: bool| -> f32 { d.weapons.iter().filter(|w| if land { w.hits_land } else { w.hits_air }).map(|w| w.damage * w.salvo.max(1) as f32 / w.reload.max(0.1)).sum() };
    let reach = |land: bool| -> f32 { d.weapons.iter().filter(|w| if land { w.hits_land } else { w.hits_air }).map(|w| w.range).fold(0.0, f32::max) };
    let (land, air) = (dps(true), dps(false));
    let mass = d.cost.mass;
    // A commander costs a fortune but fights like a heavy tank.
    let worth = if commander { 700.0 } else { mass };
    let threat = if land > 0.0 { worth } else { 0.0 };
    let aa = if air > 0.0 { worth * (air / land.max(air)).min(1.0) } else { 0.0 };
    let indirect = d.weapons.iter().any(|w| w.hits_land && matches!(w.kind, WeaponKind::Arc | WeaponKind::HighArc));
    let mut dtypes = [0.0f32; 8];
    for w in d.weapons.iter().filter(|w| w.hits_land) {
        dtypes[w.dtype.min(7)] += w.damage * w.salvo.max(1) as f32 / w.reload.max(0.1) / land.max(0.01);
    }
    let works = d.builds.iter().any(|b| defs.get(*b).is_fieldwork());
    let carry = if !d.is_air() && !d.is_structure() { d.transport.as_ref().map_or(0, |t| t.capacity) } else { 0 };
    let role = if d.is_structure() {
        Role::None
    } else if d.is_engineer() {
        Role::Engineer
    } else if d.is_scavenger() {
        Role::Scavenger
    } else if d.transport.is_some() && d.is_air() {
        Role::Transport
    } else if carry > 0 {
        // Armed or not (an infantry fighting vehicle's machine gun is no tank gun): they carry.
        Role::Carrier
    } else if d.build.is_some() {
        Role::Other
    } else if !d.armed() {
        if d.has_radar() {
            Role::Radar
        } else if d.is_air() || d.vision >= 40.0 {
            Role::Scout
        } else {
            Role::Other
        }
    } else if d.is_air() {
        if land > 0.0 && land >= air {
            Role::Bomber
        } else {
            Role::Fighter
        }
    } else if air > 0.0 && air >= land && reach(false) > reach(true) {
        Role::Aa
    } else if mass <= 60.0 && d.mv.speed >= 5.0 && d.vision >= 40.0 {
        Role::Scout
    } else if land <= 0.0 {
        Role::Aa
    } else if indirect || reach(true) >= 110.0 {
        // (Direct guns up to 100 or so are tanks: the Maul, the Robin, the AT trooper.)
        Role::Arty
    } else {
        Role::Tank
    };
    Info {
        role,
        threat,
        aa,
        range: reach(true),
        speed: d.mv.speed,
        mass,
        infantry: d.is_infantry(),
        assault: d.assault,
        eyes: d.binoculars.as_ref().map_or(0.0, |b| b.range).max(d.vision),
        hold: d.weapons.iter().any(|w| w.hits_land && w.hold > 0.0),
        indirect,
        suicide: d.weapons.iter().any(|w| w.suicide),
        works,
        carry,
        dps: land,
        dtypes,
    }
}

// ---------------------------------------------------------------------------- profiles

/// The grand strategy of the moment (M27). Only the Overseer type changes it during a game.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Strategy {
    #[default]
    Main,
    Rush,
    Eco,
    Air,
    Turtle,
    Kill,
}

/// The numbers one AI type plays by.
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    /// The first factory goes up before anything else.
    fac_first: bool,
    /// One more land factory per this much mass income.
    fac_income: f32,
    max_facs: u32,
    /// Extractors owned before the first air factory.
    air_at: u32,
    /// Mass of ground-attack aircraft wanted, as a share of the land army.
    air: f32,
    eng: f32,
    eng_max: f32,
    /// How far towards the enemy engineers go for deposits (0 = home, 1 = enemy base).
    expand: f32,
    /// Factor on the income needed for upgrades (below 1 = earlier tech).
    tech: f32,
    mex_up_at: u32,
    scouts: u32,
    raiders: u32,
    /// Turrets per defended zone.
    defense: u32,
    radar_forward: bool,
    /// Share of the land army that should be long range.
    arty: f32,
    aa_base: f32,
    /// Bias towards the higher tiers when picking what to produce.
    tier_pow: f32,
    /// Own strength / enemy strength needed to attack a zone.
    attack: f32,
    /// Below this ratio in a fight the army falls back.
    retreat: f32,
    min_force: f32,
    /// Share of the main force that has to be at the rally point before an attack sets out.
    /// (Threshold sweeps, `LR_ATK`: Zones' attacks already end in disaster about half the time at
    /// the base numbers; Rusher and Adaptive came to no harm with half of them and less.)
    muster: f32,
    /// Factories keep producing while spending is below this many times the mass income.
    spend: f32,
    /// Scavengers kept while there are wrecks to work on; infantry put into buildings near the front.
    scav: u32,
    garrison: u32,
    /// Share of the land army that should be infantry (spotters with binoculars, garrisons,
    /// storming parties, anti-tank and anti-air teams), and trench pieces dug at the rally point.
    infantry: f32,
    works: u32,
    /// How aggressively it raids (0 = passive, 1 = most aggressive): earlier and more task
    /// forces, smaller ones, a lean towards fast tanks, a few bombers kept for one-off strikes,
    /// landings that come round sooner.
    harass: f32,
    /// Landings (0 = never, 1 = as often and as close to the enemy as it can): infantry flown or
    /// driven (amphibious carriers across rivers) to buildings near the enemy or ahead of the
    /// attack, to hold them until the army comes.
    landing: f32,
    /// Task forces at most out at once: small groups that harass weakly held enemy zones
    /// (extractors, outposts) and capture buildings there, so the main army is not sent after
    /// every lone extractor.
    tasks: u32,
    /// Defends allied zones too.
    team: bool,
    /// Production follows what the enemy fields.
    adapt: bool,
    /// How hard unit choice leans on what counters the enemy's army (1 = the usual lean, 2 = hard counters, 0.5 = hardly at all).
    counter: f32,
}

const BASE: Profile = Profile {
    fac_first: false,
    fac_income: 5.5,
    max_facs: 5,
    air_at: 6,
    air: 0.2,
    eng: 2.0,
    eng_max: 9.0,
    expand: 0.55,
    tech: 1.0,
    mex_up_at: 4,
    scouts: 2,
    raiders: 0,
    defense: 1,
    radar_forward: false,
    arty: 0.3,
    aa_base: 0.05,
    tier_pow: 2.0,
    attack: 1.3,
    retreat: 0.7,
    min_force: 500.0,
    muster: 0.4,
    spend: 1.8,
    scav: 1,
    garrison: 4,
    infantry: 0.12,
    works: 6,
    harass: 0.5,
    landing: 0.4,
    tasks: 2,
    team: false,
    adapt: false,
    counter: 1.0,
};

const RUSH: Profile = Profile { fac_first: true, fac_income: 4.0, max_facs: 6, air_at: 99, air: 0.0, eng: 1.0, eng_max: 5.0, tech: 2.5, mex_up_at: 8, scouts: 1, raiders: 3, defense: 0, arty: 0.15, tier_pow: 1.0, attack: 0.6, retreat: 0.45, min_force: 150.0, muster: 0.25, spend: 2.5, scav: 0, garrison: 3, infantry: 0.15, works: 0, harass: 1.0, landing: 1.0, tasks: 3, counter: 0.5, ..BASE };
const TURTLE: Profile = Profile { expand: 0.45, tech: 0.65, scouts: 1, defense: 3, radar_forward: true, arty: 0.6, air: 0.25, attack: 2.0, retreat: 1.0, min_force: 1500.0, scav: 2, garrison: 8, infantry: 0.2, works: 12, harass: 0.2, landing: 0.15, tasks: 1, ..BASE };

pub fn profile(kind: AiKind, s: Strategy) -> Profile {
    match kind {
        AiKind::Simple | AiKind::Cells | AiKind::Partisans | AiKind::Saboteurs => BASE,
        // Holder: a solid front that creeps outwards one zone at a time. Turrets and radar in every zone it holds, a
        // big infantry and trench screen, waits for a clear edge before attacking, covers its allies' zones, and
        // (unlike Adaptive) leaves raiding and landings alone.
        AiKind::Zones => Profile { garrison: 6, infantry: 0.16, works: 8, scouts: 3, defense: 2, radar_forward: true, expand: 0.45, arty: 0.4, attack: 1.4, retreat: 0.8, muster: 0.5, harass: 0.25, landing: 0.2, tasks: 1, team: true, ..BASE },
        // Opportunist: grabs the whole map early, many engineers and scavengers, raiders and small task forces on
        // every weak outpost, strikes with a modest force, and picks units that hard-counter what it has seen.
        AiKind::Adaptive => Profile { scav: 3, expand: 0.72, eng: 3.0, eng_max: 12.0, raiders: 4, air: 0.3, attack: 0.95, min_force: 320.0, muster: 0.32, harass: 0.8, landing: 0.7, tasks: 3, adapt: true, counter: 2.0, ..BASE },
        AiKind::Rusher => RUSH,
        AiKind::Turtle => TURTLE,
        AiKind::Overseer => match s {
            Strategy::Rush => RUSH,
            Strategy::Main => Profile { raiders: 2, expand: 0.65, harass: 0.6, ..BASE },
            Strategy::Eco => Profile { tech: 0.6, eng: 3.0, raiders: 2, attack: 1.6, min_force: 900.0, harass: 0.4, ..BASE },
            Strategy::Air => Profile { air: 0.9, air_at: 3, attack: 1.5, harass: 0.7, landing: 0.8, ..BASE },
            // Behind: dig in, but keep growing the economy and teching (holding still only let a
            // faster-expanding enemy pull further ahead until it rolled over the base).
            Strategy::Turtle => Profile { defense: 2, arty: 0.45, attack: 1.6, retreat: 0.8, min_force: 900.0, tech: 0.7, eng: 2.5, eng_max: 10.0, harass: 0.25, ..BASE },
            Strategy::Kill => Profile { attack: 0.0, retreat: 0.25, min_force: 0.0, harass: 0.0, landing: 0.0, tasks: 0, ..BASE },
        },
    }
}

// ---------------------------------------------------------------------------- zones and memory

#[derive(Clone, Debug, Default)]
pub struct Zone {
    pub pos: V2,
    /// Indices into `map.deposits`.
    pub deposits: Vec<usize>,
    pub adj: Vec<usize>,
    /// For each neighbour in `adj`: the straight line to it crosses deep water (a river with a bridge
    /// somewhere, or none): such a way is a chokepoint, crowded and easily blocked.
    pub adj_wet: Vec<bool>,
    /// By land from our start.
    pub reachable: bool,
    /// Zones with the same number are connected by land (0 = on blocked ground).
    pub comp: u16,
    /// The same for amphibious vehicles (they drive through shallow rivers), and whether an
    /// amphibious vehicle gets there from our start.
    pub acomp: u16,
    pub areach: bool,
    pub d_home: f32,
    /// 0 at home, 1 at the nearest enemy start.
    pub front: f32,
    /// Control point standing here.
    pub cp: Option<usize>,
    /// Player whose start position this is.
    pub base: Option<u8>,
    // Refreshed every update:
    /// Strength of our team's armed units here (mobile and turrets).
    pub ally: f32,
    /// Mass of our team's / my own buildings here.
    pub own: f32,
    pub mine: f32,
    pub turrets: u32,
    /// Known enemy ground strength: mobile, and turrets.
    pub enemy: f32,
    pub enemy_static: f32,
    pub enemy_aa: f32,
    pub enemy_air: f32,
    /// Ground units of other players standing here (any side): a crowd armies jam in (`costs` keeps away).
    pub crowd: f32,
    /// What destroying the enemy's things here is worth.
    pub prize: f32,
    /// Centre of the known enemy presence.
    pub enemy_pos: V2,
    /// Tick the zone centre was last in sight, last under our radar, last had enemies among our buildings.
    pub seen: u32,
    pub radar: u32,
    pub alert: u32,
    /// Enemy start positions: the army assumed to stand there while nobody is looking.
    pub guess: f32,
    /// An enemy commander is (or was last seen) here.
    pub boss: bool,
}

impl Zone {
    fn danger(&self) -> f32 {
        self.enemy + self.enemy_static
    }
    fn safe(&self) -> bool {
        self.danger() <= self.ally * 0.7 + 20.0
    }
}

/// An enemy unit as last seen or detected.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub def: DefId,
    pub pos: V2,
    pub tick: u32,
    pub structure: bool,
    pub air: bool,
    pub team: u8,
    pub hp: f32,
    /// Seen or on radar right now.
    pub known: bool,
}

/// How the AI means to win from where it stands (`Brain::pick_plan`); production, the economy and
/// the army work towards it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Plan {
    /// Even or behind: the profile's usual game.
    #[default]
    Hold,
    /// Ahead of an enemy whose army is thin: tanks, straight at its bases, mass into units rather
    /// than extractor upgrades.
    Storm,
    /// Ahead of an enemy that has dug in (turrets outweigh its army): artillery, sieges with any guns.
    Siege,
    /// Not far ahead, the enemy spread over outposts: more and faster task forces after its
    /// extractors, so its income falls behind ours.
    Starve,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Phase {
    #[default]
    Gather,
    Attack(usize),
    Retreat(u32),
}

// **AI types** (`ai::AiKind`, picked per lobby slot; ideas taken from FA AI mods M27, M28 and RNG, no code):
// Simple (old one), Overseer (M27: switches strategy - rush, main, eco and tech, air, turtle, commander
// kill - from balance of forces), Zones (M28: zone by zone, scouts everything, defends allies), Adaptive
// (RNG: wide expansion, raiders, production counters what enemy fields), Rusher, Turtle. All but Simple
// share `brain.rs` and differ by `Profile`. How engine works:
// - map is cut into zones (starts, control points, deposit groups, filler); each keeps both sides'
// strength, its worth, when last seen. Armies gather at rally zone (our safe zone nearest the
// enemy), attack zone with best worth / distance / defence that force at rally can take
// (`pick_target`), travel zone by zone as one body with reinforcements following in groups, retreat when
// outmatched (`Phase`). Waiting makes impatient (`nerve`), stand-off without progress ends in push or in
// leaving zone alone (`avoid`), so do three fall-backs in row from same zone (`lost`), and after a
// fall-back next attack waits 20 s (`calm`). Determination (requested: armies gathered, set out and turned
// back, commanders died only by accident): an attack is seen through for 60 s (`commit`) unless routed (our
// guns within 70 under 0.6 x `retreat` of theirs), then falls back only after 8 bad updates in row (`doubt`);
// reinforcements on the way count half; zone defence never takes body or joiners (only home defence may); a
// stand-off or a cleared zone sends body on to next target from where it stands (`next_target`, falling
// back on nearest enemy base it can hold) instead of home; known enemy commander's zone is worth +1500
// (`Zone::boss`), and every brain type (not only Overseer) goes all out for commander in sight and hurt or
// caught by our army (`spot_kill`, kept while remembered; army then counts as attacking that zone). Local fight (`enemy_near`) counts turrets only within the
// radius looked at, not every battery whose range reaches (heavy battery covers half map: attacks used to
// turn back at rally point for hours). Units far from rally standing still without firing get plain
// Move back (attack-move would wait for ever at target they have no line of fire to); units shelling something
// far off do not hold next attack up;
// - zone `front` and `fwd` are worked out from enemies still alive (`set_front`), so defeated player's half
// of map becomes ground to expand into;
// - it only knows what its team sees or has on radar plus `Brain::memory` (buildings until destroyed, units for
// 30 s); unscouted enemy start is assumed to hold base with army that grows with time (`Zone::guess`);
// - mass discipline: factories and upgrades only add spending while `spend_m` stays below multiple of
// income (stall slows extractors too); planned generators count (`coming_e`), or every engineer starts one;
// - engineers that only assist or reclaim are free for real jobs (Assist order never ends by itself);
// - attack moves in bounds (`Brain::step`, `BOUND`): body's formation stands round step, next step is taken once 60% of
// marching units (those not firing) are there, or after 30 s from where they are; so fast units wait for slow ones. Spotters (binoculars/vision well beyond their own guns) walk
// 16 ahead (muster point for zone defence was tried and made duels against Simple slower: removed). March centre is plain mean of marching non-artillery units (weighted by worth, one
// idle Bohdana far behind dragged it back). It counts as fight only when known enemies within reach of
// most of body's guns (75th percentile, 30-90) add up to 10% of its strength or one is within 45: lone
// scout no longer stops march. In fight body forms crescent round enemy's centre (every unit at
// 0.8 of its range, sorted by side so nobody crosses, up to ~90 deg: wings hit side armor; direct-fire
// tanks drive there with Move, infantry and set-up weapons stop at first target), and direct-fire guns in
// reach focus fire (`Order::Attack`) greedily on target they kill fastest for its worth, only as many
// guns as kill it in ~3 s;
// - production counters what enemy fields (`Brain::counter`, from `mix`/`emix`/`missiles`, decaying
// memories of enemy's mobile mass by armor class, its damage by type, its missile share): type's weight
// scales with its damage against those armor classes (rules armor table), inversely with enemy damage its
// own armor takes, and up with reactive armor while enemy uses missiles. `Profile.infantry` is share
// of army that is infantry; one field engineer (`Info.works`: builds field works) digs `Profile.works`
// trench pieces across rally point (+ sandbags at ends, bunker behind); idle infantry there drops into
// them by itself (`cover_spot` prefers trenches). Land carriers (`Role::Carrier`, armed or not, one per 6 infantry,
// at most 3) ferry infantry waiting at rally point to attacking body. Infantry share is scaled by
// how well infantry types answer enemy compared with vehicles (0.2-1.5x). Direct guns up to range 110 are tanks (Maul, Robin, AT trooper), not artillery. No extractor
// upgrades while enemy army is far bigger than ours;
// - storming: infantry with `assault` attacks (= storms) enemy-held building or enemy infantry's trench
// piece within 45 when its summed assault beats holders' x `garrison_defense` x 1.5; suicide drones get
// `Attack` on dearest known enemy vehicles near army or our zones, as many as kill each;
// - micro: longer guns back off from shorter ones, indirect artillery ground-fires remembered buildings, mobile radar
// follows army;
// - scavengers (`Profile.scav`, built while whole wrecks lie in safe zones): `ReviveArea` on dearest
// wreck, then `ReclaimArea` for what cannot come back;
// - garrisons (`Profile.garrison`): infantry waiting near rally point (70) or start (50) walks into
// buildings there (`Order::Load`), body's infantry into buildings within 45 of step it passes (towns
// stand between bases: only looking near rally point, AI never garrisoned anything on most maps);
// buildings neither near rally point nor attack are emptied (`Unload` on building);
// - lifts (requested: transports stood idle at rally point most of game): transport (air or land carrier)
// with no other job picks up group of our units walking more than 80 (air: 110) to their goal - new units on
// their way to rally point, reinforcements to attack, defenders, raiders - sets them down 12 (18) short of
// it and returns; they carry on with their own order. Air transports skip drops and routes covered by known
// anti-air (`aa_on_route`). Counted in report's `ferries`. A transport whose only order is move to where it
// stands counts as free (`parked`: crowded rally points left APCs step short of their goal for ever);
// - air transports: zones carry number of their land mass (`Zone::comp`). Jobs of idle transport, in
// order: engineer to land mass with free deposits (it then builds extractors there only), army units
// from rally point to enemy that cannot be reached by land (they fight on their own over there,
// "abroad"), raiders to raid zone far away. Passengers get `Load(transport)` and are left alone while in
// `Brain::boarding`. An AI cut off by water builds more air, and techs its air factory for transport.
// - shelter: infantry outnumbered 1.5:1 near it, hurt with enemies about, or in reach of known enemy artillery walks
// into nearest garrisonable building within 25 (`Brain::held` keeps it there at least 60 s; building is never
// emptied while enemies or enemy guns are near it);
// - landings (`Profile.landing`, Rusher 1.0, Adaptive 0.7, Zones 0.6, Overseer 0.4 / air 0.8, Turtle 0.15): party of
// infantry (`Brain::party`, as many as transports lift, up to ~12) waits at rally point; idle air transports or
// land carriers (amphibious ones count zones reachable through shallow water, `Zone::acomp/areach`) take it to group of
// neutral or own buildings near enemy or ahead of attack (scored by enemy buildings near, front, attack
// target, river crossing for amphibious carriers; rejected when known enemies or anti-air there are too strong).
// Riders get `[Load(carrier), Load(house)]`: set down beside town they walk in. One at time, every 2-5 min.
// `Brain::wet` (water between starts) makes first carrier amphibious one (Slavuta);
// - artillery hunts: known enemy indirect-fire units reaching our zones, rally point or march get zone-defence
// detachment (up to 40% of free force), nearest units first;
// - build spots (`ai::Tries`, also used by Simple): build order whose engineer could not build at spot, died there,
// did not get there within 3 min, or whose site was destroyed unfinished bans spot for 90 s, doubling per further
// failure (`find_spot_where`); engineer is called off;
// - territory: extractors go wherever the army holds the ground (`z.ally > 1.5 x danger + 100`) and up to
// `Profile::expand` + 0.2 (grown over 20 min) of the way to the enemy; engineers out in our zones put
// generators there; land factories past the first spread `FAC_SPACING` apart; 1-2 outposts (one per 2 held
// zones over 45 from home, up to 4, more while floating mass) stand in the zone of ours nearest the front
// (`outpost`, front 0.15-0.8), each with a turret and its own rally towards the front; the moment one is
// wanted an idle engineer is sent to lay it, ahead of mex duty, so outposts are not starved of builders;
// report `forward factories N`;
// - factory rings and lanes: every own land/air factory (standing or ordered) keeps a clear ring
// (footprint half + 2 cells) free of every other AI building (`in_ring`), so generators and the like never
// box one in; two factories only need the ring between them, not each other's whole ring. Land factories
// also keep an exit lane (`LANE`, beyond the ring, `exit_side`) clear of buildings and, for a new site, of
// blocked ground (`lane_open`); a factory's rally point is kept at least 20 past its ring and lane, and any
// idle non-engineer land unit still standing inside one is walked out (`LR_AIOFF=lanes` turns the ring and
// lane off, `LR_AIOFF=rally` the rally point);
// - march: bounds follow the walking path (`path_round`, not straight over rivers), next zone on the
// route kept for up to a minute (`Brain::hop`);
// - battery: the body's artillery (`Role::Arty`, not infantry) stays out of the ranks, the crescent and the
// bounds' count; it keeps `range * 0.35` (10-60) behind the march centre and fires as one (report `salvos`):
// targets scored by worth over hp (turrets in the way x4, other turrets x2, enemy artillery and anything
// reaching the body x1.5), as many guns on each as kill it in 10 s, spare guns on the first; a gun out of
// reach first goes to a spot at 0.88 of its range on the least exposed of five bearings (`Attack`, or
// `AttackGround` on a remembered building);
// - siege (`Siege`, report `sieges`): with 2+ guns, when the next bound would come within reach (+8) of
// turrets (reach up to `WALL_MAX`) worth 0.05 x body + 100, the body stops short of it, out of their reach,
// while the battery shells them; it goes in when none fell for 2 min, or after 4 min;
// - bypass: bounds go round the reach of turrets covering neither end (`path_round`), zone routes count
// turrets double, and in the target zone the march heads for the softest building worth having
// (`Brain::soft`: mass over turret cover and distance), not the middle;
// - pressing an advantage (`Brain::edge`, `Brain::press`, report `edge` while gathering): with the land
// army 1.4-2.5x the enemy's (its seen peak, at least 0.2 x ticks up to 15 min), waves go at up to 0.4x the
// usual minimum and 0.2 of the army at the rally point, ask up to 35 % less superiority, fall back at up
// to 30 % worse odds and only after twice the doubt, reinforcements leave sooner; more factories (up to
// +2) and more overspending; Overseer no longer turns to Eco when ahead;
// - plans (`Plan`, `Brain::pick_plan`, kept 90 s unless the edge drops under 0.9; shown after the strategy):
// from 4 min with the edge at 1.1 or more: Siege when enemy turrets outweigh 0.8 x its army + 300
// (artillery at least 45 %, sieges with one gun), Storm at edge 1.5 (enemy bases worth 2.5x as
// targets, artillery x0.6, no extractor upgrades while pressing hard), Starve with 3+ enemy outposts
// (2 more task forces, fast tanks preferred); Hold otherwise;
// - mass overflow (`piling`, M27's stall/float extended): `spend_m / income_m` and storage fill eased over
// about a minute (`Brain::use_ema`/`fill_ema`, report ` use N% fill N% facs N assist M`) so one big spend or
// a short stall does not flip decisions; below 90% usage or a quarter of storage full, energy allowing,
// capacity is raised cheapest and quickest first: idle/filler engineers assist factories (spread out, the
// dearest line first, ahead of reclaiming rocks), then engineering stations near factories (outside their
// rings), then more land factories (`pf.max_facs` + 6, not a fixed +4), then more engineers (up to 8); short
// of 90% energy builds power first, not factories;
// - flexible production (`LR_AIOFF=flex`): in deficit (mass stalling, spending well past income, or energy
// short of 90%) or while saving for a big project (a factory tier upgrade, a satellite uplink or an
// experimental under construction), factories switch to cheaper, lower-tier units of the same role and
// fewer of them queue at once, so the recovery or the project gets the mass; floating mass does the
// opposite, favouring the strongest and dearest;
// - report `attacks N (won, lost, disasters)`: launched; took a zone; fell back or wiped out; ended
// with under half of what was sent. `LR_ATK<k>=x` scales player k's attack ratio, minimum force and
// share at the rally point (threshold sweeps);
// - task forces (`Task`, `Profile.tasks`: Rusher and Adaptive 3, Turtle 1, others 2; report `tasks N (out, took,
// beaten)`): after 3 min, groups of tanks (fast first, 2.5 x zone defence + 400 (600 at least), at most 8, at most a third of
// what waits at the rally point, plus up to 3 infantry to take buildings over) go for weakly held enemy zones
// with a prize, away from the main target; once one is taken they go on to the next within 150, and they
// come home when met by more than 1.2x their strength (that zone is then left 2 min). Zone defence and the
// main army leave them alone; the main army skips prizes under 1/20 of its force (not bases, commanders,
// control points) while there is a bigger one (`pick_target_of`);
// - harass (`Profile.harass`, 0 passive to 1 most aggressive: Rusher 1.0, Adaptive 0.8, Overseer
// Air 0.7, Zones/Main 0.6, Eco 0.4, Turtle 0.2-0.25, Kill 0): scales the raiding above at all
// times, not only under the Starve plan - task forces may start sooner and more often, in
// smaller groups, production leans towards fast tanks, an air factory keeps a few bombers for
// one-off strikes even outside Air strategy, and landings come round sooner (`LR_AIOFF=harass`
// holds it at 0 for all of this);
// - commander snipes (`Brain::snipes`, report `snipes`): the known enemy commander nearest the
// rally point (`cx.defs.factions`' commander, as `spot_kill`) gets `Attack` from every long
// gun already in range (`Role::Arty`, reach >= 150, outside the battery and any task force), and
// once in a while (`snipe_next`) every idle bomber goes for it together if their mass can beat
// its escort and known anti-air there, then home to the rally point (`LR_AIOFF=snipe`);
// - satellite uplink (`UnitDef.satellite`, T4, a T3 engineer's job, made sure of once it is wanted): a home
// safe from attack past 15 min starts it ahead of turrets, AA and radar for the engineer, raises the power
// target if energy falls short of it, and free engineers assist it under construction before any factory
// (`LR_AIOFF=uplink`); so the enemy commander is always known for the above;
// - snipe defence (`Brain.snipe_risk`: enemy aircraft seen, an enemy satellite uplink known, or
// the game past 24000 ticks): more anti-air structures and fighters the more passive the profile,
// and the commander is kept on a shorter leash near home and backs off sooner;
// - flanking (`LR_AIOFF=flank`, requested: armies pushed into the crowded middle of a 10-player map past a lightly
// held flank): targets are scored by the cost of the way there (`Brain::costs`: zone graph weighed by known enemy
// strength, river crossings x1.4, choked zones x1.6, crowds of other players' units up to x3), not straight distance,
// and the march's zone route uses the same costs;
// - air ferry (`AirFerry`, `LR_AIOFF=airferry`, report `air ferries`): whenever the attack's way crosses a river
// (`Choke.bridge`, looked for on wet maps from 5 min), up to 4 idle air transports fly an `Order::Ferry` loop over
// the water 30-150 beside the bridge (`ferry_sites`: narrowest water, free banks, no crowd, no known AA or strong
// enemy at the drop); the body's units on our bank (as many as a few trips clear) wait at the pick-up, the step is
// held at the far bank's gather point until done or 6 min; ended when the drop gets hot. Wet maps keep 2-6
// transports from 5 min (an air factory too), 3-8 while an attack wanted a ferry with none to fly it;
// - `LR_AIOFF=landing,tries,...` (also infantry, works, carrier, crescent, focus, bounds, outgunned, outposts,
// spread, lanes, walk, hop, engcap, hold, battery, siege, bypass, soft, tasks, press, plan, pile, harass, snipe,
// uplink, flex) switches parts off for tests;
// - Overseer strategy is held a minute at least (`strategy_since`), Turtle not before 8 min and left only below
// 1.2x (entered at 1.6x), Eco only at 2x + 500 ahead; past 4 engineers factories make more only while the
// land army is worth 80 mass per engineer (`army_ok`);
// - `LR_AIDEBUG=n` traces player n's attacking body, its gathering main force and zone defence needs.
// Report line ends with `landings N (air/amphibious/land) shelters N hunts N`. Premade maps have towns
// (`LR_MAP=frankivsk_mini#1`); generated `--selftest` maps have no buildings.
// Test change with duels against `simple` on few seeds (`LR_PLAYERS=2 LR_AI=zones,simple LR_SEED=n`); new
// types should win all of them.
#[derive(Default)]
pub struct Brain {
    info: Vec<Info>,
    data_hash: u64,
    pub zones: Vec<Zone>,
    /// Zone of every deposit of the map.
    dep_zone: Vec<usize>,
    home: usize,
    /// Direction from our start towards the nearest enemy start still in the game.
    fwd: V2,
    /// Bit mask of the enemy players `front` and `fwd` were worked out for.
    foes: u16,
    pub memory: BTreeMap<u32, Seen>,
    pub strategy: Strategy,
    strategy_tick: u32,
    phase: Phase,
    /// Counts failed attacks: the next one waits for a bigger army.
    wave: u32,
    scout_target: BTreeMap<u32, usize>,
    raiders: Vec<u32>,
    raid_zone: Option<usize>,
    /// The attacking army, and reinforcements on their way to it. Everything else of the main
    /// force waits at the rally zone.
    body: Vec<u32>,
    joiners: Vec<u32>,
    /// Last tick the army was not just waiting at the rally zone, and how much of the usual
    /// superiority the attack under way was launched with (waiting makes impatient).
    busy: u32,
    nerve: f32,
    /// Our land army over the enemy's (its seen peak, or what it may have by now if little was
    /// seen): well ahead, the army presses (`Brain::press`).
    edge: f32,
    plan: Plan,
    plan_since: u32,
    /// Units told to get into a transport, until that tick: nothing else orders them about.
    boarding: BTreeMap<u32, u32>,
    /// For the report: revive orders given, transport trips started, infantry in buildings, units abroad.
    stats: [u32; 4],
    /// Attack progress: closest the body got to its target and when, pushes made since.
    best: (f32, u32),
    pushes: u32,
    /// A zone the army could not get into, left alone until the tick.
    avoid: (usize, u32),
    /// The zone the last attack fell back from and how many attacks on it in a row did; after a
    /// fall-back no new attack starts before `calm`.
    lost: (usize, u32),
    calm: u32,
    /// When the Overseer took up its current strategy.
    strategy_since: u32,
    /// The zone the march heads for next (target zone, that zone, since): kept until reached or
    /// for a minute, so a route that changes with every update does not swing the army to and fro.
    hop: (usize, usize, u32),
    /// Land factories standing or ordered away from the main base (report line).
    fwd_facs: u32,
    /// The siege under way (the body held outside turret reach while its guns shell them), the
    /// building inside the target zone the march heads for (the softest one worth having), and
    /// for the report sieges begun and battery fire orders given.
    siege: Siege,
    soft: (usize, u32),
    sieges: u32,
    /// Commander snipes: new `Attack` orders laid on the known enemy commander (long guns in
    /// range, or a bomber strike), and when the next bomber strike on it may go out.
    snipes: u32,
    snipe_next: u32,
    /// Whether the commander could be sniped right now (enemy aircraft seen, an enemy satellite
    /// uplink known, or the game old enough): it is kept closer to home and backs off sooner.
    snipe_risk: bool,
    /// Task forces out (harassing, capturing) and, for the report, how many were sent.
    tasks: Vec<Task>,
    tasks_sent: u32,
    tasks_won: u32,
    tasks_lost: u32,
    /// Attacks of the main army: launched, won (took a zone, or ran out of targets), lost (fell
    /// back or was wiped out), disasters (lost with less than half of all it sent left); force sent
    /// (at launch and merged since) and zones taken in the attack under way.
    atk: [u32; 4],
    atk_force: f32,
    atk_took: u32,
    salvos: u32,
    /// An attack is seen through until this tick unless the body is being routed, and after it
    /// falls back only once the odds were bad for `doubt` updates in a row (one look at the
    /// base's turrets used to turn every attack back the moment it got there).
    commit: u32,
    doubt: u32,
    note: String,
    /// Slowly decaying peaks of what the enemy was seen to have.
    enemy_peak: f32,
    enemy_air_peak: f32,
    kill: u32,
    /// What the enemy fields, slowly forgotten: mobile ground mass by armor class, the share of
    /// its ground damage by damage type, and the share of it that comes as missiles. Production
    /// counters these (`counter`).
    mix: Vec<f32>,
    emix: [f32; 8],
    missiles: f32,
    /// Where the attacking body is to stand next (it advances in bounds, everyone together),
    /// and since when.
    step: V2,
    step_tick: u32,
    /// For the report: focus-fire orders, storms ordered, field works ordered, ferry trips, and
    /// the field works standing at the rally point.
    acts: [u32; 4],
    dug: u32,
    /// Build spots that came to nothing, left alone for a while.
    tries: Tries,
    /// The landing under way, when the next may start, and buildings our infantry is to keep
    /// holding until a tick (landings, infantry that took shelter).
    landing: Option<Landing>,
    landing_next: u32,
    held: BTreeMap<u32, u32>,
    /// Rivers or lakes lie between us and the enemy (amphibious carriers are worth having).
    wet: bool,
    /// For the report: landings made, infantry sent into shelter, artillery hunts, landings by
    /// air / amphibious carrier / land carrier.
    ops: [u32; 7],
    /// Enemy guns being hunted down right now.
    hunted: Vec<u32>,
    /// Infantry kept back at the rally point for the next landing, and since when.
    party: Vec<u32>,
    party_since: u32,
    /// Rubble that cuts the way to the enemy (bridges full of wrecks), see `update_choke`.
    choke: Choke,
    /// The air ferry under way across the river beside a crowded or choked bridge, when the next
    /// may start, when one was last wanted with no transport to fly it (more are built), and for
    /// the report how many were set up.
    ferry: Option<AirFerry>,
    ferry_next: u32,
    ferry_want: u32,
    ferry_n: u32,
    /// Mass overflow, eased over about a minute so a single big spend or a short stall does not
    /// flip decisions tick to tick: `spend_m / income_m`, and storage fill (`eco`'s `piling`).
    use_ema: f32,
    fill_ema: f32,
    /// For the report: land factories standing, and idle engineers assisting one right now.
    facs_n: u32,
    assist_n: u32,
    /// What each of our factories was last set to build (`eco`'s production loop): a cost guess
    /// for engineers choosing which one to assist (the dearest line first).
    fac_building: BTreeMap<u32, DefId>,
}

/// A siege: the target zone, when it began, when the wall last got weaker (a turret fell) and
/// how strong it was then, when it was last held, and whether the waiting is over (storm).
#[derive(Clone, Copy, Debug, Default)]
struct Siege {
    zone: usize,
    since: u32,
    eased: u32,
    wall: f32,
    last: u32,
    stormed: bool,
}

/// A task force: a few units sent to take a weakly held enemy zone (harass its extractors,
/// capture its buildings) while the main army does something else. Until `until`.
#[derive(Clone, Debug)]
struct Task {
    zone: usize,
    units: Vec<u32>,
    until: u32,
}

/// What blocks the road the army wants to take: wrecks on cells our own units cannot cross
/// (`Game.rubble_blocks`), found by comparing the way with and without them.
#[derive(Default)]
struct Choke {
    /// Last time it was looked for.
    tick: u32,
    /// The way is cut or more than twice as long as it would be.
    severe: bool,
    /// The way is obstructed at all (rubble costing a detour, or three or more heaps of it on the way):
    /// worth a scavenger's or a gun's time. Includes `severe`.
    clogged: bool,
    /// The way to the enemy goes over water (a bridge or ford): a chokepoint by itself, treated as one from
    /// `MIDGAME` on even when nothing lies on it yet.
    crossing: bool,
    /// Since when it has been severe.
    since: u32,
    /// Rubble on the open way, nearest to us first: position, and whether guns can shove it
    /// (a unit's wreck; the ruin of a building stays put).
    spots: Vec<(V2, bool)>,
    /// Dry ground just past the last rubble on the open way: where a ferry sets troops down.
    far: Option<V2>,
    /// Where the way crosses water (the middle of the bridge or ford) and the way's heading there,
    /// for an air ferry across the river beside it (`army`'s air ferry).
    bridge: Option<(V2, V2)>,
    /// The walking way over the straight distance from where the army is to its target.
    detour: f32,
    /// Where the way was looked for from and to.
    from: V2,
    to: V2,
}

/// An air ferry (`army`, `LR_AIOFF=airferry`): transports fly a short `Order::Ferry` loop over the river
/// beside the bridge the attack would have to squeeze over, from `pick` on our bank to `drop` on the
/// far one; the body's units on our side wait at `pick` and gather at `gather` once over, where the
/// march's step is held meanwhile. For attacking zone `zone` until `until`.
#[derive(Clone, Debug)]
struct AirFerry {
    zone: usize,
    pick: V2,
    drop: V2,
    gather: V2,
    /// The bridge (middle, heading) and the ferry line's own middle: which side of the river a unit is on.
    bridge: (V2, V2),
    mid: V2,
    transports: Vec<u32>,
    riders: Vec<u32>,
    until: u32,
}

impl AirFerry {
    /// Still on our side of the river (both crossing lines ahead of it).
    fn behind(&self, q: V2) -> bool {
        (q - self.bridge.0).dot(self.bridge.1) < -6.0 && (q - self.mid).dot(self.bridge.1) < -6.0
    }
}

/// Where to ferry across the river beside the bridge at `mid` (way heading `dir`): a line parallel to
/// the way, 30-150 to either side, over the narrowest water with free dry ground on both banks
/// and no crowd at either end. (pick on our bank, drop on the far one, middle of the water), best first.
fn ferry_sites(map: &MapData, occ: &[u8], census: &Census, mid: V2, dir: V2) -> Vec<(f32, V2, V2, V2)> {
    let open = |q: V2| {
        let (x, y) = map.cell_of(q);
        map.inside(x, y) && crate::map::passable(occ[map.idx(x, y)])
    };
    let deep = |q: V2| {
        let (x, y) = map.cell_of(q);
        map.inside(x, y) && map.blocked[map.idx(x, y)] == OCC_DEEP
    };
    let crowd = |q: V2| census.list.iter().filter(|c| !c.structure && !c.air && !c.hosted && c.hp > 0.0 && c.pos.dist(q) < 15.0).count();
    let side = dir.perp();
    let mut out = vec![];
    for k in 2..=10 {
        for sgn in [-1.0f32, 1.0] {
            let s = sgn * 15.0 * k as f32;
            let c = mid + side * s;
            // Along the line: the stretch of deep water nearest its middle.
            let ts: Vec<f32> = (-50..=50).map(|i| i as f32 * CELL).collect();
            let wet: Vec<bool> = ts.iter().map(|t| deep(c + dir * *t)).collect();
            let Some(w) = (0..ts.len()).filter(|&i| wet[i]).min_by(|&x, &y| ts[x].abs().total_cmp(&ts[y].abs())) else { continue };
            let (mut i0, mut i1) = (w, w);
            while i0 > 0 && wet[i0 - 1] {
                i0 -= 1;
            }
            while i1 + 1 < ts.len() && wet[i1 + 1] {
                i1 += 1;
            }
            // Dry free ground a little way back from either shore.
            let a = (1..=8).map(|j| ts[i0] - (j as f32 + 2.0) * CELL).map(|t| c + dir * t).find(|q| open(*q) && !deep(*q));
            let q = (1..=8).map(|j| ts[i1] + (j as f32 + 2.0) * CELL).map(|t| c + dir * t).find(|q| open(*q) && !deep(*q));
            let (Some(a), Some(q)) = (a, q) else { continue };
            let gap = a.dist(q);
            if gap > 110.0 || !map.on_map(a) || !map.on_map(q) || crowd(a) > 5 || crowd(q) > 3 {
                continue;
            }
            out.push((gap + s.abs() * 0.4, a, q, c + dir * ((ts[i0] + ts[i1]) * 0.5)));
        }
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

/// Infantry carried to buildings near the enemy or ahead of the attack (an airborne or
/// amphibious landing): who is on it, what carries them, until when it counts as under way.
#[derive(Clone, Debug)]
struct Landing {
    troops: Vec<u32>,
    carriers: Vec<u32>,
    until: u32,
}

impl Brain {
    /// One line for the self-test's report.
    pub fn debug(&self) -> String {
        let held = self.zones.iter().filter(|z| z.mine > 0.0).count();
        let known: f32 = self.zones.iter().map(|z| z.danger()).sum();
        format!(
            "{:?} {:?} {:?} wave {} zones {}/{} raiders {} enemy known {:.0} peak {:.0} air {:.0} use {:.0}% fill {:.0}% facs {} assist {} | {}",
            self.strategy, self.plan, self.phase, self.wave, held, self.zones.len(), self.raiders.len(), known, self.enemy_peak, self.enemy_air_peak, self.use_ema * 100.0, self.fill_ema * 100.0, self.facs_n, self.assist_n, self.note
        ) + &format!(" | revives {} trips {} housed {} abroad {} | focus {} storms {} works {} ({} stand) ferries {} | landings {} (air {} amphibious {} land {}) shelters {} hunts {} captures {} forward factories {} sieges {} salvos {} snipes {} tasks {} ({} out, took {}, beaten {}) attacks {} (won {} lost {} disasters {}) choke {} air ferries {}", self.stats[0], self.stats[1], self.stats[2], self.stats[3], self.acts[0], self.acts[1], self.acts[2], self.dug, self.acts[3], self.ops[0], self.ops[3], self.ops[4], self.ops[5], self.ops[1], self.ops[2], self.ops[6], self.fwd_facs, self.sieges, self.salvos, self.snipes, self.tasks_sent, self.tasks.iter().filter(|t| !t.units.is_empty()).count(), self.tasks_won, self.tasks_lost, self.atk[0], self.atk[1], self.atk[2], self.atk[3], if self.choke.clogged { self.choke.spots.len() } else { 0 }, self.ferry_n)
    }
    pub fn zone_at(&self, p: V2) -> usize {
        let mut best = (f32::MAX, 0);
        for (i, z) in self.zones.iter().enumerate() {
            let d = (z.pos - p).len2();
            if d < best.0 {
                best = (d, i);
            }
        }
        best.1
    }

    /// Cuts the map into zones (M28's land zones): every start position and control point is
    /// one, deposits join the nearest zone close by or found their own, and open ground far
    /// from all of them gets empty zones so that it is scouted and travelled through.
    fn init(&mut self, cx: &Ctx, me: u8) {
        let (map, game, defs) = (cx.map, cx.game, cx.defs);
        let n = map.nx;
        let p = &game.players[me as usize];
        self.data_hash = defs.hash;
        self.info = defs.units.iter().map(|d| info(defs, d, defs.factions.iter().any(|f| f.commander == Some(d.idx)))).collect();
        let cell_pos = |x: i32, y: i32| v2((x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL);
        let free_at = |q: V2| -> V2 {
            let (x, y) = map.cell_of(map.clamp(q));
            nearest_free(&map.blocked, map.dims(), x, y).map_or(q, |(x, y)| cell_pos(x, y))
        };
        // Ground connected by land gets one number (M27's pathing groups, M28's plateaus).
        let mut comp = vec![0u16; map.cells()];
        let mut next = 0u16;
        let mut flood = |comp: &mut Vec<u16>, q: V2| -> u16 {
            let (sx, sy) = map.cell_of(q);
            if !map.inside(sx, sy) || map.blocked[sy as usize * n + sx as usize] != 0 {
                return 0;
            }
            if comp[sy as usize * n + sx as usize] != 0 {
                return comp[sy as usize * n + sx as usize];
            }
            next += 1;
            let mut todo = VecDeque::from([(sx, sy)]);
            comp[sy as usize * n + sx as usize] = next;
            while let Some((x, y)) = todo.pop_front() {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (a, b) = (x + dx, y + dy);
                    if map.inside(a, b) {
                        let k = b as usize * n + a as usize;
                        if comp[k] == 0 && map.blocked[k] == 0 {
                            comp[k] = next;
                            todo.push_back((a, b));
                        }
                    }
                }
            }
            next
        };
        let home_comp = flood(&mut comp, free_at(p.start));
        // Amphibious vehicles also drive through shallow water.
        let mut acomp = vec![0u16; map.cells()];
        let mut anext = 0u16;
        let mut aflood = |acomp: &mut Vec<u16>, q: V2| -> u16 {
            let (sx, sy) = map.cell_of(q);
            let ok = |k: usize| passable_for(map.blocked[k], crate::map::WAY_AMPH);
            if !map.inside(sx, sy) || !ok(sy as usize * n + sx as usize) {
                return 0;
            }
            if acomp[sy as usize * n + sx as usize] != 0 {
                return acomp[sy as usize * n + sx as usize];
            }
            anext += 1;
            let mut todo = VecDeque::from([(sx, sy)]);
            acomp[sy as usize * n + sx as usize] = anext;
            while let Some((x, y)) = todo.pop_front() {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (a, b) = (x + dx, y + dy);
                    if map.inside(a, b) {
                        let k = b as usize * n + a as usize;
                        if acomp[k] == 0 && ok(k) {
                            acomp[k] = anext;
                            todo.push_back((a, b));
                        }
                    }
                }
            }
            anext
        };
        let home_acomp = aflood(&mut acomp, free_at(p.start));
        // Water between us and an enemy start: a river to cross.
        self.wet = game.players.iter().filter(|o| hostile(p.team, o.team)).any(|o| {
            (1..60).any(|k| {
                let (x, y) = map.cell_of(p.start + (o.start - p.start) * (k as f32 / 60.0));
                map.inside(x, y) && map.blocked[y as usize * n + x as usize] == OCC_DEEP
            })
        });
        let mut zs: Vec<Zone> = vec![];
        let nearest = |zs: &[Zone], q: V2| zs.iter().enumerate().map(|(i, z)| (z.pos.dist(q), i)).min_by(|a, b| a.0.total_cmp(&b.0));
        for (k, pl) in game.players.iter().enumerate() {
            match nearest(&zs, pl.start) {
                Some((d, _)) if d < 12.0 => {}
                _ => zs.push(Zone { pos: pl.start, base: Some(k as u8), ..Default::default() }),
            }
        }
        for (k, cp) in game.points.iter().enumerate() {
            match nearest(&zs, cp.pos) {
                Some((d, i)) if d < 14.0 => zs[i].cp = zs[i].cp.or(Some(k)),
                _ => zs.push(Zone { pos: cp.pos, cp: Some(k), ..Default::default() }),
            }
        }
        let fixed = zs.len();
        for (k, d) in map.deposits.iter().enumerate() {
            match nearest(&zs, *d) {
                Some((dist, i)) if dist < 26.0 => zs[i].deposits.push(k),
                _ => zs.push(Zone { pos: *d, deposits: vec![k], ..Default::default() }),
            }
        }
        for z in zs.iter_mut().skip(fixed) {
            let sum = z.deposits.iter().fold(v2(0.0, 0.0), |a, k| a + map.deposits[*k]);
            z.pos = sum * (1.0 / z.deposits.len().max(1) as f32);
        }
        let step = 44.0;
        let mut y = step * 0.5;
        while y < map.world_z() {
            let mut x = step * 0.5;
            while x < map.world_x() {
                let q = v2(x, y);
                let (cx_, cy_) = map.cell_of(q);
                if map.inside(cx_, cy_) && map.blocked[cy_ as usize * n + cx_ as usize] == 0 && zs.iter().all(|z| z.pos.dist(q) > 40.0) {
                    zs.push(Zone { pos: q, ..Default::default() });
                }
                x += step;
            }
            y += step;
        }
        for z in zs.iter_mut() {
            z.pos = free_at(z.pos);
            z.comp = flood(&mut comp, z.pos);
            z.reachable = z.comp != 0 && z.comp == home_comp;
            z.acomp = aflood(&mut acomp, z.pos);
            z.areach = z.acomp != 0 && z.acomp == home_acomp;
            z.d_home = z.pos.dist(p.start);
            z.enemy_pos = z.pos;
        }
        // Neighbours: two zones with no third one between them (Gabriel graph).
        for i in 0..zs.len() {
            for j in i + 1..zs.len() {
                let mid = (zs[i].pos + zs[j].pos) * 0.5;
                let r2 = (zs[i].pos - zs[j].pos).len2() * 0.25;
                if r2 < 90.0 * 90.0 && !(0..zs.len()).any(|k| k != i && k != j && (zs[k].pos - mid).len2() < r2 * 0.98) {
                    zs[i].adj.push(j);
                    zs[j].adj.push(i);
                }
            }
        }
        for z in zs.iter_mut() {
            z.adj_wet = vec![false; z.adj.len()];
        }
        for i in 0..zs.len() {
            for k in 0..zs[i].adj.len() {
                let (a, q) = (zs[i].pos, zs[zs[i].adj[k]].pos);
                zs[i].adj_wet[k] = (1..32).any(|t| {
                    let (x, y) = map.cell_of(a + (q - a) * (t as f32 / 32.0));
                    map.inside(x, y) && map.blocked[map.idx(x, y)] == OCC_DEEP
                });
            }
        }
        self.zones = zs;
        self.dep_zone = map.deposits.iter().map(|d| self.zone_at(*d)).collect();
        self.home = self.zone_at(p.start);
        self.foes = u16::MAX;
        self.set_front(cx, me);
    }

    /// Where the front runs: every zone's `front` and the direction to the nearest enemy start,
    /// from the enemies still in the game. Redone when one is defeated, so that its half of the
    /// map becomes ours to expand into instead of staying "near the enemy" for ever.
    fn set_front(&mut self, cx: &Ctx, me: u8) {
        let game = cx.game;
        let p = &game.players[me as usize];
        let foes = game.players.iter().enumerate().filter(|(_, o)| o.alive && hostile(p.team, o.team)).fold(0u16, |a, (k, _)| a | 1 << k);
        if foes == self.foes {
            return;
        }
        self.foes = foes;
        let enemy_starts: Vec<V2> = game.players.iter().filter(|o| o.alive && hostile(p.team, o.team)).map(|o| o.start).collect();
        for z in self.zones.iter_mut() {
            let d_enemy = enemy_starts.iter().map(|s| s.dist(z.pos)).fold(f32::MAX, f32::min);
            z.front = if d_enemy == f32::MAX { 0.5 } else { z.d_home / (z.d_home + d_enemy).max(1.0) };
        }
        let target = enemy_starts.iter().min_by(|a, b| a.dist(p.start).total_cmp(&b.dist(p.start))).copied().unwrap_or(cx.map.center());
        self.fwd = (target - p.start).norm();
        if self.fwd.len2() < 0.5 {
            self.fwd = v2(1.0, 0.0);
        }
    }

    /// Updates the memory of enemy units and every zone's figures.
    fn refresh(&mut self, cx: &Ctx, me: u8, team: u8) {
        let (census, defs) = (cx.census, cx.defs);
        let tick = cx.game.tick;
        for c in &census.list {
            // (Sandbags and trenches are no targets.)
            if hostile(team, c.team) && c.known_to(team) && !c.hosted && !c.fieldwork && !c.mine && c.hp > 0.0 {
                self.memory.insert(c.id, Seen { def: c.def, pos: c.pos, tick, structure: c.structure, air: c.air, team: c.team, hp: c.hp / c.max_hp.max(1.0), known: true });
            }
        }
        // Buildings are remembered until they are gone, moving units for half a minute.
        self.memory.retain(|id, s| {
            s.known = s.tick == tick;
            census.get(*id).map_or(false, |c| c.hp > 0.0 && hostile(team, c.team)) && (s.structure || tick - s.tick < 300)
        });
        for z in self.zones.iter_mut() {
            z.ally = 0.0;
            z.own = 0.0;
            z.mine = 0.0;
            z.turrets = 0;
            z.enemy = 0.0;
            z.enemy_static = 0.0;
            z.enemy_aa = 0.0;
            z.enemy_air = 0.0;
            z.crowd = 0.0;
            z.prize = 0.0;
            z.boss = false;
        }
        for c in &census.list {
            if c.owner != me && !c.structure && !c.air && !c.hosted && c.hp > 0.0 && c.known_to(team) {
                let zi = self.zone_at(c.pos);
                self.zones[zi].crowd += 1.0;
            }
        }
        for c in &census.list {
            if c.team != team || c.hosted {
                continue;
            }
            let d = defs.get(c.def);
            let inf = self.info[c.def as usize];
            let zi = self.zone_at(c.pos);
            let z = &mut self.zones[zi];
            if c.structure {
                z.own += inf.mass;
                if c.owner == me {
                    z.mine += inf.mass;
                    if inf.threat > 0.0 {
                        z.turrets += 1;
                    }
                }
            }
            if c.done && !c.air {
                z.ally += inf.threat;
            }
            if c.done && z.pos.dist(c.pos) < d.vision.max(c.radius + 8.0) {
                z.seen = tick;
            }
            let radar = d.radar_reach() * 0.85;
            if c.done && !c.paused && radar > 0.0 {
                for z in self.zones.iter_mut() {
                    if z.pos.dist(c.pos) < radar {
                        z.radar = tick;
                    }
                }
            }
        }
        let mut centre: Vec<(V2, f32)> = vec![(v2(0.0, 0.0), 0.0); self.zones.len()];
        let (mut total, mut air) = (0.0, 0.0);
        let mut mix = vec![0.0f32; defs.rules.armor_names.len().max(1)];
        let (mut emix, mut missiles, mut dmg) = ([0.0f32; 8], 0.0f32, 0.0f32);
        for s in self.memory.values().filter(|s| !s.air && s.team != TEAM_HOSTILE) {
            let d = defs.get(s.def);
            let inf = self.info[s.def as usize];
            if !s.structure {
                let k = d.armor_id.min(mix.len() - 1);
                mix[k] += inf.mass;
            }
            if inf.threat > 0.0 {
                for (k, share) in inf.dtypes.iter().enumerate() {
                    emix[k] += share * inf.mass;
                }
                dmg += inf.mass;
                if d.weapons.iter().any(|w| w.hits_land && w.kind == WeaponKind::Missile) {
                    missiles += inf.mass;
                }
            }
        }
        if self.mix.len() != mix.len() {
            self.mix = vec![0.0; mix.len()];
        }
        for (a, b) in self.mix.iter_mut().zip(&mix) {
            *a = (*a * 0.998).max(*b);
        }
        if dmg > 0.0 {
            for (a, b) in self.emix.iter_mut().zip(&emix) {
                *a = *a * 0.98 + 0.02 * b / dmg;
            }
            self.missiles = self.missiles * 0.98 + 0.02 * missiles / dmg;
        }
        for s in self.memory.values() {
            let inf = self.info[s.def as usize];
            let zi = self.zone_at(s.pos);
            let z = &mut self.zones[zi];
            let player = s.team != TEAM_HOSTILE;
            if player && cx.defs.factions.iter().any(|f| f.commander == Some(s.def)) {
                z.boss = true;
            }
            let mut weight = inf.mass.max(10.0);
            if s.structure {
                z.enemy_static += inf.threat;
                z.enemy_aa += inf.aa;
                if player {
                    z.prize += if inf.threat > 0.0 { inf.mass * 0.4 } else { inf.mass };
                }
            } else if s.air {
                z.enemy_air += inf.threat.max(inf.aa);
                air += inf.threat.max(inf.aa);
                weight = 0.0;
            } else {
                z.enemy += inf.threat;
                z.enemy_aa += inf.aa;
                total += inf.threat;
                if player {
                    z.prize += inf.threat * 0.3;
                }
            }
            centre[zi].0 = centre[zi].0 + s.pos * weight;
            centre[zi].1 += weight;
        }
        for (z, c) in self.zones.iter_mut().zip(centre) {
            z.enemy_pos = if c.1 > 0.0 { c.0 * (1.0 / c.1) } else { z.pos };
            // An enemy base is as strong as it was when last looked at; one never scouted is
            // assumed to hold an army that grows with the length of the game.
            let enemy_base = z.base.map_or(false, |o| cx.game.players[o as usize].alive && hostile(team, cx.game.players[o as usize].team));
            z.guess = if !enemy_base {
                0.0
            } else if tick - z.seen < 50 || z.enemy > 0.0 {
                z.danger()
            } else if z.seen == 0 {
                tick as f32 * 0.4
            } else {
                z.guess
            };
            if z.enemy > 0.0 && z.own > 0.0 {
                z.alert = tick;
            }
        }
        self.enemy_peak = (self.enemy_peak * 0.997).max(total);
        self.enemy_air_peak = (self.enemy_air_peak * 0.997).max(air);
    }

    /// What taking a zone is worth to the main army. An enemy start nobody has looked at yet is
    /// assumed to hold a base; control points nobody of ours holds count in that game mode.
    fn worth(&self, cx: &Ctx, team: u8, z: &Zone) -> f32 {
        let mut v = z.prize;
        if let Some(o) = z.base {
            let pl = &cx.game.players[o as usize];
            if pl.alive && hostile(team, pl.team) && z.seen == 0 {
                v += 600.0;
            }
        }
        if let Some(cp) = z.cp.and_then(|k| cx.game.points.get(k)) {
            if cp.owner != team {
                v += 500.0;
            }
        }
        // Killing the commander ends the enemy: the army goes for it, not for the outposts round it.
        if z.boss {
            v += 1500.0;
        }
        v
    }

    /// How well a unit type fits against what the enemy fields (1 = no better or worse than
    /// any other): its damage against the enemy's armor classes (small arms do next to nothing
    /// to tanks), how much of the enemy's damage its own armor takes, and reactive armor while
    /// the enemy fights with missiles.
    fn counter(&self, defs: &Defs, d: &UnitDef, lean: f32) -> f32 {
        let inf = self.info[d.idx as usize];
        let total: f32 = self.mix.iter().sum();
        let hit = if total > 0.0 && inf.dps > 0.0 {
            self.mix.iter().enumerate().map(|(a, m)| m * inf.dtypes.iter().enumerate().map(|(t, s)| s * defs.armor_mult(t, a)).sum::<f32>()).sum::<f32>() / total
        } else {
            1.0
        };
        let e: f32 = self.emix.iter().sum();
        let taken = if e > 0.01 { self.emix.iter().enumerate().map(|(t, s)| s * defs.armor_mult(t, d.armor_id)).sum::<f32>() / e } else { 1.0 };
        let era = if d.reactive.is_some() { 1.0 + 1.5 * self.missiles } else { 1.0 };
        if off("counter") {
            return 1.0;
        }
        fm::powf(hit.clamp(0.05, 2.0), 1.5 * lean) / fm::powf(0.4 + 0.6 * taken.clamp(0.1, 2.0), lean) * era
    }

    /// Where the army gathers and falls back to: our safe zone closest to the enemy, and the
    /// spot in it (a little on our side of its centre).
    fn rally(&self, map: &MapData, start: V2) -> (usize, V2) {
        let zi = (0..self.zones.len())
            .filter(|&i| {
                let z = &self.zones[i];
                i == self.home || (z.mine > 0.0 && z.reachable && z.safe() && z.front < 0.6)
            })
            .max_by(|&x, &y| self.zones[x].front.total_cmp(&self.zones[y].front))
            .unwrap_or(self.home);
        let z = self.zones[zi].pos;
        let q = map.clamp(z + (start - z).norm() * 6.0 + self.fwd * if zi == self.home { 16.0 } else { 0.0 });
        let (x, y) = map.cell_of(q);
        (zi, nearest_free(&map.blocked, map.dims(), x, y).map_or(q, |(x, y)| v2((x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL)))
    }

    /// How hard to press an advantage, 0 (even) to 1 (2.5 times the enemy or more): smaller and
    /// earlier waves, less superiority asked of each attack, less ready to fall back, more factories.
    /// An army well ahead used to wait for the same big wave as an even one, and let the enemy rebuild.
    fn press(&self) -> f32 {
        if off("press") {
            return 0.0;
        }
        ((self.edge - 1.4) / 1.1).clamp(0.0, 1.0)
    }

    /// The plan to win by (`Plan`), kept 90 s at least unless the edge is lost.
    fn pick_plan(&mut self, cx: &Ctx, team: u8) {
        let tick = cx.game.tick;
        if off("plan") {
            self.plan = Plan::Hold;
            return;
        }
        let lost = self.plan != Plan::Hold && self.edge < 0.9;
        if tick < self.plan_since + 900 && !lost {
            return;
        }
        let dug: f32 = self.zones.iter().map(|z| z.enemy_static).sum();
        let outposts = self
            .zones
            .iter()
            .filter(|z| z.prize > 0.0 && z.enemy_static <= 0.0 && !z.base.is_some_and(|o| cx.game.players[o as usize].alive && hostile(team, cx.game.players[o as usize].team)))
            .count();
        let next = if self.edge < 1.1 || tick < 2400 {
            Plan::Hold
        } else if dug > 0.8 * self.enemy_peak + 300.0 {
            Plan::Siege
        } else if self.edge >= 1.5 {
            Plan::Storm
        } else if outposts >= 3 {
            Plan::Starve
        } else {
            Plan::Hold
        };
        if next != self.plan {
            self.plan = next;
            self.plan_since = tick;
        }
    }

    fn defence(&self, z: &Zone) -> f32 {
        (z.danger() + 0.5 * z.adj.iter().map(|a| self.zones[*a].enemy).sum::<f32>()).max(z.guess)
    }

    /// The zone the main army should take next (RNG's zone score: value over distance, scaled
    /// down by how strong the enemy is there), or nothing if every prize is too well defended.
    fn pick_target(&self, cx: &Ctx, team: u8, from: V2, force: f32, pf: &Profile) -> Option<usize> {
        self.pick_target_of(cx, team, from, force, pf, true).or_else(|| self.pick_target_of(cx, team, from, force, pf, false))
    }

    /// `big`: only prizes worth the main army (an enemy base, its commander, a control point, or
    /// worth a twentieth of the force): lone extractors are the task forces' job (whole armies
    /// used to walk the map from one extractor to the next).
    fn pick_target_of(&self, cx: &Ctx, team: u8, from: V2, force: f32, pf: &Profile, big: bool) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        let mut any = false;
        // How far away a zone is the way the army would go: round the enemy's strength, the crowded
        // bridges and the choked roads (`costs`). A base behind a quiet forest beats one past the
        // big fight in the middle of the map, which straight distance never saw.
        let (reach, _) = if off("flank") { (vec![], vec![]) } else { self.costs(self.zone_at(from), force) };
        for (i, z) in self.zones.iter().enumerate() {
            let v = self.worth(cx, team, z);
            if v <= 0.0 || !z.reachable || (self.avoid.0 == i && cx.game.tick < self.avoid.1) {
                continue;
            }
            any = true;
            let base = z.base.is_some_and(|o| cx.game.players[o as usize].alive && hostile(team, cx.game.players[o as usize].team));
            if big && pf.tasks > 0 && !off("tasks") && !base && !z.boss && z.cp.is_none() && v < 0.05 * force {
                continue;
            }
            if big && self.tasks.iter().any(|t| t.zone == i) {
                continue;
            }
            let def = self.defence(z);
            if force < pf.attack * def {
                continue;
            }
            let v = if base && self.plan == Plan::Storm { v * 2.5 } else { v };
            let way = reach.get(i).copied().filter(|d| *d < f32::MAX).unwrap_or(from.dist(z.pos)).max(from.dist(z.pos));
            let score = v / (60.0 + way) / (1.0 + def / force.max(1.0));
            if best.map_or(true, |b| score > b.0) {
                best = Some((score, i));
            }
        }
        if best.is_none() && !any {
            // Nothing known anywhere: sweep the zone we have not seen for the longest time.
            let tick = cx.game.tick;
            return self.zones.iter().enumerate().filter(|(i, z)| z.reachable && *i != self.home && z.front > 0.35).max_by_key(|(_, z)| tick - z.seen).map(|(i, _)| i);
        }
        best.map(|b| b.1)
    }

    /// Where an army already in the field goes next: the best zone it can take, else the nearest
    /// enemy base it would not have to fall back from at once (the enemy is to be finished, not
    /// left alone once the outposts are gone).
    fn next_target(&self, cx: &Ctx, team: u8, from: V2, force: f32, pf: &Profile) -> Option<usize> {
        self.pick_target(cx, team, from, force, pf).or_else(|| {
            let tick = cx.game.tick;
            (0..self.zones.len())
                .filter(|&i| {
                    let z = &self.zones[i];
                    let base = z.base.map_or(false, |o| cx.game.players[o as usize].alive && hostile(team, cx.game.players[o as usize].team));
                    (base || z.boss) && z.reachable && !(self.avoid.0 == i && tick < self.avoid.1) && force >= pf.retreat * 1.2 * self.defence(z)
                })
                .min_by(|&x, &y| from.dist(self.zones[x].pos).total_cmp(&from.dist(self.zones[y].pos)))
        })
    }

    /// The enemy commander to go all out for: in sight and hurt, or caught near a strong force of
    /// ours. Once picked it stays the target while it is remembered (half a minute out of sight),
    /// so the army does not turn round each time it slips out of view.
    fn spot_kill(&mut self, cx: &Ctx) {
        if self.kill != 0 && self.memory.contains_key(&self.kill) {
            return;
        }
        self.kill = 0;
        for (id, s) in &self.memory {
            let commander = s.team != TEAM_HOSTILE && cx.defs.factions.iter().any(|f| f.commander == Some(s.def));
            if commander && s.known {
                let z = &self.zones[self.zone_at(s.pos)];
                if s.hp < 0.5 || z.ally > 1.8 * (self.defence(z) + 400.0) {
                    self.kill = *id;
                }
            }
        }
    }

    /// Cost of travelling from zone `a` to every zone (Dijkstra over the zone graph), and the zone
    /// each is reached from. Distance weighed by the known enemy strength on the way (turrets
    /// double: they do not move off the road, so the way round them is better), river crossings
    /// (bridges are chokepoints: armies of every side pile up on them) and roads choked with rubble.
    /// The last zone's own defence is not counted here (`pick_target_of` weighs it on its own).
    fn costs(&self, a: usize, force: f32) -> (Vec<f32>, Vec<usize>) {
        let n = self.zones.len();
        let mut dist = vec![f32::MAX; n];
        let mut reach = vec![f32::MAX; n];
        let mut prev = vec![usize::MAX; n];
        let mut done = vec![false; n];
        dist[a] = 0.0;
        reach[a] = 0.0;
        // (Costs are never negative: their bit patterns sort as the numbers do.)
        let mut heap = std::collections::BinaryHeap::new();
        heap.push(std::cmp::Reverse((0u32, a)));
        let choked: Vec<usize> = if self.choke.clogged { self.choke.spots.iter().map(|s| self.zone_at(s.0)).collect() } else { vec![] };
        let flank = !off("flank");
        loop {
            let Some(std::cmp::Reverse((_, u))) = heap.pop() else { break };
            if done[u] {
                continue;
            }
            done[u] = true;
            for (k, &v) in self.zones[u].adj.iter().enumerate() {
                let z = &self.zones[v];
                if done[v] || !z.reachable {
                    continue;
                }
                let len = self.zones[u].pos.dist(z.pos);
                let risk = (z.enemy + z.enemy_static * if off("bypass") { 1.0 } else { 2.0 }) / (force + 50.0);
                let mut w = if flank { (1.0 + 3.0 * risk).min(12.0) } else { 1.0 + risk * 2.0 };
                if flank {
                    if self.zones[u].adj_wet.get(k).copied().unwrap_or(false) {
                        w *= 1.4;
                    }
                    if choked.contains(&v) {
                        w *= 1.6;
                    }
                    // Crowds (the armies of other players, friend or foe, packed into one place): a way round.
                    w *= 1.0 + (z.crowd / 40.0).min(2.0);
                }
                let d = dist[u] + len * w;
                if d < dist[v] {
                    dist[v] = d;
                    prev[v] = u;
                    heap.push(std::cmp::Reverse((d.to_bits(), v)));
                    // To arrive (attack) there, its own defence aside.
                    reach[v] = dist[u] + len * if flank && self.zones[u].adj_wet.get(k).copied().unwrap_or(false) { 1.4 } else { 1.0 };
                }
            }
        }
        (reach, prev)
    }

    /// Zones to travel through from `a` to `b`, keeping away from defended ones (M28), crowded
    /// river crossings and choked roads (`costs`).
    fn route(&self, a: usize, b: usize, force: f32) -> Vec<usize> {
        let (_, prev) = self.costs(a, force);
        if a == b {
            return vec![a];
        }
        if prev[b] == usize::MAX {
            return vec![a, b];
        }
        let mut path = vec![b];
        while *path.last().unwrap() != a {
            path.push(prev[*path.last().unwrap()]);
        }
        path.reverse();
        path
    }

    /// M27's strategic overseer: one grand strategy from the balance of forces.
    fn pick_strategy(&mut self, cx: &Ctx, me: u8, team: u8, mine: &[Mine]) {
        let tick = cx.game.tick;
        if tick < self.strategy_tick {
            return;
        }
        self.strategy_tick = tick + 100;
        let p = &cx.game.players[me as usize];
        let mut army = 0.0;
        let mut strike = 0.0;
        let mut air_fac = false;
        for m in mine.iter().filter(|m| !m.uc) {
            let inf = self.info[m.def as usize];
            match inf.role {
                Role::Tank | Role::Arty | Role::Aa => army += inf.threat,
                Role::Bomber => strike += inf.mass,
                _ => {}
            }
            let d = cx.defs.get(m.def);
            air_fac |= d.is_factory() && d.builds.iter().any(|b| cx.defs.get(*b).is_air());
        }
        let secs = tick / 10;
        let enemy_aa: f32 = self.zones.iter().map(|z| z.enemy_aa).sum();
        let near = self.zones.iter().filter(|z| z.base.map_or(false, |o| hostile(team, cx.game.players[o as usize].team) && cx.game.players[o as usize].alive)).map(|z| z.d_home).fold(f32::MAX, f32::min);
        let home = &self.zones[self.home];
        let home_safe = home.enemy < home.ally * 0.5 + 50.0;
        // The enemy commander in sight and hurt, or caught by our army (`spot_kill`): everything goes for it.
        // A strategy is kept a minute at least (it flipped between Turtle and Main every ten
        // seconds, each time changing the force an attack waits for), and Turtle is left only
        // once the balance is clearly better than the one that started it.
        let turtle = if self.strategy == Strategy::Turtle { self.enemy_peak > 1.2 * army + 100.0 } else { self.enemy_peak > 1.6 * army + 200.0 };
        let next = if self.kill != 0 {
            Strategy::Kill
        } else if secs > 480 && turtle {
            Strategy::Turtle
        } else if secs < 360 && near < cx.map.extent() * 0.6 && self.wave < 2 {
            Strategy::Rush
        } else if secs > 360 && air_fac && enemy_aa < strike * 0.5 + 250.0 && self.enemy_air_peak < 300.0 && p.income_m > 12.0 {
            Strategy::Air
        } else if secs > 240 && home_safe && self.enemy_peak < 150.0 && army < 1500.0 {
            // Nobody about: grow the economy. (It used to go Eco when its army was twice the
            // enemy's, and so threw a won position away: an advantage is pressed, in Main.)
            Strategy::Eco
        } else {
            Strategy::Main
        };
        if next != self.strategy && (next == Strategy::Kill || self.strategy == Strategy::Kill || tick >= self.strategy_since + 600 || off("hold")) {
            self.strategy = next;
            self.strategy_since = tick;
        }
    }
}

// ---------------------------------------------------------------------------- one update

/// `LR_AIOFF=bounds,crescent,...`: switches parts of the AI off, to measure what each is worth
/// (`--selftest` duels against `simple`). Read once.
/// Test knob: `LR_ATK<k>=x` scales player k's attack ratio and minimum force (threshold sweeps).
fn atk_scale(me: u8) -> f32 {
    std::env::var(format!("LR_ATK{}", me)).ok().and_then(|v| v.parse().ok()).unwrap_or(1.0)
}

/// An attack of the main army is over: tally it.
fn atk_end(atk: &mut [u32; 4], at_launch: &mut f32, took: u32, force: f32) {
    if *at_launch <= 0.0 {
        return;
    }
    if took > 0 {
        atk[1] += 1;
    } else {
        atk[2] += 1;
    }
    if force < 0.5 * *at_launch {
        atk[3] += 1;
    }
    *at_launch = 0.0;
}

fn off(what: &str) -> bool {
    static OFF: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    OFF.get_or_init(|| std::env::var("LR_AIOFF").map(|v| v.split(',').map(|x| x.trim().to_string()).collect()).unwrap_or_default()).iter().any(|x| x == what)
}

/// How far the attacking body moves in one bound.
const BOUND: f32 = 35.0;

pub fn run(b: &mut Brain, rng: &mut Rng, kind: AiKind, reclaim: bool, me: u8, cx: &Ctx, mine: &[Mine], out: &mut Vec<Command>) {
    let team = cx.game.players[me as usize].team;
    if b.zones.is_empty() || b.data_hash != cx.defs.hash || b.info.len() != cx.defs.units.len() {
        b.init(cx, me);
    }
    b.set_front(cx, me);
    b.refresh(cx, me, team);
    b.spot_kill(cx);
    if kind == AiKind::Overseer {
        b.pick_strategy(cx, me, team, mine);
    }
    let mut pf = profile(kind, b.strategy);
    if off("infantry") {
        pf.infantry = 0.0;
    }
    if off("works") {
        pf.works = 0;
    }
    update_choke(b, cx, me);
    pf.landing = landing_want(b, &pf, cx.game.tick);
    eco(b, rng, &pf, reclaim, me, cx, mine, out);
    army(b, &pf, me, cx, mine, out);
}

/// **Choked roads** (`Brain::choke`): wrecks block land paths while `Game.rubble_blocks` is on, and a bridge
/// strewn with them stops an army the static zone map still thinks has a road. Every 10 s, with rubble on the
/// map, the way from the rally point to the target (the zone attacked, else the nearest enemy start) is searched
/// on `Nav.occ` as it is and with the rubble cleared. Cut off, or more than twice as long (+ 60), is `severe`;
/// the rubble on the clear way becomes `spots`. Answers: scavengers are built and sent to reclaim it (idle
/// engineers when there are none), tanks and guns in range shell wrecks of units (blasts shove them aside:
/// `rules.rubble_push`), and landings / ferries by amphibious carriers become likelier (`landing_want`).
/// `LR_AIOFF=choke` switches it off.
fn update_choke(b: &mut Brain, cx: &Ctx, me: u8) {
    let tick = cx.game.tick;
    if tick < b.choke.tick + 100 {
        return;
    }
    b.choke.tick = tick;
    let was = b.choke.clogged;
    b.choke.severe = false;
    b.choke.clogged = false;
    b.choke.crossing = false;
    b.choke.spots.clear();
    b.choke.far = None;
    b.choke.bridge = None;
    b.choke.detour = 1.0;
    if off("choke") || !(!cx.nav.rubble.is_empty() || (b.wet && tick >= 3000)) {
        return;
    }
    let (map, p) = (cx.map, &cx.game.players[me as usize]);
    let (_, rally) = b.rally(map, p.start);
    // An army out in the field meets the rubble between it and its target, not the rubble
    // between the rally point and the target (the way it has already come, or never takes).
    let rally = if matches!(b.phase, Phase::Attack(_)) && !b.body.is_empty() && !off("flank") { b.step } else { rally };
    let to = match b.phase {
        Phase::Attack(zi) => b.zones[zi].enemy_pos,
        _ => match cx.game.players.iter().filter(|o| hostile(p.team, o.team)).map(|o| o.start).min_by(|x, y| x.dist(rally).total_cmp(&y.dist(rally))) {
            Some(q) => q,
            None => return,
        },
    };
    let mut open = cx.nav.occ.clone();
    for &c in &cx.nav.rubble {
        if open[c as usize] == OCC_RUBBLE {
            open[c as usize] = 0;
        }
    }
    thread_local!(static SCRATCH: std::cell::RefCell<PathScratch> = Default::default());
    let (open_way, real_way) = SCRATCH.with(|sc| {
        let mut sc = sc.borrow_mut();
        (find_path(&open, map.dims(), rally, to, WAY_LAND, &mut sc), find_path(&cx.nav.occ, map.dims(), rally, to, WAY_LAND, &mut sc))
    });
    // (Paths run from the goal back to the start.)
    let (Some(open_end), Some(real_end)) = (open_way.first().copied(), real_way.first().copied()) else { return };
    let len = |way: &[V2]| -> f32 { way.iter().rev().fold((rally, 0.0), |(at, sum), q| (*q, sum + at.dist(*q))).1 };
    let cut = real_end.dist(open_end) > 8.0;
    let (l_open, l_real) = (len(&open_way), len(&real_way));
    // The open way in steps of a cell, in walking order.
    let mut samples: Vec<V2> = vec![];
    let mut at = rally;
    for q in open_way.iter().rev() {
        let d = at.dist(*q);
        let k = (d / CELL).ceil().max(1.0) as usize;
        for i in 1..=k {
            samples.push(at + (*q - at) * (i as f32 / k as f32));
        }
        at = *q;
    }
    let near = |q: V2, r: i32, f: &dyn Fn(u8) -> bool| -> bool {
        let (cx0, cy0) = map.cell_of(q);
        (-r..=r).any(|dy| (-r..=r).any(|dx| map.inside(cx0 + dx, cy0 + dy) && f(cx.nav.occ[map.idx(cx0 + dx, cy0 + dy)])))
    };
    // Water beside the way: a bridge or a ford. Troops set down on dry ground past the last of it.
    let wet_at = samples.iter().rposition(|q| near(*q, 3, &|o| o == OCC_DEEP));
    b.choke.crossing = wet_at.is_some();
    if let (Some(i1), Some(i0)) = (wet_at, samples.iter().position(|q| near(*q, 3, &|o| o == OCC_DEEP))) {
        let a = samples[i0.saturating_sub(4)];
        let q = samples[(i1 + 4).min(samples.len() - 1)];
        if (q - a).len2() > 1.0 {
            b.choke.bridge = Some((samples[(i0 + i1) / 2], (q - a).norm()));
        }
    }
    b.choke.detour = l_real / rally.dist(to).max(1.0);
    b.choke.from = rally;
    b.choke.to = to;
    let mut far = wet_at.and_then(|i| samples.iter().skip(i + 10).find(|q| !near(**q, 3, &|o| o == OCC_DEEP || o == OCC_RUBBLE)).copied());
    let mut spots: Vec<(V2, bool)> = vec![];
    let mut last = None;
    for (i, q) in samples.iter().enumerate() {
        if near(*q, 1, &|o| o == OCC_RUBBLE) {
            last = Some(i);
            if !spots.iter().any(|s| s.0.dist(*q) < 6.0) && spots.len() < 8 {
                let shove = cx.wrecks.0.iter().any(|w| w.1.dist(*q) < 6.0 && !(cx.defs.get(w.3).is_structure() && w.4 <= 0.0));
                spots.push((*q, shove));
            }
        }
    }
    // (Lenient: a few heaps on a bridge already pile the army up behind them.)
    let severe = cut || l_real > l_open * 1.6 + 40.0;
    if !spots.is_empty() && (severe || l_real > l_open * 1.08 + 6.0 || spots.len() >= 2) {
        b.choke.severe = severe;
        b.choke.clogged = true;
        b.choke.spots = spots;
        if !was {
            b.choke.since = tick;
        }
        if let Some(i) = last {
            far = samples.iter().skip(i + 10).find(|q| !near(**q, 2, &|o| o == OCC_RUBBLE || o == OCC_DEEP)).or(samples.last()).copied().filter(|_| severe || far.is_none()).or(far);
        }
    }
    b.choke.far = far;
}

/// From this tick on (20 minutes) armies are big enough for a bridge to be a chokepoint worth planning round.
const MIDGAME: u32 = 12000;

/// Landings and ferries are likelier with a river between the armies, and with a choked road.
fn landing_want(b: &Brain, pf: &Profile, tick: u32) -> f32 {
    if pf.landing <= 0.0 || off("landing") {
        return pf.landing;
    }
    let mut l = pf.landing;
    if b.wet {
        l = (l * 1.5 + 0.2).min(1.0);
    }
    if b.choke.clogged {
        l = l.max(0.6);
    }
    if b.choke.severe {
        l = l.max(0.8);
    }
    if b.choke.crossing && tick >= MIDGAME {
        l = l.max(0.6);
    }
    l
}

fn weighted<'a>(rng: &mut Rng, pool: &[&'a UnitDef], weight: impl Fn(&UnitDef) -> f32) -> Option<&'a UnitDef> {
    let sum: f32 = pool.iter().map(|d| weight(d)).sum();
    let mut roll = rng.f() * sum;
    for d in pool {
        roll -= weight(d);
        if roll <= 0.0 {
            return Some(d);
        }
    }
    pool.last().copied()
}

/// Engineers, factories and upgrades.
/// A factory making land (`air` false) or air units (not a shipyard).
fn fac_kind(defs: &Defs, d: &UnitDef, air: bool) -> bool {
    d.is_factory() && !d.shore && d.builds.iter().any(|x| defs.get(*x).is_air() == air && !defs.get(*x).is_structure() && !defs.get(*x).is_naval())
}

/// The state of an AI's economy in one think, worked out at the start of `eco`: what it has and has
/// ordered, its stall and float flags, what it wants more of, and where the base keeps clear ground.
struct Eco<'a> {
    cx: &'a Ctx<'a>,
    p: &'a Player,
    tick: u32,
    start: V2,
    fwd: V2,
    side: V2,
    commander: Option<DefId>,
    mine: &'a [Mine],
    /// Build spots that came to nothing lately (`ok`).
    tries: &'a Tries,
    /// Units of each type, standing or ordered.
    count: Vec<u32>,
    /// Extractors, factories and radars upgrading.
    pump_up: u32,
    fac_up: u32,
    radar_up: u32,
    zone_turrets: Vec<u32>,
    role_mass: [f32; ROLES],
    army_n: u32,
    /// Infantry in the army, and engineers that dig trenches.
    foot_mass: f32,
    diggers: u32,
    foot_n: u32,
    mexes: u32,
    power: u32,
    land_facs: u32,
    air_facs: u32,
    engineers: u32,
    radars: u32,
    aa_structs: u32,
    stations: u32,
    satellites: u32,
    stall_m: bool,
    float_m: bool,
    home_safe: bool,
    /// Mass overflow, 0-1.
    piling: f32,
    want_uplink: bool,
    need_power: bool,
    more_power: bool,
    may_spend: bool,
    press: f32,
    may_produce: bool,
    /// No way to the enemy by land.
    island: bool,
    want_land: u32,
    want_air: u32,
    /// Free deposits we may take, with the land mass each is on.
    free_deps: Vec<(V2, u16)>,
    front_zone: Option<usize>,
    rally_zone: usize,
    rally: V2,
    /// Factory rings and exit lanes (`factory_rings`).
    rings: Vec<(V2, f32)>,
    lanes: Vec<(V2, V2, f32, f32)>,
    fwd_facs: u32,
    want_fwd: u32,
    /// A zone wanting a forward land factory.
    outpost: Option<usize>,
}

impl Eco<'_> {
    fn ok(&self, q: V2) -> bool {
        off("tries") || self.tries.ok(q, self.tick)
    }
    /// Whether a new factory at `q` has its own ring and exit lane on open ground.
    fn lane_open(&self, q: V2, d: &UnitDef) -> bool {
        let (cx, map, rally) = (self.cx, self.cx.map, self.rally);
        let side = crate::sim::systems::exit_side(q, Some(rally));
        let half = d.footprint as f32 * CELL * 0.5 + RING;
        let ahead = half + LANE;
        let (mut a, mut ok) = (-half, true);
        while a <= ahead && ok {
            let mut w = -half;
            while w <= half && ok {
                ok = passable_for(cx.nav.at(map, q + side * a + side.perp() * w), WAY_LAND);
                w += CELL;
            }
            a += CELL;
        }
        ok
    }
    /// A land factory of ours (standing or ordered) within `r` of `q`.
    fn fac_at(&self, q: V2, r: f32) -> bool {
        let (defs, mine) = (self.cx.defs, self.mine);
        mine.iter().any(|m| fac_kind(defs, defs.get(m.def), false) && m.pos.dist(q) < r) || mine.iter().flat_map(|m| m.builds.iter()).any(|(d, x)| fac_kind(defs, defs.get(*d), false) && x.dist(q) < r)
    }
}

/// What `eco` decides from: worked out once per think (also eases `use_ema` / `fill_ema` and sets `fwd_facs`).
fn eco_state<'a>(b: &mut Brain, pf: &Profile, me: u8, cx: &'a Ctx<'a>, mine: &'a [Mine], tries: &'a Tries) -> Eco<'a> {
    let (defs, map, game, census) = (cx.defs, cx.map, cx.game, cx.census);
    let p = &game.players[me as usize];
    let tick = game.tick;
    let start = p.start;
    let fwd = b.fwd;
    let side = fwd.perp();
    let commander = defs.factions[p.faction as usize].commander;
    let is_pump = |d: &UnitDef| d.needs_deposit;
    let is_power = |d: &UnitDef| d.is_structure() && d.eco.energy > 0.0;
    let is_fac = |d: &UnitDef, air: bool| fac_kind(defs, d, air);
    let is_radar = |d: &UnitDef| d.is_structure() && d.has_radar() && !d.armed();
    let ok = |q: V2| off("tries") || tries.ok(q, tick);
    // --- what we have
    let mut count = vec![0u32; defs.units.len()];
    let mut claimed: Vec<V2> = census.list.iter().filter(|c| defs.get(c.def).needs_deposit).map(|c| c.pos).collect();
    let (mut pump_up, mut fac_up, mut radar_up) = (0u32, 0u32, 0u32);
    let mut zone_turrets: Vec<u32> = b.zones.iter().map(|z| z.turrets).collect();
    let mut role_mass = [0.0f32; ROLES];
    let mut army_n = 0u32;
    // Infantry in the army, and engineers that dig trenches.
    let (mut foot_mass, mut diggers, mut foot_n) = (0.0f32, 0u32, 0u32);
    // Energy income of generators being built or ordered.
    let mut coming_e = 0.0;
    for m in mine {
        let d = defs.get(m.def);
        count[m.def as usize] += 1;
        if m.uc {
            coming_e += d.eco.energy;
        }
        if m.upg {
            if d.needs_deposit {
                pump_up += 1;
            } else if d.is_factory() {
                fac_up += 1;
            } else {
                radar_up += 1;
            }
        }
        let inf = b.info[m.def as usize];
        role_mass[inf.role as usize] += inf.mass;
        if matches!(inf.role, Role::Tank | Role::Arty | Role::Aa) {
            army_n += 1;
            if inf.infantry {
                foot_mass += inf.mass;
                foot_n += 1;
            }
        }
        if inf.works {
            diggers += 1;
        }
        for (bd, pos) in &m.builds {
            // A site that already stands is counted as a unit.
            if mine.iter().any(|x| x.pos == *pos && x.def == *bd) {
                continue;
            }
            count[*bd as usize] += 1;
            coming_e += defs.get(*bd).eco.energy;
            if defs.get(*bd).needs_deposit {
                claimed.push(*pos);
            }
            if b.info[*bd as usize].threat > 0.0 {
                zone_turrets[b.zone_at(*pos)] += 1;
            }
        }
    }
    let total = |f: &dyn Fn(&UnitDef) -> bool| -> u32 { defs.units.iter().filter(|d| f(d)).map(|d| count[d.idx as usize]).sum() };
    let mexes = total(&is_pump);
    let power = total(&is_power);
    let land_facs = total(&|d| is_fac(d, false));
    let air_facs = total(&|d| is_fac(d, true));
    let engineers = total(&|d| d.is_engineer() && Some(d.idx) != commander);
    let radars = total(&is_radar);
    let aa_structs = total(&|d| d.is_structure() && b.info[d.idx as usize].aa > 0.0 && b.info[d.idx as usize].threat == 0.0);
    let stations = total(&|d| d.is_station());
    let satellites = total(&|d| d.satellite.is_some());

    // --- state of the economy (M27's stall and float flags)
    let stall_m = p.mass < 40.0 && p.spend_m > p.income_m * 1.2;
    let float_m = p.mass > p.max_mass * 0.6;
    let home_safe = b.zones[b.home].enemy < b.zones[b.home].ally * 0.5 + 50.0;
    // Mass overflow, eased over about a minute (`Brain::use_ema`/`fill_ema`) so a single big
    // spend or a short stall does not flip decisions tick to tick: below 90% usage or a quarter
    // of storage full, with energy not the bottleneck, more is coming in than the factories,
    // engineers and engineering stations put to work (`piling` 0-1).
    // (Starts at full use: an empty average would read as a minute of pure overflow at the start.)
    if b.use_ema == 0.0 {
        b.use_ema = 1.0;
    }
    if p.income_m > 1.0 {
        b.use_ema += ((p.spend_m / p.income_m).min(3.0) - b.use_ema) / 60.0;
    }
    b.fill_ema += (p.mass / p.max_mass.max(1.0) - b.fill_ema) / 60.0;
    let piling = if off("pile") || p.power < 0.9 { 0.0 } else { (((0.9 - b.use_ema) / 0.9).max((b.fill_ema - 0.25) / 0.5)).clamp(0.0, 1.0) };
    // Urgent: the bank is draining. Soft: income is thin for what we run; deposits come first then.
    // Generators already on the way count, or every engineer starts one in the same minute.
    let have_e = p.income_e + coming_e;
    // A satellite uplink wanted but short of the energy it needs raises the power target, so
    // generators come before it rather than the AI waiting on an income that never grows.
    // (`satellites` is read fresh at the point an engineer would start one, below, so two free in
    // the same second do not both lay one.)
    let want_uplink = !off("uplink") && satellites == 0 && tick > 15000 && home_safe;
    let need_power = (p.energy < p.max_energy * 0.25 || p.power < 0.95 || (p.income_e < p.spend_e && p.energy < p.max_energy * 0.6)) && have_e < p.spend_e * 1.2 + 40.0;
    let more_power = have_e < p.spend_e * 1.1 + 20.0 || have_e < 40.0 + mexes as f32 * 6.0 + (land_facs + air_facs) as f32 * 40.0 || (want_uplink && have_e < 2250.0);
    // Mass discipline: in a stall everything is built slower in proportion, extractors included,
    // so factories and upgrades only add to the spending while the income carries it.
    let may_spend = (p.mass > 60.0 || p.spend_m < p.income_m * 1.3) && (p.power >= 0.9 || p.energy > p.max_energy * 0.3);
    // Factories may overspend a little further than buildings (a rusher a lot further, an AI well
    // ahead further too).
    let press = b.press();
    let may_produce = (p.mass > 60.0 || p.spend_m < p.income_m * (pf.spend + 0.5 * press)) && (p.power >= 0.8 || p.energy > p.max_energy * 0.3);
    // No way to the enemy by land: aircraft have to do the work.
    let island = !b.zones.iter().any(|z| z.reachable && z.base.map_or(false, |o| hostile(p.team, game.players[o as usize].team)));
    // Ahead, more factories: an advantage is pressed with numbers (and mass left in the bank is not
    // an advantage at all). Mass overflow lets it grow past `pf.max_facs` too, up to 6 more.
    let want_land = if island {
        1
    } else {
        let base = (1 + (p.income_m / pf.fac_income) as u32).min(pf.max_facs);
        let bonus = (float_m && p.income_m > 20.0) as u32 * 2 + (press * 2.0 + 0.3) as u32 * (p.income_m > 12.0) as u32 + (piling * (1.0 + p.income_m / 12.0)).min(6.0) as u32;
        (base + bonus).min(pf.max_facs + 6)
    };
    let want_air = if island {
        (1 + (p.income_m / 15.0) as u32).min(3)
    } else if mexes >= pf.air_at || b.enemy_air_peak > 0.0 || (!off("airferry") && ((b.ferry_want > 0 && tick < b.ferry_want + 3000) || (b.wet && tick >= 3000))) {
        1 + (pf.air >= 0.5 && p.income_m > 16.0) as u32
    } else {
        0
    };
    let reach_out = (pf.expand + 0.2 * (tick as f32 / 12000.0).min(1.0)).min(0.8);
    // With the land mass each one is on: an engineer flown to an island works there.
    let free_deps: Vec<(V2, u16)> = map
        .deposits
        .iter()
        .enumerate()
        .filter(|(k, d)| {
            let z = &b.zones[b.dep_zone[*k]];
            // Within the profile's share of the map (growing over the first 20 minutes), or wherever
            // our army holds the ground: taken territory is built on, not only walked through.
            let held = z.reachable && z.ally > z.danger() * 1.5 + 100.0;
            z.comp != 0 && z.safe() && (!z.reachable || z.front <= reach_out || z.d_home < 45.0 || held) && !claimed.iter().any(|c| c.dist(**d) < 1.0) && ok(**d)
        })
        .map(|(k, d)| (*d, b.zones[b.dep_zone[k]].comp))
        .collect();
    // The zone of ours closest to the enemy: where forward radars and turrets go.
    let front_zone = b.zones.iter().enumerate().filter(|(_, z)| z.mine > 0.0 && z.reachable).max_by(|x, y| x.1.front.total_cmp(&y.1.front)).map(|(i, _)| i);
    let (rally_zone, rally) = b.rally(map, start);
    // Factory clutter: every own land/air factory (standing or ordered) keeps a clear ring round
    // it (`in_ring`), and land units leave on the side facing the rally point, so a lane beyond
    // that ring is kept clear too (`in_lane`); a new factory goes only where its own ring and
    // lane are open ground (`lane_open`).
    let (rings, lanes) = factory_rings(defs, mine, rally);
    // Forward bases: zones of ours well out from home towards the front, safe and with buildings
    // of ours, get land factories of their own (the army is fed close to where it fights).
    let fac_at = |q: V2, r: f32| mine.iter().any(|m| is_fac(defs.get(m.def), false) && m.pos.dist(q) < r) || mine.iter().flat_map(|m| m.builds.iter()).any(|(d, x)| is_fac(defs.get(*d), false) && x.dist(q) < r);
    let far_held = b.zones.iter().filter(|z| z.mine > 0.0 && z.reachable && z.d_home > 45.0 && z.safe()).count() as u32;
    let fwd_facs = mine.iter().filter(|m| is_fac(defs.get(m.def), false) && m.pos.dist(start) > 45.0).count() as u32
        + mine.iter().flat_map(|m| m.builds.iter()).filter(|(d, x)| is_fac(defs.get(*d), false) && x.dist(start) > 45.0 && !mine.iter().any(|m| m.pos == *x)).count() as u32;
    b.fwd_facs = fwd_facs;
    let want_fwd = if island || p.income_m < 8.0 || off("outposts") { 0 } else { ((far_held / 2).min(4) + float_m as u32).min(6) };
    let outpost = (0..b.zones.len())
        .filter(|&i| {
            let z = &b.zones[i];
            i != b.home && z.mine > 0.0 && z.reachable && z.comp == b.zones[b.home].comp && z.safe() && z.d_home > 45.0 && z.front > 0.15 && z.front < 0.8 && !fac_at(z.pos, 45.0)
        })
        .max_by(|&x, &y| b.zones[x].front.total_cmp(&b.zones[y].front));
    Eco {
        cx, p, tick, start, fwd, side, commander, mine, tries, count, pump_up, fac_up, radar_up, zone_turrets, role_mass, army_n, foot_mass, diggers, foot_n,
        mexes, power, land_facs, air_facs, engineers, radars, aa_structs, stations, satellites, stall_m, float_m, home_safe, piling, want_uplink,
        need_power, more_power, may_spend, press, may_produce, island, want_land, want_air, free_deps, front_zone, rally_zone, rally, rings, lanes,
        fwd_facs, want_fwd, outpost,
    }
}

#[allow(clippy::too_many_arguments)]
fn eco(b: &mut Brain, rng: &mut Rng, pf: &Profile, reclaim: bool, me: u8, cx: &Ctx, mine: &[Mine], out: &mut Vec<Command>) {
    let (defs, game, census) = (cx.defs, cx.game, cx.census);
    let tick = game.tick;
    // Build spots that came to nothing are left alone for a while.
    let quit = b.tries.update(defs, census, me, tick, |id, at| mine.binary_search_by_key(&id, |m| m.id).ok().map(|k| (mine[k].pos, mine[k].builds.iter().position(|q| q.1.dist(at) < 0.5))));
    if !quit.is_empty() {
        out.push(Command::Stop { ids: quit });
    }
    let tries = std::mem::take(&mut b.tries);
    let mut noted: Vec<(DefId, V2, u32, V2)> = vec![];
    let e = eco_state(b, pf, me, cx, mine, &tries);
    let (start, commander) = (e.start, e.commander);

    // --- a satellite uplink (or aircraft, or a long game) means the commander can be sniped
    // (`spot_kill`'s counterpart, M27's commander kill): it is then kept closer to home.
    b.snipe_risk = !off("snipe") && (b.enemy_air_peak > 0.0 || tick > 24000 || b.memory.values().any(|s| defs.get(s.def).satellite.is_some()));

    // --- the commander backs off when hurt or outgunned (M27's ACU manager), and under snipe
    // risk stays closer to home even when idle.
    if let Some(com) = mine.iter().find(|m| Some(m.def) == commander && !m.hosted) {
        let mut near = 0.0;
        for s in b.memory.values().filter(|s| s.known && !s.air && s.pos.dist(com.pos) < 45.0) {
            near += b.info[s.def as usize].threat;
        }
        let back_at = if b.snipe_risk { 500.0 * (0.4 + 0.6 * pf.harass) } else { 500.0 };
        let leash = b.snipe_risk && (com.orders == 0 || matches!(com.order, Some(Order::ReclaimArea { .. }))) && com.pos.dist(start) > 25.0 + 60.0 * pf.harass;
        if ((com.hp < 0.5 && near > 0.0) || near > back_at || leash) && com.pos.dist(start) > 25.0 && !matches!(com.order, Some(Order::Move(q)) if q.dist(start) < 6.0) {
            out.push(Command::Orders { ids: vec![com.id], orders: vec![Order::Move(start)], queue: false });
        }
    }

    let digging = field_works(b, rng, pf, &e, &mut noted, out);
    let resited = resite_assists(&e, out);
    engineers(b, rng, pf, reclaim, &e, &digging, &resited, &mut noted, out);
    let may_spend = factories(b, rng, pf, &e, out);
    upgrades(b, pf, &e, may_spend, out);
    drop(e);
    let mut tries = tries;
    for (d, q, id, at) in noted {
        tries.note(d, q, id, at, tick);
    }
    b.tries = tries;
}

/// Field works: a trench line across the rally point, sandbags at its ends and a bunker
/// behind it. Idle infantry there drop into the trench by themselves (cover), the garrison
/// code puts them in the bunker. Finished works belong to nobody, so only count what stands.
/// Returns the engineers given work.
fn field_works(b: &mut Brain, rng: &mut Rng, pf: &Profile, e: &Eco, noted: &mut Vec<(DefId, V2, u32, V2)>, out: &mut Vec<Command>) -> Vec<u32> {
    let cx = e.cx;
    let (defs, map, census) = (cx.defs, cx.map, cx.census);
    let (p, tick, fwd, side, commander, mine) = (e.p, e.tick, e.fwd, e.side, e.commander, e.mine);
    let (rally_zone, rally) = (e.rally_zone, e.rally);
    let ok = |q: V2| e.ok(q);
    let mut digging: Vec<u32> = vec![];
    if pf.works > 0 && b.zones[rally_zone].safe() && tick > 1200 {
        let line = rally + fwd * 9.0;
        let half = pf.works as f32 * CELL * 0.5;
        let piece = |dig: bool| defs.units.iter().find(|d| d.work().map_or(false, |w| (w.1 > 0.0) == dig)).map(|d| d.idx);
        let near_line = |q: V2| (q - line).dot(side).abs() < half + 6.0 && (q - line).dot(fwd).abs() < 8.0;
        let standing = |k: DefId| census.list.iter().filter(|c| c.def == k && near_line(c.pos)).count() as u32 + mine.iter().flat_map(|m| m.builds.iter()).filter(|(d, q)| *d == k && near_line(*q)).count() as u32;
        b.dug = [piece(true), piece(false)].iter().flatten().map(|k| census.list.iter().filter(|c| c.def == *k && c.done && near_line(c.pos)).count() as u32).sum();
        for m in mine.iter().filter(|m| !m.uc && !m.hosted && m.orders == 0 && b.info[m.def as usize].works && Some(m.def) != commander) {
            let df = defs.get(m.def);
            let mut list: Vec<Order> = vec![];
            let add = |d: DefId, q: V2, list: &mut Vec<Order>| {
                let q = snap(defs, map, d, q);
                if df.builds.contains(&d) && can_place(defs, map, &cx.nav.occ, d, q) && ok(q) {
                    list.push(Order::Build { def: d, pos: q });
                }
            };
            if let Some(t) = piece(true).filter(|t| standing(*t) < pf.works * 2 / 3) {
                for k in 0..pf.works {
                    add(t, line + side * ((k as f32 - (pf.works as f32 - 1.0) * 0.5) * CELL), &mut list);
                }
            }
            if let Some(sb) = piece(false).filter(|t| standing(*t) < 2) {
                for e in [-1.0, 1.0] {
                    add(sb, line + side * (e * (half + CELL)) + fwd * 2.0, &mut list);
                }
            }
            let bunker = df.builds.iter().map(|d| defs.get(*d)).find(|d| d.is_garrison() && d.cost.mass < p.mass + p.income_m * 20.0);
            if let (Some(bk), true) = (bunker, p.income_m > 15.0) {
                let have = census.list.iter().any(|c| c.def == bk.idx && c.pos.dist(rally) < 25.0) || mine.iter().any(|m| m.builds.iter().any(|(d, _)| *d == bk.idx));
                if !have {
                    if let Some(q) = find_spot_where(rng, defs, map, &cx.nav.occ, bk.idx, rally - fwd * 3.0, ok) {
                        list.push(Order::Build { def: bk.idx, pos: q });
                    }
                }
            }
            if !list.is_empty() {
                for o in &list {
                    if let Order::Build { def, pos } = o {
                        noted.push((*def, *pos, m.id, m.pos));
                    }
                }
                b.acts[2] += list.len() as u32;
                out.push(Command::Orders { ids: vec![m.id], orders: list, queue: false });
                digging.push(m.id);
            }
        }
    }
    digging
}

/// An engineer assisting a factory from inside its exit lane stands aside instead (Assist
/// picks up again once it is there, from the queued order).
/// Returns those engineers.
fn resite_assists(e: &Eco, out: &mut Vec<Command>) -> Vec<u32> {
    let cx = e.cx;
    let defs = cx.defs;
    let mine = e.mine;
    let rally = e.rally;
    let is_fac = |d: &UnitDef, air: bool| fac_kind(defs, d, air);
    let in_lane = |q: V2, h: f32| in_lane_box(&e.lanes, q, h);
    let mut resited: Vec<u32> = vec![];
    for m in mine.iter().filter(|m| defs.get(m.def).is_engineer() && !m.uc && !m.hosted) {
        let Some(Order::Assist(t)) = m.order else { continue };
        let h = defs.get(m.def).footprint as f32 * CELL * 0.5;
        if !in_lane(m.pos, h) {
            continue;
        }
        let Some(f) = mine.iter().find(|x| x.id == t && is_fac(defs.get(x.def), false)) else { continue };
        let fd = defs.get(f.def);
        let beside_dir = crate::sim::systems::exit_side(f.pos, Some(f.rally.unwrap_or(rally))).perp();
        let beside = f.pos + beside_dir * (fd.footprint as f32 * CELL * 0.5 + RING * 0.5);
        out.push(Command::Orders { ids: vec![m.id], orders: vec![Order::Move(beside), Order::Assist(t)], queue: false });
        resited.push(m.id);
    }
    resited
}

/// Engineers: extractors, power, factories, the uplink, radar, turrets, anti-air and stations, in that order of need.
#[allow(clippy::too_many_arguments)]
fn engineers(b: &mut Brain, rng: &mut Rng, pf: &Profile, reclaim: bool, e: &Eco, digging: &[u32], resited: &[u32], noted: &mut Vec<(DefId, V2, u32, V2)>, out: &mut Vec<Command>) {
    let cx = e.cx;
    let (defs, map) = (cx.defs, cx.map);
    let (p, tick, start, fwd, side, commander, mine) = (e.p, e.tick, e.start, e.fwd, e.side, e.commander, e.mine);
    let (mexes, power, land_facs, air_facs, radars, aa_structs, stations, stall_m, float_m, piling, want_uplink, may_spend, want_land, want_air, front_zone, fwd_facs, want_fwd, outpost) = (e.mexes, e.power, e.land_facs, e.air_facs, e.radars, e.aa_structs, e.stations, e.stall_m, e.float_m, e.piling, e.want_uplink, e.may_spend, e.want_land, e.want_air, e.front_zone, e.fwd_facs, e.want_fwd, e.outpost);
    let free_deps = &e.free_deps;
    let mut need_power = e.need_power;
    let mut more_power = e.more_power;
    let mut satellites = e.satellites;
    let mut count = e.count.clone();
    let mut zone_turrets = e.zone_turrets.clone();
    let is_pump = |d: &UnitDef| d.needs_deposit;
    let is_power = |d: &UnitDef| d.is_structure() && d.eco.energy > 0.0;
    let is_fac = |d: &UnitDef, air: bool| fac_kind(defs, d, air);
    let is_radar = |d: &UnitDef| d.is_structure() && d.has_radar() && !d.armed();
    let ok = |q: V2| e.ok(q);
    let in_ring = |q: V2, h: f32| in_ring(&e.rings, q, h);
    let in_lane = |q: V2, h: f32| in_lane_box(&e.lanes, q, h);
    let lane_open = |q: V2, d: &UnitDef| e.lane_open(q, d);
    let fac_at = |q: V2, r: f32| e.fac_at(q, r);
    let mut claimed_now: Vec<V2> = vec![];
    let mut power_started = 0.0;
    let mut started_fac = false;
    let mut sent_outpost = false;
    // Nobody of ours anywhere near the outpost zone yet: deposit duty always used to win it.
    let outpost_neglected = |zi: usize| !mine.iter().any(|x| defs.get(x.def).is_engineer() && !x.hosted && Some(x.def) != commander && x.pos.dist(b.zones[zi].pos) < 50.0);
    // Engineers that are only helping or reclaiming count as free for real work.
    let filler = |m: &Mine| m.orders == 1 && matches!(m.order, Some(Order::Assist(_)) | Some(Order::ReclaimArea { .. }));
    for m in mine.iter().filter(|m| !m.uc && !m.hosted && (m.orders == 0 || filler(m)) && defs.get(m.def).is_engineer() && !digging.contains(&m.id) && !resited.contains(&m.id)) {
        let df = defs.get(m.def);
        let is_com = Some(m.def) == commander;
        let opts: Vec<&UnitDef> = df.builds.iter().map(|d| defs.get(*d)).collect();
        let cheapest = |f: &dyn Fn(&UnitDef) -> bool| opts.iter().filter(|d| f(d)).min_by(|x, y| x.cost.mass.total_cmp(&y.cost.mass)).map(|d| d.idx);
        let afford = |d: &UnitDef| d.cost.mass <= 100.0 || d.cost.mass < p.mass + p.income_m * 60.0;
        let runs = |d: &UnitDef| d.eco.upkeep <= p.income_e * 0.2;
        let spot = |rng: &mut Rng, d: DefId, at: V2| {
            let dd = defs.get(d);
            let h = dd.footprint as f32 * CELL * 0.5;
            let fac = is_fac(dd, false);
            find_spot_where(rng, defs, map, &cx.nav.occ, d, at, |q| ok(q) && (off("lanes") || (!in_ring(q, h) && !in_lane(q, h) && (!fac || lane_open(q, dd))))).map(|s| (d, s))
        };
        let my_comp = b.zones[b.zone_at(m.pos)].comp;
        let abroad = my_comp != b.zones[b.home].comp;
        let near_dep = free_deps
            .iter()
            .filter(|d| d.1 == my_comp && !claimed_now.iter().any(|c| c.dist(d.0) < 1.0) && (!is_com || d.0.dist(start) < 40.0))
            .min_by(|x, y| x.0.dist(m.pos).total_cmp(&y.0.dist(m.pos)))
            .map(|d| d.0);
        let mut choice: Option<(DefId, V2)> = None;
        if abroad {
            // Flown over to an island: extractors there, nothing that needs the base.
            if let (Some(dep), Some(pump)) = (near_dep, cheapest(&is_pump)) {
                choice = Some((pump, dep));
                claimed_now.push(dep);
            }
        } else if land_facs == 0 && !started_fac && (pf.fac_first || (mexes >= 2 && power >= 1)) {
            choice = cheapest(&|d| is_fac(d, false)).and_then(|d| spot(rng, d, start + fwd * 9.0));
            started_fac = choice.is_some();
        } else if let Some(sat) = opts.iter().find(|d| want_uplink && satellites == 0 && !is_com && d.satellite.is_some() && d.eco.upkeep <= p.income_e * 0.6 && d.cost.mass < p.mass + p.income_m * 300.0) {
            // Satellite uplink: ahead of power, turrets, AA and radar (late on energy always runs short and
            // the one T3 engineer that can lay it only ever built generators), started even while the factories
            // eat every bit of mass (late on they always do: it never got a turn). Once it stands
            // unfinished the factories go lean (`big_project`) and free engineers assist it.
            choice = spot(rng, sat.idx, start - fwd * 12.0);
            // (One only: two engineers free in the same second both started one.)
            satellites += choice.is_some() as u32;
        } else if need_power || (more_power && (is_com || near_dep.is_none() || m.pos.dist(start) < 50.0)) {
            // The biggest generator we can sensibly afford.
            let best = opts.iter().filter(|d| is_power(d) && (d.cost.mass <= 100.0 || d.cost.mass < p.income_m * 45.0)).max_by(|x, y| x.eco.energy.total_cmp(&y.eco.energy)).map(|d| d.idx);
            // An engineer out in our territory builds it where it is: the base does not grow into
            // one huge block while the land taken stays bare.
            let here = b.zone_at(m.pos);
            let at = if !is_com && here != b.home && m.pos.dist(start) > 50.0 && b.zones[here].mine > 0.0 && b.zones[here].safe() && !off("spread") { b.zones[here].pos + (start - b.zones[here].pos).norm() * 5.0 } else { start - fwd * 6.0 };
            choice = best.and_then(|d| spot(rng, d, at));
            power_started += 1.0;
            need_power &= power_started < 1.0 + (p.spend_e - p.income_e) / 100.0;
            more_power = false;
        } else if !sent_outpost && !is_com && fwd_facs < want_fwd && outpost.is_some_and(outpost_neglected) {
            // An outpost wanted with nobody near it yet jumps ahead of mex duty, or it is never
            // built at all (a land mass with free deposits always wins otherwise).
            let zi = outpost.unwrap();
            let at = b.zones[zi].pos + (start - b.zones[zi].pos).norm() * 8.0;
            choice = cheapest(&|d| is_fac(d, false)).and_then(|d| spot(rng, d, at));
            sent_outpost = choice.is_some();
        } else if let (Some(dep), Some(pump)) = (near_dep, cheapest(&is_pump)) {
            choice = Some((pump, dep));
            claimed_now.push(dep);
        } else if stall_m || !may_spend {
            // Out of mass: nothing new is started, the engineer helps or reclaims instead.
        } else if !started_fac && land_facs < want_land {
            let at = start + fwd * 9.0 + side * (land_facs as f32 * FAC_SPACING - FAC_SPACING);
            choice = cheapest(&|d| is_fac(d, false)).and_then(|d| spot(rng, d, at));
            started_fac = choice.is_some();
        } else if !started_fac && air_facs < want_air {
            choice = cheapest(&|d| is_fac(d, true)).and_then(|d| spot(rng, d, start - fwd * 4.0 + side * 12.0));
            started_fac = choice.is_some();
        } else {
            // Radar first (tanks out-range their own sight), then defences where the enemy
            // showed up (RNG's structure requests), then anti-air once aircraft were seen.
            let radar = opts.iter().filter(|d| is_radar(d) && runs(d) && afford(d)).min_by(|x, y| x.cost.mass.total_cmp(&y.cost.mass)).map(|d| d.idx);
            let turret_zone = (0..b.zones.len())
                .filter(|&i| {
                    let z = &b.zones[i];
                    let wanted = (z.alert > 0 && tick - z.alert < 1800) || Some(i) == front_zone || (i == b.home && pf.defense >= 2) || (i != b.home && z.d_home > 45.0 && fac_at(z.pos, 30.0));
                    z.mine > 0.0 && wanted && zone_turrets[i] < pf.defense + (i == b.home) as u32
                })
                .max_by_key(|&i| (b.zones[i].alert, i));
            let uncovered = front_zone.filter(|&i| pf.radar_forward && i != b.home && b.zones[i].radar != tick);
            // Satellite uplink: ahead of turrets, AA and radar, so those do not crowd the one T3
            // engineer that can lay it out of the job every time one is free.
            if radars == 0 && tick > 600 && p.income_e >= 60.0 && radar.is_some() {
                choice = radar.and_then(|d| spot(rng, d, start + fwd * 7.0 - side * 8.0));
            } else if let (true, Some(zi), false) = (pf.defense > 0 && tick > 1200, turret_zone, is_com && turret_zone != Some(b.home)) {
                let pool: Vec<&UnitDef> = opts.iter().filter(|d| d.is_structure() && b.info[d.idx as usize].threat > 0.0 && afford(d) && runs(d)).copied().collect();
                let z = &b.zones[zi];
                let at = z.pos + if zi == b.home { fwd * 14.0 } else { (z.pos - start).norm() * 6.0 };
                if let Some(d) = weighted(rng, &pool, |d| d.max_range()) {
                    choice = spot(rng, d.idx, at);
                    if choice.is_some() {
                        zone_turrets[zi] += 1;
                    }
                }
            } else if b.enemy_air_peak > 0.0 && aa_structs < 1 + pf.defense + if b.snipe_risk { (3.0 * (1.0 - pf.harass)).round() as u32 } else { 0 } {
                let aa = opts.iter().filter(|d| d.is_structure() && b.info[d.idx as usize].aa > 0.0 && b.info[d.idx as usize].threat == 0.0 && afford(d) && runs(d)).max_by(|x, y| x.cost.mass.total_cmp(&y.cost.mass));
                choice = aa.and_then(|d| spot(rng, d.idx, start + side * (aa_structs as f32 * 10.0 - 5.0)));
            } else if let (Some(zi), Some(d), false) = (uncovered, radar, is_com) {
                if radars < 3 {
                    choice = spot(rng, d, b.zones[zi].pos);
                }
            } else if (float_m && stations < 2) || (piling > 0.2 && stations < (1.0 + piling * p.income_m / 10.0).min(6.0) as u32) {
                // Near a factory, so it reaches the production lines; outside its ring (`spot`).
                let near_fac = mine.iter().filter(|x| is_fac(defs.get(x.def), false)).min_by(|x, y| x.pos.dist(m.pos).total_cmp(&y.pos.dist(m.pos))).map_or(start, |f| f.pos);
                choice = opts.iter().find(|d| d.is_station() && afford(d)).and_then(|d| spot(rng, d.idx, near_fac + side * (stations as f32 * 6.0 - 3.0)));
            }
        }
        if let Some((d, pos)) = choice {
            count[d as usize] += 1;
            noted.push((d, pos, m.id, m.pos));
            out.push(Command::Orders { ids: vec![m.id], orders: vec![Order::Build { def: d, pos }], queue: false });
            continue;
        }
        if m.orders != 0 || abroad {
            continue;
        }
        engineer_idle(b, reclaim, &e, m, is_com, out);
    }
}

/// Nothing to build: reclaim wrecks in safe zones, rocks while the mass bank has room,
/// trees when energy runs low, else help an upgrade or a factory.
fn engineer_idle(b: &Brain, reclaim: bool, e: &Eco, m: &Mine, is_com: bool, out: &mut Vec<Command>) {
    let cx = e.cx;
    let (defs, map) = (cx.defs, cx.map);
    let (p, start, mine) = (e.p, e.start, e.mine);
    let piling = e.piling;
    let want_mass = p.mass < p.max_mass * 0.8;
    let want_energy = p.energy < p.max_energy * 0.5;
    let mut pile: Option<(f32, V2)> = None;
    if !is_com && want_mass {
        for w in cx.wrecks.0.iter().filter(|w| w.2 >= 25.0) {
            let d = w.1.dist(m.pos);
            if d < 70.0 && pile.map_or(true, |q| d < q.0) && b.zones[b.zone_at(w.1)].safe() {
                pile = Some((d, w.1));
            }
        }
    }
    // A road choked with wrecks and no scavenger to clear it: any engineer nearby will do.
    if !is_com && b.choke.clogged && !mine.iter().any(|x| b.info[x.def as usize].role == Role::Scavenger) {
        let spot = b.choke.spots.iter().filter(|s| s.0.dist(m.pos) < 250.0 && b.zones[b.zone_at(s.0)].safe()).min_by(|x, y| x.0.dist(m.pos).total_cmp(&y.0.dist(m.pos)));
        if let Some(s) = spot {
            pile = Some((s.0.dist(m.pos), s.0));
        }
    }
    // Mass piling up with nothing to build: assisting a factory puts it to use faster than
    // another rock, so rocks (not whole wrecks) are skipped once the bank is already fuller
    // than that.
    let skip_rocks = piling > 0.0 && p.mass > p.max_mass * 0.6;
    if !is_com && reclaim && pile.is_none() && (want_mass || want_energy) && !skip_rocks {
        cx.features.near(m.pos, 45.0, |_, f| {
            let Some(fd) = defs.rules.features.get(f.def as usize) else { return };
            let useful = (want_mass && fd.mass >= 5.0) || (want_energy && fd.energy >= 5.0);
            let d = f.pos.dist(m.pos);
            if useful && f.pos.dist(start) < map.extent() * 0.35 && pile.map_or(true, |q| d < q.0) {
                pile = Some((d, f.pos));
            }
        });
    }
    if let Some((_, at)) = pile {
        out.push(Command::Orders { ids: vec![m.id], orders: vec![Order::ReclaimArea { pos: at, radius: 10.0 }], queue: false });
    } else if !is_com || m.pos.dist(start) < 40.0 {
        // The satellite uplink under construction comes first; then, while mass piles up, a
        // factory (spread out, the dearest line it is building first) beats a lone upgrade.
        let uplink_site = mine.iter().find(|x| x.id != m.id && x.uc && defs.get(x.def).satellite.is_some());
        let assisting = |id: u32| mine.iter().filter(|x| matches!(x.order, Some(Order::Assist(t)) if t == id)).count() as u32;
        let fac_score = |f: &Mine| f.pos.dist(m.pos) - b.fac_building.get(&f.id).map_or(0.0, |d| defs.get(*d).cost.mass) * 0.2 + assisting(f.id) as f32 * 40.0;
        let upg_bias = if piling > 0.0 { 0.0 } else { 200.0 };
        let helped = uplink_site.or_else(|| {
            mine.iter().filter(|x| x.id != m.id && (x.upg || (x.fq.is_some() && !x.uc))).min_by(|x, y| {
                let sx = if x.upg { fac_score(x) - upg_bias } else { fac_score(x) };
                let sy = if y.upg { fac_score(y) - upg_bias } else { fac_score(y) };
                sx.total_cmp(&sy)
            })
        });
        if let Some(f) = helped {
            out.push(Command::Orders { ids: vec![m.id], orders: vec![Order::Assist(f.id)], queue: false });
        }
    }
}

/// Factories: tier up when the economy allows, otherwise produce
/// Returns whether spending may go on (one new unit per update while the bank is low).
fn factories(b: &mut Brain, rng: &mut Rng, pf: &Profile, e: &Eco, out: &mut Vec<Command>) -> bool {
    let cx = e.cx;
    let defs = cx.defs;
    let (p, tick, mine) = (e.p, e.tick, e.mine);
    let (army_n, foot_n, mexes, land_facs, engineers, stall_m, float_m, home_safe, piling, want_uplink, may_produce, island, role_mass) = (e.army_n, e.foot_n, e.mexes, e.land_facs, e.engineers, e.stall_m, e.float_m, e.home_safe, e.piling, e.want_uplink, e.may_produce, e.island, e.role_mass);
    let free_deps = &e.free_deps;
    let mut may_spend = e.may_spend;
    let mut fac_up = e.fac_up;
    let mut diggers = e.diggers;
    let mut foot_mass = e.foot_mass;
    let is_fac = |d: &UnitDef, air: bool| fac_kind(defs, d, air);
    // More builders while mass piles up or the energy runs short.
    let home_comp = b.zones[b.home].comp;
    let far_deps = free_deps.iter().any(|d| d.1 != home_comp);
    // Whole wrecks lying in zones we hold: work for scavengers.
    let wreck_mass: f32 = cx.wrecks.0.iter().filter(|w| crate::sim::revivable(w, cx.game.tick) && w.2 >= 40.0 && b.zones[b.zone_at(w.1)].safe() && b.zones[b.zone_at(w.1)].reachable).map(|w| w.2).sum();
    let want_eng = (pf.eng + mexes as f32 / 3.0 + free_deps.iter().filter(|d| d.1 == home_comp).count().min(6) as f32 * 0.5).min(pf.eng_max) as u32 + if float_m || p.power < 0.9 { 4 } else { 0 } + (piling * p.income_m / 8.0).min(8.0) as u32;
    let mut eng_count = engineers;
    let land_mass = role_mass[Role::Tank as usize] + role_mass[Role::Arty as usize] + role_mass[Role::Aa as usize];
    let enemy_static: f32 = b.zones.iter().map(|z| z.enemy_static).sum();
    let enemy_aa: f32 = b.zones.iter().map(|z| z.enemy_aa).sum();
    // In deficit (mass stalling, spending well past income, or energy short), or while saving for
    // a big project (a factory tier upgrade, a satellite uplink or an experimental under
    // construction), factories switch to cheaper, lower-tier units of the same role and fewer
    // lines queue at once, so the recovery or the project gets the mass; floating mass does the
    // opposite (`LR_AIOFF=flex`).
    let deficit = stall_m || p.spend_m > p.income_m * 1.4 || p.power < 0.9;
    let big_project = fac_up > 0 || mine.iter().any(|m| m.uc && (defs.get(m.def).satellite.is_some() || defs.get(m.def).cost.mass > 1800.0));
    let tight = !off("flex") && (deficit || big_project);
    let budget = if tight { (p.mass + p.income_m * 40.0).max(60.0) } else { (p.mass + p.income_m * 120.0).max(80.0) };
    let econ_bias = if tight { -1.0 } else if float_m { 1.0 } else { 0.0 };
    let mut queued = [0.0f32; ROLES];
    let mut committed = 0.0;
    let harass = if off("harass") { 0.0 } else { pf.harass };
    // An attack held up at a bridge wanted an air ferry lately (`army`): transports come first.
    let ferry_hot = b.ferry_want > 0 && tick < b.ferry_want + 3000 && !off("airferry");
    for m in mine.iter().filter(|m| m.fq == Some(0) && !m.uc && !m.upg) {
        let df = defs.get(m.def);
        if let Some(up) = df.upgrade_id {
            let t = df.tier as f32;
            // Cut off by water with no transport in reach of this factory's tier: tech up for one.
            let for_carrier = (island || far_deps || ferry_hot) && is_fac(df, true) && !df.builds.iter().any(|x| b.info[*x as usize].role == Role::Transport) && defs.get(up).cost.mass < p.mass + p.income_m * 120.0;
            if fac_up == 0 && for_carrier {
                fac_up += 1;
                out.push(Command::Upgrade { ids: vec![m.id] });
                continue;
            }
            if fac_up == 0 && home_safe && may_spend && p.income_m > (9.0 * t + 4.0) * pf.tech && p.income_e > 220.0 * t * pf.tech.min(1.2) && defs.get(up).cost.mass < p.mass + p.income_m * 90.0 {
                fac_up += 1;
                out.push(Command::Upgrade { ids: vec![m.id] });
                continue;
            }
        }
        // Nothing whose upkeep or energy bill the income cannot carry (the big guns and bombers
        // cost more energy than a small economy makes in minutes).
        let opts: Vec<&UnitDef> = df.builds.iter().map(|d| defs.get(*d)).filter(|d| d.eco.upkeep <= p.income_e * 0.2 && (d.cost.energy <= p.income_e * 25.0 || d.cost.energy <= 3000.0)).collect();
        let of = |r: Role| -> Vec<&UnitDef> { opts.iter().filter(|d| b.info[d.idx as usize].role == r && d.cost.mass <= budget).copied().collect() };
        let have = |r: Role| role_mass[r as usize] + queued[r as usize];
        let n_of = |r: Role, air: bool| mine.iter().filter(|x| b.info[x.def as usize].role == r && defs.get(x.def).is_air() == air).count() as u32;
        // Higher tiers and longer guns, scaled by how well the type answers what the enemy fields.
        // (Starving the enemy: fast tanks for the task forces.)
        let fast = |d: &UnitDef| {
            if b.info[d.idx as usize].role != Role::Tank {
                return 1.0;
            }
            let exp = 0.5 * harass + if b.plan == Plan::Starve { 0.5 } else { 0.0 };
            fm::powf((d.mv.speed / 4.0).clamp(0.6, 1.8), exp)
        };
        let tiered = |d: &UnitDef| fm::powf(d.tier as f32, pf.tier_pow) * (b.info[d.idx as usize].range / 40.0).clamp(0.5, 2.0) * b.counter(defs, d, pf.counter) * fast(d) * fm::powf((d.cost.mass / 150.0).clamp(0.2, 5.0), econ_bias);
        let mut pick: Option<&UnitDef> = None;
        if is_fac(df, true) {
            let scouts = of(Role::Scout);
            let fighters = of(Role::Fighter);
            let bombers = of(Role::Bomber);
            let strike_ok = b.strategy == Strategy::Air || enemy_aa < have(Role::Bomber) * 1.5 + 400.0;
            let air_share = if island { 3.0 } else { pf.air };
            // Transports: to islands (engineers, the army) and for dropping raiders.
            let carriers = of(Role::Transport);
            let want_carriers = if island { 2 } else { (far_deps || pf.raiders >= 3 || (pf.landing >= 0.5 && foot_n >= 4)) as u32 };
            // An attack stuck at a bridge with nothing to fly it over: a few for an air ferry.
            // From mid-game on a river map, two are kept for ferries over it anyway.
            let want_carriers = if off("airferry") {
                want_carriers
            } else if ferry_hot {
                // Enough to clear a big army over in a few minutes: one per 12 units, 3 to 8.
                want_carriers.max((3 + army_n / 12).min(8))
            } else if b.wet && tick >= 3000 {
                want_carriers.max((2 + army_n / 20).min(6))
            } else {
                want_carriers
            };
            if !scouts.is_empty() && n_of(Role::Scout, true) < 1 + (pf.scouts > 2) as u32 {
                pick = scouts.first().copied();
            } else if !carriers.is_empty() && (may_spend || ferry_hot || (far_deps && n_of(Role::Transport, true) == 0)) && n_of(Role::Transport, true) + (queued[Role::Transport as usize] > 0.0) as u32 * 9 < want_carriers {
                pick = carriers.iter().max_by_key(|d| d.transport.as_ref().map_or(0, |t| t.capacity)).copied();
            } else if !fighters.is_empty() && have(Role::Fighter) < b.enemy_air_peak * (1.0 + 0.5 * (1.0 - pf.harass)) + if b.snipe_risk { 300.0 * (1.0 - pf.harass) } else { 0.0 } {
                pick = weighted(rng, &fighters, tiered);
            } else if !bombers.is_empty() && may_spend && strike_ok && have(Role::Bomber) < (air_share * (land_mass + 300.0)).max(harass * 750.0 * (tick > 3000) as u8 as f32) {
                pick = weighted(rng, &bombers, tiered);
            }
        } else {
            let eng = opts.iter().filter(|d| d.is_engineer()).max_by_key(|d| d.tier).copied();
            let scouts = of(Role::Scout);
            let radar = of(Role::Radar);
            // Past a few builders the army has to keep pace (an Overseer once had a dozen
            // engineers and no army at all at six minutes).
            let army_ok = eng_count < 4 || land_mass + queued[Role::Tank as usize] + queued[Role::Arty as usize] >= 80.0 * eng_count as f32;
            if want_uplink && eng.is_some_and(|e| e.tier >= 3) && !mine.iter().any(|x| defs.get(x.def).is_engineer() && defs.get(x.def).tier >= 3) {
                // The uplink needs a T3 engineer: make sure of one even past the usual cap.
                pick = eng;
            } else if eng.is_some() && eng_count < want_eng && (army_ok || off("engcap")) {
                eng_count += 1;
                pick = eng;
            } else if !scouts.is_empty() && n_of(Role::Scout, false) + (queued[Role::Scout as usize] > 0.0) as u32 * 9 < pf.scouts {
                pick = scouts.first().copied();
            } else if may_spend && n_of(Role::Scavenger, false) + (queued[Role::Scavenger as usize] > 0.0) as u32 * 9 < pf.scav.min((wreck_mass / 400.0) as u32).max(if b.choke.clogged { 1 + (b.choke.severe || b.choke.spots.len() >= 4) as u32 } else { 0 }) {
                // Scavengers while wrecks worth reviving lie in our zones, and to clear a choked road.
                pick = of(Role::Scavenger).first().copied();
            } else if let Some(d) = opts.iter().find(|d| b.info[d.idx as usize].works && d.cost.mass <= budget).filter(|_| pf.works > 0 && army_n >= 4 && diggers == 0 && may_spend) {
                // A field engineer for the trenches at the rally point.
                diggers += 1;
                pick = Some(*d);
            } else if let Some(d) = {
                // With a river in the way, the first carrier for landings is an amphibious one.
                let pool = of(Role::Carrier);
                let swim = b.wet && pf.landing > 0.0 && !mine.iter().any(|x| b.info[x.def as usize].role == Role::Carrier && defs.get(x.def).mv.amphibious);
                let ratio = |x: &&UnitDef| x.transport.as_ref().map_or(0, |t| t.capacity) as f32 / x.cost.mass.max(1.0) * if swim && x.mv.amphibious { 100.0 } else { 1.0 };
                let want = (foot_n / 6).min(3).max((pf.landing > 0.0 && foot_n >= 3) as u32 + (swim && foot_n >= 3) as u32);
                pool.iter().max_by(|x, y| ratio(x).total_cmp(&ratio(y))).copied().filter(|_| !off("carrier") && may_spend && n_of(Role::Carrier, false) + (queued[Role::Carrier as usize] > 0.0) as u32 * 9 < want)
            } {
                // Carriers to take the infantry up to the army, and on landings.
                pick = Some(d);
            } else if !radar.is_empty() && army_n >= 3 && n_of(Role::Radar, false) + (queued[Role::Radar as usize] > 0.0) as u32 * 9 < (1 + army_n / 12).min(3) {
                // Mobile radar goes with the army: its guns reach further than its eyes.
                pick = radar.iter().filter(|d| d.cost.mass < p.income_m * 40.0 + 150.0).max_by_key(|d| d.tier).copied().or(radar.first().copied());
            } else if (may_produce && committed < p.mass + p.income_m * (if tight { 12.0 } else { 30.0 })) || (land_mass < 200.0 && !stall_m) {
                // (A first army even when spending runs ahead, but not in a stall: a rusher's
                // factory used to eat the starting mass before any extractor stood.)
                // The role the army is shortest of (RNG's production ratios); anti-air follows
                // the aircraft the enemy was seen with.
                let all = land_mass + queued[Role::Tank as usize] + queued[Role::Arty as usize] + queued[Role::Aa as usize] + 1.0;
                let aa = if b.enemy_air_peak > 0.0 { (b.enemy_air_peak / (all + b.enemy_air_peak)).clamp(0.08, 0.4) } else { pf.aa_base };
                // Turrets are artillery's work (sieges, `army`): more guns the more the enemy has dug in.
                let dug_in = enemy_static / (enemy_static + b.enemy_peak + 300.0);
                let arty = (pf.arty + 0.25 * dug_in + if pf.adapt && enemy_static > b.enemy_peak { 0.15 } else { 0.0 }).min(0.65);
                let arty = match b.plan {
                    Plan::Siege => arty.max(0.45),
                    Plan::Storm => arty * 0.6,
                    _ => arty,
                };
                let mut wants = [(Role::Tank, 1.0 - aa - arty), (Role::Arty, arty), (Role::Aa, aa)];
                wants.sort_by(|x, y| (y.1 - have(y.0) / all).total_cmp(&(x.1 - have(x.0) / all)));
                // Infantry: its share of the army, whatever role each soldier plays in it.
                let foot: Vec<&UnitDef> = opts.iter().filter(|d| b.info[d.idx as usize].infantry && matches!(b.info[d.idx as usize].role, Role::Tank | Role::Arty | Role::Aa) && d.cost.mass <= budget).copied().collect();
                // As much less of it as it answers the enemy worse than the rest of the army does
                // (rifles do next to nothing to tanks).
                let mean = |v: &[&UnitDef]| v.iter().map(|d| b.counter(defs, d, pf.counter)).sum::<f32>() / v.len().max(1) as f32;
                let land_pool: Vec<&UnitDef> = opts.iter().filter(|d| matches!(b.info[d.idx as usize].role, Role::Tank | Role::Arty) && !b.info[d.idx as usize].infantry).copied().collect();
                let fit = if land_pool.is_empty() { 1.0 } else { (mean(&foot) / mean(&land_pool).max(0.01)).clamp(0.2, 1.5) };
                if !foot.is_empty() && foot_mass < pf.infantry * fit * all {
                    pick = weighted(rng, &foot, tiered);
                    if let Some(d) = pick {
                        foot_mass += d.cost.mass;
                    }
                }
                for (r, _) in wants {
                    let pool = of(r);
                    if pick.is_none() && !pool.is_empty() {
                        pick = weighted(rng, &pool, tiered);
                        break;
                    }
                }
            }
        }
        if let Some(d) = pick {
            queued[b.info[d.idx as usize].role as usize] += d.cost.mass;
            // One new unit per update while the bank is low.
            committed += d.cost.mass;
            may_spend &= committed < p.mass + p.income_m * 20.0;
            out.push(Command::Produce { factory: m.id, def: d.idx, count: 1 });
            b.fac_building.insert(m.id, d.idx);
        }
    }
    b.fac_building.retain(|id, _| mine.binary_search_by_key(id, |m| m.id).is_ok());
    b.facs_n = land_facs;
    b.assist_n = mine.iter().filter(|x| defs.get(x.def).is_engineer() && matches!(x.order, Some(Order::Assist(t)) if mine.binary_search_by_key(&t, |y| y.id).map_or(false, |k| mine[k].fq.is_some()))).count() as u32;
    may_spend
}

/// Extractor and radar upgrades.
fn upgrades(b: &Brain, pf: &Profile, e: &Eco, may_spend: bool, out: &mut Vec<Command>) {
    let cx = e.cx;
    let defs = cx.defs;
    let (p, start, mine) = (e.p, e.start, e.mine);
    let (pump_up, radar_up, mexes, home_safe, press, role_mass) = (e.pump_up, e.radar_up, e.mexes, e.home_safe, e.press, e.role_mass);
    let is_radar = |d: &UnitDef| d.is_structure() && d.has_radar() && !d.armed();
    let land_mass = role_mass[Role::Tank as usize] + role_mass[Role::Arty as usize] + role_mass[Role::Aa as usize];
    // --- extractor upgrades (M27's upgrade manager): the safest one first, more at once as income grows
    let max_up = 1 + (p.income_m / 25.0) as u32;
    // Not while the enemy army is much bigger than ours: an upgrade costs the mass of a few tanks
    // and pays back in minutes, which a base under attack does not have.
    let outgunned = !off("outgunned") && b.enemy_peak > land_mass * 1.6 + 500.0;
    // Storming a beaten enemy: the mass goes into the army, not into upgrades paying back in minutes.
    let closing = b.plan == Plan::Storm && press > 0.5;
    if pump_up < max_up && !closing && mexes >= pf.mex_up_at && p.income_e > 120.0 && (p.mass > 200.0 || p.spend_m < p.income_m * 1.1) && home_safe && !outgunned {
        let cand = mine
            .iter()
            .filter(|m| {
                let d = defs.get(m.def);
                !m.uc && !m.upg && d.needs_deposit && d.upgrade_id.map_or(false, |t| defs.get(t).cost.mass < p.mass + p.income_m * 100.0 && defs.get(t).eco.upkeep <= p.income_e * 0.25)
            })
            .min_by(|x, y| (defs.get(x.def).tier, x.pos.dist(start)).partial_cmp(&(defs.get(y.def).tier, y.pos.dist(start))).unwrap());
        if let Some(m) = cand {
            out.push(Command::Upgrade { ids: vec![m.id] });
        }
    }
    // --- radar upgrades, when the energy carries the higher upkeep
    if radar_up == 0 && may_spend && home_safe {
        let cand = mine.iter().find(|m| {
            let d = defs.get(m.def);
            !m.uc && !m.upg && is_radar(d) && d.upgrade_id.map_or(false, |t| defs.get(t).eco.upkeep <= p.income_e * 0.12 && defs.get(t).cost.mass < p.income_m * 40.0)
        });
        if let Some(m) = cand {
            out.push(Command::Upgrade { ids: vec![m.id] });
        }
    }
}


thread_local!(static SCRATCH: std::cell::RefCell<PathScratch> = Default::default());

/// The point `len` along a path from `from` (`find_path` order: goal first).
fn at_len(from: V2, path: &[V2], len: f32) -> V2 {
    let (mut at, mut left) = (from, len);
    for &q in path.iter().rev() {
        let d = at.dist(q);
        if d >= left {
            return at + (q - at).norm() * left;
        }
        left -= d;
        at = q;
    }
    at
}

/// Turrets reaching further than this make no wall to keep out of: a heavy battery covers half
/// the map (the guns have to deal with it).
const WALL_MAX: f32 = 130.0;

/// The walking path from `from` to `to` round the reach of the turrets `walls` (centre, reach),
/// if there is a way round; those covering either end are no obstacle (they are what is being
/// attacked, or the army is in their reach already). Goal first, like `find_path`.
fn path_round(map: &MapData, occ: &[u8], from: V2, to: V2, walls: &[(V2, f32)]) -> Vec<V2> {
    let walls: Vec<&(V2, f32)> = walls.iter().filter(|(q, r)| q.dist(from) > r + 4.0 && q.dist(to) > r + 4.0).collect();
    let dims = map.dims();
    let path = |grid: &[u8]| SCRATCH.with(|sc| find_path(grid, dims, from, to, WAY_LAND, &mut sc.borrow_mut()));
    if walls.is_empty() {
        return path(occ);
    }
    let mut grid = occ.to_vec();
    for (q, r) in walls {
        let (cx, cy) = map.cell_of(*q);
        let k = (r / CELL).ceil() as i32 + 1;
        for y in (cy - k).max(0)..(cy + k + 1).min(dims.1 as i32) {
            for x in (cx - k).max(0)..(cx + k + 1).min(dims.0 as i32) {
                if v2((x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL).dist(*q) < *r {
                    grid[y as usize * dims.0 + x as usize] = 1;
                }
            }
        }
    }
    let round = path(&grid);
    if round.first().is_some_and(|q| q.dist(to) < 12.0) {
        round
    } else {
        path(occ)
    }
}

/// Depth and width of the exit lane kept free beyond a land factory's ring, on the door side.
const LANE: f32 = 16.0;
/// Clearance (cells) kept free of other buildings around every own land/air factory, on top of
/// its own footprint half: generators and the like used to box factories in.
const RING: f32 = 2.0 * CELL;
/// How far apart new land factories are spread, so their rings never overlap.
const FAC_SPACING: f32 = 14.0;

/// Centre and half-footprint of every own land/air factory, standing or ordered (the no-build
/// ring around it), and every land factory's exit lane: centre, exit direction, half depth,
/// half width. Used by `eco`'s `spot` (new buildings) and `army` (idle units standing in one).
fn factory_rings(defs: &Defs, mine: &[Mine], rally: V2) -> (Vec<(V2, f32)>, Vec<(V2, V2, f32, f32)>) {
    let half = |d: &UnitDef| d.footprint as f32 * CELL * 0.5;
    let is_fac = |d: &UnitDef, air: bool| fac_kind(defs, d, air);
    let (mut rings, mut lanes) = (vec![], vec![]);
    let mut add = |pos: V2, d: &UnitDef, to: V2| {
        if is_fac(d, false) || is_fac(d, true) {
            rings.push((pos, half(d)));
        }
        if is_fac(d, false) {
            let side = crate::sim::systems::exit_side(pos, Some(to));
            lanes.push((pos + side * (half(d) + RING + LANE * 0.5), side, LANE * 0.5, half(d) + RING));
        }
    };
    for m in mine {
        add(m.pos, defs.get(m.def), m.rally.unwrap_or(rally));
        for (bd, q) in &m.builds {
            if !mine.iter().any(|x| x.pos == *q && x.def == *bd) {
                add(*q, defs.get(*bd), rally);
            }
        }
    }
    (rings, lanes)
}
fn in_ring(rings: &[(V2, f32)], q: V2, h: f32) -> bool {
    rings.iter().any(|(c, half)| (q.x - c.x).abs() < half + RING + h && (q.y - c.y).abs() < half + RING + h)
}
fn in_lane_box(lanes: &[(V2, V2, f32, f32)], q: V2, h: f32) -> bool {
    lanes.iter().any(|(c, side, along, across)| ((q - *c).dot(*side)).abs() < along + h && ((q - *c).dot(side.perp())).abs() < across + h)
}

fn same(cur: Option<Order>, o: Order) -> bool {
    match (cur, o) {
        (Some(Order::Move(a)), Order::Move(b)) | (Some(Order::AttackMove(a)), Order::AttackMove(b)) => a.dist(b) < 5.0,
        (Some(Order::Attack(a)), Order::Attack(b)) => a == b,
        (Some(Order::AttackGround { pos: a, .. }), Order::AttackGround { pos: b, .. }) => a.dist(b) < 2.0,
        _ => false,
    }
}

/// What every phase of `army` reads: worked out once per think at its start.
struct War<'a> {
    cx: &'a Ctx<'a>,
    p: &'a Player,
    me: u8,
    team: u8,
    tick: u32,
    start: V2,
    /// Where the army falls back to and gathers: our safe zone closest to the enemy.
    rally: V2,
    home_comp: u16,
    /// The main force was attacking when this think began.
    attacking: bool,
    mine: &'a [Mine],
    /// Our mobile units, finished and not inside anything.
    live: Vec<&'a Mine>,
    /// Fighters on foot on the home land mass, and those set down on another one.
    land: Vec<&'a Mine>,
    abroad: Vec<&'a Mine>,
    /// Finished factories that make land units.
    land_facs: Vec<&'a Mine>,
    /// Slots taken in every transport and building.
    aboard: BTreeMap<u32, i32>,
}

impl War<'_> {
    fn free_at(&self, q: V2) -> V2 {
        let map = self.cx.map;
        let (x, y) = map.cell_of(map.clamp(q));
        nearest_free(&map.blocked, map.dims(), x, y).map_or(q, |(x, y)| v2((x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL))
    }
    /// An order is only sent when it changes something.
    fn go(&self, orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order) {
        let arrived = match o {
            Order::Move(q) | Order::AttackMove(q) => m.orders == 0 && m.pos.dist(q) < if self.cx.defs.get(m.def).is_air() { 22.0 } else { 8.0 },
            _ => false,
        };
        // A unit on its way into a building, a trench or a carrier (or storming or capturing one) keeps at it;
        // the march or the defence would otherwise call it back every second.
        let loading = matches!(m.order, Some(Order::Load(_)) | Some(Order::Capture(_))) && matches!(o, Order::Move(_) | Order::AttackMove(_));
        if !arrived && !loading && !same(m.order, o) {
            orders.insert(m.id, o);
        }
    }
    fn riders(&self, id: u32) -> i32 {
        self.aboard.get(&id).copied().unwrap_or(0)
    }
    /// A transport with no orders, or only a move to where it already stands (a crowded rally
    /// point can leave it a step short of its goal for ever), is free for a job.
    /// An empty transport assisting a factory (waiting for what comes out) is free too.
    fn parked(&self, t: &Mine) -> bool {
        t.orders == 0 || (t.orders == 1 && matches!(t.order, Some(Order::Move(q)) if q.dist(t.pos) < 10.0)) || (t.orders == 1 && matches!(t.order, Some(Order::Assist(_))) && self.riders(t.id) == 0)
    }
    fn still(&self, m: &Mine) -> bool {
        self.cx.census.get(m.id).map_or(false, |c| c.vel.len() < 0.05)
    }
    fn busy(&self, m: &Mine) -> bool {
        self.cx.census.get(m.id).map_or(false, |c| c.firing)
    }
}

fn threat_of(info: &[Info], m: &Mine) -> f32 {
    info[m.def as usize].threat.max(info[m.def as usize].aa * 0.3)
}


/// Known enemy ground strength around a point: units in sight and remembered turrets that
/// reach it. Long-range batteries further off than the units looked for are no part of this
/// fight: falling back would not take the army out of their reach (a heavy battery covers half
/// the map, rally zone included), so counting them made attacks turn back as soon as they began.
fn enemy_near_of(memory: &BTreeMap<u32, Seen>, info: &[Info], q: V2, r: f32) -> f32 {
    memory
        .values()
        .filter(|s| !s.air && (s.known || s.structure))
        .filter(|s| s.pos.dist(q) < if s.structure { (info[s.def as usize].range + 15.0).min(r + 15.0) } else { r })
        .map(|s| info[s.def as usize].threat)
        .sum()
}

/// Enemy artillery known to reach a point (radar finds guns by their shells).
fn shelled_of(memory: &BTreeMap<u32, Seen>, info: &[Info], q: V2) -> f32 {
    memory.values().filter(|s| s.known && !s.air && !s.structure && info[s.def as usize].indirect && s.pos.dist(q) < info[s.def as usize].range).map(|s| info[s.def as usize].threat).sum()
}

fn in_task(b: &Brain, id: u32) -> bool {
    b.tasks.iter().any(|t| t.units.contains(&id))
}

/// How hard the profile raids right now (0 = never under this, `LR_AIOFF=harass` holds it there).
fn harass_of(pf: &Profile) -> f32 {
    if off("harass") { 0.0 } else { pf.harass }
}

/// The battery's guns: the body's artillery (not infantry).
fn battery_gun(info: &[Info], m: &Mine) -> bool {
    let i = info[m.def as usize];
    i.role == Role::Arty && !i.infantry && !off("battery")
}

/// Scouts, raiders, zone defence, the main army and its micro.
fn army(b: &mut Brain, pf: &Profile, me: u8, cx: &Ctx, mine: &[Mine], out: &mut Vec<Command>) {
    let (defs, map, game, census) = (cx.defs, cx.map, cx.game, cx.census);
    let p = &game.players[me as usize];
    let (team, tick, start) = (p.team, game.tick, p.start);
    {
        // Our land army against the enemy's; little seen of the enemy: assume it has what a player
        // fields by this time of the game.
        let own: f32 = mine.iter().filter(|m| !m.uc && !m.hosted && !defs.get(m.def).is_structure() && matches!(b.info[m.def as usize].role, Role::Tank | Role::Arty | Role::Aa)).map(|m| b.info[m.def as usize].threat).sum();
        let foe = b.enemy_peak.max(0.2 * tick.min(9000) as f32);
        b.edge = own / (foe + 150.0);
        b.pick_plan(cx, team);
    }
    let mut orders: BTreeMap<u32, Order> = BTreeMap::new();
    let mut then: Vec<(u32, Order)> = vec![];
    let live: Vec<&Mine> = mine.iter().filter(|m| !m.uc && !m.hosted && !defs.get(m.def).is_structure()).collect();
    b.scout_target.retain(|id, _| census.get(*id).is_some());
    b.raiders.retain(|id| census.get(*id).is_some());
    b.boarding.retain(|id, until| tick < *until && census.get(*id).map_or(false, |c| !c.hosted));
    let home_comp = b.zones[b.home].comp;
    let fighters_on_foot: Vec<&Mine> = live.iter().filter(|m| matches!(b.info[m.def as usize].role, Role::Tank | Role::Arty | Role::Aa) && !b.boarding.contains_key(&m.id)).copied().collect();
    // Units set down on another land mass fight there on their own (`abroad`).
    let (land, abroad): (Vec<&Mine>, Vec<&Mine>) = fighters_on_foot.iter().copied().partition(|m| b.zones[b.zone_at(m.pos)].comp == home_comp);
    let (_, rally) = b.rally(map, start);
    // The known enemy commander nearest the rally point (`spot_kill`'s counterpart): long guns in
    // reach and, once in a while, a bomber strike go all out for it (`LR_AIOFF=snipe`).
    let commander_seen: Option<(u32, Seen)> = if off("snipe") {
        None
    } else {
        b.memory
            .iter()
            .filter(|(_, s)| s.known && s.team != TEAM_HOSTILE && cx.defs.factions.iter().any(|f| f.commander == Some(s.def)))
            .min_by(|(ida, sa), (idb, sb)| (sa.pos.dist(rally), **ida).partial_cmp(&(sb.pos.dist(rally), **idb)).unwrap())
            .map(|(id, s)| (*id, *s))
    };
    // Land factories send what they finish there (the order the march gives new units anyway), so a
    // transport assisting one carries it (`ai.rs` stops engineers and the like coming out).
    let land_facs: Vec<&Mine> = mine.iter().filter(|m| !m.uc && m.fq.is_some() && defs.get(m.def).builds.iter().any(|x| !defs.get(*x).is_air() && !defs.get(*x).is_structure())).collect();
    let mut aboard: BTreeMap<u32, i32> = BTreeMap::new();
    for r in census.list.iter().filter(|r| r.hosted && r.hp > 0.0) {
        *aboard.entry(r.host).or_default() += defs.get(r.def).cargo as i32;
    }
    let attacking = matches!(b.phase, Phase::Attack(_));
    let w = War { cx, p, me, team, tick, start, rally, home_comp, attacking, mine, live, land, abroad, land_facs, aboard };
    let w = &w;

    army_scouts(b, w, &mut orders);
    factory_exits(b, w, &mut orders, out);
    let mut free = defend(b, pf, w, &mut orders);
    // Buildings our infantry may walk into, with the room left in them.
    let riders = |id: u32| w.riders(id);
    let mut refuges: Vec<(u32, V2, i32)> = census
        .list
        .iter()
        .filter(|c| c.structure && c.done && c.hp > 0.0 && defs.get(c.def).is_garrison() && (c.team == team || c.owner == NEUTRAL))
        .map(|c| (c.id, c.pos, defs.get(c.def).transport.as_ref().map_or(0, |t| t.capacity as i32) - riders(c.id)))
        .filter(|h| h.2 > 0)
        .collect();
    b.held.retain(|id, until| tick < *until && census.get(*id).map_or(false, |c| c.hp > 0.0));
    shelter(b, w, &mut orders, &mut free, &mut refuges);
    landings(b, pf, w, &mut orders, &mut then, &mut free, &refuges);
    garrisons(b, pf, w, &mut orders, &mut free, out);

    let main = free;
    // (Riding the air ferry, a unit stays in the body: it rejoins it on the far bank.)
    let on_ferry = |id: &u32| b.ferry.as_ref().is_some_and(|f| f.riders.contains(id)) && census.get(*id).is_some_and(|c| c.hp > 0.0);
    b.body.retain(|id| main.iter().any(|m| m.id == *id) || on_ferry(id));
    b.joiners.retain(|id| main.iter().any(|m| m.id == *id));
    let threat = |m: &Mine| threat_of(&b.info, m);
    let total: f32 = main.iter().map(|m| threat(m)).sum();
    let press = b.press();
    let min_force = pf.min_force * (1.0 + 0.4 * b.wave as f32).min(4.0) * (1.0 - 0.6 * press);
    // Ahead, the army is slower to fall back and asks less superiority of each attack.
    let k_atk = atk_scale(me);
    let min_force = min_force * k_atk;
    let pf = &Profile { retreat: pf.retreat * (1.0 - 0.3 * press), attack: pf.attack * (1.0 - 0.35 * press) * k_atk, ..*pf };
    let (centre, bat_ids) = main_force(b, pf, w, &mut orders, &mut then, main, total, press, min_force, k_atk);
    abroad_fight(b, pf, w, &mut orders);
    scavengers(b, w, &mut orders, &mut then);
    let (ferry_riders, fresh_riders) = air_ferry(b, w, &mut orders, &mut then);
    let (used, mut spare_lift) = air_transports(b, pf, w, &mut orders, &mut then);
    storming(b, w, &mut orders);
    capture(b, w, &mut orders);
    carriers(b, w, &mut orders, &mut then, centre, &mut spare_lift);
    lifts(b, w, &mut orders, &mut then, spare_lift, &used);
    snipes(b, w, &mut orders, commander_seen, &bat_ids);
    micro(b, w, &mut orders, &mut then, centre, &bat_ids);

    // --- mobile radars stay just behind the army so that it sees what it can reach
    let anchor = w.free_at(centre + (start - centre).norm() * 12.0);
    for m in w.live.iter().filter(|m| b.info[m.def as usize].role == Role::Radar) {
        w.go(&mut orders, m, Order::Move(anchor));
    }
    aircraft(b, pf, w, &mut orders, &mut then, commander_seen, centre);

    // Units waiting for the air ferry keep waiting: the march, the garrisons and the rest would
    // call them off every second.
    for id in &ferry_riders {
        if !fresh_riders.contains(id) && mine.iter().any(|m| m.id == *id && matches!(m.order, Some(Order::Ferry { .. }))) {
            orders.remove(id);
        }
    }
    if !orders.is_empty() {
        out.push(Command::Orders { ids: orders.keys().copied().collect(), orders: orders.values().copied().collect(), queue: false });
    }
    for (id, o) in then {
        if orders.contains_key(&id) {
            out.push(Command::Orders { ids: vec![id], orders: vec![o], queue: true });
        }
    }
}

/// Scouts keep every zone's intel fresh, the stalest and most forward first (RNG, M28)
fn army_scouts<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>) {
    let cx = w.cx;
    let defs = cx.defs;
    let tick = w.tick;
    let live = &w.live;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let role = |m: &Mine| b.info[m.def as usize].role;
    let mut taken: Vec<usize> = vec![];
    for m in live.iter().filter(|m| role(m) == Role::Scout) {
        let air = defs.get(m.def).is_air();
        let cur = b.scout_target.get(&m.id).copied().filter(|z| tick - b.zones[*z].seen > 100 && !taken.contains(z));
        let zi = cur.or_else(|| {
            (0..b.zones.len())
                .filter(|&i| i != b.home && (air || b.zones[i].reachable) && !taken.contains(&i))
                .max_by(|&x, &y| {
                    let s = |i: usize| (tick - b.zones[i].seen).min(6000) as f32 * (0.4 + b.zones[i].front) - m.pos.dist(b.zones[i].pos) * 2.0;
                    s(x).total_cmp(&s(y))
                })
        });
        if let Some(zi) = zi {
            taken.push(zi);
            b.scout_target.insert(m.id, zi);
            go(orders, m, Order::Move(b.zones[zi].pos));
        }
    }
}

/// Factories send what they finish to the rally point; idle units are walked out of the factories' way.
fn factory_exits<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, out: &mut Vec<Command>) {
    let cx = w.cx;
    let defs = cx.defs;
    let (start, rally) = (w.start, w.rally);
    let (live, mine, land_facs) = (&w.live, w.mine, &w.land_facs);
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    if !off("rally") {
        for f in land_facs.iter() {
            let d = defs.get(f.def);
            // A forward factory rallies towards the front from its own zone instead of pulling
            // reinforcements all the way back to the main rally point.
            let forward = f.pos.dist(start) > 45.0;
            let base = if forward { b.zones[b.zone_at(f.pos)].pos + b.fwd * 10.0 } else { rally };
            // At least 20 past the ring and lane, so finished units do not loiter at the door.
            let side = crate::sim::systems::exit_side(f.pos, Some(base));
            let clear = d.footprint as f32 * CELL * 0.5 + RING + LANE + 20.0;
            let target = if f.pos.dist(base) >= clear { base } else { f.pos + side * clear };
            if f.rally.map_or(true, |r| r.dist(target) > 5.0) {
                out.push(Command::Orders { ids: vec![f.id], orders: vec![Order::AttackMove(target)], queue: false });
            }
        }
    }
    if !off("lanes") {
        // An idle land unit (not an engineer, still inside a factory's ring or lane) is walked
        // out, so the next one leaving the factory is not blocked by it.
        let (rings, lanes) = factory_rings(defs, mine, rally);
        for m in live.iter().filter(|m| !defs.get(m.def).is_engineer() && !defs.get(m.def).is_air() && m.orders == 0 && !b.boarding.contains_key(&m.id)) {
            if in_ring(&rings, m.pos, 0.5) || in_lane_box(&lanes, m.pos, 0.5) {
                go(orders, m, Order::Move(rally));
            }
        }
    }
}

/// Raiders, zone defence, counter-battery hunts and task forces. Returns the land units still free.
fn defend<'a>(b: &mut Brain, pf: &Profile, w: &War<'a>, orders: &mut BTreeMap<u32, Order>) -> Vec<&'a Mine> {
    let cx = w.cx;
    let game = cx.game;
    let (me, team, tick, rally) = (w.me, w.team, w.tick, w.rally);
    let land = &w.land;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let threat = |m: &Mine| threat_of(&b.info, m);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    // Raiders (M27's initial raiders, M28's raider zones): a few fast units go for lightly
    // held extractor zones and run from anything stronger.
    if (b.raiders.len() as u32) < pf.raiders {
        for m in land.iter() {
            let inf = b.info[m.def as usize];
            if (b.raiders.len() as u32) < pf.raiders && inf.role == Role::Tank && inf.speed >= 4.4 && inf.mass <= 450.0 && !b.raiders.contains(&m.id) {
                b.raiders.push(m.id);
            }
        }
    }
    let raid: Vec<&Mine> = land.iter().filter(|m| b.raiders.contains(&m.id)).copied().collect();
    if raid.len() as u32 >= pf.raiders.min(2) && !raid.is_empty() {
        let force: f32 = raid.iter().map(|m| threat(m)).sum();
        let centre = raid.iter().fold(v2(0.0, 0.0), |a, m| a + m.pos) * (1.0 / raid.len() as f32);
        let lure = |z: &Zone| z.prize > 0.0 || (!z.deposits.is_empty() && z.front > 0.55 && z.mine == 0.0 && tick - z.seen > 600);
        let ok = |z: &Zone| z.reachable && lure(z) && z.danger() <= force * 0.6;
        if b.raid_zone.map_or(true, |i| !ok(&b.zones[i])) {
            b.raid_zone = (0..b.zones.len()).filter(|&i| ok(&b.zones[i])).max_by(|&x, &y| {
                let s = |i: usize| (b.zones[i].prize.max(100.0)) / (40.0 + centre.dist(b.zones[i].pos));
                s(x).total_cmp(&s(y))
            });
        }
        let flee = enemy_near(centre, 45.0) > force * 1.2;
        for m in &raid {
            match (flee, b.raid_zone) {
                (false, Some(zi)) => go(orders, m, Order::AttackMove(b.zones[zi].enemy_pos)),
                _ => go(orders, m, Order::Move(rally)),
            }
        }
    }

    let attacking = matches!(b.phase, Phase::Attack(_));
    // Zone defence (M28): every zone of ours with enemies in it gets the nearest units, enough
    // to outmatch what was seen there. Control points nobody of ours holds get a detachment.
    let mut free: Vec<&Mine> = land.iter().filter(|m| !b.raiders.contains(&m.id) || raid.len() < pf.raiders.min(2) as usize).copied().collect();
    let all_force: f32 = free.iter().map(|m| threat(m)).sum();
    let mut needs: Vec<(f32, f32, V2)> = vec![];
    for (i, z) in b.zones.iter().enumerate() {
        let ours = if pf.team { z.own } else { z.mine };
        if z.enemy > 0.0 && ours > 0.0 {
            needs.push((ours + if i == b.home { 1.0e6 } else { 0.0 }, z.enemy * 1.25 + 40.0, z.enemy_pos));
        }
    }
    let mut cps: Vec<&Zone> = b.zones.iter().filter(|z| z.reachable && z.cp.and_then(|k| game.points.get(k)).map_or(false, |cp| cp.owner != team) && z.danger() <= all_force * 0.5).collect();
    cps.sort_by(|x, y| x.d_home.total_cmp(&y.d_home));
    for z in cps.iter().take(2) {
        let cp = game.points[z.cp.unwrap()].pos;
        needs.push((1000.0 - z.d_home, (z.danger() * 1.3).max(150.0), cp));
    }
    // Counter-battery: enemy artillery found shelling our zones, the rally point or the army
    // (radar picks up its shells) is run down by the nearest units: mortars and howitzers are
    // helpless up close (minimum range, slow traverse) and cannot fire on the move.
    let mut hunt_need = 0.0;
    let mut guns: Vec<(u32, Seen)> = b.memory.iter().filter(|(_, s)| s.known && !s.air && !s.structure && b.info[s.def as usize].indirect).map(|(id, s)| (*id, *s)).collect();
    guns.sort_by(|x, y| (x.1.pos.dist(rally), x.0).partial_cmp(&(y.1.pos.dist(rally), y.0)).unwrap());
    let mut hunted = vec![];
    for (gid, s) in guns {
        let reach = b.info[s.def as usize].range + 20.0;
        let threatens = s.pos.dist(rally) < reach || (attacking && s.pos.dist(b.step) < reach) || b.zones.iter().any(|z| z.own > 0.0 && z.pos.dist(s.pos) < reach);
        // Covered by a whole army: that is the main force's job, not a detachment's.
        let guard = enemy_near(s.pos, 35.0) - b.info[s.def as usize].threat;
        let need = b.info[s.def as usize].threat * 1.5 + guard * 1.3 + 60.0;
        if threatens && hunt_need + need < all_force * 0.4 && !needs.iter().any(|n| n.2.dist(s.pos) < 20.0) {
            hunt_need += need;
            b.ops[2] += !b.hunted.contains(&gid) as u32;
            hunted.push(gid);
            needs.push((2.0e5 - s.pos.dist(rally), need, s.pos));
        }
    }
    b.hunted = hunted;
    needs.sort_by(|x, y| y.0.total_cmp(&x.0));

    // --- task forces: a few units each (the fast ones first, a handful of infantry along to take
    // buildings over) go for weakly held enemy zones away from the main attack: extractors,
    // outposts. They take what they find there, go on to the next such zone near it, and fall
    // back when they meet more than they can take on (that zone is then left alone a while).
    // Zone defence does not pick them apart, and the main army leaves such zones to them.
    let main_target = if let Phase::Attack(zi) = b.phase { Some(zi) } else { None };
    let committed_now = |id: u32| attacking && (b.body.contains(&id) || b.joiners.contains(&id));
    for t in b.tasks.iter_mut() {
        t.units.retain(|id| free.iter().any(|m| m.id == *id) && !committed_now(*id));
    }
    // (A task force that is gone leaves its zone alone for two minutes at most.)
    for t in b.tasks.iter_mut().filter(|t| t.units.is_empty()) {
        t.until = t.until.min(tick + 1200);
    }
    b.tasks.retain(|t| tick < t.until);
    let in_task = |b: &Brain, id: u32| b.tasks.iter().any(|t| t.units.contains(&id));
    // How hard the profile raids right now (0 = never under this, `LR_AIOFF=harass` holds it there).
    let harass = if off("harass") { 0.0 } else { pf.harass };
    // Zones a task force could take (zone, need): known prizes, weakly held, away from the main
    // attack. Needs less the more aggressive the profile: smaller, faster hit-and-run groups.
    let task_zone = |b: &Brain, from: V2, pool: f32, near: Option<V2>| -> Option<(usize, f32)> {
        let mt = main_target.map(|zi| b.zones[zi].pos);
        (0..b.zones.len())
            .filter_map(|i| {
                let z = &b.zones[i];
                let base = z.base.is_some_and(|o| game.players[o as usize].alive && hostile(team, game.players[o as usize].team));
                if !z.reachable || base || z.boss || z.prize <= 0.0 || Some(i) == main_target || mt.is_some_and(|q| q.dist(z.pos) < 80.0) || b.tasks.iter().any(|t| t.zone == i) || near.is_some_and(|q| q.dist(z.pos) > 150.0) {
                    return None;
                }
                let def = b.defence(z);
                let need = (def * (2.5 - 0.7 * harass) + 400.0 - 200.0 * harass).max(600.0 - 250.0 * harass);
                (need <= pool).then(|| (b.worth(cx, team, z) / (60.0 + from.dist(z.pos)) / (1.0 + def / 200.0), i, need))
            })
            .max_by(|x, y| x.0.total_cmp(&y.0).then(y.1.cmp(&x.1)))
            .map(|x| (x.1, x.2))
    };
    if pf.tasks > 0 && !off("tasks") && b.kill == 0 && tick > (1800.0 - 900.0 * harass) as u32 {
        let active = b.tasks.iter().filter(|t| !t.units.is_empty()).count() as u32;
        // Only what waits at the rally point, and never more than a third of it (more, the more
        // aggressive the profile).
        let pool: Vec<&Mine> = free.iter().filter(|m| m.pos.dist(rally) < 60.0 && !committed_now(m.id) && !in_task(b, m.id) && !b.party.contains(&m.id) && !b.raiders.contains(&m.id) && b.info[m.def as usize].role == Role::Tank).copied().collect();
        let pool_force: f32 = pool.iter().map(|m| threat(m)).sum();
        if active < pf.tasks + (2.0 * harass).round() as u32 + if b.plan == Plan::Starve { 2 } else { 0 } && pool_force >= 900.0 - 500.0 * harass {
            if let Some((zi, need)) = task_zone(b, rally, pool_force * (0.33 + 0.17 * harass), None) {
                let mut cands = pool.clone();
                cands.sort_by(|x, y| (b.info[x.def as usize].infantry, -b.info[x.def as usize].speed, x.id).partial_cmp(&(b.info[y.def as usize].infantry, -b.info[y.def as usize].speed, y.id)).unwrap());
                let (mut got, mut units, mut foot) = (0.0, vec![], 0);
                for m in cands {
                    let inf = b.info[m.def as usize];
                    if inf.infantry {
                        // A few riflemen along to take the buildings over.
                        if game.infantry_capture && foot < 3 && got >= need {
                            foot += 1;
                            units.push(m.id);
                        }
                    } else if got < need && units.len() < 8 {
                        got += threat(m);
                        units.push(m.id);
                    }
                }
                if got >= need {
                    b.tasks.push(Task { zone: zi, units, until: tick + 3000 });
                    b.tasks_sent += 1;
                }
            }
        }
    }
    for k in 0..b.tasks.len() {
        if b.tasks[k].units.is_empty() {
            continue;
        }
        let group: Vec<&Mine> = free.iter().filter(|m| b.tasks[k].units.contains(&m.id)).copied().collect();
        let force: f32 = group.iter().map(|m| threat(m)).sum();
        let gc = group.iter().fold(v2(0.0, 0.0), |a, m| a + m.pos) * (1.0 / group.len() as f32);
        let zi = b.tasks[k].zone;
        let z = &b.zones[zi];
        let done = b.worth(cx, team, z) <= 0.0 && tick - z.seen < 50;
        if enemy_near(gc, 50.0) > force * 1.2 + 30.0 {
            // Too much for us: back home, and that zone is left alone for two minutes.
            for m in &group {
                go(orders, m, Order::Move(rally));
            }
            b.tasks[k].units.clear();
            b.tasks[k].until = tick + 1200;
            b.tasks_lost += 1;
            continue;
        }
        if done {
            b.tasks_won += 1;
            match task_zone(b, gc, force, Some(gc)) {
                Some((next, _)) => {
                    b.tasks[k].zone = next;
                    b.tasks[k].until = b.tasks[k].until.max(tick + 1200);
                }
                None => {
                    b.tasks[k].units.clear();
                    b.tasks[k].until = tick;
                    continue;
                }
            }
        }
        let goal = b.zones[b.tasks[k].zone].enemy_pos;
        // Together: those running ahead wait for the rest.
        let lead = gc.dist(goal);
        for m in &group {
            if m.pos.dist(gc) > 25.0 && m.pos.dist(goal) < lead - 15.0 && lead > 60.0 {
                go(orders, m, Order::Move(free_at(gc)));
            } else {
                go(orders, m, Order::AttackMove(goal));
            }
        }
    }
    free.retain(|m| !b.tasks.iter().any(|t| t.units.contains(&m.id)));

    // The attacking body and its reinforcements are not picked apart for these (only home's own
    // defence may call them): every scout in one of our zones used to take a few, the body melted
    // away and the attack fell back.
    let committed = |m: &Mine| attacking && (b.body.contains(&m.id) || b.joiners.contains(&m.id));
    let dbg = std::env::var("LR_AIDEBUG").ok().map(|v| v.parse::<u8>().unwrap_or(0)) == Some(me) && tick % 300 < 10;
    for (prio, need, at) in needs {
        let home_need = prio >= 1.0e6;
        let mut got = 0.0;
        let mut n = 0;
        while got < need && !free.is_empty() {
            let Some(k) = (0..free.len()).filter(|&k| home_need || !committed(free[k])).min_by(|&x, &y| free[x].pos.dist(at).total_cmp(&free[y].pos.dist(at))) else { break };
            let m = free.swap_remove(k);
            got += threat(m);
            n += 1;
            go(orders, m, Order::AttackMove(at));
        }
        if dbg {
            eprintln!("t={} need prio {:.0} need {:.0} at {:.0},{:.0} d_rally {:.0} got {:.0} ({} units)", tick / 10, prio, need, at.x, at.y, at.dist(rally), got, n);
        }
    }
    free
}


/// Shelter: infantry caught by a stronger enemy, hurt with enemies about, or under
/// artillery fire, gets into the nearest building it can and fights from the roof (out of
/// reach of the guns, seeing further) instead of dying in the open.
fn shelter<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, free: &mut Vec<&'a Mine>, refuges: &mut [(u32, V2, i32)]) {
    let cx = w.cx;
    let defs = cx.defs;
    let tick = w.tick;
    let land = &w.land;
    let threat = |m: &Mine| threat_of(&b.info, m);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let shelled = |q: V2| shelled_of(&b.memory, &b.info, q);
    {
        let mut k = 0;
        while k < free.len() {
            let m = free[k];
            let d = defs.get(m.def);
            if !d.is_infantry() || d.cargo == 0 || matches!(m.order, Some(Order::Load(_))) {
                k += 1;
                continue;
            }
            let foe = enemy_near(m.pos, 40.0) + shelled(m.pos) * 0.6;
            let ours: f32 = land.iter().filter(|o| o.pos.dist(m.pos) < 30.0).map(|o| threat(o)).sum();
            let danger = foe > 0.0 && (foe > ours * 1.5 + 30.0 || m.hp < 0.5);
            let house = if danger { refuges.iter_mut().filter(|h| h.2 >= d.cargo as i32 && h.1.dist(m.pos) < 25.0).min_by(|x, y| x.1.dist(m.pos).total_cmp(&y.1.dist(m.pos))) } else { None };
            match house {
                Some(h) => {
                    h.2 -= d.cargo as i32;
                    orders.insert(m.id, Order::Load(h.0));
                    b.held.insert(h.0, tick + 600);
                    b.ops[1] += 1;
                    free.swap_remove(k);
                }
                None => k += 1,
            }
        }
    }
}


/// Landings (Market Garden, but done properly): infantry carried by air transports, or by
/// land carriers (amphibious ones straight across rivers, round the defended bridges), to a
/// group of buildings near the enemy or ahead of the attack. Set down beside them, it walks
/// in and holds them: spotting for the guns from the roofs, raiding what stands near, a
/// foothold for the army to come up to.
fn landings<'a>(b: &mut Brain, pf: &Profile, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, free: &mut Vec<&'a Mine>, refuges: &[(u32, V2, i32)]) {
    let cx = w.cx;
    let (defs, map, census) = (cx.defs, cx.map, cx.census);
    let (tick, rally) = (w.tick, w.rally);
    let live = &w.live;
    let free_at = |q: V2| w.free_at(q);
    let role = |m: &Mine| b.info[m.def as usize].role;
    let threat = |m: &Mine| threat_of(&b.info, m);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let riders = |id: u32| w.riders(id);
    let parked = |t: &Mine| w.parked(t);
    let harass = harass_of(pf);
    if let Some(l) = &b.landing {
        let left = l.troops.iter().filter(|id| census.get(**id).map_or(false, |c| c.hp > 0.0)).count();
        if left == 0 || tick > l.until {
            b.landing = None;
        }
    }
    // The landing party: as many foot soldiers as the transports we have can lift (a handful),
    // kept back from the attacks at the rally point. Released if no landing comes of it.
    let lift: i32 = live.iter().filter(|t| matches!(role(t), Role::Transport | Role::Carrier)).map(|t| defs.get(t.def).transport.as_ref().map_or(0, |c| c.capacity as i32)).sum();
    b.party.retain(|id| free.iter().any(|m| m.id == *id && !matches!(m.order, Some(Order::Load(_)))));
    let want_party = if pf.landing > 0.0 && b.landing.is_none() && tick > 1200 && !off("landing") { lift.min((6.0 + 6.0 * pf.landing) as i32) } else { 0 };
    if want_party == 0 || tick > b.party_since + 3600 {
        if !b.party.is_empty() && want_party > 0 {
            b.landing_next = tick + 1800;
        }
        b.party.clear();
    }
    if b.party.is_empty() {
        b.party_since = tick;
    }
    if want_party > 0 && tick >= b.landing_next.saturating_sub(600) {
        let mut have: i32 = b.party.iter().filter_map(|id| census.get(*id)).map(|c| defs.get(c.def).cargo as i32).sum();
        let mut cands: Vec<&Mine> = free.iter().filter(|m| defs.get(m.def).is_infantry() && defs.get(m.def).cargo > 0 && !b.party.contains(&m.id) && !matches!(m.order, Some(Order::Load(_)))).copied().collect();
        cands.sort_by(|x, y| (x.pos.dist(rally), x.id).partial_cmp(&(y.pos.dist(rally), y.id)).unwrap());
        for m in cands {
            let c = defs.get(m.def).cargo as i32;
            if have + c <= want_party {
                have += c;
                b.party.push(m.id);
            }
        }
    }
    if b.landing.is_none() && pf.landing > 0.0 && tick >= b.landing_next && tick > 1800 && !off("landing") {
        let idle = |t: &&&Mine| parked(t) && riders(t.id) == 0 && !orders.contains_key(&t.id);
        let air: Vec<&Mine> = live.iter().filter(|t| role(t) == Role::Transport).filter(idle).copied().collect();
        let apcs: Vec<&Mine> = live.iter().filter(|t| role(t) == Role::Carrier && t.pos.dist(rally) < 45.0).filter(idle).copied().collect();
        let swim: Vec<&Mine> = apcs.iter().filter(|t| defs.get(t.def).mv.amphibious).copied().collect();
        let troops: Vec<&Mine> = free.iter().filter(|m| b.party.contains(&m.id) && m.pos.dist(rally) < 55.0 && !matches!(m.order, Some(Order::Load(_)))).copied().collect();
        let cap_of = |v: &[&Mine]| v.iter().map(|t| defs.get(t.def).transport.as_ref().map_or(0, |c| c.capacity as i32)).sum::<i32>();
        // (kind, transports): flying, swimming, driving.
        let mut ways: Vec<(u8, Vec<&Mine>)> = vec![];
        if !air.is_empty() {
            ways.push((0, air.clone()));
        }
        if !swim.is_empty() {
            ways.push((1, swim.clone()));
        }
        if !apcs.is_empty() {
            ways.push((2, apcs.clone()));
        }
        let target_zone = if let Phase::Attack(zi) = b.phase { Some(zi) } else { None };
        // Enemy guns and anti-air covering a straight run from `a` to `q`.
        let along = |a: V2, q: V2, aa: bool| -> f32 {
            b.memory
                .values()
                .filter(|s| !s.air && (s.known || s.structure))
                .filter(|s| {
                    let inf = b.info[s.def as usize];
                    let r = if aa { if inf.aa > 0.0 { inf.range.max(60.0) + 10.0 } else { -1.0 } } else if inf.threat > 0.0 { inf.range + 5.0 } else { -1.0 };
                    let ab = q - a;
                    let t = ((s.pos - a).dot(ab) / ab.len2().max(1.0)).clamp(0.0, 1.0);
                    (a + ab * t).dist(s.pos) < r
                })
                .map(|s| if aa { b.info[s.def as usize].aa } else { b.info[s.def as usize].threat })
                .sum()
        };
        let crosses_water = |a: V2, q: V2| (1..40).any(|k| {
            let (x, y) = map.cell_of(a + (q - a) * (k as f32 / 40.0));
            map.inside(x, y) && map.blocked[map.idx(x, y)] == OCC_DEEP
        });
        let force: f32 = troops.iter().map(|m| threat(m)).sum();
        let mut best: Option<(f32, usize, V2, Vec<usize>)> = None;
        for (wi, (way, ts)) in ways.iter().enumerate() {
            let cap = cap_of(ts).min(troops.len() as i32);
            if cap < 3 {
                continue;
            }
            let from = ts.iter().fold(v2(0.0, 0.0), |a, t| a + t.pos) * (1.0 / ts.len() as f32);
            for h in refuges.iter() {
                let z = &b.zones[b.zone_at(h.1)];
                if h.1.dist(rally) < 50.0 || z.front < 0.3 || z.front > 0.75 + 0.3 * pf.landing || b.held.contains_key(&h.0) {
                    continue;
                }
                let ok_way = match way {
                    0 => z.comp != 0,
                    1 => z.areach,
                    _ => z.reachable && !(b.choke.severe && crosses_water(from, h.1)),
                };
                if !ok_way {
                    continue;
                }
                let group: Vec<usize> = (0..refuges.len()).filter(|&j| refuges[j].1.dist(h.1) < 16.0 && !b.held.contains_key(&refuges[j].0)).collect();
                let room: i32 = group.iter().map(|&j| refuges[j].2).sum();
                let take = room.min(cap);
                if take < 3 {
                    continue;
                }
                let danger = enemy_near(h.1, 45.0);
                if danger > force * (0.6 + 2.0 * pf.landing) + 60.0 * pf.landing {
                    continue;
                }
                if *way == 0 && (z.enemy_aa > 60.0 * pf.landing || along(rally, h.1, true) > 60.0 * pf.landing) {
                    continue;
                }
                // Worth: what of the enemy's stands near (to watch and to raid), ahead of the
                // attack, forward, and for an amphibious crossing a way round the bridges.
                let prize: f32 = b.memory.values().filter(|s| s.structure && s.pos.dist(h.1) < 70.0).map(|s| b.info[s.def as usize].mass).sum();
                let mut score = take as f32 * (1.0 + prize / 500.0).min(3.0) * (0.5 + z.front);
                if let Some(zi) = target_zone {
                    let tz = b.zones[zi].pos;
                    if h.1.dist(tz) < 70.0 || (h.1.dist(tz) < b.step.dist(tz) && h.1.dist(b.step) < 70.0) {
                        score *= 2.0;
                    }
                }
                if *way == 1 {
                    if !z.reachable {
                        score *= 1.8;
                    } else if crosses_water(from, h.1) {
                        score *= if b.choke.severe { 2.5 } else if b.choke.clogged || (b.choke.crossing && tick >= MIDGAME) { 2.0 } else if b.wet { 1.8 } else { 1.3 };
                    }
                }
                if *way != 0 {
                    score /= 1.0 + along(from, h.1, false) / 300.0;
                }
                score /= 60.0 + from.dist(h.1) * 0.5;
                score /= 1.0 + danger / 200.0;
                if best.as_ref().map_or(true, |x| score > x.0) {
                    best = Some((score, wi, h.1, group));
                }
            }
            // A ferry: a swimming carrier takes the party across the river past the choked road and
            // sets it down on the far side (no building to hold), where it joins the army's attack.
            if *way == 1 && (b.choke.clogged || (b.choke.crossing && tick >= MIDGAME)) && !off("ferry") {
                if let Some(far) = b.choke.far.filter(|f| crosses_water(from, *f) && b.zones[b.zone_at(*f)].areach) {
                    let danger = enemy_near(far, 45.0);
                    if danger <= force * (0.6 + 2.0 * pf.landing) + 60.0 * pf.landing {
                        let score = cap as f32 * 3.0 / (60.0 + from.dist(far) * 0.5) / (1.0 + danger / 200.0);
                        if best.as_ref().map_or(true, |x| score > x.0) {
                            best = Some((score, wi, far, vec![]));
                        }
                    }
                }
            }
        }
        if let Some((_, wi, at, group)) = best {
            let ts = &ways[wi].1;
            // No group: a ferry. Everyone fits into the pretend building 0 and nobody is sent into it.
            let mut rooms: Vec<(u32, i32)> = if group.is_empty() { vec![(0, 99)] } else { group.iter().map(|&j| (refuges[j].0, refuges[j].2)).collect() };
            let from = ts.iter().fold(v2(0.0, 0.0), |a, t| a + t.pos) * (1.0 / ts.len() as f32);
            let drop = free_at(at + (from - at).norm() * 7.0);
            let mut pool: Vec<&Mine> = troops.clone();
            pool.sort_by(|x, y| (x.pos.dist(from), x.id).partial_cmp(&(y.pos.dist(from), y.id)).unwrap());
            let (mut sent, mut carriers, mut houses) = (vec![], vec![], vec![]);
            for t in ts.iter() {
                let mut room = defs.get(t.def).transport.as_ref().map_or(0, |c| c.capacity as i32);
                let mut load = vec![];
                pool.retain(|m| {
                    let c = defs.get(m.def).cargo as i32;
                    let Some(h) = rooms.iter_mut().find(|h| h.1 >= c) else { return true };
                    if c > room {
                        return true;
                    }
                    room -= c;
                    h.1 -= c;
                    load.push((m.id, h.0));
                    false
                });
                if load.len() < 2 {
                    continue;
                }
                orders.insert(t.id, Order::Load(load[0].0));
                for (id, _) in load.iter().skip(1) {
                    then.push((t.id, Order::Load(*id)));
                }
                then.push((t.id, Order::Unload { pos: drop, radius: 6.0, occupy: false }));
                then.push((t.id, Order::Move(rally)));
                carriers.push(t.id);
                for (id, h) in load {
                    orders.insert(id, Order::Load(t.id));
                    if h != 0 {
                        then.push((id, Order::Load(h)));
                    }
                    b.boarding.insert(id, tick + 1500);
                    sent.push(id);
                    if h != 0 && !houses.contains(&h) {
                        houses.push(h);
                    }
                }
            }
            if !sent.is_empty() {
                for h in &houses {
                    b.held.insert(*h, tick + 4200);
                }
                free.retain(|m| !sent.contains(&m.id));
                b.party.retain(|id| !sent.contains(id));
                b.ops[0] += 1;
                b.ops[3 + ways[wi].0 as usize] += 1;
                b.note += &format!(" {} {} by {} to {:.0},{:.0}", if group.is_empty() { "ferry" } else { "landing" }, sent.len(), ["air", "amphibious", "land"][ways[wi].0 as usize], at.x, at.y);
                b.landing = Some(Landing { troops: sent, carriers, until: tick + 1500 });
                b.landing_next = tick + (2400.0 / (0.5 + pf.landing) * (1.3 - 0.6 * harass)) as u32;
            }
        } else {
            // Nothing worth a landing now: look again in a while.
            b.landing_next = tick + 300;
        }
    }
}

/// The landing party waits at the rally point; infantry moves into buildings near the front, and those
/// left behind are emptied again.
fn garrisons<'a>(b: &mut Brain, pf: &Profile, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, free: &mut Vec<&'a Mine>, out: &mut Vec<Command>) {
    let cx = w.cx;
    let (defs, census) = (cx.defs, cx.census);
    let (me, team, tick, start, rally) = (w.me, w.team, w.tick, w.start, w.rally);
    let (abroad, mine) = (&w.abroad, w.mine);
    let attacking = w.attacking;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let shelled = |q: V2| shelled_of(&b.memory, &b.info, q);
    let riders = |id: u32| w.riders(id);
    // The party waits at the rally point, out of the attacks and the garrisons.
    for m in free.iter().filter(|m| b.party.contains(&m.id)) {
        if !matches!(orders.get(&m.id), Some(Order::Load(_))) && m.pos.dist(rally) > 20.0 {
            go(orders, m, Order::Move(free_at(rally - b.fwd * 6.0)));
        }
    }
    free.retain(|m| !b.party.contains(&m.id));
    let near_front = |q: V2| q.dist(rally) < 70.0 || q.dist(start) < 50.0;
    let step = b.step;
    let on_the_way = |q: V2| attacking && q.dist(step) < 45.0;
    let mut housed = census.list.iter().filter(|r| r.owner == me && r.hosted && census.get(r.host).map_or(false, |h| h.structure && defs.get(h.def).is_garrison())).count() as u32;
    housed += mine.iter().filter(|m| matches!(m.order, Some(Order::Load(t)) if census.get(t).map_or(false, |h| h.structure))).count() as u32;
    let mut houses: Vec<(u32, V2, i32)> = census
        .list
        .iter()
        .filter(|c| c.structure && c.done && c.hp > 0.0 && defs.get(c.def).is_garrison() && (c.team == team || c.owner == NEUTRAL) && (near_front(c.pos) || on_the_way(c.pos)) && (on_the_way(c.pos) || b.zones[b.zone_at(c.pos)].safe()))
        .map(|c| (c.id, c.pos, defs.get(c.def).transport.as_ref().map_or(0, |t| t.capacity as i32) - riders(c.id)))
        .collect();
    {
        let waiting = matches!(b.phase, Phase::Gather) || pf.garrison >= 6;
        let mut k = 0;
        while k < free.len() && housed < pf.garrison * 2 {
            let m = free[k];
            let d = defs.get(m.def);
            let in_body = b.body.contains(&m.id);
            // Spotters with binoculars on a roof see furthest of all.
            let fits = |h: &&mut (u32, V2, i32)| h.2 >= d.cargo as i32 && if in_body { on_the_way(h.1) && h.1.dist(m.pos) < 25.0 } else { waiting && housed < pf.garrison && near_front(h.1) && h.1.dist(m.pos) < 60.0 };
            let house = if d.is_infantry() && d.cargo > 0 && !b.joiners.contains(&m.id) { houses.iter_mut().filter(|h| fits(h)).min_by(|x, y| x.1.dist(m.pos).total_cmp(&y.1.dist(m.pos))) } else { None };
            match house {
                Some(h) => {
                    h.2 -= d.cargo as i32;
                    housed += 1;
                    orders.insert(m.id, Order::Load(h.0));
                    free.swap_remove(k);
                }
                None => k += 1,
            }
        }
    }
    for c in census.list.iter().filter(|c| c.owner == me && c.structure && defs.get(c.def).is_garrison() && riders(c.id) > 0) {
        let z = &b.zones[b.zone_at(c.pos)];
        let keep = b.held.contains_key(&c.id) || enemy_near(c.pos, 45.0) > 0.0 || shelled(c.pos) > 0.0;
        if !keep && !near_front(c.pos) && !(attacking && c.pos.dist(step) < 70.0) && tick.saturating_sub(z.alert) > 1200 && tick % 100 < 10 {
            out.push(Command::Orders { ids: vec![c.id], orders: vec![Order::Unload { pos: c.pos + (rally - c.pos).norm() * 6.0, radius: 3.0, occupy: false }], queue: false });
        }
    }
    b.stats[2] = housed;
    b.stats[3] = abroad.len() as u32;
    // Units already walking to a building keep doing so.
    free.retain(|m| !matches!(m.order, Some(Order::Load(_))));
}

/// --- the main force: gather at the rally zone, attack a zone it can take, travel zone by
/// zone as one body, fall back when the fight goes badly (M27 platoons, M28 zone moves).
/// Units built during an attack gather too and follow in groups, so the body is not
/// strung out along the road.
/// Returns the body's centre and the guns of its battery.
#[allow(clippy::too_many_arguments)]
fn main_force<'a>(b: &mut Brain, pf: &Profile, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, main: Vec<&'a Mine>, total: f32, press: f32, min_force: f32, k_atk: f32) -> (V2, Vec<u32>) {
    let cx = w.cx;
    let (defs, census) = (cx.defs, cx.census);
    let (me, team, tick, rally) = (w.me, w.team, w.tick, w.rally);
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let threat = |m: &Mine| threat_of(&b.info, m);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let sum = |v: &[&Mine]| v.iter().map(|m| threat(m)).sum::<f32>();
    let within = |v: &[&Mine], at: V2, r: f32| v.iter().filter(|m| m.pos.dist(at) < r).map(|m| threat(m)).sum::<f32>();
    let mid = |v: &[&Mine]| free_at(v.iter().fold(v2(0.0, 0.0), |a, m| a + m.pos * threat(m).max(1.0)) * (1.0 / v.iter().map(|m| threat(m).max(1.0)).sum::<f32>().max(1.0)));
    // Units of the main force away from the rally zone: those that stand still without firing
    // are held by something they cannot hit (no line of fire) and would wait on attack-move for
    // ever, so they walk back without stopping; those shelling something far off are busy.
    let still = |m: &Mine| census.get(m.id).map_or(false, |c| c.vel.len() < 0.05);
    let busy = |m: &Mine| census.get(m.id).map_or(false, |c| c.firing);
    let to_rally = |m: &Mine| {
        let back = matches!(m.order, Some(Order::Move(q)) if q.dist(rally) < 5.0);
        if back || (m.pos.dist(rally) > 60.0 && still(m) && !busy(m)) { Order::Move(rally) } else { Order::AttackMove(rally) }
    };
    let mut centre = rally;
    // Guns the battery (below) gave their orders.
    let mut bat_ids: Vec<u32> = vec![];
    if let (true, Some(s)) = (b.kill != 0 && !main.is_empty(), b.memory.get(&b.kill).copied()) {
        // M27's commander kill: everything on the enemy commander. The army counts as attacking
        // the commander's zone, so when the commander is lost from view (or dead) it carries on
        // there, at the enemy base, instead of walking all the way back to the rally point.
        let o = if s.known { Order::Attack(b.kill) } else { Order::AttackMove(s.pos) };
        for m in &main {
            go(orders, m, o);
        }
        centre = mid(&main);
        b.phase = Phase::Attack(b.zone_at(s.pos));
        b.body = main.iter().map(|m| m.id).collect();
        b.joiners.clear();
        b.step = centre;
        b.step_tick = tick;
        b.best = (f32::MAX, tick);
        b.pushes = 0;
        b.commit = tick + 600;
        b.doubt = 0;
        b.note = format!("kill {} main {:.0}", b.kill, total);
    } else if !main.is_empty() {
        if matches!(b.phase, Phase::Gather) {
            b.body.clear();
            b.joiners.clear();
        }
        let body: Vec<&Mine> = main.iter().filter(|m| b.body.contains(&m.id)).copied().collect();
        let joiners: Vec<&Mine> = main.iter().filter(|m| b.joiners.contains(&m.id)).copied().collect();
        let reserve: Vec<&Mine> = main.iter().filter(|m| !b.body.contains(&m.id) && !b.joiners.contains(&m.id)).copied().collect();
        let force = sum(&body);
        if !body.is_empty() {
            centre = mid(&body);
        }
        if let Phase::Attack(zi) = b.phase {
            let z = &b.zones[zi];
            // Our side of the fight and theirs, counted over the same circle.
            let local = within(&body, centre, 70.0);
            let foe = enemy_near(centre, 70.0);
            let cleared = tick - z.seen < 100 && b.worth(cx, team, z) <= 0.0 && z.enemy <= 0.0;
            // Reinforcements on the way count for half.
            let coming = force + 0.5 * sum(&joiners);
            // Being cut to pieces ends an attack at once; worse odds than hoped only once the
            // commitment is up and they stayed bad for a while.
            let rout = foe > 0.0 && local < pf.retreat * 0.6 * foe;
            let losing = (foe > 0.0 && local < pf.retreat * foe) || coming < pf.retreat * b.nerve * b.defence(z);
            b.doubt = if losing { b.doubt + 1 } else { 0 };
            if body.is_empty() {
                b.phase = Phase::Gather;
                b.wave += 1;
                atk_end(&mut b.atk, &mut b.atk_force, b.atk_took, 0.0);
            } else if rout || (tick >= b.commit && b.doubt >= 8 + (8.0 * press) as u32) {
                b.phase = Phase::Retreat(tick + 400);
                b.wave += 1;
                atk_end(&mut b.atk, &mut b.atk_force, b.atk_took, force);
                // Thrown back from the same zone again and again: try somewhere else for a while.
                b.lost = (zi, if b.lost.0 == zi { b.lost.1 + 1 } else { 1 });
                if b.lost.1 >= 3 {
                    b.avoid = (zi, tick + 3000);
                    b.lost = (zi, 0);
                }
            } else if cleared || !z.reachable {
                if cleared {
                    b.lost = (zi, 0);
                    b.atk_took += 1;
                }
                b.phase = match b.next_target(cx, team, centre, coming, &Profile { attack: pf.attack * b.nerve, ..*pf }) {
                    Some(t) => Phase::Attack(t),
                    None => {
                        atk_end(&mut b.atk, &mut b.atk_force, b.atk_took, force);
                        Phase::Gather
                    }
                };
                b.best = (f32::MAX, tick);
                b.pushes = 0;
                b.commit = tick + 300;
            } else {
                // No progress for a minute (a stand-off without a line of fire, a cliff in the
                // way): drive in for a while; after three tries leave that zone alone.
                let d = centre.dist(z.enemy_pos) + z.danger() * 0.02;
                if d < b.best.0 - 8.0 {
                    b.best = (d, tick);
                } else if tick > b.best.1 + 600 {
                    b.best = (d, tick);
                    b.pushes += 1;
                    if b.pushes > 3 {
                        // Stuck here: the army stays in the field and goes for the next zone
                        // from where it stands; it only falls back if there is none.
                        b.avoid = (zi, tick + 3000);
                        b.pushes = 0;
                        match b.next_target(cx, team, centre, coming, &Profile { attack: pf.attack * b.nerve, ..*pf }) {
                            Some(t) => {
                                b.phase = Phase::Attack(t);
                                b.commit = tick + 300;
                            }
                            None => {
                                b.phase = Phase::Retreat(tick + 300);
                                b.wave += 1;
                                atk_end(&mut b.atk, &mut b.atk_force, b.atk_took, force);
                            }
                        }
                    }
                }
            }
        }
        b.note = format!("main {:.0} body {:.0} joiners {:.0}", total, force, sum(&joiners));
        match b.phase {
            Phase::Gather => {
                for m in &main {
                    go(orders, m, to_rally(m));
                }
                // Stalemates end: ten minutes of waiting halve the superiority asked for.
                let nerve = 1.0 - 0.5 * (tick.saturating_sub(b.busy) as f32 / 6000.0).min(1.0);
                let eager = Profile { attack: pf.attack * nerve, ..*pf };
                // What has arrived decides, not the share of the army: units keep coming.
                let room = 40.0 + (main.len() as f32).sqrt() * 2.0;
                let ready = within(&main, rally, room);
                // Units in a fight far away (artillery shelling a base) do not hold the next attack up.
                let away: f32 = main.iter().filter(|m| m.pos.dist(rally) > room + 20.0 && still(m) && busy(m)).map(|m| threat(m)).sum();
                b.note += &format!(" at rally {:.0} need {:.0} nerve {:.2} edge {:.2}", ready, min_force, nerve, b.edge);
                if std::env::var("LR_AIDEBUG").ok().map(|v| v.parse::<u8>().unwrap_or(0)) == Some(me) && tick % 300 < 10 {
                    let mut h = String::new();
                    for m in &main {
                        let o = match m.order { Some(Order::Move(q)) => format!("M{:.0}", q.dist(rally)), Some(Order::AttackMove(q)) => format!("A{:.0}", q.dist(rally)), Some(Order::Attack(_)) => "T".into(), None => "-".into(), _ => "?".into() };
                        h += &format!(" {}:{:.0}{}{}", defs.get(m.def).id, m.pos.dist(rally), o, if busy(m) { "*" } else { "" });
                    }
                    eprintln!("t={} gather rally {:.0},{:.0} room {:.0} main:{}", tick / 10, rally.x, rally.y, room, h);
                }
                if ready >= min_force && ready >= pf.muster * (1.0 - 0.5 * press) * k_atk.min(1.0) * (total - away) && (tick >= b.calm || press > 0.5) {
                    if let Some(t) = b.pick_target(cx, team, rally, ready, &eager) {
                        b.nerve = nerve;
                        b.phase = Phase::Attack(t);
                        b.atk[0] += 1;
                        b.atk_force = ready;
                        b.atk_took = 0;
                        b.best = (f32::MAX, tick);
                        b.pushes = 0;
                        b.commit = tick + 600;
                        b.doubt = 0;
                        // Everything near the rally point goes: the first bound waits for it.
                        b.body = main.iter().filter(|m| m.pos.dist(rally) < (room * 2.0).max(80.0)).map(|m| m.id).collect();
                        b.step = rally;
                        b.step_tick = tick;
                    }
                }
            }
            Phase::Attack(zi) => {
                bat_ids = march(b, w, orders, then, zi, &body, &joiners, &reserve, centre, force, min_force, press);
            }
            Phase::Retreat(until) => {
                for m in &main {
                    go(orders, m, Order::Move(rally));
                }
                if tick > until || within(&main, rally, 50.0) >= 0.5 * total {
                    // A breather before the next attack, so that a fall-back is not followed by
                    // the same attack in the next second.
                    b.phase = Phase::Gather;
                    b.calm = tick + 200;
                }
            }
        }
    } else {
        b.phase = Phase::Gather;
    }

    if !matches!(b.phase, Phase::Gather) {
        b.busy = tick;
    }
    (centre, bat_ids)
}

/// The attacking body on its way to zone `zi`: bounds, siege, march order, reinforcements. Returns the battery's guns.
#[allow(clippy::too_many_arguments)]
fn march<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, zi: usize, body: &[&'a Mine], joiners: &[&'a Mine], reserve: &[&'a Mine], centre: V2, force: f32, min_force: f32, press: f32) -> Vec<u32> {
    let cx = w.cx;
    let (defs, map) = (cx.defs, cx.map);
    let (me, tick, rally) = (w.me, w.tick, w.rally);
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let still = |m: &Mine| w.still(m);
    let busy = |m: &Mine| w.busy(m);
    let mut bat_ids: Vec<u32> = vec![];
    let to_rally = |m: &Mine| {
        let back = matches!(m.order, Some(Order::Move(q)) if q.dist(rally) < 5.0);
        if back || (m.pos.dist(rally) > 60.0 && still(m) && !busy(m)) { Order::Move(rally) } else { Order::AttackMove(rally) }
    };
    let path = b.route(b.zone_at(b.step), zi, force);
    let mut next = path.get(1).copied().unwrap_or(zi);
    let (hz, hn, since) = b.hop;
    if !off("hop") && hz == zi && hn != zi && next != hn && tick < since + 600 && b.step.dist(b.zones[hn].pos) > 20.0 && path.len() > 2 {
        next = hn;
    } else if (hz, hn) != (zi, next) {
        b.hop = (zi, next, tick);
    }
    // The battery: the body's artillery (not infantry), which keeps back at its own long
    // range and fires as one on what matters most (below), instead of walking in the
    // ranks into the turrets' reach.
    let gun = |m: &Mine| {
        let i = b.info[m.def as usize];
        i.role == Role::Arty && !i.infantry && !off("battery")
    };
    let battery: Vec<&Mine> = body.iter().filter(|m| gun(m)).copied().collect();
    // Bounds: the body moves from step to step, and the next step is only taken once
    // most of it stands at this one (units busy shooting at something far off do not
    // count), so fast units wait for slow ones and the army arrives as one.
    let marching: Vec<&Mine> = body.iter().filter(|m| !busy(m)).copied().collect();
    // Where the march is: the plain mean of the marching units, artillery left out (it
    // stays behind on purpose; weighted by worth one heavy gun would drag it back).
    let front: Vec<&Mine> = marching.iter().filter(|m| !b.info[m.def as usize].indirect && !gun(m)).copied().collect();
    let mc = if front.is_empty() { centre } else { free_at(front.iter().fold(v2(0.0, 0.0), |a, m| a + m.pos) * (1.0 / front.len() as f32)) };
    // Turrets the march can keep out of the reach of: (where, reach + margin, threat, id).
    let walls: Vec<(V2, f32, f32, u32)> = b
        .memory
        .iter()
        .filter(|(_, s)| s.structure && !s.air && b.info[s.def as usize].threat > 0.0 && b.info[s.def as usize].range > 0.0 && b.info[s.def as usize].range <= WALL_MAX)
        .map(|(id, s)| (s.pos, b.info[s.def as usize].range + 8.0, b.info[s.def as usize].threat, *id))
        .collect();
    let wall_at = |q: V2| walls.iter().filter(|w| w.0.dist(q) < w.1).map(|w| w.2).sum::<f32>();
    let rings: Vec<(V2, f32)> = if off("bypass") { vec![] } else { walls.iter().map(|w| (w.0, w.1)).collect() };
    // In the target zone the march heads for the softest thing there worth having, not
    // for the middle (where the turrets stand): undefended extractors and factories
    // first, the turrets' own ground last (a way round the defences, not through them).
    let dest = if next != zi {
        b.zones[next].pos
    } else if off("soft") {
        b.zones[zi].enemy_pos
    } else {
        let score = |id: u32, s: &Seen| {
            let inf = b.info[s.def as usize];
            let cover: f32 = walls.iter().filter(|w| w.3 != id && w.0.dist(s.pos) < w.1).map(|w| w.2).sum();
            inf.mass * if inf.threat > 0.0 { 0.6 } else { 1.0 } / (1.0 + cover / (0.15 * force + 100.0)) / (60.0 + mc.dist(s.pos))
        };
        let cands: Vec<(f32, u32, V2)> = b.memory.iter().filter(|(_, s)| s.structure && b.zone_at(s.pos) == zi).map(|(id, s)| (score(*id, s), *id, s.pos)).collect();
        let best = cands.iter().copied().max_by(|x, y| x.0.total_cmp(&y.0).then(y.1.cmp(&x.1)));
        // The one picked stays while it is not far worse than the best (no swinging).
        let kept = cands.iter().copied().find(|c| (zi, c.1) == b.soft).filter(|c| best.map_or(true, |x| c.0 >= 0.7 * x.0));
        match kept.or(best) {
            Some(c) => {
                b.soft = (zi, c.1);
                c.2
            }
            None => b.zones[zi].enemy_pos,
        }
    };
    // The enemy units the body is up against: in sight or on radar within the reach of
    // most of its guns (not of the one heavy battery with it), and enough of them to
    // matter: a lone scout does not stop the march, the guns take it on the way.
    let mut ranges: Vec<f32> = body.iter().map(|m| b.info[m.def as usize].range).collect();
    ranges.sort_by(|x, y| x.total_cmp(y));
    let reach = ranges.get(ranges.len() * 3 / 4).copied().unwrap_or(40.0).clamp(30.0, 90.0);
    let foes: Vec<(u32, Seen)> = b.memory.iter().filter(|(_, s)| s.known && !s.air && !s.structure && b.info[s.def as usize].threat > 0.0 && s.pos.dist(mc) < reach + 15.0).map(|(id, s)| (*id, *s)).collect();
    let foe_force: f32 = foes.iter().map(|(_, s)| b.info[s.def as usize].threat).sum();
    let fighting = foe_force >= 0.1 * force || foes.iter().any(|(_, s)| s.pos.dist(mc) < 45.0);
    let foes = if fighting && !off("crescent") { foes } else { vec![] };
    let r = 14.0 + (body.len() as f32).sqrt() * 2.5;
    // (With every unit busy firing, the whole body counts: an empty count used to read
    // as "arrived", and the step ran ahead to the target while the body stood far behind.)
    // (The battery keeps back on purpose: it does not hold the bounds up.)
    let ranks: Vec<&Mine> = marching.iter().filter(|m| !gun(m)).copied().collect();
    let pace: &[&Mine] = if !ranks.is_empty() { &ranks } else if marching.is_empty() { &body } else { &marching };
    let at_step = pace.iter().filter(|m| m.pos.dist(b.step) < r).count() as f32 >= 0.6 * pace.len() as f32;
    let left = b.step.dist(dest);
    // Siege: when the next bound would take the body into the reach of turrets worth
    // having a battery for, it stops short of it, out of their reach, and the battery
    // shells them (concentrated, below); it goes in once they are down, or after two
    // minutes in which none fell (four in all), or when the battery is gone.
    let walk = |from: V2, len: f32| if off("walk") { free_at(from + (dest - from).norm() * from.dist(dest).min(len)) } else { at_len(from, &path_round(map, &cx.nav.occ, from, dest, &rings), len) };
    let mut hold = false;
    if !off("siege") && battery.len() >= if b.plan == Plan::Siege { 1 } else { 2 } && foes.is_empty() && left > 3.0 && !off("bounds") {
        let probe = walk(b.step, BOUND);
        let w = wall_at(probe).max(wall_at(b.step));
        if w >= 0.03 * force + 60.0 {
            let sg = &mut b.siege;
            let fresh = sg.zone != zi || tick > sg.last + 600;
            if fresh {
                *sg = Siege { zone: zi, since: tick, eased: tick, wall: w, last: tick, stormed: false };
            } else {
                if w < sg.wall - 1.0 {
                    sg.eased = tick;
                }
                sg.wall = w;
                sg.last = tick;
                if tick > sg.eased + 1200 || tick > sg.since + 2400 {
                    sg.stormed = true;
                }
            }
            b.sieges += fresh as u32;
            if !b.siege.stormed {
                hold = true;
                // Waiting for the guns is no stalemate.
                b.best.1 = tick;
                if wall_at(b.step) > 0.0 {
                    // Out of their reach again, back from the nearest of them.
                    let near = walls.iter().filter(|w| w.0.dist(b.step) < w.1).min_by(|x, y| x.0.dist(b.step).total_cmp(&y.0.dist(b.step)).then(x.3.cmp(&y.3))).copied();
                    if let Some(w0) = near {
                        let away = if (mc - w0.0).len2() > 1.0 { (mc - w0.0).norm() } else { b.fwd * -1.0 };
                        b.step = free_at(w0.0 + away * (w0.1 + 6.0));
                        b.step_tick = tick;
                    }
                } else if at_step {
                    // As far as it can go without coming into reach.
                    for f in [0.75, 0.5, 0.25] {
                        let q = walk(b.step, BOUND * f);
                        if wall_at(q) <= 0.0 {
                            b.step = q;
                            b.step_tick = tick;
                            break;
                        }
                    }
                }
            }
        }
    }
    if hold {
        b.note += &format!(" siege {:.0} for {}s", b.siege.wall, (tick - b.siege.since) / 10);
    }
    // Crossing by air ferry: the body gathers on the far bank, however long that takes.
    if let Some(f) = b.ferry.as_ref().filter(|f| f.zone == zi) {
        b.step = f.gather;
        b.step_tick = tick;
        b.best.1 = tick;
        hold = true;
        b.note += &format!(" ferry {}", f.riders.len());
    }
    if off("bounds") {
        b.step = dest;
    } else if !hold && foes.is_empty() && left > 3.0 && (at_step || tick > b.step_tick + 300) {
        // After a timeout (someone stuck) the next bound starts from where the body is,
        // so the step never runs away from it.
        let from = if at_step { b.step } else { mc };
        // Along the way units can walk: a straight bound across a river or round a
        // cliff put the step on the far side, the body took the long way round, the
        // timeout re-based the step from wherever it then stood, and the army swung
        // to and fro for ten minutes (seen on a river map, Zones against Zones).
        // Round the turrets' reach where there is a way round (`path_round`).
        b.step = walk(from, BOUND);
        b.step_tick = tick;
    }
    b.note += &format!(" to target {:.0} step {:.0} at step {} foes {} pushes {}", mc.dist(b.zones[zi].pos), mc.dist(b.step), at_step, foes.len(), b.pushes);
    let push = b.pushes > 0 && tick < b.best.1 + 200;
    if std::env::var("LR_AIDEBUG").ok().map(|v| v.parse::<u8>().unwrap_or(0)) == Some(me) && tick % 300 < 10 {
        let mut h = String::new();
        for m in body.iter() {
            let o = match m.order { Some(Order::Move(_)) => "M", Some(Order::AttackMove(_)) => "A", Some(Order::Attack(_)) => "T", Some(Order::Load(_)) => "L", None => "-", _ => "?" };
            h += &format!(" {}:{:.0}/{:.0}{}{}", defs.get(m.def).id, m.pos.dist(b.step), m.pos.dist(mc), o, if busy(m) { "*" } else { "" });
        }
        eprintln!("t={} step->dest {:.0} step {:.0},{:.0} dest {:.0},{:.0} mc {:.0},{:.0} zi {} path {:?} body:{}", tick / 10, b.step.dist(dest), b.step.x, b.step.y, dest.x, dest.y, mc.x, mc.y, zi, path, h);
    }
    if foes.is_empty() {
        // On the march: eyes in front (binoculars see further than the guns reach),
        // then the short guns, the long ones behind them.
        let ahead = if (dest - b.step).len2() > 1.0 { (dest - b.step).norm() } else { b.fwd };
        let across = ahead.perp();
        let eyes = |m: &Mine| b.info[m.def as usize].eyes >= b.info[m.def as usize].range * 1.3 + 30.0;
        let mut rows: Vec<&Mine> = body.iter().filter(|m| !eyes(m) && !gun(m)).copied().collect();
        rows.sort_by(|x, y| (b.info[x.def as usize].range, x.id).partial_cmp(&(b.info[y.def as usize].range, y.id)).unwrap());
        let cols = (rows.len() as f32).sqrt().ceil().max(1.0) as usize * 2;
        // Waiting on the far bank for the air ferry (minutes, with loads landing among them):
        // open order, or the gather point becomes the very crowd the ferry went round.
        let (sx, sy) = if b.ferry.as_ref().is_some_and(|f| f.zone == zi) { (6.0, 6.0) } else { (3.0, 4.0) };
        for (k, m) in rows.iter().enumerate() {
            let (c, r) = ((k % cols) as f32 - (cols.min(rows.len()) as f32 - 1.0) * 0.5, (k / cols) as f32);
            let at = map.clamp(b.step + across * (c * sx) - ahead * (r * sy));
            let at = if sx > 3.0 { free_at(at) } else { at };
            go(orders, m, if push && b.info[m.def as usize].role == Role::Tank && !b.info[m.def as usize].infantry { Order::Move(at) } else { Order::AttackMove(at) });
        }
        let scouts: Vec<&Mine> = body.iter().filter(|m| eyes(m) && !gun(m)).copied().collect();
        for (k, m) in scouts.iter().enumerate() {
            let c = k as f32 - (scouts.len() as f32 - 1.0) * 0.5;
            go(orders, m, Order::AttackMove(free_at(b.step + ahead * 16.0 + across * (c * 8.0))));
        }
        // Wrecks of units on the road (blasts shove them aside) are shelled by the artillery and mortars that reach
        // them from where it stands, a few per spot, but only while no enemy is about (a fight comes first), while scavengers are on their way.
        // Tanks join in (their blasts shove wrecks too) where the guns are not enough.
        if b.choke.clogged && tick > b.choke.since + 60 {
            for (spot, _) in b.choke.spots.iter().filter(|s| s.1 && enemy_near(s.0, 90.0) <= 0.0).take(3) {
                let mut guns: Vec<&Mine> = body.iter().filter(|m| {
                    let i = &b.info[m.def as usize];
                    let d = m.pos.dist(*spot);
                    i.threat > 0.0 && !i.infantry && d < i.range * 0.9 && d > 14.0 && (i.indirect || i.role == Role::Tank)
                }).copied().collect();
                guns.sort_by(|x, y| (!b.info[x.def as usize].indirect, x.pos.dist(*spot), x.id).partial_cmp(&(!b.info[y.def as usize].indirect, y.pos.dist(*spot), y.id)).unwrap());
                guns.truncate(6);
                for m in guns {
                    go(orders, m, Order::AttackGround { pos: *spot, radius: 2.0 });
                }
            }
        }
    } else {
        crescent(b, w, orders, &body, &foes, centre);
    }
    // The battery: every gun fires on the target that matters most for its worth and
    // how fast they kill it (turrets in the way first, then enemy guns, then what
    // reaches the body), as many on it as kill it in ten seconds, all of them if they
    // do not; each from a spot at its own long range, out of the reach of other turrets
    // and enemy units where there is one. Guns with nothing to do keep behind the body.
    if !battery.is_empty() {
        bat_ids = battery_fire(b, w, orders, then, &battery, &foes, &walls, dest, mc);
    }
    let threat = |m: &Mine| threat_of(&b.info, m);
    // Reinforcements: gather, set out as a group, merge on arrival.
    for m in joiners.iter() {
        if m.pos.dist(centre) < 40.0 {
            b.body.push(m.id);
            b.atk_force += (b.atk_force > 0.0) as u8 as f32 * threat(m);
        } else {
            go(orders, m, Order::AttackMove(centre));
        }
    }
    b.joiners.retain(|id| !b.body.contains(id));
    let ready: Vec<&&Mine> = reserve.iter().filter(|m| m.pos.dist(rally) < 40.0).collect();
    let ready_force: f32 = ready.iter().map(|m| threat(m)).sum();
    if ready_force >= ((force * 0.25).max(min_force * 0.5) * (1.0 - 0.5 * press)).min(3000.0) {
        b.joiners.extend(ready.iter().map(|m| m.id));
    }
    for m in reserve.iter() {
        // Set down by a carrier next to the body, or caught up with it: part of it now.
        if m.pos.dist(centre) < 30.0 {
            b.body.push(m.id);
            b.atk_force += (b.atk_force > 0.0) as u8 as f32 * threat(m);
        } else if m.pos.dist(rally) > 80.0 && m.pos.dist(centre) < m.pos.dist(rally) {
            // Out in the field, nearer the body than home (let go for a moment by home
            // defence or a shelter, or left behind): it catches up instead of walking
            // all the way back to the rally point and out again (5-30 units at a time
            // used to stream back from the front during every attack).
            b.joiners.push(m.id);
            go(orders, m, Order::AttackMove(centre));
        } else {
            go(orders, m, to_rally(m));
        }
    }
    bat_ids
}

/// In the fight: a crescent round the enemy, the wings on its flanks, focus fire of the direct-fire guns.
fn crescent<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, body: &[&'a Mine], foes: &[(u32, Seen)], centre: V2) {
    let cx = w.cx;
    let (defs, census) = (cx.defs, cx.census);
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let gun = |m: &Mine| battery_gun(&b.info, m);
    // In the fight: a crescent round the enemy, every gun at its own range, the
    // wings on the enemy's flanks (side armour is thinner than the front), and the
    // direct-fire guns that reach concentrate on one target at a time.
    let (mut fc, mut w) = (v2(0.0, 0.0), 0.0f32);
    for (_, s) in foes.iter() {
        let t = b.info[s.def as usize].threat.max(10.0);
        fc = fc + s.pos * t;
        w += t;
    }
    let fc = fc * (1.0 / w.max(1.0));
    let to_us = if (centre - fc).len2() > 1.0 { (centre - fc).norm() } else { b.fwd * -1.0 };
    let mut lineup: Vec<&Mine> = body.iter().filter(|m| !gun(m)).copied().collect();
    lineup.sort_by(|x, y| ((x.pos - fc).dot(to_us.perp()), x.id).partial_cmp(&((y.pos - fc).dot(to_us.perp()), y.id)).unwrap());
    let n = lineup.len();
    let span = (0.15 * n as f32).min(1.6);
    let (cs, sn) = (|a: f32| fm::cos(a), |a: f32| fm::sin(a));
    for (k, m) in lineup.iter().enumerate() {
        let inf = b.info[m.def as usize];
        let frac = if n > 1 { k as f32 / (n - 1) as f32 - 0.5 } else { 0.0 };
        let a = frac * span;
        let dir = v2(to_us.x * cs(a) - to_us.y * sn(a), to_us.x * sn(a) + to_us.y * cs(a));
        let slot = free_at(fc + dir * (inf.range * 0.8).clamp(10.0, 100.0));
        // Guns that fire on the move drive round to their place; set-up weapons
        // and infantry (which goes into cover) stop at the first target in reach.
        let flank = !inf.hold && !inf.infantry && inf.role == Role::Tank && m.pos.dist(slot) > 14.0 && m.pos.dist(fc) > inf.range * 0.5;
        let o = if flank { Order::Move(slot) } else { Order::AttackMove(slot) };
        // Slots drift with the enemy: an order to near the same place stands.
        let settled = matches!(m.order, Some(Order::AttackMove(q)) | Some(Order::Move(q)) if q.dist(slot) < if inf.infantry || inf.hold { 12.0 } else { 8.0 });
        if !settled {
            go(orders, m, o);
        }
    }
    // Focus fire, greedy: the target the guns in reach kill fastest for its worth,
    // only as many guns on it as kill it in a few seconds, then the next.
    let mut gunners: Vec<&Mine> = body.iter().filter(|m| {
        let inf = b.info[m.def as usize];
        !inf.infantry && !inf.hold && !inf.indirect && inf.dps > 0.0 && !matches!(orders.get(&m.id), Some(Order::Move(_)))
    }).copied().collect();
    let mut focused = 0;
    for _ in 0..if off("focus") { 0 } else { 3 } {
        let dmg = |m: &Mine, s: &Seen| {
            let inf = b.info[m.def as usize];
            let armor = defs.get(s.def).armor_id;
            inf.dps * inf.dtypes.iter().enumerate().map(|(t, sh)| sh * defs.armor_mult(t, armor)).sum::<f32>()
        };
        let in_reach = |m: &Mine, s: &Seen| s.pos.dist(m.pos) < b.info[m.def as usize].range * 0.92;
        let best = foes.iter().filter_map(|(id, s)| {
            let hp = census.get(*id).map_or(0.0, |c| c.hp);
            let fire: f32 = gunners.iter().filter(|m| in_reach(m, s)).map(|m| dmg(m, s)).sum();
            (hp > 0.0 && fire > 0.0).then(|| (b.info[s.def as usize].threat.max(20.0) * fire / hp, *id, *s, hp))
        }).max_by(|x, y| x.0.total_cmp(&y.0));
        let Some((_, id, s, hp)) = best else { break };
        let mut fire = 0.0;
        gunners.sort_by(|x, y| (x.pos.dist(s.pos), x.id).partial_cmp(&(y.pos.dist(s.pos), y.id)).unwrap());
        gunners.retain(|m| {
            if fire < hp * 0.35 && in_reach(m, &s) {
                fire += dmg(m, &s);
                focused += !same(m.order, Order::Attack(id)) as u32;
                if same(m.order, Order::Attack(id)) {
                    orders.remove(&m.id);
                } else {
                    orders.insert(m.id, Order::Attack(id));
                }
                false
            } else {
                true
            }
        });
    }
    b.acts[0] += focused;
}

/// The battery: every gun fires on the target that matters most for its worth and
/// how fast they kill it (turrets in the way first, then enemy guns, then what
/// reaches the body), as many on it as kill it in ten seconds, all of them if they
/// do not; each from a spot at its own long range, out of the reach of other turrets
/// and enemy units where there is one. Guns with nothing to do keep behind the body.
/// Returns the battery's guns.
#[allow(clippy::too_many_arguments)]
fn battery_fire<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, battery: &[&'a Mine], foes: &[(u32, Seen)], walls: &[(V2, f32, f32, u32)], dest: V2, mc: V2) -> Vec<u32> {
    let cx = w.cx;
    let census = cx.census;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let wall_at = |q: V2| walls.iter().filter(|w| w.0.dist(q) < w.1).map(|w| w.2).sum::<f32>();
    let ahead = if foes.is_empty() { if (dest - b.step).len2() > 1.0 { (dest - b.step).norm() } else { b.fwd } } else {
        let fc = foes.iter().fold(v2(0.0, 0.0), |a, (_, s)| a + s.pos) * (1.0 / foes.len() as f32);
        if (fc - mc).len2() > 1.0 { (fc - mc).norm() } else { b.fwd }
    };
    let probe = b.step + ahead * BOUND;
    let exposed = |q: V2| wall_at(q) + b.memory.values().filter(|s| s.known && !s.air && !s.structure && b.info[s.def as usize].threat > 0.0 && s.pos.dist(q) < b.info[s.def as usize].range + 8.0).map(|s| b.info[s.def as usize].threat).sum::<f32>();
    let reach_max = battery.iter().map(|g| b.info[g.def as usize].range).fold(0.0, f32::max);
    let mut targets: Vec<(f32, u32, Seen, f32)> = vec![];
    for (id, s) in b.memory.iter().filter(|(_, s)| !s.air && (s.known || s.structure)) {
        let inf = b.info[s.def as usize];
        if (!s.structure && inf.threat <= 0.0) || s.pos.dist(mc) > reach_max + 60.0 {
            continue;
        }
        let hp = census.get(*id).map_or(0.0, |c| c.hp);
        if hp <= 0.0 {
            continue;
        }
        let mut v = inf.threat.max(inf.mass * 0.3);
        if s.structure {
            v *= if inf.threat > 0.0 { 2.0 } else { 0.4 };
            // The turrets holding the march up count most.
            if inf.threat > 0.0 && (s.pos.dist(probe) < inf.range + 8.0 || s.pos.dist(b.step) < inf.range + 8.0) {
                v *= 2.0;
            }
        } else if inf.indirect {
            v *= 1.5;
        }
        if s.pos.dist(mc) < inf.range + 10.0 {
            v *= 1.5;
        }
        targets.push((v / hp.max(50.0), *id, *s, hp));
    }
    targets.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)));
    let mut guns: Vec<&Mine> = battery.to_vec();
    let mut lay = |g: &Mine, id: u32, t: &Seen, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>| {
        let gi = b.info[g.def as usize];
        let o = if t.known { Order::Attack(id) } else { Order::AttackGround { pos: t.pos, radius: 1.5 } };
        if g.pos.dist(t.pos) < gi.range * 0.93 && g.pos.dist(t.pos) > 10.0 {
            if same(g.order, o) {
                orders.remove(&g.id);
            } else {
                b.salvos += 1;
                orders.insert(g.id, o);
            }
            return;
        }
        // Into reach from the safest side near the one it comes from.
        let base = if (g.pos - t.pos).len2() > 1.0 { (g.pos - t.pos).norm() } else { ahead * -1.0 };
        let mut slot = (f32::MAX, t.pos);
        for (k, a) in [0.0f32, 0.35, -0.35, 0.7, -0.7].iter().enumerate() {
            let dir = v2(base.x * fm::cos(*a) - base.y * fm::sin(*a), base.x * fm::sin(*a) + base.y * fm::cos(*a));
            let q = free_at(t.pos + dir * gi.range * 0.88);
            let cost = exposed(q) + k as f32;
            if cost < slot.0 {
                slot = (cost, q);
            }
        }
        if !matches!(g.order, Some(Order::Move(q)) if q.dist(slot.1) < 10.0) {
            orders.insert(g.id, Order::Move(slot.1));
            then.push((g.id, o));
        } else {
            orders.remove(&g.id);
        }
    };
    let mut first: Option<(u32, Seen)> = None;
    for (_, id, t, hp) in targets.iter().take(4) {
        if guns.is_empty() {
            break;
        }
        let mut fire = 0.0;
        guns.sort_by(|x, y| (x.pos.dist(t.pos), x.id).partial_cmp(&(y.pos.dist(t.pos), y.id)).unwrap());
        let mut took = vec![];
        guns.retain(|g| {
            let gi = b.info[g.def as usize];
            if fire >= hp / 10.0 || g.pos.dist(t.pos) > gi.range + 60.0 {
                return true;
            }
            fire += gi.dps;
            took.push(*g);
            false
        });
        if !took.is_empty() {
            first.get_or_insert((*id, *t));
        }
        for g in took {
            lay(g, *id, t, orders, then);
        }
    }
    let across = ahead.perp();
    for (k, g) in guns.iter().enumerate() {
        match first {
            // Spare guns that reach it join the main target: fire is concentrated.
            Some((id, t)) if g.pos.dist(t.pos) < b.info[g.def as usize].range + 60.0 => lay(g, id, &t, orders, then),
            _ => {
                let back = (b.info[g.def as usize].range * 0.35).clamp(10.0, 60.0);
                let c = k as f32 - (guns.len() as f32 - 1.0) * 0.5;
                go(orders, g, Order::AttackMove(free_at(mc - ahead * back + across * (c * 4.0))));
            }
        }
    }
    battery.iter().map(|g| g.id).collect()
}


/// Units on another land mass (flown there): take what they can, else hold together
fn abroad_fight<'a>(b: &mut Brain, pf: &Profile, w: &War<'a>, orders: &mut BTreeMap<u32, Order>) {
    let cx = w.cx;
    let team = w.team;
    let abroad = &w.abroad;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let threat = |m: &Mine| threat_of(&b.info, m);
    if !abroad.is_empty() {
        let force: f32 = abroad.iter().map(|m| threat(m)).sum();
        let at = abroad.iter().fold(v2(0.0, 0.0), |a, m| a + m.pos) * (1.0 / abroad.len() as f32);
        let comp = b.zones[b.zone_at(at)].comp;
        let target = (0..b.zones.len()).filter(|&i| b.zones[i].comp == comp && b.worth(cx, team, &b.zones[i]) > 0.0 && force >= pf.attack * 0.8 * b.defence(&b.zones[i])).max_by(|&x, &y| {
            let s = |i: usize| b.worth(cx, team, &b.zones[i]) / (60.0 + at.dist(b.zones[i].pos));
            s(x).total_cmp(&s(y))
        });
        for m in abroad.iter() {
            go(orders, m, Order::AttackMove(target.map_or(free_at(at), |i| b.zones[i].enemy_pos)));
        }
    }
}


/// Scavengers revive the wrecks lying in our zones (the dearest first), reclaim debris
/// when there is nothing to revive, and wait at the rally zone otherwise
fn scavengers<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>) {
    let cx = w.cx;
    let (rally, p) = (w.rally, w.p);
    let live = &w.live;
    let home_comp = w.home_comp;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let role = |m: &Mine| b.info[m.def as usize].role;
    for m in live.iter().filter(|m| role(m) == Role::Scavenger && m.orders == 0) {
        let ok = |q: V2| b.zones[b.zone_at(q)].safe() && b.zones[b.zone_at(q)].comp == home_comp;
        // First the rubble that cuts the road to the enemy (nearest first; the list is renewed every 10 s).
        // (Behind our own army is good enough: that is where the road is choked.)
        let choked = b.choke.spots.iter().filter(|s| { let z = &b.zones[b.zone_at(s.0)]; z.safe() || z.danger() <= z.ally + 60.0 }).min_by(|x, y| x.0.dist(m.pos).total_cmp(&y.0.dist(m.pos))).filter(|_| b.choke.clogged);
        if let Some(s) = choked {
            orders.insert(m.id, Order::ReclaimArea { pos: s.0, radius: 7.0 });
            b.stats[0] += 1;
            continue;
        }
        let wreck = cx.wrecks.0.iter().filter(|w| crate::sim::revivable(w, cx.game.tick) && w.2 >= 40.0 && ok(w.1)).max_by(|x, y| (x.2 / (40.0 + x.1.dist(m.pos))).total_cmp(&(y.2 / (40.0 + y.1.dist(m.pos)))));
        let scrap = cx.wrecks.0.iter().filter(|w| w.2 >= 10.0 && w.1.dist(m.pos) < 80.0 && ok(w.1)).min_by(|x, y| x.1.dist(m.pos).total_cmp(&y.1.dist(m.pos)));
        match (wreck, scrap) {
            (Some(w), _) => {
                // What cannot come back (a plot built over) is taken apart afterwards.
                orders.insert(m.id, Order::ReviveArea { pos: w.1, radius: 18.0 });
                then.push((m.id, Order::ReclaimArea { pos: w.1, radius: 18.0 }));
                b.stats[0] += 1;
            }
            (None, Some(w)) if p.mass < p.max_mass * 0.8 => {
                orders.insert(m.id, Order::ReclaimArea { pos: w.1, radius: 12.0 });
            }
            _ => go(orders, m, Order::Move(rally)),
        }
    }
}

/// Air ferry: the attack's way runs over a bridge that is choked with rubble, crowded (the
/// armies of several players piling into one another on it: seen in 10-player games on rivers) or
/// a long way round; the transports fly a short loop over the water beside it, away from the
/// crowd, and the body's units on our side cross that way (`AirFerry`). The march holds its step
/// on the far bank meanwhile.
///
/// Returns the ferry's riders and those sent to it in this think.
fn air_ferry<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>) -> (Vec<u32>, Vec<u32>) {
    let cx = w.cx;
    let (defs, map, census) = (cx.defs, cx.map, cx.census);
    let (tick, rally, p) = (w.tick, w.rally, w.p);
    let (live, land, mine, aboard) = (&w.live, &w.land, w.mine, &w.aboard);
    let on_op = |id: u32| b.landing.as_ref().is_some_and(|l| l.carriers.contains(&id));
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let role = |m: &Mine| b.info[m.def as usize].role;
    let threat = |m: &Mine| threat_of(&b.info, m);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let riders = |id: u32| w.riders(id);
    let parked = |t: &Mine| w.parked(t);
    let busy = |m: &Mine| w.busy(m);
    let mut ferry_riders: Vec<u32> = vec![];
    let mut fresh_riders: Vec<u32> = vec![];
    if let Some(mut f) = b.ferry.take() {
        f.transports.retain(|id| census.get(*id).map_or(false, |c| c.hp > 0.0));
        f.riders.retain(|id| census.get(*id).map_or(false, |c| c.hp > 0.0) && (census.get(*id).map_or(false, |c| c.hosted) || mine.iter().any(|m| m.id == *id && matches!(m.order, Some(Order::Ferry { .. })))));
        let left = live.iter().filter(|m| f.riders.contains(&m.id) && !m.hosted).count() + census.list.iter().filter(|c| c.hosted && f.riders.contains(&c.id)).count();
        let over: f32 = land.iter().filter(|m| m.pos.dist(f.gather) < 40.0).map(|m| threat(m)).sum();
        let hot = enemy_near(f.drop, 45.0) > over * 1.5 + 100.0 || b.zones[b.zone_at(f.drop)].enemy_aa > 0.0 || aa_on_route(b, f.pick, f.drop) > 0.0;
        let end = f.transports.is_empty() || tick > f.until || b.phase != Phase::Attack(f.zone) || hot || (left == 0 && tick > f.until.saturating_sub(2700));
        if end {
            for id in &f.transports {
                if census.get(*id).map_or(false, |c| !c.hosted) && !aboard.contains_key(id) {
                    orders.insert(*id, Order::Move(rally));
                }
            }
            b.ferry_next = tick + if hot { 1200 } else { 300 };
        } else {
            b.ferry = Some(f);
        }
    }
    if let (true, Phase::Attack(zi), Some((bmid, bdir)), false) = (b.ferry.is_none(), b.phase, b.choke.bridge, off("airferry")) {
        let jam = census.list.iter().filter(|c| !c.structure && !c.air && !c.hosted && c.hp > 0.0 && c.pos.dist(bmid) < 40.0).count();
        // (Requested: any bridge on the way is worth flying over, crowded or not.)
        let why = b.choke.crossing || b.choke.clogged || b.choke.detour > 1.6 || jam >= 14;
        let behind = |q: V2| (q - bmid).dot(bdir) < -6.0;
        let crossers: Vec<&Mine> = main_ids_for_ferry(&b.body, &b.joiners, &land).into_iter().filter(|m| behind(m.pos) && defs.get(m.def).cargo > 0 && Some(m.def) != defs.factions[p.faction as usize].commander).collect();
        let near_force: f32 = crossers.iter().map(|m| threat(m)).sum();
        if why && tick >= b.ferry_next && b.choke.from.dist(b.step) < 60.0 && crossers.len() >= 3 && !b.body.is_empty() {
            let idle_air: Vec<&Mine> = live.iter().filter(|t| role(t) == Role::Transport && parked(t) && riders(t.id) == 0 && !on_op(t.id) && !orders.contains_key(&t.id)).copied().collect();
            if idle_air.is_empty() {
                b.ferry_want = tick;
                b.ferry_next = tick + 150;
            } else {
                b.ferry_next = tick + 150;
                let mc = crossers.iter().fold(v2(0.0, 0.0), |a, m| a + m.pos) * (1.0 / crossers.len() as f32);
                let to = b.choke.to;
                thread_local!(static FSCRATCH: std::cell::RefCell<PathScratch> = Default::default());
                let walk_len = |from: V2, q: V2| -> Option<f32> {
                    FSCRATCH.with(|sc| {
                        let way = find_path(&cx.nav.occ, map.dims(), from, q, WAY_LAND, &mut sc.borrow_mut());
                        let end = way.first().copied()?;
                        (end.dist(q) < 8.0).then(|| way.iter().rev().fold((from, 0.0), |(at, sum), w| (*w, sum + at.dist(*w))).1)
                    })
                };
                let mut site = None;
                for (_, a, q, wmid) in ferry_sites(map, &cx.nav.occ, census, bmid, bdir).into_iter().take(6) {
                    if enemy_near(q, 50.0) > near_force * 0.3 + 30.0 || b.zones[b.zone_at(q)].enemy_aa > 0.0 || b.zones[b.zone_at(a)].enemy_aa > 0.0 || aa_on_route(b, a, q) > 0.0 {
                        continue;
                    }
                    // Our bank by a short walk, and the far bank on the way to the target (not an island).
                    let ok_a = walk_len(mc, a).is_some_and(|l| l < mc.dist(a) * 1.5 + 30.0);
                    let ok_q = ok_a && walk_len(q, to).is_some_and(|l| l < q.dist(to) * 1.4 + 40.0 && l < b.choke.detour * b.choke.from.dist(to));
                    if ok_q {
                        site = Some((a, q, wmid));
                        break;
                    }
                }
                if let Some((a, q, wmid)) = site {
                    let gather = free_at(q + (to - q).norm() * 12.0);
                    let cap: i32 = idle_air.iter().take(4).map(|t| defs.get(t.def).transport.as_ref().map_or(0, |c| c.capacity as i32)).sum();
                    let ts: Vec<u32> = idle_air.iter().take(4).map(|t| t.id).collect();
                    for id in &ts {
                        orders.insert(*id, Order::Ferry { pos: a, pick: true });
                        then.push((*id, Order::Ferry { pos: q, pick: false }));
                    }
                    // As many as the transports move in a few trips, nearest the pick-up first; the rest walk.
                    let mut queue: Vec<&Mine> = crossers.iter().filter(|m| !busy(m) && m.pos.dist(a) < 200.0).copied().collect();
                    queue.sort_by(|x, y| (x.pos.dist(a), x.id).partial_cmp(&(y.pos.dist(a), y.id)).unwrap());
                    // (One load per transport waits at the pick-up at a time: a queue of dozens there was
                    // the very crowd the ferry is for. The rest wait spread out behind it, below.)
                    let mut room = cap;
                    let riders: Vec<u32> = queue.iter().filter(|m| {
                        let c = defs.get(m.def).cargo as i32;
                        room -= c;
                        room >= 0
                    }).map(|m| m.id).collect();
                    for id in &riders {
                        orders.insert(*id, Order::Ferry { pos: a, pick: true });
                        then.push((*id, Order::AttackMove(gather)));
                        fresh_riders.push(*id);
                    }
                    b.ferry = Some(AirFerry { zone: zi, pick: a, drop: q, gather, bridge: (bmid, bdir), mid: wmid, transports: ts, riders, until: tick + 3600 });
                    b.ferry_n += 1;
                    b.step = gather;
                    b.step_tick = tick;
                }
            }
        }
    }
    if let Some(mut f) = b.ferry.take() {
        // Units of the body that fell behind on our bank since (reinforcements, stragglers) join the queue.
        // (No longer queue than the transports clear in a few trips.)
        let cap: i32 = f.transports.iter().filter_map(|id| census.get(*id)).map(|c| defs.get(c.def).transport.as_ref().map_or(0, |t| t.capacity as i32)).sum();
        let queued: i32 = f.riders.iter().filter_map(|id| census.get(*id)).filter(|c| !c.hosted).map(|c| defs.get(c.def).cargo as i32).sum();
        let mut room = cap - queued;
        let late: Vec<u32> = main_ids_for_ferry(&b.body, &b.joiners, &land)
            .into_iter()
            .filter(|m| f.behind(m.pos) && defs.get(m.def).cargo > 0 && !f.riders.contains(&m.id) && !busy(m) && m.pos.dist(f.pick) < 150.0 && Some(m.def) != defs.factions[p.faction as usize].commander)
            .filter(|m| {
                room -= defs.get(m.def).cargo as i32;
                room >= 0
            })
            .map(|m| m.id)
            .collect();
        for id in late {
            orders.insert(id, Order::Ferry { pos: f.pick, pick: true });
            then.push((id, Order::AttackMove(f.gather)));
            fresh_riders.push(id);
            f.riders.push(id);
        }
        // Who is still to cross waits in open order a little way back from the pick-up.
        let dir = f.bridge.1;
        let stage = f.pick - dir * 28.0;
        let mut wait: Vec<&Mine> = main_ids_for_ferry(&b.body, &b.joiners, &land).into_iter().filter(|m| f.behind(m.pos) && !f.riders.contains(&m.id) && !fresh_riders.contains(&m.id) && !busy(m) && m.pos.dist(f.pick) < 200.0).collect();
        wait.sort_by(|x, y| (x.pos.dist(stage), x.id).partial_cmp(&(y.pos.dist(stage), y.id)).unwrap());
        // (Each on a free spot of its own: snapping blocked spots to the nearest free cell piled
        // forty tanks onto one.) Those without a spot keep their orders.
        let cols = ((wait.len() as f32).sqrt().ceil() as usize + 2).max(3);
        let mut spots: Vec<V2> = vec![];
        for k in 0..cols * cols * 3 {
            if spots.len() >= wait.len() {
                break;
            }
            let (c, r) = ((k % cols) as f32 - (cols as f32 - 1.0) * 0.5, (k / cols) as f32);
            let q = stage + dir.perp() * (c * 6.0) - dir * (r * 6.0);
            let (x, y) = map.cell_of(q);
            if map.inside(x, y) && cx.nav.occ[map.idx(x, y)] == 0 && map.blocked[map.idx(x, y)] == 0 {
                spots.push(q);
            }
        }
        for (m, q) in wait.iter().zip(spots) {
            go(orders, m, Order::AttackMove(q));
        }
        ferry_riders = f.riders.clone();
        b.ferry = Some(f);
    }
    (ferry_riders, fresh_riders)
}

/// Air transports (M27's and RNG's transport logic, reduced to three jobs): an engineer
/// to an island with free deposits, the army to an enemy it cannot walk to, raiders to a
/// far-away raid zone. Passengers walk to the transport, it sets them down and flies home.
///
/// Returns who was given a ride and the transports left without a job.
fn air_transports<'a>(b: &mut Brain, pf: &Profile, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>) -> (Vec<u32>, Vec<&'a Mine>) {
    let cx = w.cx;
    let (defs, map, census) = (cx.defs, cx.map, cx.census);
    let (team, tick, start, rally, p) = (w.team, w.tick, w.start, w.rally, w.p);
    let (live, land, mine) = (&w.live, &w.land, w.mine);
    let home_comp = w.home_comp;
    let on_op = |id: u32| b.landing.as_ref().is_some_and(|l| l.carriers.contains(&id));
    let free_at = |q: V2| w.free_at(q);
    let role = |m: &Mine| b.info[m.def as usize].role;
    let threat = |m: &Mine| threat_of(&b.info, m);
    let riders = |id: u32| w.riders(id);
    let parked = |t: &Mine| w.parked(t);
    let carriers: Vec<&Mine> = live.iter().filter(|m| role(m) == Role::Transport).copied().collect();
    let mut used: Vec<u32> = vec![];
    // Empty transports with no job of their own: they carry whoever has a long way to go (below).
    let mut spare_lift: Vec<&Mine> = vec![];
    for t in &carriers {
        let aboard = riders(t.id) > 0;
        if !parked(t) || on_op(t.id) || orders.contains_key(&t.id) {
            continue;
        }
        if aboard {
            // Something went wrong on the way: bring them home.
            orders.insert(t.id, Order::Unload { pos: rally, radius: 8.0, occupy: false });
            continue;
        }
        let cap = defs.get(t.def).transport.as_ref().map_or(0, |c| c.capacity as i32);
        let fits = |list: &[&Mine], used: &[u32]| -> Vec<u32> {
            let mut room = cap;
            let mut v = vec![];
            for m in list {
                let c = defs.get(m.def).cargo as i32;
                if c > 0 && c <= room && !used.contains(&m.id) && !defs.get(m.def).is_air() {
                    room -= c;
                    v.push(m.id);
                }
            }
            v
        };
        let quiet = |z: &Zone| z.enemy_aa < 100.0 && z.enemy_air <= 0.0;
        let mut job: Option<(Vec<u32>, V2)> = None;
        // 1. An engineer for a land mass with free deposits and none of ours there yet.
        let builders: Vec<&Mine> = mine.iter().filter(|m| defs.get(m.def).is_engineer() && !m.uc && !m.hosted).collect();
        let island = (0..b.zones.len()).find(|&i| {
            let z = &b.zones[i];
            let free = z.deposits.iter().any(|k| !census.list.iter().any(|c| c.structure && c.pos.dist(map.deposits[*k]) < 1.0));
            z.comp != 0 && z.comp != home_comp && free && z.safe() && quiet(z) && !builders.iter().any(|e| b.zones[b.zone_at(e.pos)].comp == z.comp) && !b.boarding.keys().any(|id| builders.iter().any(|e| e.id == *id))
        });
        let commander = defs.factions[p.faction as usize].commander;
        if let Some(zi) = island {
            let eng = builders.iter().filter(|e| Some(e.def) != commander && defs.get(e.def).cargo as i32 <= cap && defs.get(e.def).cargo > 0 && b.zones[b.zone_at(e.pos)].comp == home_comp && !used.contains(&e.id)).min_by(|x, y| x.pos.dist(t.pos).total_cmp(&y.pos.dist(t.pos)));
            if let Some(e) = eng {
                job = Some((vec![e.id], b.zones[zi].pos));
            }
        }
        // 2. The army to an enemy across the water, set down in the calmest zone next to it.
        if job.is_none() {
            let spare: Vec<&Mine> = land.iter().filter(|m| !b.body.contains(&m.id) && !b.joiners.contains(&m.id) && !b.raiders.contains(&m.id) && m.pos.dist(rally) < 60.0).copied().collect();
            let ready: f32 = spare.iter().map(|m| threat(m)).sum();
            let target = (0..b.zones.len()).filter(|&i| b.zones[i].comp != 0 && b.zones[i].comp != home_comp && b.worth(cx, team, &b.zones[i]) > 0.0).max_by(|&x, &y| {
                let s = |i: usize| b.worth(cx, team, &b.zones[i]) / (100.0 + b.zones[i].d_home) / (1.0 + b.zones[i].enemy_aa / 200.0);
                s(x).total_cmp(&s(y))
            });
            if let (Some(ti), true) = (target, ready >= pf.min_force * 0.5) {
                let c = b.zones[ti].comp;
                let drop = (0..b.zones.len()).filter(|&i| b.zones[i].comp == c && quiet(&b.zones[i]) && b.zones[i].pos.dist(b.zones[ti].pos) < 150.0).min_by(|&x, &y| {
                    let s = |i: usize| b.zones[i].danger() * 10.0 + b.zones[i].pos.dist(b.zones[ti].pos) - b.zones[i].ally * 5.0;
                    s(x).total_cmp(&s(y))
                });
                let who = fits(&spare, &used);
                if let (Some(di), false) = (drop, who.is_empty()) {
                    job = Some((who, b.zones[di].pos));
                }
            }
        }
        // 3. Raiders to a raid zone that is a long drive away.
        if job.is_none() {
            if let Some(zi) = b.raid_zone.filter(|&i| quiet(&b.zones[i]) && b.zones[i].danger() <= 0.0) {
                let far: Vec<&Mine> = land.iter().filter(|m| b.raiders.contains(&m.id) && m.pos.dist(b.zones[zi].pos) > 140.0 && m.pos.dist(t.pos) < 120.0).copied().collect();
                let who = fits(&far, &used);
                if who.len() >= 2 {
                    let z = b.zones[zi].pos;
                    job = Some((who, free_at(z + (start - z).norm() * 18.0)));
                }
            }
        }
        match job {
            Some((who, to)) => {
                orders.insert(t.id, Order::Load(who[0]));
                for id in who.iter().skip(1) {
                    then.push((t.id, Order::Load(*id)));
                }
                then.push((t.id, Order::Unload { pos: to, radius: 8.0, occupy: false }));
                then.push((t.id, Order::Move(rally)));
                b.stats[1] += 1;
                for id in who {
                    orders.insert(id, Order::Load(t.id));
                    b.boarding.insert(id, tick + 450);
                    used.push(id);
                }
            }
            None => spare_lift.push(t),
        }
    }
    (used, spare_lift)
}


/// Storming: infantry that fights at close quarters takes enemy-held buildings and trench
/// pieces near it when it clearly outnumbers who holds them (an Attack order on them becomes a
/// storm for such infantry, and once they are empty they walk in)
fn storming<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>) {
    let cx = w.cx;
    let (defs, census) = (cx.defs, cx.census);
    let team = w.team;
    let land = &w.land;
    let mut stormers: Vec<&Mine> = land.iter().filter(|m| b.info[m.def as usize].assault > 0.0 && !b.boarding.contains_key(&m.id) && !matches!(m.order, Some(Order::Load(_))) && !matches!(orders.get(&m.id), Some(Order::Load(_)))).copied().collect();
    let odds = defs.rules.garrison_defense.max(1.0) * 1.5;
    let mut storms = 0;
    if !stormers.is_empty() {
        // What each enemy strongpoint near our infantry holds: a building with riders, or a trench
        // piece with enemy infantry in it (attacking one of them storms the piece).
        let mut points: Vec<(u32, V2, f32)> = vec![];
        for (id, s) in b.memory.iter().filter(|(_, s)| s.structure && s.known && defs.get(s.def).is_garrison()) {
            let held: f32 = census.riders(*id).filter(|r| r.hp > 0.0 && hostile(team, r.team)).map(|r| defs.get(r.def).assault.max(1.0)).sum();
            if held > 0.0 {
                points.push((*id, s.pos, held));
            }
        }
        let trenches: Vec<&Cen> = census.list.iter().filter(|c| c.fieldwork && c.done && c.hp > 0.0 && defs.get(c.def).work().map_or(false, |w| w.1 > 0.0)).collect();
        for (id, s) in b.memory.iter().filter(|(_, s)| s.known && !s.structure && b.info[s.def as usize].infantry) {
            if let Some(t) = trenches.iter().find(|t| t.pos.dist(s.pos) < CELL * 0.75) {
                if !points.iter().any(|p| p.1.dist(t.pos) < 0.5) {
                    let held: f32 = b.memory.values().filter(|o| o.known && !o.structure && b.info[o.def as usize].infantry && o.pos.dist(t.pos) < CELL * 0.75).map(|o| b.info[o.def as usize].assault.max(1.0)).sum();
                    points.push((*id, t.pos, held));
                }
            }
        }
        for (id, at, held) in points {
            let near: Vec<&Mine> = stormers.iter().filter(|m| m.pos.dist(at) < 45.0).copied().collect();
            let ours: f32 = near.iter().map(|m| b.info[m.def as usize].assault).sum();
            if ours > held * odds {
                for m in &near {
                    storms += !same(m.order, Order::Attack(id)) as u32;
                    orders.insert(m.id, Order::Attack(id));
                }
                stormers.retain(|m| !near.iter().any(|n| n.id == m.id));
            }
        }
    }
    b.acts[1] += storms;
}


/// Infantry capture (lobby option): infantry near an enemy building no known armed enemy
/// guards walks up and takes it over (up to 4 men each, 6 on a turret, which shoots back;
/// factories excepted, and bunkers only once nobody holds them: those are stormed above)
fn capture<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>) {
    let cx = w.cx;
    let (defs, game) = (cx.defs, cx.game);
    let team = w.team;
    let land = &w.land;
    let riders = |id: u32| w.riders(id);
    if game.infantry_capture {
        let guard = defs.rules.infantry_capture_guard + 10.0;
        let mut takers: Vec<&Mine> = land.iter().filter(|m| b.info[m.def as usize].infantry && !b.boarding.contains_key(&m.id) && !matches!(m.order, Some(Order::Load(_)) | Some(Order::Capture(_))) && !orders.contains_key(&m.id)).copied().collect();
        for (id, s) in b.memory.iter().filter(|(id, s)| s.structure && s.known && s.hp > 0.0 && hostile(team, s.team) && seizable(defs.get(s.def)) && riders(**id) == 0) {
            if takers.is_empty() {
                break;
            }
            let guarded = b.memory.values().any(|o| o.known && !o.structure && o.team == s.team && defs.get(o.def).armed() && o.pos.dist(s.pos) < guard);
            if guarded || land.iter().any(|m| m.order == Some(Order::Capture(*id))) {
                continue;
            }
            let mut near: Vec<&Mine> = takers.iter().filter(|m| m.pos.dist(s.pos) < 40.0).copied().collect();
            near.sort_by(|x, y| x.pos.dist(s.pos).total_cmp(&y.pos.dist(s.pos)).then(x.id.cmp(&y.id)));
            near.truncate(if defs.get(s.def).armed() { 6 } else { 4 });
            if !near.is_empty() {
                b.ops[6] += 1;
            }
            for m in &near {
                orders.insert(m.id, Order::Capture(*id));
            }
            takers.retain(|m| !near.iter().any(|n| n.id == m.id));
        }
    }
}


/// Land carriers (APCs): infantry waiting at the rally point rides up to the attacking body
/// and is set down behind it; empty carriers wait at the rally point
fn carriers<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, centre: V2, spare_lift: &mut Vec<&'a Mine>) {
    let cx = w.cx;
    let defs = cx.defs;
    let (tick, rally) = (w.tick, w.rally);
    let (live, land) = (&w.live, &w.land);
    let attacking = w.attacking;
    let on_op = |id: u32| b.landing.as_ref().is_some_and(|l| l.carriers.contains(&id));
    let free_at = |q: V2| w.free_at(q);
    let role = |m: &Mine| b.info[m.def as usize].role;
    let riders = |id: u32| w.riders(id);
    let parked = |t: &Mine| w.parked(t);
    let fwd_drop = if attacking && !b.body.is_empty() { Some(free_at(centre + (rally - centre).norm() * 10.0)).filter(|q| q.dist(rally) > 70.0) } else { None };
    for t in live.iter().filter(|m| role(m) == Role::Carrier) {
        let aboard = riders(t.id) > 0;
        if !parked(t) || on_op(t.id) || orders.contains_key(&t.id) {
            continue;
        }
        if aboard {
            orders.insert(t.id, Order::Unload { pos: fwd_drop.unwrap_or(rally), radius: 6.0, occupy: false });
            then.push((t.id, Order::Move(rally)));
            continue;
        }
        let cap = b.info[t.def as usize].carry as i32;
        let mut who: Vec<u32> = vec![];
        if let (Some(_), true) = (fwd_drop, t.pos.dist(rally) < 30.0) {
            let mut room = cap;
            let mut walkers: Vec<&Mine> = land.iter().filter(|m| b.info[m.def as usize].infantry && m.pos.dist(rally) < 40.0 && !b.body.contains(&m.id) && !b.boarding.contains_key(&m.id) && !matches!(orders.get(&m.id), Some(Order::Load(_))) && !matches!(m.order, Some(Order::Load(_)))).copied().collect();
            walkers.sort_by(|x, y| (x.pos.dist(t.pos), x.id).partial_cmp(&(y.pos.dist(t.pos), y.id)).unwrap());
            for m in walkers {
                let c = defs.get(m.def).cargo as i32;
                if c > 0 && c <= room {
                    room -= c;
                    who.push(m.id);
                }
            }
        }
        if who.len() >= 2 {
            orders.insert(t.id, Order::Load(who[0]));
            for id in who.iter().skip(1) {
                then.push((t.id, Order::Load(*id)));
            }
            then.push((t.id, Order::Unload { pos: fwd_drop.unwrap(), radius: 6.0, occupy: false }));
            then.push((t.id, Order::Move(rally)));
            b.acts[3] += 1;
            for id in who {
                orders.insert(id, Order::Load(t.id));
                b.boarding.insert(id, tick + 450);
            }
        } else {
            spare_lift.push(t);
        }
    }
}


/// Lifts: a transport with nothing else to do picks up a group of our units on a long walk
/// (new units on their way from the factories to the rally point, reinforcements following the
/// attack, defenders, raiders), sets them down short of where they are going and comes back;
/// they then carry on with their own order. Air transports keep away from known anti-air.
/// With nobody on a long walk, a transport assists a land factory whose rally point is far: it
/// carries what comes out there (`systems::factory_lifts`), one transport per factory.
fn lifts<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, spare_lift: Vec<&'a Mine>, used: &[u32]) {
    let cx = w.cx;
    let (defs, census) = (cx.defs, cx.census);
    let (tick, rally) = (w.tick, w.rally);
    let (live, land, land_facs) = (&w.live, &w.land, &w.land_facs);
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let free_at = |q: V2| w.free_at(q);
    let threat = |m: &Mine| threat_of(&b.info, m);
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let party_ids = b.party.clone();
    let mut lifted: Vec<u32> = vec![];
    let mut assisted: Vec<(u32, V2)> = live.iter().filter_map(|t| if let Some(Order::Assist(f)) = t.order { census.get(f).filter(|c| defs.get(c.def).is_factory()).map(|c| (c.id, c.pos)) } else { None }).collect();
    for t in spare_lift {
        let td = defs.get(t.def);
        let air = td.is_air();
        let cap = td.transport.as_ref().map_or(0, |c| c.capacity as i32);
        let far = if air { 110.0 } else { 80.0 };
        if t.orders == 1 && matches!(t.order, Some(Order::Assist(f)) if assisted.iter().any(|a| a.0 == f)) {
            continue;
        }
        // Walkers this transport can take, with where they are headed.
        let mut cands: Vec<(&Mine, V2, Order)> = land
            .iter()
            .filter(|m| fits(td, defs.get(m.def)) && !b.body.contains(&m.id) && !b.boarding.contains_key(&m.id) && !party_ids.contains(&m.id) && !lifted.contains(&m.id) && !used.contains(&m.id) && !assisted.iter().any(|a| a.1.dist(m.pos) < 35.0))
            .filter_map(|m| {
                let o = orders.get(&m.id).copied().or(m.order)?;
                let q = match o {
                    Order::Move(q) | Order::AttackMove(q) => q,
                    _ => return None,
                };
                (m.pos.dist(q) > far && t.pos.dist(m.pos) < 200.0).then_some((*m, q, o))
            })
            .collect();
        cands.sort_by(|x, y| (x.0.pos.dist(t.pos), x.0.id).partial_cmp(&(y.0.pos.dist(t.pos), y.0.id)).unwrap());
        let Some(&(first, goal, _)) = cands.first() else {
            let fac = land_facs
                .iter()
                .filter(|f| !assisted.iter().any(|a| a.0 == f.id) && !off("rally"))
                .filter(|f| f.rally.is_some_and(|r| r.dist(f.pos) > far && (!air || aa_on_route(b, f.pos, r) <= 0.0)))
                .filter(|f| defs.get(f.def).builds.iter().any(|x| fits(td, defs.get(*x))))
                .min_by(|x, y| (x.pos.dist(t.pos), x.id).partial_cmp(&(y.pos.dist(t.pos), y.id)).unwrap());
            match fac {
                Some(f) => {
                    orders.insert(t.id, Order::Assist(f.id));
                    assisted.push((f.id, f.pos));
                }
                None => go(orders, t, Order::Move(rally)),
            }
            continue;
        };
        // Set down a little short of the goal, on the side they come from.
        // (Air: well short of a goal near the enemy, where the march or the fight is: transports
        // flown up to the front were shot down with everyone aboard.)
        let mut drop = free_at(goal + (first.pos - goal).norm() * if air { 18.0 } else { 12.0 });
        if air && enemy_near(drop, 70.0) > 0.0 {
            drop = free_at(goal + (first.pos - goal).norm() * (goal.dist(first.pos) * 0.5).min(60.0));
        }
        let risky = if air {
            b.zones[b.zone_at(drop)].enemy_aa > 0.0 || b.zones[b.zone_at(drop)].enemy_air > 0.0 || enemy_near(drop, 70.0) > 0.0 || aa_on_route(b, first.pos, drop) > 0.0 || aa_on_route(b, t.pos, first.pos) > 0.0 || drop.dist(first.pos) < far * 0.6
        } else {
            enemy_near(drop, 35.0) > cands.iter().map(|c| threat(c.0)).sum::<f32>() * 0.5
        };
        if risky {
            go(orders, t, Order::Move(rally));
            continue;
        }
        let mut room = cap;
        let mut who: Vec<(u32, Order)> = vec![];
        for (m, q, o) in &cands {
            let c = defs.get(m.def).cargo as i32;
            if c <= room && q.dist(goal) < 30.0 && m.pos.dist(first.pos) < 60.0 {
                room -= c;
                who.push((m.id, *o));
            }
        }
        // Full loads only (three quarters at least): a trip for one tank was a transport risked for little.
        if cap - room < 2.max(cap * 3 / 4) {
            go(orders, t, Order::Move(rally));
            continue;
        }
        orders.insert(t.id, Order::Load(who[0].0));
        for (id, _) in who.iter().skip(1) {
            then.push((t.id, Order::Load(*id)));
        }
        then.push((t.id, Order::Unload { pos: drop, radius: 6.0, occupy: false }));
        then.push((t.id, Order::Move(rally)));
        b.acts[3] += 1;
        for (id, o) in who {
            orders.insert(id, Order::Load(t.id));
            then.push((id, o));
            b.boarding.insert(id, tick + 900);
            lifted.push(id);
        }
    }
}


/// Commander snipes: every long gun already in reach of the known enemy commander (not
/// part of the battery, a task force or boarding) fires on it on its own.
fn snipes<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, commander_seen: Option<(u32, Seen)>, bat_ids: &[u32]) {
    let live = &w.live;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let role = |m: &Mine| b.info[m.def as usize].role;
    if let Some((cid, cs)) = commander_seen {
        let snipers: Vec<&Mine> = live.iter().filter(|m| role(m) == Role::Arty && b.info[m.def as usize].range >= 150.0 && !bat_ids.contains(&m.id) && !in_task(b, m.id) && !b.boarding.contains_key(&m.id)).copied().collect();
        // (Counted once per update with a new order: each gun's order comes again whenever the
        // commander drops out of view and back.)
        let mut fresh = false;
        for m in snipers {
            if m.pos.dist(cs.pos) < b.info[m.def as usize].range * 0.95 {
                let o = Order::Attack(cid);
                fresh |= !same(m.order, o);
                go(orders, m, o);
            }
        }
        b.snipes += fresh as u32;
    }
}


/// Micro for everything on the ground that fights
fn micro<'a>(b: &mut Brain, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, centre: V2, bat_ids: &[u32]) {
    let cx = w.cx;
    let map = cx.map;
    let land = &w.land;
    for m in land.iter() {
        let inf = b.info[m.def as usize];
        if inf.range <= 0.0 || matches!(m.order, Some(Order::Load(_))) || matches!(orders.get(&m.id), Some(Order::Load(_))) {
            continue;
        }
        // Kiting (M27, M28's skirmishers): the longer gun keeps the shorter one at a distance.
        let mut close: Option<(f32, &Seen)> = None;
        let mut target_known = false;
        for s in b.memory.values().filter(|s| s.known && !s.air) {
            let d = s.pos.dist(m.pos);
            target_known |= d < inf.range;
            if !s.structure && b.info[s.def as usize].threat > 0.0 && d < inf.range && close.map_or(true, |c| d < c.0) {
                close = Some((d, s));
            }
        }
        if let Some((d, s)) = close {
            let reach = b.info[s.def as usize].range;
            if inf.range >= 40.0 && reach + 8.0 < inf.range && d < reach + 8.0 {
                let back = map.clamp(m.pos + (m.pos - s.pos).norm() * 14.0);
                let resume = orders.get(&m.id).copied().or(m.order).filter(|o| matches!(o, Order::AttackMove(_))).unwrap_or(Order::AttackMove(m.pos));
                orders.insert(m.id, Order::Move(back));
                then.push((m.id, resume));
                continue;
            }
        }
        // Long guns shell buildings the team remembers but no longer sees (a player's ground
        // fire at ghosts), as long as nothing visible is in reach.
        if inf.role == Role::Arty && inf.indirect && m.pos.dist(centre) < 60.0 && !b.raiders.contains(&m.id) && !bat_ids.contains(&m.id) {
            let ghost = |q: V2| b.memory.values().any(|s| s.structure && !s.known && s.pos.dist(q) < 1.0);
            let shelling = matches!(m.order, Some(Order::AttackGround { pos, .. }) if ghost(pos) && pos.dist(m.pos) < inf.range);
            let marching = matches!(orders.get(&m.id), Some(Order::AttackMove(q)) | Some(Order::Move(q)) if q.dist(m.pos) > 25.0);
            if target_known || marching || matches!(b.phase, Phase::Retreat(_)) {
                continue;
            }
            if shelling {
                orders.remove(&m.id);
            } else if let Some(s) = b.memory.values().filter(|s| s.structure && !s.known && s.pos.dist(m.pos) < inf.range * 0.95 && s.pos.dist(m.pos) > 12.0).min_by(|x, y| x.pos.dist(m.pos).total_cmp(&y.pos.dist(m.pos))) {
                orders.insert(m.id, Order::AttackGround { pos: s.pos, radius: 1.5 });
            }
        }
    }
}


/// Aircraft: fighters go where enemy aircraft were seen, strike aircraft hit the richest
/// zone with the least anti-air in groups and come home (M27's air overseer, much reduced)
fn aircraft<'a>(b: &mut Brain, pf: &Profile, w: &War<'a>, orders: &mut BTreeMap<u32, Order>, then: &mut Vec<(u32, Order)>, commander_seen: Option<(u32, Seen)>, centre: V2) {
    let cx = w.cx;
    let (defs, census) = (cx.defs, cx.census);
    let (tick, rally) = (w.tick, w.rally);
    let live = &w.live;
    let go = |orders: &mut BTreeMap<u32, Order>, m: &Mine, o: Order| w.go(orders, m, o);
    let role = |m: &Mine| b.info[m.def as usize].role;
    let enemy_near = |q: V2, r: f32| enemy_near_of(&b.memory, &b.info, q, r);
    let fighters: Vec<&Mine> = live.iter().filter(|m| role(m) == Role::Fighter).copied().collect();
    let air_zone = (0..b.zones.len()).filter(|&i| b.zones[i].enemy_air > 0.0 && b.zones[i].enemy_aa < 400.0).min_by(|&x, &y| b.zones[x].d_home.total_cmp(&b.zones[y].d_home));
    for m in &fighters {
        match air_zone {
            Some(zi) => go(orders, m, Order::AttackMove(b.zones[zi].enemy_pos)),
            None if m.orders == 0 && m.pos.dist(rally) > 60.0 => go(orders, m, Order::Move(rally)),
            None => {}
        }
    }
    // Suicide drones: each known enemy vehicle near our army or our zones gets as many as it takes
    // to kill it, the dearest first; drones that have a target keep it.
    let mut drones: Vec<&Mine> = live.iter().filter(|m| role(m) == Role::Bomber && b.info[m.def as usize].suicide && m.orders == 0).copied().collect();
    if !drones.is_empty() {
        let mut prey: Vec<(u32, Seen)> = b.memory.iter().filter(|(_, s)| s.known && !s.air && !s.structure && b.info[s.def as usize].threat > 0.0 && (s.pos.dist(centre) < 120.0 || b.zones[b.zone_at(s.pos)].own > 0.0) && b.zones[b.zone_at(s.pos)].enemy_aa < 150.0).map(|(id, s)| (*id, *s)).collect();
        prey.sort_by(|x, y| (b.info[y.1.def as usize].mass, x.0).partial_cmp(&(b.info[x.1.def as usize].mass, y.0)).unwrap());
        for (id, s) in prey {
            if drones.is_empty() {
                break;
            }
            let hp = census.get(id).map_or(0.0, |c| c.hp);
            let armor = defs.get(s.def).armor_id;
            let blow = |m: &Mine| defs.get(m.def).weapons.iter().filter(|w| w.suicide).map(|w| w.damage * defs.armor_mult(w.dtype, armor)).sum::<f32>().max(1.0);
            let mut dealt: f32 = live.iter().filter(|m| b.info[m.def as usize].suicide && m.order == Some(Order::Attack(id))).map(|m| blow(m)).sum();
            while dealt < hp && !drones.is_empty() {
                let k = (0..drones.len()).min_by(|&x, &y| drones[x].pos.dist(s.pos).total_cmp(&drones[y].pos.dist(s.pos))).unwrap();
                let m = drones.swap_remove(k);
                dealt += blow(m);
                orders.insert(m.id, Order::Attack(id));
            }
        }
        for m in drones.iter().filter(|m| m.pos.dist(rally) > 30.0) {
            go(orders, m, Order::Move(rally));
        }
    }
    let idle: Vec<&Mine> = live.iter().filter(|m| role(m) == Role::Bomber && m.orders == 0 && !b.info[m.def as usize].suicide).copied().collect();
    let strike: f32 = idle.iter().map(|m| b.info[m.def as usize].mass).sum();
    // Commander snipe by air: every idle bomber together, once their mass can beat the escort
    // and known anti-air around the known enemy commander, then home. Takes priority over the
    // general bomber run below.
    let mut sniped = false;
    if b.kill == 0 && tick >= b.snipe_next {
        if let Some((cid, cs)) = commander_seen {
            let aa = aa_on_route(b, rally, cs.pos) + b.zones[b.zone_at(cs.pos)].enemy_aa;
            if !idle.is_empty() && strike >= (2.5 - pf.harass) * aa + 250.0 {
                for m in &idle {
                    orders.insert(m.id, Order::Attack(cid));
                    then.push((m.id, Order::Move(rally)));
                }
                b.snipe_next = tick + 1200;
                b.snipes += 1;
                sniped = true;
            }
        }
    }
    if b.kill != 0 && b.memory.contains_key(&b.kill) {
        for m in live.iter().filter(|m| role(m) == Role::Bomber) {
            go(orders, m, Order::Attack(b.kill));
        }
    } else if sniped {
        // Already ordered above.
    } else if let (true, false) = (b.choke.clogged && tick > b.choke.since + 100 && !idle.is_empty(), b.choke.spots.iter().filter(|s| s.1 && b.zones[b.zone_at(s.0)].enemy_aa < strike * 0.8 + 100.0 && enemy_near(s.0, 90.0) <= 0.0).next().is_none()) {
        // Wrecks of units choking the road to the target are bombed out of the way (they can be shot to
        // pieces), a spot per bomber in turn, then home.
        let spots: Vec<V2> = b.choke.spots.iter().filter(|s| s.1 && b.zones[b.zone_at(s.0)].enemy_aa < strike * 0.8 + 100.0 && enemy_near(s.0, 90.0) <= 0.0).map(|s| s.0).take(3).collect();
        for (k, m) in idle.iter().enumerate() {
            orders.insert(m.id, Order::AttackGround { pos: spots[k % spots.len()], radius: 3.0 });
            then.push((m.id, Order::Move(rally)));
        }
    } else if idle.len() >= 3 || (idle.len() >= 1 && tick % 600 < 10) {
        let target = (0..b.zones.len()).filter(|&i| (b.zones[i].prize > 0.0 || b.zones[i].enemy > 0.0) && b.zones[i].enemy_aa < strike * 0.8 + 150.0).max_by(|&x, &y| {
            let s = |i: usize| (b.zones[i].prize + b.zones[i].enemy) / (1.0 + b.zones[i].enemy_aa / 100.0) / (100.0 + b.zones[i].d_home);
            s(x).total_cmp(&s(y))
        });
        if let Some(zi) = target {
            for m in &idle {
                orders.insert(m.id, Order::AttackMove(b.zones[zi].enemy_pos));
                then.push((m.id, Order::Move(rally)));
            }
        }
    }
}


/// The attacking body's units and the reinforcements following it, among `land`.
fn main_ids_for_ferry<'a>(body: &[u32], joiners: &[u32], land: &[&'a Mine]) -> Vec<&'a Mine> {
    land.iter().filter(|m| body.contains(&m.id) || joiners.contains(&m.id)).copied().collect()
}

/// Known enemy anti-air covering a straight flight from `a` to `q`.
fn aa_on_route(b: &Brain, a: V2, q: V2) -> f32 {
    let ab = q - a;
    b.memory
        .values()
        .filter(|s| !s.air && (s.known || s.structure) && b.info[s.def as usize].aa > 0.0)
        .filter(|s| {
            let t = ((s.pos - a).dot(ab) / ab.len2().max(1.0)).clamp(0.0, 1.0);
            (a + ab * t).dist(s.pos) < b.info[s.def as usize].range.max(60.0) + 10.0
        })
        .map(|s| b.info[s.def as usize].aa)
        .sum()
}
