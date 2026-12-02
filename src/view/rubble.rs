//! Visual-only physics chips (`Settings::effects >= 2`, high and ultra): small chunks thrown by a
//! building's fall or its ruin breaking down into a mound (`sim::FX_COLLAPSE` only: shell blasts everywhere would
//! churn the cap and take the chips away from the ruins), reusing `debris::DebrisAssets`' chunk meshes so
//! they batch with the rest of the debris. Plain CPU physics: gravity, bounce and friction against
//! the terrain (`MapData::h` / `normal`); once slow they sleep (skipped every frame, cheap) until a
//! blast nearby (`sim::FX_BLAST` / `FX_DEATH` / `FX_COLLAPSE`) wakes them with an outward kick. Hard capped, oldest
//! removed first. Never read by the simulation: purely decoration, read `FxLog.pending` before
//! `fx::spawn_fx` drains it (both see every event; only `spawn_fx` empties the list).
use super::debris::DebrisAssets;
use super::terrain::GameScene;
use crate::map::*;
use crate::sim::*;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::collections::VecDeque;

/// Falls, bounces and slides until slow enough to sleep.
#[derive(Component)]
pub(crate) struct Chip {
    vel: Vec3,
    spin: Vec3,
}

/// Sleeping: `update_chips` skips it until `spawn_chips` wakes it (a blast nearby).
#[derive(Component)]
pub(crate) struct Asleep;

/// Live chip entities, oldest first, so the hard cap drops the oldest.
#[derive(Resource, Default)]
pub struct ChipPool(pub VecDeque<Entity>);

/// Below this speed (world units/s) a chip stops updating and sleeps.
const SLEEP_SPEED: f32 = 0.35;
/// Speed a wake-up kick from a nearby blast gives a sleeping chip, scaled by the blast's size.
const WAKE_KICK: f32 = 3.0;

fn cap(effects: u8) -> usize {
    if effects >= 3 {
        4000
    } else {
        1500
    }
}

/// Chunks thrown by this frame's collapse and death events, and a kick for sleeping chips near a
/// blast. Reads `FxLog.pending` before `fx::spawn_fx` drains it (runs right before it in the chain).
pub(crate) fn spawn_chips(
    mut commands: Commands,
    mut pool: ResMut<ChipPool>,
    fx: Res<FxLog>,
    assets: Res<DebrisAssets>,
    settings: Res<crate::settings::Settings>,
    asleep: Query<(Entity, &Transform), With<Asleep>>,
) {
    if settings.effects < 2 {
        return;
    }
    let cap = cap(settings.effects);
    let seed = (fx.pending.len() as u32).wrapping_mul(2654435761).wrapping_add(1);
    // `asleep` does not see this frame's queued commands: a chip woken by one event, or despawned by the cap, would be
    // found again by the next event and get commands queued on a dead entity (panic in Bevy 0.20's default handler).
    let mut handled: std::collections::HashSet<Entity> = std::collections::HashSet::new();
    for (k, f) in fx.pending.iter().enumerate() {
        if !matches!(f.kind, FX_DEATH | FX_BLAST | FX_COLLAPSE) {
            continue;
        }
        let pos = f.pos.v();
        // Wake sleeping chips nearby with an outward kick (cheap: only on an event, not per frame).
        let reach = 3.0 + f.size * 2.5;
        for (e, t) in &asleep {
            if handled.contains(&e) {
                continue;
            }
            let d = t.translation - pos;
            let len = d.length();
            if len < reach {
                let dir = if len > 0.01 { d / len } else { Vec3::Y };
                handled.insert(e);
                commands.entity(e).try_remove::<Asleep>().try_insert(Chip { vel: dir * (WAKE_KICK * (1.0 - len / reach).max(0.1)) + Vec3::Y * 1.5, spin: Vec3::new(3.0, 2.0, 1.0) });
            }
        }
        if f.kind != FX_COLLAPSE {
            continue;
        }
        let n = ((4.0 + f.size * 4.0) * if settings.effects >= 3 { 2.0 } else { 1.0 }).min(48.0) as u32;
        for i in 0..n {
            if pool.0.len() >= cap {
                if let Some(old) = pool.0.pop_front() {
                    handled.insert(old);
                    commands.entity(old).try_despawn();
                }
            }
            let h = |o: u32| hash3(seed ^ (k as u32).wrapping_mul(0x1000_0001), i.wrapping_add(o));
            let a = h(1) * std::f32::consts::TAU;
            let up = 1.5 + h(2) * (2.5 + f.size);
            let out = (0.5 + h(3) * 2.5) * (0.5 + f.size * 0.3);
            let vel = Vec3::new(a.cos() * out, up, a.sin() * out);
            let size = (0.08 + h(4) * 0.14) * (0.7 + f.size * 0.25).min(2.0);
            let mesh = assets.chunk_mesh((pos.x * 131.0 + pos.z * 7.0) as i64 as u32 ^ i);
            let mat = assets.chunk_mat(i);
            let e = commands.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_translation(pos + Vec3::Y * 0.2).with_scale(Vec3::splat(size)), Visibility::Visible, NotShadowCaster, Chip { vel, spin: Vec3::new(4.0 + h(5) * 6.0, 3.0 + h(6) * 5.0, 2.0 + h(7) * 4.0) }, GameScene)).id();
            pool.0.push_back(e);
        }
    }
}

/// Gravity, bounce and friction for every chip still awake; sleeps it once it is slow enough.
pub(crate) fn update_chips(mut commands: Commands, time: Res<Time>, map: Res<MapData>, mut q: Query<(Entity, &mut Chip, &mut Transform), Without<Asleep>>) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    const G: f32 = 9.0;
    for (e, mut c, mut t) in &mut q {
        c.vel.y -= G * dt;
        let mut p = t.translation + c.vel * dt;
        let ground = map.height(p.x, p.z);
        // The chunk shapes have a flat underside 0.3 below their middle.
        let floor = ground + t.scale.x * 0.3;
        if p.y <= floor {
            p.y = floor;
            let n = map.normal(p.x, p.z);
            let into = c.vel.dot(n);
            if into < 0.0 {
                // A bit of bounce along the surface normal, friction on the rest.
                c.vel -= n * (into * 1.4);
                c.vel *= 0.55;
            }
        }
        t.translation = p;
        t.rotate_local(Quat::from_euler(EulerRot::XYZ, c.spin.x * dt, c.spin.y * dt, c.spin.z * dt));
        c.spin *= 0.985f32.powf(dt * 60.0);
        if c.vel.length() < SLEEP_SPEED {
            commands.entity(e).try_remove::<Chip>().try_insert(Asleep);
        }
    }
}

/// Deterministic-looking float in 0..1 from a seed and index (view only: no determinism requirement).
fn hash3(seed: u32, k: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    (x >> 8) as f32 / 16777216.0
}
