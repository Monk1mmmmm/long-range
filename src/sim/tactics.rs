//! Tactical behaviour of ground units and ships nobody is steering.
//
// **Tactics** (`rules.tactics`, `Command::HoldGround` switches it off per unit): called from `think` for units without
// orders and, for kiting only, on attack-move / patrol. Any other order is obeyed to the letter. Small steps, not
// manoeuvres: a unit never goes further than `rules.tactics_leash` from where it stood (`Tactic::post`).
// Every known armed enemy on the ground is one of (`danger`):
// - outranged by our gun: **kite**, stay just outside its reach (`MARGIN`) and keep shooting;
// - nothing we carry hurts it (unarmed, anti-air, out of missiles): **give way**, get out of its reach. Riflemen do
//   not: they have cover (`systems::cover_spot`);
// - even or better than us: stand and fight, unless it shells us from beyond our range or we are badly hurt
//   (`WOUNDED`), and getting out of its reach takes no more than the leash.
// It starts only when such an enemy comes closer or the unit is under fire (`Hurt`), so a parked scout or a gun line
// does not shuffle about because of an enemy standing still. Weapons with a set-up (`hold`) get their shot off first
// when loaded and the enemy cannot reach the unit yet. Armoured units back off front to the enemy (`Tactic::covering`).
// Afterwards an idle unit stays where it ended up (requested; `CALM` quiet seconds later that is its new post); one on
// attack-move goes on after `CALM_PUSH`.
// `--combattest` "Tactics" (`LR_TEST=tactics`).

use super::*;
use crate::data::{UnitDef, WeaponDef, WeaponKind};
use std::f32::consts::TAU;

/// Decisions are made this often (ticks), staggered by unit id.
const EVERY: u32 = 5;
/// Distance kept beyond an enemy's reach.
const MARGIN: f32 = 4.0;
/// Once giving way: enemies this much further out than needed still count as near.
const BAND: f32 = 6.0;
/// An enemy closing in is met this many seconds of its way ahead.
const LEAD: f32 = 1.5;
/// Closing speed that counts as coming closer.
const CLOSING: f32 = 0.5;
/// An enemy that needs longer than this to destroy the unit alone is no danger (seconds).
const MENACE_SECS: f32 = 240.0;
/// A gun that needs longer than this to destroy the enemy alone is no answer to it (seconds).
const ANSWER_SECS: f32 = 180.0;
/// Below this share of its hit points an idle unit gives way to its equals too.
const WOUNDED: f32 = 0.35;
/// Quiet seconds before the place an idle unit ended up at becomes its post; before an attack-move goes on.
const CALM: f32 = 10.0;
const CALM_PUSH: f32 = 2.0;

/// What a unit giving way remembers (in `Mover`; default = it is not).
#[derive(Clone, Copy, Serialize, Deserialize, Debug, Default, PartialEq)]
pub struct Tactic {
    /// Where it stood when it began: it goes no further from there than the leash.
    pub post: Option<V2>,
    /// The spot it is going to now.
    pub to: Option<V2>,
    /// Backing off from an enemy it is fighting: front to the enemy.
    pub covering: bool,
    /// Seconds without danger.
    pub calm: f32,
}

/// The armed units and buildings that can hurt something on the ground, once per tick, in id order.
pub(super) fn armed(census: &Census, defs: &Defs) -> Vec<Cen> {
    let mut v: Vec<Cen> = census
        .list
        .iter()
        .filter(|c| c.done && c.hp > 0.0 && !c.air && !c.fieldwork && !c.mine && !c.covert && !c.decoy)
        // Infantry in a building shoots from it; riders of anything else do not.
        .filter(|c| !c.hosted || census.get(c.host).is_some_and(|h| h.structure))
        .filter(|c| defs.get(c.def).weapons.iter().any(|w| w.hits_land && w.kind != WeaponKind::Bomb))
        .copied()
        .collect();
    v.sort_by_key(|c| c.id);
    v
}

/// Seconds `w` needs to destroy `hp` hit points of armor class `armor`.
fn secs_to_kill(defs: &Defs, w: &WeaponDef, hp: f32, armor: usize) -> f32 {
    let dps = w.damage * w.salvo.max(1) as f32 * defs.armor_mult(w.dtype, armor) / w.reload.max(0.1);
    if dps > 0.0 {
        hp / dps
    } else {
        f32::MAX
    }
}

/// How far an enemy of type `foe` can seriously hurt a unit of type `me` (0 = it cannot).
fn reach(defs: &Defs, foe: &UnitDef, me: &UnitDef) -> f32 {
    foe.weapons.iter().filter(|w| w.hits_land && w.kind != WeaponKind::Bomb && secs_to_kill(defs, w, me.hp, me.armor_id) <= MENACE_SECS).map(|w| w.range + if w.suicide { w.radius } else { 0.0 }).fold(0.0, f32::max)
}

/// Range of the unit's longest gun that is an answer to an enemy of type `foe` (0 = none is).
fn answer(defs: &Defs, me: &UnitDef, ws: Option<&Weapons>, foe: &UnitDef) -> f32 {
    let Some(ws) = ws else { return 0.0 };
    me.weapons
        .iter()
        .zip(ws.list.iter())
        .filter(|(w, s)| w.hits_land && w.kind != WeaponKind::Bomb && !(w.snipe && foe.is_structure()) && s.ammo_left(w) != Some(0))
        .filter(|(w, _)| secs_to_kill(defs, w, foe.hp, foe.armor_id) <= ANSWER_SECS)
        .map(|(w, _)| w.range)
        .fold(0.0, f32::max)
}

/// An enemy to stay away from.
struct Danger {
    pos: V2,
    /// The distance to keep, and how far it can hurt us.
    keep: f32,
    reach: f32,
    /// Range of our gun against it (0 = none).
    gun: f32,
}

/// Should the unit keep its distance from `foe`, and how much of it? See the table on top.
fn danger(defs: &Defs, me: &Cen, df: &UnitDef, ws: Option<&Weapons>, foe: &Cen, push: bool, leash: f32) -> Option<Danger> {
    let fd = defs.get(foe.def);
    let d = foe.pos.dist(me.pos);
    // Cheap way out: far beyond anything it could do.
    if d > fd.max_range() + MARGIN + BAND + 20.0 {
        return None;
    }
    let r = reach(defs, fd, df);
    if r <= 0.0 {
        return None;
    }
    let closing = foe.vel.dot((me.pos - foe.pos).norm()).clamp(0.0, 12.0);
    let gun = answer(defs, df, ws, fd);
    let keep = r + MARGIN;
    let out = |keep: f32| Some(Danger { pos: foe.pos, keep, reach: r, gun });
    if gun * 0.95 >= keep {
        let mut far = gun * 0.95;
        // Not out of its own sight either, where it can see further than the enemy shoots and no radar has him:
        // it would lose its target and just stand there.
        if foe.radar & (1 << me.team) == 0 && df.vision * 0.95 > r {
            far = far.min(df.vision * 0.95);
        }
        return out((keep + closing * LEAD).min(far));
    }
    if push {
        return None;
    }
    if gun <= 0.0 {
        // Men with rifles take cover, they do not run from tanks.
        let rifles = df.is_infantry() && df.drone.is_none() && df.weapons.iter().any(|w| w.hits_land && w.ammo == 0);
        return if rifles { None } else { out(keep + closing * LEAD) };
    }
    let shelled = me.hurt && d > gun && d <= r;
    let wounded = !df.is_infantry() && me.hp < me.max_hp * WOUNDED;
    if (shelled || wounded) && keep - d <= leash {
        return out(keep);
    }
    None
}

/// One tick of tactics for a unit without orders (`push` false) or fighting on attack-move / patrol (`push`).
/// `None`: nothing to do, the usual behaviour applies. `Some(goal)`: go there, or stand (`Some(None)`).
/// `live`: a gun has a target and a line of fire to it.
#[allow(clippy::too_many_arguments)]
pub(super) fn step(defs: &Defs, foes: &[Cen], map: &MapData, nav: &Nav, tick: u32, me: &Cen, df: &UnitDef, m: &mut Mover, ws: Option<&Weapons>, push: bool, live: bool) -> Option<Option<V2>> {
    if df.is_air() || df.decoy || df.is_structure() || df.weapons.iter().any(|w| w.suicide) {
        return None;
    }
    // Attacking with nothing to shoot at from here: standing off would only stall the attack.
    if push && !live {
        m.tactic = Tactic::default();
        return None;
    }
    let pos = me.pos;
    let there = |m: &Mover| m.tactic.to.filter(|p| p.dist(pos) > 0.8);
    if (tick + me.id) % EVERY != 0 {
        return m.tactic.post.map(|_| there(m));
    }
    let leash = defs.rules.tactics_leash;
    let post = m.tactic.post;
    let left = leash - post.map_or(0.0, |p| p.dist(pos));
    let (mut near, mut start) = (false, false);
    let mut dangers: Vec<Danger> = vec![];
    for f in foes.iter().filter(|f| hostile(me.team, f.team) && f.known_to(me.team)) {
        let Some(d) = danger(defs, me, df, ws, f, push, left) else { continue };
        let dist = d.pos.dist(pos);
        near |= dist < d.keep + BAND;
        if dist < d.keep {
            start |= f.vel.dot((pos - f.pos).norm()) > CLOSING || (me.hurt && !push);
            dangers.push(d);
        }
    }
    if dangers.is_empty() || (post.is_none() && !start) {
        post?;
        if near {
            // Just out of its reach: stand and shoot.
            m.tactic.calm = 0.0;
            m.tactic.to = None;
            return Some(None);
        }
        m.tactic.calm += EVERY as f32 * DT;
        if m.tactic.calm >= if push { CALM_PUSH } else { CALM } {
            m.tactic = Tactic::default();
            if !push {
                // Infantry look for cover around here from now on.
                m.anchor = pos;
            }
            return None;
        }
        m.tactic.covering = false;
        m.tactic.to = None;
        return Some(None);
    }
    let home = post.unwrap_or(pos);
    m.tactic.post = Some(home);
    m.tactic.calm = 0.0;
    m.tactic.covering = df.is_armored() && dangers.iter().any(|d| d.gun > 0.0);
    // A weapon that has to be set up, loaded and on a target: fire before leaving while nobody can reach us yet.
    let ready = ws.is_some_and(|ws| df.weapons.iter().zip(ws.list.iter()).any(|(w, s)| w.hold > 0.0 && s.target != 0 && !s.blocked && s.cd <= 0.5));
    if ready && dangers.iter().all(|d| d.pos.dist(pos) > d.reach + 1.0) {
        m.tactic.to = None;
        return Some(None);
    }
    // How bad a spot is: how far inside the distances to keep, and out of our own range.
    let bad = |p: V2| -> f32 {
        let (mut worst, mut sum) = (0.0f32, 0.0f32);
        for d in &dangers {
            let l = p.dist(d.pos);
            let mut b = (d.keep - l).max(0.0);
            if d.gun > 0.0 {
                b += (l - d.gun * 0.95).max(0.0) * 0.5;
            }
            worst = worst.max(b);
            sum += b;
        }
        worst + sum * 0.1
    };
    let ok = |p: V2| p.dist(home) <= leash && map.clamp(p) == p && passable_for(nav.at(map, p), df.way()) && line_clear(&nav.occ, map.dims(), pos, p, df.way());
    let here = bad(pos);
    let mut best: Option<(f32, V2)> = None;
    let mut consider = |p: V2, bonus: f32| {
        if ok(p) {
            let s = bad(p) + p.dist(pos) * 0.05 - bonus;
            if best.map_or(true, |b| s < b.0) {
                best = Some((s, p));
            }
        }
    };
    // The spot picked last time first, so a unit does not dither between two.
    if let Some(p) = there(m) {
        consider(p, 1.0);
    }
    // Straight away from the nearest first, then ever more to the side: the less the hull turns, the steadier the gun.
    let nearest = dangers.iter().min_by(|a, b| a.pos.dist(pos).total_cmp(&b.pos.dist(pos))).map_or(pos, |d| d.pos);
    let turn_cost = if m.tactic.covering { 2.5 } else { 0.5 };
    let away = if nearest.dist(pos) > 0.1 { (pos - nearest).angle() } else { me.yaw };
    for r in [6.0f32, 12.0, 20.0] {
        for k in 0..16i32 {
            let side = if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 };
            let off = side as f32 / 16.0 * TAU;
            let dir = V2::from_angle(away + off);
            // No further than the leash goes that way.
            let rel = pos - home;
            let b = rel.dot(dir);
            let room = -b + (b * b + leash * leash - rel.len2()).max(0.0).sqrt() - 0.1;
            if room > 1.5 {
                consider(pos + dir * r.min(room), -off.abs() * turn_cost);
            }
        }
    }
    // Cornered (leash, water, buildings): stand and fight.
    m.tactic.to = best.filter(|b| b.0 < here - 1.0).map(|b| b.1);
    Some(m.tactic.to)
}
