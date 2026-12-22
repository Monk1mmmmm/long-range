//! In-game UI in one egui pass: camera, selection and order input, world overlays
//! (icons, bars, blips) and the HUD panels. Everything is painted by hand on egui layers.
use super::cursor::CursorKind;
use super::icons;
use super::intel::{FogGrid, IntelMemory};
use super::terrain::{minimap_pixels, MainCamera};
use super::{Interp, Loadout, LocalCommands, Mode, ViewState};
use crate::ai::assign;
use crate::data::{DefId, Defs, UnitDef};
use crate::i18n::{unit_desc, unit_name, weapon_name};
use crate::map::*;
use crate::sim::*;
use crate::net::Mark;
use crate::sim::Command;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Stroke, StrokeKind, TextureHandle};
use bevy_egui::EguiContexts;
use std::collections::HashMap;

/// This frame's units by id (only looked up and listed in sorted order: the faster hasher changes nothing).
type Infos = bevy::platform::collections::HashMap<u32, Info>;

pub const FOV: f32 = 0.785;
const TOP: f32 = 30.0;
const MM: f32 = 200.0;
const PANEL_H: f32 = 150.0;

#[derive(Resource, Default)]
pub struct HudAssets {
    icons: HashMap<DefId, TextureHandle>,
    portraits: HashMap<DefId, Option<TextureHandle>>,
    blip: Option<TextureHandle>,
    orders: std::sync::Arc<HashMap<&'static str, TextureHandle>>,
    minimap: Option<TextureHandle>,
}

impl HudAssets {
    fn icon(&mut self, ctx: &egui::Context, d: &UnitDef) -> TextureHandle {
        self.icons
            .entry(d.idx)
            .or_insert_with(|| {
                let px = icons::render(&d.icon, d.tier);
                ctx.load_texture(format!("icon_{}", d.id), egui::ColorImage::from_rgba_unmultiplied([icons::ICON, icons::ICON], &px), egui::TextureOptions::LINEAR)
            })
            .clone()
    }
    /// Textures of the order-button icons, created on first use.
    /// Shared, so the several panels asking for it each frame clone a pointer, not the map.
    fn order_icons(&mut self, ctx: &egui::Context) -> std::sync::Arc<HashMap<&'static str, TextureHandle>> {
        if self.orders.is_empty() {
            let mut orders = HashMap::new();
            for k in ["move", "attack_move", "patrol", "ground", "reclaim", "stop", "pause", "resume", "repeat", "upgrade", "assist", "mass", "energy", "time", "power", "capture", "revive", "terraform", "load", "unload", "ferry", "flag", "dig", "hold"] {
                // Made near the pixel size the buttons show them at (24 points): sharper than
                // shrinking the big sheet texture, which egui does without mipmaps.
                let n = ((24.0 * ctx.pixels_per_point()).round() as usize).clamp(20, icons::ICON);
                let px = icons::render_order_sized(k, n);
                orders.insert(k, ctx.load_texture(format!("order_{k}"), egui::ColorImage::from_rgba_unmultiplied([n, n], &px), egui::TextureOptions::LINEAR));
            }
            self.orders = std::sync::Arc::new(orders);
        }
        self.orders.clone()
    }
    fn portrait(&mut self, ctx: &egui::Context, d: &UnitDef) -> Option<TextureHandle> {
        self.portraits
            .entry(d.idx)
            .or_insert_with(|| {
                let p = d.portrait.as_ref()?;
                let img = image::open(crate::data::asset_root().join(p)).ok()?.into_rgba8();
                Some(ctx.load_texture(format!("portrait_{}", d.id), egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), egui::TextureOptions::LINEAR))
            })
            .clone()
    }
}

/// `k` of the points `pts` (fewer than there are) spread evenly over them: the first is the one
/// furthest from their middle (an end of a line), each next the one furthest from those taken,
/// then a few rounds of moving each to the middle point (medoid) of the points nearest to it.
fn spread(pts: &[V2], k: usize) -> Vec<V2> {
    let mid = pts.iter().fold(v2(0.0, 0.0), |a, p| a + *p) * (1.0 / pts.len() as f32);
    let far = |from: &dyn Fn(V2) -> f32| (0..pts.len()).max_by(|a, b| from(pts[*a]).total_cmp(&from(pts[*b]))).unwrap();
    let mut pick = vec![far(&|p| p.dist(mid))];
    while pick.len() < k {
        pick.push(far(&|p| pick.iter().map(|i| p.dist(pts[*i])).fold(f32::MAX, f32::min)));
    }
    for _ in 0..8 {
        let owner: Vec<usize> = pts.iter().map(|p| (0..k).min_by(|a, b| p.dist(pts[pick[*a]]).total_cmp(&p.dist(pts[pick[*b]]))).unwrap()).collect();
        let mut moved = false;
        for c in 0..k {
            let group: Vec<usize> = (0..pts.len()).filter(|i| owner[*i] == c).collect();
            let cost = |m: usize| group.iter().map(|i| pts[*i].dist(pts[m])).sum::<f32>();
            if let Some(best) = group.iter().copied().min_by(|a, b| cost(*a).total_cmp(&cost(*b))) {
                if best != pick[c] && cost(best) + 1e-3 < cost(pick[c]) && !pick.contains(&best) {
                    pick[c] = best;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    pick.into_iter().map(|i| pts[i]).collect()
}

/// Ferry routes and beacons.
const FERRY_COLOR: Color = Color::srgba(0.75, 0.6, 1.0, 0.85);

/// Can a `rider` get into `host`? Air transports take whatever is carriable, land transports and buildings infantry only.
fn rides_in(rider: &UnitDef, host: &UnitDef) -> bool {
    host.transport.is_some() && crate::sim::fits(host, rider) && (!host.is_garrison() || rider.is_infantry())
}

/// Plain per-frame copy of a unit's state, so UI code does not juggle ECS borrows.
#[derive(Clone)]
struct Info {
    id: u32,
    def: DefId,
    owner: u8,
    pos: V2,
    y: f32,
    yaw: f32,
    hp: f32,
    built: Option<f32>,
    upg: Option<f32>,
    orders: Vec<Order>,
    weapons: Vec<WeaponState>,
    factory: Option<Factory>,
    work: u32,
    /// In direct sight of the local team (not just on radar).
    seen: bool,
    paused: bool,
    /// Told to stand its ground (`sim::tactics` off).
    hold_ground: bool,
    /// Progress of somebody's capture of this unit.
    capture: Option<f32>,
    /// The factory or transport the unit is inside (0 = none).
    host: u32,
    /// Binoculars: where they look, and the enemy they follow (0 = none).
    look: f32,
    lock: u32,
    /// Reactive armor charges left (units that have it).
    reactive: Option<u8>,
    /// Seconds of repair lockout left after a hit (`sim::Hurt`).
    hurt: Option<f32>,
}

/// Does the unit have tactics of its own to switch off (`Command::HoldGround`)?
fn tactical(fr: &Frame, u: &Info) -> bool {
    let d = fr.d(u.def);
    fr.defs.rules.tactics && !d.is_structure() && !d.is_air()
}

#[derive(Clone, Copy, PartialEq)]
enum Contact {
    /// In sight right now.
    Visible,
    /// On radar right now.
    Radar,
    /// Remembered position, not currently detected.
    Stale,
}

struct Seen {
    id: u32,
    def: Option<DefId>,
    owner: u8,
    pos: V2,
    sp: Pos2,
    on_screen: bool,
    rpx: f32,
    contact: Contact,
    mine: bool,
    enemy: bool,
    fade: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum MoveKind {
    Move,
    AttackMove,
    Patrol,
}

/// What a right-click would do with the current selection (shown by the cursor before the click).
enum Context {
    Attack(u32),
    /// A remembered building: shell the spot where it stood.
    AttackGround(V2),
    Capture(Vec<u32>, u32),
    /// Infantry capture the building (lobby option), the rest of the selection attacks it.
    Seize { capture: Vec<u32>, attack: Vec<u32>, id: u32 },
    Load(Vec<u32>, u32),
    /// A beacon of our ferry routes: `riders` go there and wait to be carried (factories rally there),
    /// `ships` (transports) join the route of transport `host`.
    Ferry { riders: Vec<u32>, ships: Vec<u32>, beacon: V2, host: Option<u32> },
    Assist(Vec<u32>, u32),
    /// `reclaim` take the wreck apart, `revive` bring it back (scavengers on a whole wreck).
    Wreck { reclaim: Vec<u32>, revive: Vec<u32>, id: u32 },
    /// A tree or rock.
    Feature(Vec<u32>, u32),
    /// An own trench: the infantry spread out along it (unit ids and their spots), the rest of
    /// the selection moves to the click.
    Trench(Vec<u32>, Vec<V2>),
    Move,
}

#[derive(SystemParam)]
pub struct UiParams<'w, 's> {
    contexts: EguiContexts<'w, 's>,
    defs: Res<'w, Defs>,
    game: Res<'w, Game>,
    map: Res<'w, MapData>,
    view: ResMut<'w, ViewState>,
    out: ResMut<'w, LocalCommands>,
    assets: ResMut<'w, HudAssets>,
    mem: Res<'w, IntelMemory>,
    fog: Res<'w, FogGrid>,
    time: Res<'w, Time>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    gizmos: Gizmos<'w, 's>,
    #[allow(clippy::type_complexity)]
    units: Query<'w, 's, (&'static Unit, &'static Interp, &'static Health, &'static Intel, &'static Orders, Option<&'static Weapons>, Option<&'static Factory>, Option<&'static Builder>, Option<&'static UnderConstruction>, Option<&'static Upgrading>, Option<&'static Hosted>, Has<Paused>, (Option<&'static Capture>, Option<&'static Reactive>, Option<&'static Hurt>, Option<&'static Disguise>, Has<HoldGround>))>,
    ui_sounds: ResMut<'w, super::sound::UiSounds>,
    marks: ResMut<'w, super::marks::Marks>,
    cursor: ResMut<'w, super::cursor::CursorWant>,
    wrecks: Query<'w, 's, &'static Wreck>,
    features: Res<'w, Features>,
    camera: Query<'w, 's, (&'static mut Transform, &'static mut Projection), With<MainCamera>>,
    settings: ResMut<'w, crate::settings::Settings>,
    started: Res<'w, crate::settings::StartSettings>,
    render_errors: Res<'w, crate::settings::RenderErrors>,
    adapter: Option<Res<'w, bevy::render::renderer::RenderAdapterInfo>>,
}

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}
fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
fn bcol(c: Color32) -> Color {
    Color::srgba_u8(c.r(), c.g(), c.b(), c.a())
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(Pos2::new(x, y), egui::vec2(w, h))
}
const UV: egui::Rect = egui::Rect { min: Pos2 { x: 0.0, y: 0.0 }, max: Pos2 { x: 1.0, y: 1.0 } };

fn path_len(p: &[V2]) -> f32 {
    p.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// `n` evenly spaced points (with tangents) along a polyline.
fn resample(path: &[V2], n: usize) -> Vec<(V2, V2)> {
    let total = path_len(path);
    if path.len() < 2 || total < 0.01 {
        return vec![(path[0], v2(1.0, 0.0)); n];
    }
    let mut out = vec![];
    for k in 0..n {
        let want = if n > 1 { total * k as f32 / (n - 1) as f32 } else { total * 0.5 };
        let mut acc = 0.0;
        let mut res = (*path.last().unwrap(), (path[path.len() - 1] - path[path.len() - 2]).norm());
        for w in path.windows(2) {
            let l = w[0].dist(w[1]);
            if acc + l >= want && l > 0.0 {
                res = (w[0].lerp(w[1], (want - acc) / l), (w[1] - w[0]).norm());
                break;
            }
            acc += l;
        }
        out.push(res);
    }
    out
}

/// Everything the input and drawing helpers need, bundled.
struct Frame<'a> {
    defs: &'a Defs,
    game: &'a Game,
    map: &'a MapData,
    infos: &'a Infos,
    seen: &'a [Seen],
    team: u8,
    sw: f32,
    sh: f32,
    mouse: Pos2,
}

impl Frame<'_> {
    /// The beacons (pickup points) of the ferry routes of player `me`'s transports.
    fn beacons(&self, me: u8) -> Vec<V2> {
        let mut ships: Vec<&Info> = self.infos.values().filter(|u| u.owner == me && u.host == 0 && ferries(self.d(u.def))).collect();
        ships.sort_by_key(|u| u.id);
        let mut out: Vec<V2> = vec![];
        for u in ships {
            for o in &u.orders {
                if let Order::Ferry { pos, pick: true } = o {
                    if !out.iter().any(|b| b.dist(*pos) < 4.0) {
                        out.push(*pos);
                    }
                }
            }
        }
        out
    }
    /// Our beacon under a click at `p`, if any.
    fn beacon_near(&self, me: u8, p: V2) -> Option<V2> {
        self.beacons(me).into_iter().filter(|b| b.dist(p) < 4.0).min_by(|a, b| a.dist(p).partial_cmp(&b.dist(p)).unwrap())
    }
    /// A transport of player `me` flying the route of beacon `b` (lowest id), leaving out `but`:
    /// the one others join by assisting it.
    fn beacon_ship(&self, me: u8, b: V2, but: &[u32]) -> Option<u32> {
        self.infos
            .values()
            .filter(|u| u.owner == me && u.host == 0 && !but.contains(&u.id) && ferries(self.d(u.def)))
            .filter(|u| u.orders.iter().any(|o| matches!(o, Order::Ferry { pos, pick: true } if pos.dist(b) < 4.0)) && u.orders.iter().any(|o| matches!(o, Order::Ferry { pick: false, .. })))
            .map(|u| u.id)
            .min()
    }
    /// Selected units that can wait at a beacon, and factories (they rally there).
    fn ferry_riders(&self, units: &[&Info]) -> Vec<u32> {
        units.iter().filter(|u| carriable(self.d(u.def)) || self.d(u.def).is_factory()).map(|u| u.id).collect()
    }
    fn selected<'b>(&'b self, view: &ViewState) -> Vec<&'b Info> {
        view.sel.iter().filter_map(|id| self.infos.get(id)).filter(|u| u.owner == view.me).collect()
    }
    /// The infantry inside the selected own buildings: move orders for the buildings go to them.
    fn garrison_riders(&self, view: &ViewState) -> Vec<&Info> {
        let held: Vec<u32> = self.selected(view).iter().filter(|u| self.d(u.def).is_garrison() && self.d(u.def).is_structure()).map(|u| u.id).collect();
        if held.is_empty() {
            return vec![];
        }
        let mut riders: Vec<&Info> = self.infos.values().filter(|r| r.owner == view.me && r.built.is_none() && held.contains(&r.host)).collect();
        riders.sort_by_key(|r| r.id);
        riders
    }
    /// Garrisonable buildings our own units are inside.
    fn occupied(&self, view: &ViewState) -> std::collections::HashSet<u32> {
        self.infos
            .values()
            .filter(|r| r.owner == view.me && r.built.is_none())
            .filter_map(|r| self.infos.get(&r.host))
            .filter(|h| self.d(h.def).is_garrison() && self.d(h.def).is_structure())
            .map(|h| h.id)
            .collect()
    }
    fn d(&self, id: DefId) -> &UnitDef {
        self.defs.get(id)
    }
    /// An attack circle, Ctrl+R style: the known enemies in it (seen or on radar) are shared out among
    /// the armed non-artillery units of `ids`, each taking a run of nearby targets, about as many as
    /// the others, then the rest of what it can hit nearest first (so it fights on until the circle is
    /// clear). Returns (unit, orders); units left out (artillery, nothing to hit) shell the circle.
    fn spread_attack(&self, ids: &[u32], c: V2, r: f32) -> Vec<(u32, Vec<Order>)> {
        use crate::data::WeaponKind as K;
        let mut units: Vec<&Info> = ids
            .iter()
            .filter_map(|id| self.infos.get(id))
            .filter(|u| {
                let d = self.d(u.def);
                u.host == 0 && d.armed() && !d.is_scavenger() && !d.is_structure() && !d.weapons.iter().any(|w| matches!(w.kind, K::Arc | K::HighArc))
            })
            .collect();
        units.sort_by_key(|u| u.id);
        let mut targets: Vec<(u32, V2, Option<bool>)> = self
            .seen
            .iter()
            .filter(|s| s.enemy && s.contact != Contact::Stale && s.pos.dist(c) <= r)
            .map(|s| (s.id, s.pos, s.def.map(|d| self.d(d).is_air())))
            .collect();
        targets.sort_by_key(|t| t.0);
        let hits = |u: &Info, air: Option<bool>| self.d(u.def).weapons.iter().any(|w| if air == Some(true) { w.hits_air } else { w.hits_land });
        units.retain(|u| targets.iter().any(|t| hits(u, t.2)));
        if units.is_empty() || targets.len() < 2 {
            return vec![];
        }
        let cap = targets.len().div_ceil(units.len());
        let mut lists: Vec<Vec<usize>> = vec![vec![]; units.len()];
        let mut ends: Vec<V2> = units.iter().map(|u| u.pos).collect();
        for (t, (_, pos, air)) in targets.iter().enumerate() {
            let best = (0..units.len()).filter(|k| hits(units[*k], *air)).min_by(|a, b| {
                let key = |k: usize| (lists[k].len() >= cap, ends[k].dist(*pos));
                let (ka, kb) = (key(*a), key(*b));
                ka.0.cmp(&kb.0).then(ka.1.partial_cmp(&kb.1).unwrap_or(std::cmp::Ordering::Equal))
            });
            if let Some(k) = best {
                ends[k] = *pos;
                lists[k].push(t);
            }
        }
        (0..units.len())
            .map(|k| {
                let mut list = lists[k].clone();
                let mut rest: Vec<usize> = (0..targets.len()).filter(|t| !list.contains(t) && hits(units[k], targets[*t].2)).collect();
                let from = ends[k];
                rest.sort_by(|a, b| targets[*a].1.dist(from).partial_cmp(&targets[*b].1.dist(from)).unwrap_or(std::cmp::Ordering::Equal));
                list.extend(rest);
                (units[k].id, list.into_iter().map(|t| Order::Attack(targets[t].0)).collect())
            })
            .collect()
    }
    /// Those of `units` that can storm `s`, a visible building with enemy infantry inside.
    fn stormers(&self, units: &[&Info], s: &Seen) -> Vec<u32> {
        let Some(hd) = s.def.map(|d| self.d(d)).filter(|d| d.is_garrison() && s.enemy && s.contact == Contact::Visible) else { return vec![] };
        if !self.infos.values().any(|r| r.host == s.id && r.built.is_none()) {
            return vec![];
        }
        units.iter().filter(|u| self.d(u.def).assault > 0.0 && rides_in(self.d(u.def), hd)).map(|u| u.id).collect()
    }

    /// Infantry sent into (or to storm) building `b`; men inside another building step out
    /// towards it first.
    fn send_in(&self, b: u32, ids: Vec<u32>, near: V2, shift: bool, out: &mut Vec<Command>) {
        let (out_of, rest): (Vec<u32>, Vec<u32>) = ids.into_iter().partition(|id| self.infos.get(id).is_some_and(|u| u.host != 0));
        if !out_of.is_empty() {
            let at = self.infos.get(&b).map_or(near, |u| u.pos);
            out.push(Command::Orders { ids: out_of.clone(), orders: vec![Order::Move(at)], queue: shift });
            out.push(Command::Orders { ids: out_of, orders: vec![Order::Load(b)], queue: true });
        }
        if !rest.is_empty() {
            out.push(Command::Orders { ids: rest, orders: vec![Order::Load(b)], queue: shift });
        }
    }

    /// A Load circle dragged with infantry selected: every building in it they can garrison
    /// (centre within the circle or its footprint touching it). Own and empty ones are filled,
    /// each man to the nearest one with room left; ones enemy infantry hold are stormed first,
    /// nearest first, by the men with `assault` nearest to each, until their summed assault beats the
    /// holders' (x `garrison_defense` x 1.5, as the AI does) or the men run out. Stormers left over
    /// join the nearest storm. Men already inside a building in the circle stay where they are.
    /// Returns (building, men, storm) in a fixed order; the men are in id order.
    /// `storm_only` (an attack circle): only the buildings enemy infantry hold, nobody is sent
    /// into own or empty ones.
    fn occupy_area(&self, units: &[&Info], c: V2, r: f32, storm_only: bool) -> Vec<(u32, Vec<u32>, bool)> {
        struct Target<'d> {
            id: u32,
            pos: V2,
            d: &'d UnitDef,
            room: i32,
            /// Holders' summed assault x `garrison_defense` (0 = nobody hostile inside).
            hold: f32,
            men: Vec<u32>,
        }
        let mut targets: Vec<Target> = vec![];
        // Own and neutral buildings count also in the fog (remembered ones); enemy ones only in sight.
        for s in self.seen.iter().filter(|s| s.contact == Contact::Visible || !s.enemy) {
            let Some(d) = s.def.map(|d| self.d(d)).filter(|d| d.is_garrison() && d.is_structure()) else { continue };
            if !self.infos.get(&s.id).is_some_and(|i| i.built.is_none() && i.hp > 0.0) || s.pos.dist(c) > r + d.footprint.max(1) as f32 * CELL * 0.5 {
                continue;
            }
            let riders: Vec<&Info> = self.infos.values().filter(|i| i.host == s.id && i.built.is_none() && i.hp > 0.0).collect();
            let used: i32 = riders.iter().map(|i| self.d(i.def).cargo as i32).sum();
            let cap = d.transport.as_ref().map_or(0, |t| t.capacity as i32);
            if s.enemy {
                // An enemy building nobody holds cannot be entered (a map building held by
                // nobody goes back to the neutral side).
                if riders.is_empty() {
                    continue;
                }
                let hold = riders.iter().map(|i| self.d(i.def).assault).sum::<f32>() * self.defs.rules.garrison_defense;
                targets.push(Target { id: s.id, pos: s.pos, d, room: cap, hold: hold.max(0.01), men: vec![] });
            } else if !storm_only && (self.game.team_of(s.owner) == self.team || s.owner == NEUTRAL) {
                targets.push(Target { id: s.id, pos: s.pos, d, room: cap - used, hold: 0.0, men: vec![] });
            }
        }
        if targets.is_empty() {
            return vec![];
        }
        let inside = |u: &Info| targets.iter().any(|t| t.id == u.host);
        let mut men: Vec<&Info> = units.iter().copied().filter(|u| {
            let d = self.d(u.def);
            d.is_infantry() && carriable(d) && !d.is_structure() && !d.is_plane() && u.built.is_none() && !inside(u)
        }).collect();
        men.sort_by_key(|u| u.id);
        if men.is_empty() {
            return vec![];
        }
        let mid = men.iter().fold(v2(0.0, 0.0), |a, u| a + u.pos) * (1.0 / men.len() as f32);
        let mut free = vec![true; men.len()];
        let fits = |m: &Info, t: &Target| rides_in(self.d(m.def), t.d);
        let stormer = |m: &Info, t: &Target| fits(m, t) && self.d(m.def).assault > 0.0;
        // Storms first, the nearest enemy building first.
        let mut order: Vec<usize> = (0..targets.len()).filter(|k| targets[*k].hold > 0.0).collect();
        order.sort_by(|a, b| targets[*a].pos.dist(mid).total_cmp(&targets[*b].pos.dist(mid)).then(targets[*a].id.cmp(&targets[*b].id)));
        for &k in &order {
            let mut cand: Vec<usize> = (0..men.len()).filter(|i| free[*i] && stormer(men[*i], &targets[k])).collect();
            cand.sort_by(|a, b| men[*a].pos.dist(targets[k].pos).total_cmp(&men[*b].pos.dist(targets[k].pos)));
            let mut power = 0.0;
            for i in cand {
                if power > targets[k].hold * 1.5 {
                    break;
                }
                power += self.d(men[i].def).assault;
                free[i] = false;
                targets[k].men.push(men[i].id);
            }
        }
        // Then fill the own and empty buildings: the nearest man and building with room first.
        let mut pairs: Vec<(f32, usize, usize)> = vec![];
        for (i, m) in men.iter().enumerate() {
            for (k, t) in targets.iter().enumerate() {
                if free[i] && t.hold <= 0.0 && fits(m, t) {
                    pairs.push((m.pos.dist(t.pos), i, k));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        for (_, i, k) in pairs {
            let slots = self.d(men[i].def).cargo.max(1) as i32;
            if free[i] && targets[k].room >= slots {
                targets[k].room -= slots;
                free[i] = false;
                targets[k].men.push(men[i].id);
            }
        }
        // Stormers without a building to go to join the nearest storm.
        for i in 0..men.len() {
            if !free[i] {
                continue;
            }
            let near = order.iter().copied().filter(|k| stormer(men[i], &targets[*k])).min_by(|a, b| men[i].pos.dist(targets[*a].pos).total_cmp(&men[i].pos.dist(targets[*b].pos)));
            if let Some(k) = near {
                free[i] = false;
                targets[k].men.push(men[i].id);
            }
        }
        targets
            .into_iter()
            .filter(|t| !t.men.is_empty())
            .map(|mut t| {
                t.men.sort_unstable();
                (t.id, t.men, t.hold > 0.0)
            })
            .collect()
    }

    /// Right-click on a finished trench piece (anybody's: trenches shelter whoever stands in them)
    /// that no enemy infantry hold: the selected infantry spread out over the whole trench (every
    /// such piece joined to it, diagonals too), one per piece, evenly over its
    /// length when there are fewer men than pieces, and pieces that other men of ours already
    /// hold left to them while there are enough free ones. None when no infantry is selected.
    fn trench_spots(&self, s: &Seen, units: &[&Info]) -> Option<(Vec<u32>, Vec<V2>)> {
        let enemy_in = |p: V2| {
            self.seen.iter().any(|o| {
                o.enemy && o.contact == Contact::Visible && (o.pos.x - p.x).abs() <= CELL * 0.5 && (o.pos.y - p.y).abs() <= CELL * 0.5 && o.def.is_some_and(|d| self.d(d).is_infantry())
            })
        };
        let is_piece = |s: &Seen| {
            s.contact == Contact::Visible
                && s.def.and_then(|d| self.d(d).work()).is_some_and(|w| w.1 > 0.0)
                && self.infos.get(&s.id).is_some_and(|i| i.built.is_none() && i.hp > 0.0)
                && !enemy_in(s.pos)
        };
        if !is_piece(s) {
            return None;
        }
        let men: Vec<&Info> = units.iter().copied().filter(|u| {
            let d = self.d(u.def);
            d.is_infantry() && !d.is_structure() && !d.is_plane()
        }).collect();
        if men.is_empty() {
            return None;
        }
        // The trench: every piece reached from the clicked one in steps of one cell.
        let all: Vec<V2> = self.seen.iter().filter(|o| is_piece(o)).map(|o| o.pos).collect();
        let mut pieces = vec![s.pos];
        let mut open = vec![s.pos];
        let mut left: Vec<V2> = all.into_iter().filter(|p| p.dist(s.pos) > 0.1).collect();
        while let Some(p) = open.pop() {
            if pieces.len() >= 1000 {
                break;
            }
            let (near, far): (Vec<V2>, Vec<V2>) = left.into_iter().partition(|q| (q.x - p.x).abs() < CELL * 1.5 && (q.y - p.y).abs() < CELL * 1.5);
            left = far;
            pieces.extend(&near);
            open.extend(near);
        }
        pieces.sort_by(|a, b| (a.x, a.y).partial_cmp(&(b.x, b.y)).unwrap());
        // Pieces our other infantry already stand in.
        let picked: Vec<u32> = men.iter().map(|u| u.id).collect();
        let held = |p: V2| {
            self.infos.values().any(|o| {
                self.game.team_of(o.owner) == self.team && o.host == 0 && !picked.contains(&o.id) && self.d(o.def).is_infantry() && (o.pos.x - p.x).abs() <= CELL * 0.5 && (o.pos.y - p.y).abs() <= CELL * 0.5
            })
        };
        let free: Vec<V2> = pieces.iter().copied().filter(|p| !held(*p)).collect();
        let pool = if free.len() >= men.len() { free } else { pieces };
        let n = men.len();
        let spots: Vec<V2> = if n >= pool.len() {
            (0..n).map(|k| pool[k % pool.len()]).collect()
        } else if n == 1 {
            vec![*pool.iter().min_by(|a, b| a.dist(s.pos).total_cmp(&b.dist(s.pos))).unwrap()]
        } else {
            spread(&pool, n)
        };
        let from: Vec<V2> = men.iter().map(|u| u.pos).collect();
        let asg = assign(&from, &spots);
        Some((men.iter().map(|u| u.id).collect(), asg.iter().map(|k| spots[*k]).collect()))
    }

    fn formation(&self, units: &[&Info], path: &[V2]) -> Vec<V2> {
        let n = units.len();
        if n == 0 {
            return vec![];
        }
        let maxr = units.iter().map(|u| self.d(u.def).radius()).fold(0.0, f32::max);
        let spacing = maxr * 2.0 + 1.0;
        let len = path_len(path);
        let mut pts = vec![];
        if len < 2.5 || path.len() < 2 {
            let c = path[0];
            if n == 1 {
                return vec![c];
            }
            let centroid = units.iter().fold(v2(0.0, 0.0), |a, u| a + u.pos) * (1.0 / n as f32);
            let fwd = if c.dist(centroid) > 1.0 { (c - centroid).norm() } else { v2(0.0, -1.0) };
            let side = fwd.perp();
            let cols = ((n as f32).sqrt() * 1.35).ceil().max(1.0) as usize;
            let rows = (n + cols - 1) / cols;
            for k in 0..n {
                let (col, row) = (k % cols, k / cols);
                let in_row = if row == rows - 1 { n - row * cols } else { cols };
                let x = (col as f32 - (in_row as f32 - 1.0) * 0.5) * spacing;
                let y = ((rows as f32 - 1.0) * 0.5 - row as f32) * spacing;
                pts.push(self.map.clamp(c + side * x + fwd * y));
            }
        } else {
            let per_rank = ((len / spacing).floor() as usize + 1).clamp(1, n);
            let ranks = (n + per_rank - 1) / per_rank;
            let mut left = n;
            for r in 0..ranks {
                let m = left.min(per_rank);
                left -= m;
                for (p, tan) in resample(path, m) {
                    pts.push(self.map.clamp(p - tan.perp() * (r as f32 * spacing)));
                }
            }
        }
        pts
    }

    /// Move-type orders with BAR-like spreading: a drawn line distributes the units along it,
    /// a plain click arranges them in a loose block.
    fn order_move(&self, view: &ViewState, path: &[V2], kind: MoveKind, queue: bool, out: &mut Vec<Command>) {
        let units = self.selected(view);
        let mk = |p: V2| match kind {
            MoveKind::Move => Order::Move(p),
            MoveKind::AttackMove => Order::AttackMove(p),
            MoveKind::Patrol => Order::Patrol(p),
        };
        let end = *path.last().unwrap();
        let rally: Vec<u32> = units.iter().filter(|u| self.d(u.def).is_factory()).map(|u| u.id).collect();
        if !rally.is_empty() {
            out.push(Command::Orders { ids: rally, orders: vec![mk(end)], queue });
        }
        let mut movers: Vec<&Info> = units.iter().copied().filter(|u| !self.d(u.def).is_structure()).collect();
        // Infantry in selected buildings leave them and go too.
        movers.extend(self.garrison_riders(view).into_iter().filter(|r| !self.d(r.def).is_plane()));
        if movers.is_empty() {
            return;
        }
        let pts = self.formation(&movers, path);
        let from: Vec<V2> = movers
            .iter()
            .map(|u| {
                if queue {
                    for o in u.orders.iter().rev() {
                        if let Order::Move(p) | Order::AttackMove(p) | Order::Patrol(p) | Order::Build { pos: p, .. } = o {
                            return *p;
                        }
                    }
                }
                u.pos
            })
            .collect();
        let asg = assign(&from, &pts);
        out.push(Command::Orders { ids: movers.iter().map(|u| u.id).collect(), orders: asg.iter().map(|k| mk(pts[*k])).collect(), queue });
    }

    /// Selected infantry that can capture `s` (`Game.infantry_capture`, `sim::seizable`).
    fn seizers(&self, units: &[&Info], s: &Seen) -> Vec<u32> {
        let Some(t) = s.def.map(|d| self.d(d)) else { return vec![] };
        if !self.game.infantry_capture || s.contact == Contact::Stale {
            return vec![];
        }
        units.iter().filter(|u| self.d(u.def).is_infantry() && !self.d(u.def).is_structure() && can_seize_def(Some(self.d(u.def)), t)).map(|u| u.id).collect()
    }

    /// The context order of a right-click at `ground` with `hover` under the pointer.
    fn context(&self, view: &ViewState, hover: Option<usize>, ground: V2, wrecks: &[(u32, V2, f32, f32)], features: &Features) -> Context {
        let units = self.selected(view);
        if let Some(h) = hover {
            let s = &self.seen[h];
            // A trench nobody hostile holds, whoever dug it: our infantry man it.
            if let Some((ids, spots)) = self.trench_spots(s, &units) {
                return Context::Trench(ids, spots);
            }
            if s.enemy {
                // A building enemy infantry hold: our infantry storm it.
                let inf = self.stormers(&units, s);
                if !inf.is_empty() {
                    return Context::Load(inf, s.id);
                }
                // With infantry capture on: our infantry take the building over.
                let capture = self.seizers(&units, s);
                if !capture.is_empty() {
                    let attack = view.sel.iter().copied().filter(|id| !capture.contains(id)).collect();
                    return Context::Seize { capture, attack, id: s.id };
                }
                return if s.contact == Contact::Stale { Context::AttackGround(s.pos) } else { Context::Attack(s.id) };
            } else if self.game.team_of(s.owner) != self.team {
                // An empty building: infantry go in.
                if let Some(hd) = s.def.map(|d| self.d(d)).filter(|d| d.is_garrison() && s.owner == NEUTRAL && self.infos.get(&s.id).is_some_and(|i| i.hp > 0.0)) {
                    let inf: Vec<u32> = units.iter().filter(|u| rides_in(self.d(u.def), hd)).map(|u| u.id).collect();
                    if !inf.is_empty() {
                        return Context::Load(inf, s.id);
                    }
                }
                // Neutral: engineers take it over (and infantry, with infantry capture on).
                let mut ids: Vec<u32> = units.iter().filter(|u| self.d(u.def).is_engineer()).map(|u| u.id).collect();
                ids.extend(self.seizers(&units, s));
                if !ids.is_empty() && s.contact != Contact::Stale {
                    return Context::Capture(ids, s.id);
                }
            } else if s.contact == Contact::Visible {
                let sd = s.def.map(|d| self.d(d));
                // A transport: units that can ride get in. A unit, with transports selected: they fetch it.
                // An engineer never walks into a fitted-out building by a right-click (that assists it); Load mode still sends it in.
                let riders: Vec<u32> = units.iter().filter(|u| sd.map_or(false, |hd| rides_in(self.d(u.def), hd) && !(hd.covert && (self.d(u.def).is_engineer() || self.d(u.def).can_assist())))).map(|u| u.id).collect();
                let carriers: Vec<u32> = units.iter().filter(|u| self.d(u.def).transport.is_some() && !self.d(u.def).is_structure() && u.id != s.id && sd.map_or(true, |d| fits(self.d(u.def), d))).map(|u| u.id).collect();
                if sd.map_or(false, |d| d.transport.is_some()) && !riders.is_empty() {
                    return Context::Load(riders, s.id);
                } else if sd.map_or(false, carriable) && s.mine && !carriers.is_empty() {
                    return Context::Load(carriers, s.id);
                }
                let ids: Vec<u32> = view.sel.iter().copied().filter(|id| *id != s.id).collect();
                if !ids.is_empty() {
                    return Context::Assist(ids, s.id);
                }
            }
        }
        // A ferry beacon: whatever can be carried goes there and waits.
        // Factories rally there; transports join its route.
        if let Some(b) = self.beacon_near(view.me, ground) {
            let riders = self.ferry_riders(&units);
            let ships: Vec<u32> = units.iter().filter(|u| ferries(self.d(u.def))).map(|u| u.id).collect();
            let host = self.beacon_ship(view.me, b, &ships);
            let ships = if host.is_some() { ships } else { vec![] };
            let riders: Vec<u32> = riders.into_iter().filter(|id| !ships.contains(id)).collect();
            if !riders.is_empty() || !ships.is_empty() {
                return Context::Ferry { riders, ships, beacon: b, host };
            }
        }
        // A wreck: engineers reclaim it, scavengers bring it back to life (debris, which cannot
        // come back, they reclaim too).
        let builders: Vec<u32> = units.iter().filter(|u| self.d(u.def).can_assist()).map(|u| u.id).collect();
        let scavs: Vec<u32> = units.iter().filter(|u| self.d(u.def).is_scavenger()).map(|u| u.id).collect();
        // Builders that revive too (`build.revive`) right-click a whole wreck to revive it (R still reclaims).
        let revivers: Vec<u32> = units.iter().filter(|u| self.d(u.def).can_revive() && !self.d(u.def).is_scavenger()).map(|u| u.id).collect();
        if !(builders.is_empty() && scavs.is_empty()) {
            if let Some(w) = wrecks.iter().filter(|w| w.1.dist(ground) < pick(w, 1.5)).min_by(|a, b| a.1.dist(ground).partial_cmp(&b.1.dist(ground)).unwrap()) {
                return if w.3 > 0.0 {
                    Context::Wreck { reclaim: builders.into_iter().chain(scavs).collect(), revive: vec![], id: w.0 }
                } else {
                    Context::Wreck { reclaim: builders.into_iter().filter(|b| !revivers.contains(b)).collect(), revive: scavs.into_iter().chain(revivers).collect(), id: w.0 }
                };
            }
        }
        // A tree or rock: reclaimed when only engineers and scavengers are selected (a mixed group
        // just drives through the forest).
        let reclaimers: Vec<u32> = builders.iter().chain(&scavs).copied().collect();
        if reclaimers.len() == units.len() && !reclaimers.is_empty() {
            if let Some((fid, _)) = features.nearest(ground, 1.4, ground) {
                return Context::Feature(reclaimers, fid);
            }
        }
        Context::Move
    }

    /// Positions for a dragged row of buildings (at any angle), a dragged block of them (`grid`),
    /// or every free deposit in a dragged circle.
    fn build_spots(&self, d: DefId, a: V2, b: V2, occ: &[u8], from: V2, grid: bool, spread: bool) -> Vec<V2> {
        let df = self.d(d);
        let a_s = snap(self.defs, self.map, d, a);
        if df.needs_deposit {
            let r = a.dist(b);
            if r < 3.0 {
                return vec![a_s];
            }
            // Area extractor command: all free deposits in the circle, visited nearest-first.
            let mut left: Vec<V2> = self.map.deposits.iter().copied().filter(|dp| dp.dist(a) <= r && can_place(self.defs, self.map, occ, d, *dp)).collect();
            let mut out = vec![];
            let mut cur = from;
            while !left.is_empty() {
                let (k, _) = left.iter().enumerate().min_by(|x, y| x.1.dist(cur).partial_cmp(&y.1.dist(cur)).unwrap()).unwrap();
                cur = left.swap_remove(k);
                out.push(cur);
            }
            return out;
        }
        // Energy storages blow up violently: with the setting on they are laid out with a free cell between them.
        let apart = spread && df.is_structure() && df.eco.store_energy > 0.0 && df.eco.energy <= 0.0 && df.eco.store_mass <= 0.0;
        let step = (df.footprint as f32 + if apart { 1.0 } else { 0.0 }) * CELL;
        let mut out = vec![a_s];
        let delta = b - a;
        if grid {
            // A filled block from corner to corner, walked in rows that alternate direction so the
            // builder does not run back to the start of every row.
            let (nx, ny) = (((delta.x.abs() / step) as usize).min(11), ((delta.y.abs() / step) as usize).min(11));
            for j in 0..=ny {
                for i in 0..=nx {
                    let i = if j % 2 == 0 { i } else { nx - i };
                    let p = snap(self.defs, self.map, d, a_s + v2(i as f32 * step * delta.x.signum(), j as f32 * step * delta.y.signum()));
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
            return out;
        }
        // A line in the dragged direction. One building per footprint along the longer axis, so
        // neighbours touch (straight) or step diagonally, and never overlap.
        let major = delta.x.abs().max(delta.y.abs());
        if major < step {
            return out;
        }
        let n = (major / step).floor() as usize;
        let per = delta * (step / major);
        for k in 1..=n.min(40) {
            let p = snap(self.defs, self.map, d, a_s + per * k as f32);
            // Sandbags and trenches make an unbroken line: a diagonal step gets a piece in its corner.
            if let (true, Some(last)) = (df.is_fieldwork(), out.last().copied()) {
                let corner = v2(p.x, last.y);
                if last.x != p.x && last.y != p.y && !out.contains(&corner) {
                    out.push(corner);
                }
            }
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    /// Pieces of a field work (sandbags, trench) along a line drawn with the right mouse button:
    /// every cell the stroke passes through, in drawing order, as one unbroken chain (a diagonal
    /// step gets a piece in the corner nearer the stroke). Cells the stroke comes back to are not
    /// queued twice.
    fn fieldwork_path(&self, d: DefId, path: &[V2]) -> Vec<V2> {
        let step = self.d(d).footprint.max(1) as f32 * CELL;
        let mut out: Vec<V2> = vec![];
        let mut last: Option<V2> = None;
        let add = |out: &mut Vec<V2>, p: V2| {
            if !out.contains(&p) && out.len() < 200 {
                out.push(p);
            }
        };
        let mut visit = |s: V2, out: &mut Vec<V2>| {
            let p = snap(self.defs, self.map, d, s);
            match last {
                Some(l) if l == p => return,
                Some(l) if l.x != p.x && l.y != p.y => {
                    let (c1, c2) = (v2(p.x, l.y), v2(l.x, p.y));
                    add(out, if c1.dist(s) <= c2.dist(s) { c1 } else { c2 });
                }
                _ => {}
            }
            add(out, p);
            last = Some(p);
        };
        let Some(first) = path.first() else { return out };
        visit(*first, &mut out);
        for w in path.windows(2) {
            let n = (w[0].dist(w[1]) / (step * 0.2)).ceil().max(1.0) as usize;
            for k in 1..=n {
                visit(w[0] + (w[1] - w[0]) * (k as f32 / n as f32), &mut out);
            }
        }
        out
    }

    /// Distance between neighbouring mines of type `d` at density setting `gap` (0 = just beyond the
    /// blast radius, so none sets off its neighbour; negative = denser, they chain; positive = sparser).
    fn mine_spacing(&self, d: DefId, gap: i8) -> f32 {
        let df = self.d(d);
        let base = df.mine.as_ref().map_or(0.0, |m| m.radius).max(df.footprint.max(1) as f32 * CELL * 0.5) + 0.2;
        base * if gap < 0 { 1.0 + 0.2 * gap as f32 } else { 1.0 + 0.4 * gap as f32 }
    }

    /// Mines laid over the circle at `c`, radius `r`: scattered at random (but the same every frame
    /// for the same circle), never closer than `mine_spacing`, at most `MINE_MAX`, in the order a
    /// builder coming from `from` would walk them (nearest next). Some may not fit (a building):
    /// `order_build` leaves those out.
    fn mine_spots(&self, d: DefId, c: V2, r: f32, gap: i8, from: V2) -> Vec<V2> {
        let s = self.mine_spacing(d, gap).max(0.3);
        let mut seed = ((c.x * 2.0).round() as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((c.y * 2.0).round() as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        let mut rnd = move || {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
        };
        let tries = ((std::f32::consts::PI * r * r / (s * s)) * 30.0).clamp(50.0, 9000.0) as usize;
        let mut grid: std::collections::HashMap<(i32, i32), Vec<V2>> = std::collections::HashMap::new();
        let mut left: Vec<V2> = vec![];
        for _ in 0..tries {
            let (a, rr) = (rnd() * std::f32::consts::TAU, r * rnd().sqrt());
            let p = c + v2(a.cos() * rr, a.sin() * rr);
            if !self.map.on_map(p) {
                continue;
            }
            let (gx, gy) = ((p.x / s).floor() as i32, (p.y / s).floor() as i32);
            let free = (-1..=1).all(|dy| (-1..=1).all(|dx| grid.get(&(gx + dx, gy + dy)).map_or(true, |v| v.iter().all(|q| q.dist(p) >= s))));
            if free {
                grid.entry((gx, gy)).or_default().push(p);
                left.push(p);
            }
        }
        let mut out = vec![];
        let mut cur = from;
        while !left.is_empty() && out.len() < MINE_MAX {
            let (k, _) = left.iter().enumerate().min_by(|x, y| x.1.dist(cur).total_cmp(&y.1.dist(cur))).unwrap();
            cur = left.swap_remove(k);
            out.push(cur);
        }
        out
    }

    /// The selected engineers that can build `d`.
    fn builders_of(&self, view: &ViewState, d: DefId) -> Vec<&Info> {
        self.selected(view).into_iter().filter(|u| self.d(u.def).is_engineer() && self.d(u.def).builds.contains(&d)).collect()
    }

    /// A building a conversion may go on: seen or remembered (the builder walks up to it, however far; the sim checks it
    /// when it gets there), neutral or ours, a garrison (ours) or any neutral building, not a field work.
    fn fit_ok(&self, t: &Seen, me: u8) -> bool {
        matches!(t.contact, Contact::Visible | Contact::Stale)
            && (t.owner == NEUTRAL || t.owner == me)
            && t.def.is_some_and(|x| {
                let d = self.d(x);
                d.is_structure() && (d.is_garrison() || t.owner == NEUTRAL) && !d.covert && !d.is_fieldwork()
            })
    }

    /// Every building in the circle the conversion `d` can go on with the best of `builders`, nearest first
    /// (each next one the nearest to the one before).
    fn fit_area(&self, builders: &[&Info], d: DefId, seen: &[Seen], me: u8, c: V2, r: f32) -> Vec<V2> {
        let tier = builders.iter().map(|u| self.d(u.def).build.as_ref().map_or(0, |b| b.tier)).max().unwrap_or(0);
        let mut left: Vec<V2> = seen
            .iter()
            .filter(|t| t.pos.dist(c) <= r && self.fit_ok(t, me))
            .filter(|t| t.def.and_then(|x| self.defs.convert_variant(d, self.d(x).footprint)).is_some_and(|v| self.d(v).tier <= tier))
            .map(|t| t.pos)
            .collect();
        let mut at = builders.iter().fold(v2(0.0, 0.0), |a, u| a + u.pos) * (1.0 / builders.len().max(1) as f32);
        let mut out = vec![];
        while !left.is_empty() && out.len() < 40 {
            let k = (0..left.len()).min_by(|a, b| left[*a].dist(at).partial_cmp(&left[*b].dist(at)).unwrap()).unwrap();
            at = left.swap_remove(k);
            out.push(at);
        }
        out
    }

    /// Build orders for every placeable spot, in the given order (the first replaces the queue
    /// unless `shift`).
    fn order_build(&self, builders: &[&Info], d: DefId, spots: &[V2], occ: &[u8], shift: bool, out: &mut Vec<Command>) {
        let ids: Vec<u32> = builders.iter().map(|u| u.id).collect();
        let mut first = true;
        for pt in spots {
            if can_place(self.defs, self.map, occ, d, *pt) {
                out.push(Command::Orders { ids: ids.clone(), orders: vec![Order::Build { def: d, pos: *pt }], queue: shift || !first });
                first = false;
            }
        }
    }

    fn hover(&self, over_hud: bool) -> Option<usize> {
        if over_hud {
            return None;
        }
        let mut best: Option<(f32, usize)> = None;
        for (k, s) in self.seen.iter().enumerate() {
            // Our own drones cannot be clicked: they only get in the way of their keepers.
            if !s.on_screen || (s.mine && s.def.is_some_and(|d| self.d(d).is_drone())) {
                continue;
            }
            let d = s.sp.distance(self.mouse);
            if d < s.rpx.max(11.0) && best.map_or(true, |b| d < b.0) {
                best = Some((d, k));
            }
        }
        best.map(|b| b.1)
    }
}

/// Can a unit of type `d` carry out `o`? (Mirrors what `apply_commands` accepts.)
fn can_do(d: &UnitDef, o: &Order) -> bool {
    match o {
        Order::Build { def, .. } => d.is_engineer() && d.builds.contains(def),
        Order::Capture(_) | Order::Terraform { .. } => d.is_engineer(),
        Order::Revive(_) | Order::ReviveArea { .. } => d.can_revive(),
        Order::Reclaim(_) | Order::ReclaimArea { .. } => d.is_engineer() || d.is_scavenger(),
        Order::Attack(_) | Order::AttackGround { .. } => d.armed() && !d.is_scavenger(),
        Order::Load(_) | Order::LoadArea { .. } | Order::Unload { .. } => d.transport.is_some() && !d.is_garrison(),
        Order::Ferry { pick, .. } => ferries(d) || (*pick && carriable(d)),
        Order::DigIn => d.is_infantry() && !d.is_structure(),
        Order::Assist(_) | Order::Move(_) | Order::AttackMove(_) | Order::Patrol(_) => true,
    }
}

/// FAF's "distribute orders" (Ctrl+R): the orders queued on the selected units, each taken once, are
/// shared out among them so that every unit gets a run of orders lying near each other and about the
/// same number (engineers given ten extractors at once each build a few instead of all walking to every
/// one). Only units able to carry out an order get it. With more units than orders the spare units
/// take the list of the nearest unit that got one (and so help build, reclaim, fight there). Patrol
/// routes are a loop of their own and are left out. Returns the commands, first order replacing the
/// queue, the rest appended.
fn distribute_orders(defs: &Defs, map: &MapData, infos: &Infos, wrecks: &[(u32, V2, f32, f32)], sel: &[u32]) -> Vec<Command> {
    let mut units: Vec<&Info> = sel.iter().filter_map(|id| infos.get(id)).filter(|u| u.host == 0 && u.built.is_none() && !defs.get(u.def).is_structure()).collect();
    units.sort_by_key(|u| u.id);
    let mut pool: Vec<Order> = vec![];
    for u in &units {
        for o in &u.orders {
            if !matches!(o, Order::Patrol(_) | Order::Ferry { .. }) && !pool.contains(o) {
                pool.push(*o);
            }
        }
    }
    units.retain(|u| pool.iter().any(|o| can_do(defs.get(u.def), o)));
    if pool.is_empty() || units.is_empty() {
        return vec![];
    }
    let at = |o: &Order, fallback: V2| -> V2 {
        let by_id = |id: u32| {
            if is_feature(id) {
                map.features.get((id - FEATURE_ID0) as usize).map(|f| f.pos)
            } else {
                infos.get(&id).map(|u| u.pos).or_else(|| wrecks.iter().find(|w| w.0 == id).map(|w| w.1))
            }
        };
        match *o {
            Order::Move(p) | Order::AttackMove(p) | Order::Patrol(p) => p,
            Order::Build { pos, .. }
            | Order::AttackGround { pos, .. }
            | Order::ReclaimArea { pos, .. }
            | Order::ReviveArea { pos, .. }
            | Order::Terraform { pos, .. }
            | Order::LoadArea { pos, .. }
            | Order::Unload { pos, .. }
            | Order::Ferry { pos, .. } => pos,
            Order::Attack(id) | Order::Assist(id) | Order::Reclaim(id) | Order::Capture(id) | Order::Revive(id) | Order::Load(id) => by_id(id).unwrap_or(fallback),
            Order::DigIn => fallback,
        }
    };
    let cap = pool.len().div_ceil(units.len());
    let mut lists: Vec<Vec<Order>> = vec![vec![]; units.len()];
    let mut ends: Vec<V2> = units.iter().map(|u| u.pos).collect();
    for o in &pool {
        // The unit whose last order (or its position) is nearest, among those below their share.
        let best = (0..units.len())
            .filter(|k| can_do(defs.get(units[*k].def), o))
            .min_by(|a, b| {
                let key = |k: usize| (lists[k].len() >= cap, ends[k].dist(at(o, ends[k])));
                let (ka, kb) = (key(*a), key(*b));
                ka.0.cmp(&kb.0).then(ka.1.partial_cmp(&kb.1).unwrap_or(std::cmp::Ordering::Equal))
            });
        if let Some(k) = best {
            ends[k] = at(o, ends[k]);
            lists[k].push(*o);
        }
    }
    let shared = lists.clone();
    for k in 0..units.len() {
        if !lists[k].is_empty() {
            continue;
        }
        let d = defs.get(units[k].def);
        let near = (0..units.len())
            .map(|j| (j, shared[j].iter().copied().filter(|o| can_do(d, o)).collect::<Vec<Order>>()))
            .filter(|(_, l)| !l.is_empty())
            .min_by(|a, b| units[a.0].pos.dist(units[k].pos).partial_cmp(&units[b.0].pos.dist(units[k].pos)).unwrap_or(std::cmp::Ordering::Equal));
        if let Some((_, l)) = near {
            lists[k] = l;
        }
    }
    let rounds = lists.iter().map(|l| l.len()).max().unwrap_or(0);
    (0..rounds)
        .filter_map(|r| {
            let (ids, orders): (Vec<u32>, Vec<Order>) = (0..units.len()).filter(|k| lists[*k].len() > r).map(|k| (units[k].id, lists[k][r])).unzip();
            (!ids.is_empty()).then_some(Command::Orders { ids, orders, queue: r > 0 })
        })
        .collect()
}

/// FAF-style hotbuild class of a unit: which key builds it in the alternative preset.
fn hot_key(d: &UnitDef) -> Option<KeyCode> {
    use crate::data::WeaponKind as K;
    if d.is_station() {
        Some(KeyCode::KeyM)
    } else if d.is_factory() || d.is_engineer() {
        Some(KeyCode::KeyZ)
    } else if d.needs_deposit || d.eco.store_mass > 0.0 {
        Some(KeyCode::KeyX)
    } else if d.eco.energy > 0.0 || d.eco.store_energy > 0.0 {
        Some(KeyCode::KeyC)
    } else if let Some(w) = d.weapons.first() {
        Some(if w.hits_air && !w.hits_land {
            KeyCode::KeyD
        } else {
            match w.kind {
                K::Missile => KeyCode::KeyY,
                K::Arc | K::HighArc | K::Bomb => KeyCode::KeyS,
                K::Direct => KeyCode::KeyG,
            }
        })
    } else if d.has_radar() || d.vision >= 45.0 {
        Some(KeyCode::KeyV)
    } else {
        None
    }
}

/// Factory build menu tabs (keys in `hud_tabs`).
const BUILD_TABS: [&str; 6] = [tx!("hud_tabs.troopers"), tx!("hud_tabs.tanks"), tx!("hud_tabs.aa"), tx!("hud_tabs.radar"), tx!("hud_tabs.engineers"), tx!("hud_tabs.others")];

/// Which factory tab a unit belongs to.
fn build_tab_of(d: &UnitDef) -> usize {
    if d.is_infantry() {
        0
    } else if d.is_engineer() || d.is_scavenger() {
        4
    } else if d.armed() && d.weapons.iter().all(|w| w.hits_air && !w.hits_land) {
        2
    } else if d.tier == 1 && d.has_category("anti_air") && !d.is_air() {
        // Mobile T1 AA (MBFAG-113) also carries a ground gun: it belongs with the AA.
        2
    } else if d.armed() && !d.is_air() {
        1
    } else if !d.armed() && (d.has_radar() || d.vision >= 45.0) {
        3
    } else {
        5
    }
}

/// Radius of the circle of mines a plain click lays (a drag widens it, up to `MINE_CIRCLE_MAX`).
pub const MINE_CIRCLE: f32 = 7.0;
pub const MINE_CIRCLE_MAX: f32 = 40.0;
/// Most mines one circle order lays.
const MINE_MAX: usize = 300;
/// Density settings of the mouse wheel: sparser up to `MINE_GAP_MAX`, denser (mines chain) down to `MINE_GAP_MIN`.
pub const MINE_GAP_MAX: i8 = 4;
pub const MINE_GAP_MIN: i8 = -3;

/// Engineer build menu tabs (keys in `hud_tabs`).
const SITE_TABS: [&str; 6] = [tx!("hud_tabs.economy"), tx!("hud_tabs.factories"), tx!("hud_tabs.defence"), tx!("hud_tabs.aa"), tx!("hud_tabs.radar"), tx!("hud_tabs.others")];

/// Which engineer tab a building belongs to.
fn site_tab_of(d: &UnitDef) -> usize {
    if d.convert.is_some() {
        // Fittings for existing buildings: factories, then power and the like, then support.
        if d.is_factory() {
            1
        } else if d.is_station() {
            5
        } else {
            0
        }
    } else if d.is_fieldwork() || d.is_mine() {
        // Fortifications and mines sit with the turrets.
        2
    } else if d.is_factory() {
        1
    } else if d.armed() && d.weapons.iter().all(|w| w.hits_air && !w.hits_land) {
        3
    } else if d.armed() {
        2
    } else if d.has_radar() || d.satellite.is_some() {
        4
    } else if d.is_station() || d.is_garrison() {
        5
    } else if d.vision > 0.0 {
        // Unarmed lookouts and field bunkers (watch tower, field bunker).
        2
    } else {
        0
    }
}

fn key_letter(k: KeyCode) -> &'static str {
    match k {
        KeyCode::KeyZ => "Z",
        KeyCode::KeyX => "X",
        KeyCode::KeyC => "C",
        KeyCode::KeyV => "V",
        KeyCode::KeyD => "D",
        KeyCode::KeyS => "S",
        KeyCode::KeyG => "G",
        KeyCode::KeyM => "M",
        KeyCode::KeyY => "Y",
        _ => "",
    }
}

/// Local occupancy grid for placement previews (works on clients too, which have no `Nav`).
/// Where the local player believes buildings stand: their team's own, and enemy ones they have
/// detected. A spot the enemy has taken unseen still looks free, so the order can be given.
/// Sites the local player's builders have queued count as taken too, except the queues of `replaced`
/// (the selected builders when the new order replaces their queue instead of adding to it).
fn local_occ(map: &MapData, defs: &Defs, infos: &Infos, game: &Game, team: u8, mem: &IntelMemory, reveal: bool, replaced: &[u32]) -> Vec<u8> {
    let mut occ = map.blocked.clone();
    let own = infos.values().filter(|u| reveal || game.team_of(u.owner) == team).map(|u| (u.def, u.pos));
    let known = mem.ghosts.values().filter(|g| g.structure).filter_map(|g| g.def.map(|d| (d, g.pos)));
    let planned = infos.values().filter(|u| !replaced.contains(&u.id)).flat_map(|u| {
        u.orders.iter().filter_map(|o| match o {
            Order::Build { def, pos } => Some((*def, *pos)),
            _ => None,
        })
    });
    for (def, pos) in own.chain(known).chain(planned) {
        if let (Some(m), true) = (&defs.get(def).mine, defs.get(def).is_structure()) {
            crate::sim::stamp_mine(&mut occ, map, pos, defs.get(def).footprint, m.clear);
            continue;
        }
        let f = defs.get(def).footprint;
        if f > 0 {
            let (x0, y0) = foot_origin(pos, f);
            for y in y0..y0 + f {
                for x in x0..x0 + f {
                    if map.inside(x, y) {
                        occ[map.idx(x, y)] = if defs.get(def).is_fieldwork() { crate::map::OCC_WORK } else { 2 };
                    }
                }
            }
        }
    }
    occ
}

/// Weapon range circles of a unit: red for the longest gun that hits ground targets, blue for the
/// longest that only hits aircraft.
fn range_rings(d: &UnitDef, alpha: f32) -> Vec<(f32, Color)> {
    let longest = |air_only: bool| d.weapons.iter().filter(|w| (w.hits_air && !w.hits_land) == air_only).map(|w| w.range).fold(0.0, f32::max);
    let mut out = vec![];
    if longest(false) > 0.0 {
        out.push((longest(false), Color::srgba(1.0, 0.35, 0.3, alpha)));
    }
    if longest(true) > 0.0 {
        out.push((longest(true), Color::srgba(0.25, 0.45, 1.0, alpha)));
    }
    out
}

/// A production queue as runs of the same entry (unit and loadout): (entry, how many in a row).
fn queue_runs(queue: &[Job]) -> Vec<(Job, usize)> {
    let mut runs: Vec<(Job, usize)> = vec![];
    for d in queue {
        match runs.last_mut() {
            Some(r) if r.0 == *d => r.1 += 1,
            _ => runs.push((d.clone(), 1)),
        }
    }
    runs
}

/// The infantry types a factory of type `fac` builds that may ride in its land transport `host`
/// (empty when `host` is not such a transport).
fn loadout_options(defs: &Defs, fac: DefId, host: DefId) -> Vec<DefId> {
    let (f, h) = (defs.get(fac), defs.get(host));
    if h.transport.is_none() || h.is_air() || h.is_structure() || !f.is_factory() {
        return vec![];
    }
    f.builds.iter().copied().filter(|d| fits(h, defs.get(*d))).collect()
}

/// Height of the loadout picker.
const PICK_H: f32 = 120.0;

/// Where the loadout picker is drawn: above the factory queue strip.
fn loadout_rect(panel: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_size(Pos2::new(panel.min.x, panel.min.y - QUEUE_H - 8.0 - PICK_H), egui::vec2(panel.width().min(540.0), PICK_H))
}

/// Width of one entry in the factory queue strip.
const QUEUE_W: f32 = 46.0;
/// Height of the factory queue strip above the selection panel.
const QUEUE_H: f32 = 46.0;
/// Placeholder line in a tooltip where the cost icons go.
const COST_ROW: &str = "\u{1}cost";

/// A terrain-hugging circle drawn with gizmo lines.
fn ring(g: &mut Gizmos, map: &MapData, c: V2, r: f32, col: Color) {
    let n = (20.0 + r * 0.8).min(120.0) as usize;
    let pt = |k: usize| {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        let p = map.clamp(c + V2::from_angle(a) * r);
        p.at(map.surface(p) + 0.25)
    };
    g.linestrip((0..=n).map(pt), col);
}

/// A binocular view cone hugging the terrain; brighter while it follows an enemy.
fn binocular_cone(g: &mut Gizmos, map: &MapData, c: V2, yaw: f32, angle: f32, r: f32, locked: bool) {
    let col = if locked { Color::srgba(1.0, 0.85, 0.3, 0.8) } else { Color::srgba(0.95, 0.9, 0.6, 0.45) };
    let at = |p: V2| {
        let p = map.clamp(p);
        p.at(map.surface(p) + 0.25)
    };
    let steps = (r / 4.0).clamp(4.0, 80.0) as usize;
    let arc = 12;
    let a0 = yaw - angle * 0.5;
    let mut pts: Vec<Vec3> = (0..=steps).map(|k| at(c + V2::from_angle(a0) * (r * k as f32 / steps as f32))).collect();
    pts.extend((1..=arc).map(|k| at(c + V2::from_angle(a0 + angle * k as f32 / arc as f32) * r)));
    pts.extend((0..steps).rev().map(|k| at(c + V2::from_angle(a0 + angle) * (r * k as f32 / steps as f32))));
    g.linestrip(pts, col);
}

/// Radar range rings, one per radar level (blue, violet, orange for levels 1-3).
/// `k`: the weather's radar multiplier.
fn radar_rings(g: &mut Gizmos, map: &MapData, c: V2, d: &UnitDef, alpha: f32, k: f32) {
    let cols = [(0.4, 0.7, 1.0), (0.75, 0.5, 1.0), (1.0, 0.6, 0.3)];
    for (r, (cr, cg, cb)) in [d.radar * k, d.radar2 * k, d.radar3 * k].into_iter().zip(cols) {
        if r > 0.0 {
            ring(g, map, c, r, Color::srgba(cr, cg, cb, alpha));
        }
    }
}

/// "Radar 250 (T2 radar 160)": the range of each radar level it has.
fn radar_text(d: &UnitDef) -> String {
    let mut parts = vec![];
    if d.radar > 0.0 {
        parts.push(tr!("hud_unit_info.radar_range", d.radar));
    }
    for (lvl, r) in [(2, d.radar2), (3, d.radar3)] {
        if r > 0.0 {
            parts.push(tr!("hud_unit_info.radar_level", lvl, r, lvl - 1));
        }
    }
    parts.join("   ")
}

fn stealth_text(stealth: u8) -> &'static str {
    match stealth {
        0 => "",
        1 => tr!("hud_unit_info.stealth_1"),
        2 => tr!("hud_unit_info.stealth_2"),
        _ => tr!("hud_unit_info.stealth_3"),
    }
}

fn ground_line(g: &mut Gizmos, map: &MapData, a: V2, b: V2, col: Color) {
    let n = ((a.dist(b) / 6.0).ceil() as usize).clamp(1, 60);
    g.linestrip(
        (0..=n).map(|k| {
            let p = a.lerp(b, k as f32 / n as f32);
            p.at(map.surface(p) + 0.3)
        }),
        col,
    );
}

pub fn ui_system(mut p: UiParams) -> Result {
    let ctx = p.contexts.ctx_mut()?.clone();
    let (defs, game, map, features) = (&*p.defs, &*p.game, &*p.map, &*p.features);
    let view = &mut *p.view;
    let me = view.me;
    // An observer has no player of its own: a blank one stands in (no economy bar, no commands).
    let observer = game.players.get(me as usize).is_none();
    let blank;
    let player = match game.players.get(me as usize) {
        Some(pl) => pl,
        None => {
            blank = crate::sim::Player { team: game.team_of(me), alive: true, ..Default::default() };
            &blank
        }
    };
    let team = player.team;
    let reveal = super::intel::reveal(game, me);
    let screen = ctx.content_rect();
    let (sw, sh) = (screen.width().max(1.0), screen.height().max(1.0));
    let mouse = ctx.pointer_latest_pos().unwrap_or(Pos2::new(sw * 0.5, sh * 0.5));
    let now = p.time.elapsed_secs_f64();
    let dt = p.time.delta_secs().min(0.1);
    let shift = p.keys.pressed(KeyCode::ShiftLeft) || p.keys.pressed(KeyCode::ShiftRight);
    let ctrl = p.keys.pressed(KeyCode::ControlLeft) || p.keys.pressed(KeyCode::ControlRight);
    let alt = p.keys.pressed(KeyCode::AltLeft) || p.keys.pressed(KeyCode::AltRight);

    // ---------------------------------------------------------------- per-frame unit data
    let mut infos: Infos = Infos::with_capacity(512);
    for (u, i, h, intel, orders, w, f, b, uc, up, host, paused, (cap, era, hurt, dis, hold_ground)) in &p.units {
        let known = reveal || game.team_of(u.owner) == team || (intel.seen | intel.radar) & (1 << team) != 0;
        let is_hosted = host.is_some();
        if !known && !is_hosted {
            continue;
        }
        let own = u.owner == me;
        // Another side takes a converted building for what it was, nobody's (`sim::Disguise`).
        let (shown_def, shown_owner) = match dis {
            Some(d) if game.team_of(u.owner) != team && !reveal => (d.0, NEUTRAL),
            _ => (u.def, u.owner),
        };
        infos.insert(
            u.id,
            Info {
                id: u.id,
                def: shown_def,
                owner: shown_owner,
                pos: i.pos,
                y: i.y,
                yaw: i.yaw,
                hp: h.0,
                built: uc.map(|x| x.0),
                upg: up.map(|x| x.0),
                orders: if own { orders.0.clone() } else { vec![] },
                // Reload bars are drawn for own units only (map and selection panel).
                weapons: if own { w.map(|w| w.list.clone()).unwrap_or_default() } else { vec![] },
                factory: if own { f.cloned() } else { None },
                work: b.map_or(0, |b| b.work),
                seen: reveal || intel.seen & (1 << team) != 0,
                paused,
                hold_ground,
                capture: cap.map(|c| c.progress),
                host: host.map_or(0, |h| h.0),
                look: intel.look,
                lock: if own { intel.lock } else { 0 },
                reactive: era.map(|r| r.0),
                hurt: hurt.map(|x| x.0).filter(|s| *s > 0.0),
            },
        );
    }
    // Units inside a transport cannot be selected until they are set down.
    view.sel.retain(|id| infos.get(id).map_or(false, |u| u.owner == me && !defs.get(u.def).decoy && !defs.get(u.def).is_drone() && (u.host == 0 || u.built.is_some())));
    // (id, position, mass, piece size: 0 = a whole wreck). Falling debris cannot be clicked yet.
    let wrecks: Vec<(u32, V2, f32, f32)> = p.wrecks.iter().filter(|w| !w.falling).map(|w| (w.id, w.pos, w.mass, w.piece)).collect();

    // ---------------------------------------------------------------- HUD geometry
    let mm = rect(8.0, sh - MM - 8.0, MM, MM);
    let panel = rect(MM + 18.0, sh - PANEL_H - 8.0, sw - MM - 26.0, PANEL_H);
    // Idle engineers (button in the top right corner; the commander is not counted).
    let idle: Vec<(u32, V2)> = {
        let com = game.players.get(me as usize).and_then(|pl| defs.factions[pl.faction as usize].commander);
        let mut v: Vec<(u32, V2)> = infos.values().filter(|u| u.owner == me && u.built.is_none() && u.host == 0 && u.orders.is_empty() && u.work == 0 && Some(u.def) != com && defs.get(u.def).is_engineer()).map(|u| (u.id, u.pos)).collect();
        v.sort_by_key(|x| x.0);
        v
    };
    let idle_r = rect(sw - 56.0, TOP + 12.0 + game.players.len() as f32 * 16.0, 48.0, 48.0);
    // Idle factories (below it): finished, nothing queued or being built, not upgrading.
    let idle_fac: Vec<(DefId, Vec<(u32, V2)>)> = {
        let mut v: Vec<(u32, DefId, V2)> = infos.values().filter(|u| u.owner == me && u.built.is_none() && u.upg.is_none() && !u.paused && defs.get(u.def).is_factory() && u.factory.as_ref().map_or(false, |f| f.queue.is_empty() && f.building == 0 && f.carrier == 0)).map(|u| (u.id, u.def, u.pos)).collect();
        v.sort_by_key(|x| x.0);
        let mut kinds: Vec<DefId> = v.iter().map(|x| x.1).collect();
        kinds.sort();
        kinds.dedup();
        kinds.into_iter().map(|k| (k, v.iter().filter(|x| x.1 == k).map(|x| (x.0, x.2)).collect())).collect()
    };
    let fac_total: usize = idle_fac.iter().map(|x| x.1.len()).sum();
    let fac_r = rect(sw - 56.0, idle_r.min.y + 54.0, 48.0, 48.0);
    let fac_arrow = rect(sw - 56.0, fac_r.max.y + 2.0, 48.0, 14.0);
    let fac_type_r = |i: usize| rect(sw - 56.0, fac_arrow.max.y + 4.0 + i as f32 * 52.0, 48.0, 48.0);
    let fac_zone = if fac_total == 0 { None } else { Some(egui::Rect::from_min_max(fac_r.min, if view.fac_open { fac_type_r(idle_fac.len() - 1).max } else { fac_arrow.max })) };
    // The production queue of a selected factory is a strip of icons above the panel.
    let has_queue = view.sel.iter().filter_map(|id| infos.get(id)).any(|u| u.factory.as_ref().map_or(false, |f| !f.queue.is_empty()));
    let queue_band = has_queue && mouse.x >= panel.min.x && mouse.y >= panel.min.y - QUEUE_H - 4.0 && mouse.y < panel.min.y;
    let over_hud = mouse.y < TOP || mm.contains(mouse) || (!view.sel.is_empty() && panel.contains(mouse)) || view.menu_open
        || (!idle.is_empty() && idle_r.contains(mouse))
        || fac_zone.map_or(false, |z| z.contains(mouse))
        || queue_band
        || (view.loadout.is_some() && loadout_rect(panel).contains(mouse))
        || view.queue_drag.is_some()
        || view.settings_open
        || view.stats.open
        || ctx.is_pointer_over_egui();

    // ---------------------------------------------------------------- camera
    let world = map.world_max();
    let set_matrices = |view: &mut ViewState| {
        let d = view.cam_dist;
        let t = ((d - 50.0) / 260.0).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        // The zoom sets the default pitch; holding Space turns and tilts the camera on top of it.
        let pitch = (50.0 + 34.0 * t + view.cam_tilt).clamp(12.0, 88.0).to_radians();
        let target = view.cam_target.at(map.surface(view.cam_target));
        view.cam_pos = target + Vec3::new(d * pitch.cos() * view.cam_yaw.sin(), d * pitch.sin(), d * pitch.cos() * view.cam_yaw.cos());
        view.vp = view_proj(FOV, sw / sh, view.cam_pos, target);
        view.inv = view.vp.inverse();
        target
    };
    let ray_ground = |view: &ViewState, m: Pos2| -> V2 {
        let ndc = Vec3::new(2.0 * m.x / sw - 1.0, 1.0 - 2.0 * m.y / sh, 0.5);
        let far = view.inv.project_point3(ndc);
        match map.raycast(view.cam_pos, far - view.cam_pos) {
            Some(hit) => map.clamp(flat(hit)),
            None => view.cam_target,
        }
    };
    set_matrices(view);
    if !view.menu_open {
        // Hold Space and move the mouse: turn (left/right) and tilt (up/down), like SupCom.
        // A tap on Space without moving puts the camera back to its default angle.
        if p.keys.pressed(KeyCode::Space) {
            if let Some(last) = view.space_last {
                let (dx, dy) = (mouse.x - last.x, mouse.y - last.y);
                if dx.abs() + dy.abs() > 0.5 {
                    view.space_moved = true;
                    view.cam_yaw = wrap(view.cam_yaw - dx * 0.006);
                    view.cam_tilt = (view.cam_tilt + dy * 0.25).clamp(-70.0, 40.0);
                }
            } else {
                view.space_moved = false;
            }
            view.space_last = Some(Vec2::new(mouse.x, mouse.y));
        } else if view.space_last.take().is_some() && !view.space_moved {
            view.cam_yaw = 0.0;
            view.cam_tilt = 0.0;
        }
        // Arrow keys pan relative to the screen, whichever way the camera is turned.
        let pan = view.cam_dist * 0.9 * dt;
        let right = v2(view.cam_yaw.cos(), -view.cam_yaw.sin());
        let ahead = v2(-view.cam_yaw.sin(), -view.cam_yaw.cos());
        if p.keys.pressed(KeyCode::ArrowLeft) {
            view.cam_target = view.cam_target - right * pan;
        }
        if p.keys.pressed(KeyCode::ArrowRight) {
            view.cam_target = view.cam_target + right * pan;
        }
        if p.keys.pressed(KeyCode::ArrowUp) {
            view.cam_target = view.cam_target + ahead * pan;
        }
        if p.keys.pressed(KeyCode::ArrowDown) {
            view.cam_target = view.cam_target - ahead * pan;
        }
        // Edge scrolling: the pointer within a few pixels of the window edge pans like the arrow keys
        // (not while turning the camera, dragging with the middle button or with a window open).
        if ctx.input(|i| i.focused)
            && ctx.pointer_latest_pos().is_some()
            && !p.keys.pressed(KeyCode::Space)
            && !p.mouse.pressed(MouseButton::Middle)
            && !view.settings_open
        {
            const EDGE: f32 = 4.0;
            let mut dir = Vec2::ZERO;
            if mouse.x <= EDGE {
                dir.x -= 1.0;
            }
            if mouse.x >= sw - EDGE {
                dir.x += 1.0;
            }
            if mouse.y <= EDGE {
                dir.y += 1.0;
            }
            if mouse.y >= sh - EDGE {
                dir.y -= 1.0;
            }
            view.cam_target = view.cam_target + right * (dir.x * pan) + ahead * (dir.y * pan);
        }
        if p.mouse.pressed(MouseButton::Middle) {
            if let Some(last) = view.mmb_last {
                let (a, b) = (ray_ground(view, Pos2::new(last.x, last.y)), ray_ground(view, mouse));
                view.cam_target = view.cam_target + (a - b);
            }
            view.mmb_last = Some(Vec2::new(mouse.x, mouse.y));
        } else {
            view.mmb_last = None;
        }
        let wheel: f32 = p.wheel.read().map(|w| w.y.signum()).sum();
        let laying = matches!(view.mode, Mode::Place(d) if defs.get(d).is_mine());
        if wheel != 0.0 && !over_hud && laying {
            // Laying mines the wheel sets how densely: up is denser (below the blast radius mines chain).
            view.mine_gap = (view.mine_gap as f32 - wheel).clamp(MINE_GAP_MIN as f32, MINE_GAP_MAX as f32) as i8;
        } else if wheel != 0.0 && !over_hud && view.mode == Mode::Terraform {
            // While terraforming the wheel sets how far to raise or lower the ground.
            view.terra_delta = (view.terra_delta + wheel).clamp(-10.0, 10.0);
        } else if wheel != 0.0 && !over_hud {
            let before = ray_ground(view, mouse);
            view.cam_dist = (view.cam_dist * if wheel > 0.0 { 0.8 } else { 1.0 / 0.8 }).clamp(6.0, world * 1.4);
            set_matrices(view);
            if wheel > 0.0 {
                let after = ray_ground(view, mouse);
                view.cam_target = view.cam_target + (before - after);
            }
        }
    } else {
        p.wheel.clear();
    }
    view.cam_target = v2(view.cam_target.x.clamp(0.0, map.world_x()), view.cam_target.y.clamp(0.0, map.world_z()));
    let target3 = set_matrices(view);
    if let Ok((mut t, mut proj)) = p.camera.single_mut() {
        *t = Transform::from_translation(view.cam_pos).looking_at(target3, Vec3::Y);
        // Adjust the existing projection in place: replacing it would reset the aspect ratio
        // to 1:1 until Bevy recomputes it, and frustum culling would drop everything left and
        // right of a square view (missing terrain chunks at the screen edges).
        let (near, far) = ((view.cam_dist * 0.02).max(0.3), view.cam_dist * 8.0 + 3000.0);
        if let Projection::Perspective(pp) = &mut *proj {
            if pp.fov != FOV || (pp.near - near).abs() > 0.01 || (pp.far - far).abs() > 1.0 {
                pp.fov = FOV;
                pp.near = near;
                pp.far = far;
            }
        }
    }
    let w2s = |view: &ViewState, pt: Vec3| -> Option<(Pos2, f32)> {
        let c = view.vp * pt.extend(1.0);
        if c.w <= 0.05 {
            return None;
        }
        Some((Pos2::new((c.x / c.w * 0.5 + 0.5) * sw, (0.5 - c.y / c.w * 0.5) * sh), c.w))
    };
    let px_per_unit = |depth: f32| sh / (2.0 * (FOV * 0.5).tan() * depth);
    let ground = ray_ground(view, mouse);

    // ---------------------------------------------------------------- what we can see
    let mut seen: Vec<Seen> = Vec::with_capacity(infos.len());
    let project = |pos: V2, y: f32, d: Option<&UnitDef>| -> (Pos2, bool, f32) {
        let h = d.map_or(0.5, |d| d.height() * 0.5);
        match w2s(view, pos.at(y + h)) {
            Some((sp, depth)) => (sp, sp.x > -30.0 && sp.y > -30.0 && sp.x < sw + 30.0 && sp.y < sh + 30.0, d.map_or(0.6, |d| d.radius()) * px_per_unit(depth)),
            None => (Pos2::ZERO, false, 0.0),
        }
    };
    for u in infos.values() {
        if u.host != 0 {
            continue;
        }
        let ut = game.team_of(u.owner);
        let d = defs.get(u.def);
        if ut == team || reveal {
            let (sp, on_screen, rpx) = project(u.pos, u.y, Some(d));
            seen.push(Seen { id: u.id, def: Some(u.def), owner: u.owner, pos: u.pos, sp, on_screen, rpx, contact: Contact::Visible, mine: u.owner == me, enemy: hostile(team, ut), fade: 1.0 });
        }
    }
    if !reveal {
        let fade_ticks = defs.rules.radar_fade_secs / DT;
        for g in p.mem.ghosts.values() {
            let d = g.def.map(|d| defs.get(d));
            let visible = g.live && infos.get(&g.id).map_or(false, |u| u.seen);
            // Use the interpolated position for live contacts.
            let (pos, y) = if g.live { infos.get(&g.id).map_or((g.pos, g.y), |u| (u.pos, u.y)) } else { (g.pos, g.y) };
            let contact = if visible {
                Contact::Visible
            } else if g.live {
                Contact::Radar
            } else {
                Contact::Stale
            };
            let fade = if g.gone && g.structure && defs.rules.ghosts_show_destroyed {
                // Destroyed out of sight: dimmed like its model (`view::ghost_visuals`).
                0.4
            } else if g.live || g.structure {
                1.0
            } else {
                (1.0 - (game.tick.saturating_sub(g.last_tick)) as f32 / fade_ticks).clamp(0.0, 1.0)
            };
            let (sp, on_screen, rpx) = project(pos, y, d);
            let shown_def = if contact == Contact::Visible { infos.get(&g.id).map(|u| u.def).or(g.def) } else { g.def };
            seen.push(Seen { id: g.id, def: shown_def, owner: g.owner, pos, sp, on_screen, rpx, contact, mine: false, enemy: hostile(team, game.team_of(g.owner)), fade });
        }
    }

    // A fixed draw order (far to near, then by id): overlapping icons must not swap places from
    // frame to frame, which they did when this list came straight out of a hash map.
    seen.sort_by(|a, b| a.sp.y.total_cmp(&b.sp.y).then(a.id.cmp(&b.id)));
    // Model level of detail (`view::model_lod`) measures the screen the same way.
    view.screen_h = sh;
    let fr = Frame { defs, game, map, infos: &infos, seen: &seen, team, sw, sh, mouse };
    let _ = (fr.team, fr.sw, fr.sh, fr.game);
    let hover = fr.hover(over_hud);
    let out = &mut p.out.0;
    let out_before = out.len();
    let occ = if matches!(view.mode, Mode::Place(_)) { local_occ(map, defs, &infos, game, team, &p.mem, reveal, if shift { &[] } else { &view.sel }) } else { vec![] };
    let lmb_down = p.mouse.just_pressed(MouseButton::Left);
    let lmb_up = p.mouse.just_released(MouseButton::Left);
    let lmb_held = p.mouse.pressed(MouseButton::Left);
    let rmb_down = p.mouse.just_pressed(MouseButton::Right);
    let rmb_up = p.mouse.just_released(MouseButton::Right);
    // Pings and drawings (`marks`): players only, not while watching a replay.
    let can_mark = !observer && view.replay.is_none();
    p.marks.expire(now);

    // ---------------------------------------------------------------- world input
    if !view.menu_open {
        if lmb_down && !over_hud {
            match view.mode {
                Mode::Place(_) | Mode::GroundAttack | Mode::Reclaim | Mode::Assist | Mode::Capture | Mode::Revive | Mode::Terraform | Mode::Load | Mode::Unload | Mode::Ferry => view.drag_start = Some(ground),
                Mode::AttackMove | Mode::Patrol | Mode::Move => {
                    view.path = vec![ground];
                    view.pathing = Some(0);
                }
                Mode::None => view.box_start = Some(Vec2::new(mouse.x, mouse.y)),
            }
        }
        if lmb_up {
            if let Some(start) = view.drag_start.take() {
                let radius = start.dist(ground);
                match view.mode {
                    // A conversion goes on a building: the one under the cursor, a neutral one or one of our own.
                    Mode::Place(d) if fr.d(d).convert.is_some() => {
                        let builders = fr.builders_of(view, d);
                        let target = hover.map(|h| &seen[h]).filter(|t| fr.fit_ok(t, me));
                        if !builders.is_empty() && radius >= 2.5 {
                            // A circle: every building in it that can be fitted out, nearest first.
                            let spots = fr.fit_area(&builders, d, &seen, me, start, radius);
                            if !spots.is_empty() {
                                let ids: Vec<u32> = builders.iter().map(|u| u.id).collect();
                                out.push(Command::Orders { ids, orders: spots.into_iter().map(|pos| Order::Build { def: d, pos }).collect(), queue: shift });
                                if !shift {
                                    view.mode = Mode::None;
                                }
                            }
                        } else if let (false, Some(t)) = (builders.is_empty(), target) {
                            let ids: Vec<u32> = builders.iter().map(|u| u.id).collect();
                            out.push(Command::Orders { ids, orders: vec![Order::Build { def: d, pos: t.pos }], queue: shift });
                            if !shift {
                                view.mode = Mode::None;
                            }
                        }
                    }
                    Mode::Place(d) => {
                        let builders = fr.builders_of(view, d);
                        if !builders.is_empty() {
                            let from = builders.iter().fold(v2(0.0, 0.0), |a, u| a + u.pos) * (1.0 / builders.len() as f32);
                            let spots = if fr.d(d).is_mine() { fr.mine_spots(d, start, radius.clamp(MINE_CIRCLE, MINE_CIRCLE_MAX), view.mine_gap, from) } else { fr.build_spots(d, start, ground, &occ, from, ctrl, p.settings.storage_gap) };
                            fr.order_build(&builders, d, &spots, &occ, shift, out);
                        }
                    }
                    Mode::Assist => {
                        if let Some(h) = hover.filter(|h| !seen[*h].enemy && seen[*h].contact == Contact::Visible) {
                            let ids: Vec<u32> = view.sel.iter().copied().filter(|id| *id != seen[h].id).collect();
                            if !ids.is_empty() {
                                out.push(Command::Orders { ids, orders: vec![Order::Assist(seen[h].id)], queue: shift });
                            }
                        }
                    }
                    Mode::Capture => {
                        if let Some(h) = hover.filter(|h| game.team_of(seen[*h].owner) != team && seen[*h].contact != Contact::Stale) {
                            let units = fr.selected(view);
                            let mut ids: Vec<u32> = units.iter().filter(|u| fr.d(u.def).is_engineer()).map(|u| u.id).collect();
                            ids.extend(fr.seizers(&units, &seen[h]));
                            if !ids.is_empty() {
                                out.push(Command::Orders { ids, orders: vec![Order::Capture(seen[h].id)], queue: shift });
                            }
                        }
                    }
                    Mode::GroundAttack => {
                        let enemy = hover.filter(|h| seen[*h].enemy && seen[*h].contact != Contact::Stale && radius < 1.5);
                        let order = match enemy {
                            Some(h) => Order::Attack(seen[h].id),
                            None => Order::AttackGround { pos: start, radius: if radius < 1.5 { 0.0 } else { radius } },
                        };
                        // An attack circle: infantry that can storm take every building in it enemy
                        // infantry hold (as many men to each as beat its holders, nearest first, the
                        // rest joining the nearest storm); the others shell the circle evenly.
                        let mut rest = view.sel.clone();
                        if radius >= 1.5 {
                            for (b, ids, _) in fr.occupy_area(&fr.selected(view), start, radius, true) {
                                rest.retain(|id| !ids.contains(id));
                                fr.send_in(b, ids, start, shift, out);
                            }
                            // Direct-fire units, missiles and planes share out the enemies in it.
                            for (id, orders) in fr.spread_attack(&rest, start, radius) {
                                rest.retain(|r| *r != id);
                                out.push(Command::Orders { ids: vec![id], orders, queue: shift });
                            }
                        }
                        if !rest.is_empty() {
                            out.push(Command::Orders { ids: rest, orders: vec![order], queue: shift });
                        }
                    }
                    Mode::Reclaim => {
                        let mut ids: Vec<u32> = fr.selected(view).iter().filter(|u| fr.d(u.def).can_assist() || fr.d(u.def).is_scavenger()).map(|u| u.id).collect();
                        // A wreck, else a tree or rock, under the click.
                        let single = wrecks.iter().filter(|w| w.1.dist(start) < pick(w, 2.0)).min_by(|a, b| a.1.dist(start).partial_cmp(&b.1.dist(start)).unwrap()).map(|w| (w.0, w.1)).or_else(|| features.nearest(start, 1.6, start));
                        // A click straight on a standing building takes that building apart
                        // (never a dragged circle: that only collects wrecks, trees and rocks).
                        let building = hover.filter(|h| seen[*h].contact == Contact::Visible && seen[*h].def.map_or(false, |d| fr.d(d).is_structure()) && (seen[*h].mine || game.team_of(seen[*h].owner) != team));
                        let order = match (single, building, radius < 1.5) {
                            (Some(w), _, true) => Some(Order::Reclaim(w.0)),
                            (None, Some(h), true) => {
                                ids = fr.selected(view).iter().filter(|u| fr.d(u.def).can_assist() && u.id != seen[h].id).map(|u| u.id).collect();
                                Some(Order::Reclaim(seen[h].id))
                            }
                            (None, None, true) => None,
                            _ => Some(Order::ReclaimArea { pos: start, radius }),
                        };
                        if let (Some(o), false) = (order, ids.is_empty()) {
                            out.push(Command::Orders { ids, orders: vec![o], queue: shift });
                        }
                    }
                    Mode::Revive => {
                        let ids: Vec<u32> = fr.selected(view).iter().filter(|u| fr.d(u.def).can_revive()).map(|u| u.id).collect();
                        let single = wrecks.iter().filter(|w| w.3 <= 0.0 && w.1.dist(start) < 2.0).min_by(|a, b| a.1.dist(start).partial_cmp(&b.1.dist(start)).unwrap());
                        let order = match (single, radius < 1.5) {
                            (Some(w), true) => Some(Order::Revive(w.0)),
                            (None, true) => None,
                            _ => Some(Order::ReviveArea { pos: start, radius }),
                        };
                        if let (Some(o), false) = (order, ids.is_empty()) {
                            out.push(Command::Orders { ids, orders: vec![o], queue: shift });
                        }
                    }
                    Mode::Terraform => {
                        let ids: Vec<u32> = fr.selected(view).iter().filter(|u| fr.d(u.def).is_engineer()).map(|u| u.id).collect();
                        if !ids.is_empty() {
                            let height = map.h(start) + view.terra_delta;
                            out.push(Command::Orders { ids, orders: vec![Order::Terraform { pos: start, radius: radius.max(3.0), height }], queue: shift });
                        }
                    }
                    Mode::Load => {
                        let sel = fr.selected(view);
                        let carriers: Vec<u32> = sel.iter().filter(|u| fr.d(u.def).transport.is_some() && !fr.d(u.def).is_structure()).map(|u| u.id).collect();
                        // Our own transports and buildings, and empty buildings (infantry only).
                        // ... and buildings enemy infantry hold (storming them).
                        let ours = |s: &Seen| game.team_of(s.owner) == team || (s.owner == NEUTRAL && s.def.map_or(false, |d| fr.d(d).is_garrison())) || !fr.stormers(&sel, s).is_empty();
                        let target = hover.filter(|h| radius < 1.5 && (seen[*h].contact == Contact::Visible || !seen[*h].enemy) && ours(&seen[*h])).map(|h| &seen[h]);
                        match target.and_then(|s| s.def.map(|d| (s, fr.d(d)))) {
                            Some((s, _)) if s.enemy => out.push(Command::Orders { ids: fr.stormers(&sel, s), orders: vec![Order::Load(s.id)], queue: shift }),
                            // Click on a transport: the selected units get in.
                            Some((s, d)) if d.transport.is_some() && sel.iter().any(|u| rides_in(fr.d(u.def), d)) => {
                                let riders: Vec<u32> = sel.iter().filter(|u| rides_in(fr.d(u.def), d)).map(|u| u.id).collect();
                                out.push(Command::Orders { ids: riders, orders: vec![Order::Load(s.id)], queue: shift })
                            }
                            // Click on a unit: the selected transports fetch it.
                            Some((s, d)) if carriable(d) && s.mine && sel.iter().any(|u| carriers.contains(&u.id) && fits(fr.d(u.def), d)) => {
                                let ids: Vec<u32> = sel.iter().filter(|u| carriers.contains(&u.id) && fits(fr.d(u.def), d)).map(|u| u.id).collect();
                                out.push(Command::Orders { ids, orders: vec![Order::Load(s.id)], queue: shift })
                            }
                            Some(_) => {}
                            None if radius >= 1.5 => {
                                // Infantry occupy (or storm) every building in the circle; transports
                                // pick up what stands in it.
                                let men: Vec<&Info> = sel.iter().copied().filter(|u| !carriers.contains(&u.id)).collect();
                                for (b, ids, _) in fr.occupy_area(&men, start, radius, false) {
                                    fr.send_in(b, ids, start, shift, out);
                                }
                                if !carriers.is_empty() {
                                    out.push(Command::Orders { ids: carriers, orders: vec![Order::LoadArea { pos: start, radius }], queue: shift });
                                }
                            }
                            None => {}
                        }
                    }
                    Mode::Ferry => {
                        let sel = fr.selected(view);
                        let mut ships: Vec<&Info> = sel.iter().copied().filter(|u| ferries(fr.d(u.def))).collect();
                        let mut riders: Vec<u32> = fr.ferry_riders(&sel);
                        // Units without a transport in the selection go to the beacon clicked on
                        // (factories rally there).
                        let mut beacon = fr.beacon_near(view.me, start);
                        // Transports clicked onto another route's beacon join that route.
                        let ship_ids: Vec<u32> = ships.iter().map(|u| u.id).collect();
                        if let (Some(b), false, false) = (beacon, ships.is_empty(), shift) {
                            if let Some(h) = fr.beacon_ship(view.me, b, &ship_ids) {
                                out.push(Command::Orders { ids: ship_ids.clone(), orders: vec![Order::Assist(h)], queue: false });
                                riders.retain(|id| !ship_ids.contains(id));
                                ships.clear();
                            }
                        }
                        if !ships.is_empty() {
                            riders.retain(|id| !ship_ids.contains(id));
                            let ids: Vec<u32> = ships.iter().map(|u| u.id).collect();
                            let route = |u: &Info| u.orders.iter().find_map(|o| if let Order::Ferry { pos, pick: true } = o { Some(*pos) } else { None });
                            match ships.iter().map(|u| route(u)).collect::<Option<Vec<V2>>>().filter(|_| shift) {
                                // Shift on a route: one more point after the drop point, which becomes a waypoint.
                                Some(b) => beacon = b.first().copied(),
                                None => {
                                    // A new route, its beacon where the transports are (or where their queues end).
                                    let ends: Vec<V2> = ships
                                        .iter()
                                        .map(|u| {
                                            let last = u.orders.iter().rev().find_map(|o| match o {
                                                Order::Move(p) | Order::AttackMove(p) | Order::Patrol(p) | Order::Unload { pos: p, .. } | Order::LoadArea { pos: p, .. } => Some(*p),
                                                _ => None,
                                            });
                                            if shift { last.unwrap_or(u.pos) } else { u.pos }
                                        })
                                        .collect();
                                    let b = ends.iter().fold(v2(0.0, 0.0), |a, p| a + *p) * (1.0 / ends.len() as f32);
                                    out.push(Command::Orders { ids: ids.clone(), orders: vec![Order::Ferry { pos: b, pick: true }], queue: shift });
                                    beacon = Some(b);
                                }
                            }
                            out.push(Command::Orders { ids, orders: vec![Order::Ferry { pos: start, pick: false }], queue: true });
                        }
                        if let (Some(b), false) = (beacon, riders.is_empty()) {
                            out.push(Command::Orders { ids: riders, orders: vec![Order::Ferry { pos: b, pick: true }], queue: shift });
                        }
                    }
                    Mode::Unload => {
                        let ids: Vec<u32> = fr.selected(view).iter().filter(|u| fr.d(u.def).transport.is_some()).map(|u| u.id).collect();
                        if !ids.is_empty() {
                            out.push(Command::Orders { ids, orders: vec![Order::Unload { pos: start, radius: radius.max(3.0), occupy: radius >= 1.5 }], queue: shift });
                        }
                    }
                    _ => {}
                }
                if !shift {
                    view.mode = Mode::None;
                }
            } else if view.pathing == Some(0) {
                view.pathing = None;
                let kind = match view.mode {
                    Mode::Patrol => MoveKind::Patrol,
                    Mode::Move => MoveKind::Move,
                    _ => MoveKind::AttackMove,
                };
                let path = std::mem::take(&mut view.path);
                let enemy = hover.filter(|h| seen[*h].enemy && seen[*h].contact != Contact::Stale && path_len(&path) < 2.5);
                if let (Some(h), MoveKind::AttackMove) = (enemy, kind) {
                    out.push(Command::Orders { ids: view.sel.clone(), orders: vec![Order::Attack(seen[h].id)], queue: shift });
                } else {
                    fr.order_move(view, &path, kind, shift, out);
                }
                if !shift {
                    view.mode = Mode::None;
                }
            } else if let Some(b) = view.box_start.take() {
                let b = Pos2::new(b.x, b.y);
                if b.distance(mouse) < 6.0 {
                    match hover.filter(|h| seen[*h].mine) {
                        Some(h) => {
                            let (id, d) = (seen[h].id, seen[h].def.unwrap_or(0));
                            if now - view.last_click.0 < 0.35 && view.last_click.1 == d {
                                // An occupied garrison takes every building on screen our infantry hold, whatever its type.
                                let held = fr.occupied(view);
                                let same: Vec<u32> = if held.contains(&id) {
                                    seen.iter().filter(|s| s.mine && s.on_screen && held.contains(&s.id)).map(|s| s.id).collect()
                                } else {
                                    seen.iter().filter(|s| s.mine && s.on_screen && s.def == Some(d)).map(|s| s.id).collect()
                                };
                                if shift {
                                    for s in same {
                                        if !view.sel.contains(&s) {
                                            view.sel.push(s);
                                        }
                                    }
                                } else {
                                    view.sel = same;
                                }
                            } else if shift {
                                if let Some(k) = view.sel.iter().position(|x| *x == id) {
                                    view.sel.remove(k);
                                } else {
                                    view.sel.push(id);
                                }
                            } else {
                                view.sel = vec![id];
                            }
                            view.last_click = (now, d);
                        }
                        None => {
                            if !shift {
                                view.sel.clear();
                            }
                        }
                    }
                } else {
                    let r = egui::Rect::from_two_pos(b, mouse);
                    let inside: Vec<&Seen> = seen.iter().filter(|s| s.mine && s.on_screen && r.contains(s.sp)).collect();
                    // A box picks the army first: fighting units and their support, without the
                    // commander, engineers and scavengers standing among them. Without any army
                    // unit in the box it takes the builders, and only then buildings.
                    let rank = |s: &Seen| -> u8 {
                        match s.def.map(|d| defs.get(d)) {
                            Some(d) if d.is_structure() => 0,
                            Some(d) if d.build.is_some() => 1,
                            _ => 2,
                        }
                    };
                    let top = inside.iter().map(|s| rank(s)).max().unwrap_or(0);
                    let ids: Vec<u32> = inside.iter().filter(|s| rank(s) == top).map(|s| s.id).collect();
                    if shift {
                        for id in ids {
                            if !view.sel.contains(&id) {
                                view.sel.push(id);
                            }
                        }
                    } else {
                        view.sel = ids;
                    }
                }
            }
        }
        if rmb_down && !over_hud {
            if let Mode::Place(d) = view.mode.clone() {
                // Field works: a line drawn with the right button, like a move order, becomes a
                // chain of pieces along it (a plain right-click still leaves build mode).
                if fr.d(d).is_fieldwork() && !fr.builders_of(view, d).is_empty() {
                    view.drag_start = None;
                    view.path = vec![ground];
                    view.pathing = Some(2);
                } else {
                    view.mode = Mode::None;
                    view.drag_start = None;
                    view.pathing = None;
                }
            } else if view.mode != Mode::None {
                view.mode = Mode::None;
                view.drag_start = None;
                view.pathing = None;
            } else if !view.sel.is_empty() {
                view.path = vec![ground];
                view.pathing = Some(1);
            } else if can_mark {
                // Nothing selected: a right-drag draws on the map, a right-click pings.
                view.path = vec![ground];
                view.pathing = Some(3);
            }
        }
        if rmb_up && view.pathing == Some(3) {
            view.pathing = None;
            let path = std::mem::take(&mut view.path);
            if path_len(&path) >= (view.cam_dist * 0.03).max(1.5) {
                p.marks.make(me, Mark::Line(super::marks::thin(path)), now);
            } else if p.marks.double_click(path[0], (view.cam_dist * 0.04).max(1.5), now) {
                p.ui_sounds.0.push(("ping", 0.8));
                p.marks.make(me, Mark::Ping(path[0]), now);
            }
        }
        if view.pathing.is_some() && view.path.len() < 500 && view.path.last().map_or(false, |l| l.dist(ground) > 0.8) {
            view.path.push(ground);
        }
        if rmb_up && view.pathing == Some(2) {
            view.pathing = None;
            let path = std::mem::take(&mut view.path);
            match view.mode.clone() {
                Mode::Place(d) if path_len(&path) >= 1.0 => {
                    let builders = fr.builders_of(view, d);
                    fr.order_build(&builders, d, &fr.fieldwork_path(d, &path), &occ, shift, out);
                    if !shift {
                        view.mode = Mode::None;
                    }
                }
                _ => view.mode = Mode::None,
            }
        }
        if rmb_up && view.pathing == Some(1) {
            view.pathing = None;
            let path = std::mem::take(&mut view.path);
            let units = fr.selected(view);
            if path_len(&path) >= 2.5 {
                fr.order_move(view, &path, if alt { MoveKind::AttackMove } else { MoveKind::Move }, shift, out);
            } else if !units.is_empty() {
                let order = |ids: Vec<u32>, o: Order| Command::Orders { ids, orders: vec![o], queue: shift };
                match fr.context(view, hover, ground, &wrecks, features) {
                    Context::Attack(id) => out.push(order(view.sel.clone(), Order::Attack(id))),
                    Context::AttackGround(pos) => out.push(order(view.sel.clone(), Order::AttackGround { pos, radius: 0.0 })),
                    Context::Capture(ids, id) => out.push(order(ids, Order::Capture(id))),
                    Context::Seize { capture, attack, id } => {
                        out.push(order(capture, Order::Capture(id)));
                        if !attack.is_empty() {
                            out.push(order(attack, Order::Attack(id)));
                        }
                    }
                    Context::Load(ids, id) => out.push(order(ids, Order::Load(id))),
                    Context::Ferry { riders, ships, beacon, host } => {
                        if !riders.is_empty() {
                            out.push(order(riders, Order::Ferry { pos: beacon, pick: true }));
                        }
                        if let (Some(h), false) = (host, ships.is_empty()) {
                            out.push(order(ships, Order::Assist(h)));
                        }
                    }
                    Context::Assist(ids, id) => out.push(order(ids, Order::Assist(id))),
                    Context::Wreck { reclaim, revive, id } => {
                        if !reclaim.is_empty() {
                            out.push(order(reclaim, Order::Reclaim(id)));
                        }
                        if !revive.is_empty() {
                            out.push(order(revive, Order::Revive(id)));
                        }
                    }
                    Context::Feature(ids, id) => out.push(order(ids, Order::Reclaim(id))),
                    Context::Trench(ids, spots) => {
                        let rest: Vec<u32> = units.iter().filter(|u| !ids.contains(&u.id) && !fr.d(u.def).is_structure()).map(|u| u.id).collect();
                        out.push(Command::Orders { ids, orders: spots.into_iter().map(Order::Move).collect(), queue: shift });
                        if !rest.is_empty() {
                            out.push(order(rest, Order::Move(ground)));
                        }
                    }
                    Context::Move => fr.order_move(view, &[ground], if alt { MoveKind::AttackMove } else { MoveKind::Move }, shift, out),
                }
            }
        }
    }

    // ---------------------------------------------------------------- keyboard
    let has_sel = !view.sel.is_empty();
    let mut do_stop = false;
    let mut do_upgrade = false;
    let mut do_repeat = false;
    let mut do_hold = false;
    view.preset = (p.settings.hotkeys == "faf_alternative") as u8;
    let faf = view.preset == 1;
    let stats_esc = view.stats.open && p.keys.just_pressed(KeyCode::Escape);
    if stats_esc {
        // Closes the statistics window only.
    } else if p.keys.just_pressed(KeyCode::Escape) {
        if view.loadout.is_some() {
            view.loadout = None;
        } else if view.mode != Mode::None || view.pathing.is_some() || view.drag_start.is_some() {
            view.mode = Mode::None;
            view.pathing = None;
            view.drag_start = None;
        } else if faf && has_sel && !view.menu_open {
            // FAF alternative preset: Esc is "stop"; the menu is on F10.
            do_stop = true;
        } else {
            view.menu_open = !view.menu_open;
        }
    }
    if p.keys.just_pressed(KeyCode::F10) {
        view.menu_open = !view.menu_open;
    }
    // Pausing the whole game: Pause key or Ctrl+P (both presets), the top bar button, the menu.
    if p.keys.just_pressed(KeyCode::Pause) || (ctrl && p.keys.just_pressed(KeyCode::KeyP) && !ctx.egui_wants_keyboard_input()) {
        view.pause_toggle = true;
    }
    let mut do_pause = !view.menu_open && has_sel && p.keys.just_pressed(KeyCode::Tab);
    if p.keys.just_pressed(KeyCode::F2) && !ctx.egui_wants_keyboard_input() {
        p.settings.show_hitboxes = !p.settings.show_hitboxes;
        p.settings.save();
    }
    if p.keys.just_pressed(KeyCode::F6) {
        p.settings.shadows = if p.settings.shadows > 0 { 0 } else { 2 };
        p.settings.save();
    }
    if !view.menu_open && !ctx.egui_wants_keyboard_input() {
        let jp = |k: KeyCode| p.keys.just_pressed(k);
        // --- selection shortcuts (same in both presets, FAF bindings)
        let pick = |f: &dyn Fn(&UnitDef) -> bool, on_screen: bool| -> Vec<u32> {
            seen.iter().filter(|s| s.mine && (!on_screen || s.on_screen) && s.def.map_or(false, |d| f(defs.get(d)))).map(|s| s.id).collect()
        };
        let mobile = |d: &UnitDef| !d.is_structure();
        if ctrl && !shift {
            if jp(KeyCode::KeyA) {
                view.sel = pick(&|d| d.is_air(), false);
            }
            if jp(KeyCode::KeyD) {
                view.sel = pick(&|d| mobile(d) && !d.is_air() && d.build.is_none(), false);
            }
            if jp(KeyCode::KeyB) {
                view.sel = pick(&|d| d.is_engineer(), false);
            }
            // "All units" means the army: no commander, engineers or scavengers.
            if jp(KeyCode::KeyX) {
                view.sel = pick(&|d| mobile(d) && d.build.is_none(), false);
            }
            if jp(KeyCode::KeyC) {
                view.sel = pick(&|d| mobile(d) && d.build.is_none(), true);
            }
            if jp(KeyCode::KeyH) {
                view.sel = pick(&|d| d.is_factory(), true);
            }
            if jp(KeyCode::Period) {
                view.sel = pick(&|d| d.is_engineer(), true);
            }
            if jp(KeyCode::KeyZ) && has_sel {
                let types: Vec<DefId> = fr.selected(view).iter().map(|u| u.def).collect();
                view.sel = pick(&|d| types.contains(&d.idx), false);
            }
            if jp(KeyCode::KeyK) && has_sel {
                out.push(Command::SelfDestruct { ids: view.sel.clone() });
            }
            // FAF: share the queued orders of the selection out among it.
            if jp(KeyCode::KeyR) && has_sel {
                out.extend(distribute_orders(defs, map, &infos, &wrecks, &view.sel));
            }
        }
        // FAF: "/" selects the nearest (to the pointer) extractor of the lowest tier one has, preferring those
        // that can still be upgraded and are not upgrading yet; Shift+/ adds the next nearest one.
        if jp(KeyCode::Slash) && !ctrl {
            let mexes: Vec<&Info> = infos
                .values()
                .filter(|u| u.owner == me && u.built.is_none() && u.host == 0 && defs.get(u.def).needs_deposit && defs.get(u.def).is_structure())
                .filter(|u| !shift || !view.sel.contains(&u.id))
                .collect();
            let rank = |u: &Info| (u.upg.is_some() || defs.get(u.def).upgrade_id.is_none(), defs.get(u.def).tier);
            if let Some(low) = mexes.iter().map(|u| rank(u)).min() {
                let pick = mexes.iter().filter(|u| rank(u) == low).min_by(|a, b| (a.pos.dist(ground), a.id).partial_cmp(&(b.pos.dist(ground), b.id)).unwrap_or(std::cmp::Ordering::Equal));
                if let Some(m) = pick {
                    if shift {
                        view.sel.push(m.id);
                    } else {
                        view.sel = vec![m.id];
                    }
                }
            }
        }
        if ctrl && shift {
            for (key, cat) in [(KeyCode::KeyD, "land"), (KeyCode::KeyA, "air")] {
                if jp(key) {
                    let near = seen
                        .iter()
                        .filter(|s| s.mine && s.def.map_or(false, |d| defs.get(d).is_factory() && defs.get(d).build.as_ref().map_or(false, |b| b.categories.iter().any(|c| c == cat))))
                        .min_by(|a, b| a.pos.dist(view.cam_target).partial_cmp(&b.pos.dist(view.cam_target)).unwrap());
                    if let Some(f) = near {
                        view.sel = vec![f.id];
                    }
                }
            }
        }
        // --- commands
        if has_sel && !ctrl {
            // Same keys in both presets.
            if jp(KeyCode::KeyL) {
                view.mode = Mode::Load;
            }
            if jp(KeyCode::KeyK) {
                view.mode = Mode::Unload;
            }
            if jp(KeyCode::KeyF) {
                view.mode = Mode::Ferry;
            }
            if jp(KeyCode::KeyJ) {
                view.mode = Mode::Revive;
            }
            do_hold = jp(KeyCode::KeyH);
            // Infantry dig in (same preset-independent key as the button).
            if jp(KeyCode::KeyB) && fr.game.dig_in {
                let ids: Vec<u32> = fr.selected(view).iter().filter(|u| fr.d(u.def).is_infantry() && !fr.d(u.def).is_structure() && u.host == 0).map(|u| u.id).collect();
                if !ids.is_empty() {
                    out.push(Command::Orders { ids, orders: vec![Order::DigIn], queue: shift });
                }
            }
            if faf {
                if jp(KeyCode::KeyQ) {
                    view.mode = Mode::Reclaim;
                }
                if jp(KeyCode::KeyW) {
                    view.mode = if alt { Mode::Patrol } else { Mode::Move };
                }
                if jp(KeyCode::KeyI) || jp(KeyCode::KeyT) {
                    view.mode = Mode::Assist;
                }
                if jp(KeyCode::KeyR) {
                    view.mode = Mode::GroundAttack;
                }
                do_repeat = jp(KeyCode::Backquote);
                do_upgrade = jp(KeyCode::KeyO);
                // Hotbuild: one key per building/unit class, repeated presses cycle through the class.
                for key in [KeyCode::KeyZ, KeyCode::KeyX, KeyCode::KeyC, KeyCode::KeyV, KeyCode::KeyD, KeyCode::KeyS, KeyCode::KeyG, KeyCode::KeyM, KeyCode::KeyY] {
                    if !jp(key) {
                        continue;
                    }
                    let units = fr.selected(view);
                    let Some(lead) = units.iter().find(|u| !fr.d(u.def).builds.is_empty()).copied() else { continue };
                    let ld = fr.d(lead.def);
                    let mut cands: Vec<DefId> = ld.builds.iter().copied().filter(|d| hot_key(fr.d(*d)) == Some(key)).collect();
                    cands.sort_by_key(|d| std::cmp::Reverse(fr.d(*d).tier));
                    if cands.is_empty() {
                        continue;
                    }
                    let cycling = view.hot.0 == Some(key) && now - view.hot.2 < 1.2;
                    let idx = if cycling { (view.hot.1 + 1) % cands.len() } else { 0 };
                    let d = cands[idx];
                    if ld.is_factory() {
                        let n: i16 = if shift { 5 } else { 1 };
                        for f in units.iter().filter(|u| u.def == lead.def) {
                            if cycling && view.hot.3 != d {
                                // Swap the unit queued by the previous press for the next one in the class.
                                out.push(Command::Produce { factory: f.id, def: view.hot.3, count: -n });
                            }
                            out.push(Command::Produce { factory: f.id, def: d, count: n });
                        }
                    } else {
                        view.mode = Mode::Place(d);
                    }
                    view.hot = (Some(key), idx, now, d);
                }
            } else {
                if jp(KeyCode::KeyA) {
                    view.mode = Mode::AttackMove;
                }
                if jp(KeyCode::KeyP) {
                    view.mode = Mode::Patrol;
                }
                if jp(KeyCode::KeyG) {
                    view.mode = Mode::GroundAttack;
                }
                if jp(KeyCode::KeyE) {
                    view.mode = Mode::Reclaim;
                }
                do_stop |= jp(KeyCode::KeyS);
                do_upgrade = jp(KeyCode::KeyU);
                do_repeat = jp(KeyCode::KeyR);
            }
        }
        if jp(KeyCode::Period) && !ctrl {
            let mut ids: Vec<(u32, V2)> = infos.values().filter(|u| u.owner == me && fr.d(u.def).is_engineer() && u.built.is_none() && u.host == 0 && u.orders.is_empty()).map(|u| (u.id, u.pos)).collect();
            if !ids.is_empty() {
                ids.sort_by_key(|x| x.0);
                view.idle_cycle = (view.idle_cycle + 1) % ids.len();
                view.sel = vec![ids[view.idle_cycle].0];
                if !alt {
                    view.cam_target = ids[view.idle_cycle].1;
                }
            }
        }
        if jp(KeyCode::Comma) || jp(KeyCode::Home) {
            let com = defs.factions[player.faction as usize].commander;
            if let Some(c) = infos.values().find(|u| u.owner == me && Some(u.def) == com) {
                view.sel = vec![c.id];
                if !alt {
                    view.cam_target = c.pos;
                }
            }
        }
        let digits = [KeyCode::Digit0, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9];
        for (g, k) in digits.iter().enumerate() {
            if jp(*k) {
                if ctrl {
                    view.groups[g] = view.sel.clone();
                } else if !view.groups[g].is_empty() {
                    view.groups[g].retain(|id| infos.contains_key(id));
                    if shift {
                        // Shift: add the group to the current selection.
                        for id in view.groups[g].clone() {
                            if !view.sel.contains(&id) {
                                view.sel.push(id);
                            }
                        }
                    } else {
                        view.sel = view.groups[g].clone();
                    }
                    if view.last_group.1 == g && now - view.last_group.0 < 0.4 {
                        let us = fr.selected(view);
                        if !us.is_empty() {
                            view.cam_target = us.iter().fold(v2(0.0, 0.0), |a, u| a + u.pos) * (1.0 / us.len() as f32);
                        }
                    }
                    view.last_group = (now, g);
                }
            }
        }
    }

    // ---------------------------------------------------------------- 3D helpers (gizmos)
    let g = &mut p.gizmos;
    let selected = fr.selected(view);
    let sel_col = Color::srgba(0.4, 1.0, 0.5, 0.9);
    for (k, u) in selected.iter().enumerate() {
        let d = fr.d(u.def);
        if k < 250 {
            ring(g, map, u.pos, d.radius() + 0.25, sel_col);
        }
        if selected.len() <= 12 || k < 3 {
            if d.armed() {
                for (r, c) in range_rings(d, 0.6) {
                    ring(g, map, u.pos, r, c);
                }
                let minr = d.weapons[0].min_range;
                if minr > 0.0 {
                    ring(g, map, u.pos, minr, Color::srgba(1.0, 0.6, 0.2, 0.4));
                }
            }
            // An occupied building: the weapon ranges of the infantry firing from its roof.
            if d.is_garrison() {
                let mut shown: Vec<(u32, u32)> = vec![];
                for r in infos.values().filter(|r| r.host == u.id && r.built.is_none()) {
                    for (rad, c) in range_rings(fr.d(r.def), 0.6) {
                        let key = (rad.to_bits(), c.to_srgba().blue.to_bits());
                        if !shown.contains(&key) {
                            shown.push(key);
                            ring(g, map, u.pos, rad, c);
                        }
                    }
                }
            }
            let wx = fr.defs.rules.weather_of(fr.game.weather);
            radar_rings(g, map, u.pos, d, 0.6, wx.radar);
            if let Some(bd) = d.binoculars.as_ref().filter(|b| b.range > 0.0) {
                binocular_cone(g, map, u.pos, u.look, bd.angle.clamp(1.0, 170.0).to_radians(), bd.range * wx.binoculars, u.lock != 0);
            }
            if d.is_station() {
                ring(g, map, u.pos, d.build_range(), Color::srgba(0.5, 1.0, 0.6, 0.6));
            }
        }
    }
    // The area a drone keeper's drone can work in (its leash), around every own keeper in sight; brighter when selected.
    for u in infos.values().filter(|u| u.owner == me && u.host == 0 && u.built.is_none()) {
        if let Some(dr) = fr.d(u.def).drone.as_ref() {
            let on = view.sel.contains(&u.id);
            ring(g, map, u.pos, dr.leash, if on { Color::srgba(0.5, 0.85, 1.0, 0.7) } else { Color::srgba(0.5, 0.85, 1.0, 0.22) });
        }
    }
    // Order queues: of the selection, or (shift held, as in SupCom) of every own unit.
    let queued: Vec<&Info> = if shift {
        infos.values().filter(|u| u.owner == me && u.host == 0 && (!u.orders.is_empty() || u.factory.as_ref().is_some_and(|f| !f.rally.is_empty()))).collect()
    } else {
        selected.iter().take(60).copied().collect()
    };
    for u in queued {
        let mut last = u.pos;
        // A factory's rally orders, drawn like a unit's queue.
        let rally = u.factory.as_ref().map(|f| f.rally.as_slice()).unwrap_or_default();
        for r in rally.iter().filter_map(order_point) {
            ring(g, map, r, 0.5, Color::srgba(0.3, 0.8, 1.0, 0.8));
        }
        for o in rally.iter().chain(&u.orders) {
            let (pt, c) = match o {
                Order::Move(pt) => (Some(*pt), Color::srgba(0.3, 0.8, 1.0, 0.7)),
                Order::AttackMove(pt) => (Some(*pt), Color::srgba(1.0, 0.4, 0.3, 0.7)),
                Order::Patrol(pt) => (Some(*pt), Color::srgba(0.4, 0.9, 0.9, 0.7)),
                Order::Build { def, pos } => {
                    let h = fr.d(*def).footprint as f32 * CELL * 0.5;
                    let c = Color::srgba(1.0, 0.9, 0.3, 0.8);
                    for (a, b) in [((-h, -h), (h, -h)), ((h, -h), (h, h)), ((h, h), (-h, h)), ((-h, h), (-h, -h))] {
                        ground_line(g, map, *pos + v2(a.0, a.1), *pos + v2(b.0, b.1), c);
                    }
                    (Some(*pos), c)
                }
                Order::Attack(id) => (infos.get(id).map(|t| t.pos), Color::srgba(1.0, 0.2, 0.2, 0.8)),
                Order::AttackGround { pos, radius } => {
                    ring(g, map, *pos, radius.max(0.6), Color::srgba(1.0, 0.3, 0.2, 0.8));
                    (Some(*pos), Color::srgba(1.0, 0.3, 0.2, 0.8))
                }
                Order::Assist(id) => (infos.get(id).map(|t| t.pos), Color::srgba(0.9, 0.9, 0.3, 0.7)),
                Order::Reclaim(id) => (wrecks.iter().find(|w| w.0 == *id).map(|w| w.1).or_else(|| features.get(*id).map(|f| f.pos)).or_else(|| infos.get(id).map(|t| t.pos)), Color::srgba(0.6, 1.0, 0.4, 0.7)),
                Order::ReviveArea { pos, radius } => {
                    ring(g, map, *pos, *radius, Color::srgba(0.5, 0.9, 1.0, 0.8));
                    (Some(*pos), Color::srgba(0.5, 0.9, 1.0, 0.8))
                }
                Order::Terraform { pos, radius, .. } => {
                    ring(g, map, *pos, *radius, Color::srgba(0.85, 0.65, 0.35, 0.9));
                    (Some(*pos), Color::srgba(0.85, 0.65, 0.35, 0.9))
                }
                Order::Load(id) => (infos.get(id).map(|t| t.pos), Color::srgba(0.4, 0.8, 1.0, 0.8)),
                Order::LoadArea { pos, radius } => {
                    ring(g, map, *pos, radius.max(0.6), Color::srgba(0.4, 0.8, 1.0, 0.8));
                    (Some(*pos), Color::srgba(0.4, 0.8, 1.0, 0.8))
                }
                Order::Unload { pos, radius, .. } => {
                    ring(g, map, *pos, radius.max(0.6), Color::srgba(1.0, 0.75, 0.3, 0.8));
                    (Some(*pos), Color::srgba(1.0, 0.75, 0.3, 0.8))
                }
                Order::Ferry { pos, pick } => {
                    if !pick {
                        ring(g, map, *pos, 0.8, FERRY_COLOR);
                    }
                    (Some(*pos), FERRY_COLOR)
                }
                Order::Revive(id) => (wrecks.iter().find(|w| w.0 == *id).map(|w| w.1), Color::srgba(0.5, 0.9, 1.0, 0.8)),
                Order::Capture(id) => (infos.get(id).map(|t| t.pos), Color::srgba(0.8, 0.5, 1.0, 0.8)),
                Order::ReclaimArea { pos, radius } => {
                    ring(g, map, *pos, *radius, Color::srgba(0.6, 1.0, 0.4, 0.7));
                    (Some(*pos), Color::srgba(0.6, 1.0, 0.4, 0.7))
                }
                // Digging in where the previous order ends: a small square there.
                Order::DigIn => {
                    let c = Color::srgba(0.45, 0.9, 0.35, 0.85);
                    for (a, b) in [((-1.0, -1.0), (1.0, -1.0)), ((1.0, -1.0), (1.0, 1.0)), ((1.0, 1.0), (-1.0, 1.0)), ((-1.0, 1.0), (-1.0, -1.0))] {
                        ground_line(g, map, last + v2(a.0, a.1), last + v2(b.0, b.1), c);
                    }
                    (None, c)
                }
            };
            if let Some(pt) = pt {
                ground_line(g, map, last, pt, c);
                last = pt;
            }
        }
        // A ferry route is a loop: back from its last point to its first.
        if ferries(fr.d(u.def)) {
            if let Some(first) = u.orders.iter().find_map(|o| if let Order::Ferry { pos, .. } = o { Some(*pos) } else { None }) {
                ground_line(g, map, last, first, FERRY_COLOR);
            }
        }
    }
    // Ferry beacons: a post with two rings, always shown.
    for b in fr.beacons(me) {
        ring(g, map, b, 1.2, FERRY_COLOR);
        ring(g, map, b, 2.0, FERRY_COLOR);
        let base = b.at(map.surface(b));
        g.line(base, base + Vec3::Y * 5.0, FERRY_COLOR);
    }
    // Build and reclaim beams.
    for u in infos.values() {
        if u.work == 0 || !(fr.d(u.def).can_assist() || fr.d(u.def).is_scavenger()) || !p.fog.visible(u.pos) && game.team_of(u.owner) != team {
            continue;
        }
        let target = infos.get(&u.work).map(|t| t.pos.at(t.y + 0.4)).or_else(|| wrecks.iter().find(|w| w.0 == u.work).map(|w| w.1.at(map.h(w.1) + 0.3))).or_else(|| features.get(u.work).map(|f| f.pos.at(map.h(f.pos) + 0.8)));
        if let Some(t) = target {
            let flick = 0.5 + 0.5 * ((now * 22.0 + u.id as f64).sin() as f32);
            let a = u.pos.at(u.y + fr.d(u.def).height() * 0.9);
            g.line(a, t, Color::srgba(0.4, 1.0, 0.55, 0.4 + 0.6 * flick));
            g.line(a, t + Vec3::new(0.3, -0.2, 0.2), Color::srgba(0.8, 1.0, 0.5, 0.3 + 0.4 * flick));
        }
    }
    // Control points: a ring in the holder's colour, and inside it one that grows with a capture.
    let team_rgb = |t: u8| -> [f32; 3] { game.players.iter().find(|pl| pl.team == t).map_or([0.75, 0.75, 0.75], |pl| defs.rules.player_colors[pl.color as usize % defs.rules.player_colors.len()]) };
    for cp in &game.points {
        let c = team_rgb(cp.owner);
        ring(g, map, cp.pos, defs.rules.cp_radius, Color::srgba(c[0], c[1], c[2], 0.9));
        ring(g, map, cp.pos, defs.rules.cp_radius - 0.4, Color::srgba(c[0], c[1], c[2], 0.5));
        if cp.progress > 0.0 {
            let b = team_rgb(cp.by);
            ring(g, map, cp.pos, (defs.rules.cp_radius * cp.progress).max(0.5), Color::srgba(b[0], b[1], b[2], 1.0));
        }
        let base = cp.pos.at(map.surface(cp.pos));
        g.line(base, base + Vec3::Y * 7.0, Color::srgba(c[0], c[1], c[2], 0.9));
    }
    // Previews for the active command.
    let preview = Color::srgba(1.0, 0.9, 0.4, 0.95);
    match view.mode {
        Mode::Place(d) if !over_hud && fr.d(d).convert.is_some() => {
            // Conversion: the building under the cursor lights up green where it can be fitted out.
            let green = Color::srgba(0.3, 1.0, 0.4, 1.0);
            if let Some(a) = view.drag_start.filter(|a| a.dist(ground) >= 2.5) {
                // A circle: it lights up every building it would fit out.
                ring(g, map, a, a.dist(ground), green);
                ground_line(g, map, a, ground, green);
                let builders = fr.builders_of(view, d);
                for pos in fr.fit_area(&builders, d, &seen, me, a, a.dist(ground)) {
                    ring(g, map, pos, 2.0, green);
                }
            } else if let Some(t) = hover.map(|h| &seen[h]).filter(|t| t.contact == Contact::Visible && t.def.is_some_and(|x| fr.d(x).is_structure() && (fr.d(x).is_garrison() || t.owner == NEUTRAL))) {
                let ok = t.owner == NEUTRAL || t.owner == me;
                let r = t.def.map_or(1.0, |x| fr.d(x).footprint as f32 * CELL * 0.5);
                ring(g, map, t.pos, r + 0.5, if ok { Color::srgba(0.3, 1.0, 0.4, 1.0) } else { Color::srgba(1.0, 0.25, 0.2, 1.0) });
            }
        }
        Mode::Place(d) if !over_hud => {
            let df = fr.d(d);
            let from = selected.first().map_or(ground, |u| u.pos);
            let mine_circle = df.is_mine().then(|| view.drag_start.map_or((ground, MINE_CIRCLE), |a| (a, a.dist(ground).clamp(MINE_CIRCLE, MINE_CIRCLE_MAX))));
            let spots = match (view.drag_start, mine_circle) {
                (_, Some((c, r))) => fr.mine_spots(d, c, r, view.mine_gap, from),
                (Some(a), None) => fr.build_spots(d, a, ground, &occ, from, ctrl, p.settings.storage_gap),
                (None, None) if view.pathing == Some(2) => fr.fieldwork_path(d, &view.path),
                (None, None) => vec![snap(defs, map, d, ground)],
            };
            if let Some((c, r)) = mine_circle {
                // Mines: the circle and a small ring per mine, green where it can go.
                ring(g, map, c, r, preview);
                for pt in &spots {
                    let col = if can_place(defs, map, &occ, d, *pt) { Color::srgba(0.3, 1.0, 0.4, 1.0) } else { Color::srgba(1.0, 0.25, 0.2, 1.0) };
                    ring(g, map, *pt, 0.55, col);
                }
            }
            if view.pathing == Some(2) && view.path.len() > 1 {
                g.linestrip(view.path.iter().map(|pt| pt.at(map.surface(*pt) + 0.35)), preview);
            }
            if let (Some(a), true) = (view.drag_start, df.needs_deposit) {
                ring(g, map, a, a.dist(ground), preview);
            }
            for pt in spots.iter().filter(|_| mine_circle.is_none()) {
                let ok = can_place(defs, map, &occ, d, *pt);
                let c = if ok { Color::srgba(0.3, 1.0, 0.4, 1.0) } else { Color::srgba(1.0, 0.25, 0.2, 1.0) };
                let h = df.footprint as f32 * CELL * 0.5;
                let base = map.surface(*pt);
                for (a, b) in [((-h, -h), (h, -h)), ((h, -h), (h, h)), ((h, h), (-h, h)), ((-h, h), (-h, -h))] {
                    let (pa, pb) = (*pt + v2(a.0, a.1), *pt + v2(b.0, b.1));
                    ground_line(g, map, pa, pb, c);
                    g.line(pa.at(base + df.height()), pb.at(base + df.height()), c);
                    g.line(pa.at(base + 0.2), pa.at(base + df.height()), c);
                }
            }
            if let Some(pt) = spots.first() {
                for (r, c) in range_rings(df, 0.8) {
                    ring(g, map, *pt, r, c);
                }
                radar_rings(g, map, *pt, df, 0.8, fr.defs.rules.weather_of(fr.game.weather).radar);
                if df.is_station() {
                    ring(g, map, *pt, df.build_range(), Color::srgba(0.5, 1.0, 0.6, 0.8));
                }
            }
        }
        Mode::GroundAttack | Mode::Reclaim | Mode::Revive | Mode::Load | Mode::Unload | Mode::Ferry | Mode::Terraform => {
            let c = match view.mode {
                Mode::Ferry => FERRY_COLOR,
                Mode::Reclaim => Color::srgba(0.6, 1.0, 0.4, 1.0),
                Mode::Revive => Color::srgba(0.5, 0.9, 1.0, 1.0),
                Mode::Load => Color::srgba(0.4, 0.8, 1.0, 1.0),
                Mode::Unload => Color::srgba(1.0, 0.75, 0.3, 1.0),
                Mode::Terraform => Color::srgba(0.85, 0.65, 0.35, 1.0),
                _ => Color::srgba(1.0, 0.3, 0.2, 1.0),
            };
            // Unloading and terraforming always cover an area, even on a plain click.
            let least = if matches!(view.mode, Mode::Unload | Mode::Terraform) { 3.0 } else { 0.5 };
            match view.drag_start {
                Some(a) => {
                    ring(g, map, a, a.dist(ground).max(least), c);
                    ground_line(g, map, a, ground, c);
                    // Infantry: the buildings they would occupy (blue) or storm (red).
                    // An attack circle: the buildings the infantry would storm.
                    if matches!(view.mode, Mode::Load | Mode::GroundAttack) && a.dist(ground) >= 1.5 {
                        for (b, _, storm) in fr.occupy_area(&selected, a, a.dist(ground), view.mode == Mode::GroundAttack) {
                            if let Some(u) = fr.infos.get(&b) {
                                let col = if storm { Color::srgba(1.0, 0.35, 0.25, 1.0) } else { c };
                                ring(g, map, u.pos, fr.d(u.def).footprint.max(1) as f32 * CELL * 0.6, col);
                            }
                        }
                    }
                }
                None if least > 1.0 && !over_hud => ring(g, map, ground, least, c),
                None => {}
            }
        }
        _ => {}
    }
    if matches!(view.pathing, Some(0 | 1)) && path_len(&view.path) >= 2.5 {
        let c = if view.pathing == Some(0) || alt { Color::srgba(1.0, 0.45, 0.3, 1.0) } else { Color::srgba(0.3, 0.9, 1.0, 1.0) };
        g.linestrip(view.path.iter().map(|pt| pt.at(map.surface(*pt) + 0.35)), c);
        let movers: Vec<&Info> = selected.iter().copied().filter(|u| !fr.d(u.def).is_structure() && !fr.d(u.def).is_plane()).collect();
        for pt in fr.formation(&movers, &view.path) {
            ring(g, map, pt, 0.45, c);
        }
    }

    // Pings and drawings: lines hug the ground, a ping sends rings out from its spot for a few seconds.
    let mark_col = |owner: u8, a: f32| {
        let c = super::owner_color(defs, game, owner).1;
        Color::srgba(c[0], c[1], c[2], a)
    };
    if view.pathing == Some(3) && view.path.len() > 1 {
        let c = mark_col(me, 1.0);
        g.linestrip(view.path.iter().map(|pt| pt.at(map.surface(*pt) + 0.4)), c);
    }
    for m in &p.marks.shown {
        let a = m.alpha(now);
        match &m.mark {
            Mark::Line(pts) => g.linestrip(pts.iter().map(|pt| pt.at(map.surface(*pt) + 0.4)), mark_col(m.owner, a)),
            Mark::Ping(pt) => {
                let age = (now - m.born) as f32;
                let size = (view.cam_dist * 0.035).clamp(1.5, 12.0);
                for k in 0..2 {
                    let t = (age * 0.8 + k as f32 * 0.5).fract();
                    ring(g, map, *pt, size * (0.3 + 2.2 * t), mark_col(m.owner, a * (1.0 - t)));
                }
                ring(g, map, *pt, size * 0.3, mark_col(m.owner, a));
                let y = map.surface(*pt);
                g.line(pt.at(y), pt.at(y + size * 2.5), mark_col(m.owner, a));
            }
        }
    }

    // Hit boxes (setting): faces translucent, edges bright; only units in direct sight (or all when revealed).
    if p.settings.show_hitboxes {
        let bgb = ctx.layer_painter(egui::LayerId::background());
        const FACES: [[usize; 4]; 6] = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
        const EDGES: [[usize; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
        for u in infos.values().filter(|u| u.seen && u.host == 0 && u.built.is_none()) {
            let hb = defs.get(u.def).hit_box();
            let (hw, hl) = (hb[0] * 0.5, hb[2] * 0.5);
            let (fx, fz) = (u.yaw.cos(), u.yaw.sin());
            // `Cen::hit_local`: across = dot with `face.perp()`, along = dot with `face`.
            let pf = v2(fx, fz).perp();
            let mut pts = [Pos2::ZERO; 8];
            let mut ok = true;
            for (k, pt) in pts.iter_mut().enumerate() {
                let (sx, sz) = (if k & 1 == 0 { -hw } else { hw }, if k & 2 == 0 { -hl } else { hl });
                let y = if k & 4 == 0 { u.y - crate::sim::HIT_BELOW } else { u.y + hb[1] };
                match w2s(view, Vec3::new(u.pos.x + fx * sz + pf.x * sx, y, u.pos.y + fz * sz + pf.y * sx)) {
                    // Corners nearer than the camera's near plane project to huge, wrong coordinates (giant
                    // translucent planes across the view): such a box is skipped whole.
                    Some((sp, depth)) if depth >= (view.cam_dist * 0.02).max(0.3) => *pt = sp,
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok || pts.iter().all(|q| q.x < -50.0 || q.x > sw + 50.0 || q.y < -50.0 || q.y > sh + 50.0) {
                continue;
            }
            let (_, c) = super::owner_color(defs, game, u.owner);
            let c = rgb(c);
            let fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 28);
            let edge = Color32::from_rgb(c.r().saturating_add(70), c.g().saturating_add(70), c.b().saturating_add(70));
            for f in FACES {
                bgb.add(egui::Shape::convex_polygon(f.iter().map(|&i| pts[i]).collect(), fill, Stroke::NONE));
            }
            for e in EDGES {
                bgb.line_segment([pts[e[0]], pts[e[1]]], Stroke::new(1.5, edge));
            }
        }
    }

    // ---------------------------------------------------------------- 2D overlay: icons, blips, bars
    let bg = ctx.layer_painter(egui::LayerId::background());
    let blip = p.assets.blip.get_or_insert_with(|| ctx.load_texture("blip", egui::ColorImage::from_rgba_unmultiplied([icons::ICON, icons::ICON], &icons::render_blip()), egui::TextureOptions::LINEAR)).clone();
    // Free mass deposits: a bright green marker floating above the spot, at every zoom level.
    // A deposit with a known extractor on it (seen or remembered) shows that building's icon instead.
    let pumps: Vec<V2> = seen.iter().filter(|s| s.def.map_or(false, |d| defs.get(d).needs_deposit)).map(|s| s.pos).collect();
    for dep in &map.deposits {
        if pumps.iter().any(|q| q.dist(*dep) < 1.5) {
            continue;
        }
        let y = map.surface(*dep);
        let (Some((base, _)), Some((top, _))) = (w2s(view, dep.at(y)), w2s(view, dep.at(y + 2.2))) else { continue };
        let r = (900.0 / view.cam_dist.max(1.0)).clamp(8.0, 12.0);
        // Never closer to the spot than the marker is tall, so it stays "above" when zoomed far out.
        let c = egui::pos2(top.x, top.y.min(base.y - r * 1.5));
        bg.line_segment([base, c], Stroke::new(3.0, rgba(0, 0, 0, 150)));
        bg.line_segment([base, c], Stroke::new(1.5, rgba(90, 255, 120, 230)));
        bg.circle_filled(base, 2.2, rgba(90, 255, 120, 230));
        let hex = |k: f32| -> Vec<Pos2> { (0..6).map(|i| { let a = i as f32 * std::f32::consts::FRAC_PI_3; egui::pos2(c.x + a.sin() * r * k, c.y - a.cos() * r * k) }).collect() };
        bg.add(egui::Shape::convex_polygon(hex(1.0), rgba(10, 35, 15, 235), Stroke::NONE));
        bg.add(egui::Shape::convex_polygon(hex(0.8), rgba(60, 235, 95, 255), Stroke::NONE));
        bg.add(egui::Shape::convex_polygon(hex(0.42), rgba(225, 255, 190, 255), Stroke::NONE));
    }
    // Trench pieces in sight: infantry standing in one get a small shovel above them while the trench's
    // own icon is not drawn (close up), so they can be told from men in the open.
    let trenches: Vec<V2> = seen.iter().filter(|s| s.contact == Contact::Visible && s.def.map_or(false, |d| defs.get(d).work().map_or(false, |w| w.1 > 0.0))).map(|s| s.pos).collect();
    // Neutral buildings are drawn first so every unit icon (and its bars) lands on top of them.
    let mut order: Vec<usize> = (0..seen.len()).collect();
    order.sort_by_key(|&k| {
        let s = &seen[k];
        !(s.owner == NEUTRAL && s.def.map_or(false, |d| defs.get(d).is_structure()))
    });
    for k in order {
        let s = &seen[k];
        if !s.on_screen {
            continue;
        }
        let (_, col) = super::owner_color(defs, game, s.owner);
        let col = rgb(col);
        let selected_here = s.mine && view.sel.contains(&s.id);
        let d = s.def.map(|d| defs.get(d));
        // Settings: no strategic icons for neutral map buildings.
        let no_icon = !p.settings.neutral_icons && s.owner == NEUTRAL && d.map_or(false, |d| d.is_structure());
        match (s.contact, d) {
            _ if no_icon => {}
            (Contact::Visible, Some(d)) => {
                let size = icons::icon_size(d) * p.settings.icon_scale.clamp(0.5, 3.0);
                // Strategic icon once the camera is far enough out, or the model is a speck.
                if super::as_icon(view, &p.settings, s.rpx) {
                    let tex = p.assets.icon(&ctx, d);
                    if selected_here {
                        bg.circle_stroke(s.sp, size * 0.62, Stroke::new(1.5, Color32::WHITE));
                    }
                    bg.image(tex.id(), egui::Rect::from_center_size(s.sp, egui::vec2(size, size)), UV, col);
                }
            }
            (_, Some(d)) => {
                // Known type, not in sight: dimmed icon (radar contact or remembered building).
                // A remembered neutral building whose model stands in the fog follows the zoom
                // setting like a building in sight: no icon over the model up close.
                let model_only = s.contact == Contact::Stale && s.owner == NEUTRAL && d.is_structure() && p.settings.ghost_models && !super::as_icon(view, &p.settings, s.rpx);
                if !model_only {
                    let size = icons::icon_size(d) * p.settings.icon_scale.clamp(0.5, 3.0);
                    let a = if s.contact == Contact::Stale { 0.5 * s.fade } else { 0.85 };
                    let tex = p.assets.icon(&ctx, d);
                    bg.image(tex.id(), egui::Rect::from_center_size(s.sp, egui::vec2(size, size)), UV, col.gamma_multiply(a));
                    if s.contact == Contact::Stale {
                        bg.circle_stroke(s.sp, size * 0.6, Stroke::new(1.0, rgba(255, 255, 255, 60)));
                    }
                }
            }
            (_, None) => {
                let a = if s.contact == Contact::Stale { 0.8 * s.fade } else { 1.0 };
                bg.image(blip.id(), egui::Rect::from_center_size(s.sp, egui::vec2(15.0, 15.0)), UV, col.gamma_multiply(a));
            }
        }
        if s.contact == Contact::Visible && d.map_or(false, |d| d.is_infantry()) && !super::as_icon(view, &p.settings, s.rpx) && trenches.iter().any(|t| t.dist(s.pos) < 1.2) {
            if let Some(tx) = p.assets.order_icons(&ctx).get("dig") {
                let at = Pos2::new(s.sp.x + s.rpx.max(9.0) + 8.0, s.sp.y - s.rpx.max(9.0));
                bg.circle_filled(at, 7.0, rgba(0, 0, 0, 150));
                bg.image(tx.id(), egui::Rect::from_center_size(at, egui::vec2(11.0, 11.0)), UV, rgba(120, 230, 120, 255));
            }
        }
        if hover == Some(k) {
            bg.circle_stroke(s.sp, s.rpx.max(11.0) + 2.0, Stroke::new(1.0, rgba(255, 255, 255, 150)));
            // Other players' units: say what it is, and how much of it is left if we can see it.
            // Transports and garrisons in sight (own ones too): how many of their slots are taken.
            let slots = d.and_then(|d| d.transport.as_ref()).filter(|_| s.contact == Contact::Visible).map(|t| {
                let used: u32 = infos.values().filter(|c| c.host == s.id && c.built.is_none()).map(|c| fr.d(c.def).cargo as u32).sum();
                tr!("hud_map.slots_taken", used, t.capacity)
            });
            if !s.mine || slots.is_some() {
                let mut text = match (d, infos.get(&s.id).filter(|_| s.contact == Contact::Visible)) {
                    (Some(d), Some(_)) if s.mine => unit_name(d).to_string(),
                    (Some(d), Some(u)) => format!("{}  {:.0} / {:.0}", unit_name(d), u.hp.max(0.0), d.hp),
                    (Some(d), None) => tr!("hud_map.not_in_sight", unit_name(d)),
                    (None, _) => tr!("hud_map.unknown_contact").to_string(),
                };
                if let Some(sl) = slots {
                    text = format!("{}  ·  {}", text, sl);
                }
                let at = Pos2::new(s.sp.x, s.sp.y + s.rpx.max(11.0) + 6.0);
                let galley = ctx.fonts_mut(|f| f.layout_no_wrap(text, FontId::proportional(13.0), Color32::WHITE));
                let r = egui::Rect::from_center_size(Pos2::new(at.x, at.y + galley.size().y * 0.5), galley.size() + egui::vec2(10.0, 4.0));
                bg.rect_filled(r, 3.0, rgba(0, 0, 0, 190));
                bg.galley(r.min + egui::vec2(5.0, 2.0), galley, Color32::WHITE);
            }
        }
        if s.contact != Contact::Visible {
            continue;
        }
        let (Some(d), Some(u)) = (d, infos.get(&s.id)) else { continue };
        if d.is_drone() {
            continue;
        }
        // Bars above the unit.
        let w = (s.rpx * 2.2).clamp(22.0, 70.0);
        let (bx, mut by) = (s.sp.x - w * 0.5, s.sp.y - s.rpx.max(9.0) - 9.0);
        let mut bar = |frac: f32, c: Color32, h: f32| {
            bg.rect_filled(rect(bx - 1.0, by - 1.0, w + 2.0, h + 2.0), 0.0, rgba(0, 0, 0, 190));
            bg.rect_filled(rect(bx, by, w * frac.clamp(0.0, 1.0), h), 0.0, c);
            by -= h + 3.0;
        };
        if let Some(c) = u.capture {
            bar(c, rgba(200, 120, 255, 255), 3.0);
        }
        let hp = (u.hp / d.hp).clamp(0.0, 1.0);
        if (hp < 0.999 && u.built.is_none()) || selected_here {
            bar(hp, if hp > 0.6 { rgba(60, 230, 80, 255) } else if hp > 0.3 { rgba(240, 205, 50, 255) } else { rgba(240, 55, 50, 255) }, 3.0);
        }
        // Reload of the main gun: the whole point of slow, heavy weapons.
        if s.mine {
            // (the slowest one: a fighter-bomber's bombs, not its guns)
            let main = (0..d.weapons.len()).max_by(|a, b| d.weapons[*a].reload.total_cmp(&d.weapons[*b].reload)).unwrap_or(0);
            if let (Some(wd), Some(ws)) = (d.weapons.get(main), u.weapons.get(main)) {
                if wd.reload >= 2.5 && (ws.cd > 0.0 || selected_here) {
                    let ready = ws.cd <= 0.0;
                    bar(1.0 - ws.cd / wd.reload, if ready { rgba(120, 220, 255, 255) } else { rgba(255, 170, 40, 255) }, 2.0);
                }
            }
        }
        if u.paused && s.mine {
            bg.text(Pos2::new(s.sp.x, s.sp.y + s.rpx.max(9.0) + 4.0), Align2::CENTER_TOP, tr!("common.paused"), FontId::proportional(11.0), rgba(255, 210, 90, 255));
        }
        let prog = u.built.or(u.upg).or_else(|| u.factory.as_ref().and_then(|f| infos.get(&f.building)).and_then(|b| b.built));
        if let Some(pr) = prog {
            bar(pr, rgba(100, 200, 255, 255), 3.0);
        }
    }
    // Control points: a flag in the holder's colour, with the capture progress under it.
    if !game.points.is_empty() {
        let tex = p.assets.order_icons(&ctx);
        for cp in &game.points {
            let Some((sp, _)) = w2s(view, cp.pos.at(map.surface(cp.pos) + 7.0)) else { continue };
            bg.circle_filled(sp, 13.0, rgba(0, 0, 0, 150));
            if let Some(tx) = tex.get("flag") {
                bg.image(tx.id(), egui::Rect::from_center_size(sp, egui::vec2(20.0, 20.0)), UV, rgb(team_rgb(cp.owner)));
            }
            if cp.progress > 0.0 {
                bg.rect_filled(rect(sp.x - 16.0, sp.y + 15.0, 32.0, 5.0), 0.0, rgba(0, 0, 0, 200));
                bg.rect_filled(rect(sp.x - 15.0, sp.y + 16.0, 30.0 * cp.progress.clamp(0.0, 1.0), 3.0), 0.0, rgb(team_rgb(cp.by)));
            }
        }
    }
    // Ctrl+Shift: how much mass lies around, summed per spot.
    if ctrl && shift && !matches!(view.mode, Mode::Place(_)) {
        // Spots lump together the further the camera is: the bucket side grows with its distance
        // (12 units close up, ~5 % of the distance when zoomed out), so the icons never pile up.
        let side = (view.cam_dist * 0.05).max(12.0);
        let mut piles: HashMap<(i32, i32), (f32, V2)> = HashMap::new();
        // Rocks count too (trees hold mostly energy).
        let rocks = features.list.iter().filter(|f| f.left > 0.0).filter_map(|f| defs.rules.features.get(f.def as usize).map(|d| (f.pos, d.mass * f.left))).filter(|r| r.1 >= 1.0);
        for (pos, mass) in wrecks.iter().map(|w| (w.1, w.2)).chain(rocks) {
            let e = piles.entry(((pos.x / side).floor() as i32, (pos.y / side).floor() as i32)).or_insert((0.0, v2(0.0, 0.0)));
            e.0 += mass;
            e.1 = e.1 + pos * mass;
        }
        // Small ones first, so the big piles are drawn on top.
        let mut piles: Vec<(f32, V2)> = piles.into_values().collect();
        piles.sort_by(|a, b| a.0.total_cmp(&b.0));
        let tex = p.assets.order_icons(&ctx);
        for (mass, at) in &piles {
            let pos = *at * (1.0 / mass.max(0.001));
            if let Some((sp, _)) = w2s(view, pos.at(map.h(pos) + 1.0)) {
                // The more mass at the spot, the bigger the icon (about 1x at 50, 1.7x at 1000, 2.4x at 10000).
                let k = (0.75 + (1.0 + mass / 150.0).ln() * 0.34).clamp(0.9, 3.0);
                let t = format!("{mass:.0}");
                let (fs, h) = (13.0 * k, 18.0 * k);
                let wd = t.len() as f32 * 7.5 * k + 24.0 * k;
                bg.rect_filled(egui::Rect::from_center_size(sp, egui::vec2(wd, h)), 4.0 * k, rgba(0, 0, 0, 170));
                if let Some(tx) = tex.get("mass") {
                    bg.image(tx.id(), egui::Rect::from_center_size(Pos2::new(sp.x - wd * 0.5 + 10.0 * k, sp.y), egui::vec2(14.0 * k, 14.0 * k)), UV, rgba(190, 215, 240, 255));
                }
                bg.text(Pos2::new(sp.x + 8.0 * k, sp.y), Align2::CENTER_CENTER, t, FontId::proportional(fs), rgba(210, 230, 250, 255));
            }
        }
    }
    // Reclaim and revive orders: what the circle being dragged (or the wreck, tree or rock under
    // the pointer) yields, or what bringing its wrecks back costs.
    if matches!(view.mode, Mode::Reclaim | Mode::Revive) && !over_hud {
        let revive = view.mode == Mode::Revive;
        let (c, r) = match view.drag_start {
            Some(a) if a.dist(ground) >= 1.5 => (a, a.dist(ground)),
            Some(a) => (a, 0.0),
            None => (ground, 0.0),
        };
        let live: Vec<&Wreck> = p.wrecks.iter().filter(|w| !w.falling && w.mass > 0.0 && (!revive || w.piece <= 0.0)).collect();
        let near = |w: &&&Wreck| if r > 0.0 { w.pos.dist(c) <= r } else { w.pos.dist(c) < if w.piece > 0.0 { (w.piece * 0.6).max(0.8) } else { 2.0 } };
        let mut picked: Vec<&Wreck> = live.iter().filter(near).copied().collect();
        if r <= 0.0 {
            // A click takes the nearest one only.
            picked.sort_by(|a, b| a.pos.dist(c).total_cmp(&b.pos.dist(c)));
            picked.truncate(1);
        }
        let mut trees: Vec<(f32, f32)> = vec![];
        if !revive {
            let worth = |f: &FeatureState| defs.rules.features.get(f.def as usize).map(|d| (d.mass * f.left, d.energy * f.left));
            if r > 0.0 {
                features.near(c, r, |_, f| trees.extend(worth(f)));
            } else if picked.is_empty() {
                trees.extend(features.nearest(c, 1.6, c).and_then(|(id, _)| features.get(id)).and_then(worth));
            }
        }
        let (mass, energy, what) = if revive {
            // A revived wreck starts as a site holding its mass; the rest is paid like building it.
            let cost = |w: &Wreck| {
                let d = fr.d(w.def);
                let left = 1.0 - (w.mass / d.cost.mass.max(1.0)).clamp(0.05, 0.95);
                (d.cost.mass * left, d.cost.energy * left)
            };
            let (m, e) = picked.iter().map(|w| cost(w)).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            let what = match picked.as_slice() {
                [w] => tr!("hud_map.revive_one", unit_name(fr.d(w.def))),
                l => tr!("hud_map.revive_many", l.len()),
            };
            (m, e, what)
        } else {
            let m = picked.iter().map(|w| w.mass).sum::<f32>() + trees.iter().map(|t| t.0).sum::<f32>();
            let e = trees.iter().map(|t| t.1).sum::<f32>();
            (m, e, tr!("hud_map.reclaim").to_string())
        };
        if r > 0.0 || !picked.is_empty() || !trees.is_empty() {
            let tex = p.assets.order_icons(&ctx);
            let font = FontId::proportional(13.0);
            let tc = if revive { rgba(255, 215, 150, 255) } else { rgba(210, 230, 250, 255) };
            let mut parts: Vec<(Option<&str>, String)> = vec![(None, what)];
            parts.push((Some("mass"), format!("{mass:.0}")));
            if energy >= 0.5 || revive {
                parts.push((Some("energy"), format!("{energy:.0}")));
            }
            let galleys: Vec<_> = parts.iter().map(|(_, t)| ctx.fonts_mut(|f| f.layout_no_wrap(t.clone(), font.clone(), tc))).collect();
            let wd: f32 = parts.iter().zip(&galleys).map(|((icon, _), g)| g.size().x + if icon.is_some() { 18.0 } else { 0.0 } + 8.0).sum::<f32>() + 4.0;
            let at = Pos2::new(mouse.x + 18.0, mouse.y + 24.0);
            bg.rect_filled(egui::Rect::from_min_size(at, egui::vec2(wd, 20.0)), 4.0, rgba(0, 0, 0, 190));
            let mut x = at.x + 6.0;
            for ((icon, _), g) in parts.iter().zip(galleys) {
                if let Some(tx) = icon.and_then(|i| tex.get(i)) {
                    bg.image(tx.id(), egui::Rect::from_center_size(Pos2::new(x + 7.0, at.y + 10.0), egui::vec2(14.0, 14.0)), UV, tc);
                    x += 18.0;
                }
                let w = g.size().x;
                bg.galley(Pos2::new(x, at.y + 10.0 - g.size().y * 0.5), g, tc);
                x += w + 8.0;
            }
        }
    }
    if let Some(b) = view.box_start {
        let b = Pos2::new(b.x, b.y);
        if b.distance(mouse) >= 6.0 {
            let r = egui::Rect::from_two_pos(b, mouse);
            bg.rect_filled(r, 0.0, rgba(80, 255, 110, 30));
            bg.rect_stroke(r, 0.0, Stroke::new(1.5, rgba(100, 255, 130, 230)), StrokeKind::Inside);
        }
    }

    // ---------------------------------------------------------------- HUD panels
    let hud = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("hud")));
    let font = |s: f32| FontId::proportional(s);
    let text = |x: f32, y: f32, t: &str, size: f32, c: Color32| hud.text(Pos2::new(x, y), Align2::LEFT_TOP, t, font(size), c);
    let text_c = |x: f32, y: f32, t: &str, size: f32, c: Color32| hud.text(Pos2::new(x, y), Align2::CENTER_CENTER, t, font(size), c);
    let panel_bg = rgba(18, 21, 27, 235);
    let line_c = rgba(90, 100, 115, 255);
    let button = |r: egui::Rect, active: bool| -> bool {
        let hov = r.contains(mouse);
        hud.rect_filled(r, 3.0, if active { rgba(60, 105, 75, 250) } else if hov { rgba(64, 76, 94, 250) } else { rgba(34, 40, 50, 250) });
        hud.rect_stroke(r, 3.0, Stroke::new(1.0, if hov { Color32::WHITE } else { line_c }), StrokeKind::Inside);
        hov
    };
    let (_, my_rgb) = super::owner_color(defs, game, me);
    let my_col = rgb(my_rgb);

    // Resource symbols: the same four icons wherever the HUD talks about mass, energy, time or
    // build power. `stat` draws icon + text and returns where the next item can start.
    let res_tex = p.assets.order_icons(&ctx);
    let stat_col = |kind: &str| match kind {
        "mass" => rgba(190, 215, 240, 255),
        "energy" => rgba(255, 215, 65, 255),
        "power" => rgba(120, 230, 140, 255),
        _ => rgba(205, 205, 205, 255),
    };
    let stat = |pt: &egui::Painter, x: f32, y: f32, size: f32, kind: &str, t: &str, col: Color32| -> f32 {
        if let Some(tx) = res_tex.get(kind) {
            pt.image(tx.id(), rect(x, y - 1.0, size + 4.0, size + 4.0), UV, stat_col(kind));
        }
        pt.text(Pos2::new(x + size + 6.0, y), Align2::LEFT_TOP, t, font(size), col).max.x + 10.0
    };

    // --- economy bar
    hud.rect_filled(rect(0.0, 0.0, sw, TOP), 0.0, panel_bg);
    // Mass overflow (FAF style): storage full while income exceeds spending, so mass is wasted.
    // The mass bar blinks; a warning sounds when it begins (at most every 15 s).
    let overflow = !observer && player.alive && player.mass >= player.max_mass.max(1.0) - 0.5 && player.income_m > player.spend_m + 0.01;
    if overflow && !view.mass_overflow.0 && game.tick > 50 && now - view.mass_overflow.1 > 15.0 {
        p.ui_sounds.0.push(("mass_overflow", 0.6));
        view.mass_overflow.1 = now;
    }
    view.mass_overflow.0 = overflow;
    let blink = overflow && (now * 3.0).fract() < 0.5;
    // Economy numbers drawn thick: twice, a pixel apart, over a dark shadow.
    let bold = |x: f32, y: f32, align: Align2, t: &str, size: f32, c: Color32| {
        hud.text(Pos2::new(x + 1.0, y + 1.0), align, t, font(size), rgba(0, 0, 0, 200));
        hud.text(Pos2::new(x, y), align, t, font(size), c);
        hud.text(Pos2::new(x + 0.8, y), align, t, font(size), c);
    };
    let res = |x: f32, name: &str, cur: f32, max: f32, inc: f32, exp: f32, col: Color32, blink: bool| {
        if let Some(tx) = res_tex.get(name) {
            hud.image(tx.id(), rect(x + 30.0, 3.0, 24.0, 24.0), UV, if blink { Color32::WHITE } else { col });
        }
        let bx = x + 62.0;
        let bar = rect(bx, 7.0, 150.0, 16.0);
        hud.rect_filled(bar, 2.0, rgba(0, 0, 0, 220));
        let fill = if blink { rgba(255, 255, 255, 235) } else { col.gamma_multiply(0.7) };
        hud.rect_filled(rect(bx, 7.0, 150.0 * (cur / max.max(1.0)).clamp(0.0, 1.0), 16.0), 2.0, fill);
        if blink {
            hud.rect_stroke(bar.expand(1.5), 3.0, Stroke::new(1.5, rgba(255, 255, 255, 255)), StrokeKind::Outside);
        }
        let store = format!("{:.0} / {:.0}", cur, max);
        if blink {
            hud.text(Pos2::new(bx + 75.0, 15.0), Align2::CENTER_CENTER, &store, font(12.5), rgba(20, 30, 45, 255));
            hud.text(Pos2::new(bx + 75.8, 15.0), Align2::CENTER_CENTER, &store, font(12.5), rgba(20, 30, 45, 255));
        } else {
            bold(bx + 75.0, 15.0, Align2::CENTER_CENTER, &store, 12.5, Color32::WHITE);
        }
        bold(bx + 158.0, 6.0, Align2::LEFT_TOP, &format!("+{:.1}", inc), 15.0, rgba(110, 255, 130, 255));
        bold(bx + 220.0, 6.0, Align2::LEFT_TOP, &format!("-{:.1}", exp), 15.0, if exp > inc + 0.01 { rgba(255, 105, 90, 255) } else { rgba(215, 215, 215, 255) });
    };
    if observer {
        text(12.0, 7.0, tr!("hud_top_bar.observing"), 14.0, rgba(205, 205, 205, 255));
    } else {
        res(12.0, "mass", player.mass, player.max_mass, player.income_m, player.spend_m, rgba(190, 215, 240, 255), blink);
        res(360.0, "energy", player.energy, player.max_energy, player.income_e, player.spend_e, rgba(255, 215, 65, 255), false);
    }
    if player.power_out {
        text(700.0, 7.0, tr!("hud_top_bar.power_stall"), 14.0, rgba(255, 80, 80, 255));
    }
    let secs = game.tick / 10;
    let clock = hud.text(Pos2::new(sw - 10.0, 7.0), Align2::RIGHT_TOP, tr!("hud_top_bar.clock", secs / 60, secs % 60), font(14.0), rgba(205, 205, 205, 255));
    // The weather, unless it is the first (clear) one: it shortens sight, so players should know.
    if game.weather > 0 {
        let wx = defs.rules.weather_of(game.weather);
        hud.text(Pos2::new(clock.min.x - 110.0, 7.0), Align2::RIGHT_TOP, crate::i18n::weather_name(wx), font(14.0), rgba(170, 200, 235, 255));
    }
    {
        let on = view.paused.is_some();
        // Caps in the bold face, on the same cut-corner plate as the menu buttons (`theme::menu_button`).
        let word = (if on { tr!("common.resume") } else { tr!("common.pause") }).to_uppercase();
        let wf = crate::theme::bold_font(&ctx, 14.0);
        // Wide enough for the word in any language (Ukrainian "Продовжити" overflowed a fixed 86).
        let tw = hud.fonts_mut(|f| f.layout_no_wrap(word.clone(), wf.clone(), Color32::WHITE).size().x);
        let bw = (tw + 46.0).max(100.0);
        let r = rect(clock.min.x - 14.0 - bw, 4.0, bw, TOP - 8.0);
        let hov = r.contains(mouse) && !view.menu_open && !view.settings_open;
        let (fill, line, col) = if on {
            (rgba(64, 54, 30, 235), crate::theme::ACCENT, Color32::WHITE)
        } else if hov {
            (rgba(38, 52, 64, 235), crate::theme::LINE_HI, Color32::WHITE)
        } else {
            (rgba(20, 27, 34, 225), crate::theme::LINE, crate::theme::TEXT)
        };
        crate::theme::plate(&hud, r, 7.0, fill, line);
        if hov || on {
            // The amber bar on the left edge, as on hovered menu buttons.
            hud.rect_filled(egui::Rect::from_min_max(Pos2::new(r.min.x + 1.0, r.min.y + 7.0), Pos2::new(r.min.x + 4.0, r.max.y - 1.0)), 0.0, crate::theme::ACCENT);
        }
        // Pause bars or a play triangle, then the word.
        let (ix, iy) = (r.min.x + 17.0, r.center().y);
        if on {
            hud.add(egui::Shape::convex_polygon(vec![Pos2::new(ix - 4.0, iy - 6.0), Pos2::new(ix + 6.0, iy), Pos2::new(ix - 4.0, iy + 6.0)], col, Stroke::NONE));
        } else {
            hud.rect_filled(rect(ix - 5.0, iy - 6.0, 3.5, 12.0), 0.0, col);
            hud.rect_filled(rect(ix + 1.5, iy - 6.0, 3.5, 12.0), 0.0, col);
        }
        hud.text(Pos2::new(ix + 12.0, iy), Align2::LEFT_CENTER, word, wf, col);
        if hov && lmb_down {
            view.pause_toggle = true;
        }
    }
    if game.mode == MODE_POINTS {
        // One bar per team (ours first): the points it has left, how many control points it
        // holds and how fast it is losing points to a team that holds more.
        let mut teams: Vec<u8> = game.players.iter().map(|pl| pl.team).filter(|&t| t < 14).collect();
        teams.sort_by_key(|&t| (t != team, t));
        teams.dedup();
        let alive = |t: u8| game.players.iter().any(|pl| pl.team == t && pl.alive);
        let held = |t: u8| game.points.iter().filter(|cp| cp.owner == t).count() as f32;
        let n = teams.len().max(1) as f32;
        let gap = 8.0;
        let w = ((sw * 0.56 - gap * (n - 1.0)) / n).clamp(60.0, 230.0);
        let x0 = sw * 0.5 - (w * n + gap * (n - 1.0)) * 0.5;
        let start = game.cp_start.max(1.0);
        for (k, &t) in teams.iter().enumerate() {
            let x = x0 + k as f32 * (w + gap);
            let y = TOP + 8.0;
            let live = alive(t);
            let col = if live { rgb(team_rgb(t)) } else { rgba(120, 120, 120, 255) };
            let score = game.scores.get(t as usize).copied().unwrap_or(0.0);
            let score = if live { score } else { score.min(0.0) };
            let r = rect(x, y, w, 18.0);
            hud.rect_filled(r.expand(2.0), 2.0, rgba(0, 0, 0, 215));
            hud.rect_filled(rect(x, y, w * (score / start).clamp(0.0, 1.0), 18.0), 1.0, col.gamma_multiply(0.75));
            hud.rect_stroke(r.expand(2.0), 2.0, Stroke::new(if t == team { 2.0 } else { 1.0 }, if t == team { Color32::WHITE } else { line_c }), StrokeKind::Outside);
            let label = if w >= 120.0 { format!("{} {}:  {:.0}", if t == team { tr!("hud_top_bar.your_team") } else { tr!("hud_top_bar.team") }, t + 1, score.ceil()) } else { format!("{:.0}", score.ceil()) };
            hud.text(Pos2::new(x + w * 0.5 + 1.0, y + 10.0), Align2::CENTER_CENTER, &label, font(13.0), rgba(0, 0, 0, 255));
            hud.text(Pos2::new(x + w * 0.5, y + 9.0), Align2::CENTER_CENTER, &label, font(13.0), Color32::WHITE);
            if !live {
                hud.text(Pos2::new(x + w * 0.5, y + 30.0), Align2::CENTER_CENTER, tr!("hud_top_bar.team_defeated"), font(12.0), rgba(150, 150, 150, 255));
                continue;
            }
            let lead = teams.iter().filter(|&&o| o != t && alive(o)).map(|&o| held(o)).fold(0.0, f32::max);
            let loss = (lead - held(t)).max(0.0) * defs.rules.cp_bleed.max(0.0);
            let (line, c) = if loss > 0.0 {
                (tr!("hud_top_bar.holds_bleed", held(t), game.points.len(), loss), rgba(255, 105, 90, 255))
            } else {
                (tr!("hud_top_bar.holds", held(t), game.points.len()), rgba(215, 215, 215, 255))
            };
            let line = if w >= 120.0 { line } else if loss > 0.0 { tr!("hud_top_bar.points_short_bleed", held(t), loss) } else { format!("{:.0}", held(t)) };
            hud.text(Pos2::new(x + w * 0.5 + 1.0, y + 31.0), Align2::CENTER_CENTER, &line, font(12.0), rgba(0, 0, 0, 255));
            hud.text(Pos2::new(x + w * 0.5, y + 30.0), Align2::CENTER_CENTER, &line, font(12.0), c);
        }
    }
    // Player list: one row per player on a dark translucent panel. Columns: colour, name, team,
    // points left (control points mode), and the mass and energy income when the lobby made it
    // public (`Game.eco_public`) or for observers.
    {
        let show_eco = observer || game.eco_public;
        let row_h = 18.0;
        let pad = 7.0;
        let fnt = font(13.0);
        let width = |t: &str| hud.layout_no_wrap(t.to_string(), fnt.clone(), Color32::WHITE).size().x;
        // A last stand side with few units left shows the time until its defeat beside its name.
        let doom_secs = |pl: &crate::sim::Player| (pl.doom as f32 * DT).ceil() as u32;
        let names: Vec<String> = game
            .players
            .iter()
            .map(|pl| {
                if !pl.alive {
                    format!("{}{}", pl.name, tr!("hud_top_bar.player_defeated"))
                } else if pl.doom > 0 {
                    format!("{}{}", pl.name, tr!("hud_top_bar.last_stand_short", doom_secs(pl) / 60, doom_secs(pl) % 60))
                } else {
                    pl.name.clone()
                }
            })
            .collect();
        let name_w = names.iter().map(|n| width(n)).fold(60.0, f32::max);
        let team_w = 28.0;
        let pts_w = if game.mode == MODE_POINTS { 50.0 } else { 0.0 };
        let eco_w = if show_eco { 62.0 } else { 0.0 };
        let w = pad + 10.0 + 6.0 + name_w + 10.0 + team_w + pts_w + eco_w * 2.0 + pad;
        let x0 = sw - 8.0 - w;
        let y0 = TOP + 4.0;
        let h = pad * 2.0 - 4.0 + row_h * game.players.len() as f32;
        if !game.players.is_empty() {
            hud.rect_filled(rect(x0, y0, w, h), 4.0, rgba(0, 0, 0, 150));
        }
        for (k, pl) in game.players.iter().enumerate() {
            let c = rgb(defs.rules.player_colors[pl.color as usize % defs.rules.player_colors.len()]);
            let dim = rgba(130, 130, 130, 255);
            let y = y0 + pad - 2.0 + k as f32 * row_h;
            let cy = y + row_h * 0.5;
            if pl.team == team && !observer {
                hud.rect_filled(rect(x0 + 2.0, y, w - 4.0, row_h), 2.0, rgba(255, 255, 255, 18));
            }
            let mut x = x0 + pad;
            hud.rect_filled(rect(x, cy - 5.0, 10.0, 10.0), 2.0, if pl.alive { c } else { dim });
            x += 16.0;
            hud.text(Pos2::new(x, cy), Align2::LEFT_CENTER, &names[k], fnt.clone(), if !pl.alive { dim } else if pl.doom > 0 { rgba(255, 105, 90, 255) } else { Color32::WHITE });
            x += name_w + 10.0;
            hud.text(Pos2::new(x, cy), Align2::LEFT_CENTER, format!("T{}", pl.team + 1), font(12.0), if pl.alive { rgba(190, 190, 190, 255) } else { dim });
            x += team_w;
            if game.mode == MODE_POINTS {
                let sc = game.scores.get(pl.team as usize).copied().unwrap_or(0.0);
                hud.text(Pos2::new(x + pts_w - 6.0, cy), Align2::RIGHT_CENTER, format!("{:.0}", sc.ceil()), font(12.0), if pl.alive { rgba(215, 215, 215, 255) } else { dim });
                x += pts_w;
            }
            if show_eco {
                for (name, inc, col) in [("mass", pl.income_m, rgba(190, 215, 240, 255)), ("energy", pl.income_e, rgba(255, 215, 65, 255))] {
                    if let Some(tx) = res_tex.get(name) {
                        hud.image(tx.id(), rect(x, cy - 7.0, 14.0, 14.0), UV, if pl.alive { col } else { dim });
                    }
                    hud.text(Pos2::new(x + eco_w - 4.0, cy), Align2::RIGHT_CENTER, format!("+{:.1}", if pl.alive { inc } else { 0.0 }), font(12.0), if pl.alive { rgba(110, 255, 130, 255) } else { dim });
                    x += eco_w;
                }
            }
        }
    }

    // The player's own last stand countdown: big, top middle.
    if !observer {
        if let Some(pl) = game.players.get(view.me as usize).filter(|pl| pl.alive && (pl.doom > 0 || pl.exposed)) {
            let mut y = TOP + 46.0;
            if pl.doom > 0 {
                let secs = (pl.doom as f32 * DT).ceil() as u32;
                let line = tr!("hud_top_bar.last_stand_big", secs / 60, secs % 60);
                let pulse = if secs <= 20 && (secs % 2 == 0) { rgba(255, 190, 60, 255) } else { rgba(255, 80, 70, 255) };
                hud.text(Pos2::new(sw * 0.5 + 2.0, y + 2.0), Align2::CENTER_CENTER, &line, font(34.0), rgba(0, 0, 0, 230));
                hud.text(Pos2::new(sw * 0.5, y), Align2::CENTER_CENTER, &line, font(34.0), pulse);
                y += 30.0;
                let hint = tr!("hud_top_bar.last_stand_hint", defs.factions[pl.faction as usize].last_stand_units);
                hud.text(Pos2::new(sw * 0.5 + 1.0, y + 1.0), Align2::CENTER_CENTER, &hint, font(15.0), rgba(0, 0, 0, 230));
                hud.text(Pos2::new(sw * 0.5, y), Align2::CENTER_CENTER, &hint, font(15.0), rgba(235, 235, 235, 255));
                y += 22.0;
            }
            if pl.exposed {
                let hint = tr!("hud_top_bar.exposed_hint");
                hud.text(Pos2::new(sw * 0.5 + 1.0, y + 1.0), Align2::CENTER_CENTER, &hint, font(15.0), rgba(0, 0, 0, 230));
                hud.text(Pos2::new(sw * 0.5, y), Align2::CENTER_CENTER, &hint, font(15.0), rgba(255, 190, 120, 255));
            }
        }
    }

    // --- minimap
    let mini = p.assets.minimap.get_or_insert_with(|| ctx.load_texture("minimap", egui::ColorImage::from_rgba_unmultiplied([map.nx, map.ny], &minimap_pixels(map)), egui::TextureOptions::LINEAR)).clone();
    hud.rect_filled(mm.expand(2.0), 0.0, rgba(0, 0, 0, 240));
    // A map that is not square fills the minimap along its longer side and is centred along the other.
    let ma = egui::Rect::from_center_size(mm.center(), egui::vec2(MM * map.world_x() / world, MM * map.world_z() / world));
    hud.image(mini.id(), ma, UV, Color32::WHITE);
    // Fog of war on the minimap: a coarse vertex-coloured grid. (A texture that was re-uploaded
    // every few ticks made the whole minimap flicker.)
    if !reveal {
        const G: usize = 48;
        let (n, ny) = map.dims();
        let mut mesh = egui::Mesh::default();
        for gy in 0..=G {
            for gx in 0..=G {
                let (cx, cy) = ((gx * (n - 1) / G).min(n - 1), (gy * (ny - 1) / G).min(ny - 1));
                let a = p.fog.alpha[cy * n + cx];
                mesh.colored_vertex(Pos2::new(ma.min.x + gx as f32 / G as f32 * ma.width(), ma.min.y + gy as f32 / G as f32 * ma.height()), rgba(0, 0, 0, a));
            }
        }
        for gy in 0..G {
            for gx in 0..G {
                let i = (gy * (G + 1) + gx) as u32;
                let w = G as u32 + 1;
                mesh.add_triangle(i, i + 1, i + w);
                mesh.add_triangle(i + 1, i + w + 1, i + w);
            }
        }
        hud.add(egui::Shape::mesh(mesh));
    }
    let to_mm = |pt: V2| Pos2::new(ma.min.x + pt.x / world * MM, ma.min.y + pt.y / world * MM);
    for s in &seen {
        let (_, c) = super::owner_color(defs, game, s.owner);
        let c = if s.contact == Contact::Visible { rgb(c) } else { rgb(c).gamma_multiply(0.6 * s.fade.max(0.3)) };
        let d = s.def.map(|d| defs.get(d));
        let sz = if d.map_or(false, |d| d.icon.shape == "commander") { 5.0 } else if d.map_or(false, |d| d.is_structure()) { 3.0 } else { 2.0 };
        hud.rect_filled(egui::Rect::from_center_size(to_mm(s.pos), egui::vec2(sz, sz)), 0.0, c);
    }
    for cp in &game.points {
        let at = to_mm(cp.pos);
        hud.circle_filled(at, 4.5, rgba(0, 0, 0, 220));
        hud.circle_filled(at, 3.2, rgb(team_rgb(cp.owner)));
    }
    for m in &p.marks.shown {
        let c = rgb(super::owner_color(defs, game, m.owner).1).gamma_multiply(m.alpha(now));
        match &m.mark {
            Mark::Line(pts) => {
                hud.add(egui::Shape::line(pts.iter().map(|pt| to_mm(*pt)).collect(), Stroke::new(1.5, c)));
            }
            Mark::Ping(pt) => {
                let t = ((now - m.born) as f32 * 0.8).fract();
                hud.circle_stroke(to_mm(*pt), 3.0 + 9.0 * t, Stroke::new(1.5, c.gamma_multiply(1.0 - t)));
                hud.circle_filled(to_mm(*pt), 2.5, c);
            }
        }
    }
    let corners = [Pos2::new(0.0, TOP), Pos2::new(sw, TOP), Pos2::new(sw, sh), Pos2::new(0.0, sh)].map(|c| {
        let q = to_mm(ray_ground(view, c));
        Pos2::new(q.x.clamp(mm.min.x, mm.max.x), q.y.clamp(mm.min.y, mm.max.y))
    });
    for k in 0..4 {
        hud.line_segment([corners[k], corners[(k + 1) % 4]], Stroke::new(1.0, Color32::WHITE));
    }
    if mm.contains(mouse) && !view.menu_open {
        let wp = map.clamp(v2((mouse.x - ma.min.x) / MM * world, (mouse.y - ma.min.y) / MM * world));
        if p.mouse.pressed(MouseButton::Left) && view.box_start.is_none() && view.pathing.is_none() && view.drag_start.is_none() {
            view.cam_target = wp;
        }
        if rmb_down && !view.sel.is_empty() {
            fr.order_move(view, &[wp], if alt { MoveKind::AttackMove } else { MoveKind::Move }, shift, out);
        } else if rmb_down && can_mark && view.pathing.is_none() && p.marks.double_click(wp, world / MM * 6.0, now) {
            p.ui_sounds.0.push(("ping", 0.8));
            p.marks.make(me, Mark::Ping(map.clamp(wp)), now);
        }
    }

    // --- selection panel
    let units = fr.selected(view);
    let mut tip: Option<(DefId, f32)> = None;
    let mut new_sel: Option<Vec<u32>> = None;
    let mut new_mode: Option<Mode> = None;
    if !idle.is_empty() {
        let hov = button(idle_r, false);
        if let Some(u) = infos.get(&idle[0].0) {
            hud.image(p.assets.icon(&ctx, fr.d(u.def)).id(), egui::Rect::from_center_size(idle_r.center() - egui::vec2(0.0, 5.0), egui::vec2(30.0, 30.0)), UV, my_col);
        }
        hud.text(Pos2::new(idle_r.max.x - 4.0, idle_r.max.y - 2.0), Align2::RIGHT_BOTTOM, idle.len().to_string(), font(15.0), rgba(255, 230, 90, 255));
        if hov {
            hud.text(Pos2::new(idle_r.min.x - 6.0, idle_r.center().y), Align2::RIGHT_CENTER, tr!("hud_unit_info.idle_engineers_hint"), font(12.0), Color32::WHITE);
            if lmb_down {
                if now - view.idle_click < 0.4 {
                    new_sel = Some(idle.iter().map(|x| x.0).collect());
                    view.idle_click = -10.0;
                } else {
                    view.idle_cycle = (view.idle_cycle + 1) % idle.len();
                    new_sel = Some(vec![idle[view.idle_cycle].0]);
                    view.idle_click = now;
                }
            } else if rmb_down {
                view.idle_cycle = (view.idle_cycle + 1) % idle.len();
                new_sel = Some(vec![idle[view.idle_cycle].0]);
                view.cam_target = idle[view.idle_cycle].1;
            }
        }
    }
    if fac_total > 0 {
        // Which type the main button shows and picks from (DefId::MAX = every type).
        let hov = button(fac_r, false);
        let cur = idle_fac[view.fac_cycle % idle_fac.len()].0;
        {
            let d = defs.get(cur);
            hud.image(p.assets.icon(&ctx, d).id(), egui::Rect::from_center_size(fac_r.center() - egui::vec2(0.0, 5.0), egui::vec2(30.0, 30.0)), UV, my_col);
        }
        hud.text(Pos2::new(fac_r.max.x - 4.0, fac_r.max.y - 2.0), Align2::RIGHT_BOTTOM, fac_total.to_string(), font(15.0), rgba(255, 230, 90, 255));
        let arrow_hov = button(fac_arrow, view.fac_open);
        hud.text(fac_arrow.center(), Align2::CENTER_CENTER, if view.fac_open { "\u{25B2}" } else { "\u{25BC}" }, font(10.0), Color32::WHITE);
        let pick = |kind: DefId, new_sel: &mut Option<Vec<u32>>, view: &mut ViewState| {
            let all: Vec<(u32, V2)> = idle_fac.iter().filter(|x| kind == DefId::MAX || x.0 == kind).flat_map(|x| x.1.iter().copied()).collect();
            if all.is_empty() {
                return;
            }
            if now - view.fac_click.0 < 0.4 && view.fac_click.1 == kind {
                *new_sel = Some(all.iter().map(|x| x.0).collect());
                view.fac_click = (-10.0, DefId::MAX - 1);
            } else {
                view.fac_cycle += 1;
                let one = all[view.fac_cycle % all.len()];
                *new_sel = Some(vec![one.0]);
                view.cam_target = one.1;
                view.fac_click = (now, kind);
            }
        };
        if hov {
            hud.text(Pos2::new(fac_r.min.x - 6.0, fac_r.center().y), Align2::RIGHT_CENTER, tr!("hud_unit_info.idle_factories_hint"), font(12.0), Color32::WHITE);
            if lmb_down {
                pick(DefId::MAX, &mut new_sel, view);
            }
        }
        if arrow_hov && lmb_down {
            view.fac_open = !view.fac_open;
        }
        if view.fac_open {
            for (i, (kind, list)) in idle_fac.iter().enumerate() {
                let r = fac_type_r(i);
                let h = button(r, false);
                {
                    let d = defs.get(*kind);
                    hud.image(p.assets.icon(&ctx, d).id(), egui::Rect::from_center_size(r.center() - egui::vec2(0.0, 5.0), egui::vec2(30.0, 30.0)), UV, my_col);
                }
                hud.text(Pos2::new(r.max.x - 4.0, r.max.y - 2.0), Align2::RIGHT_BOTTOM, list.len().to_string(), font(15.0), rgba(255, 230, 90, 255));
                if h {
                    hud.text(Pos2::new(r.min.x - 6.0, r.center().y), Align2::RIGHT_CENTER, unit_name(defs.get(*kind)), font(12.0), Color32::WHITE);
                    if lmb_down {
                        pick(*kind, &mut new_sel, view);
                    }
                }
            }
        }
    }
    if !lmb_held {
        if let (Some((fid, from_run)), true) = (view.queue_drag.take(), lmb_up) {
            // Dropped: move that run of the queue to the gap under the mouse.
            if let Some(f) = infos.get(&fid).and_then(|u| u.factory.as_ref()) {
                let runs = queue_runs(&f.queue);
                if from_run < runs.len() {
                    let gap = (((mouse.x - panel.min.x - 4.0) / QUEUE_W).round().max(0.0) as usize).min(runs.len());
                    if gap != from_run && gap != from_run + 1 {
                        let from: usize = runs[..from_run].iter().map(|r| r.1).sum();
                        let to: usize = runs[..gap].iter().enumerate().filter(|(k, _)| *k != from_run).map(|(_, r)| r.1).sum();
                        out.push(Command::QueueMove { factory: fid, from: from as u16, len: runs[from_run].1 as u16, to: to as u16 });
                    }
                }
            }
        }
    }
    if !units.is_empty() {
        hud.rect_filled(panel, 4.0, panel_bg);
        hud.rect_stroke(panel, 4.0, Stroke::new(1.0, line_c), StrokeKind::Inside);
        let lead = units.iter().find(|u| !fr.d(u.def).builds.is_empty()).copied().unwrap_or(units[0]);
        let ld = fr.d(lead.def);
        let ix = panel.min.x + 10.0;
        let py = panel.min.y;
        if units.len() == 1 {
            let u = lead;
            let r = rect(ix, py + 8.0, 52.0, 52.0);
            hud.rect_filled(r, 3.0, rgba(8, 10, 13, 255));
            let pic_col = Color32::WHITE;
            match p.assets.portrait(&ctx, ld) {
                Some(t) => {
                    hud.image(t.id(), r, UV, pic_col);
                    let ic = p.assets.icon(&ctx, ld);
                    hud.image(ic.id(), rect(r.max.x - 18.0, r.max.y - 18.0, 20.0, 20.0), UV, my_col);
                }
                None => {
                    let ic = p.assets.icon(&ctx, ld);
                    hud.image(ic.id(), r.shrink(6.0), UV, my_col);
                }
            };
            text(ix + 60.0, py + 6.0, unit_name(ld), 17.0, Color32::WHITE);
            text(ix + 60.0, py + 27.0, &tr!("hud_unit_info.tier", ld.tier.max(1)), 12.0, rgba(170, 180, 195, 255));
            // Health bar with numbers.
            let hb = rect(ix + 60.0, py + 44.0, 220.0, 14.0);
            let hp = (u.hp / ld.hp).clamp(0.0, 1.0);
            hud.rect_filled(hb, 2.0, rgba(0, 0, 0, 230));
            hud.rect_filled(rect(hb.min.x, hb.min.y, hb.width() * hp, hb.height()), 2.0, if hp > 0.6 { rgba(50, 190, 70, 255) } else if hp > 0.3 { rgba(215, 180, 40, 255) } else { rgba(215, 50, 45, 255) });
            text_c(hb.center().x, hb.center().y, &format!("{:.0} / {:.0}", u.hp.max(0.0), ld.hp), 11.0, Color32::WHITE);
            // Under fire: repairs are blocked for a while after every hit. An orange disc beside the
            // bar runs out with the lockout; the text goes under the bar.
            let mut y = py + 66.0;
            if let (Some(secs), true) = (u.hurt, u.hp < ld.hp) {
                let warn = rgba(255, 150, 40, 255);
                let total = fr.defs.rules.repair_lockout.max(0.1);
                let left = (secs / total).clamp(0.0, 1.0);
                let c = Pos2::new(hb.max.x + 12.0, hb.center().y);
                let rad = 7.0;
                hud.circle_stroke(c, rad + 1.0, Stroke::new(1.0, warn));
                let n = ((left * 40.0).ceil() as usize).max(1);
                let mut pts = vec![c];
                for k in 0..=n {
                    let a = -std::f32::consts::FRAC_PI_2 + left * std::f32::consts::TAU * (k as f32 / n as f32);
                    pts.push(Pos2::new(c.x + a.cos() * rad, c.y + a.sin() * rad));
                }
                hud.add(egui::Shape::Path(egui::epaint::PathShape { points: pts, closed: true, fill: warn, stroke: egui::epaint::PathStroke::NONE }));
                text(ix, y - 3.0, &tr!("hud_unit_info.under_fire", secs.ceil()), 11.5, warn);
                y += 14.0;
            }
            // One reload bar per weapon.
            for (wd, ws) in ld.weapons.iter().zip(u.weapons.iter()) {
                let rb = rect(ix, y, 280.0, 13.0);
                let frac = (1.0 - ws.cd / wd.reload.max(0.01)).clamp(0.0, 1.0);
                hud.rect_filled(rb, 2.0, rgba(0, 0, 0, 230));
                hud.rect_filled(rect(rb.min.x, rb.min.y, rb.width() * frac, rb.height()), 2.0, if frac >= 1.0 { rgba(55, 130, 175, 255) } else { rgba(190, 120, 30, 255) });
                let left = ws.ammo_left(wd);
                let state = if left == Some(0) { if wd.rearm > 0.0 { tr!("hud_unit_info.rearming", (1.0 - ws.rearm) * wd.rearm) } else { tr!("hud_unit_info.no_ammo").into() } } else if ws.cd > 0.0 { tr!("hud_unit_info.reload_left", ws.cd) } else if ws.target != 0 && ws.aim < wd.aim_time { tr!("hud_unit_info.aiming").into() } else { tr!("hud_unit_info.ready").into() };
                let rounds = left.map_or(String::new(), |l| tr!("hud_unit_info.rounds_left", l, wd.ammo));
                text(rb.min.x + 4.0, rb.min.y, &tr!("hud_unit_info.weapon_line", weapon_name(wd), wd.damage * wd.salvo as f32, wd.range, rounds), 10.5, Color32::WHITE);
                hud.text(Pos2::new(rb.max.x - 4.0, rb.min.y), Align2::RIGHT_TOP, state, font(10.5), Color32::WHITE);
                y += 16.0;
            }
            if let (Some(left), Some(era)) = (u.reactive, ld.reactive) {
                text(ix, y, &tr!("hud_unit_info.reactive_charges", left, era.charges, era.block * 100.0), 10.5, if left > 0 { Color32::WHITE } else { rgba(255, 170, 40, 255) });
                y += 16.0;
            }
            let mut eco = ld.eco.clone();
            let ladder = &fr.defs.rules.pump_ladder;
            let mut level_text = None;
            if eco.ladder && !ladder.is_empty() {
                // A ladder pump gives what its level gives (the player's pumps share a level).
                let pl = fr.game.players.get(u.owner as usize);
                let (lv, extra) = pl.map_or((0, 0), |p| (p.pump_level as usize, p.pump_extra));
                let step = |l: usize| if l == 0 { (0.0, 0.0) } else { (ladder[l - 1][0], ladder[l - 1][1]) };
                let (m, k) = step(lv.min(ladder.len()));
                (eco.mass, eco.upkeep) = (m, k);
                level_text = Some(tr!("hud_unit_info.pump_level", lv, ladder.len(), if extra > 0 { "+" } else { "" }));
            }
            let e = &eco;
            if let Some(t) = level_text {
                text(ix, y, &t, 12.0, rgba(180, 225, 255, 255));
                y += 17.0;
            }
            if e.mass > 0.0 || e.energy > 0.0 || e.upkeep > 0.0 || ld.build_rate() > 0.0 {
                let c = rgba(180, 225, 255, 255);
                let mut x = ix;
                if e.mass > 0.0 {
                    x = stat(&hud, x, y, 12.0, "mass", &format!("+{:.0}", e.mass), c);
                }
                if e.energy > 0.0 {
                    x = stat(&hud, x, y, 12.0, "energy", &format!("+{:.0}", e.energy), c);
                }
                if e.upkeep > 0.0 {
                    x = stat(&hud, x, y, 12.0, "energy", &tr!("hud_unit_info.upkeep", e.upkeep), rgba(255, 190, 150, 255));
                }
                if ld.build_rate() > 0.0 {
                    stat(&hud, x, y, 12.0, "power", &format!("{:.0}", ld.build_rate()), c);
                }
                y += 17.0;
            }
            if let Some(tr) = &ld.transport {
                let aboard: Vec<&Info> = infos.values().filter(|c| c.host == u.id).collect();
                let used: u32 = aboard.iter().map(|c| fr.d(c.def).cargo as u32).sum();
                let label = if ld.is_garrison() { tr!("hud_unit_info.infantry_inside") } else { tr!("hud_unit_info.cargo") };
                text(ix, y, &tr!("hud_unit_info.cargo_count", label, used, tr.capacity), 12.0, rgba(180, 225, 255, 255));
                y += 17.0;
            }
            if let Some(pr) = u.upg {
                text(ix, y, &tr!("hud_unit_info.upgrading_progress", pr * 100.0), 12.0, rgba(130, 225, 255, 255));
            } else if let Some((c, f)) = u.factory.as_ref().and_then(|f| Some((infos.get(&f.carrier)?, f))) {
                let aboard = infos.values().filter(|r| r.host == c.id).count();
                text(ix, y, &tr!("hud_unit_info.filling", unit_name(fr.d(c.def)), aboard, aboard + f.cargo.len()), 12.0, rgba(130, 225, 255, 255));
            } else if let Some(b) = u.factory.as_ref().and_then(|f| infos.get(&f.building)) {
                text(ix, y, &tr!("hud_unit_info.building_progress", unit_name(fr.d(b.def)), b.built.unwrap_or(1.0) * 100.0), 12.0, rgba(130, 225, 255, 255));
            }
        } else {
            // Selection by type: one icon per unit type with a count, like SupCom.
            let mut counts: Vec<(DefId, usize, f32)> = vec![];
            for u in &units {
                let frac = u.hp / fr.d(u.def).hp;
                match counts.iter_mut().find(|c| c.0 == u.def) {
                    Some(c) => {
                        c.1 += 1;
                        c.2 += frac;
                    }
                    None => counts.push((u.def, 1, frac)),
                }
            }
            counts.sort_by_key(|c| c.0);
            for (k, (d, n, hp_sum)) in counts.iter().take(12).enumerate() {
                let r = rect(ix + (k % 6) as f32 * 48.0, py + 8.0 + (k / 6) as f32 * 52.0, 44.0, 48.0);
                let hov = button(r, false);
                let dd = fr.d(*d);
                let ir = rect(r.min.x + 6.0, r.min.y + 2.0, 32.0, 32.0);
                match p.assets.portrait(&ctx, dd) {
                    Some(t) => hud.image(t.id(), ir, UV, Color32::WHITE),
                    None => hud.image(p.assets.icon(&ctx, dd).id(), ir, UV, my_col),
                };
                hud.text(Pos2::new(r.max.x - 3.0, r.min.y + 1.0), Align2::RIGHT_TOP, n.to_string(), font(13.0), rgba(255, 230, 90, 255));
                let hp = (hp_sum / *n as f32).clamp(0.0, 1.0);
                hud.rect_filled(rect(r.min.x + 4.0, r.max.y - 8.0, 36.0, 4.0), 0.0, rgba(0, 0, 0, 230));
                hud.rect_filled(rect(r.min.x + 4.0, r.max.y - 8.0, 36.0 * hp, 4.0), 0.0, if hp > 0.6 { rgba(60, 220, 80, 255) } else { rgba(235, 180, 50, 255) });
                if hov {
                    tip = Some((*d, 0.0));
                    if lmb_down {
                        // Click: keep only this type. Shift-click: drop this type.
                        new_sel = Some(units.iter().filter(|u| (u.def == *d) != shift).map(|u| u.id).collect());
                    }
                }
            }
        }

        // Production queue: one icon per run of the same unit, in build order. Drag to reorder,
        // right-click takes one off.
        if let Some(f) = lead.factory.as_ref().filter(|f| !f.queue.is_empty()) {
            let runs = queue_runs(&f.queue);
            let qy = panel.min.y - QUEUE_H - 2.0;
            let shown = runs.len().min((((panel.width() - 8.0) / QUEUE_W) as usize).max(1));
            hud.rect_filled(rect(panel.min.x, qy - 2.0, shown as f32 * QUEUE_W + 8.0, QUEUE_H + 2.0), 4.0, panel_bg);
            let mut start = 0usize;
            for (k, (j, n)) in runs.iter().take(shown).enumerate() {
                let d = &j.def;
                let r = rect(panel.min.x + 4.0 + k as f32 * QUEUE_W, qy, QUEUE_W - 4.0, QUEUE_H - 4.0);
                let dragged = view.queue_drag == Some((lead.id, k));
                let hov = button(r, dragged);
                let dd = fr.d(*d);
                let ir = egui::Rect::from_center_size(r.center(), egui::vec2(34.0, 34.0));
                let tint = if dragged { rgba(255, 255, 255, 90) } else { Color32::WHITE };
                match p.assets.portrait(&ctx, dd) {
                    Some(t) => hud.image(t.id(), ir, UV, tint),
                    None => hud.image(p.assets.icon(&ctx, dd).id(), ir, UV, my_col),
                };
                if *n > 1 {
                    hud.text(Pos2::new(r.max.x - 3.0, r.max.y - 1.0), Align2::RIGHT_BOTTOM, n.to_string(), font(14.0), rgba(255, 230, 80, 255));
                }
                if !j.cargo.is_empty() {
                    // A transport with riders: how many come with it.
                    hud.text(Pos2::new(r.min.x + 3.0, r.max.y - 1.0), Align2::LEFT_BOTTOM, format!("+{}", j.cargo.len()), font(12.0), rgba(150, 230, 255, 255));
                }
                if k == 0 && f.carrier == 0 {
                    if let Some(pr) = infos.get(&f.building).and_then(|b| b.built) {
                        hud.rect_filled(rect(r.min.x + 2.0, r.min.y + 2.0, (r.width() - 4.0) * pr.clamp(0.0, 1.0), 3.0), 0.0, rgba(100, 200, 255, 255));
                    }
                }
                if hov && view.queue_drag.is_none() {
                    tip = Some((*d, 0.0));
                    if lmb_down {
                        view.queue_drag = Some((lead.id, k));
                    } else if rmb_down {
                        out.push(Command::Dequeue { factory: lead.id, index: (start + n - 1) as u16 });
                    }
                }
                start += n;
            }
            if let Some((_, from_run)) = view.queue_drag.filter(|d| d.0 == lead.id) {
                // Where it would land, and the icon under the cursor.
                let gap = (((mouse.x - panel.min.x - 4.0) / QUEUE_W).round().max(0.0) as usize).min(runs.len());
                let gx = panel.min.x + 2.0 + gap as f32 * QUEUE_W;
                hud.line_segment([Pos2::new(gx, qy - 2.0), Pos2::new(gx, qy + QUEUE_H - 2.0)], Stroke::new(3.0, rgba(120, 255, 150, 255)));
                if let Some((j, _)) = runs.get(from_run) {
                    let dd = fr.d(j.def);
                    let ir = egui::Rect::from_center_size(mouse, egui::vec2(34.0, 34.0));
                    match p.assets.portrait(&ctx, dd) {
                        Some(t) => hud.image(t.id(), ir, UV, Color32::WHITE),
                        None => hud.image(p.assets.icon(&ctx, dd).id(), ir, UV, my_col),
                    };
                }
            }
        }

        // Loadout picker of a land transport: who rides inside when it leaves the factory.
        if view.loadout.as_ref().map_or(false, |l| l.factory != lead.def || loadout_options(defs, l.factory, l.host).is_empty()) {
            view.loadout = None;
        }
        if let Some(mut lo) = view.loadout.clone() {
            let opts = loadout_options(defs, lo.factory, lo.host);
            let hd = fr.d(lo.host);
            let cap = hd.transport.as_ref().map_or(0, |t| t.capacity as u32);
            let used = |c: &[DefId]| c.iter().map(|r| fr.d(*r).cargo as u32).sum::<u32>();
            let pr = loadout_rect(panel);
            hud.rect_filled(pr, 4.0, panel_bg);
            hud.rect_stroke(pr, 4.0, Stroke::new(1.0, line_c), StrokeKind::Inside);
            text(pr.min.x + 8.0, pr.min.y + 5.0, &tr!("hud_loadout.title", unit_name(hd), used(&lo.cargo), cap), 13.0, Color32::WHITE);
            // Price of the whole job: the transport and everybody inside.
            let (mass, energy) = lo.cargo.iter().fold((hd.cost.mass, hd.cost.energy), |a, r| (a.0 + fr.d(*r).cost.mass, a.1 + fr.d(*r).cost.energy));
            let cx = stat(&hud, pr.max.x - 230.0, pr.min.y + 5.0, 12.0, "mass", &format!("{mass:.0}"), rgba(190, 215, 240, 255));
            stat(&hud, cx, pr.min.y + 5.0, 12.0, "energy", &format!("{energy:.0}"), rgba(255, 215, 65, 255));
            let close = rect(pr.max.x - 24.0, pr.min.y + 4.0, 20.0, 18.0);
            if button(close, false) && lmb_down {
                view.loadout = None;
            }
            hud.text(close.center(), Align2::CENTER_CENTER, "x", font(13.0), Color32::WHITE);
            // One button per infantry type: left-click adds one (Shift: fills up), right-click takes one out.
            let oy = pr.min.y + 26.0;
            for (k, d) in opts.iter().enumerate() {
                let r = rect(pr.min.x + 6.0 + k as f32 * 56.0, oy, 52.0, 60.0);
                if r.max.x > pr.max.x - 104.0 {
                    break;
                }
                let bd = fr.d(*d);
                let room = used(&lo.cargo) + bd.cargo as u32 <= cap;
                let hov = button(r, false);
                let ir = rect(r.min.x + 6.0, r.min.y + 3.0, 40.0, 40.0);
                let tint = if room { Color32::WHITE } else { rgba(255, 255, 255, 110) };
                match p.assets.portrait(&ctx, bd) {
                    Some(t) => hud.image(t.id(), ir, UV, tint),
                    None => hud.image(p.assets.icon(&ctx, bd).id(), ir, UV, my_col),
                };
                stat(&hud, r.min.x + 1.0, r.max.y - 15.0, 10.5, "mass", &format!("{:.0}", bd.cost.mass), rgba(190, 215, 240, 255));
                let n = lo.cargo.iter().filter(|c| *c == d).count();
                if n > 0 {
                    hud.text(Pos2::new(r.max.x - 3.0, r.max.y - 17.0), Align2::RIGHT_TOP, n.to_string(), font(15.0), rgba(255, 230, 80, 255));
                }
                if hov {
                    tip = Some((*d, ld.build_rate().max(1.0)));
                    if lmb_down {
                        while used(&lo.cargo) + bd.cargo.max(1) as u32 <= cap {
                            lo.cargo.push(*d);
                            if !shift {
                                break;
                            }
                        }
                    } else if rmb_down {
                        if let Some(i) = lo.cargo.iter().rposition(|c| c == d) {
                            lo.cargo.remove(i);
                        }
                    }
                }
            }
            // Who is aboard so far, in order: click one to take it out.
            let ry = pr.max.y - 28.0;
            if lo.cargo.is_empty() {
                text(pr.min.x + 8.0, ry + 4.0, tr!("hud_loadout.empty"), 11.5, rgba(170, 180, 195, 255));
            }
            let mut drop: Option<usize> = None;
            for (k, d) in lo.cargo.iter().enumerate() {
                let r = rect(pr.min.x + 6.0 + k as f32 * 25.0, ry, 23.0, 23.0);
                if r.max.x > pr.max.x - 104.0 {
                    break;
                }
                let hov = r.contains(mouse);
                if hov {
                    hud.rect_filled(r, 2.0, rgba(90, 60, 60, 230));
                    if lmb_down || rmb_down {
                        drop = Some(k);
                    }
                }
                hud.image(p.assets.icon(&ctx, fr.d(*d)).id(), r.shrink(2.0), UV, my_col);
            }
            if let Some(k) = drop {
                lo.cargo.remove(k);
            }
            // Queue the transport with this loadout (Shift: five); the picker stays open to queue more.
            let qb = rect(pr.max.x - 98.0, oy, 92.0, 30.0);
            if button(qb, false) && lmb_down {
                let n: i16 = if shift { 5 } else { 1 };
                for f in units.iter().filter(|u| u.def == lead.def) {
                    out.push(if lo.cargo.is_empty() {
                        Command::Produce { factory: f.id, def: lo.host, count: n }
                    } else {
                        Command::ProduceLoaded { factory: f.id, def: lo.host, cargo: lo.cargo.clone(), count: n }
                    });
                }
                view.last_loadout.insert(lo.host, lo.cargo.clone());
            }
            hud.text(qb.center(), Align2::CENTER_CENTER, tr!("hud_loadout.queue"), font(13.0), rgba(170, 255, 190, 255));
            let cb = rect(pr.max.x - 98.0, oy + 34.0, 92.0, 24.0);
            if button(cb, false) && lmb_down {
                lo.cargo.clear();
            }
            hud.text(cb.center(), Align2::CENTER_CENTER, tr!("hud_loadout.clear"), font(12.0), Color32::WHITE);
            if view.loadout.is_some() {
                view.loadout = Some(lo);
            }
        }

        // Build menu.
        let bx0 = panel.min.x + 310.0;
        let (bw, bh) = (52.0, 60.0);
        let per_row = (((panel.width() - 318.0) / (bw + 4.0)).floor() as usize).max(1);
        let is_factory = ld.is_factory();
        let builders = ld.is_engineer() || is_factory;
        // A factory's list is split into tabs by kind of unit.
        let mut shown: Vec<(usize, DefId)> = ld.builds.iter().copied().enumerate().collect();
        let mut menu_y = py + 6.0;
        if is_factory || builders {
            let (tabs, tab_of): (&[&str], fn(&UnitDef) -> usize) = if is_factory { (&BUILD_TABS, build_tab_of) } else { (&SITE_TABS, site_tab_of) };
            let used: Vec<usize> = (0..tabs.len()).filter(|t| ld.builds.iter().any(|d| tab_of(fr.d(*d)) == *t)).collect();
            if let Some(first) = used.first().copied() {
                if !used.contains(&view.build_tab) {
                    view.build_tab = first;
                }
                let mut tx0 = bx0;
                for t in &used {
                    let label = crate::i18n::tr(tabs[*t]);
                    let w = label.chars().count() as f32 * 7.0 + 14.0;
                    let r = rect(tx0, py + 4.0, w, 20.0);
                    let hov = button(r, view.build_tab == *t);
                    hud.text(r.center(), Align2::CENTER_CENTER, label, font(12.0), Color32::WHITE);
                    if hov && lmb_down {
                        view.build_tab = *t;
                        // A placement mode (mines' circle included) from another tab ends with the switch.
                        if matches!(view.mode, Mode::Place(m) if tab_of(fr.d(m)) != *t) {
                            view.mode = Mode::None;
                            view.drag_start = None;
                            view.pathing = None;
                        }
                    }
                    tx0 += w + 3.0;
                }
                menu_y = py + 30.0;
                let tab = view.build_tab;
                shown.retain(|(_, d)| tab_of(fr.d(*d)) == tab);
            }
        }
        if builders {
            for (k, (_, d)) in shown.iter().enumerate() {
                let r = rect(bx0 + (k % per_row) as f32 * (bw + 4.0), menu_y + (k / per_row) as f32 * (bh + 4.0), bw, bh);
                let bd = fr.d(*d);
                let hov = button(r, view.mode == Mode::Place(*d));
                let ir = rect(r.min.x + 6.0, r.min.y + 3.0, 40.0, 40.0);
                match p.assets.portrait(&ctx, bd) {
                    Some(t) => {
                        hud.image(t.id(), ir, UV, Color32::WHITE);
                        let s = p.settings.menu_icon.clamp(10.0, 40.0);
                        hud.image(p.assets.icon(&ctx, bd).id(), rect(r.min.x + 1.0, r.min.y + 1.0, s, s), UV, my_col);
                    }
                    None => {
                        hud.image(p.assets.icon(&ctx, bd).id(), ir, UV, my_col);
                    }
                };
                stat(&hud, r.min.x + 1.0, r.max.y - 15.0, 10.5, "mass", &format!("{:.0}", bd.cost.mass), rgba(190, 215, 240, 255));
                if let (true, Some(k)) = (faf, hot_key(bd)) {
                    hud.text(Pos2::new(r.max.x - 3.0, r.max.y - 30.0), Align2::RIGHT_TOP, key_letter(k), font(10.5), rgba(150, 230, 255, 255));
                }
                if bd.tier > 1 {
                    hud.text(Pos2::new(r.max.x - 3.0, r.min.y + 1.0), Align2::RIGHT_TOP, format!("T{}", bd.tier), font(10.5), rgba(255, 200, 120, 255));
                }
                if is_factory {
                    let n = lead.factory.as_ref().map_or(0, |f| f.queue.iter().filter(|q| q.def == *d).count());
                    if n > 0 {
                        hud.text(Pos2::new(r.max.x - 3.0, r.max.y - 17.0), Align2::RIGHT_TOP, n.to_string(), font(15.0), rgba(255, 230, 80, 255));
                    }
                }
                if hov {
                    tip = Some((*d, ld.build_rate().max(1.0)));
                    if is_factory && lmb_down && !loadout_options(defs, lead.def, *d).is_empty() {
                        // A land transport: pick its riders first (click again to close).
                        let lo = Loadout { factory: lead.def, host: *d, cargo: view.last_loadout.get(d).cloned().unwrap_or_default() };
                        view.loadout = if view.loadout.as_ref().map_or(false, |l| l.factory == lo.factory && l.host == lo.host) { None } else { Some(lo) };
                    } else if is_factory {
                        let n: i16 = if shift { 5 } else { 1 };
                        if lmb_down || rmb_down {
                            for f in units.iter().filter(|u| u.def == lead.def) {
                                out.push(Command::Produce { factory: f.id, def: *d, count: if lmb_down { n } else { -n } });
                            }
                        }
                    } else if lmb_down {
                        new_mode = Some(Mode::Place(*d));
                    }
                }
            }
        }
        // Order buttons: icon, hotkey letter in the corner, name on hover.
        let order_tex = p.assets.order_icons(&ctx);
        let mut ax = panel.min.x + 10.0;
        let ay = panel.max.y - 36.0;
        let mut action = |icon: &str, label: &str, key: &str, active: bool| -> bool {
            let r = rect(ax, ay, 28.0, 30.0);
            ax += 30.0;
            let hov = button(r, active);
            if let Some(t) = order_tex.get(icon) {
                // Colour family shared with the mouse cursors; a little dimmer until hovered or on.
                let c = icons::order_tint(icon);
                let k = if active || hov { 1.0 } else { 0.85 };
                let tint = Color32::from_rgb((c[0] * k * 255.0) as u8, (c[1] * k * 255.0) as u8, (c[2] * k * 255.0) as u8);
                hud.image(t.id(), egui::Rect::from_center_size(r.center(), egui::vec2(22.0, 22.0)), UV, tint);
            }
            if !key.is_empty() {
                hud.text(Pos2::new(r.max.x - 2.0, r.max.y - 1.0), Align2::RIGHT_BOTTOM, key, font(9.5), rgba(150, 230, 255, 255));
            }
            if hov {
                let tipl = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("order_tip")));
                let full = if key.is_empty() { label.to_string() } else { format!("{label}  [{key}]") };
                let w = full.len() as f32 * 6.6 + 14.0;
                let tr = rect(r.min.x, r.min.y - 24.0, w, 20.0);
                tipl.rect_filled(tr, 3.0, rgba(12, 15, 20, 245));
                tipl.text(tr.center(), Align2::CENTER_CENTER, full, font(12.0), Color32::WHITE);
            }
            hov && lmb_down
        };
        let any_mobile = units.iter().any(|u| !fr.d(u.def).is_structure());
        let any_armed = units.iter().any(|u| fr.d(u.def).armed());
        let can_assist = units.iter().any(|u| fr.d(u.def).can_assist());
        let can_reclaim = can_assist || units.iter().any(|u| fr.d(u.def).is_scavenger());
        let can_capture = units.iter().any(|u| fr.d(u.def).is_engineer() || (fr.game.infantry_capture && fr.d(u.def).is_infantry()));
        if any_mobile {
            if faf && action("move", tr!("hud_orders.move"), "W", view.mode == Mode::Move) {
                new_mode = Some(Mode::Move);
            }
            if action("attack_move", tr!("hud_orders.attack_move"), if faf { "Alt+RMB" } else { "A" }, view.mode == Mode::AttackMove) {
                new_mode = Some(Mode::AttackMove);
            }
            if action("patrol", tr!("hud_orders.patrol"), if faf { "Alt+W" } else { "P" }, view.mode == Mode::Patrol) {
                new_mode = Some(Mode::Patrol);
            }
        }
        if any_armed && action("ground", if faf { tr!("hud_orders.attack_ground_fire") } else { tr!("hud_orders.ground_fire") }, if faf { "R" } else { "G" }, view.mode == Mode::GroundAttack) {
            new_mode = Some(Mode::GroundAttack);
        }
        if can_capture && action("capture", tr!("hud_orders.capture"), "", view.mode == Mode::Capture) {
            new_mode = Some(Mode::Capture);
        }
        // Infantry dig in (on by default): the infantry stop and dig a trench where they stand
        // (Shift: after their other orders).
        let diggers: Vec<u32> = if fr.game.dig_in { units.iter().filter(|u| fr.d(u.def).is_infantry() && !fr.d(u.def).is_structure() && u.host == 0).map(|u| u.id).collect() } else { vec![] };
        if !diggers.is_empty() && action("dig", tr!("hud_orders.dig_in"), "B", false) {
            out.push(Command::Orders { ids: diggers, orders: vec![Order::DigIn], queue: shift });
        }
        if can_reclaim && action("reclaim", tr!("hud_orders.reclaim"), if faf { "Q" } else { "E" }, view.mode == Mode::Reclaim) {
            new_mode = Some(Mode::Reclaim);
        }
        if units.iter().any(|u| fr.d(u.def).can_revive()) && action("revive", tr!("hud_orders.revive"), "J", view.mode == Mode::Revive) {
            new_mode = Some(Mode::Revive);
        }
        if can_capture && fr.defs.rules.terraforming && action("terraform", tr!("hud_orders.terraform"), "", view.mode == Mode::Terraform) {
            new_mode = Some(Mode::Terraform);
        }
        // Occupied buildings only let their infantry out.
        let any_transport = units.iter().any(|u| fr.d(u.def).transport.is_some() && !fr.d(u.def).is_structure());
        let any_holder = units.iter().any(|u| fr.d(u.def).transport.is_some());
        if (any_transport || units.iter().any(|u| carriable(fr.d(u.def)))) && action("load", if any_transport { tr!("hud_orders.load") } else { tr!("hud_orders.board") }, "L", view.mode == Mode::Load) {
            new_mode = Some(Mode::Load);
        }
        if any_holder && action("unload", tr!("hud_orders.unload"), "K", view.mode == Mode::Unload) {
            new_mode = Some(Mode::Unload);
        }
        let any_factory = units.iter().any(|u| fr.d(u.def).is_factory());
        let can_ferry = any_transport || (!fr.ferry_riders(&units).is_empty() && !fr.beacons(view.me).is_empty());
        let ferry_tip = if any_transport {
            tr!("hud_orders.ferry")
        } else if any_factory {
            tr!("hud_orders.ferry_rally")
        } else {
            tr!("hud_orders.ferry_wait")
        };
        if can_ferry && action("ferry", ferry_tip, "F", view.mode == Mode::Ferry) {
            new_mode = Some(Mode::Ferry);
        }
        if can_reclaim && faf && action("assist", tr!("hud_orders.assist"), "I", view.mode == Mode::Assist) {
            new_mode = Some(Mode::Assist);
        }
        if action("stop", tr!("hud_orders.stop"), if faf { "Esc" } else { "S" }, false) {
            do_stop = true;
        }
        // Stand your ground: the units kite and give way on their own unless told not to (`sim::tactics`).
        let tactical: Vec<bool> = units.iter().filter(|u| tactical(&fr, u)).map(|u| u.hold_ground).collect();
        let holding = !tactical.is_empty() && tactical.iter().all(|h| *h);
        if !tactical.is_empty() && action("hold", if holding { tr!("hud_orders.hold_ground_on") } else { tr!("hud_orders.hold_ground_off") }, "H", holding) {
            do_hold = true;
        }
        // Pause: builders and factories stop working, pumps and radars switch off and cost no energy.
        let pausable = units.iter().any(|u| {
            let d = fr.d(u.def);
            d.build.is_some() || d.eco.upkeep > 0.0 || d.has_radar()
        });
        let all_paused = units.iter().all(|u| u.paused);
        if pausable && action(if all_paused { "resume" } else { "pause" }, if all_paused { tr!("common.resume") } else { tr!("common.pause") }, "Tab", all_paused) {
            do_pause = true;
        }
        if is_factory {
            let on = lead.factory.as_ref().map_or(false, |f| f.repeat);
            if action("repeat", if on { tr!("hud_orders.repeat_build_on") } else { tr!("hud_orders.repeat_build_off") }, if faf { "`" } else { "R" }, on) {
                do_repeat = true;
            }
        }
        if units.iter().any(|u| fr.d(u.def).upgrade_id.is_some() && u.upg.is_none()) && action("upgrade", tr!("hud_orders.upgrade"), if faf { "O" } else { "U" }, false) {
            do_upgrade = true;
        }
    } else {
        text(MM + 22.0, sh - 22.0, tr!("hud_orders.controls_line"), 12.0, rgba(200, 200, 200, 230));
    }
    if do_stop {
        out.push(Command::Stop { ids: view.sel.clone() });
    }
    if do_pause && !units.is_empty() {
        let on = !units.iter().all(|u| u.paused);
        out.push(Command::Pause { ids: view.sel.clone(), on });
    }
    if do_hold {
        let mobile: Vec<&Info> = units.iter().copied().filter(|u| tactical(&fr, u)).collect();
        if !mobile.is_empty() {
            let on = !mobile.iter().all(|u| u.hold_ground);
            out.push(Command::HoldGround { ids: mobile.iter().map(|u| u.id).collect(), on });
        }
    }
    if do_upgrade {
        out.push(Command::Upgrade { ids: view.sel.clone() });
    }
    if do_repeat {
        let facs: Vec<&Info> = units.iter().copied().filter(|u| u.factory.is_some()).collect();
        if let Some(f) = facs.first() {
            let on = !f.factory.as_ref().map_or(false, |f| f.repeat);
            out.push(Command::Repeat { ids: facs.iter().map(|u| u.id).collect(), on });
        }
    }

    // Tooltip above the panel.
    if let Some((d, rate)) = tip {
        let bd = fr.d(d);
        let mut lines = vec![tr!("hud_unit_info.tooltip_title", unit_name(bd), bd.tier.max(1))];
        if rate > 0.0 {
            // Drawn as a row of icons below (the marker keeps its place in the list).
            lines.push(COST_ROW.into());
            lines.push(tr!("hud_unit_info.tooltip_hp_armor_stealth", bd.hp, bd.armor, stealth_text(bd.stealth)));
        } else {
            lines.push(tr!("hud_unit_info.tooltip_hp_armor", bd.hp, bd.armor));
        }
        lines.push(unit_desc(bd).to_string());
        if let Some(era) = bd.reactive {
            lines.push(tr!("hud_unit_info.tooltip_reactive", era.charges, era.block * 100.0));
        }
        if bd.mv.amphibious {
            lines.push(tr!("hud_unit_info.tooltip_amphibious").to_string());
        }
        for w in &bd.weapons {
            let mut t = tr!("hud_unit_info.tooltip_weapon", weapon_name(w), w.damage, w.damage_type);
            if w.salvo > 1 {
                t += &tr!("hud_unit_info.tooltip_salvo", w.salvo);
            }
            t += &tr!("hud_unit_info.tooltip_reload", w.reload, w.range);
            if w.ammo > 0 {
                t += &tr!("hud_unit_info.tooltip_rounds", w.ammo);
                if w.rearm > 0.0 {
                    t += &tr!("hud_unit_info.tooltip_rearm", w.rearm, w.rearm_mass);
                }
            }
            if w.min_range > 0.0 {
                t += &tr!("hud_unit_info.tooltip_min_range", w.min_range);
            }
            if w.radius > 0.0 {
                t += &tr!("hud_unit_info.tooltip_blast", w.radius);
            }
            if let Some(tu) = &w.turret {
                t += &tr!("hud_unit_info.tooltip_traverse", tu.yaw_speed);
            }
            if w.aim_time > 0.0 {
                t += &tr!("hud_unit_info.tooltip_aim", w.aim_time);
            }
            if w.hold > 0.0 {
                t += &tr!("hud_unit_info.tooltip_hold", w.hold);
            }
            if w.hits_air && !w.hits_land {
                t += tr!("hud_unit_info.tooltip_anti_air");
            }
            lines.push(t);
        }
        if bd.mv.speed > 0.0 {
            let bino = bd.binoculars.as_ref().filter(|b| b.range > 0.0).map_or(String::new(), |b| tr!("hud_unit_info.tooltip_binoculars", b.range, b.angle));
            lines.push(tr!("hud_unit_info.tooltip_speed", bd.mv.speed, bd.mv.reverse, bd.vision, bino));
        }
        if bd.has_radar() {
            lines.push(radar_text(bd));
        }
        if rate > 0.0 && ld_is_factory(&units, &fr) {
            lines.push(tr!("hud_unit_info.factory_queue_hint").into());
        }
        let w = lines.iter().map(|l| l.len() as f32 * 6.4).fold(330.0, f32::max) + 24.0;
        let h = lines.len() as f32 * 17.0 + 12.0;
        let (tx, ty) = ((mouse.x - 20.0).min(sw - w - 8.0).max(8.0), panel.min.y - h - 6.0);
        let top = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("tip")));
        top.rect_filled(rect(tx, ty, w, h), 3.0, rgba(12, 15, 20, 245));
        top.rect_stroke(rect(tx, ty, w, h), 3.0, Stroke::new(1.0, line_c), StrokeKind::Inside);
        for (k, l) in lines.iter().enumerate() {
            let (x, y) = (tx + 10.0, ty + 6.0 + k as f32 * 17.0);
            if l == COST_ROW {
                let mut x = stat(&top, x, y, 12.5, "mass", &format!("{:.0}", bd.cost.mass), Color32::WHITE);
                x = stat(&top, x, y, 12.5, "energy", &format!("{:.0}", bd.cost.energy), Color32::WHITE);
                x = stat(&top, x, y, 12.5, "time", &tr!("hud_unit_info.build_time", bd.cost.time / rate), Color32::WHITE);
                if bd.build_rate() > 0.0 {
                    stat(&top, x, y, 12.5, "power", &format!("{:.0}", bd.build_rate()), Color32::WHITE);
                }
                continue;
            }
            top.text(Pos2::new(x, y), Align2::LEFT_TOP, l, font(12.5), if k == 0 { rgba(255, 230, 130, 255) } else { Color32::WHITE });
        }
    }
    if let Some(s) = new_sel {
        view.sel = s;
    }
    if let Some(m) = new_mode {
        if m == Mode::Terraform && view.mode != Mode::Terraform {
            view.terra_delta = 0.0;
        }
        if view.mode != m {
            // Another order or building: drop a half-drawn circle and any field-work line.
            view.drag_start = None;
            view.pathing = None;
        }
        view.mode = m;
    }
    // The cursor shows what a click would do: the active order mode, else the right-click
    // context order of the selection.
    p.cursor.0 = if over_hud || view.box_start.is_some() {
        None
    } else {
        let enemy_under = hover.map_or(false, |h| seen[h].enemy && seen[h].contact != Contact::Stale);
        match view.mode {
            Mode::None if view.pathing == Some(1) && path_len(&view.path) >= 2.5 => Some(if alt { CursorKind::AttackMove } else { CursorKind::Move }),
            Mode::None if fr.selected(view).is_empty() => None,
            Mode::None => match fr.context(view, hover, ground, &wrecks, features) {
                Context::Attack(_) => Some(CursorKind::Attack),
                Context::AttackGround(_) => Some(CursorKind::Ground),
                Context::Capture(..) | Context::Seize { .. } => Some(CursorKind::Capture),
                Context::Load(..) => Some(CursorKind::Load),
                Context::Ferry { .. } => Some(CursorKind::Ferry),
                Context::Assist(..) => Some(CursorKind::Assist),
                Context::Wreck { reclaim, .. } => Some(if reclaim.is_empty() { CursorKind::Revive } else { CursorKind::Reclaim }),
                Context::Feature(..) => Some(CursorKind::Reclaim),
                Context::Trench(..) => Some(CursorKind::Load),
                // Only buildings that cannot move or set a rally point: nothing to do.
                Context::Move if fr.selected(view).iter().all(|u| fr.d(u.def).is_structure() && !fr.d(u.def).is_factory()) && fr.garrison_riders(view).is_empty() => None,
                Context::Move => Some(if alt { CursorKind::AttackMove } else { CursorKind::Move }),
            },
            Mode::AttackMove if enemy_under => Some(CursorKind::Attack),
            Mode::AttackMove => Some(CursorKind::AttackMove),
            Mode::Patrol => Some(CursorKind::Patrol),
            Mode::Move => Some(CursorKind::Move),
            Mode::GroundAttack if enemy_under && view.drag_start.map_or(true, |d| d.dist(ground) < 1.5) => Some(CursorKind::Attack),
            Mode::GroundAttack => Some(CursorKind::Ground),
            Mode::Reclaim => Some(CursorKind::Reclaim),
            Mode::Revive => Some(CursorKind::Revive),
            Mode::Assist => Some(CursorKind::Assist),
            Mode::Capture => Some(CursorKind::Capture),
            Mode::Load => Some(CursorKind::Load),
            Mode::Unload => Some(CursorKind::Unload),
            Mode::Ferry => Some(CursorKind::Ferry),
            Mode::Terraform => Some(CursorKind::Terraform),
            Mode::Place(_) => None,
        }
    };
    // Sounds: the unit answers when it is newly selected, and an order gets a short blip.
    if view.sel != view.last_sel {
        if let Some(u) = view.sel.iter().find(|id| !view.last_sel.contains(id)).and_then(|id| infos.get(id)) {
            let com = defs.factions[player.faction as usize].commander == Some(u.def);
            p.ui_sounds.0.push((super::sound::select_sound(fr.d(u.def), com), 0.55));
        }
        view.last_sel = view.sel.clone();
    }
    if out[out_before.min(out.len())..].iter().any(|c| matches!(c, Command::Orders { .. })) {
        p.ui_sounds.0.push(("ack", 0.4));
    }
    // Ctrl held while giving orders (not a Ctrl+key shortcut, not building, where Ctrl changes the
    // spots): the units move in step, at the pace of the slowest of them.
    let shortcut = p.keys.get_just_pressed().any(|k| !matches!(k, KeyCode::ControlLeft | KeyCode::ControlRight | KeyCode::ShiftLeft | KeyCode::ShiftRight | KeyCode::AltLeft | KeyCode::AltRight));
    if ctrl && !shortcut {
        let mut ids: Vec<u32> = vec![];
        for c in &out[out_before.min(out.len())..] {
            if let Command::Orders { ids: i, orders, .. } = c {
                if !orders.iter().any(|o| matches!(o, Order::Build { .. })) {
                    ids.extend(i.iter().filter(|id| !ids.contains(id)).copied().collect::<Vec<_>>());
                }
            }
        }
        if ids.len() > 1 {
            out.push(Command::Pace { ids });
        }
    }

    // --- mode hint, banners
    let label = match view.mode {
        Mode::AttackMove => tr!("hud_orders.hint_attack_move").to_string(),
        Mode::Patrol => tr!("hud_orders.hint_patrol").to_string(),
        Mode::GroundAttack => tr!("hud_orders.hint_ground_fire").to_string(),
        Mode::Reclaim => tr!("hud_orders.hint_reclaim").to_string(),
        Mode::Move => tr!("hud_orders.hint_move").to_string(),
        Mode::Assist => tr!("hud_orders.hint_assist").to_string(),
        Mode::Capture => tr!("hud_orders.hint_capture").to_string(),
        Mode::Revive => tr!("hud_orders.hint_revive").to_string(),
        Mode::Terraform if view.terra_delta == 0.0 => tr!("hud_orders.hint_terraform_level").to_string(),
        Mode::Terraform => tr!("hud_orders.hint_terraform_amount", if view.terra_delta > 0.0 { tr!("hud_orders.terraform_raise") } else { tr!("hud_orders.terraform_lower") }, view.terra_delta.abs()),
        Mode::Load if selected.iter().any(|u| fr.d(u.def).transport.is_some() && !fr.d(u.def).is_structure()) => tr!("hud_orders.hint_load_units").to_string(),
        Mode::Load => tr!("hud_orders.hint_board").to_string(),
        Mode::Unload => tr!("hud_orders.hint_unload").to_string(),
        Mode::Ferry if selected.iter().any(|u| ferries(fr.d(u.def))) => tr!("hud_orders.hint_ferry").to_string(),
        Mode::Ferry if selected.iter().any(|u| fr.d(u.def).is_factory()) => tr!("hud_orders.hint_ferry_rally").to_string(),
        Mode::Ferry => tr!("hud_orders.hint_ferry_wait").to_string(),
        Mode::Place(d) if fr.d(d).convert.is_some() => tr!("hud_orders.hint_convert", unit_name(fr.d(d))),
        Mode::Place(d) if fr.d(d).needs_deposit => tr!("hud_orders.hint_build_deposit", unit_name(fr.d(d))),
        Mode::Place(d) if fr.d(d).is_mine() => tr!("hud_orders.hint_build_mine", unit_name(fr.d(d)), fr.mine_spacing(d, view.mine_gap)),
        Mode::Place(d) if fr.d(d).is_fieldwork() => tr!("hud_orders.hint_build_fieldwork", unit_name(fr.d(d))),
        Mode::Place(d) => tr!("hud_orders.hint_build", unit_name(fr.d(d))),
        Mode::None => String::new(),
    };
    if !label.is_empty() {
        text_c(sw * 0.5, TOP + 20.0, &label, 15.0, rgba(255, 230, 130, 255));
    }
    if let Some(by) = view.paused {
        let who = game.players.get(by as usize).map_or(String::new(), |pl| if by == view.me { tr!("hud_screens.paused_by_you").to_string() } else { tr!("hud_screens.paused_by", pl.name) });
        text_c(sw * 0.5, sh * 0.22, tr!("common.paused"), 56.0, rgba(255, 215, 90, 255));
        text_c(sw * 0.5, sh * 0.22 + 40.0, &tr!("hud_screens.paused_hint", who), 16.0, Color32::WHITE);
    }
    if let Some(note) = &view.net_note {
        text_c(sw * 0.5, sh * 0.22 + 80.0, note, 20.0, rgba(255, 200, 120, 255));
    }
    if let (Some(w), true) = (game.winner, observer) {
        let name = game.players.iter().filter(|pl| pl.team == w).map(|pl| pl.name.as_str()).collect::<Vec<_>>().join(", ");
        text_c(sw * 0.5, sh * 0.3, tr!("hud_screens.game_over"), 72.0, Color32::WHITE);
        text_c(sw * 0.5, sh * 0.3 + 50.0, &tr!("hud_screens.won_by", name), 18.0, Color32::WHITE);
        super::stats::stats_button(&ctx, &mut view.stats, sw, sh * 0.3 + 84.0);
    } else if let Some(w) = game.winner {
        let (t, c) = if w == team { (tr!("hud_screens.victory"), rgba(110, 255, 130, 255)) } else { (tr!("hud_screens.defeat"), rgba(255, 95, 80, 255)) };
        text_c(sw * 0.5, sh * 0.3, t, 72.0, c);
        text_c(sw * 0.5, sh * 0.3 + 50.0, tr!("hud_screens.press_esc_for_the_menu"), 18.0, Color32::WHITE);
        super::stats::stats_button(&ctx, &mut view.stats, sw, sh * 0.3 + 84.0);
    } else if !player.alive {
        text_c(sw * 0.5, TOP + 44.0, tr!("hud_screens.commander_lost"), 20.0, rgba(255, 130, 105, 255));
    }

    // The bar sits on the bottom edge, or above the selection panel (and a factory queue) when one is shown.
    let panel_top = if units.is_empty() { sh } else if has_queue { sh - PANEL_H - QUEUE_H - 14.0 } else { sh - PANEL_H - 10.0 };
    replay_bar(&ctx, view, game, sw, panel_top);
    if view.host_speed_ui {
        let left = if sw > MM + 420.0 { MM + 18.0 } else { 8.0 };
        let mut speed = view.host_speed;
        egui::Area::new(egui::Id::new("host_speed")).pivot(Align2::LEFT_BOTTOM).fixed_pos(Pos2::new(left, panel_top - 8.0)).show(&ctx, |ui| {
            egui::Frame::window(ui.style()).fill(rgba(16, 20, 27, 235)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!("hud_replay.game_speed")).strong().color(rgba(255, 215, 100, 255)));
                    ui.spacing_mut().slider_width = 120.0;
                    let r = ui
                        .add(egui::Slider::new(&mut speed, 0.25..=20.0).logarithmic(true).custom_formatter(|v, _| format!("x{}", round_speed(v as f32))).custom_parser(|t| t.trim().trim_start_matches(['x', 'X']).parse().ok()))
                        .on_hover_text(tr!("hud_replay.game_speed_tip"));
                    if r.double_clicked() {
                        speed = 1.0;
                    }
                });
            });
        });
        let speed = round_speed(speed).clamp(0.25, 20.0);
        if speed != view.host_speed {
            view.host_speed = speed;
            view.speed_changed = true;
        }
    }

    let top = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("top")));
    if view.menu_open {
        top.rect_filled(rect(0.0, 0.0, sw, sh), 0.0, rgba(0, 0, 0, 130));
        let pause_l = if view.paused.is_some() { tr!("hud_screens.resume_game") } else { tr!("hud_screens.pause_game") };
        let rows = [tr!("hud_screens.back_to_game"), pause_l, tr!("common.settings"), tr!("hud_screens.resign"), tr!("hud_screens.quit_to_main_menu")];
        let w = 300.0;
        egui::Area::new(egui::Id::new("esc_menu")).order(egui::Order::Foreground).pivot(Align2::CENTER_CENTER).fixed_pos(Pos2::new(sw * 0.5, sh * 0.5)).show(&ctx, |ui| {
            crate::theme::panel(ui, rgba(12, 16, 21, 240), |ui| {
                ui.set_width(w - 40.0);
                crate::theme::title(ui, &tr!("hud_screens.menu"), 22.0);
                ui.add_space(14.0);
                for (k, l) in rows.iter().enumerate() {
                    if k > 0 {
                        ui.add_space(8.0);
                    }
                    if crate::theme::menu_button(ui, l, egui::vec2(w - 40.0, 36.0), false).clicked() {
                        match k {
                            0 => view.menu_open = false,
                            1 => {
                                view.pause_toggle = true;
                                view.menu_open = false;
                            }
                            2 => {
                                view.settings_open = true;
                                view.menu_open = false;
                            }
                            3 => {
                                out.push(Command::Resign);
                                view.menu_open = false;
                            }
                            _ => view.quit = true,
                        }
                    }
                }
            });
        });
    }
    // Post-game statistics (button under the banner; Esc closes it before it opens the menu).
    if game.winner.is_none() {
        view.stats.open = false;
    }
    if view.stats.open {
        let sheet = crate::replay::StatsSheet::new(game, defs);
        super::stats::stats_window(&ctx, &mut view.stats, &sheet, "", stats_esc);
    }
    // Settings window (opened from the Esc menu).
    if view.settings_open {
        let adapter = p.adapter.as_ref().map_or("unknown".to_string(), |a| format!("{} ({:?})", a.name, a.backend));
        let mut close = false;
        egui::Window::new("settings").title_bar(false).resizable(false).frame(egui::Frame::NONE).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
            let h = (ctx.content_rect().height() - 40.0).max(100.0);
            crate::theme::panel(ui, rgba(12, 16, 21, 240), |ui| {
                egui::ScrollArea::vertical().max_height(h).auto_shrink([true, true]).show(ui, |ui| {
                    close = crate::settings::settings_ui(ui, &mut p.settings, &p.started.0, &adapter, &p.render_errors.0, true);
                });
            });
        });
        if close || p.keys.just_pressed(KeyCode::Escape) {
            view.settings_open = false;
        }
    }
    let _ = bcol;
    Ok(())
}

/// Slowest and fastest playback of a replay.
const REPLAY_SPEED: (f32, f32) = (0.25, 32.0);

/// A playback speed rounded to a value that reads well: x0.35, x1.75, x6.
fn round_speed(v: f32) -> f32 {
    // Steps per unit (1/20, 1/4, 1): dividing by a whole number gives the nearest float to
    // 0.9, where multiplying by 0.05 printed 0.90000004.
    let per = if v < 1.0 { 20.0 } else if v < 4.0 { 4.0 } else { 1.0 };
    ((v * per).round() / per).clamp(REPLAY_SPEED.0, REPLAY_SPEED.1)
}

/// Replay controls at the bottom, right of the minimap, with `bottom` the lowest y they may take:
/// pause, speed, the time line (click or drag to jump), and whose view to see the game from.
fn replay_bar(ctx: &egui::Context, view: &mut ViewState, game: &Game, sw: f32, bottom: f32) {
    let Some(mut bar) = view.replay.take() else { return };
    let clock = |t: u32| {
        let s = t / 10;
        if s >= 3600 {
            format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        } else {
            format!("{}:{:02}", s / 60, s % 60)
        }
    };
    let left = if sw > MM + 420.0 { MM + 18.0 } else { 8.0 };
    let w = 760.0f32.min(sw - left - 8.0).max(300.0);
    let mut toggle = false;
    let mut vision = view.me;
    egui::Area::new(egui::Id::new("replay_bar")).pivot(Align2::LEFT_BOTTOM).fixed_pos(Pos2::new(left, bottom - 8.0)).show(ctx, |ui| {
        egui::Frame::window(ui.style()).fill(rgba(16, 20, 27, 235)).show(ui, |ui| {
            ui.set_width(w - 16.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr!("hud_replay.replay")).strong().color(rgba(255, 215, 100, 255)));
                let play = if bar.paused { tr!("common.resume") } else { tr!("common.pause") };
                if ui.add_sized([74.0, 22.0], egui::Button::new(play)).clicked() {
                    toggle = true;
                }
                // Speed: a slider on a logarithmic scale, x1 in the middle; double-click puts it back to x1.
                let mut speed = bar.speed;
                ui.spacing_mut().slider_width = 90.0;
                let r = ui
                    .add(egui::Slider::new(&mut speed, REPLAY_SPEED.0..=REPLAY_SPEED.1).logarithmic(true).custom_formatter(|v, _| format!("x{}", round_speed(v as f32))).custom_parser(|t| t.trim().trim_start_matches(['x', 'X']).parse().ok()))
                    .on_hover_text(tr!("hud_replay.speed_tip"));
                if r.double_clicked() {
                    bar.want_speed = Some(1.0);
                } else if r.changed() {
                    bar.want_speed = Some(round_speed(speed));
                }
                let shown = bar.drag.unwrap_or(bar.tick);
                ui.label(format!("{} / {}", clock(shown.saturating_sub(bar.first)), clock(bar.end.saturating_sub(bar.first))));
                let mut t = shown;
                // The time line takes what the row has left beside the vision list.
                ui.spacing_mut().slider_width = (ui.available_width() - 160.0).max(100.0);
                let r = ui.add(egui::Slider::new(&mut t, bar.first..=bar.end.max(bar.first + 1)).show_value(false));
                if r.dragged() {
                    bar.drag = Some(t);
                } else if r.drag_stopped() || r.changed() {
                    bar.want_seek = Some(t);
                    bar.drag = None;
                } else if bar.drag.is_some() && !r.dragged() {
                    bar.want_seek = bar.drag.take();
                }
                let name = |p: u8| game.players.get(p as usize).map_or(tr!("hud_replay.vision_all").to_string(), |pl| pl.name.clone());
                egui::ComboBox::from_id_salt("replay_vision").width(130.0).selected_text(name(vision)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut vision, crate::sim::OBSERVER, tr!("hud_replay.vision_all"));
                    for k in 0..game.players.len() {
                        ui.selectable_value(&mut vision, k as u8, name(k as u8));
                    }
                })
                .response
                .on_hover_text(tr!("hud_replay.vision_tip"));
            });
            if bar.seeking {
                ui.label(egui::RichText::new(tr!("hud_replay.seeking")).color(rgba(255, 230, 130, 255)));
            } else if bar.tick >= bar.end {
                ui.label(egui::RichText::new(tr!("hud_replay.end")).color(rgba(255, 230, 130, 255)));
            }
            if let Some(d) = bar.desync {
                ui.label(egui::RichText::new(tr!("hud_replay.desync", clock(d.saturating_sub(bar.first)))).color(rgba(255, 120, 105, 255)));
            }
        });
    });
    if toggle {
        view.pause_toggle = true;
    }
    if vision != view.me {
        bar.want_vision = Some(vision);
    }
    view.replay = Some(bar);
}

fn ld_is_factory(units: &[&Info], fr: &Frame) -> bool {
    units.iter().find(|u| !fr.d(u.def).builds.is_empty()).map_or(false, |u| fr.d(u.def).is_factory())
}

/// How close to a wreck a click has to be: `base` for a whole wreck, less for a small piece of
/// debris (so a click on the building it fell from still means the building).
fn pick(w: &(u32, V2, f32, f32), base: f32) -> f32 {
    if w.3 > 0.0 {
        (w.3 * 0.6).max(0.8)
    } else {
        base
    }
}
