//! Pieces of debris buildings drop (wrecks with `piece` > 0): broken concrete lumps, cracked slabs and
//! tapering shards that fall and tumble, then lie where they landed, until a blast throws them again or
//! shoves them rolling along. The effects setting (`Settings::effects`) decides how much of that
//! is shown: low draws a piece only once it lies on the ground, as a plain box without shadow.
//!
//! A piece never hangs in the air and never sinks far into the ground: every frame its centre is put at
//! the height where its lowest vertex (after its tilt, scale and spin) just meets the terrain under
//! that vertex, minus a small `SOAK` so it sits in the dirt rather than on a tip (`rest_height`).
//! While it is falling that same height is a floor, so a tumbling piece lands on the real surface
//! (slopes, mounds, craters) instead of passing through it.
use super::intel::FogGrid;
use super::ViewState;
use crate::map::*;
use crate::sim::*;
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

/// Shapes of the chunks (medium and high effects): `LUMPS` rock-like lumps, then `SLABS` cracked slabs,
/// then `BLOCKS` square-cut blocks (bricks, beams, chunks of wall), then `SHARDS` tapering shards.
pub const CHUNKS: usize = 13;
const LUMPS: usize = 4;
const SLABS: usize = 3;
const BLOCKS: usize = 3;
/// Indices into `DebrisAssets::mats` of the brick-orange and pale-concrete materials (mound piles).
const MAT_BRICK: usize = 4;
const MAT_PALE: usize = 5;

/// How far a resting piece sits in the ground, as a share of its height.
const SOAK: f32 = 0.08;

#[derive(Resource)]
pub struct DebrisAssets {
    chunks: Vec<Handle<Mesh>>,
    /// Corner positions of each chunk mesh (the support points `rest_height` works on).
    hulls: Vec<Vec<Vec3>>,
    cube: Handle<Mesh>,
    /// Solid ragged dome (unit radius, unit height) under a rubble heap's chips, so it is not hollow
    /// (`mound_grid`; each heap's mesh is laid onto the ground by `mound_core`).
    core: Vec<Vec<Vec3>>,
    /// Concrete, rusty metal, burnt metal.
    mats: Vec<Handle<StandardMaterial>>,
}

impl DebrisAssets {
    /// A chunk mesh for `view::rubble`'s physics chips (the shapes debris pieces use, so they batch).
    pub fn chunk_mesh(&self, seed: u32) -> Handle<Mesh> {
        self.chunks[seed as usize % CHUNKS].clone()
    }
    pub fn chunk_mat(&self, seed: u32) -> Handle<StandardMaterial> {
        self.mats[seed as usize % self.mats.len()].clone()
    }
    pub fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> DebrisAssets {
        let mat = |c: Color, metal: f32| StandardMaterial { base_color: c, perceptual_roughness: 0.92, metallic: metal, ..default() };
        let (handles, hulls): (Vec<_>, Vec<_>) = chunk_meshes().into_iter().map(|(m, h)| (meshes.add(m), h)).unzip();
        DebrisAssets {
            chunks: handles,
            hulls,
            cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
            core: mound_grid(),
            mats: vec![
                materials.add(mat(Color::srgb(0.36, 0.35, 0.33), 0.0)),
                materials.add(mat(Color::srgb(0.33, 0.22, 0.15), 0.3)),
                materials.add(mat(Color::srgb(0.16, 0.15, 0.15), 0.4)),
                materials.add(mat(Color::srgb(0.46, 0.43, 0.39), 0.0)),
                materials.add(mat(Color::srgb(0.66, 0.36, 0.16), 0.0)),
                materials.add(mat(Color::srgb(0.6, 0.58, 0.55), 0.0)),
            ],
        }
    }
}

/// Every chunk shape: its mesh (flat shaded, about one unit across, flat bottom) and its corner points.
pub fn chunk_meshes() -> Vec<(Mesh, Vec<Vec3>)> {
    (0..CHUNKS)
        .map(|k| {
            let mut rng = Rng((k as u64 * 7919 + 13) | 1);
            let tris = if k < LUMPS {
                lump(&mut rng)
            } else if k < LUMPS + SLABS {
                slab(&mut rng)
            } else if k < LUMPS + SLABS + BLOCKS {
                block(&mut rng, k - LUMPS - SLABS)
            } else {
                shard(&mut rng)
            };
            flat_mesh(tris)
        })
        .collect()
}

/// The solid body of a rubble heap, unit radius and unit height: rings of ragged corners following
/// `mound_add`'s profile (a little below it, so the chips stick out). `y` is the height above the ground.
/// `mound_core` lays it onto the terrain vertex by vertex.
fn mound_grid() -> Vec<Vec<Vec3>> {
    const RINGS: usize = 10;
    const SEGS: usize = 28;
    let mut rng = Rng(0x5EED_C0DE | 1);
    (0..=RINGS)
        .map(|i| {
            let t = i as f32 / RINGS as f32;
            let jit: Vec<(f32, f32)> = (0..SEGS).map(|_| (rng.range(0.93, 1.06), rng.range(0.8, 1.05))).collect();
            (0..SEGS)
                .map(|k| {
                    let a = k as f32 / SEGS as f32 * std::f32::consts::TAU;
                    let (jr, jh) = jit[k];
                    let (r, h) = if i == 0 { (0.0, 0.8) } else { (t * 0.96 * jr, (1.0 - t * t) * (1.0 - t * t) * 0.8 * jh) };
                    Vec3::new(a.cos() * r, h, a.sin() * r)
                })
                .collect()
        })
        .collect()
}

/// One heap's core mesh in world space: every corner at the ground under it (as it is now) plus the heap's
/// profile, with a skirt reaching well into the ground at the rim. A rigid mesh set at the centre's height
/// floated over slopes and craters at its rim, and its open underside showed as a hole.
fn mound_core(grid: &[Vec<Vec3>], map: &MapData, c: V2, radius: f32, height: f32) -> Mesh {
    let at = |v: Vec3, dy: f32| {
        let (x, z) = (c.x + v.x * radius, c.y + v.z * radius);
        Vec3::new(x, map.height(x, z) + v.y * height + dy, z)
    };
    let world: Vec<Vec<Vec3>> = grid.iter().map(|ring| ring.iter().map(|&v| at(v, -0.05)).collect()).collect();
    let segs = grid[0].len();
    let rings = grid.len() - 1;
    let mut tris = vec![];
    for i in 0..rings {
        for k in 0..segs {
            let k2 = (k + 1) % segs;
            let (a, b, cc, d) = (world[i][k], world[i][k2], world[i + 1][k2], world[i + 1][k]);
            tris.push([a, b, cc]);
            tris.push([a, cc, d]);
        }
    }
    // Skirt down into the ground at the rim (deep enough to cover dips between rim corners).
    let deep = 0.4 + radius * 0.06;
    for k in 0..segs {
        let k2 = (k + 1) % segs;
        let (a, b) = (world[rings][k], world[rings][k2]);
        let (a2, b2) = (at(grid[rings][k], -deep), at(grid[rings][k2], -deep));
        tris.push([a, b, b2]);
        tris.push([a, b2, a2]);
    }
    flat_mesh(tris).0
}

/// A broken lump of concrete or rock: a subdivided icosahedron with every corner pushed in or out, its
/// underside cut flat so it has a face to lie on.
fn lump(rng: &mut Rng) -> Vec<[Vec3; 3]> {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let mut verts: Vec<Vec3> = [(-1.0, t, 0.0), (1.0, t, 0.0), (-1.0, -t, 0.0), (1.0, -t, 0.0), (0.0, -1.0, t), (0.0, 1.0, t), (0.0, -1.0, -t), (0.0, 1.0, -t), (t, 0.0, -1.0), (t, 0.0, 1.0), (-t, 0.0, -1.0), (-t, 0.0, 1.0)].iter().map(|&(x, y, z)| Vec3::new(x, y, z).normalize()).collect();
    let mut faces: Vec<[usize; 3]> = vec![[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
    // One round of subdivision: every edge gets a midpoint on the sphere.
    let mut mids: std::collections::HashMap<(usize, usize), usize> = Default::default();
    let mut next = vec![];
    for f in &faces {
        let mut m = [0usize; 3];
        for e in 0..3 {
            let (a, b) = (f[e], f[(e + 1) % 3]);
            let key = (a.min(b), a.max(b));
            m[e] = *mids.entry(key).or_insert_with(|| {
                verts.push(((verts[a] + verts[b]) * 0.5).normalize());
                verts.len() - 1
            });
        }
        next.extend([[f[0], m[0], m[2]], [f[1], m[1], m[0]], [f[2], m[2], m[1]], [m[0], m[1], m[2]]]);
    }
    faces = next;
    // Broken surface: random radius per corner, a few corners knocked in deeply.
    let pushed: Vec<Vec3> = verts
        .iter()
        .map(|v| {
            let r = if rng.f() < 0.18 { rng.range(0.5, 0.7) } else { rng.range(0.78, 1.12) };
            let mut p = *v * 0.5 * r;
            // A flat underside to rest on.
            p.y = p.y.max(-0.3);
            p
        })
        .collect();
    faces.iter().map(|f| [pushed[f[0]], pushed[f[1]], pushed[f[2]]]).collect()
}

/// A cracked slab (wall or floor plate): a ragged polygon with a slightly uneven top, thin.
fn slab(rng: &mut Rng) -> Vec<[Vec3; 3]> {
    let n = 5 + (rng.next() % 4) as usize;
    let mut ring: Vec<(f32, f32)> = vec![];
    let mut a = rng.range(0.0, 1.0);
    for _ in 0..n {
        a += std::f32::consts::TAU / n as f32 * rng.range(0.6, 1.4);
        let r = 0.5 * rng.range(0.6, 1.15);
        ring.push((a.cos() * r * 1.15, a.sin() * r * 0.85));
    }
    let top: Vec<Vec3> = ring.iter().map(|&(x, z)| Vec3::new(x, 0.2 + rng.range(-0.06, 0.06), z)).collect();
    // The bottom is smaller and offset: broken edges are bevelled, not square.
    let bottom: Vec<Vec3> = ring.iter().map(|&(x, z)| Vec3::new(x * rng.range(0.82, 0.98), -0.2, z * rng.range(0.82, 0.98))).collect();
    ring_solid(&top, &bottom, Vec3::new(rng.range(-0.04, 0.04), 0.24, rng.range(-0.04, 0.04)), Vec3::new(0.0, -0.2, 0.0))
}

/// A square-cut block with its corners jittered: `kind` 0 a brick, 1 a long beam, 2 a chunk of wall.
fn block(rng: &mut Rng, kind: usize) -> Vec<[Vec3; 3]> {
    let (sx, sy, sz) = match kind {
        0 => (0.5, 0.26, 0.26),
        1 => (1.0, 0.16, 0.3),
        _ => (0.6, 0.5, 0.45),
    };
    let mut c = [Vec3::ZERO; 8];
    for (i, p) in c.iter_mut().enumerate() {
        let (x, y, z) = ((i & 1) as f32 - 0.5, ((i >> 1) & 1) as f32 - 0.5, ((i >> 2) & 1) as f32 - 0.5);
        *p = Vec3::new(x * sx * rng.range(0.9, 1.05), y * sy * rng.range(0.9, 1.05), z * sz * rng.range(0.9, 1.05));
    }
    // Quads of the box (corner indices), each cut into two triangles.
    let quads = [[0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6], [0, 1, 3, 2], [4, 6, 7, 5]];
    let mut out = vec![];
    for q in quads {
        out.push([c[q[0]], c[q[1]], c[q[2]]]);
        out.push([c[q[0]], c[q[2]], c[q[3]]]);
    }
    out
}

/// A shard: a ragged base tapering to a smaller, shifted top, like a broken-off corner or beam end.
fn shard(rng: &mut Rng) -> Vec<[Vec3; 3]> {
    let n = 4 + (rng.next() % 3) as usize;
    let off = (rng.range(-0.2, 0.2), rng.range(-0.2, 0.2));
    let mut a = rng.range(0.0, 1.0);
    let (mut top, mut bottom) = (vec![], vec![]);
    for _ in 0..n {
        a += std::f32::consts::TAU / n as f32 * rng.range(0.7, 1.3);
        let r = 0.5 * rng.range(0.65, 1.1);
        bottom.push(Vec3::new(a.cos() * r, -0.3, a.sin() * r));
        let rt = r * rng.range(0.2, 0.5);
        top.push(Vec3::new(a.cos() * rt + off.0, 0.35 + rng.range(-0.1, 0.1), a.sin() * rt + off.1));
    }
    ring_solid(&top, &bottom, Vec3::new(off.0, 0.4, off.1), Vec3::new(0.0, -0.3, 0.0))
}

/// A closed solid between two rings of corners (same count, same order), each capped by a fan to a point.
fn ring_solid(top: &[Vec3], bottom: &[Vec3], top_c: Vec3, bottom_c: Vec3) -> Vec<[Vec3; 3]> {
    let n = top.len();
    let mut out = vec![];
    for i in 0..n {
        let j = (i + 1) % n;
        out.push([top[i], top[j], bottom[j]]);
        out.push([top[i], bottom[j], bottom[i]]);
        out.push([top_c, top[j], top[i]]);
        out.push([bottom_c, bottom[i], bottom[j]]);
    }
    out
}

/// Flat shaded mesh of triangles (turned to face outward from the shape's middle) and its corner points.
fn flat_mesh(tris: Vec<[Vec3; 3]>) -> (Mesh, Vec<Vec3>) {
    let all: Vec<Vec3> = tris.iter().flatten().copied().collect();
    let centre = all.iter().copied().sum::<Vec3>() / all.len().max(1) as f32;
    let mut pos: Vec<[f32; 3]> = vec![];
    let mut nrm: Vec<[f32; 3]> = vec![];
    for [a, b, c] in tris {
        let mut n = (b - a).cross(c - a);
        let (b, c) = if n.dot((a + b + c) / 3.0 - centre) < 0.0 {
            n = -n;
            (c, b)
        } else {
            (b, c)
        };
        let n = n.normalize_or_zero();
        for p in [a, b, c] {
            pos.push(p.into());
            nrm.push(n.into());
        }
    }
    let mut hull: Vec<Vec3> = vec![];
    for p in all {
        if !hull.iter().any(|q| q.distance_squared(p) < 1e-8) {
            hull.push(p);
        }
    }
    (Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos).with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm), hull)
}

/// Centre height at which a piece (corner points `hull`, scaled by `scale`, turned by `rot`) standing at
/// `xz` rests on the terrain: its lowest corner, measured against the ground under that corner, just
/// sinks in by `SOAK` of its height.
pub fn rest_height(map: &MapData, hull: &[Vec3], scale: Vec3, rot: Quat, xz: Vec2) -> f32 {
    let mut y = f32::MIN;
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for v in hull {
        let o = rot * (*v * scale);
        y = y.max(map.height(xz.x + o.x, xz.y + o.z) - o.y);
        lo = lo.min(o.y);
        hi = hi.max(o.y);
    }
    y - (hi - lo) * SOAK
}

/// Drawing state of one piece: interpolation between ticks and its tumbling.
#[derive(Component)]
pub struct DebrisVisual {
    tick: u32,
    prev: Vec3,
    cur: Vec3,
    /// Orientation lying on the ground (before the terrain tilt).
    rest: Quat,
    /// Tumbling: axis times turn rate (radians per second).
    spin: Vec3,
    /// Seconds it has been shown falling; then seconds since it landed.
    age: f32,
    landed: bool,
    /// Effects level the mesh and shadow were chosen for.
    level: u8,
    /// `Ground::hash` the resting height was worked out for (the terrain under it may change).
    ground: u64,
}

fn hash(id: u32, k: u32) -> f32 {
    let mut r = Rng(((id as u64) << 8 | k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    r.next();
    r.f()
}

/// Gives new pieces their model; moves, tumbles and shows them by the effects level.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn debris_visuals(
    mut commands: Commands,
    assets: Res<DebrisAssets>,
    settings: Res<crate::settings::Settings>,
    view: Res<ViewState>,
    time: Res<Time>,
    map: Res<MapData>,
    ground: Res<Ground>,
    fog: Res<FogGrid>,
    fresh: Query<(Entity, &Wreck), Without<DebrisVisual>>,
    mut q: Query<(Entity, &Wreck, &mut DebrisVisual, &mut Transform, &mut Visibility, &mut Mesh3d)>,
) {
    let level = settings.effects.min(2);
    let kind = |id: u32| id as usize % CHUNKS;
    let mesh_for = |id: u32, level: u8| if level == 0 { assets.cube.clone() } else { assets.chunks[kind(id)].clone() };
    for (e, w) in &fresh {
        if w.piece <= 0.0 {
            continue;
        }
        let p = w.pos.at(w.y);
        // Lumps may lie a little askew, slabs and shards nearly flat.
        let lean = if kind(w.id) < LUMPS { 0.5 } else { 0.16 };
        let tilt = Quat::from_rotation_x((hash(w.id, 1) - 0.5) * lean) * Quat::from_rotation_z((hash(w.id, 2) - 0.5) * lean);
        let axis = Vec3::new(hash(w.id, 3) - 0.5, hash(w.id, 4) - 0.5, hash(w.id, 5) - 0.5).normalize_or(Vec3::X);
        let dv = DebrisVisual {
            tick: view.last_tick,
            prev: p,
            cur: p,
            rest: Quat::from_rotation_y(w.yaw) * tilt,
            spin: axis * (4.0 + hash(w.id, 6) * 6.0),
            age: 0.0,
            landed: !w.falling,
            level,
            ground: u64::MAX,
        };
        let mat = assets.mats[(w.id as usize / CHUNKS) % assets.mats.len()].clone();
        let mut ec = commands.entity(e);
        ec.insert((Mesh3d(mesh_for(w.id, level)), MeshMaterial3d(mat), Transform::from_translation(p), Visibility::Hidden, dv));
        if level == 0 {
            ec.insert(NotShadowCaster);
        }
    }
    let alpha = view.tick_alpha(time.elapsed_secs_f64());
    let dt = time.delta_secs();
    for (e, w, mut dv, mut t, mut vis, mut mesh) in &mut q {
        if dv.level != level {
            dv.level = level;
            mesh.0 = mesh_for(w.id, level);
            if level == 0 {
                commands.entity(e).insert(NotShadowCaster);
            } else {
                commands.entity(e).remove::<NotShadowCaster>();
            }
        }
        let now = w.pos.at(w.y);
        if dv.tick != view.last_tick {
            dv.tick = view.last_tick;
            dv.prev = dv.cur;
            dv.cur = now;
        }
        // Seen in some unusual way (a rollback moved it): no gliding across the map.
        if dv.cur.distance(now) > 0.01 {
            dv.prev = now;
            dv.cur = now;
        }
        if dv.landed != !w.falling {
            dv.landed = !w.falling;
            dv.age = 0.0;
            if w.falling {
                // Thrown up again by a blast: tumble on from how it lay.
                dv.rest = t.rotation;
            }
        }
        dv.age += dt;
        let size = w.piece;
        let shape = Vec3::new(1.0 + hash(w.id, 7) * 0.5, 0.45 + hash(w.id, 8) * 0.35, 0.8 + hash(w.id, 9) * 0.4) * size;
        let lerped = dv.prev.lerp(dv.cur, alpha);
        if !w.falling {
            // Sliding: it rolls over the ground the way it goes.
            let step = Vec3::new(dv.cur.x - dv.prev.x, 0.0, dv.cur.z - dv.prev.z);
            let speed = step.length() / DT;
            if speed > 0.05 {
                let axis = Vec3::Y.cross(step).normalize_or_zero();
                dv.rest = Quat::from_axis_angle(axis, speed * dt / (size * 0.45).max(0.1)) * dv.rest;
            }
        }
        let ground_rot = Quat::from_rotation_arc(Vec3::Y, map.normal(lerped.x, lerped.z)) * dv.rest;
        let rot = if w.falling {
            Quat::from_scaled_axis(dv.spin * dv.age) * dv.rest
        } else {
            // Settles from its tumbling within a moment.
            let k = (dv.age / 0.15).min(1.0);
            if k >= 1.0 {
                ground_rot
            } else {
                t.rotation.slerp(ground_rot, k)
            }
        };
        // Where it sits: on the real surface under it, falling or lying (low effects: a plain box, which
        // needs no corner search).
        let xz = Vec2::new(lerped.x, lerped.z);
        let settled = !w.falling && dv.age > 0.3 && step_still(&dv) && dv.ground == ground.hash;
        let pos = if settled {
            t.translation
        } else {
            dv.ground = ground.hash;
            let low = assets.hulls[kind(w.id)].as_slice();
            let floor = rest_height(&map, low, shape, rot, xz);
            let y = if w.falling { lerped.y.max(floor) } else { floor };
            Vec3::new(lerped.x, y, lerped.z)
        };
        // Settled pieces keep the same pose: leave `Transform` unchanged then (no re-propagation).
        let want = Transform { translation: pos, rotation: rot, scale: shape };
        if *t != want {
            *t = want;
        }
        // Low effects: not shown while falling. Falling pieces only where we see (landed ones are
        // remembered like wrecks).
        let shown = if w.falling { level > 0 && fog.visible(flat(pos)) } else { true };
        let want = if shown { Visibility::Visible } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
    }
}

/// One rubble heap's model (`Game.mounds`): a root-less group of chunks that follows the same height profile
/// (`mound_add`) the simulation blocks sight with. Not terrain: the ground under it is unchanged.
#[derive(Component)]
pub struct MoundVisual {
    idx: usize,
    centre: (i32, i32),
    effects: u8,
    /// Fingerprint of the ground under the heap when it was built (`ground_print`): craters or earthworks
    /// there rebuild it, so it keeps lying on the ground.
    ground: u32,
}

/// Heights sampled over a heap's disc, folded into one number.
fn ground_print(map: &MapData, c: V2, radius: f32) -> u32 {
    let mut x = 0u32;
    for i in -4i32..=4 {
        for j in -4i32..=4 {
            let p = c + v2(i as f32, j as f32) * (radius / 4.0);
            x = x.rotate_left(5) ^ map.h(p).to_bits();
        }
    }
    x
}

/// Builds, rebuilds and removes the heap models as `Game.mounds` changes (a rollback may shorten it).
/// Large grey slabs and blocks lean down the slope, orange brick and a few beams sticking out, small chunks
/// round the foot; bigger pieces toward the middle give it a stacked, peaked look.
#[allow(clippy::too_many_arguments)]
pub fn mound_visuals(
    mut commands: Commands,
    assets: Res<DebrisAssets>,
    settings: Res<crate::settings::Settings>,
    game: Res<Game>,
    map: Res<MapData>,
    ground: Option<Res<Ground>>,
    mut ground_seen: Local<u64>,
    mut meshes: ResMut<Assets<Mesh>>,
    have: Query<(Entity, &MoundVisual)>,
) {
    let effects = settings.effects.min(3);
    let key = |c: V2| ((c.x * 16.0) as i32, (c.y * 16.0) as i32);
    // The ground changed somewhere: heaps on changed ground are rebuilt.
    let ground_hash = ground.as_ref().map_or(0, |g| g.hash);
    let regrounded = ground_hash != *ground_seen;
    *ground_seen = ground_hash;
    let mut present = vec![false; game.mounds.len()];
    for (e, m) in &have {
        match game.mounds.get(m.idx) {
            Some(&(c, r, _)) if key(c) == m.centre && m.effects == effects && (!regrounded || ground_print(&map, c, r) == m.ground) => present[m.idx] = true,
            _ => commands.entity(e).despawn(),
        }
    }
    let count: u32 = match effects {
        0 => 14,
        1 => 45,
        2 => 90,
        _ => 140,
    };
    let tau = std::f32::consts::TAU;
    for (idx, &(c, radius, height)) in game.mounds.iter().enumerate() {
        if present[idx] || radius <= 0.0 || height <= 0.0 {
            continue;
        }
        let kc = key(c);
        let seed = (kc.0 as u32).wrapping_mul(0x9E37_79B1) ^ (kc.1 as u32).wrapping_mul(0x85EB_CA6B);
        let root = commands.spawn((MoundVisual { idx, centre: kc, effects, ground: ground_print(&map, c, radius) }, Transform::default(), Visibility::Inherited)).id();
        let core_mesh = meshes.add(mound_core(&assets.core, &map, c, radius, height));
        let mut core = commands.spawn((Mesh3d(core_mesh), MeshMaterial3d(assets.mats[0].clone()), Transform::default(), Visibility::Inherited));
        if effects < 3 {
            core.insert(NotShadowCaster);
        }
        let core = core.id();
        commands.entity(root).add_child(core);
        for k in 0..count {
            let id = seed.wrapping_add(k.wrapping_mul(0x27D4_EB2F));
            let a = hash(id, 0) * tau;
            let d = radius * 0.95 * hash(id, 1).powf(0.55);
            let t = (d / radius).min(1.0);
            let surface = mound_add(radius, height, d);
            // Slope of the heap's profile here: pieces lie along it, tipped outward.
            let slope = (4.0 * height * t * (1.0 - t * t) / radius).atan().min(1.0);
            let big = 0.10 + 0.20 * (1.0 - t) * hash(id, 2) + 0.07 * hash(id, 3);
            let cs = (radius * big).min(height * 0.9 + 0.3);
            let p = c + v2(a.cos() * d, a.sin() * d);
            let pick = hash(id, 4);
            let (mesh, mat, beam) = if pick < 0.08 {
                (assets.cube.clone(), 3 + 2 * (k as usize % 2), true)
            } else if pick < 0.36 {
                (assets.chunks[LUMPS + k as usize % SLABS].clone(), if hash(id, 5) < 0.35 { MAT_PALE } else { 0 }, false)
            } else if pick < 0.66 {
                (assets.chunks[LUMPS + SLABS + k as usize % BLOCKS].clone(), if hash(id, 5) < 0.55 { MAT_BRICK } else { 3 }, false)
            } else if pick < 0.86 {
                (assets.chunks[k as usize % LUMPS].clone(), if hash(id, 5) < 0.15 { MAT_BRICK } else { 0 }, false)
            } else {
                (assets.chunks[LUMPS + SLABS + BLOCKS + k as usize % (CHUNKS - LUMPS - SLABS - BLOCKS)].clone(), 3, false)
            };
            let lean = if beam { 0.9 } else { 0.35 };
            let rot = Quat::from_rotation_y(-a)
                * Quat::from_rotation_z(-slope * (0.5 + 0.8 * hash(id, 6)) + (hash(id, 7) - 0.5) * lean)
                * Quat::from_rotation_x((hash(id, 8) - 0.5) * lean)
                * Quat::from_rotation_y(hash(id, 9) * tau);
            let scale = if beam { Vec3::new(cs * 2.8, cs * 0.3, cs * 0.4) } else { Vec3::new(cs * (0.8 + 0.6 * hash(id, 10)), cs * (0.55 + 0.5 * hash(id, 11)), cs * (0.8 + 0.6 * hash(id, 12))) };
            let y = map.h(p) + surface * 0.85 + cs * if beam { 0.35 } else { 0.1 };
            let mut chip = commands.spawn((Mesh3d(mesh), MeshMaterial3d(assets.mats[mat].clone()), Transform::from_translation(Vec3::new(p.x, y, p.y)).with_rotation(rot).with_scale(scale), Visibility::Inherited));
            if effects < 3 {
                chip.insert(NotShadowCaster);
            }
            let chip = chip.id();
            commands.entity(root).add_child(chip);
        }
    }
}

/// Not moving between the last two ticks.
fn step_still(dv: &DebrisVisual) -> bool {
    dv.prev.distance_squared(dv.cur) < 1e-8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every chunk shape is a closed, finite lump about a unit across with a handful of corners, and
    /// `rest_height` puts a piece of any of them on flat ground so that nothing is below the surface by
    /// more than the soak.
    #[test]
    fn chunks_rest_on_the_ground() {
        let map = MapData::generate(64, 3, 2);
        let at = Vec2::new(60.0, 60.0);
        let ground = map.height(at.x, at.y);
        for (k, (mesh, hull)) in chunk_meshes().iter().enumerate() {
            assert!(hull.len() >= 8, "chunk {k} has {} corners", hull.len());
            assert!(mesh.count_vertices() >= 24 && mesh.count_vertices() % 3 == 0);
            for v in hull {
                assert!(v.is_finite() && v.length() < 1.2, "chunk {k} corner {v}");
            }
            let flat = Quat::IDENTITY;
            let scale = Vec3::splat(1.0);
            let y = rest_height(&map, hull, scale, flat, at);
            let lowest = hull.iter().map(|v| v.y).fold(f32::MAX, f32::min);
            // On (nearly) flat ground the centre sits about `-lowest` above it, a little less for the soak.
            let rise = y - ground;
            assert!(rise > -lowest - 0.3 && rise < -lowest + 0.3, "chunk {k}: centre {rise} above ground, lowest corner {lowest}");
        }
    }
}
