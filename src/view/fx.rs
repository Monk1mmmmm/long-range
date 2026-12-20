//! Projectile visuals and explosion effects: growing/shrinking blobs at low to high effects, lit
//! billboard smoke and fire at ultra (`smoke.rs`, `ultra_fx`).
use super::intel::FogGrid;
use super::smoke::{self, Billow, SmokeAssets};
use super::terrain::GameScene;
use super::ViewState;
use crate::map::*;
use crate::sim::*;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

#[derive(Resource)]
pub struct FxAssets {
    sphere: Handle<Mesh>,
    shell: Handle<Mesh>,
    /// High effects: flying chunks, the shock ring on the ground.
    chunk: Handle<Mesh>,
    ring: Handle<Mesh>,
    hot: Handle<StandardMaterial>,
    ember: Handle<StandardMaterial>,
    rock: Handle<StandardMaterial>,
    shock: Handle<StandardMaterial>,
    soot: Handle<StandardMaterial>,
    flash: Handle<StandardMaterial>,
    fire: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    shell_mat: Handle<StandardMaterial>,
    missile_mat: Handle<StandardMaterial>,
    bomb_mat: Handle<StandardMaterial>,
    /// Flat yellow for projectiles drawn at their minimum screen size (SupCom style).
    far_mat: Handle<StandardMaterial>,
}

impl FxAssets {
    pub fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> FxAssets {
        let glow = |c: LinearRgba| StandardMaterial { base_color: Color::BLACK, emissive: c, unlit: false, ..default() };
        FxAssets {
            sphere: meshes.add(Sphere::new(1.0).mesh().ico(2).unwrap()),
            shell: meshes.add(Cuboid::new(0.12, 0.12, 1.0)),
            chunk: meshes.add(Cuboid::new(1.0, 0.7, 0.85)),
            ring: meshes.add(Cylinder::new(1.0, 0.04)),
            hot: materials.add(glow(LinearRgba::rgb(14.0, 10.0, 4.0))),
            ember: materials.add(glow(LinearRgba::rgb(7.0, 2.2, 0.4))),
            rock: materials.add(StandardMaterial { base_color: Color::srgb(0.2, 0.18, 0.16), perceptual_roughness: 1.0, ..default() }),
            shock: materials.add(StandardMaterial { base_color: Color::srgba(0.8, 0.75, 0.65, 0.22), alpha_mode: AlphaMode::Blend, unlit: true, ..default() }),
            soot: materials.add(StandardMaterial { base_color: Color::srgba(0.05, 0.05, 0.05, 0.6), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
            flash: materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.95, 0.75), unlit: true, ..default() }),
            fire: materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.5, 0.1), unlit: true, ..default() }),
            smoke: materials.add(StandardMaterial { base_color: Color::srgba(0.12, 0.11, 0.1, 0.55), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
            dust: materials.add(StandardMaterial { base_color: Color::srgba(0.45, 0.4, 0.32, 0.4), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
            shell_mat: materials.add(glow(LinearRgba::rgb(9.0, 6.0, 2.0))),
            missile_mat: materials.add(StandardMaterial { base_color: Color::srgb(0.9, 0.9, 0.92), ..default() }),
            bomb_mat: materials.add(StandardMaterial { base_color: Color::srgb(0.15, 0.16, 0.15), ..default() }),
            // Emissive above 1 so the tonemapper leaves it a saturated bright yellow (a plain unlit colour came out dull).
            far_mat: materials.add(glow(LinearRgba::rgb(6.0, 5.0, 0.3))),
        }
    }
}

#[derive(Component)]
pub struct Puff {
    vel: Vec3,
    life: f32,
    max: f32,
    start: f32,
    end: f32,
    /// Downward acceleration (sparks, chunks).
    grav: f32,
    /// Height of the shape against its width (1 = round; the shock ring is flat).
    squash: f32,
    /// Seconds before it appears.
    delay: f32,
    /// Ground height: a falling puff stops there.
    floor: f32,
    /// Turn speed of a flying chunk.
    spin: f32,
}

impl Puff {
    fn new(vel: Vec3, max: f32, start: f32, end: f32) -> Puff {
        Puff { vel, life: 0.0, max, start, end, grav: 0.0, squash: 1.0, delay: 0.0, floor: f32::MIN, spin: 0.0 }
    }
}

#[derive(Component)]
pub struct FlashLight(f32, f32);

#[derive(Component)]
pub struct ProjVisual {
    trail: f32,
    /// Scale of the model at its true size, and its own material.
    base: Vec3,
    mat: Handle<StandardMaterial>,
    /// Drawn as the yellow screen-size square.
    far: bool,
}

/// Enlarged more than this, a projectile becomes a camera-facing yellow square.
const PROJ_FAR_FACTOR: f32 = 1.6;

pub fn projectile_visuals(
    mut commands: Commands,
    assets: Res<FxAssets>,
    view: Res<ViewState>,
    time: Res<Time>,
    fog: Res<FogGrid>,
    settings: Res<crate::settings::Settings>,
    smoke: Option<Res<SmokeAssets>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    fresh: Query<(Entity, &Projectile), Without<ProjVisual>>,
    mut q: Query<(&Projectile, &mut Transform, &mut Visibility, &mut ProjVisual, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let screen_h = window.single().map_or(1080.0, |w| w.height()).max(1.0);
    // Pixels covered by one world unit at distance 1.
    let px_per_unit = screen_h / (2.0 * (super::hud::FOV * 0.5).tan());
    let min_px = settings.projectile_px.clamp(1.0, 40.0);
    for (e, p) in &fresh {
        let big = (p.damage.sqrt() * 0.07).clamp(0.35, 1.6);
        let (mat, scale) = match p.kind {
            PROJ_MISSILE => (assets.missile_mat.clone(), Vec3::new(1.2, 1.2, 0.9)),
            PROJ_BOMB => (assets.bomb_mat.clone(), Vec3::new(2.0, 2.0, 0.7) * big),
            _ => (assets.shell_mat.clone(), Vec3::new(big, big, (0.6 + big).min(2.2))),
        };
        commands.entity(e).insert((Mesh3d(assets.shell.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(p.pos.v()).with_scale(scale), Visibility::Hidden, NotShadowCaster, ProjVisual { trail: 0.0, base: scale, mat, far: false }));
    }
    let alpha = view.tick_alpha(time.elapsed_secs_f64());
    for (p, mut t, mut vis, mut pv, mut mat) in &mut q {
        let vel = p.vel.v();
        let pos = p.pos.v() - vel * (DT * (1.0 - alpha));
        t.translation = pos;
        // Never thinner than the projectile size setting on screen: the cross-section is enlarged and the length kept
        // at least as long, so a distant shell turns into a small square of fixed screen size.
        let to_cam = view.cam_pos - pos;
        let width = pv.base.x.min(pv.base.y) * 0.12; // the shell mesh is 0.12 thick
        let width_px = width * px_per_unit / to_cam.length().max(0.1);
        let k = (min_px / width_px).max(1.0);
        let far = k > PROJ_FAR_FACTOR;
        if far {
            // A cube seen face-on: a flat square.
            let side = width * k / 0.12;
            t.scale = Vec3::new(side, side, side * 0.12);
            if to_cam.length_squared() > 0.01 {
                t.look_to(-to_cam.normalize(), Vec3::Y);
            }
        } else {
            t.scale = Vec3::new(pv.base.x * k, pv.base.y * k, pv.base.z.max(pv.base.x * k * 0.12));
            if vel.length_squared() > 0.01 {
                t.look_to(vel.normalize(), Vec3::Y);
            }
        }
        if far != pv.far {
            pv.far = far;
            mat.0 = if far { assets.far_mat.clone() } else { pv.mat.clone() };
        }
        let want = if fog.visible(flat(pos)) { Visibility::Visible } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if p.kind == PROJ_MISSILE && want == Visibility::Visible {
            pv.trail -= time.delta_secs();
            if pv.trail <= 0.0 {
                if let (Some(sa), true) = (smoke.as_deref(), settings.effects >= 3) {
                    // Ultra: a dense, lingering exhaust trail.
                    pv.trail = 0.025;
                    let seed = (pos.x * 97.0 + pos.z * 61.0 + pos.y * 13.0) as i32 as u32;
                    let b = Billow { drag: 1.5, lift: 0.1, alpha: 0.4, ..Billow::new(-vel * 0.04 + Vec3::Y * 0.2, 1.5, 0.1, 0.6) };
                    smoke::spawn(&mut commands, sa, &sa.trail, pos, b, seed);
                    continue;
                }
                // Fewer trail puffs at the low effects level.
                pv.trail = if settings.effects == 0 { 0.12 } else { 0.04 };
                commands.spawn((
                    Mesh3d(assets.sphere.clone()),
                    MeshMaterial3d(assets.dust.clone()),
                    Transform::from_translation(pos).with_scale(Vec3::splat(0.1)),
                    Puff::new(Vec3::Y * 0.3, 0.9, 0.1, 0.3),
                    NotShadowCaster,
                    GameScene,
                ));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_fx(
    mut commands: Commands,
    mut log: ResMut<FxLog>,
    assets: Res<FxAssets>,
    fog: Res<FogGrid>,
    map: Res<MapData>,
    view: Res<super::ViewState>,
    settings: Res<crate::settings::Settings>,
    defs: Res<crate::data::Defs>,
    game: Res<Game>,
    smoke: Option<Res<SmokeAssets>>,
    sounds: Option<Res<super::sound::Sounds>>,
    mut surface: Option<ResMut<super::surface::SurfaceView>>,
) {
    let mut lights = 0;
    let mut heard: Vec<(usize, f32, f32)> = vec![];
    let level = settings.effects.min(2);
    let ultra = smoke.as_deref().filter(|_| settings.effects >= 3);
    // Smoke drifts with the weather's wind (a light breeze when calm).
    let wind = {
        let w = super::weather::wind_dir(&map) * (0.5 + defs.rules.weather_of(game.weather).wind * 1.2);
        Vec3::new(w.x, 0.0, w.y)
    };
    for (k, f) in log.pending.drain(..).enumerate() {
        let pos = f.pos.v();
        // Dust where debris lands: high effects only, and silent.
        // A collapsed ruin's heap is its own model (`debris::mound_visuals`): nothing painted on the ground.
        if f.kind == FX_MOUND {
            continue;
        }
        // Dust where debris lands: high effects only, and silent. A collapse only feeds `rubble`.
        if f.kind == FX_COLLAPSE || (f.kind == FX_DEBRIS && level < 2) {
            continue;
        }
        // Blasts near the ground scorch it, seen or not (the marks are found later).
        if matches!(f.kind, FX_BLAST | FX_DEATH) {
            if let Some(s) = surface.as_mut() {
                let above = pos.y - map.height(pos.x, pos.z);
                if above < 1.0 + f.size * 0.6 {
                    let size = if f.kind == FX_DEATH { f.size * 0.8 } else { f.size };
                    s.burn(Vec2::new(pos.x, pos.z), size * (1.0 - (above / (1.0 + f.size * 0.6)).max(0.0) * 0.5));
                }
            }
        }
        if !fog.visible(flat(pos)) {
            continue;
        }
        // Sound: louder for bigger events, fading with the distance from the camera.
        let name = match f.kind {
            FX_MUZZLE => SOUNDS.get(f.snd as usize).copied().unwrap_or("cannon"),
            FX_DEATH => "death",
            FX_DEBRIS => "",
            _ => "blast",
        };
        if let (Some(i), true) = (SOUNDS.iter().position(|s| *s == name), settings.sfx_volume > 0.0) {
            let far = pos.distance(view.cam_pos) / 130.0;
            let volume = settings.sfx_volume * (0.35 + f.size.min(1.5) * 0.6) / (1.0 + far * far);
            if volume > 0.012 {
                // A little pitch variation, so a salvo is not the same sample eight times.
                heard.push((i, volume.min(1.0), 0.9 + ((k * 37 + (pos.x * 13.0) as usize) % 21) as f32 * 0.01));
            }
        }
        if let Some(sa) = ultra {
            ultra_fx(&mut commands, sa, &map, &f, wind, k as u32);
        }
        let mut puff = |mat: &Handle<StandardMaterial>, at: Vec3, vel: Vec3, max: f32, start: f32, end: f32| {
            commands.spawn((
                Mesh3d(assets.sphere.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(at).with_scale(Vec3::splat(start)),
                Puff::new(vel, max, start, end),
                NotShadowCaster,
                GameScene,
            ));
        };
        let s = f.size;
        match f.kind {
            FX_DEBRIS | FX_MUZZLE if ultra.is_some() => {}
            FX_DEBRIS => {
                for k in 0..2 {
                    let a = k as f32 * 3.1 + pos.x;
                    puff(&assets.dust, pos + Vec3::new(a.cos(), 0.0, a.sin()) * s * 0.3, Vec3::new(a.cos() * 0.3, 0.35, a.sin() * 0.3), 0.7 + s * 0.2, s * 0.3, s * 0.9);
                }
            }
            FX_MUZZLE => {
                puff(&assets.flash, pos, Vec3::ZERO, 0.09, s * 0.5, s * 1.2);
                if s > 0.4 && level > 0 {
                    puff(&assets.dust, pos, Vec3::Y * 0.6, 0.8, s * 0.4, s * 1.1);
                }
            }
            _ => {
                let on_ground = pos.y - map.height(pos.x, pos.z) < 1.0;
                if ultra.is_none() {
                puff(&assets.flash, pos, Vec3::ZERO, 0.16 + s * 0.02, s * 0.3, s * 0.9);
                puff(&assets.fire, pos + Vec3::Y * 0.1 * s, Vec3::Y * 0.8, 0.32 + s * 0.04, s * 0.25, s * 0.7);
                // Low effects: one puff of smoke and no flash of light.
                let n = if level == 0 { 1 } else { (if f.kind == FX_DEATH { 4 } else { 2 }) + (s as usize).min(4) };
                for k in 0..n {
                    let a = k as f32 * 2.4 + s;
                    let off = Vec3::new(a.cos(), 0.3, a.sin()) * s * 0.3;
                    let mat = if on_ground && k % 2 == 0 { &assets.dust } else { &assets.smoke };
                    puff(mat, pos + off, Vec3::new(a.cos() * 0.4, 1.2 + (k as f32 * 0.37) % 0.8, a.sin() * 0.4), 1.0 + s * 0.15 + (k as f32 * 0.21) % 0.6, s * 0.25, s * 0.6);
                }
                }
                if level >= 2 {
                    let ground = map.height(pos.x, pos.z);
                    let big = s.clamp(0.5, 5.0);
                    let hash = |n: u32| ((n.wrapping_mul(2654435761) ^ ((pos.x * 31.0 + pos.z * 17.0) as i32 as u32).wrapping_mul(40503)) >> 8 & 0xFFFF) as f32 / 65535.0;
                    let mut spawn = |mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, at: Vec3, p: Puff| {
                        commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(at).with_scale(Vec3::splat(p.start)), p, NotShadowCaster, GameScene));
                    };
                    // A hot core and a deep red fireball round it, rising (ultra: billboard fire instead).
                    if ultra.is_none() {
                        spawn(&assets.sphere, &assets.hot, pos, Puff::new(Vec3::Y * 0.5, 0.25 + big * 0.05, s * 0.2, s * 0.55));
                    }
                    for k in 0..if ultra.is_none() { 3 } else { 0 } {
                        let a = hash(k) * 6.28;
                        let off = Vec3::new(a.cos(), 0.4 + hash(k + 9), a.sin()) * s * 0.28;
                        spawn(&assets.sphere, &assets.ember, pos + off, Puff::new(Vec3::new(a.cos() * 0.5, 1.4, a.sin() * 0.5), 0.5 + big * 0.1 + hash(k + 3) * 0.3, s * 0.2, s * 0.65));
                    }
                    // Shock ring sweeping over the ground.
                    if on_ground {
                        spawn(&assets.ring, &assets.shock, Vec3::new(pos.x, ground + 0.08, pos.z), Puff { squash: 0.3, ..Puff::new(Vec3::ZERO, 0.45, s * 0.3, s * 2.4) });
                    }
                    // Sparks fly out and fall.
                    for k in 0..(6 + (big * 4.0) as u32) {
                        let a = hash(k + 20) * 6.28;
                        let up = 2.5 + hash(k + 40) * 4.0 * big.sqrt();
                        let out = (1.5 + hash(k + 60) * 4.0) * big.sqrt();
                        spawn(&assets.sphere, &assets.hot, pos, Puff { grav: 9.0, floor: ground + 0.03, ..Puff::new(Vec3::new(a.cos() * out, up, a.sin() * out), 0.6 + hash(k + 80) * 0.9, 0.07, 0.04) });
                    }
                    // Chunks of the thing, thrown and tumbling.
                    for k in 0..(2 + (big * 2.0) as u32) {
                        let a = hash(k + 100) * 6.28;
                        let up = 3.0 + hash(k + 120) * 3.5 * big.sqrt();
                        let out = (1.0 + hash(k + 140) * 3.0) * big.sqrt();
                        let size = 0.08 + 0.05 * big * hash(k + 160);
                        spawn(&assets.chunk, &assets.rock, pos, Puff { grav: 9.0, floor: ground + size * 0.4, spin: 6.0 + hash(k + 180) * 8.0, ..Puff::new(Vec3::new(a.cos() * out, up, a.sin() * out), 3.0 + hash(k + 200) * 2.0, size, size) });
                    }
                    // A black column that lingers and rises, and soot settling round the spot.
                    for k in 0..if ultra.is_none() { 2 + big as u32 } else { 0 } {
                        let a = hash(k + 220) * 6.28;
                        spawn(&assets.sphere, &assets.soot, pos + Vec3::new(a.cos(), 0.5, a.sin()) * s * 0.2, Puff { delay: 0.1 + k as f32 * 0.25, ..Puff::new(Vec3::new(a.cos() * 0.15, 1.1, a.sin() * 0.15), 3.5 + hash(k + 240) * 2.0, s * 0.3, s * 0.9 + 0.5) });
                    }
                }
                if s >= 2.0 && lights < 3 && level > 0 {
                    lights += 1;
                    commands.spawn((PointLight { color: Color::srgb(1.0, 0.7, 0.4), intensity: 400000.0 * s, range: s * 8.0, ..default() }, Transform::from_translation(pos + Vec3::Y * (1.0 + s * 0.3)), FlashLight(0.0, 0.25), GameScene));
                }
            }
        }
    }
    super::sound::play(&mut commands, sounds.as_deref(), heard);
}

/// How long (seconds) a wreck of a death style burns and smokes after the unit died (0 = it does not).
fn burn_secs(style: u8) -> f32 {
    match style {
        DEATH_COOKOFF => 28.0,
        DEATH_SHATTER => 7.0,
        DEATH_NOSE | DEATH_REAR => 9.0,
        DEATH_FLIP | DEATH_SIDE => 6.0,
        _ => 0.0,
    }
}

/// Ticks after the death of a cooked-off vehicle on which its ammunition goes up again.
const COOKOFF_POPS: [u32; 5] = [4, 9, 14, 23, 31];

/// Wrecks of vehicles that died in flames keep burning for a while (`Wreck::style`): a fire and a smoke
/// column, long for a cook-off, whose ammunition also goes up in a few more small blasts. Medium effects
/// and up; wrecks out of sight (fog) do nothing.
#[allow(clippy::too_many_arguments)]
pub fn wreck_burn(
    mut commands: Commands,
    assets: Res<FxAssets>,
    time: Res<Time>,
    game: Res<Game>,
    fog: Res<FogGrid>,
    settings: Res<crate::settings::Settings>,
    defs: Res<crate::data::Defs>,
    sounds: Option<Res<super::sound::Sounds>>,
    view: Res<ViewState>,
    q: Query<&Wreck>,
    mut state: Local<(f32, u32, u32)>,
) {
    if settings.effects == 0 {
        return;
    }
    state.0 += time.delta_secs();
    let tick_new = game.tick != state.1;
    let (from, to) = (state.1.max(game.tick.saturating_sub(4)), game.tick);
    let emit = state.0 >= 0.14;
    if !tick_new && !emit {
        return;
    }
    if emit {
        state.0 = 0.0;
    }
    state.1 = game.tick;
    state.2 = state.2.wrapping_add(1);
    let n = state.2;
    let mut heard: Vec<(usize, f32, f32)> = vec![];
    for w in q.iter().filter(|w| w.piece <= 0.0 && !w.falling && w.style != DEATH_SLUMP && w.born > 0) {
        let age_ticks = game.tick.saturating_sub(w.born);
        let age = age_ticks as f32 * DT;
        let life = burn_secs(w.style);
        if age > life || !fog.visible(w.pos) {
            continue;
        }
        let d = defs.get(w.def);
        let r = d.radius().max(0.4);
        let at = w.pos.at(w.y + d.height() * 0.45);
        let hash = |k: u32| ((w.id.wrapping_add(k.wrapping_mul(7919)).wrapping_mul(2654435761) ^ n.wrapping_mul(40503)) >> 8 & 0xFFFF) as f32 / 65535.0;
        let mut puff = |mat: &Handle<StandardMaterial>, at: Vec3, vel: Vec3, max: f32, start: f32, end: f32| {
            commands.spawn((Mesh3d(assets.sphere.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(at).with_scale(Vec3::splat(start)), Puff::new(vel, max, start, end), NotShadowCaster, GameScene));
        };
        // The ammunition of a cooked-off vehicle goes up again: a flash, fire, sparks and a thump.
        if w.style == DEATH_COOKOFF && tick_new {
            for t in from + 1..=to {
                if COOKOFF_POPS.contains(&t.saturating_sub(w.born)) {
                    puff(&assets.flash, at, Vec3::ZERO, 0.14, r * 0.5, r * 1.6);
                    puff(&assets.fire, at + Vec3::Y * 0.1, Vec3::Y * 1.5, 0.45, r * 0.4, r * 1.2);
                    for k in 0..3 {
                        let a = hash(k + 3) * 6.28;
                        puff(&assets.smoke, at + Vec3::new(a.cos(), 0.3, a.sin()) * r * 0.3, Vec3::new(a.cos() * 0.5, 1.8, a.sin() * 0.5), 1.8, r * 0.4, r * 1.3);
                    }
                    if let Some(i) = SOUNDS.iter().position(|s| *s == "blast") {
                        let far = at.distance(view.cam_pos) / 130.0;
                        heard.push((i, (settings.sfx_volume * 0.5 / (1.0 + far * far)).min(1.0), 0.8 + hash(9) * 0.3));
                    }
                }
            }
        }
        if !emit {
            continue;
        }
        let fade = 1.0 - age / life;
        // Flames while it is young, then only smoke.
        if hash(1) < fade * if w.style == DEATH_COOKOFF { 0.9 } else { 0.5 } {
            let a = hash(2) * 6.28;
            puff(&assets.fire, at + Vec3::new(a.cos(), 0.0, a.sin()) * r * 0.35, Vec3::Y * (0.6 + hash(4)), 0.5 + hash(5) * 0.3, r * 0.3, r * 0.1);
        }
        if hash(6) < 0.35 + fade * 0.4 {
            let a = hash(7) * 6.28;
            puff(&assets.smoke, at + Vec3::new(a.cos(), 0.2, a.sin()) * r * 0.3, Vec3::new(0.15, 1.1 + hash(8) * 0.6, 0.1), 2.2 + hash(10) * 1.5, r * 0.35, r * (1.0 + fade));
        }
    }
    super::sound::play(&mut commands, sounds.as_deref(), heard);
}

pub fn update_fx(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Puff, &mut Transform)>, mut lights: Query<(Entity, &mut FlashLight, &mut PointLight)>) {
    let dt = time.delta_secs();
    for (e, mut p, mut t) in &mut q {
        if p.delay > 0.0 {
            p.delay -= dt;
            t.scale = Vec3::ZERO;
            continue;
        }
        p.life += dt;
        let k = p.life / p.max;
        if k >= 1.0 {
            commands.entity(e).despawn();
            continue;
        }
        if p.grav > 0.0 {
            p.vel.y -= p.grav * dt;
        }
        t.translation += p.vel * dt;
        if t.translation.y < p.floor {
            t.translation.y = p.floor;
            p.vel = Vec3::ZERO;
            p.spin = 0.0;
        }
        if p.spin > 0.0 {
            t.rotate_local(Quat::from_euler(EulerRot::XYZ, p.spin * dt, p.spin * 0.7 * dt, p.spin * 0.4 * dt));
        }
        // Grow, then collapse at the very end (flying chunks keep their size until they settle and go).
        let size = if p.grav > 0.0 && p.floor > f32::MIN && p.end >= 0.06 { p.start * (1.0 - k.powi(6)) } else { (p.start + (p.end - p.start) * k.sqrt()) * (1.0 - k.powi(4)) };
        t.scale = Vec3::new(size.max(0.001), (size * p.squash).max(0.001), size.max(0.001));
    }
    for (e, mut f, mut l) in &mut lights {
        f.0 += dt;
        if f.0 >= f.1 {
            commands.entity(e).despawn();
        } else {
            l.intensity *= 0.8;
        }
    }
}

/// Ultra effects of one event: billboard fire, smoke and dust (`smoke.rs`). Sparks, flying chunks,
/// the shock ring and the flash of light stay `spawn_fx`'s.
fn ultra_fx(commands: &mut Commands, sa: &SmokeAssets, map: &MapData, f: &Fx, wind: Vec3, n: u32) {
    let pos = f.pos.v();
    let s = f.size.max(0.1);
    let ground = map.height(pos.x, pos.z);
    let on_ground = pos.y - ground < 1.0 + s * 0.3;
    let salt = ((pos.x * 31.0 + pos.z * 17.0 + pos.y * 7.0) as i32 as u32).wrapping_mul(40503) ^ n.wrapping_mul(0x9E37_79B9);
    let hash = |k: u32| ((k.wrapping_add(salt).wrapping_mul(2654435761) ^ salt.rotate_left(13)).wrapping_mul(0x2C1B_3C6D) >> 8 & 0xFFFF) as f32 / 65535.0;
    let dir = |k: u32| {
        let a = hash(k) * std::f32::consts::TAU;
        Vec3::new(a.cos(), 0.0, a.sin())
    };
    let mut seed = 0u32;
    let mut put = |commands: &mut Commands, mat: &Handle<smoke::SmokeMaterial>, at: Vec3, b: Billow| {
        seed += 1;
        smoke::spawn(commands, sa, mat, at, b, salt.wrapping_add(seed * 7919));
    };
    match f.kind {
        FX_DEBRIS => {
            for k in 0..2 {
                let d = dir(k);
                put(commands, &sa.dust, pos + d * s * 0.3 + Vec3::Y * s * 0.2, Billow { drag: 1.5, lift: 0.1, wind: wind * 0.5, alpha: 0.8, ..Billow::new(d * 0.6 + Vec3::Y * 0.4, 1.4 + hash(k + 5) * 0.8, s * 0.4, s * 1.4) });
            }
        }
        FX_MUZZLE => {
            put(commands, &sa.flash, pos, Billow { drag: 0.0, ..Billow::new(Vec3::ZERO, 0.09, s * 0.9, s * 1.8) });
            if s > 0.25 {
                // A cloud of propellant smoke hanging at the muzzle.
                for k in 0..1 + (s * 2.0) as u32 {
                    let d = dir(k);
                    put(commands, &sa.muzzle, pos + d * s * 0.2, Billow { drag: 2.0, lift: 0.15, wind, alpha: 0.35 + hash(k + 3) * 0.2, ..Billow::new(d * s * 1.5 + Vec3::Y * 0.4, 1.2 + s * 0.6 + hash(k + 9) * 0.8, s * 0.45, s * (1.3 + hash(k + 11) * 0.6)) });
                }
            }
        }
        _ => {
            let death = f.kind == FX_DEATH;
            let big = s.clamp(0.3, 6.0);
            let root = big.sqrt();
            // The flash: a burst of light over the first frames.
            put(commands, &sa.flash, pos + Vec3::Y * s * 0.2, Billow { drag: 0.0, ..Billow::new(Vec3::ZERO, 0.12 + s * 0.015, s * 1.0, s * 2.4) });
            // The fireball: puffs thrown out, quickly braked, rising and cooling into smoke.
            let fires = 3 + (big * 1.5) as u32 + if death { 3 } else { 0 };
            for k in 0..fires.min(14) {
                let d = dir(k + 20);
                let up = 0.3 + hash(k + 21) * 0.9;
                let v = (d * (2.0 + hash(k + 22) * 3.0) + Vec3::Y * up * 3.0) * root;
                let at = pos + (d * 0.3 + Vec3::Y * 0.2) * s;
                put(commands, &sa.fire, at, Billow { drag: 4.5, lift: 1.6, wind: wind * 0.3, delay: hash(k + 23) * 0.05, ..Billow::new(v, (0.55 + hash(k + 24) * 0.4) * (0.8 + root * 0.25), s * 0.45, s * (1.0 + hash(k + 25) * 0.5)) });
            }
            // Smoke rolling up out of it.
            let smokes = 2 + (big * 0.8) as u32 + if death { 2 } else { 0 };
            for k in 0..smokes.min(8) {
                let d = dir(k + 40);
                let v = (d * (0.6 + hash(k + 41) * 1.6) + Vec3::Y * (1.2 + hash(k + 42) * 1.8)) * root;
                let at = pos + (d * 0.35 + Vec3::Y * 0.3) * s;
                let mat = if on_ground && k % 3 == 2 { &sa.dust } else { &sa.smoke };
                put(commands, mat, at, Billow { drag: 1.3, lift: 0.35, wind, delay: 0.05 + hash(k + 43) * 0.3, alpha: 0.5 + hash(k + 44) * 0.25, ..Billow::new(v, 2.0 + hash(k + 45) * 1.5 + s * 0.3, s * 0.4, s * (1.1 + hash(k + 46) * 0.6) + 0.3) });
            }
            if on_ground {
                // A skirt of dust thrown out low along the ground.
                for k in 0..(3 + (big * 0.8) as u32).min(7) {
                    let d = dir(k + 60);
                    let at = Vec3::new(pos.x, ground + s * 0.25, pos.z) + d * s * 0.4;
                    put(commands, &sa.dust, at, Billow { drag: 3.0, lift: 0.08, wind: wind * 0.6, alpha: 0.45 + hash(k + 61) * 0.2, ..Billow::new(d * (3.0 + hash(k + 62) * 3.0) * root + Vec3::Y * 0.3, 1.2 + hash(k + 63) * 1.0 + s * 0.15, s * 0.3, s * (0.9 + hash(k + 64) * 0.5)) });
                }
            }
            if death || s >= 3.0 {
                // A black column that keeps rising long after the blast, leaning with the wind.
                for k in 0..(2 + (big * 0.5) as u32).min(5) {
                    let d = dir(k + 80);
                    let at = pos + d * s * 0.2 + Vec3::Y * s * 0.3;
                    put(commands, &sa.soot, at, Billow { drag: 0.6, lift: 0.25, wind: wind * 1.3, delay: 0.2 + k as f32 * 0.4, alpha: 0.55, ..Billow::new(d * 0.2 + Vec3::Y * (1.0 + hash(k + 81)), 4.5 + hash(k + 82) * 2.5 + s * 0.3, s * 0.35, s * 1.3 + 0.8) });
                }
            }
        }
    }
}
