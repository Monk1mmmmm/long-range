//! Math helpers, the heightmap terrain, map generation, saving/loading and grid pathfinding.
use bevy::math::{Vec2, Vec3};
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use std::collections::BinaryHeap;
use std::ops::{Add, Mul, Neg, Sub};
use std::path::Path;

/// Serializable 2D vector on the ground plane (x, z).
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}
pub fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}
impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for V2 {
    type Output = V2;
    fn mul(self, k: f32) -> V2 {
        v2(self.x * k, self.y * k)
    }
}
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        v2(-self.x, -self.y)
    }
}
impl V2 {
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn len2(self) -> f32 {
        self.x * self.x + self.y * self.y
    }
    pub fn dist(self, o: V2) -> f32 {
        (self - o).len()
    }
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l > 1e-5 {
            self * (1.0 / l)
        } else {
            v2(0.0, 0.0)
        }
    }
    pub fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }
    pub fn perp(self) -> V2 {
        v2(-self.y, self.x)
    }
    pub fn from_angle(a: f32) -> V2 {
        v2(fm::cos(a), fm::sin(a))
    }
    pub fn angle(self) -> f32 {
        fm::atan2(self.y, self.x)
    }
    pub fn lerp(self, o: V2, t: f32) -> V2 {
        self + (o - self) * t
    }
    /// To a 3D point at height `h`.
    pub fn at(self, h: f32) -> Vec3 {
        Vec3::new(self.x, h, self.y)
    }
    pub fn vec(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}
pub fn flat(p: Vec3) -> V2 {
    v2(p.x, p.z)
}

/// Serializable 3D vector.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
impl V3 {
    pub fn v(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}
impl From<Vec3> for V3 {
    fn from(p: Vec3) -> V3 {
        V3 { x: p.x, y: p.y, z: p.z }
    }
}

/// View-projection matrix of a perspective camera looking at `target` (used for picking and overlays).
pub fn view_proj(fov: f32, aspect: f32, eye: Vec3, target: Vec3) -> bevy::math::Mat4 {
    use bevy::math::{Mat4, Vec4};
    let (near, far) = (0.5, 6000.0);
    // Right-handed look-at.
    let f = (target - eye).normalize();
    let s = f.cross(Vec3::Y).normalize();
    let u = s.cross(f);
    let view = Mat4::from_cols(Vec4::new(s.x, u.x, -f.x, 0.0), Vec4::new(s.y, u.y, -f.y, 0.0), Vec4::new(s.z, u.z, -f.z, 0.0), Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0));
    // Right-handed perspective with depth 0..1.
    let h = 1.0 / (fov * 0.5).tan();
    let r = far / (near - far);
    let proj = Mat4::from_cols(Vec4::new(h / aspect, 0.0, 0.0, 0.0), Vec4::new(0.0, h, 0.0, 0.0), Vec4::new(0.0, 0.0, r, -1.0), Vec4::new(0.0, 0.0, r * near, 0.0));
    proj * view
}

/// Wrap an angle to (-PI, PI].
pub fn wrap(mut a: f32) -> f32 {
    use std::f32::consts::PI;
    if !a.is_finite() {
        return 0.0;
    }
    while a > PI {
        a -= 2.0 * PI;
    }
    while a < -PI {
        a += 2.0 * PI;
    }
    a
}
/// Rotate `from` toward `to` by at most `max` radians.
pub fn turn_toward(from: f32, to: f32, max: f32) -> f32 {
    let d = wrap(to - from);
    if d.abs() <= max {
        to
    } else {
        wrap(from + max * d.signum())
    }
}

/// Trigonometry for the simulation. The system maths library gives slightly different results on
/// Windows and Linux, which would make the same game diverge between machines; these are computed
/// in software and are identical everywhere.
pub mod fm {
    pub fn sin(x: f32) -> f32 {
        libm::sinf(x)
    }
    pub fn cos(x: f32) -> f32 {
        libm::cosf(x)
    }
    pub fn atan(x: f32) -> f32 {
        libm::atanf(x)
    }
    pub fn atan2(y: f32, x: f32) -> f32 {
        libm::atan2f(y, x)
    }
    pub fn acos(x: f32) -> f32 {
        libm::acosf(x)
    }
    pub fn powf(x: f32, y: f32) -> f32 {
        libm::powf(x, y)
    }
}

#[derive(Clone)]
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    /// Roughly normal distributed in about [-1, 1].
    pub fn bell(&mut self) -> f32 {
        (self.f() + self.f() + self.f()) * 2.0 / 3.0 - 1.0
    }
}

fn hash2(x: i32, y: i32, seed: u64) -> f32 {
    let mut h = (x as i64 as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ (y as i64 as u64).wrapping_mul(0xC2B2AE3D27D4EB4F) ^ seed;
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58476D1CE4E5B9);
    h ^= h >> 32;
    (h & 0xFFFFFF) as f32 / 16777216.0
}
/// Smooth value noise in [0, 1].
pub fn noise(x: f32, y: f32, seed: u64) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash2(xi, yi, seed);
    let b = hash2(xi + 1, yi, seed);
    let c = hash2(xi, yi + 1, seed);
    let d = hash2(xi + 1, yi + 1, seed);
    a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}
pub fn fbm(x: f32, y: f32, seed: u64) -> f32 {
    noise(x, y, seed) * 0.55 + noise(x * 2.1, y * 2.1, seed ^ 0x51) * 0.28 + noise(x * 4.3, y * 4.3, seed ^ 0xA7) * 0.17
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Size of one build/navigation grid cell in world units.
pub const CELL: f32 = 2.0;
/// Cells across (x) and deep (z) of a map's per-cell grids, which are stored row by row.
pub type Dims = (usize, usize);
/// Owner codes for map props.
pub const PROP_NEUTRAL: u8 = 0;
pub const PROP_HOSTILE: u8 = 1;
/// `PROP_SLOT0 + k` belongs to whoever plays lobby slot `k` (start position `k`); with no player in that slot the prop is left out.
pub const PROP_SLOT0: u8 = 2;

/// A pre-placed unit or building belonging to the neutral side, the hostile side or a player slot.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Prop {
    pub def: String,
    pub pos: V2,
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub owner: u8,
}

/// A reclaimable tree or rock. `kind` indexes `MapData::feature_kinds` (the feature type ids of
/// `rules.json: features`); `scale` only changes the look.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub struct Feature {
    pub kind: u16,
    pub pos: V2,
    pub yaw: f32,
    pub scale: f32,
}

/// Cells per side of a block of `MapData::top_grid`.
pub const TOP_BLOCK: usize = 8;
/// Rounding allowance of the bilinear height against a block's highest vertex.
const TOP_MARGIN: f32 = 0.01;

/// A way to play a premade map (SupCom adaptive maps): which of the map's starts it uses, in lobby
/// slot order, and optionally its own control points. A map without variants plays on all its starts.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Variant {
    /// Indices into `MapData::starts`; the n-th is lobby slot n.
    pub starts: Vec<usize>,
    /// Control points of this variant; empty = the map's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<V2>,
}

/// A deposit that exists only in some games: `start` = only when that start is played (SupCom
/// adaptive maps: the extractors beside a spawn), `variant` = only in that variant. Matched to the
/// deposit by position.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Attach {
    pub pos: V2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<usize>,
}

/// Distance round a used start within which a variant map clears trees, rocks and buildings that
/// were placed for another variant.
pub const START_CLEAR_FEATURES: f32 = 26.0;
pub const START_CLEAR_PROPS: f32 = 40.0;

#[derive(Clone, Serialize, Deserialize, Default, Resource)]
pub struct MapData {
    pub name: String,
    /// Width in cells (along x). Maps may be rectangular: the heightmap has (nx+1) x (ny+1)
    /// vertices, row by row (one row per z), and every per-cell grid is `nx` wide and `ny` deep.
    #[serde(alias = "n")]
    pub nx: usize,
    /// Depth in cells (along z).
    pub ny: usize,
    pub heights: Vec<f32>,
    /// The sea: the water level of every cell that belongs to no lake.
    pub water: f32,
    /// Water levels of the lakes that lie above the sea (at most `MAX_LAKES`).
    #[serde(default)]
    pub lakes: Vec<f32>,
    /// Per cell: 0 = the sea level `water`, k = `lakes[k - 1]`. Empty on a map without lakes.
    /// A lake covers every cell that has ground below its level (see `flood_lake`).
    #[serde(default)]
    pub lake_of: Vec<u8>,
    pub deposits: Vec<V2>,
    pub starts: Vec<V2>,
    /// Ways to play the map (player counts). Empty: one game on all `starts`. See `variant`.
    #[serde(default)]
    pub variants: Vec<Variant>,
    /// Deposits that only exist when their start (or variant) is played. See `adapt`, `variant`.
    #[serde(default)]
    pub attached: Vec<Attach>,
    /// Control points of the control points mode (placed in the editor like the starts).
    /// Empty: the game places them itself (`auto_points`).
    #[serde(default)]
    pub points: Vec<V2>,
    pub props: Vec<Prop>,
    /// Feature type ids used by `features`.
    pub feature_kinds: Vec<String>,
    /// Trees and rocks. Their index (plus `sim::FEATURE_ID0`) is their id in the game.
    pub features: Vec<Feature>,
    pub seed: u64,
    /// Ground texture layers (`surface::Layer`): layer 0 covers the map, each further one is drawn
    /// over the ones below by its mask. Maps saved without layers are painted at load.
    #[serde(default)]
    pub layers: Vec<crate::surface::Layer>,
    /// Masks of layers 1.., one byte per cell, layer after layer (`(layers.len() - 1) * nx * ny`).
    #[serde(default)]
    pub masks: Vec<u8>,
    /// Roads: purely visual lines on the ground.
    #[serde(default)]
    pub roads: Vec<crate::surface::Road>,
    /// The sky behind the map (`view::sky::SKIES` id); empty = the clear day. Purely visual.
    #[serde(default)]
    pub sky: String,
    /// Look of the map's buildings (`assets/data/themes.json`: wall and roof paints, which house models are used);
    /// empty = the default theme. Purely visual.
    #[serde(default)]
    pub theme: String,
    /// Terrain passability per cell (1 = blocked). Derived, see `rebuild_blocked`.
    #[serde(skip)]
    pub blocked: Vec<u8>,
}

/// What stops sight besides the terrain (`MapData::sight_line`), per map cell: `h` how high above
/// the ground (standing trees, rocks, wrecks and buildings; empty = nothing), `id` the building that
/// stands there (0 = none; empty when there are none), so a line from or to that building passes it.
#[derive(Default)]
pub struct SightBlock<'a> {
    pub h: std::borrow::Cow<'a, [f32]>,
    pub id: Vec<u32>,
    /// Per `TOP_BLOCK` block (`MapData::top_index`): nothing in `h` there is taller (empty: not known).
    pub tall: Vec<f32>,
}

impl SightBlock<'_> {
    /// The building standing in this cell (0 = none).
    pub fn building(&self, cell: usize) -> u32 {
        self.id.get(cell).copied().unwrap_or(0)
    }
}

#[derive(Serialize, Deserialize)]
struct MapFile {
    name: String,
    /// Width in cells (x).
    n: usize,
    /// Depth in cells (z); left out on a square map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ny: Option<usize>,
    water: f32,
    min_height: f32,
    max_height: f32,
    deposits: Vec<V2>,
    starts: Vec<V2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    variants: Vec<Variant>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attached: Vec<Attach>,
    /// Control points (control points mode); maps without them get `MapData::auto_points`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    points: Vec<V2>,
    #[serde(default)]
    props: Vec<Prop>,
    #[serde(default)]
    seed: u64,
    /// One line per tree or rock: "kind x z yaw scale".
    #[serde(default)]
    features: Vec<String>,
    /// Ground texture layers; their masks are `layer1.png`, `layer2.png`... (8-bit, one pixel per cell).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    layers: Vec<crate::surface::Layer>,
    /// One line per road: "kind width x z x z ...".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    roads: Vec<String>,
    /// The sky (`view::sky::SKIES` id); left out when the map has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sky: String,
    /// The building theme; left out when the map has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    theme: String,
    /// Water levels of lakes above `water`; `lakes.png` (8-bit, one pixel per cell) holds each
    /// cell's lake: 0 = none, k = `lakes[k - 1]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lakes: Vec<f32>,
}

/// Most lakes a map can hold (a cell's lake is one byte, 0 = none).
pub const MAX_LAKES: usize = 255;

impl MapData {
    /// Width of the map in world units (along x).
    pub fn world_x(&self) -> f32 {
        self.nx as f32 * CELL
    }
    /// Depth of the map in world units (along z).
    pub fn world_z(&self) -> f32 {
        self.ny as f32 * CELL
    }
    /// Size of the map in world units (x, z).
    pub fn size(&self) -> V2 {
        v2(self.world_x(), self.world_z())
    }
    /// The longer side in world units.
    pub fn world_max(&self) -> f32 {
        self.world_x().max(self.world_z())
    }
    /// Side of a square map of the same area, in world units: a typical distance across the map
    /// (equal to the side on a square map).
    pub fn extent(&self) -> f32 {
        if self.nx == self.ny { self.world_x() } else { (self.world_x() * self.world_z()).sqrt() }
    }
    pub fn square(&self) -> bool {
        self.nx == self.ny
    }
    /// Cells across and deep: the size of every per-cell grid (row by row, `nx` per row).
    pub fn dims(&self) -> Dims {
        (self.nx, self.ny)
    }
    /// Number of cells.
    pub fn cells(&self) -> usize {
        self.nx * self.ny
    }
    /// Number of heightmap vertices per row.
    pub fn vx(&self) -> usize {
        self.nx + 1
    }
    pub fn center(&self) -> V2 {
        v2(self.world_x() * 0.5, self.world_z() * 0.5)
    }
    pub fn cell_of(&self, p: V2) -> (i32, i32) {
        ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
    }
    pub fn inside(&self, cx: i32, cy: i32) -> bool {
        cx >= 0 && cy >= 0 && (cx as usize) < self.nx && (cy as usize) < self.ny
    }
    /// Index of an inside cell in the per-cell grids.
    pub fn idx(&self, cx: i32, cy: i32) -> usize {
        cy as usize * self.nx + cx as usize
    }
    pub fn clamp(&self, p: V2) -> V2 {
        v2(p.x.clamp(0.5, self.world_x() - 0.5), p.y.clamp(0.5, self.world_z() - 0.5))
    }
    /// Where a world position lies in a square picture of the map (lobby, game browser), 0..1 both
    /// ways: the longer side fills the picture, the shorter one is centred in it.
    pub fn pic_uv(&self, p: V2) -> (f32, f32) {
        let w = self.world_max().max(1.0);
        let off = (self.size() - v2(w, w)) * 0.5;
        ((p.x - off.x) / w, (p.y - off.y) / w)
    }
    /// Is a world position on the map?
    pub fn on_map(&self, p: V2) -> bool {
        p.x >= 0.0 && p.y >= 0.0 && p.x <= self.world_x() && p.y <= self.world_z()
    }
    pub fn vertex(&self, x: usize, y: usize) -> f32 {
        self.heights[y.min(self.ny) * (self.nx + 1) + x.min(self.nx)]
    }
    /// Bilinear terrain height at a world position.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let fx = (x / CELL).clamp(0.0, self.nx as f32 - 0.001);
        let fz = (z / CELL).clamp(0.0, self.ny as f32 - 0.001);
        let (ix, iz) = (fx as usize, fz as usize);
        let (tx, tz) = (fx - ix as f32, fz - iz as f32);
        let a = self.vertex(ix, iz);
        let b = self.vertex(ix + 1, iz);
        let c = self.vertex(ix, iz + 1);
        let d = self.vertex(ix + 1, iz + 1);
        a + (b - a) * tx + (c - a) * tz + (a - b - c + d) * tx * tz
    }
    pub fn h(&self, p: V2) -> f32 {
        self.height(p.x, p.y)
    }
    /// Water level of a cell: its lake's, else the sea's.
    pub fn water_cell(&self, cx: usize, cy: usize) -> f32 {
        if self.lake_of.is_empty() {
            return self.water;
        }
        match self.lake_of.get(cy.min(self.ny.saturating_sub(1)) * self.nx + cx.min(self.nx.saturating_sub(1))) {
            Some(&k) if k > 0 => self.lakes.get(k as usize - 1).map_or(self.water, |l| l.max(self.water)),
            _ => self.water,
        }
    }
    /// Water level at a world position.
    pub fn water_xz(&self, x: f32, z: f32) -> f32 {
        if self.lake_of.is_empty() {
            return self.water;
        }
        self.water_cell((x / CELL).max(0.0) as usize, (z / CELL).max(0.0) as usize)
    }
    // **Water levels**: `MapData.water` is sea; lakes above it are `MapData.lakes` (levels, at most 255) +
    // `lake_of` (one byte per cell: 0 = sea, k = `lakes[k - 1]`; map.json `lakes` + `lakes.png`). A lake covers the
    // cells with ground below its level (`flood_lake`; editor's Lake tool: left fills hollow under pointer
    // to "lake depth" slider, right drains; `osm_map.py` makes them from OSM lakes). Never read `map.water` for
    // position: use `water_at` / `water_xz` / `water_cell`, `water_vertex` (craters), `surface(p)` (ground or water
    // top: hover, markers), `water_near` (looks only). Levels fixed during game: pit dug beside lake stays
    // dry. View: `terrain::lake_mesh` (one mesh, all lake cells), sea plane as before.
    pub fn water_at(&self, p: V2) -> f32 {
        self.water_xz(p.x, p.y)
    }
    /// Highest water level of the (up to four) cells around a vertex.
    pub fn water_vertex(&self, x: usize, y: usize) -> f32 {
        if self.lake_of.is_empty() || self.nx == 0 || self.ny == 0 {
            return self.water;
        }
        let mut w = self.water;
        for cy in y.saturating_sub(1)..=y.min(self.ny - 1) {
            for cx in x.saturating_sub(1)..=x.min(self.nx - 1) {
                w = w.max(self.water_cell(cx, cy));
            }
        }
        w
    }
    /// Highest water level within `r` cells of a position (for looks: shores, ground painting).
    pub fn water_near(&self, p: V2, r: usize) -> f32 {
        if self.lake_of.is_empty() || self.nx == 0 || self.ny == 0 {
            return self.water;
        }
        let (cx, cy) = ((p.x / CELL).max(0.0) as usize, (p.y / CELL).max(0.0) as usize);
        let mut w = self.water;
        for y in cy.saturating_sub(r)..=(cy + r).min(self.ny - 1) {
            for x in cx.saturating_sub(r)..=(cx + r).min(self.nx - 1) {
                w = w.max(self.water_cell(x, y));
            }
        }
        w
    }
    /// The ground, or the water surface where it lies under water: what hovercraft float on and
    /// markers are drawn on.
    pub fn surface(&self, p: V2) -> f32 {
        self.height(p.x, p.y).max(self.water_xz(p.x, p.y))
    }

    fn cell_low(&self, x: usize, y: usize) -> f32 {
        self.vertex(x, y).min(self.vertex(x + 1, y)).min(self.vertex(x, y + 1)).min(self.vertex(x + 1, y + 1))
    }

    /// The connected cells around `start` (8 neighbours) for which `take` holds.
    fn connected(&self, start: (usize, usize), take: impl Fn(usize, usize) -> bool) -> Vec<usize> {
        let (n, ny) = self.dims();
        let mut seen = vec![false; n * ny];
        let mut out = vec![];
        let mut stack = vec![start];
        while let Some((x, y)) = stack.pop() {
            if x >= n || y >= ny || seen[y * n + x] || !take(x, y) {
                continue;
            }
            seen[y * n + x] = true;
            out.push(y * n + x);
            for (dx, dy) in [(-1i32, -1i32), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && ny >= 0 {
                    stack.push((nx as usize, ny as usize));
                }
            }
        }
        out
    }

    /// Fills the hollow at `p` with water up to `level`: every connected cell with ground below
    /// the level joins the lake (a lake already at `p` is replaced). Returns the number of cells.
    pub fn flood_lake(&mut self, p: V2, level: f32) -> Result<usize, String> {
        let (n, ny) = self.dims();
        if n == 0 || ny == 0 {
            return Err("no map".into());
        }
        if level <= self.water {
            return Err("a lake must lie above the map's water level".into());
        }
        let start = (((p.x / CELL).max(0.0) as usize).min(n - 1), ((p.y / CELL).max(0.0) as usize).min(ny - 1));
        if self.cell_low(start.0, start.1) >= level {
            return Err("the ground here is above that level".into());
        }
        self.remove_lake(p);
        if self.lakes.len() >= MAX_LAKES {
            return Err(format!("a map holds at most {MAX_LAKES} lakes"));
        }
        let cells = self.connected(start, |x, y| self.cell_low(x, y) < level);
        self.lake_of.resize(n * ny, 0);
        self.lakes.push(level);
        let k = self.lakes.len() as u8;
        for c in &cells {
            self.lake_of[*c] = k;
        }
        self.tidy_lakes();
        self.rebuild_blocked();
        Ok(cells.len())
    }

    /// Drains the lake at `p`. False if there is none.
    pub fn remove_lake(&mut self, p: V2) -> bool {
        let (n, ny) = self.dims();
        if n == 0 || ny == 0 || self.lake_of.len() != n * ny {
            return false;
        }
        let start = (((p.x / CELL).max(0.0) as usize).min(n - 1), ((p.y / CELL).max(0.0) as usize).min(ny - 1));
        let k = self.lake_of[start.1 * n + start.0];
        if k == 0 {
            return false;
        }
        for c in self.connected(start, |x, y| self.lake_of[y * n + x] == k) {
            self.lake_of[c] = 0;
        }
        self.tidy_lakes();
        self.rebuild_blocked();
        true
    }

    pub fn clear_lakes(&mut self) {
        self.lakes.clear();
        self.lake_of.clear();
        self.rebuild_blocked();
    }

    /// Drops lake levels no cell uses (and the cell list when no lake is left).
    fn tidy_lakes(&mut self) {
        let mut used = vec![false; self.lakes.len() + 1];
        for k in &mut self.lake_of {
            if *k as usize >= used.len() {
                *k = 0;
            }
            used[*k as usize] = true;
        }
        let mut new = vec![0u8; used.len()];
        let mut lakes = vec![];
        for k in 1..used.len() {
            if used[k] {
                lakes.push(self.lakes[k - 1]);
                new[k] = lakes.len() as u8;
            }
        }
        self.lakes = lakes;
        if self.lakes.is_empty() {
            self.lake_of.clear();
        } else {
            for k in &mut self.lake_of {
                *k = new[*k as usize];
            }
        }
    }

    pub fn normal(&self, x: f32, z: f32) -> Vec3 {
        let e = CELL * 0.5;
        let dx = self.height(x + e, z) - self.height(x - e, z);
        let dz = self.height(x, z + e) - self.height(x, z - e);
        Vec3::new(-dx, 2.0 * e, -dz).normalize()
    }

    /// Steepness of a cell: its highest corner minus its lowest, per world unit (above 0.85 it is blocked).
    pub fn cell_slope(&self, x: usize, y: usize) -> f32 {
        let hs = [self.vertex(x, y), self.vertex(x + 1, y), self.vertex(x, y + 1), self.vertex(x + 1, y + 1)];
        let (mn, mx) = (hs.iter().cloned().fold(f32::MAX, f32::min), hs.iter().cloned().fold(f32::MIN, f32::max));
        (mx - mn) / CELL
    }

    /// Passability of a cell: 1 = too steep; `OCC_DEEP` = under water (any depth: amphibious units
    /// float over it); 0 = free.
    fn cell_blocked(&self, x: usize, y: usize) -> u8 {
        let hs = [self.vertex(x, y), self.vertex(x + 1, y), self.vertex(x, y + 1), self.vertex(x + 1, y + 1)];
        let avg = (hs[0] + hs[1] + hs[2] + hs[3]) * 0.25;
        let water = self.water_cell(x, y);
        if self.cell_slope(x, y) > 0.85 {
            1
        } else if avg < water - 0.3 {
            OCC_DEEP
        } else {
            0
        }
    }

    pub fn rebuild_blocked(&mut self) {
        let (n, ny) = self.dims();
        self.blocked = vec![0; n * ny];
        for y in 0..ny {
            for x in 0..n {
                self.blocked[y * n + x] = self.cell_blocked(x, y);
            }
        }
    }

    /// Updates the passability of the (up to four) cells around vertex (x, y) after its height changed.
    pub fn reblock_around(&mut self, x: usize, y: usize) {
        let (n, ny) = self.dims();
        if n == 0 || ny == 0 || self.blocked.len() != n * ny {
            return;
        }
        for cy in y.saturating_sub(1)..=y.min(ny - 1) {
            for cx in x.saturating_sub(1)..=x.min(n - 1) {
                self.blocked[cy * n + cx] = self.cell_blocked(cx, cy);
            }
        }
    }

    /// True if the straight line between two 3D points clears the terrain.
    pub fn los(&self, a: Vec3, b: Vec3) -> bool {
        let d = b - a;
        let len = Vec2::new(d.x, d.z).length();
        let steps = (len / CELL).ceil().max(1.0) as i32;
        for i in 1..steps {
            let p = a + d * (i as f32 / steps as f32);
            if self.height(p.x, p.z) > p.y {
                return false;
            }
        }
        true
    }

    /// Highest vertex of every block of `TOP_BLOCK` x `TOP_BLOCK` cells (row by row), for `los_top`.
    pub fn top_grid(&self) -> Vec<f32> {
        let (bx, by) = self.top_side();
        let mut top = vec![f32::NEG_INFINITY; bx * by];
        for y in 0..=self.ny {
            for x in 0..=self.nx {
                self.raise_top(&mut top, x, y, self.vertex(x, y));
            }
        }
        top
    }
    /// Blocks of `top_grid` in all.
    pub fn top_len(&self) -> usize {
        let (bx, by) = self.top_side();
        bx * by
    }
    /// The block of `top_grid` cell (cx, cy) is in.
    pub fn top_index(&self, cx: usize, cy: usize) -> usize {
        (cy / TOP_BLOCK) * self.top_side().0 + cx / TOP_BLOCK
    }
    /// Blocks of `top_grid` across and deep.
    fn top_side(&self) -> (usize, usize) {
        (self.nx.div_ceil(TOP_BLOCK).max(1), self.ny.div_ceil(TOP_BLOCK).max(1))
    }
    /// Vertex (x, y) at height `h`: raises the blocks of the cells it is a corner of (never lowers).
    pub fn raise_top(&self, top: &mut [f32], x: usize, y: usize, h: f32) {
        let (b, by) = self.top_side();
        if top.len() != b * by {
            return;
        }
        let (lx, ly) = (self.nx.saturating_sub(1), self.ny.saturating_sub(1));
        for cy in [y.saturating_sub(1), y.min(ly)] {
            for cx in [x.saturating_sub(1), x.min(lx)] {
                let t = &mut top[(cy / TOP_BLOCK) * b + cx / TOP_BLOCK];
                if h > *t {
                    *t = h;
                }
            }
        }
    }
    /// The highest water anywhere (sea or any lake).
    pub fn water_top(&self) -> f32 {
        self.lakes.iter().fold(self.water, |a, l| a.max(*l))
    }

    /// True when `y` at (x, z) is surely above both the ground (by `top`, a `top_grid` as `Ground.top`
    /// keeps it) and `wet` (`water_top() - 0.5`), so the test `y <= height.max(water_xz - 0.5)` is false
    /// there without sampling either. False when not sure (or `top` is the wrong size).
    #[inline]
    pub fn above_top(&self, x: f32, z: f32, y: f32, top: &[f32], wet: f32) -> bool {
        if y <= wet {
            return false;
        }
        let (side, side_y) = self.top_side();
        if top.len() != side * side_y {
            return false;
        }
        // The block of the cell `height` samples there (same clamping as `walk_top`).
        let (lim_x, lim_z) = (self.nx as f32 - 0.001, self.ny as f32 - 0.001);
        let b = ((z / CELL).clamp(0.0, lim_z) as usize / TOP_BLOCK) * side + (x / CELL).clamp(0.0, lim_x) as usize / TOP_BLOCK;
        y > top[b] + TOP_MARGIN
    }

    /// `los` with a `top_grid` (that may be higher than the ground, never lower): the same answer,
    /// but a sample point above its block's highest vertex needs no terrain height. An empty or
    /// wrong-sized `top` checks every sample.
    pub fn los_top(&self, a: Vec3, b: Vec3, top: &[f32]) -> bool {
        self.walk_top(a, b, top, |p| self.height(p.x, p.z) > p.y).unwrap_or_else(|| self.los(a, b))
    }

    /// The samples of a line from `a` to `b` (those `los` takes), each tested by `blocked` unless it is
    /// above `top`'s bound of its `TOP_BLOCK` block (plus `TOP_MARGIN`), where `blocked` must be false.
    /// True if no sample is blocked; `None` if `top` is not one value per block.
    fn walk_top(&self, a: Vec3, b: Vec3, top: &[f32], mut blocked: impl FnMut(Vec3) -> bool) -> Option<bool> {
        let (side, side_y) = self.top_side();
        if top.len() != side * side_y {
            return None;
        }
        let d = b - a;
        let len = Vec2::new(d.x, d.z).length();
        let steps = (len / CELL).ceil().max(1.0) as i32;
        let (lim_x, lim_z) = (self.nx as f32 - 0.001, self.ny as f32 - 0.001);
        let at = |i: i32| a + d * (i as f32 / steps as f32);
        // The block of the cell `height` samples at p (same clamping); bilinear heights never exceed
        // the cell's corners.
        let block = |p: Vec3| ((p.z / CELL).clamp(0.0, lim_z) as usize / TOP_BLOCK) * side + (p.x / CELL).clamp(0.0, lim_x) as usize / TOP_BLOCK;
        // Cells per step along x and z, for guessing how many samples stay in a block.
        let (sx, sz) = (d.x / steps as f32 / CELL, d.z / steps as f32 / CELL);
        let span = TOP_BLOCK as f32;
        let mut i = 1;
        while i < steps {
            let p = at(i);
            let b = block(p);
            let t = top[b] + TOP_MARGIN;
            if p.y > t {
                // Samples are evenly spaced on a straight line, so their positions and heights between
                // two samples lie between those two: when a later sample is still in this block and
                // still above it, so is every sample before it. The guess only says which sample to try.
                let to_edge = |f: f32, s: f32| {
                    let inside = f - (f / span).floor() * span;
                    if s > 1e-6 { (span - inside) / s } else if s < -1e-6 { inside / -s } else { f32::INFINITY }
                };
                let k = to_edge(p.x / CELL, sx).min(to_edge(p.z / CELL, sz)).min((steps - 1 - i) as f32) as i32;
                if k >= 2 {
                    let q = at(i + k);
                    if block(q) == b && q.y > t {
                        i += k + 1;
                        continue;
                    }
                }
                i += 1;
                continue;
            }
            if blocked(p) {
                return Some(false);
            }
            i += 1;
        }
        Some(true)
    }

    /// Per `TOP_BLOCK` block: `top` (as `los_top` takes it) plus the tallest blocker of `block` in it,
    /// a bound nothing `sight_line` meets there reaches above. Empty if `top` is the wrong size.
    pub fn sight_top(&self, top: &[f32], block: &SightBlock) -> Vec<f32> {
        let (side, side_y) = self.top_side();
        if top.len() != side * side_y {
            return vec![];
        }
        let mut out = top.to_vec();
        if block.h.is_empty() {
            return out;
        }
        if block.tall.len() == out.len() {
            for (o, t) in out.iter_mut().zip(&block.tall) {
                *o += t;
            }
            return out;
        }
        if block.h.len() == self.cells() {
            let mut tall = vec![0.0f32; top.len()];
            for cy in 0..self.ny {
                let row = &block.h[cy * self.nx..(cy + 1) * self.nx];
                let base = (cy / TOP_BLOCK) * side;
                for (cx, h) in row.iter().enumerate() {
                    let t = &mut tall[base + cx / TOP_BLOCK];
                    if *h > *t {
                        *t = *h;
                    }
                }
            }
            for (o, t) in out.iter_mut().zip(tall) {
                *o += t;
            }
        }
        out
    }

    /// `sight_line` with a `sight_top` bound (the same answer: samples above it skip the work).
    pub fn sight_line_top(&self, a: Vec3, b: Vec3, block: &SightBlock, terrain: bool, skip: [u32; 2], top: &[f32]) -> bool {
        if !terrain && block.h.is_empty() {
            return true;
        }
        let n = self.nx as i32;
        let ends = [((a.x / CELL).floor() as i32, (a.z / CELL).floor() as i32), ((b.x / CELL).floor() as i32, (b.z / CELL).floor() as i32)];
        self.walk_top(a, b, top, |p| self.sight_blocked(p, block, terrain, skip, n, &ends)).unwrap_or_else(|| self.sight_line(a, b, block, terrain, skip))
    }

    /// One sample of `sight_line`: does the ground or what stands on it rise above `p`?
    fn sight_blocked(&self, p: Vec3, block: &SightBlock, terrain: bool, skip: [u32; 2], n: i32, ends: &[(i32, i32); 2]) -> bool {
        let ground = self.height(p.x, p.z);
        let (cx, cy) = ((p.x / CELL).floor() as i32, (p.z / CELL).floor() as i32);
        let mut extra = 0.0;
        if self.inside(cx, cy) && !ends.contains(&(cx, cy)) {
            let c = (cy * n + cx) as usize;
            extra = block.h.get(c).copied().unwrap_or(0.0);
            if extra > 0.0 {
                let id = block.id.get(c).copied().unwrap_or(0);
                if id != 0 && skip.contains(&id) {
                    extra = 0.0;
                }
            }
        }
        let h = if terrain || extra > 0.0 { ground + extra } else { f32::NEG_INFINITY };
        h > p.y
    }

    /// Like `los`, but what stands on the ground (`SightBlock`: trees, rocks, wrecks, buildings) is
    /// added to the terrain. The two end cells never block, so a unit next to a tree still sees past
    /// its own cover in other directions and is not hidden by the tree it stands beside; neither do
    /// the cells of the buildings in `skip` (the one a viewer looks out of, the one it looks at).
    /// `terrain` false: only the blockers stop the line, standing on the ground wherever it is (an
    /// empty `SightBlock` then sees everything).
    pub fn sight_line(&self, a: Vec3, b: Vec3, block: &SightBlock, terrain: bool, skip: [u32; 2]) -> bool {
        if !terrain && block.h.is_empty() {
            return true;
        }
        let d = b - a;
        let len = Vec2::new(d.x, d.z).length();
        let steps = (len / CELL).ceil().max(1.0) as i32;
        let n = self.nx as i32;
        let ends = [((a.x / CELL).floor() as i32, (a.z / CELL).floor() as i32), ((b.x / CELL).floor() as i32, (b.z / CELL).floor() as i32)];
        for i in 1..steps {
            let p = a + d * (i as f32 / steps as f32);
            if self.sight_blocked(p, block, terrain, skip, n, &ends) {
                return false;
            }
        }
        true
    }

    /// First intersection of a ray with the terrain (or the water surface).
    pub fn raycast(&self, origin: Vec3, dir: Vec3) -> Option<Vec3> {
        let dir = dir.normalize_or_zero();
        if dir == Vec3::ZERO {
            return None;
        }
        let (w, wz) = (self.world_x(), self.world_z());
        let ground = |p: Vec3| self.height(p.x, p.z).max(self.water_xz(p.x, p.z));
        let mut t = 0.0;
        let mut prev = origin;
        // Skip quickly down to the highest possible terrain.
        if origin.y > 60.0 && dir.y < 0.0 {
            t = (origin.y - 60.0) / -dir.y;
            prev = origin + dir * t;
        }
        for _ in 0..4000 {
            let step = ((prev.y - ground(prev)) * 0.4).clamp(0.5, 40.0);
            t += step;
            let p = origin + dir * t;
            let inside = p.x >= 0.0 && p.z >= 0.0 && p.x <= w && p.z <= wz;
            if inside && p.y <= ground(p) {
                let (mut lo, mut hi) = (prev, p);
                for _ in 0..16 {
                    let mid = (lo + hi) * 0.5;
                    if mid.y <= ground(mid) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                return Some(hi);
            }
            if p.y < -50.0 {
                // Left the map: fall back to the horizontal plane.
                break;
            }
            prev = p;
        }
        if dir.y < -1e-4 {
            let p = origin + dir * (origin.y / -dir.y);
            return Some(Vec3::new(p.x.clamp(0.0, w), 0.0, p.z.clamp(0.0, wz)));
        }
        None
    }

    /// Procedural square map for 2-10 players with rotational symmetry (every start is equal).
    pub fn generate(n: usize, seed: u64, players: usize) -> MapData {
        MapData::generate_rect(n, n, seed, players)
    }

    /// `generate` on a map `nx` cells wide and `ny` deep. Only half a turn maps a rectangle onto
    /// itself, so a map that is not square is made for two players whatever `players` says.
    pub fn generate_rect(nx: usize, ny: usize, seed: u64, players: usize) -> MapData {
        let n = nx;
        let kk = if nx == ny { players.clamp(2, 10) } else { 2 };
        let step = std::f32::consts::TAU / kk as f32;
        let mut rng = Rng(seed.wrapping_mul(0x2545F4914F6CDD1D) | 1);
        for _ in 0..8 {
            rng.next();
        }
        let (w, wz) = (nx as f32 * CELL, ny as f32 * CELL);
        let c = v2(w * 0.5, wz * 0.5);
        let rot = |p: V2, k: usize| -> V2 {
            let q = p - c;
            // `fm` trigonometry: a seed must give the same map on every platform.
            let (sn, cs) = (fm::sin(step * k as f32), fm::cos(step * k as f32));
            v2(q.x * cs - q.y * sn, q.x * sn + q.y * cs) + c
        };
        // Averaging a noise field over the four rotations makes it symmetric and seamless.
        let sym = |p: V2, freq: f32, s: u64| -> f32 {
            let mut acc = 0.0;
            for k in 0..kk {
                let q = rot(p, k);
                acc += fbm(q.x * freq + 300.0, q.y * freq + 300.0, s);
            }
            ((acc / kk as f32 - 0.5) * 1.2 * (kk as f32).sqrt() + 0.5).clamp(0.0, 1.0)
        };
        // Two and four players sit in the corners, other counts on a circle.
        let start0 = if kk == 2 || kk == 4 { v2(w * 0.14, wz * 0.14) } else { c + V2::from_angle(-2.356) * (w * 0.38) };
        let starts: Vec<V2> = (0..kk).map(|k| rot(start0, k)).collect();
        let seg_dist = |p: V2, a: V2, b: V2| -> f32 {
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.len2().max(1e-6)).clamp(0.0, 1.0);
            p.dist(a + ab * t)
        };
        let mut heights = vec![0.0f32; (nx + 1) * (ny + 1)];
        for y in 0..=ny {
            for x in 0..=nx {
                let p = v2(x as f32 * CELL, y as f32 * CELL);
                let elev = sym(p, 1.0 / 110.0, seed);
                let ridge = sym(p, 1.0 / 55.0, seed ^ 0x77AA);
                let detail = sym(p, 1.0 / 9.0, seed ^ 0x1234);
                let rolling = 2.6 + (elev - 0.42) * 15.0;
                let mut cliffs = smooth(0.66, 0.72, ridge) * 7.0 + (ridge - 0.66).max(0.0) * 14.0;
                // Open lanes: start <-> centre and start <-> neighbouring starts.
                let mut lane = f32::MAX;
                let mut base_d = f32::MAX;
                for k in 0..kk {
                    lane = lane.min(seg_dist(p, starts[k], c)).min(seg_dist(p, starts[k], starts[(k + 1) % kk]));
                    base_d = base_d.min(p.dist(starts[k]));
                }
                let open = smooth(22.0, 10.0, lane).max(smooth(48.0, 30.0, base_d)).max(smooth(30.0, 18.0, p.dist(c)));
                cliffs *= 1.0 - open;
                let mut h = rolling + cliffs + (detail - 0.5) * 0.7;
                // Lanes and bases stay above water; bases are levelled.
                h = h + (h.max(1.2) - h) * open;
                let flat_w = smooth(40.0, 22.0, base_d);
                h = h + (3.0 - h) * flat_w;
                // Map border falls away slightly so the edge reads as an edge.
                let edge = (p.x.min(p.y).min(w - p.x).min(wz - p.y) / 10.0).clamp(0.0, 1.0);
                heights[y * (n + 1) + x] = h * (0.6 + 0.4 * edge);
            }
        }
        let mut m = MapData { name: format!("Random {seed}"), nx, ny, heights, water: 0.0, deposits: vec![], starts, seed, ..Default::default() };
        m.rebuild_blocked();
        m.points = m.auto_points();
        // Dirt tracks along the open lanes, rotated like everything else (visual only).
        for k in 0..kk {
            let road = |a: V2, b: V2, salt: u64| crate::surface::Road::new("dirt_road", 3.5, crate::surface::winding(a, b, 6.0, seed ^ salt));
            let lanes = [road(start0, c, 0x51), road(start0, rot(start0, 1), 0x52)];
            for (i, l) in lanes.into_iter().enumerate() {
                // With two players the lane between the starts runs through the centre: the two
                // centre lanes already are it.
                if kk == 2 && i == 1 {
                    continue;
                }
                m.roads.push(crate::surface::Road { points: l.points.iter().map(|p| rot(*p, k)).collect(), ..l });
            }
        }
        // Deposits: four by each start, the rest scattered in one quadrant and rotated.
        let mut q: Vec<V2> = vec![];
        for (dx, dy) in [(7.0, 3.0), (-3.0, 7.0), (-7.0, -5.0), (5.0, -7.0)] {
            q.push(start0 + v2(dx, dy));
        }
        // Roughly the same total number of deposits whatever the player count.
        let want = ((7 + (nx + ny) / 2 / 48) * 4 / kk).max(3);
        let mut tries = 0;
        while q.len() < 4 + want && tries < 6000 {
            tries += 1;
            let p = v2(rng.range(10.0, w - 10.0), rng.range(10.0, wz - 10.0));
            // Keep only points in the first player's sector; the rotations fill the rest.
            let rel = wrap((p - c).angle() - (start0 - c).angle());
            if rel.abs() > step * 0.5 {
                continue;
            }
            let (cx, cy) = m.cell_of(p);
            if m.blocked[cy as usize * n + cx as usize] != 0 || p.dist(start0) < 30.0 {
                continue;
            }
            if q.iter().any(|o| o.dist(p) < 18.0) {
                continue;
            }
            q.push(p);
        }
        q.push(c + v2(-9.0, -9.0));
        for k in 0..kk {
            for p in &q {
                let r = rot(*p, k);
                let (cx, cy) = m.cell_of(r);
                let cc = v2((cx as f32 + 0.5) * CELL, (cy as f32 + 0.5) * CELL);
                if m.inside(cx, cy) && m.blocked[cy as usize * n + cx as usize] == 0 && !m.deposits.iter().any(|o| o.dist(cc) < 5.0) {
                    m.deposits.push(cc);
                }
            }
        }
        m.paint_ground(crate::surface::Biome::from_seed(seed));
        m
    }

    /// Index of a feature type id in `feature_kinds`, added if new.
    pub fn feature_kind(&mut self, id: &str) -> u16 {
        match self.feature_kinds.iter().position(|k| k == id) {
            Some(k) => k as u16,
            None => {
                self.feature_kinds.push(id.to_string());
                (self.feature_kinds.len() - 1) as u16
            }
        }
    }

    /// Removes the features inside a square of `foot` cells centred on `pos` (under a building).
    pub fn clear_features_square(&mut self, pos: V2, foot: i32) {
        let half = foot as f32 * CELL * 0.5 + 0.3;
        self.features.retain(|f| (f.pos.x - pos.x).abs() > half || (f.pos.y - pos.y).abs() > half);
    }

    /// Scatters forests, lone trees and rock fields with the map's rotational symmetry (every start
    /// gets the same), keeping bases, deposits, buildings, water and cliffs clear. `amount` scales
    /// the number of trees and rocks (1 = normal). Existing features stay.
    pub fn scatter_features(&mut self, kinds: &[crate::data::FeatureDef], seed: u64, amount: f32) {
        use crate::data::FeatureClass;
        let pick_list = |class: FeatureClass| -> Vec<(usize, f32)> { kinds.iter().enumerate().filter(|(_, k)| k.class == class && k.weight > 0.0).map(|(i, k)| (i, k.weight)).collect() };
        let (trees, rocks) = (pick_list(FeatureClass::Tree), pick_list(FeatureClass::Rock));
        if self.cells() == 0 || (trees.is_empty() && rocks.is_empty()) {
            return;
        }
        if self.blocked.len() != self.cells() {
            self.rebuild_blocked();
        }
        let mut rng = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) ^ 0x7EE5 | 1);
        for _ in 0..8 {
            rng.next();
        }
        let (w, wz) = (self.world_x(), self.world_z());
        let c = self.center();
        // Turning by a quarter or less maps only a square onto itself; a rectangle keeps the
        // symmetry of two starts (half a turn) and is scattered without any for more.
        let kk = if self.square() || self.starts.len() <= 2 { self.starts.len().max(1) } else { 1 };
        let step = std::f32::consts::TAU / kk as f32;
        let start0 = self.starts.first().copied().unwrap_or(c);
        // `fm` trigonometry: the self-test map must come out the same on every platform.
        let rot = |p: V2, k: usize| -> V2 {
            let q = p - c;
            let (sn, cs) = (fm::sin(step * k as f32), fm::cos(step * k as f32));
            v2(q.x * cs - q.y * sn, q.x * sn + q.y * cs) + c
        };
        // Spatial hash of everything placed so far, 4 units per cell.
        const G: f32 = 4.0;
        let (gn, gny) = ((w / G).ceil() as usize + 1, (wz / G).ceil() as usize + 1);
        let mut grid: Vec<Vec<(V2, f32)>> = vec![vec![]; gn * gny];
        let gcell = |p: V2| ((p.x / G).floor().clamp(0.0, gn as f32 - 1.0) as usize, (p.y / G).floor().clamp(0.0, gny as f32 - 1.0) as usize);
        for f in &self.features {
            let r = self.feature_kinds.get(f.kind as usize).and_then(|id| kinds.iter().find(|k| k.id == *id)).map_or(1.0, |k| k.radius() * f.scale);
            let (x, y) = gcell(f.pos);
            grid[y * gn + x].push((f.pos, r));
        }
        let fits = |grid: &Vec<Vec<(V2, f32)>>, p: V2, r: f32| -> bool {
            let (x, y) = gcell(p);
            for gy in y.saturating_sub(2)..(y + 3).min(gny) {
                for gx in x.saturating_sub(2)..(x + 3).min(gn) {
                    if grid[gy * gn + gx].iter().any(|(q, qr)| q.dist(p) < (r + qr) * 0.85) {
                        return false;
                    }
                }
            }
            true
        };
        let foots: Vec<(V2, f32)> = self.props.iter().map(|p| (p.pos, 6.0)).collect();
        // Roads stay clear (cells within a crown's reach of the edge).
        let on_road = self.road_cells(1.2);
        let ok_spot = |m: &MapData, p: V2, r: f32| -> bool {
            if p.x < 3.0 || p.y < 3.0 || p.x > w - 3.0 || p.y > wz - 3.0 {
                return false;
            }
            let (cx, cy) = m.cell_of(p);
            if !m.inside(cx, cy) || m.blocked[m.idx(cx, cy)] != 0 || on_road[m.idx(cx, cy)] || m.h(p) < m.water_at(p) + 0.4 {
                return false;
            }
            !m.starts.iter().any(|s| s.dist(p) < 26.0) && !m.deposits.iter().any(|d| d.dist(p) < 3.5 + r) && !foots.iter().any(|(q, fr)| q.dist(p) < fr + r)
        };
        let choose = |rng: &mut Rng, list: &[(usize, f32)]| -> usize {
            let total: f32 = list.iter().map(|l| l.1).sum();
            let mut t = rng.f() * total;
            for (i, wt) in list {
                if t < *wt {
                    return *i;
                }
                t -= wt;
            }
            list[list.len() - 1].0
        };
        let area = w * wz;
        // (class list, attempts, noise scale, seed salt, threshold low/high, base chance)
        let passes: [(&[(usize, f32)], f32, f32, u64, f32, f32, f32); 2] = [(&trees, area / 4.0 * amount, 1.0 / 70.0, 0xF0E5, 0.54, 0.62, 0.01), (&rocks, area / 160.0 * amount, 1.0 / 40.0, 0x50C5, 0.58, 0.70, 0.04)];
        for (list, attempts, freq, salt, lo, hi, base) in passes {
            if list.is_empty() {
                continue;
            }
            // Points outside the first player's sector are skipped, so 1/kk of the attempts land
            // there, and each one that is kept is placed kk times.
            for _ in 0..attempts as usize {
                let p = v2(rng.range(3.0, w - 3.0), rng.range(3.0, wz - 3.0));
                if kk > 1 && wrap((p - c).angle() - (start0 - c).angle()).abs() > step * 0.5 {
                    // Outside the first player's sector: its rotations cover that ground.
                    continue;
                }
                let dens = fbm(p.x * freq + 50.0, p.y * freq + 50.0, seed ^ salt);
                let chance = base + (1.0 - base) * smooth(lo, hi, dens);
                let roll = rng.f();
                let kind = choose(&mut rng, list);
                if roll > chance {
                    continue;
                }
                let k = &kinds[kind];
                let scale = rng.range(0.8, 1.2);
                let yaw = rng.range(0.0, std::f32::consts::TAU);
                let r = k.radius() * scale;
                let copies: Vec<V2> = (0..kk).map(|j| rot(p, j)).collect();
                let apart = kk == 1 || copies[0].dist(copies[1]) > r * 2.0;
                if !apart || !copies.iter().all(|q| ok_spot(self, *q, r) && fits(&grid, *q, r)) {
                    continue;
                }
                let ki = self.feature_kind(&k.id);
                for (j, q) in copies.into_iter().enumerate() {
                    let (x, y) = gcell(q);
                    grid[y * gn + x].push((q, r));
                    self.features.push(Feature { kind: ki, pos: q, yaw: wrap(yaw + step * j as f32), scale });
                }
            }
        }
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mn = self.heights.iter().cloned().fold(f32::MAX, f32::min);
        let mx = self.heights.iter().cloned().fold(f32::MIN, f32::max).max(mn + 0.01);
        let px: Vec<u16> = self.heights.iter().map(|h| (((h - mn) / (mx - mn)) * 65535.0).round() as u16).collect();
        let img = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(self.nx as u32 + 1, self.ny as u32 + 1, px).ok_or("bad heightmap size")?;
        img.save(dir.join("height.png")).map_err(|e| e.to_string())?;
        let f = MapFile {
            name: self.name.clone(),
            n: self.nx,
            ny: (self.ny != self.nx).then_some(self.ny),
            water: self.water,
            min_height: mn,
            max_height: mx,
            deposits: self.deposits.clone(),
            starts: self.starts.clone(),
            variants: self.variants.clone(),
            attached: self.attached.clone(),
            points: self.points.clone(),
            props: self.props.clone(),
            seed: self.seed,
            features: self.features.iter().map(|f| format!("{} {:.2} {:.2} {:.2} {:.2}", self.feature_kinds.get(f.kind as usize).map_or("?", |k| k.as_str()), f.pos.x, f.pos.y, f.yaw, f.scale)).collect(),
            layers: self.layers.clone(),
            roads: self.roads.iter().map(crate::surface::road_line).collect(),
            sky: self.sky.clone(),
            theme: self.theme.clone(),
            lakes: self.lakes.clone(),
        };
        let file = dir.join("lakes.png");
        if self.lakes.is_empty() || self.lake_of.len() != self.cells() {
            let _ = std::fs::remove_file(&file);
        } else {
            let img = image::GrayImage::from_raw(self.nx as u32, self.ny as u32, self.lake_of.clone()).ok_or("bad lake map size")?;
            img.save(&file).map_err(|e| e.to_string())?;
        }
        let len = self.mask_len();
        for i in 1..crate::surface::MAX_LAYERS {
            let file = dir.join(format!("layer{i}.png"));
            match self.masks.get((i - 1) * len..i * len) {
                Some(px) if i < self.layers.len() => {
                    let img = image::GrayImage::from_raw(self.nx as u32, self.ny as u32, px.to_vec()).ok_or("bad mask size")?;
                    img.save(&file).map_err(|e| e.to_string())?;
                }
                // A layer that is gone leaves no stale mask behind.
                _ => {
                    let _ = std::fs::remove_file(&file);
                }
            }
        }
        let text = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("map.json"), text).map_err(|e| e.to_string())
    }

    pub fn load(dir: &Path) -> Result<MapData, String> {
        let text = std::fs::read_to_string(dir.join("map.json")).map_err(|e| format!("{}: {e}", dir.display()))?;
        let f: MapFile = serde_json::from_str(&text).map_err(|e| format!("map.json: {e}"))?;
        let img = image::open(dir.join("height.png")).map_err(|e| format!("height.png: {e}"))?.into_luma16();
        let (nx, ny) = (f.n, f.ny.unwrap_or(f.n));
        if nx == 0 || ny == 0 {
            return Err("map.json: a map needs at least one cell".into());
        }
        if img.width() as usize != nx + 1 || img.height() as usize != ny + 1 {
            return Err(format!("height.png must be {}x{} pixels for a map of {nx}x{ny} cells", nx + 1, ny + 1));
        }
        let heights = img.as_raw().iter().map(|v| f.min_height + (*v as f32 / 65535.0) * (f.max_height - f.min_height)).collect();
        let mut m = MapData { name: f.name, nx, ny, heights, water: f.water, deposits: f.deposits, starts: f.starts, variants: f.variants, attached: f.attached, points: f.points, props: f.props, seed: f.seed, layers: f.layers, sky: f.sky, theme: f.theme, ..Default::default() };
        for line in &f.roads {
            m.roads.push(crate::surface::parse_road(line)?);
        }
        m.layers.truncate(crate::surface::MAX_LAYERS);
        let len = m.mask_len();
        for i in 1..m.layers.len() {
            // A missing mask is an empty one.
            let mut px = vec![0u8; len];
            if let Ok(img) = image::open(dir.join(format!("layer{i}.png"))) {
                let img = img.into_luma8();
                if img.width() as usize != m.nx || img.height() as usize != m.ny {
                    return Err(format!("layer{i}.png must be {}x{} pixels", m.nx, m.ny));
                }
                px.copy_from_slice(img.as_raw());
            }
            m.masks.extend_from_slice(&px);
        }
        if !f.lakes.is_empty() {
            if f.lakes.len() > MAX_LAKES || !f.lakes.iter().all(|l| l.is_finite()) {
                return Err(format!("map.json: bad lakes (at most {MAX_LAKES} levels)"));
            }
            let img = image::open(dir.join("lakes.png")).map_err(|e| format!("lakes.png: {e}"))?.into_luma8();
            if img.width() as usize != m.nx || img.height() as usize != m.ny {
                return Err(format!("lakes.png must be {}x{} pixels", m.nx, m.ny));
            }
            m.lakes = f.lakes;
            m.lake_of = img.into_raw();
            m.tidy_lakes();
        }
        for line in &f.features {
            let mut it = line.split_whitespace();
            let kind = it.next().unwrap_or("");
            let v: Vec<f32> = it.filter_map(|x| x.parse().ok()).collect();
            if kind.is_empty() || v.len() < 2 || !v.iter().all(|x| x.is_finite()) {
                return Err(format!("map.json: bad feature line '{line}'"));
            }
            let k = m.feature_kind(kind);
            m.features.push(Feature { kind: k, pos: v2(v[0], v[1]), yaw: v.get(2).copied().unwrap_or(0.0), scale: v.get(3).copied().unwrap_or(1.0) });
        }
        // No trees or rocks under water, whatever the file says (older maps have some).
        let mut features = std::mem::take(&mut m.features);
        features.retain(|f| m.h(f.pos) >= m.water_at(f.pos));
        m.features = features;
        m.rebuild_blocked();
        if m.layers.is_empty() {
            // Saved before ground textures existed: grass, sand, mud and stone as the old colours had them.
            m.paint_ground(crate::surface::Biome::Temperate);
        }
        Ok(m)
    }

    /// Control points for a map that does not place its own: the centre, the middle between
    /// neighbouring starts and the half-way marks towards the centre, moved off cliffs and water.
    pub fn auto_points(&self) -> Vec<V2> {
        let c = self.center();
        let mut starts = self.starts.clone();
        starts.sort_by(|a, b| (*a - c).angle().total_cmp(&(*b - c).angle()));
        let k = starts.len();
        let mut want = vec![c];
        for i in 0..k {
            want.push(starts[i].lerp(starts[(i + 1) % k], 0.5));
        }
        for s in &starts {
            want.push(s.lerp(c, 0.5));
        }
        if k == 2 {
            // Two players face each other across the centre: add the flanks.
            let side = (starts[0] - c).perp() * 0.7;
            want.push(self.clamp(c + side));
            want.push(self.clamp(c - side));
        }
        let mut out: Vec<V2> = vec![];
        for p in want {
            let (cx, cy) = self.cell_of(self.clamp(p));
            let Some((x, y)) = nearest_free(&self.blocked, self.dims(), cx, cy) else { continue };
            let p = v2((x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL);
            if out.iter().all(|o| o.dist(p) > 24.0) && starts.iter().all(|s| s.dist(p) > 28.0) {
                out.push(p);
            }
        }
        out
    }

    /// The control points a game on this map uses: its own, or `auto_points` when it has none.
    pub fn control_points(&self) -> Vec<V2> {
        if self.points.is_empty() { self.auto_points() } else { self.points.clone() }
    }

    /// Number of start positions of each way to play a saved map (one per variant, or the number
    /// of starts when it has none), without loading the heightmap.
    pub fn start_counts(dir: &Path) -> Vec<usize> {
        #[derive(Deserialize)]
        struct Head {
            starts: Vec<V2>,
            #[serde(default)]
            variants: Vec<Variant>,
        }
        let Some(h) = std::fs::read_to_string(dir.join("map.json")).ok().and_then(|t| serde_json::from_str::<Head>(&t).ok()) else { return vec![] };
        if h.variants.is_empty() { vec![h.starts.len()] } else { h.variants.iter().map(|v| v.starts.iter().filter(|i| **i < h.starts.len()).count()).collect() }
    }

    /// The game on variant `k`: only its starts (slot n = its n-th start), the deposits, buildings
    /// and control points that belong to it, and the ground round its starts cleared of what was
    /// placed for another variant. A map without variants is returned as it is.
    pub fn variant(&self, k: usize) -> MapData {
        let mut m = self.clone();
        let Some(v) = self.variants.get(k) else { return m };
        let used: Vec<usize> = v.starts.iter().copied().filter(|i| *i < self.starts.len()).collect();
        let local = |s: usize| used.iter().position(|i| *i == s);
        m.starts = used.iter().map(|i| self.starts[*i]).collect();
        m.variants.clear();
        m.attached.clear();
        if !v.points.is_empty() {
            m.points = v.points.clone();
        }
        let mut kept = vec![];
        m.deposits.retain(|d| {
            let Some(a) = self.attached.iter().find(|a| a.pos.dist(*d) < 0.01) else { return true };
            if a.variant.map_or(false, |x| x != k) {
                return false;
            }
            match a.start {
                None => true,
                Some(s) => local(s).map_or(false, |l| {
                    kept.push(Attach { pos: *d, start: Some(l), variant: None });
                    true
                }),
            }
        });
        m.attached = kept;
        let starts = m.starts.clone();
        m.props.retain_mut(|p| {
            if p.owner >= PROP_SLOT0 {
                return match local((p.owner - PROP_SLOT0) as usize) {
                    Some(l) => {
                        p.owner = PROP_SLOT0 + l as u8;
                        true
                    }
                    None => false,
                };
            }
            p.owner != PROP_NEUTRAL || starts.iter().all(|s| s.dist(p.pos) >= START_CLEAR_PROPS)
        });
        m.features.retain(|f| starts.iter().all(|s| s.dist(f.pos) >= START_CLEAR_FEATURES));
        m
    }

    // **Adaptive maps** (SupCom style; `frankivsk_mini`, `frankivsk`, `liberec`, made by `tools/merge_variants.py` from former
    // per-player-count maps): `map.json` holds union of starts plus `variants` (`{starts: [indices in slot order], points}`:
    // one way to play per player count) and `attached` (`{pos, start}` / `{pos, variant}` per deposit, matched by position).
    // Lobby lists map with variants once, as its variant with most starts (`folder#k`, `data::map_entries` / `split_map` / `load_map`; smaller player counts are played by leaving slots empty, `adapt` then drops those starts' deposits, and `LR_MAP=folder#k` still loads any variant in headless tests;
    // `MapData::variant(k)` makes plain map: that variant's starts, deposits, slot props renumbered, trees, rocks and
    // buildings cleared round its starts, its points). A deposit attached to start is only there when that slot is played:
    // `MapData::adapt` (called by host in `start_game` before map is sent, and again in `setup_game`, where it does
    // nothing once done) drops others, so clients, joiners and replays hold same trimmed map. Maps without
    // variants play as before. Map editor edits raw union map and keeps both lists (deposits matched by position:
    // moved deposit loses its attachment).
    /// Takes out the deposits attached to starts nobody plays on (`slots` = the occupied lobby
    /// slots), the way adaptive SupCom maps leave out the extractors of empty spawns. Done once:
    /// the attachments are dropped afterwards.
    pub fn adapt(&mut self, slots: &[usize]) {
        if self.attached.is_empty() {
            return;
        }
        let attached = std::mem::take(&mut self.attached);
        self.deposits.retain(|d| match attached.iter().find(|a| a.pos.dist(*d) < 0.01) {
            Some(Attach { start: Some(s), .. }) => slots.contains(s),
            _ => true,
        });
    }

    /// Names of the maps in `assets/maps` and in the player's own maps folder.
    pub fn list(root: &Path) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for dir in [root.join("maps"), crate::data::user_maps_dir()] {
            if let Ok(rd) = std::fs::read_dir(dir) {
                out.extend(rd.filter_map(|e| e.ok()).filter(|e| e.path().join("map.json").exists()).filter_map(|e| e.file_name().into_string().ok()));
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

/// Top-left cell of a square footprint of `f` cells centred on `p`.
pub fn foot_origin(p: V2, f: i32) -> (i32, i32) {
    let half = f as f32 * CELL * 0.5;
    (((p.x - half + 0.01) / CELL).floor() as i32, ((p.y - half + 0.01) / CELL).floor() as i32)
}

// ---------------------------------------------------------------------------- pathfinding

/// Reusable A* working memory.
#[derive(Default)]
pub struct PathScratch {
    g: Vec<f32>,
    from: Vec<u32>,
    stamp: Vec<u32>,
    gen: u32,
}

#[derive(PartialEq)]
struct Node(f32, u32);
impl Eq for Node {}
impl Ord for Node {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal)
    }
}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// Occupancy value of a cell a field work (sandbags, a trench) stands on: nothing else can be
/// built there, but units cross it and its ground is not locked.
pub const OCC_WORK: u8 = 3;

/// Occupancy value of a cell under water that amphibious land units (`move.amphibious`) drive
/// through along the bottom, and other land units cannot enter.
pub const OCC_DEEP: u8 = 4;

/// Occupancy value of a free cell rubble lies on while `Game.rubble_blocks` is on (a unit's
/// wreck, the ruin of a building, a big piece of debris): land units go round it, buildings may
/// still be put on it.
pub const OCC_RUBBLE: u8 = 5;

/// Occupancy value of a cell a mine lies on, or of the free space kept round it (`sim::stamp_mine`):
/// units cross it, nothing can be built there.
pub const OCC_MINE: u8 = 6;

/// Can a unit stand on a cell with this occupancy value?
pub fn passable(occ: u8) -> bool {
    occ == 0 || occ == OCC_WORK || occ == OCC_MINE
}

/// How a unit gets about on the occupancy grid (`UnitDef::way`): on land, on land and over deep
/// water (amphibious), or on deep water only (ships).
pub const WAY_LAND: u8 = 0;
pub const WAY_AMPH: u8 = 1;
pub const WAY_SEA: u8 = 2;

/// Can a unit that gets about this `way` stand on a cell with this occupancy value?
pub fn passable_for(occ: u8, way: u8) -> bool {
    match way {
        WAY_SEA => occ == OCC_DEEP,
        WAY_AMPH => passable(occ) || occ == OCC_DEEP,
        _ => passable(occ),
    }
}

fn free(occ: &[u8], (n, ny): (i32, i32), x: i32, y: i32, amph: u8) -> bool {
    x >= 0 && y >= 0 && x < n && y < ny && passable_for(occ[(y * n + x) as usize], amph)
}

fn idims((n, ny): Dims) -> (i32, i32) {
    (n as i32, ny as i32)
}

/// True if a straight walk from a to b stays on free cells.
pub fn line_clear(occ: &[u8], n: Dims, a: V2, b: V2, amph: u8) -> bool {
    let d = b - a;
    let steps = (d.len() / (CELL * 0.4)).ceil().max(1.0) as i32;
    let side = d.norm().perp() * 0.5;
    for i in 0..=steps {
        let p = a + d * (i as f32 / steps as f32);
        for q in [p + side, p - side] {
            if !free(occ, idims(n), (q.x / CELL).floor() as i32, (q.y / CELL).floor() as i32, amph) {
                return false;
            }
        }
    }
    true
}

/// Nearest free cell to (cx, cy), searching outward in rings.
pub fn nearest_free(occ: &[u8], n: Dims, cx: i32, cy: i32) -> Option<(i32, i32)> {
    nearest_free_for(occ, n, cx, cy, WAY_LAND)
}

/// Nearest cell to (cx, cy) a unit getting about this way (`WAY_LAND`...) can stand on.
pub fn nearest_free_for(occ: &[u8], n: Dims, cx: i32, cy: i32, amph: u8) -> Option<(i32, i32)> {
    let ni = idims(n);
    if free(occ, ni, cx, cy, amph) {
        return Some((cx, cy));
    }
    for r in 1..60i32 {
        let mut best: Option<(i32, i32, i32)> = None;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                if free(occ, ni, cx + dx, cy + dy, amph) {
                    let d = dx * dx + dy * dy;
                    if best.map_or(true, |b| d < b.2) {
                        best = Some((cx + dx, cy + dy, d));
                    }
                }
            }
        }
        if let Some(b) = best {
            return Some((b.0, b.1));
        }
    }
    None
}

/// Nearest cell to (cx, cy) a land unit can stand on and also walk away from: one that opens onto
/// at least `need` free cells (side by side). A plain `nearest_free` can pick a one-cell hole
/// walled in by buildings; a factory whose door was built over put every unit it made there, and
/// they stood in it for the rest of the game (seen with the zone AI's packed bases).
pub fn nearest_open(occ: &[u8], n: Dims, cx: i32, cy: i32, need: usize) -> Option<(i32, i32)> {
    let ni = idims(n);
    let open = |x: i32, y: i32| -> bool {
        if !free(occ, ni, x, y, WAY_LAND) {
            return false;
        }
        let mut seen: Vec<(i32, i32)> = vec![(x, y)];
        let mut k = 0;
        while k < seen.len() && seen.len() < need {
            let (px, py) = seen[k];
            k += 1;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let q = (px + dx, py + dy);
                if free(occ, ni, q.0, q.1, WAY_LAND) && !seen.contains(&q) {
                    seen.push(q);
                }
            }
        }
        seen.len() >= need
    };
    for r in 0..60i32 {
        let mut ring: Vec<(i32, i32, i32)> = vec![];
        for dy in -r..=r {
            for dx in -r..=r {
                if (dx.abs() == r || dy.abs() == r) && free(occ, ni, cx + dx, cy + dy, WAY_LAND) {
                    ring.push((dx * dx + dy * dy, cy + dy, cx + dx));
                }
            }
        }
        ring.sort_unstable();
        if let Some(&(_, y, x)) = ring.iter().find(|&&(_, y, x)| open(x, y)) {
            return Some((x, y));
        }
    }
    nearest_free(occ, n, cx, cy)
}

/// A* over the occupancy grid. Returns waypoints in reverse order (pop from the back),
/// ending at `to` or the nearest reachable point. `amph`: how the unit gets about (`WAY_LAND`,
/// `WAY_AMPH`: also over `OCC_DEEP` cells, `WAY_SEA`: only there).
pub fn find_path(occ: &[u8], n: Dims, from: V2, to: V2, amph: u8, sc: &mut PathScratch) -> Vec<V2> {
    let dn = idims(n);
    let (ni, nj) = dn;
    let cell = |p: V2| ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32);
    let (sx, sy) = cell(from);
    let (tx0, ty0) = cell(to);
    let Some((tx, ty)) = nearest_free_for(occ, n, tx0.clamp(0, ni - 1), ty0.clamp(0, nj - 1), amph) else {
        return vec![to];
    };
    let goal_pos = if (tx, ty) == (tx0, ty0) { to } else { v2((tx as f32 + 0.5) * CELL, (ty as f32 + 0.5) * CELL) };
    if line_clear(occ, n, from, goal_pos, amph) {
        return vec![goal_pos];
    }
    let cells = n.0 * n.1;
    if sc.g.len() != cells {
        sc.g = vec![0.0; cells];
        sc.from = vec![0; cells];
        sc.stamp = vec![0; cells];
        sc.gen = 0;
    }
    sc.gen += 1;
    let gen = sc.gen;
    let (sx, sy) = (sx.clamp(0, ni - 1), sy.clamp(0, nj - 1));
    let start = (sy * ni + sx) as u32;
    let goal = (ty * ni + tx) as u32;
    let h = |i: u32| -> f32 {
        let (x, y) = ((i as i32 % ni), (i as i32 / ni));
        let (dx, dy) = ((x - tx).abs() as f32, (y - ty).abs() as f32);
        (dx.max(dy) + 0.4142 * dx.min(dy)) * 1.02
    };
    let mut heap = BinaryHeap::new();
    sc.g[start as usize] = 0.0;
    sc.from[start as usize] = start;
    sc.stamp[start as usize] = gen;
    heap.push(Node(h(start), start));
    let mut best = (h(start), start);
    let mut found = false;
    let mut expanded = 0;
    while let Some(Node(f, i)) = heap.pop() {
        if i == goal {
            found = true;
            break;
        }
        let gi = sc.g[i as usize];
        if f > gi + h(i) + 0.001 {
            continue;
        }
        expanded += 1;
        if expanded > 60000 {
            break;
        }
        let hi = h(i);
        if hi < best.0 {
            best = (hi, i);
        }
        let (x, y) = (i as i32 % ni, i as i32 / ni);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let (nx, ny) = (x + dx, y + dy);
            if !free(occ, dn, nx, ny, amph) {
                continue;
            }
            if dx != 0 && dy != 0 && (!free(occ, dn, x + dx, y, amph) || !free(occ, dn, x, y + dy, amph)) {
                continue;
            }
            let j = (ny * ni + nx) as usize;
            let ng = gi + if dx != 0 && dy != 0 { 1.4142 } else { 1.0 };
            if sc.stamp[j] != gen || ng < sc.g[j] {
                sc.stamp[j] = gen;
                sc.g[j] = ng;
                sc.from[j] = i;
                heap.push(Node(ng + h(j as u32), j as u32));
            }
        }
    }
    let end = if found { goal } else { best.1 };
    let center = |i: u32| v2(((i as i32 % ni) as f32 + 0.5) * CELL, ((i as i32 / ni) as f32 + 0.5) * CELL);
    let mut raw = vec![if found { goal_pos } else { center(end) }];
    let mut i = end;
    while i != start {
        i = sc.from[i as usize];
        raw.push(center(i));
    }
    raw.pop();
    raw.push(from);
    raw.reverse();
    // String pulling.
    let mut out = vec![];
    let mut a = 0;
    while a < raw.len() - 1 {
        let mut b = raw.len() - 1;
        while b > a + 1 && !line_clear(occ, n, raw[a], raw[b], amph) {
            b -= 1;
        }
        out.push(raw[b]);
        a = b;
    }
    out.reverse();
    if out.is_empty() {
        out.push(goal_pos);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Variants take their own starts, deposits and slot props; `adapt` drops the deposits of empty slots.
    #[test]
    fn variants_and_adaptive_deposits() {
        let mut m = MapData { nx: 48, ny: 48, starts: vec![v2(10.0, 10.0), v2(80.0, 10.0), v2(10.0, 80.0), v2(80.0, 80.0)], ..Default::default() };
        m.deposits = vec![v2(12.0, 12.0), v2(82.0, 12.0), v2(12.0, 82.0), v2(50.0, 50.0), v2(60.0, 60.0)];
        m.attached = vec![
            Attach { pos: m.deposits[0], start: Some(0), variant: None },
            Attach { pos: m.deposits[1], start: Some(1), variant: None },
            Attach { pos: m.deposits[2], start: Some(2), variant: None },
            Attach { pos: m.deposits[4], start: None, variant: Some(1) },
        ];
        m.props = vec![Prop { def: "x".into(), pos: v2(40.0, 40.0), yaw: 0.0, owner: PROP_SLOT0 + 2 }, Prop { def: "x".into(), pos: v2(80.0, 80.0), yaw: 0.0, owner: 0 }];
        m.variants = vec![Variant { starts: vec![0, 3], points: vec![] }, Variant { starts: vec![2, 1, 0], points: vec![v2(5.0, 5.0)] }];
        assert_eq!(m.variant(0).starts, vec![v2(10.0, 10.0), v2(80.0, 80.0)]);
        let v0 = m.variant(0);
        assert_eq!(v0.deposits, vec![v2(12.0, 12.0), v2(50.0, 50.0)]);
        assert!(v0.props.is_empty(), "slot prop of an unused start and a building at a used start are gone");
        let v1 = m.variant(1);
        assert_eq!(v1.starts, vec![v2(10.0, 80.0), v2(80.0, 10.0), v2(10.0, 10.0)]);
        assert_eq!(v1.deposits.len(), 5);
        assert_eq!(v1.points, vec![v2(5.0, 5.0)]);
        assert_eq!(v1.props.iter().filter(|p| p.owner == PROP_SLOT0).count(), 1, "slot prop follows its start to slot 0");
        // Only slots 0 and 2 are played: the extractors of start 1 are not there.
        let mut g = v1.clone();
        g.adapt(&[0, 2]);
        assert_eq!(g.deposits.len(), 4);
        assert!(!g.deposits.contains(&v2(82.0, 12.0)));
        assert!(g.deposits.contains(&v2(12.0, 12.0)) && g.deposits.contains(&v2(12.0, 82.0)));
        assert!(g.attached.is_empty());
    }

    /// A flat map at height 10 with a bowl (bottom 6) around (40, 40); the sea is at 0. Not
    /// square, so rows and columns cannot be mixed up unnoticed.
    fn bowl() -> MapData {
        let (n, ny) = (48, 44);
        let mut m = MapData { nx: n, ny, heights: vec![10.0; (n + 1) * (ny + 1)], water: 0.0, ..Default::default() };
        for y in 0..=ny {
            for x in 0..=n {
                let d = v2(x as f32 * CELL, y as f32 * CELL).dist(v2(40.0, 40.0));
                m.heights[y * (n + 1) + x] = 6.0 + (d / 5.0).min(4.0);
            }
        }
        m.rebuild_blocked();
        m
    }

    #[test]
    fn lake_above_the_sea() {
        let mut m = bowl();
        let c = v2(40.0, 40.0);
        assert!(m.flood_lake(v2(80.0, 80.0), 8.0).is_err(), "dry ground takes no lake");
        assert!(m.flood_lake(c, -1.0).is_err(), "below the sea");
        let cells = m.flood_lake(c, 8.0).unwrap();
        // Radius 10 at level 8: about pi * 5^2 cells.
        assert!((60..130).contains(&cells), "{cells} cells");
        assert_eq!(m.water_at(c), 8.0);
        assert_eq!(m.surface(c), 8.0);
        assert_eq!(m.water_at(v2(80.0, 80.0)), 0.0);
        assert_eq!(m.surface(v2(80.0, 80.0)), 10.0);
        // Water stops land units but not amphibious ones (they float), the far ground stops nobody.
        let (cx, cy) = m.cell_of(c);
        assert_eq!(m.blocked[m.idx(cx, cy)], OCC_DEEP);
        let mut deep = m.clone();
        deep.heights.iter_mut().for_each(|h| *h -= 3.0);
        deep.rebuild_blocked();
        assert_eq!(deep.blocked[m.idx(cx, cy)], OCC_DEEP, "5 under the lake: amphibious units float over it");
        assert_eq!(m.blocked[40 * m.nx + 40], 0);
        // The pointer ray stops at the lake's surface.
        let hit = m.raycast(Vec3::new(40.0, 50.0, 40.0), Vec3::NEG_Y).unwrap();
        assert!((hit.y - 8.0).abs() < 0.01, "{hit}");
        // A second click replaces the lake; draining leaves nothing behind.
        m.flood_lake(c, 9.0).unwrap();
        assert_eq!(m.lakes, vec![9.0]);
        assert!(m.remove_lake(c));
        assert!(m.lakes.is_empty() && m.lake_of.is_empty());
        assert_eq!(m.blocked[m.idx(cx, cy)], 0);
    }

    /// On a map wider than deep the far corner is reachable and nothing is read past the rows.
    #[test]
    fn rectangular_paths() {
        let (n, ny) = (60, 20);
        let mut m = MapData { nx: n, ny, heights: vec![5.0; (n + 1) * (ny + 1)], water: 0.0, ..Default::default() };
        // A wall across x = 60 with a gap at the far edge (z 36..40).
        for y in 0..=16 {
            m.heights[y * (n + 1) + 30] = 40.0;
        }
        m.rebuild_blocked();
        assert_eq!(m.blocked.len(), n * ny);
        assert_eq!(m.center(), v2(60.0, 20.0));
        assert!(!m.inside(10, 25) && m.inside(55, 15));
        let to = v2(110.0, 5.0);
        let path = find_path(&m.blocked, m.dims(), v2(5.0, 5.0), to, WAY_LAND, &mut PathScratch::default());
        assert!(path[0].dist(to) < 0.01, "{path:?}");
        assert!(path.iter().any(|p| p.y > 30.0), "goes round the wall through the gap: {path:?}");
        assert!((m.h(v2(119.0, 39.0)) - 5.0).abs() < 0.01);
        let hit = m.raycast(Vec3::new(100.0, 50.0, 30.0), Vec3::NEG_Y).unwrap();
        assert!((hit.y - 5.0).abs() < 0.01 && (hit.z - 30.0).abs() < 0.01, "{hit}");
    }

    #[test]
    fn lakes_survive_saving() {
        let mut m = bowl();
        m.name = "lake test".into();
        m.flood_lake(v2(40.0, 40.0), 8.0).unwrap();
        let dir = std::env::temp_dir().join(format!("lr-lake-test-{}", std::process::id()));
        m.save(&dir).unwrap();
        let back = MapData::load(&dir).unwrap();
        assert_eq!(back.lakes, m.lakes);
        assert_eq!(back.lake_of, m.lake_of);
        assert_eq!(back.blocked, m.blocked);
        assert_eq!((back.nx, back.ny), (48, 44));
        assert_eq!(back.heights.len(), m.heights.len());
        assert!(back.heights.iter().zip(&m.heights).all(|(a, b)| (a - b).abs() < 0.01));
        m.clear_lakes();
        m.save(&dir).unwrap();
        assert!(!dir.join("lakes.png").exists());
        assert!(MapData::load(&dir).unwrap().lakes.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
