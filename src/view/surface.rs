//! Ground textures on the GPU: the layer textures (procedural, or `assets/textures/terrain/<kind>.png`),
//! the layer masks, the road field and the scorch map, bound to the terrain chunks' material
//! (`SurfaceMaterial`, shader `surface.wesl`). The data lives in `MapData` (`crate::surface`).
//!
//! Scorch marks are view-only: every blast near the ground darkens the scorch map a little
//! (`SurfaceView::burn`, called by `fx::spawn_fx`); marks stay for the rest of the game.
//! Tracks are view-only too: moving land units press their treads and feet into the track map
//! (`SurfaceView::track`, from `weather::lay_tracks`), which fades over the weather's `track_secs`.
//! The weather also wets the ground or covers it with snow (`SurfaceView::wet` / `snow`).
use crate::map::*;
use crate::surface::{kind, Kind, KINDS, MAX_LAYERS, MAX_ROAD_KINDS, SIDEWALK};
use bevy::asset::{embedded_asset, RenderAssetUsages};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};
use bevy::shader::ShaderRef;
use std::collections::HashMap;

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, SurfaceExt>;

/// Side of every layer texture in pixels.
const TEX: usize = 512;
/// Scorch map texels per world unit.
const BURN_PER_UNIT: f32 = 2.0;
/// Track map texels per world unit (at most `TRACK_MAX` across).
const TRACK_PER_UNIT: f32 = 2.0;
const TRACK_MAX: f32 = 4096.0;
/// Road field texels per world unit (the field is distance-like, so this can be coarse).
const ROAD_PER_UNIT: f32 = 1.0;

#[derive(Clone, Copy, Default, ShaderType, Debug)]
pub struct SurfaceParams {
    /// Size of the map in world units (x, z).
    pub world: Vec2,
    pub layers: u32,
    pub roads: u32,
    pub bump: f32,
    /// Tile size of every texture slot (layers, then road kinds), four per vector.
    pub scales: [Vec4; 5],
    /// Edge sharpness per road kind.
    pub road_soft: [Vec4; 2],
    /// Road slot of the sidewalks (kerbs along the roads beside them), 99 = none.
    pub sidewalk: u32,
    /// Road slot of the kind with lane markings (`Kind::lines`), 99 = none: they are painted on it only.
    pub marked: u32,
    /// Debug view (`LR_SURFACE_DEBUG`, see surface.wesl).
    pub debug: u32,
    /// 1 = cliffs on steep slopes, broad colour variation and a wet shoreline (`Settings::terrain_detail`).
    pub quality: u32,
    /// Sea level (the shoreline darkens just above it).
    pub water: f32,
    /// Weather: wet ground (0-1: darker, shinier) and snow cover (0-1).
    pub wet: f32,
    pub snow: f32,
    /// 1 = the land beyond the border (`terrain::Apron`): masks and roads mirrored at the border,
    /// fading from the textured ground into the mesh's blurred vertex colours over `fade` units.
    pub apron: u32,
    pub fade: f32,
    /// 1 = shading gets cheaper with distance (`Settings::terrain_lod`, see surface.wesl).
    pub lod: u32,
}

/// How far beyond the border the textured ground fades into the blurred land.
pub const APRON_FADE: f32 = 48.0;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SurfaceExt {
    #[uniform(100)]
    pub params: SurfaceParams,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    pub albedo: Handle<Image>,
    #[texture(103, dimension = "2d_array")]
    #[sampler(104)]
    pub masks: Handle<Image>,
    /// Layer 0 road kinds 1-4, layer 1 kinds 5-8, layer 2 centre lines (`MapData::centre_raster`): one
    /// texture, since OpenGL adapters allow only 16 sampled textures per stage and the terrain needed 18.
    #[texture(105, dimension = "2d_array")]
    #[sampler(106)]
    pub roads: Handle<Image>,
    #[texture(107)]
    #[sampler(108)]
    pub scorch: Handle<Image>,
    /// Tracks of units (`SurfaceView::track`).
    #[texture(109)]
    #[sampler(110)]
    pub tracks: Handle<Image>,
}

impl MaterialExtension for SurfaceExt {
    fn fragment_shader() -> ShaderRef {
        "embedded://longrange/view/surface.wesl".into()
    }
}

pub struct SurfacePlugin;
impl Plugin for SurfacePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "surface.wesl");
        app.add_plugins(MaterialPlugin::<SurfaceMaterial>::default());
        app.init_resource::<TextureCache>();
        app.add_systems(Update, surface_sync);
    }
}

/// Layer textures made so far (with all their mip levels), by kind id.
#[derive(Resource, Default)]
pub struct TextureCache(HashMap<String, std::sync::Arc<Vec<u8>>>);

/// The textures of the map on show, and what has to be sent to the GPU again.
#[derive(Resource)]
pub struct SurfaceView {
    pub material: Handle<SurfaceMaterial>,
    /// The same textures for the land beyond the border (`SurfaceParams::apron`).
    apron: Handle<SurfaceMaterial>,
    albedo: Handle<Image>,
    masks: Handle<Image>,
    roads: Handle<Image>,
    scorch: Handle<Image>,
    /// Scorch map on the CPU, four bytes per texel (0 = untouched): char (dark, strongest at the
    /// centre of a blast), churned earth (the ring round it: lighter than the char, darker than the ground)
    /// and rubble cover of a mound (blue; the ground under it is not charred).
    burn: Vec<u8>,
    /// Counts the uploads of the scorch map (materials sampling it refresh their bind group then).
    pub burn_gen: u32,
    /// Scorch texels across and deep.
    side: (usize, usize),
    burn_dirty: bool,
    burn_wait: f32,
    /// Layer kinds or scales changed: rebuild the layer textures.
    pub layers_dirty: bool,
    pub masks_dirty: bool,
    pub roads_dirty: bool,
    tracks: Handle<Image>,
    /// Track map on the CPU, one byte per texel (depth), `track_side` across and deep.
    track: Vec<u8>,
    track_side: (usize, usize),
    track_k: f32,
    /// Rows holding any track (the rest are skipped when tracks fade).
    track_rows: Vec<bool>,
    track_dirty: bool,
    track_wait: f32,
    /// Depth lost so far that has not made a whole step yet.
    track_fade: f32,
    /// Seconds a full-depth track takes to fade (the weather's `track_secs`).
    pub track_secs: f32,
    /// Weather: wet ground and snow cover (0-1), sent to the shader.
    pub wet: f32,
    pub snow: f32,
}

impl SurfaceView {
    /// The scorch map texture (char in red, singed churned earth in green, rubble mound cover in blue).
    pub fn scorch(&self) -> Handle<Image> {
        self.scorch.clone()
    }
    // rocks are kept off roads and sidewalks (`scatter_features`, `clear_features_on_roads`, `Road::reach`). **Scorch**: blasts and deaths near the
    // ground darken view-side map (`SurfaceView::burn` from `fx::spawn_fx`, also unseen ones), permanent, lost when the
    // view restarts. Channels: R char (darkest at centre, gradient), G singed ring round it (darker than
    // ground, lighter than char); grass shader reads same texture. B: rubble of a collapsed ruin's mound (`burn_mound`):
    // broken stone and brick dust, not char, so a mound reads as rubble and the ground round it stays as it is.
    // Editor: Ground section (layer list, kind, tile size, Auto paint by biome; Paint tool: left adds the
    // selected layer, right removes it, on layer 0 it clears all layers above; Road tool: left adds points, right finishes
    // or deletes road under pointer). `--generate` towns get paving/gravel around buildings and asphalt roads.
    /// Darkens the ground around `p` after a blast of size `size` (about its radius).
    pub fn burn(&mut self, p: Vec2, size: f32) {
        // A crater-like decal: char fading out from the middle over 0.65 of the reach, a ring of
        // singed thrown-out earth beyond it (darker than the ground, lighter than the char) (the shader breaks both edges up with noise).
        let r = (1.4 + size * 1.35).min(13.0);
        let strength = (0.35 + size * 0.12).min(0.85);
        let k = BURN_PER_UNIT;
        let (side, side_y) = (self.side.0 as i32, self.side.1 as i32);
        let (x0, x1) = (((p.x - r) * k).floor() as i32, ((p.x + r) * k).ceil() as i32);
        let (y0, y1) = (((p.y - r) * k).floor() as i32, ((p.y + r) * k).ceil() as i32);
        for y in y0.max(0)..=y1.min(side_y - 1) {
            for x in x0.max(0)..=x1.min(side - 1) {
                let q = Vec2::new((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
                // Lumpy outline: the reach varies with the angle round the centre.
                let a = (q.y - p.y).atan2(q.x - p.x);
                let lump = 1.0 + 0.22 * (a * 3.0 + p.x * 1.7).sin() + 0.12 * (a * 7.0 + p.y * 2.3).sin();
                let d = q.distance(p) / (r * lump);
                if d >= 1.0 {
                    continue;
                }
                let dc = d / 0.65;
                let char_f = if dc < 1.0 { (1.0 - dc * dc).powf(1.5) * strength } else { 0.0 };
                let ring_f = (-((d - 0.72) / 0.2).powi(2)).exp() * strength * 0.9 * (1.0 - d.powi(6));
                let k = (y as usize * self.side.0 + x as usize) * 4;
                for (j, f) in [(k, char_f), (k + 1, ring_f)] {
                    let c = &mut self.burn[j];
                    *c = (*c as f32 + (255.0 - *c as f32) * f).min(255.0) as u8;
                }
            }
        }
        self.burn_dirty = true;
    }

    /// Covers a rubble mound with rubble over the disc of radius `r` (blue channel: the shader shows broken
    /// stone and brick dust there), a soft edge. Leaves the char and the singed ring alone.
    pub fn burn_mound(&mut self, p: Vec2, r: f32) {
        let r = r.clamp(1.0, 14.0);
        let k = BURN_PER_UNIT;
        let (side, side_y) = (self.side.0 as i32, self.side.1 as i32);
        let (x0, x1) = (((p.x - r) * k).floor() as i32, ((p.x + r) * k).ceil() as i32);
        let (y0, y1) = (((p.y - r) * k).floor() as i32, ((p.y + r) * k).ceil() as i32);
        for y in y0.max(0)..=y1.min(side_y - 1) {
            for x in x0.max(0)..=x1.min(side - 1) {
                let q = Vec2::new((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
                let a = (q.y - p.y).atan2(q.x - p.x);
                let lump = 1.0 + 0.12 * (a * 3.0 + p.x * 1.7).sin() + 0.08 * (a * 7.0 + p.y * 2.3).sin();
                let d = q.distance(p) / (r * lump);
                if d >= 1.0 {
                    continue;
                }
                // A gradient reaching the whole way out (no plateau with a rim): ragged edge from the shader's noise.
                let f = (1.0 - d * d).powi(2) * 0.9;
                let c = &mut self.burn[(y as usize * self.side.0 + x as usize) * 4 + 2];
                *c = (*c as f32 + (255.0 - *c as f32) * f).min(255.0) as u8;
            }
        }
        self.burn_dirty = true;
    }

    /// Presses a track from `a` to `b` into the ground: a strip `half` wide on each side, `depth` (0-1)
    /// deep in the middle, softer at the edge. A deeper track already there stays.
    pub fn track(&mut self, a: Vec2, b: Vec2, half: f32, depth: f32) {
        let k = self.track_k;
        let half = half.max(0.5 / k);
        let (side, side_y) = (self.track_side.0 as i32, self.track_side.1 as i32);
        let (x0, x1) = (((a.x.min(b.x) - half) * k).floor() as i32, ((a.x.max(b.x) + half) * k).ceil() as i32);
        let (y0, y1) = (((a.y.min(b.y) - half) * k).floor() as i32, ((a.y.max(b.y) + half) * k).ceil() as i32);
        let ab = b - a;
        let len2 = ab.length_squared().max(1e-6);
        let v = depth.clamp(0.0, 1.0) * 255.0;
        for y in y0.max(0)..=y1.min(side_y - 1) {
            let mut any = false;
            for x in x0.max(0)..=x1.min(side - 1) {
                let q = Vec2::new((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
                let t = ((q - a).dot(ab) / len2).clamp(0.0, 1.0);
                let d = q.distance(a + ab * t) / half;
                if d >= 1.0 {
                    continue;
                }
                let f = (v * (1.0 - d * d)) as u8;
                let c = &mut self.track[y as usize * self.track_side.0 + x as usize];
                if f > *c {
                    *c = f;
                    any = true;
                }
            }
            if any {
                self.track_rows[y as usize] = true;
                self.track_dirty = true;
            }
        }
    }

    /// Fades every track by `secs` of time.
    fn fade_tracks(&mut self, secs: f32) {
        self.track_fade += 255.0 * secs / self.track_secs.max(1.0);
        let step = self.track_fade.floor();
        if step < 1.0 {
            return;
        }
        self.track_fade -= step;
        let step = step.min(255.0) as u8;
        let w = self.track_side.0;
        for (y, live) in self.track_rows.iter_mut().enumerate().filter(|(_, l)| **l) {
            let mut left = false;
            for c in &mut self.track[y * w..(y + 1) * w] {
                *c = c.saturating_sub(step);
                left |= *c > 0;
            }
            *live = left;
            self.track_dirty = true;
        }
    }
}

/// Texture slots: the layers first, then one per road kind.
fn slots(map: &MapData) -> (Vec<(String, f32)>, Vec<String>) {
    let layers: Vec<(String, f32)> = if map.layers.is_empty() { vec![("grass".into(), 0.0)] } else { map.layers.iter().take(MAX_LAYERS).map(|l| (l.kind.clone(), l.scale)).collect() };
    (layers, map.road_kinds())
}

fn params(map: &MapData) -> SurfaceParams {
    let (layers, roads) = slots(map);
    let mut scales = [Vec4::splat(8.0); 5];
    let all: Vec<f32> = layers.iter().map(|(k, s)| if *s > 0.0 { *s } else { kind(k).map_or(8.0, |k| k.scale) }).chain(roads.iter().map(|k| kind(k).map_or(6.0, |k| k.scale))).collect();
    for (i, s) in all.iter().enumerate().take(20) {
        scales[i / 4][i % 4] = *s;
    }
    let mut road_soft = [Vec4::splat(2.4); 2];
    for (i, k) in roads.iter().enumerate().take(MAX_ROAD_KINDS) {
        road_soft[i / 4][i % 4] = if kind(k).map_or(false, |k| k.hard) { 7.0 } else { 2.4 };
    }
    let sidewalk = roads.iter().position(|k| k == SIDEWALK).map_or(99, |i| i as u32);
    let marked = roads.iter().position(|k| kind(k).is_some_and(|k| k.lines)).map_or(99, |i| i as u32);
    let debug = std::env::var("LR_SURFACE_DEBUG").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    SurfaceParams { world: Vec2::new(map.world_x().max(1.0), map.world_z().max(1.0)), layers: layers.len() as u32, roads: roads.len() as u32, bump: 0.05, scales, road_soft, sidewalk, marked, debug, quality: 1, water: map.water, wet: 0.0, snow: 0.0, apron: 0, fade: APRON_FADE, lod: 1 }
}

fn sampler(repeat: bool, aniso: bool) -> ImageSampler {
    let mut d = ImageSamplerDescriptor::linear();
    let mode = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    d.address_mode_u = mode;
    d.address_mode_v = mode;
    if aniso {
        d.set_anisotropic_filter(8);
    }
    ImageSampler::Descriptor(d)
}

fn array_view() -> Option<TextureViewDescriptor<'static>> {
    Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() })
}

/// The layer textures of all slots as one array texture with mip levels. Padded with spare
/// copies for wgpu's OpenGL backend: it cannot view a single-layer texture as an array, and it
/// makes textures of 6, 12... layers cube maps (the terrain then sampled black).
fn albedo_image(map: &MapData, cache: &mut TextureCache) -> Image {
    let (layers, roads) = slots(map);
    let mut ids: Vec<String> = layers.into_iter().map(|(k, _)| k).chain(roads).collect();
    while ids.len() < 2 || ids.len() % 6 == 0 {
        ids.push(ids[0].clone());
    }
    let mut data = vec![];
    for id in &ids {
        let chain = cache.0.entry(id.clone()).or_insert_with(|| std::sync::Arc::new(with_mips(&layer_pixels(id), TEX))).clone();
        data.extend_from_slice(&chain);
    }
    let mut img = Image::new_uninit(Extent3d { width: TEX as u32, height: TEX as u32, depth_or_array_layers: ids.len() as u32 }, TextureDimension::D2, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    img.data = Some(data);
    img.texture_descriptor.mip_level_count = mip_count(TEX);
    img.texture_view_descriptor = array_view();
    img.sampler = sampler(true, true);
    img
}

/// Layer masks 1..8 as a two-layer RGBA array (layer 0 holds masks 1-4, layer 1 masks 5-8).
fn mask_image(map: &MapData) -> Image {
    let (n, ny) = (map.nx.max(1), map.ny.max(1));
    let cells = n * ny;
    let mut data = vec![0u8; cells * 8];
    for l in 1..map.layers.len().min(MAX_LAYERS) {
        let (plane, ch) = ((l - 1) / 4, (l - 1) % 4);
        let src = &map.masks[((l - 1) * cells).min(map.masks.len())..(l * cells).min(map.masks.len())];
        for (i, v) in src.iter().enumerate() {
            data[plane * cells * 4 + i * 4 + ch] = *v;
        }
    }
    let mut img = Image::new(Extent3d { width: n as u32, height: ny as u32, depth_or_array_layers: 2 }, TextureDimension::D2, data, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    img.texture_view_descriptor = array_view();
    img.sampler = sampler(false, false);
    img
}

/// Centre-line texels per world unit: the offset is linear across a texel, so 1 is exact enough.
const CENTRE_PER_UNIT: f32 = 1.0;

/// The road field (kinds 1-4, kinds 5-8) and the centre lines as a three-layer RGBA array.
fn road_image(map: &MapData) -> Image {
    let ((side, side_y), px) = map.road_raster(ROAD_PER_UNIT);
    let ((cs, cs_y), cpx) = map.centre_raster(CENTRE_PER_UNIT);
    let n = side * side_y;
    let mut data = Vec::with_capacity(n * 12);
    for h in 0..2 {
        data.extend(px.iter().flat_map(|p| p[h * 4..h * 4 + 4].iter().copied()));
    }
    if (cs, cs_y) == (side, side_y) {
        data.extend(cpx.concat());
    } else {
        // No marked roads: the raster is one texel; the layers must all be the same size.
        data.resize(n * 12, 0);
    }
    let mut img = Image::new(Extent3d { width: side as u32, height: side_y as u32, depth_or_array_layers: 3 }, TextureDimension::D2, data, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    img.texture_view_descriptor = array_view();
    img.sampler = sampler(false, false);
    img
}

fn track_image(side: (usize, usize), track: &[u8]) -> Image {
    let mut img = Image::new(Extent3d { width: side.0 as u32, height: side.1 as u32, depth_or_array_layers: 1 }, TextureDimension::D2, track.to_vec(), TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
    img.sampler = sampler(false, false);
    img
}

fn scorch_image(side: (usize, usize), burn: &[u8]) -> Image {
    let mut img = Image::new(Extent3d { width: side.0 as u32, height: side.1 as u32, depth_or_array_layers: 1 }, TextureDimension::D2, burn.to_vec(), TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    img.sampler = sampler(false, false);
    img
}

impl SurfaceView {
    fn new(map: &MapData, images: &mut Assets<Image>, mats: &mut Assets<SurfaceMaterial>, cache: &mut TextureCache) -> SurfaceView {
        let side = (((map.world_x() * BURN_PER_UNIT).round() as usize).max(1), ((map.world_z() * BURN_PER_UNIT).round() as usize).max(1));
        let burn = vec![0u8; side.0 * side.1 * 4];
        let albedo = images.add(albedo_image(map, cache));
        let masks = images.add(mask_image(map));
        let roads = images.add(road_image(map));
        let scorch = images.add(scorch_image(side, &burn));
        let track_k = TRACK_PER_UNIT.min(TRACK_MAX / map.world_x().max(map.world_z()).max(1.0));
        let track_side = (((map.world_x() * track_k).round() as usize).max(1), ((map.world_z() * track_k).round() as usize).max(1));
        let track = vec![0u8; track_side.0 * track_side.1];
        let tracks = images.add(track_image(track_side, &track));
        let material = mats.add(ExtendedMaterial {
            base: StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, ..default() },
            extension: SurfaceExt { params: params(map), albedo: albedo.clone(), masks: masks.clone(), roads: roads.clone(), scorch: scorch.clone(), tracks: tracks.clone() },
        });
        let mut ext = mats.get(&material).unwrap().clone();
        ext.extension.params.apron = 1;
        let apron = mats.add(ext);
        SurfaceView {
            material,
            apron,
            albedo,
            masks,
            roads,
            scorch,
            burn,
            burn_gen: 0,
            side,
            burn_dirty: false,
            burn_wait: 0.0,
            layers_dirty: false,
            masks_dirty: false,
            roads_dirty: false,
            tracks,
            track_rows: vec![false; track_side.1],
            track,
            track_side,
            track_k,
            track_dirty: false,
            track_wait: 0.0,
            track_fade: 0.0,
            track_secs: 90.0,
            wet: 0.0,
            snow: 0.0,
        }
    }
}

/// Gives new terrain chunks the ground material (making the textures for a new map) and sends
/// changed masks, roads, layers and scorch marks to the GPU.
#[allow(clippy::too_many_arguments)]
fn surface_sync(
    mut commands: Commands,
    map: Option<Res<MapData>>,
    view: Option<ResMut<SurfaceView>>,
    bare: Query<Entity, (With<super::terrain::TerrainChunk>, Without<MeshMaterial3d<SurfaceMaterial>>)>,
    bare_apron: Query<Entity, (With<super::terrain::Apron>, Without<MeshMaterial3d<SurfaceMaterial>>)>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<SurfaceMaterial>>,
    mut cache: ResMut<TextureCache>,
    time: Res<Time>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    let Some(map) = map else { return };
    let quality = settings.as_ref().map_or(1, |s| s.terrain_detail as u32);
    let lod = settings.as_ref().map_or(1, |s| s.terrain_lod as u32);
    if !bare.is_empty() {
        // A new scene (game start, or the editor respawned it): textures for this map.
        let v = SurfaceView::new(&map, &mut images, &mut mats, &mut cache);
        for e in &bare {
            commands.entity(e).insert(MeshMaterial3d(v.material.clone()));
        }
        for e in &bare_apron {
            commands.entity(e).insert(MeshMaterial3d(v.apron.clone()));
        }
        commands.insert_resource(v);
        return;
    }
    let Some(mut v) = view else { return };
    let v = &mut *v;
    for e in &bare_apron {
        commands.entity(e).insert(MeshMaterial3d(v.apron.clone()));
    }
    let mut touched = false;
    if mats.get(&v.material).is_some_and(|m| m.extension.params.quality != quality || m.extension.params.lod != lod || m.extension.params.wet != v.wet || m.extension.params.snow != v.snow) {
        touched = true;
    }
    v.track_wait -= time.delta_secs();
    if v.track_wait <= 0.0 {
        // Tracks fade and new ones show twice a second.
        v.fade_tracks(0.5 - v.track_wait.min(0.0));
        v.track_wait = 0.5;
        if v.track_dirty {
            let _ = images.insert(&v.tracks, track_image(v.track_side, &v.track));
            v.track_dirty = false;
            touched = true;
        }
    }
    if v.layers_dirty || v.roads_dirty {
        // Road kinds are texture slots too.
        let _ = images.insert(&v.albedo, albedo_image(&map, &mut cache));
        v.layers_dirty = false;
        touched = true;
    }
    if v.roads_dirty {
        let _ = images.insert(&v.roads, road_image(&map));
        v.roads_dirty = false;
    }
    if v.masks_dirty {
        let _ = images.insert(&v.masks, mask_image(&map));
        v.masks_dirty = false;
        touched = true;
    }
    v.burn_wait -= time.delta_secs();
    if v.burn_dirty && v.burn_wait <= 0.0 {
        // A few uploads a second are plenty for marks that only ever grow.
        let _ = images.insert(&v.scorch, scorch_image(v.side, &v.burn));
        v.burn_dirty = false;
        v.burn_gen = v.burn_gen.wrapping_add(1);
        v.burn_wait = 0.3;
        touched = true;
    }
    if touched {
        // The material's bind group points at the old textures until the material changes too.
        for (h, apron) in [(&v.material, 0), (&v.apron, 1)] {
            if let Some(mut m) = mats.get_mut(h) {
                m.extension.params = params(&map);
                m.extension.params.quality = quality;
                m.extension.params.lod = lod;
                m.extension.params.wet = v.wet;
                m.extension.params.snow = v.snow;
                m.extension.params.apron = apron;
            }
        }
    }
}

// --- average colours (minimap, lobby picture, the land beyond the border)

/// The ground's colour without texture detail: the layers' average colours blended by mask, and
/// the roads. Linear RGB, as bright as the textured ground on average.
pub struct Tint {
    colors: Vec<[f32; 3]>,
    road_colors: Vec<[f32; 3]>,
    /// Texels across and deep of `roads` (0 without roads).
    road_side: (usize, usize),
    roads: Vec<[u8; MAX_ROAD_KINDS]>,
}

fn kind_color(id: &str) -> [f32; 3] {
    kind(id).map_or([0.3, 0.3, 0.3], |k| k.color)
}

impl Tint {
    pub fn new(map: &MapData) -> Tint {
        let (side, roads) = if map.roads.is_empty() { ((0, 0), vec![]) } else { map.road_raster(0.5) };
        Tint { colors: slots(map).0.iter().map(|(k, _)| kind_color(k)).collect(), road_colors: map.road_kinds().iter().map(|k| kind_color(k)).collect(), road_side: side, roads }
    }
    pub fn color(&self, map: &MapData, x: f32, z: f32) -> [f32; 3] {
        let mut c = self.colors[0];
        let p = v2(x, z);
        for (i, lc) in self.colors.iter().enumerate().skip(1) {
            let m = map.mask_at(i, p);
            if m > 0.0 {
                let t = ((m - 0.5) * 2.6 + 0.5).clamp(0.0, 1.0);
                c = std::array::from_fn(|j| c[j] + (lc[j] - c[j]) * t);
            }
        }
        let (side, side_y) = self.road_side;
        if side > 0 && side_y > 0 {
            // Texels per world unit, as `road_raster` was asked for.
            let k = side as f32 / map.world_x().max(1.0);
            let (rx, ry) = (((x.max(0.0) * k) as usize).min(side - 1), ((z.max(0.0) * k) as usize).min(side_y - 1));
            let r = self.roads[ry * side + rx];
            for (i, rc) in self.road_colors.iter().enumerate() {
                let t = ((r[i] as f32 / 255.0 - 0.5) * 4.0 + 0.5).clamp(0.0, 1.0);
                c = std::array::from_fn(|j| c[j] + (rc[j] - c[j]) * t);
            }
        }
        c
    }
}

// --- procedural layer textures

fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ s.wrapping_mul(0xcb1a_b31f).wrapping_add(0x9e37_79b9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xFF_FFFF) as f32 / 16_777_216.0
}

/// Value noise that tiles over the unit square with `p` lattice cells per side.
fn vnoise(u: f32, v: f32, p: i32, s: u32) -> f32 {
    let (x, y) = (u * p as f32, v * p as f32);
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let w = |a: i32| a.rem_euclid(p);
    let a = hash(w(xi), w(yi), s);
    let b = hash(w(xi + 1), w(yi), s);
    let c = hash(w(xi), w(yi + 1), s);
    let d = hash(w(xi + 1), w(yi + 1), s);
    a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}

/// Tileable fractal noise in about [0, 1].
fn tfbm(u: f32, v: f32, p: i32, octaves: u32, s: u32) -> f32 {
    let (mut acc, mut amp, mut norm) = (0.0, 1.0, 0.0);
    for o in 0..octaves {
        acc += vnoise(u, v, p << o, s.wrapping_add(o * 101)) * amp;
        norm += amp;
        amp *= 0.5;
    }
    acc / norm
}

/// Tileable cell noise: distances to the nearest and second nearest feature point (in cells)
/// and an id of the nearest one's cell.
fn worley(u: f32, v: f32, p: i32, s: u32) -> (f32, f32, u32) {
    let (x, y) = (u * p as f32, v * p as f32);
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (mut f1, mut f2, mut id) = (9.0f32, 9.0f32, 0u32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (xi + dx, yi + dy);
            let (wx, wy) = (cx.rem_euclid(p), cy.rem_euclid(p));
            let px = cx as f32 + hash(wx, wy, s);
            let py = cy as f32 + hash(wx, wy, s + 1);
            let d = ((px - x) * (px - x) + (py - y) * (py - y)).sqrt();
            if d < f1 {
                f2 = f1;
                f1 = d;
                id = (wy * p + wx) as u32;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f1, f2, id)
}

fn sm(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn mul(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// Colour (linear RGB) and height (0..1) of kind `k` at tile position (u, v), pixel (px, py).
fn texel(k: &Kind, u: f32, v: f32, px: i32, py: i32) -> ([f32; 3], f32) {
    let base = k.color;
    let grain = hash(px, py, 7);
    let tau = std::f32::consts::TAU;
    match k.id {
        "grass" | "meadow" => {
            let n = tfbm(u, v, 8, 3, 1);
            let blades = vnoise(u, v, 160, 2) * 0.6 + vnoise(u, v, 320, 3) * 0.4;
            // Tufts about half a unit across: the detail that still shows at play distance.
            let clump = vnoise(u, v, 20, 5) * 0.5 + vnoise(u, v, 44, 6) * 0.5;
            let dry = sm(0.5, 0.8, tfbm(u, v, 10, 3, 4)) * if k.id == "meadow" { 0.8 } else { 0.35 };
            let yellow = [base[0] * 1.7 + 0.05, base[1] * 1.15 + 0.01, base[2] * 0.8];
            let c = mix3(base, yellow, dry);
            let kk = 0.72 + 0.3 * n + 0.45 * (clump - 0.5) + 0.35 * (blades - 0.5) + 0.1 * (grain - 0.5);
            (mul(c, kk), (0.3 * n + 0.4 * clump + 0.3 * blades).clamp(0.0, 1.0))
        }
        "forest_floor" => {
            let n = tfbm(u, v, 8, 3, 11);
            let (f1, _, id) = worley(u, v, 40, 12);
            let r = 0.3 + 0.35 * hash(id as i32, 4, 14);
            let leaf = sm(r, r - 0.25, f1);
            let tone = hash(id as i32, 3, 13);
            let leafc = mix3([base[0] * 1.8, base[1] * 1.1, base[2] * 0.7], [base[0] * 0.9, base[1] * 1.5, base[2] * 0.9], tone);
            let c = mix3(mul(base, 0.6), leafc, leaf);
            (mul(c, 0.8 + 0.4 * n), (leaf * 0.6 + n * 0.4).clamp(0.0, 1.0))
        }
        "dirt" | "dirt_road" => {
            let n = tfbm(u, v, 5, 5, 21);
            let (f1, _, id) = worley(u, v, if k.id == "dirt" { 18 } else { 12 }, 22);
            let size = 0.12 + 0.22 * hash(id as i32, 3, 25);
            let pebble = sm(size + 0.08, size - 0.04, f1) * (hash(id as i32, 1, 23) > if k.id == "dirt" { 0.4 } else { 0.75 }) as u8 as f32;
            // Pebbles in the ground's own hues, some lighter, some darker.
            let stone = mul(mix3(base, [0.30, 0.28, 0.25], 0.5), 0.65 + 0.7 * hash(id as i32, 2, 24));
            let c = mix3(mul(base, 0.72 + 0.45 * n + 0.1 * (grain - 0.5)), stone, pebble * 0.6);
            (c, (0.45 * n + 0.55 * pebble).clamp(0.0, 1.0))
        }
        "mud" => {
            let n = tfbm(u, v, 6, 4, 31);
            let wet = sm(0.5, 0.3, n);
            let c = mul(base, (0.8 + 0.4 * n + 0.06 * (grain - 0.5)) * (1.0 - 0.35 * wet));
            (c, n)
        }
        "sand" => {
            let n = tfbm(u, v, 6, 4, 41);
            let c = mul(base, 0.86 + 0.25 * n + 0.14 * (grain - 0.5));
            (c, (0.65 * n + 0.35 * grain).clamp(0.0, 1.0))
        }
        "dunes" => {
            let warp = tfbm(u, v, 2, 3, 51);
            let ripple = 0.5 + 0.5 * (tau * (v * 7.0 + u * 2.0 + warp * 1.6)).sin();
            let n = tfbm(u, v, 6, 4, 52);
            let c = mul(base, 0.82 + 0.2 * ripple + 0.12 * n + 0.1 * (grain - 0.5));
            (c, (ripple * 0.65 + n * 0.35).clamp(0.0, 1.0))
        }
        "cracked" => {
            let n = tfbm(u, v, 4, 4, 61);
            let (f1, f2, id) = worley(u, v, 9, 62);
            let edge = f2 - f1;
            let crack = sm(0.09, 0.025, edge);
            let plate = 0.88 + 0.24 * hash(id as i32, 5, 63);
            let c = mul(base, plate * (0.85 + 0.25 * n + 0.06 * (grain - 0.5)) * (1.0 - 0.4 * crack));
            (c, ((1.0 - crack) * (0.55 + 0.45 * sm(0.0, 0.5, edge))).clamp(0.0, 1.0))
        }
        "snow" => {
            let n = tfbm(u, v, 6, 4, 71);
            let sparkle = (grain > 0.985) as u8 as f32 * 0.08;
            let c = mul(base, 0.9 + 0.12 * n + sparkle);
            (mix3(c, [base[0] * 0.85, base[1] * 0.9, base[2] * 1.0], sm(0.45, 0.3, n)), n)
        }
        "ice" => {
            let n = tfbm(u, v, 6, 4, 81);
            let (_, f2_f1, _) = { let (a, b, c) = worley(u, v, 5, 82); (a, b - a, c) };
            let line = sm(0.04, 0.0, f2_f1) * 0.5;
            let c = mix3(mul(base, 0.85 + 0.25 * n), [0.85, 0.9, 0.95], line);
            (c, (0.5 + 0.3 * n - 0.2 * line).clamp(0.0, 1.0))
        }
        "stone" => {
            let n = tfbm(u, v, 6, 4, 91);
            let ridge = 1.0 - (2.0 * tfbm(u, v, 6, 4, 92) - 1.0).abs();
            let strata = 0.5 + 0.5 * (tau * (v * 5.0 + n * 1.5)).sin();
            let mut c = mul(base, 0.62 + 0.5 * n + 0.12 * strata + 0.08 * (grain - 0.5));
            c = mul(c, 1.0 - 0.55 * sm(0.86, 0.97, ridge));
            let lichen = sm(0.62, 0.72, tfbm(u, v, 8, 3, 93)) * 0.4;
            c = mix3(c, [0.20, 0.22, 0.10], lichen);
            (c, (0.6 * n + 0.4 * (1.0 - ridge)).clamp(0.0, 1.0))
        }
        "gravel" => {
            let (f1, f2, id) = worley(u, v, 26, 101);
            // Rounded stones: dark where two stones meet and towards each stone's rim.
            let stone = sm(0.0, 0.2, f2 - f1) * sm(0.85, 0.35, f1);
            let tone = 0.7 + 0.6 * hash(id as i32, 7, 102);
            let warm = hash(id as i32, 8, 103);
            let c = mix3(mul(base, tone), mul([base[0] * 1.1, base[1], base[2] * 0.85], tone), warm);
            (mul(c, 0.45 + 0.55 * stone), (stone * (1.0 - f1 * 0.7)).clamp(0.0, 1.0))
        }
        "paving" => {
            // Slabs in offset rows, four by four per tile, with dark joints.
            let (gx, gy) = (u * 4.0, v * 4.0);
            let row = gy.floor();
            let gx = gx + if row as i32 % 2 == 1 { 0.5 } else { 0.0 };
            let (fx, fy) = (gx - gx.floor(), gy - row);
            let joint = sm(0.05, 0.015, fx.min(1.0 - fx).min(fy).min(1.0 - fy));
            let slab = hash((gx.floor() as i32).rem_euclid(4), row as i32, 111);
            let n = tfbm(u, v, 6, 4, 112);
            let c = mul(base, (0.85 + 0.2 * slab + 0.18 * (n - 0.5) + 0.08 * (grain - 0.5)) * (1.0 - 0.6 * joint));
            (c, ((1.0 - joint) * (0.6 + 0.3 * n)).clamp(0.0, 1.0))
        }
        "asphalt" => {
            let n = tfbm(u, v, 8, 3, 121);
            let speck = (grain > 0.9) as u8 as f32 * 0.6;
            let c = mul(base, 0.85 + 0.3 * (grain - 0.5) + 0.25 * (n - 0.5) + speck);
            (c, (0.5 * grain + 0.5 * n).clamp(0.0, 1.0))
        }
        "asphalt_worn" => {
            // Old, sun-bleached asphalt: darker rectangular repair patches, a few thin cracks, loose grit.
            let n = tfbm(u, v, 8, 3, 141);
            let (gx, gy) = (u * 5.0, v * 5.0);
            let (ix, iy) = (gx.floor() as i32, gy.floor() as i32);
            let (fx, fy) = (gx - ix as f32, gy - iy as f32);
            let r = |j: u32| hash(ix.rem_euclid(5), iy.rem_euclid(5), 140 + j);
            let (x0, y0) = (r(1) * 0.4, r(2) * 0.4);
            let (x1, y1) = (x0 + 0.25 + r(3) * 0.35, y0 + 0.2 + r(4) * 0.3);
            let inside = sm(0.0, 0.01, (fx - x0).min(x1 - fx).min(fy - y0).min(y1 - fy));
            let patch = inside * (r(5) > 0.55) as u8 as f32;
            let (c1, c2, _) = worley(u, v, 10, 144);
            let crack = sm(0.035, 0.008, c2 - c1) * sm(0.45, 0.6, tfbm(u, v, 4, 2, 145)) * (1.0 - patch);
            let speck = (grain > 0.92) as u8 as f32 * 0.5;
            let k = (0.92 + 0.3 * (grain - 0.5) + 0.3 * (n - 0.5) + speck) * (1.0 - 0.3 * patch) * (1.0 - 0.5 * crack);
            (mul(base, k), ((0.45 * grain + 0.55 * n) * (1.0 - 0.6 * crack) * (1.0 - 0.3 * patch)).clamp(0.0, 1.0))
        }
        "cobble" => {
            // Setts in offset rows, eight rows per tile, rounded and each its own shade, sandy joints.
            let (gx, gy) = (u * 6.0, v * 8.0);
            let row = gy.floor();
            let gx = gx + hash((row as i32).rem_euclid(8), 0, 151);
            let (fx, fy) = (gx - gx.floor(), gy - row);
            let e = (fx.min(1.0 - fx) * 8.0 / 6.0).min(fy.min(1.0 - fy));
            let stone = sm(0.0, 0.2, e);
            let id = ((gx.floor() as i32).rem_euclid(6), (row as i32).rem_euclid(8));
            let tone = 0.65 + 0.7 * hash(id.0, id.1, 152);
            let warm = hash(id.0, id.1, 153);
            let n = tfbm(u, v, 12, 3, 154);
            let joint = [0.16, 0.14, 0.11];
            let sett = mix3(mul(base, tone), mul([base[0] * 1.2, base[1], base[2] * 0.75], tone), warm * 0.7);
            (mix3(joint, mul(sett, 0.8 + 0.4 * n), sm(0.0, 0.07, e)), (stone * (0.75 + 0.25 * n)).clamp(0.0, 1.0))
        }
        "concrete" => {
            // Road slabs, two across and three along a tile, with tar-filled joints and odd cracks.
            let (gx, gy) = (u * 2.0, v * 3.0);
            let (fx, fy) = (gx - gx.floor(), gy - gy.floor());
            let joint = sm(0.018, 0.006, (fx.min(1.0 - fx) * 2.0 / 3.0).min(fy.min(1.0 - fy)));
            let slab = hash(gx.floor() as i32, gy.floor() as i32, 161);
            let n = tfbm(u, v, 8, 4, 162);
            let (c1, c2, _) = worley(u, v, 7, 163);
            let crack = sm(0.02, 0.005, c2 - c1) * (slab > 0.7) as u8 as f32;
            let k = (0.86 + 0.22 * slab + 0.22 * (n - 0.5) + 0.08 * (grain - 0.5)) * (1.0 - 0.55 * joint) * (1.0 - 0.3 * crack);
            (mul(base, k), ((1.0 - joint) * (0.55 + 0.35 * n) * (1.0 - 0.5 * crack)).clamp(0.0, 1.0))
        }
        "sidewalk" => {
            // Small square tiles, six by six per tile, with light joints and a little wear.
            let (gx, gy) = (u * 6.0, v * 6.0);
            let (fx, fy) = (gx - gx.floor(), gy - gy.floor());
            let joint = sm(0.05, 0.02, fx.min(1.0 - fx).min(fy).min(1.0 - fy));
            let tile = hash(gx.floor() as i32, gy.floor() as i32, 171);
            let n = tfbm(u, v, 6, 4, 172);
            let k = (0.9 + 0.14 * tile + 0.2 * (n - 0.5) + 0.08 * (grain - 0.5)) * (1.0 - 0.35 * joint);
            (mul(base, k), ((1.0 - joint) * (0.6 + 0.3 * n)).clamp(0.0, 1.0))
        }
        _ => {
            let n = tfbm(u, v, 4, 4, 131);
            (mul(base, 0.8 + 0.4 * n), n)
        }
    }
}

fn to_srgb(l: f32) -> u8 {
    let l = l.clamp(0.0, 1.0);
    let e = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    (e * 255.0).round() as u8
}

/// RGBA (sRGB colour, height in alpha) of a layer texture: `assets/textures/terrain/<id>.png`
/// if there is one (its alpha, or else its brightness, is the height), else made here.
fn layer_pixels(id: &str) -> Vec<u8> {
    let file = crate::data::asset_root().join("textures").join("terrain").join(format!("{id}.png"));
    if let Ok(img) = image::open(&file) {
        let has_alpha = img.color().has_alpha();
        let img = image::imageops::resize(&img.into_rgba8(), TEX as u32, TEX as u32, image::imageops::FilterType::Triangle);
        let mut px = img.into_raw();
        if !has_alpha {
            for p in px.chunks_exact_mut(4) {
                p[3] = ((p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10) as u8;
            }
        }
        return px;
    }
    let k = kind(id).unwrap_or(&KINDS[0]);
    let mut px = Vec::with_capacity(TEX * TEX * 4);
    for y in 0..TEX {
        for x in 0..TEX {
            let (u, v) = ((x as f32 + 0.5) / TEX as f32, (y as f32 + 0.5) / TEX as f32);
            let (c, h) = texel(k, u, v, x as i32, y as i32);
            px.extend_from_slice(&[to_srgb(c[0]), to_srgb(c[1]), to_srgb(c[2]), (h.clamp(0.0, 1.0) * 255.0).round() as u8]);
        }
    }
    px
}

fn mip_count(side: usize) -> u32 {
    usize::BITS - side.leading_zeros()
}

/// The image followed by all its mip levels (2x2 box filter, colour averaged in linear light).
fn with_mips(px: &[u8], side: usize) -> Vec<u8> {
    let lin: Vec<f32> = (0..256).map(|v| {
        let e = v as f32 / 255.0;
        if e <= 0.04045 { e / 12.92 } else { ((e + 0.055) / 1.055).powf(2.4) }
    }).collect();
    let mut out = px.to_vec();
    let mut cur: Vec<[f32; 4]> = px.chunks_exact(4).map(|p| [lin[p[0] as usize], lin[p[1] as usize], lin[p[2] as usize], p[3] as f32 / 255.0]).collect();
    let mut s = side;
    while s > 1 {
        let h = s / 2;
        let mut next = vec![[0f32; 4]; h * h];
        for y in 0..h {
            for x in 0..h {
                let mut acc = [0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = cur[(y * 2 + dy) * s + x * 2 + dx];
                    for i in 0..4 {
                        acc[i] += p[i] * 0.25;
                    }
                }
                next[y * h + x] = acc;
            }
        }
        for p in &next {
            out.extend_from_slice(&[to_srgb(p[0]), to_srgb(p[1]), to_srgb(p[2]), (p[3] * 255.0).round() as u8]);
        }
        cur = next;
        s = h;
    }
    out
}

/// Average colour of a kind's texture as it is drawn (for checking the `KINDS` table).
pub fn measured_color(id: &str) -> [f32; 3] {
    let px = layer_pixels(id);
    let lin = |e: u8| {
        let e = e as f32 / 255.0;
        if e <= 0.04045 { e / 12.92 } else { ((e + 0.055) / 1.055).powf(2.4) }
    };
    let mut acc = [0f64; 3];
    for p in px.chunks_exact(4) {
        for i in 0..3 {
            acc[i] += lin(p[i]) as f64;
        }
    }
    let n = (px.len() / 4) as f64;
    [(acc[0] / n) as f32, (acc[1] / n) as f32, (acc[2] / n) as f32]
}

/// Every kind's texture side by side (`--ground out.png`): 4 per row, 256 px each.
pub fn ground_sheet(out: &std::path::Path) -> Result<(), String> {
    let cell = 256u32;
    let cols = 4u32;
    let rows = (KINDS.len() as u32).div_ceil(cols);
    let mut img = image::RgbaImage::new(cell * cols, cell * rows);
    for (i, k) in KINDS.iter().enumerate() {
        let px = layer_pixels(k.id);
        let (ox, oy) = ((i as u32 % cols) * cell, (i as u32 / cols) * cell);
        for y in 0..cell {
            for x in 0..cell {
                let j = ((y * 2) as usize * TEX + (x * 2) as usize) * 4;
                img.put_pixel(ox + x, oy + y, image::Rgba([px[j], px[j + 1], px[j + 2], 255]));
            }
        }
    }
    img.save(out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::{Biome, BIOMES};

    /// Layers, masks and roads survive saving and loading; every biome paints something.
    /// With `LR_SURFACE_OUT=<dir>` the minimap picture of each biome is written there.
    #[test]
    fn save_load_and_biomes() {
        let dir = std::env::temp_dir().join(format!("lr_surface_test_{}", std::process::id()));
        let mut m = MapData::generate(96, 7, 4);
        assert!(!m.roads.is_empty(), "random maps get tracks");
        m.paint_ground(Biome::Desert);
        let l = m.layer_of("paving").unwrap();
        assert!(m.paint_mask(l, m.center(), 10.0, 1.0, 1.0));
        m.save(&dir).unwrap();
        let back = MapData::load(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.layers, m.layers);
        assert_eq!(back.masks, m.masks);
        assert_eq!(back.roads.len(), m.roads.len());
        for (a, b) in back.roads.iter().zip(&m.roads) {
            assert_eq!(a.kind, b.kind);
            assert!(a.points.iter().zip(&b.points).all(|(p, q)| p.dist(*q) < 0.01));
        }
        // Swapping and removing layers keeps each mask with its layer.
        let mut s = m.clone();
        let top = s.layers.len() - 1;
        let mask_of = |m: &MapData, i: usize| m.masks[(i - 1) * m.mask_len()..i * m.mask_len()].to_vec();
        let (a, b) = (mask_of(&s, top - 1), mask_of(&s, top));
        s.swap_layers(top - 1);
        assert_eq!((mask_of(&s, top - 1), mask_of(&s, top)), (b, a.clone()));
        s.remove_layer(top);
        assert_eq!(mask_of(&s, top - 1), mask_of(&m, top));
        assert_eq!(s.masks.len(), (s.layers.len() - 1) * s.mask_len());
        let out = std::env::var("LR_SURFACE_OUT").ok();
        for b in BIOMES {
            let mut g = MapData::generate(128, 11, 4);
            g.paint_ground(b);
            assert!(g.masks.iter().any(|v| *v > 128), "{b:?} paints its layers");
            if let Some(o) = &out {
                let px = super::super::terrain::minimap_pixels(&g);
                image::RgbaImage::from_raw(g.nx as u32, g.ny as u32, px).unwrap().save(std::path::Path::new(o).join(format!("{b:?}.png"))).unwrap();
            }
        }
        let (side, raster) = m.road_raster(1.0);
        assert_eq!(side, (m.world_x() as usize, m.world_z() as usize));
        assert!(raster.iter().any(|p| p[0] == 255));
    }

    /// Sidewalks survive the map.json line, get their own slot (drawn first), stay off the water;
    /// main asphalt gets lane markings, dashed or solid by width.
    #[test]
    fn sidewalks_water_and_markings() {
        use crate::surface::{parse_road, road_line, Road, SIDEWALK};
        let mut m = MapData::generate(64, 3, 2);
        m.roads.clear();
        let r = Road { sidewalk: 1.2, ..Road::new("asphalt", 4.0, vec![v2(10.0, 40.0), v2(110.0, 40.0)]) };
        let back = parse_road(&road_line(&r)).unwrap();
        assert_eq!((back.kind.as_str(), back.width, back.sidewalk), ("asphalt", 4.0, 1.2));
        assert_eq!(parse_road("dirt_road 2.50 0 0 5 5").unwrap().sidewalk, 0.0);
        assert!(parse_road("asphalt 4+x 0 0 5 5").is_err());
        m.roads.push(r);
        m.roads.push(Road::new("dirt_road", 3.0, vec![v2(60.0, 10.0), v2(60.0, 110.0)]));
        assert_eq!(m.road_kinds(), vec![SIDEWALK.to_string(), "dirt_road".into(), "asphalt".into()]);
        let (side, px) = m.road_raster(1.0);
        let at = |x: usize, z: usize| px[z * side.0 + x];
        // Road centre: sidewalk (slot 0) and asphalt (slot 2); 2.5 off the centre: the sidewalk.
        assert_eq!((at(30, 40)[0], at(30, 40)[2]), (255, 255));
        assert!(at(30, 42)[0] > 200 && at(30, 42)[2] < 80, "{:?}", at(30, 42));
        // Flood the map: nothing is drawn under water.
        m.water = m.heights.iter().cloned().fold(f32::MIN, f32::max) + 1.0;
        let (_, wet) = m.road_raster(1.0);
        assert!(wet.iter().all(|p| p.iter().all(|c| *c == 0)));
        m.water = -1000.0;
        // Markings: the asphalt road (long and wide enough) has them, dashed; the track none.
        let (cs, c) = m.centre_raster(1.0);
        let t = c[40 * cs.0 + 30];
        assert!(t[2] == 255, "drawn: {t:?}");
        assert!((t[1] as f32 / 255.0 * 8.0 - 4.0).abs() < 0.6, "offset from the centre line");
        assert_eq!(c[60 * cs.0 + 60][2], 0, "no markings on the track");
        // Only dashed centre lines are drawn, wide roads included (no solid lines since 73d4c5d).
        m.roads[0].width = 7.0;
        let (_, c) = m.centre_raster(1.0);
        assert!(c[40 * cs.0 + 30][2] == 255 && c[40 * cs.0 + 30][3] == 0, "wide roads: the same dashed line");
    }
}
