//! Game data loaded from JSON: rules, factions, unit and weapon definitions.
//! Nothing about a specific unit is hard-coded in Rust; see `assets/data`.
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub type DefId = u16;

/// Where the `assets` folder lives: next to Cargo.toml during development, next to the exe otherwise.
pub fn asset_root() -> PathBuf {
    if let Ok(p) = std::env::var("LR_ASSETS") {
        return PathBuf::from(p);
    }
    if let Ok(p) = std::env::var("CARGO_MANIFEST_DIR") {
        let p = PathBuf::from(p).join("assets");
        if p.exists() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("assets");
            if p.exists() {
                return p;
            }
        }
    }
    PathBuf::from("assets")
}

fn capture_energy() -> f32 {
    0.3
}
fn infantry_capture_secs() -> f32 {
    20.0
}
fn dig_in_secs() -> f32 {
    30.0
}
fn site_decay_secs() -> f32 {
    120.0
}
fn infantry_capture_guard() -> f32 {
    15.0
}
fn infantry_factory_secs() -> f32 {
    60.0
}
fn infantry_capture_reach() -> f32 {
    12.0
}
fn pump_share() -> f32 {
    0.75
}
fn eye_height() -> f32 {
    1.5
}
fn one() -> f32 {
    1.0
}
fn albedo_brightness() -> f32 {
    2.1
}
fn twenty() -> u32 {
    20
}
fn two_minutes() -> f32 {
    120.0
}
fn one_f32() -> f32 {
    1.0
}
fn one_u8() -> u8 {
    1
}
fn yes() -> bool {
    true
}
fn near_sight() -> f32 {
    6.0
}
fn spot_forget() -> f32 {
    3.0
}
fn crater_scale() -> f32 {
    0.025
}
fn crater_max_depth() -> f32 {
    2.0
}
fn crater_min_damage() -> f32 {
    35.0
}
fn terraform_rate() -> f32 {
    0.6
}
fn terraform_energy() -> f32 {
    15.0
}
fn terraform_max() -> f32 {
    12.0
}
fn cp_radius() -> f32 {
    12.0
}
fn cp_capture_secs() -> f32 {
    20.0
}
fn cp_start_points() -> f32 {
    8000.0
}
fn cp_bleed() -> f32 {
    1.0
}
fn reclaim_energy_factor() -> f32 {
    5.0
}
fn tree_fall() -> f32 {
    0.25
}
fn wreck_cover() -> f32 {
    0.5
}
fn wreck_hp() -> f32 {
    2.0
}
fn ruin_hp() -> f32 {
    0.15
}
fn cover_grace() -> f32 {
    2.5
}
fn cover_search() -> f32 {
    10.0
}
fn tactics_leash() -> f32 {
    30.0
}
fn cover_threat_range() -> f32 {
    100.0
}
fn garrison_eject_damage() -> f32 {
    0.4
}
fn garrison_defense() -> f32 {
    1.25
}
fn armor_front() -> f32 {
    0.6
}
fn armor_rear() -> f32 {
    1.5
}
fn splash_direct() -> f32 {
    0.4
}
fn splash_armored() -> f32 {
    0.5
}
fn garrison_damage() -> f32 {
    0.04
}
fn garrison_vision() -> f32 {
    1.3
}
fn binocular_angle() -> f32 {
    20.0
}
fn binocular_turn() -> f32 {
    40.0
}
fn binocular_scan() -> f32 {
    60.0
}
/// Debris: pieces that break off buildings. Their mass comes out of the building's wreck value
/// (`wreck_mass_fraction` of its cost), so damaging and repairing a building makes no mass.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DebrisRules {
    /// Off: buildings drop nothing.
    pub enabled: bool,
    /// A single hit doing at least this share of a finished building's hit points breaks pieces off.
    pub min_hit: f32,
    /// Such a hit drops this share of the wreck value the damage stands for (damage / hp x value).
    pub hit_share: f32,
    /// Hits drop at most this share of the wreck value in all; the rest stays for the wreck.
    pub max_shed: f32,
    /// A destroyed building drops this share of the wreck value it has left around its wreck.
    pub death_share: f32,
    /// Pieces a destroyed building drops (fewer for small ones: see `min_mass`).
    pub death_pieces: u32,
    /// Most pieces one hit breaks off.
    pub hit_pieces: u32,
    /// No piece holds less mass than this.
    pub min_mass: f32,
    /// At most this many pieces lie around; the oldest go first.
    pub max: usize,
    /// A falling piece hurts units it lands on: this much damage per mass, at most `land_damage_max`.
    pub land_damage: f32,
    pub land_damage_max: f32,
    /// Pieces at least this big block sight like wrecks.
    pub sight_size: f32,
}

impl Default for DebrisRules {
    fn default() -> Self {
        DebrisRules { enabled: true, min_hit: 0.08, hit_share: 0.5, max_shed: 0.5, death_share: 0.7, death_pieces: 14, hit_pieces: 4, min_mass: 1.5, max: 0, land_damage: 2.0, land_damage_max: 40.0, sight_size: 0.9 }
    }
}

// **Mounds** (`rules.mound`): a building's ruin (`Wreck`, `piece <= 0`) takes hurt from blasts and shots through
// cover (`rules.ruin_hp` x the building's hit points, `sim::systems::push_wrecks`). When that is used up the
// ruin is not simply gone: it breaks down for good (`sim::systems::ruins`) - building, then ruin, then mound.
// A last burst of debris flies, and `heap_pieces` BIG reclaimable pieces (`Wreck::heap`) holding most of what
// mass is left lie on a heap (`height` x the building's height, radius `reach` x its footprint radius + 1;
// `Game.mounds`), an object that blocks sight like trees and wrecks do. It does not change the terrain yet.
// Heap pieces are debris like any other (weapons cannot destroy them, only reclaiming removes them, blasts
// still shove and throw them) but never block paths or sight themselves: the heap does.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MoundRules {
    /// Off: a ruin shot down is simply gone with its mass (as before).
    pub enabled: bool,
    /// Height of the mound, as a multiple of the building's own height (times `UnitDef::bulk`).
    pub height: f32,
    /// The mound never rises higher than this, whatever the building (world units).
    pub max_height: f32,
    /// Share of the ruin's mass that is left lying on the mound (times `UnitDef::bulk`; the rest is gone).
    pub heap_share: f32,
    /// Radius of the mound, as a multiple of the building's footprint radius (+ 1).
    pub reach: f32,
    /// Big reclaimable pieces lying on the mound.
    pub heap_pieces: u32,
    /// Share of the ruin's mass thrown off as loose debris in the last collapse.
    pub burst_share: f32,
    /// Pieces of debris that last collapse throws.
    pub burst_pieces: u32,
}

impl Default for MoundRules {
    fn default() -> Self {
        MoundRules { enabled: true, height: 0.5, max_height: 5.0, heap_share: 0.5, reach: 1.8, heap_pieces: 4, burst_share: 0.3, burst_pieces: 10 }
    }
}

fn rubble_climb() -> f32 {
    0.3
}
fn rubble_push() -> f32 {
    0.25
}
fn revive_cooldown() -> f32 {
    60.0
}
fn repair_lockout() -> f32 {
    15.0
}
fn trunk_color() -> [f32; 3] {
    [0.33, 0.24, 0.16]
}

/// What a map generator does with a feature type.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeatureClass {
    #[default]
    Tree,
    Rock,
}

/// How a feature type is drawn (procedural low-poly meshes, see `view::flora`).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeatureShape {
    /// Stacked cones on a short trunk.
    #[default]
    Pine,
    /// A round crown on a trunk.
    Broadleaf,
    /// A low round crown, no trunk.
    Bush,
    /// A lumpy stone.
    Rock,
}

/// One kind of weather (`rules.json: weather`), chosen in the lobby. The first group of numbers
/// changes the fight (multipliers, 1 = no change); the rest is only how it looks.
#[derive(Deserialize, Clone, Debug)]
pub struct WeatherDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub desc: String,
    /// Vision range of every unit.
    #[serde(default = "one")]
    pub vision: f32,
    /// Binocular range.
    #[serde(default = "one")]
    pub binoculars: f32,
    /// Radar range (every level).
    #[serde(default = "one")]
    pub radar: f32,
    /// Spotting delay (`spot_time`, `spot_time_moving`): above 1 units take longer to make out.
    #[serde(default = "one")]
    pub spotting: f32,
    /// Weapon spread.
    #[serde(default = "one")]
    pub spread: f32,
    /// Top speed of land units.
    #[serde(default = "one")]
    pub speed: f32,
    /// View: how deep units' tracks are drawn, and how many seconds they take to fade.
    #[serde(default = "one")]
    pub tracks: f32,
    #[serde(default = "track_secs")]
    pub track_secs: f32,
    /// View: sky (`view::sky::SKIES` id; empty = the map's), light of the sun (x), distance over
    /// which the haze thickens (0 = the normal far haze).
    #[serde(default)]
    pub sky: String,
    #[serde(default = "one")]
    pub light: f32,
    #[serde(default)]
    pub haze: f32,
    /// View: rain, snowfall and ground fog (0-1), wind (0-1: slants rain and snow), wet ground
    /// (darker, shinier) and snow cover on the ground (0-1).
    #[serde(default)]
    pub rain: f32,
    #[serde(default)]
    pub snow: f32,
    #[serde(default)]
    pub fog: f32,
    #[serde(default)]
    pub wind: f32,
    #[serde(default)]
    pub wet: f32,
    #[serde(default)]
    pub cover: f32,
}

fn track_secs() -> f32 {
    90.0
}

impl WeatherDef {
    pub fn clear() -> WeatherDef {
        serde_json::from_str(r#"{"id": "clear", "name": "Clear"}"#).unwrap()
    }
}

/// The weather list of the built-in rules.json (for presets made before weather existed).
fn builtin_weather() -> Vec<WeatherDef> {
    let v: serde_json::Value = serde_json::from_slice(include_bytes!("../assets/data/rules.json")).unwrap_or_default();
    v.get("weather").and_then(|w| serde_json::from_value(w.clone()).ok()).unwrap_or_else(|| vec![WeatherDef::clear()])
}

/// A reclaimable map feature type: a tree or a rock (`rules.json: features`).
#[derive(Deserialize, Clone, Debug)]
pub struct FeatureDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub class: FeatureClass,
    #[serde(default)]
    pub shape: FeatureShape,
    /// What reclaiming it gives.
    #[serde(default)]
    pub mass: f32,
    #[serde(default)]
    pub energy: f32,
    /// Scale of the model (1 = a pine about 3 units tall, a rock about 1 unit across).
    #[serde(default = "one")]
    pub size: f32,
    /// Foliage or stone colour.
    pub color: [f32; 3],
    #[serde(default = "trunk_color")]
    pub trunk: [f32; 3],
    /// How often the map generator picks it among the features of its class.
    #[serde(default = "one")]
    pub weight: f32,
    /// Weapon damage that destroys it; 0 = a default for its shape and size (see `max_hp`).
    #[serde(default)]
    pub hp: f32,
    /// Share of a shot's damage it soaks up when the shot passes through it (cover);
    /// leave it out for a default by shape (see `cover`).
    #[serde(default)]
    pub cover: Option<f32>,
}

impl FeatureDef {
    /// Footprint radius on the ground: reclaim reach and the spacing of brushes and the generator.
    pub fn radius(&self) -> f32 {
        self.size
            * match self.shape {
                FeatureShape::Pine => 0.8,
                FeatureShape::Broadleaf => 1.1,
                FeatureShape::Bush => 0.6,
                FeatureShape::Rock => 0.9,
            }
    }
    /// Height of the model (it blocks sight up to there).
    pub fn height(&self) -> f32 {
        self.size
            * match self.shape {
                FeatureShape::Pine => 3.1,
                FeatureShape::Broadleaf => 2.8,
                FeatureShape::Bush => 0.75,
                FeatureShape::Rock => 0.6,
            }
    }
    /// Hit points at the map's scale 1.
    pub fn max_hp(&self) -> f32 {
        if self.hp > 0.0 {
            return self.hp;
        }
        self.size
            * match self.shape {
                FeatureShape::Pine => 80.0,
                FeatureShape::Broadleaf => 110.0,
                FeatureShape::Bush => 20.0,
                FeatureShape::Rock => 400.0,
            }
    }
    /// Share of the damage of a shot passing through that it takes instead of what is behind it.
    pub fn cover(&self) -> f32 {
        self.cover
            .unwrap_or(match self.shape {
                FeatureShape::Pine => 0.3,
                FeatureShape::Broadleaf => 0.35,
                FeatureShape::Bush => 0.15,
                FeatureShape::Rock => 0.65,
            })
            .clamp(0.0, 1.0)
    }
    /// Reclaim work in mass units (energy comes `reclaim_energy_factor` times faster than mass).
    pub fn work(&self, rules: &Rules) -> f32 {
        self.mass + self.energy / rules.reclaim_energy_factor.max(0.01)
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct Blast {
    pub damage: f32,
    pub radius: f32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Rules {
    pub gravity: f32,
    pub start_mass: f32,
    pub start_energy: f32,
    pub wreck_mass_fraction: f32,
    /// Most wrecks lying on the map at once (the oldest are removed beyond it); 0 = no limit,
    /// wrecks only ever go by being reclaimed or destroyed.
    pub max_wrecks: usize,
    /// Blasts and shots shove wrecks and debris (never destroyed by weapons): speed gained per
    /// damage, divided by the square root of the mass still in it. 0: they never move.
    #[serde(default = "rubble_push")]
    pub rubble_push: f32,
    /// With "Rubble blocks paths" on, land units still cross rubble on ground gentler than this (rise per
    /// world unit across a cell, same measure as the 0.85 limit of steep ground): only rubble on steeper
    /// cells stops them. 0 = rubble always blocks.
    #[serde(default = "rubble_climb")]
    pub rubble_climb: f32,
    /// Seconds before the wreck of a revived unit (or of an unfinished revival site) can be revived again.
    #[serde(default = "revive_cooldown")]
    pub revive_cooldown: f32,
    /// Buildings dropping pieces of debris when hit hard or destroyed.
    #[serde(default)]
    pub debris: DebrisRules,
    /// A building's ruin that has been shot down ends as a rubble mound (`MoundRules`).
    #[serde(default)]
    pub mound: MoundRules,
    pub reclaim_rate: f32,
    pub repair_rate: f32,
    /// Seconds after taking damage during which a unit or building cannot be repaired (engineers and
    /// stations skip it; `sim::Hurt`). 0 = no lockout. The lobby option "Repair under fire" (`Game.repair_under_fire`)
    /// switches it off for a game.
    #[serde(default = "repair_lockout")]
    pub repair_lockout: f32,
    pub radar_fade_secs: f32,
    pub radar_los_height: f32,
    /// Eye height above a unit's top for vision; hills taller than that block the view.
    #[serde(default = "eye_height")]
    pub vision_los_height: f32,
    pub power_stall_pump_factor: f32,
    /// Mass pumps with `eco.ladder` climb these levels by themselves: (mass, energy upkeep) of one pump
    /// at level 1, 2, 3... Every pump of a player runs at the same level, the highest that
    /// `pump_ladder_share` of the energy left over (income minus other upkeep) pays for, a few of them
    /// one level higher with what remains. Empty = no ladder, pumps give their own `eco.mass`.
    #[serde(default)]
    pub pump_ladder: Vec<[f32; 2]>,
    /// Share of the energy surplus the ladder pumps may take; the rest stays for building.
    #[serde(default = "pump_share")]
    pub pump_ladder_share: f32,
    /// Capturing takes the target's build time times this, at the engineer's build power.
    #[serde(default = "one")]
    pub capture_time: f32,
    /// Share of the target's energy cost a capture uses up.
    #[serde(default = "capture_energy")]
    pub capture_energy: f32,
    /// Lobby option "infantry capture buildings" (`Game.infantry_capture`): seconds one
    /// infantryman takes to take a building over (n men take 1/n of it), free of energy.
    #[serde(default = "infantry_capture_secs")]
    pub infantry_capture_secs: f32,
    /// ... and an armed enemy unit within this distance of the building stops it.
    #[serde(default = "infantry_capture_guard")]
    pub infantry_capture_guard: f32,
    /// Idle infantry (and infantry on attack-move or patrol with nothing to shoot) take a
    /// capturable building by themselves when one is within this distance, no order needed.
    #[serde(default = "infantry_capture_reach")]
    pub infantry_capture_reach: f32,
    /// Seconds one man alone needs to take a factory (units with `seize_factories`, ordered only).
    #[serde(default = "infantry_factory_secs")]
    pub infantry_factory_secs: f32,
    /// Lobby option "infantry dig in" (`Game.dig_in`): seconds one infantryman takes to dig a
    /// trench piece under himself (n men in the same cell take 1/n of it), free.
    #[serde(default = "dig_in_secs")]
    pub dig_in_secs: f32,
    /// Seconds an unfinished building nobody works on takes to lose all its hit points and fall
    /// apart (0 = never).
    #[serde(default = "site_decay_secs")]
    pub site_decay_secs: f32,
    #[serde(default = "yes")]
    pub friendly_fire: bool,
    /// Ground units and ships without orders kite, give way and come back on their own (`sim::tactics`).
    #[serde(default = "yes")]
    pub tactics: bool,
    /// ... never further than this from where they stood.
    #[serde(default = "tactics_leash")]
    pub tactics_leash: f32,
    /// Armored units (category `armored`) take this share of a hit on their front, side or rear,
    /// blended by the angle the shot comes in at; the steeper a shell falls, the less the angle
    /// counts (straight down: 1). See `systems::armor_angle`.
    #[serde(default = "armor_front")]
    pub armor_front: f32,
    #[serde(default = "one")]
    pub armor_side: f32,
    #[serde(default = "armor_rear")]
    pub armor_rear: f32,
    // **Splash** (`rules.splash_direct` 0.4, `rules.splash_armored` 0.5, weapon `splash`): shell with blast radius does all
    // its damage to unit it hits directly; units it did not hit take `splash` of it at blast centre, fading linearly to
    // none at edge. `splash` defaults to `splash_direct` for `direct` weapons, 1 for artillery, bombs, missiles.
    // Armored units (not structures) take `splash_armored` of any splash, death blasts included. `--combattest` "Splash" line.
    /// Splash of direct-fire guns (weapons of kind `direct` without their own `splash`): the share
    /// of the shell's damage a unit it did not hit takes at the centre of the blast (fading to
    /// nothing at the edge). The unit hit directly always takes all of it.
    #[serde(default = "splash_direct")]
    pub splash_direct: f32,
    /// Armored units (category `armored`, not structures) take this share of any splash: shell
    /// blasts they were not hit by directly and death blasts.
    #[serde(default = "splash_armored")]
    pub splash_armored: f32,
    /// Switches for whole game features (the preset editor's "Switches" section).
    /// Engineers can level, raise and lower the ground.
    #[serde(default = "yes")]
    pub terraforming: bool,
    /// Heavy hits and blasts dig craters (their size: `crater_*`).
    #[serde(default = "yes")]
    pub craters: bool,
    /// Destroyed units leave wrecks.
    #[serde(default = "yes")]
    pub wrecks: bool,
    /// Hills block sight.
    #[serde(default = "yes")]
    pub sight_blocked_by_terrain: bool,
    /// Standing trees, rocks and wrecks block sight.
    #[serde(default = "yes")]
    pub sight_blocked_by_reclaimables: bool,
    /// Finished buildings block sight (their footprint, up to their height).
    #[serde(default = "yes")]
    pub sight_blocked_by_buildings: bool,
    /// Hills block radar.
    #[serde(default = "yes")]
    pub radar_blocked_by_terrain: bool,
    /// Counter-battery radar: a team's radar that has an artillery shell in flight in range finds
    /// the gun that fired it (it shows as a radar contact while its shells fly).
    #[serde(default = "yes")]
    pub counter_battery: bool,
    /// A remembered enemy building that was destroyed out of sight shows dimmed (SupCom style; view only).
    #[serde(default = "yes")]
    pub ghosts_show_destroyed: bool,
    /// Default of the lobby option "Rubble blocks paths" (`Game.rubble_blocks`) for this data set.
    #[serde(default = "yes")]
    pub rubble_blocks_paths: bool,
    /// AI engineers reclaim trees and rocks when short of resources.
    #[serde(default = "yes")]
    pub ai_reclaim: bool,
    /// Everything closer than this to a unit is seen, whatever stands in between.
    #[serde(default = "near_sight")]
    pub near_sight: f32,
    /// Spotting progress on a unit with a `spot_time` drains over this many seconds once the
    /// enemy has lost sight of it.
    #[serde(default = "spot_forget")]
    pub spot_forget: f32,
    /// Shell holes: depth = `crater_scale` x sqrt(damage); 0 switches craters off.
    #[serde(default = "crater_scale")]
    pub crater_scale: f32,
    /// Shelling never digs deeper than this below the original ground.
    #[serde(default = "crater_max_depth")]
    pub crater_max_depth: f32,
    /// Hits weaker than this leave no mark.
    #[serde(default = "crater_min_damage")]
    pub crater_min_damage: f32,
    /// Terraforming: height x vertices moved per second per point of build power.
    #[serde(default = "terraform_rate")]
    pub terraform_rate: f32,
    /// Energy per unit of height moved.
    #[serde(default = "terraform_energy")]
    pub terraform_energy: f32,
    /// Terraforming stays within this distance of the original ground.
    #[serde(default = "terraform_max")]
    pub terraform_max: f32,
    /// Control points mode: capture radius, seconds to take a point, score that wins
    /// (every held point gives one point per second).
    #[serde(default = "cp_radius")]
    pub cp_radius: f32,
    #[serde(default = "cp_capture_secs")]
    pub cp_capture_secs: f32,
    /// Points every team starts with unless the host picks another number in the lobby.
    #[serde(default = "cp_start_points", alias = "cp_score_limit")]
    pub cp_start_points: f32,
    /// Points lost per second for every control point the leading opponent holds more.
    #[serde(default = "cp_bleed")]
    pub cp_bleed: f32,
    /// Reclaiming trees and rocks: energy comes this many times faster than mass.
    #[serde(default = "reclaim_energy_factor")]
    pub reclaim_energy_factor: f32,
    /// Share of a shot's damage a wreck soaks up when the shot passes through it.
    #[serde(default = "wreck_cover")]
    pub wreck_cover: f32,
    /// Hit points of a unit's wreck, as a multiple of the unit's own: shells and blasts can destroy
    /// it (and its mass with it). Wrecks of buildings and pieces of debris cannot be destroyed.
    /// 0 = unit wrecks cannot be destroyed either.
    #[serde(default = "wreck_hp")]
    pub wreck_hp: f32,
    /// Hit points of a building's ruin (its wreck), as a multiple of the building's own: shells and
    /// blasts grind it down and it disappears with its mass. Debris pieces cannot be destroyed.
    /// 0 = ruins cannot be destroyed.
    #[serde(default = "ruin_hp")]
    pub ruin_hp: f32,
    /// Share of a tree's (not a bush's) or rock's hit points one blast must do to throw the tree down
    /// or shatter the rock (0 = never). A felled tree lies as a charred log, a rock as rubble: low (no
    /// sight blocking, little cover), still reclaimable, destroyed by further hits.
    #[serde(default = "tree_fall")]
    pub tree_fall: f32,
    /// Trees, rocks and wrecks closer than this to where a shot was fired give no cover from it
    /// (a unit fires over or around its own cover).
    #[serde(default = "cover_grace")]
    pub cover_grace: f32,
    /// Infantry: how far from where they were sent they look for cover.
    #[serde(default = "cover_search")]
    pub cover_search: f32,
    /// Infantry take cover from known armed enemies up to this far away.
    #[serde(default = "cover_threat_range")]
    pub cover_threat_range: f32,
    /// Infantry thrown out of a destroyed building lose this share of their hit points.
    #[serde(default = "garrison_eject_damage")]
    pub garrison_eject_damage: f32,
    /// Infantry holding a building deal this many times their `assault` damage to those storming it.
    #[serde(default = "garrison_defense")]
    pub garrison_defense: f32,
    /// Infantry inside a building take this share of every hit on it (their own armor applies).
    #[serde(default = "garrison_damage")]
    pub garrison_damage: f32,
    /// Infantry inside a building look from its roof: their vision and binocular range times this.
    #[serde(default = "garrison_vision")]
    pub garrison_vision: f32,
    /// Reclaimable trees and rocks maps can place.
    #[serde(default)]
    pub features: Vec<FeatureDef>,
    /// Weather the lobby can choose (`Game.weather` is an index into this list); presets without
    /// a list get the built-in one.
    #[serde(default = "builtin_weather")]
    pub weather: Vec<WeatherDef>,
    pub commander_death: Blast,
    pub damage_types: Vec<String>,
    pub armor: HashMap<String, HashMap<String, f32>>,
    pub player_colors: Vec<[f32; 3]>,
    pub neutral_color: [f32; 3],
    pub hostile_color: [f32; 3],
    /// armor index -> damage type index -> multiplier (built at load).
    #[serde(skip)]
    pub armor_table: Vec<Vec<f32>>,
    #[serde(skip)]
    pub armor_names: Vec<String>,
}

impl Rules {
    /// The weather of a game (`Game.weather`); clear when the index is beyond the list.
    pub fn weather_of(&self, k: u8) -> &WeatherDef {
        static CLEAR: std::sync::OnceLock<WeatherDef> = std::sync::OnceLock::new();
        self.weather.get(k as usize).unwrap_or_else(|| CLEAR.get_or_init(WeatherDef::clear))
    }
    /// Craters are dug at all.
    pub fn craters_on(&self) -> bool {
        self.craters && self.crater_scale > 0.0
    }
    // **Switches** (`rules.json`, form's "Switches" section): `terraforming`, `craters`, `wrecks`,
    // `sight_blocked_by_terrain`, `sight_blocked_by_reclaimables`, `sight_blocked_by_buildings`, `radar_blocked_by_terrain`, `counter_battery` (all default on),
    // `near_sight` (6: always seen within it). Lobby lists those switched off (`Rules::switched_off`).
    /// The game features this data switches off (for the lobby).
    pub fn switched_off(&self) -> Vec<&'static str> {
        let mut out = vec![];
        for (on, name) in [
            (self.terraforming, "terraforming"),
            (self.craters_on(), "craters"),
            (self.wrecks, "wrecks"),
            (self.sight_blocked_by_terrain, "hills blocking sight"),
            (self.sight_blocked_by_reclaimables, "trees, rocks and wrecks blocking sight"),
            (self.sight_blocked_by_buildings, "buildings blocking sight"),
            (self.radar_blocked_by_terrain, "hills blocking radar"),
            (self.counter_battery, "counter-battery radar"),
            (self.ghosts_show_destroyed, "dimming remembered buildings destroyed out of sight"),
            (self.ai_reclaim, "AI reclaiming trees and rocks"),
            (self.mound.enabled, "ruins shot down leaving rubble mounds"),
        ] {
            if !on {
                out.push(name);
            }
        }
        out
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Cost {
    pub mass: f32,
    pub energy: f32,
    pub time: f32,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MoveKind {
    #[default]
    None,
    Land,
    Hover,
    Plane,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Move {
    #[serde(default)]
    pub kind: MoveKind,
    #[serde(default)]
    pub speed: f32,
    #[serde(default)]
    pub reverse: f32,
    #[serde(default = "one")]
    pub accel: f32,
    /// Degrees per second.
    #[serde(default)]
    pub turn: f32,
    /// Land units: how fast the turn rate builds up and dies down, degrees per second squared (0: at once).
    /// Heavy walkers such as the commander swing round smoothly instead of snapping to the turn rate.
    #[serde(default)]
    pub turn_accel: f32,
    #[serde(default)]
    pub altitude: f32,
    // **Armoured carriers** (requested; Tavria and Slavuta are ZAZ cars, `built_by` land): T1 Tavria (`apc`: 220 hp
    // LightTank, fast 5.8, 4 slots, unarmed), T2 Slavuta (`apc_amph`: 300 hp LightTank, 5.2, 6 slots, amphibious, unarmed),
    // T2 Zaporozhets (`apc_heavy`, infantry fighting vehicle - БМП: 700 hp, `MediumTank`, slow 3.4, 8 slots, roof machine gun ~11 dps), T3 Hetman (`apc_heavy3`, heavy БМП, its "evolution" as separate T3 unit -
    // mobile units do not upgrade in place: close to Zaporozhets but little dearer (330 mass / 4000 energy), 750 hp MediumTank,
    // reactive armor 4 x 0.75 like Maul, twin machine gun ~15 dps). Zone AI uses them (`Role::Carrier`) to ferry infantry to its attacking army. `move.amphibious: true` (land units only): also floats over water of any
    // depth, on surface (`map.surface`), at full speed. `map.blocked` marks such
    // cells `map::OCC_DEEP` (other land units treat them as blocked; `passable_for`, `find_path(.., amph, ..)`);
    // `--combattest` carrier and "River" lines
    // (alone: `LR_TEST=apc`).
    /// Land units only: also floats over water of any depth (on its surface, at full speed).
    #[serde(default)]
    pub amphibious: bool,
    /// Land units only: a ship. It sails on water deep enough for amphibious units (`map::OCC_DEEP`
    /// cells) and nowhere else, on the surface.
    #[serde(default)]
    pub naval: bool,
}

// **Drones** (unit JSON `drone: {unit, cooldown, leash}`; T3 Recon / Strike Drone Operator): the unit keeps one
// drone of type `unit` (`spawned`, never built) in the air near it (`systems::drones`, `sim::Bay` on the operator,
// `sim::Tether` on the drone). A drone shot down, jammed or spent comes back `cooldown` seconds later. The drone
// stays within `leash` of its operator: idle, a recon drone hovers ahead of it and backs off from known anti-air,
// a strike drone waits beside it and flies at the operator's target (attack order) or the nearest known enemy
// within the leash, preferring armour. Orders given to a drone are kept within the leash. Without its operator a
// drone falls. With `capacity` the operator holds a limited stock (`Bay.used` launched and not yet restored), like
// missile rounds: one comes back per `recharge` s for `recharge_mass` mass, and none launches while the stock is empty.
/// A drone a unit carries and keeps in the air near it.
#[derive(Deserialize, Clone, Debug)]
pub struct DroneDef {
    /// Unit type of the drone.
    pub unit: String,
    /// Seconds until a new drone is ready after the last one is lost.
    #[serde(default = "drone_cooldown")]
    pub cooldown: f32,
    /// How far from its operator the drone may fly.
    #[serde(default = "drone_leash")]
    pub leash: f32,
    /// Drones the unit can launch before its stock is spent (each launch uses one, like a missile round;
    /// 0 = unlimited). Spent ones come back one at a time, every `recharge` seconds.
    #[serde(default)]
    pub capacity: u16,
    /// Seconds to make ready one spent drone (counted while the stock is below `capacity`).
    #[serde(default)]
    pub recharge: f32,
    /// Mass one recharged drone costs, paid as a flow over `recharge` (slowed by a mass stall).
    #[serde(default)]
    pub recharge_mass: f32,
    #[serde(skip)]
    pub def: DefId,
}
fn drone_cooldown() -> f32 {
    40.0
}
fn drone_leash() -> f32 {
    100.0
}

// **Electronic warfare** (unit JSON `jammer: {radius, time}`, radar towers Mk2 / Mk3): enemy drones (category
// `drone`: recon and strike drones, Dove) inside the radius of a working jammer (finished, switched on, its side not
// out of power) lose their link: after `time` seconds in it they fall (`sim::Jam` counts up, drains outside at the
// same rate). Not every drone is caught: `success` is the share of drones a jammer can bring down at all. Which
// drones get through is fixed per (drone, jammer) pair (`jam_roll`), so a drone that slips past one jammer keeps
// slipping past it, and the outcome is the same on every machine and after rollback. Mk2: 55 / 1.5 s / 85 %, Mk3:
// 80 / 0.6 s / 90 %. Cruise missiles fly on their own and are not jammed.
/// Brings down enemy drones near it.
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct JammerDef {
    pub radius: f32,
    /// Seconds a drone survives inside the radius.
    pub time: f32,
    /// Share of enemy drones this jammer can bring down (0..1, default 1).
    #[serde(default = "one")]
    pub success: f32,
}

// **Decoys** (unit JSON `decoys: {unit, count, radius, cooldown}`, Radar Tower Mk3): the building keeps `count`
// false radar echoes (`spawned` units of type `unit`, `UnitDef::is_decoy`: a land unit with `decoy: true`) wandering
// within `radius` of it, one more every `cooldown` seconds while fewer. Enemy radar shows them like any unit and
// guns that shoot radar contacts fire at them; nothing ever hits them (shots and blasts pass, `Cen::decoy`), and a
// team that gets one in sight sees there is nothing there (`visibility` clears its radar bit). They vanish when the
// building stops working.
/// False radar echoes a building puts out.
#[derive(Deserialize, Clone, Debug)]
pub struct DecoyDef {
    pub unit: String,
    pub count: u8,
    pub radius: f32,
    #[serde(default = "decoy_cooldown")]
    pub cooldown: f32,
    #[serde(skip)]
    pub def: DefId,
}
fn decoy_cooldown() -> f32 {
    15.0
}

// **Satellite uplink** (unit JSON `satellite: {vision}`, T4 experimental, built by Mk3 engineers): while it works
// (finished, switched on, its side not out of power) its team has every enemy unit on radar wherever it is (no
// line of sight; stealth 3 infantry still never shows) and sees everything within `vision` of every enemy
// commander (`visibility`; fog view: `intel::update_intel`).
/// Radar over the whole map and sight around enemy commanders.
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct SatelliteDef {
    pub vision: f32,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Eco {
    #[serde(default)]
    pub mass: f32,
    #[serde(default)]
    pub energy: f32,
    #[serde(default)]
    pub upkeep: f32,
    #[serde(default)]
    pub store_mass: f32,
    #[serde(default)]
    pub store_energy: f32,
    /// A mass pump that follows `Rules.pump_ladder`: its own `mass` and `upkeep` only describe level 1
    /// (for the AI and the info panel), the game picks the level from the energy there is (`systems::income`).
    #[serde(default)]
    pub ladder: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct BuildCap {
    pub rate: f32,
    #[serde(default)]
    pub range: f32,
    /// Build categories this unit can construct (matched against `built_by`).
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default = "one_u8")]
    pub tier: u8,
    /// Engineering station: immobile, assists everything in range on its own.
    #[serde(default)]
    pub station: bool,
    /// Scavenger: cannot build or assist; reclaims wrecks and revives them for its owner.
    #[serde(default)]
    pub scavenger: bool,
    /// Also revives wrecks as working units (a builder that does not give up building): `revive_speed`
    /// multiplies its work on a revival site, `revive_bonus` is the share of the unit counted as built
    /// before any work, on top of what the wreck holds (so the rest costs less).
    #[serde(default)]
    pub revive: bool,
    #[serde(default = "one_f32")]
    pub revive_speed: f32,
    #[serde(default)]
    pub revive_bonus: f32,
}

/// Binoculars: a narrow view cone that reaches much further than the unit's vision. It scans
/// around the way the unit faces (all round from a building's roof) and locks onto the enemy
/// it finds, or turns to a known contact in range, and follows it.
#[derive(Deserialize, Clone, Debug)]
pub struct BinocularsDef {
    pub range: f32,
    /// Full width of the cone (degrees).
    #[serde(default = "binocular_angle")]
    pub angle: f32,
    /// How fast it turns (degrees per second); scanning goes at half that.
    #[serde(default = "binocular_turn")]
    pub turn: f32,
    /// With nothing to look at it scans this far (degrees) to either side of where the unit faces.
    #[serde(default = "binocular_scan")]
    pub scan: f32,
}

/// A unit that carries other units.
#[derive(Deserialize, Clone, Debug)]
pub struct TransportDef {
    /// Cargo slots (a unit takes `cargo` slots, 1 unless its JSON says otherwise).
    pub capacity: u8,
    /// A building infantry occupy: their vision and binocular range times this instead of
    /// `rules.garrison_vision` (a watch tower).
    #[serde(default)]
    pub vision: Option<f32>,
}

// **Conversion** (Insurgence, unit JSON `convert: {group}` on a structure): a builder with the def in its build list
// picks an existing building (a neutral house, an own slum) instead of ground. The building turns into the variant of
// the group whose `footprint` equals the building's (`Defs::convert_variant`): same place, same cells, its model stays
// (`sim::Disguise` remembers what it was: size, hit box and looks come from that), then it is "built" like any
// site. Only the first (smallest, lowest tier) variant of a group is in a builder's list; factories upgrade in place (`upgrade`) to higher tiers of the same size. Needs a garrison (`transport` block)
// that is neutral or its own, empty of enemies. Details at `sim::convert_ok`.
/// What a conversion makes of a building.
#[derive(Deserialize, Clone, Debug)]
pub struct ConvertDef {
    /// Variants of one function (workshop, generator...) share a group; the size picks which one.
    pub group: String,
}

/// A field work (sandbags, a trench piece): a structure that is cover rather than a target.
/// Shots fly through it and lose its `cover` share to it, units walk and drive over it, nobody
/// aims at it unless ordered to, and blasts wear it down like anything else.
#[derive(Deserialize, Clone, Debug)]
pub struct FieldworkDef {
    /// Share of a shot's damage it takes instead of what it shelters.
    pub cover: f32,
    /// A trench: the ground of its cell is dug this much below the original ground (and stays so
    /// when the trench is gone). It shelters the infantry standing in it, from every side.
    /// 0 = a wall: it covers whatever enemy shots have to fly through it to reach.
    #[serde(default)]
    pub dig: f32,
}

// **Mines** (unit JSON `mine`, a structure: T2 AT Mine, T1 AP Mine): laid only with a circle order (`hud::mine_spots`,
// a click gives `hud::MINE_CIRCLE`, a drag widens it, the wheel sets the density), on cells marked `map::OCC_MINE`
// together with `clear` cells all round (`sim::stamp_mine`): units cross them, nothing else can be built there. Mines
// lie where they are put (`sim::snap` leaves them off the grid) and may sit in each other's ring: the circle scatters
// them at random, default spacing just above the blast `radius` (no chain), wheel down = denser; a mine that goes off
// sets off every mine within its `radius` (`systems::mines`), chain. Never on radar
// (`stealth` 3), made out only from within `sight` (sappers: twice that), after `spot_time` (1 s). `systems::mines` sets one off when an enemy of the
// `targets` class (`vehicles`: every ground unit but infantry; `infantry`: infantry only) has its hit box within
// `trigger` of it: that unit takes all `damage`, others within `radius` a fading `splash` share, and the mine is
// gone. A team that has once spotted a mine keeps it in `sim::Known` and its units of that class path round it
// (`locomotion`, `mine_avoid`). Engineers and scavengers (`Cen::engineer`) never set off a mine their team sees:
// idle or working ones walk up to visible enemy mines in build range and defuse them (`Order::Reclaim`, taking
// `defuse` seconds at build rate 10), and an area reclaim clears visible mines in its circle first (`think`,
// `mine_to_defuse`). Mines are no targets (`Cen::mine`), shots fly over them, the AI neither lays nor attacks them.
/// An anti-tank or anti-personnel mine (see the comment above).
#[derive(Deserialize, Clone, Debug)]
pub struct MineDef {
    /// Damage to the unit that sets it off.
    pub damage: f32,
    #[serde(default = "ap_type")]
    pub damage_type: String,
    #[serde(skip)]
    pub dtype: usize,
    /// "vehicles" (ground units other than infantry) or "infantry".
    #[serde(default = "vehicles")]
    pub targets: String,
    /// Distance from its centre to a unit's hit box that sets it off.
    pub trigger: f32,
    /// Blast radius around the mine for everyone else (0 = only the unit that set it off).
    #[serde(default)]
    pub radius: f32,
    /// Share of `damage` the blast does to the others, fading towards `radius`.
    #[serde(default)]
    pub splash: f32,
    /// Cells around it in which nothing can be built (another mine neither).
    #[serde(default = "one_i32")]
    pub clear: i32,
    /// Enemies make it out only from this close (sappers from twice as far; `rules.near_sight` does not
    /// apply), after its `spot_time`.
    #[serde(default = "five")]
    pub sight: f32,
    /// Seconds a builder of build rate 10 takes to defuse it.
    #[serde(default = "five")]
    pub defuse: f32,
    #[serde(skip)]
    pub infantry: bool,
}
fn ap_type() -> String {
    "AP".into()
}
fn vehicles() -> String {
    "vehicles".into()
}
fn one_i32() -> i32 {
    1
}
fn five() -> f32 {
    5.0
}

/// Explosive reactive armor: tiles that go off when a missile (an anti-tank guided missile, say)
/// hits, taking most of its damage. Each hit uses up one charge; a unit repaired to full health
/// gets all of them back.
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct ReactiveDef {
    pub charges: u8,
    /// Share of a missile hit's damage a charge stops (0 - 1).
    pub block: f32,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WeaponKind {
    /// Flat ballistic shot, needs line of fire.
    Direct,
    /// Low ballistic arc.
    Arc,
    /// High ballistic arc (mortars, howitzers).
    HighArc,
    Missile,
    Bomb,
}

#[derive(Deserialize, Clone, Debug)]
pub struct TurretDef {
    /// Degrees per second.
    pub yaw_speed: f32,
    pub pitch_speed: f32,
    #[serde(default)]
    pub yaw_bone: Option<String>,
    #[serde(default)]
    pub pitch_bone: Option<String>,
    #[serde(default)]
    pub muzzle_bone: Option<String>,
}

fn land_only() -> Vec<String> {
    vec!["land".into()]
}
fn salvo_delay() -> f32 {
    0.1
}
fn spread() -> f32 {
    0.3
}
fn normal() -> String {
    "Normal".into()
}

#[derive(Deserialize, Clone, Debug)]
pub struct WeaponDef {
    pub name: String,
    /// Sound of a shot, one of `sim::SOUNDS` ("cannon", "mg", "artillery", "missile", "bomb"); empty = by weapon kind.
    #[serde(default)]
    pub sound: String,
    pub damage: f32,
    #[serde(default = "normal")]
    pub damage_type: String,
    /// Blast radius, 0 = direct hits only. The unit hit directly takes all the damage, others
    /// around `splash` of it at the centre, fading to none at the edge.
    #[serde(default)]
    pub radius: f32,
    /// Share of the damage the blast does to units not hit directly (at its centre). None = by
    /// kind: `rules.splash_direct` for direct-fire guns, all of it for artillery, bombs and missiles.
    #[serde(default)]
    pub splash: Option<f32>,
    #[serde(skip)]
    pub splash_share: f32,
    pub range: f32,
    #[serde(default)]
    pub min_range: f32,
    pub reload: f32,
    /// Muzzle velocity.
    pub speed: f32,
    pub kind: WeaponKind,
    #[serde(default = "one_u8")]
    pub salvo: u8,
    #[serde(default = "salvo_delay")]
    pub salvo_delay: f32,
    /// Random dispersion in degrees.
    #[serde(default = "spread")]
    pub spread: f32,
    /// Seconds the gun must stay on target before it fires.
    #[serde(default)]
    pub aim_time: f32,
    /// Seconds the unit stays put after each shot (mortars). A weapon with a hold also fires
    /// only while its unit stands still, so a moving order is never frozen by a passing target,
    /// and its `aim_time` only counts from the moment the unit stands still.
    #[serde(default)]
    pub hold: f32,
    /// Rounds the weapon carries (each projectile counts, a salvo of 4 uses 4); it falls silent
    /// when they are spent. 0 = unlimited.
    #[serde(default)]
    pub ammo: u16,
    /// Seconds to rearm one spent round (SupCom tactical missile style: one at a time, paid as a
    /// flow of `rearm_mass` over that time, slowed by a mass stall). 0 = never rearmed.
    #[serde(default)]
    pub rearm: f32,
    /// Mass one rearmed round costs.
    #[serde(default)]
    pub rearm_mass: f32,
    /// None = fixed forward weapon (the whole unit has to face the target).
    #[serde(default)]
    pub turret: Option<TurretDef>,
    #[serde(default)]
    pub muzzle_bone: Option<String>,
    #[serde(default = "land_only")]
    pub targets: Vec<String>,
    /// Missile turn rate, degrees per second.
    #[serde(default)]
    pub turn_rate: f32,
    /// Missiles: launch elevation in degrees (90 = straight up, like a cold-launched SAM); 0 = a low 20 degrees.
    #[serde(default)]
    pub launch_pitch: f32,
    /// Sniper rifle: a hit on a building with enemy infantry inside harms one of them and leaves
    /// the building alone; the weapon never shoots at buildings without enemy riders.
    #[serde(default)]
    pub snipe: bool,
    /// Suicide drone: firing launches the unit itself at the target as a homing missile (a
    /// straight dive from where it flies) and removes it, without a wreck or death blast.
    #[serde(default)]
    pub suicide: bool,
    /// Target priority: "armored" shoots units of category `armored` (tanks) first, "infantry" shoots
    /// infantry first; otherwise (or when none is in range) the nearest enemy.
    #[serde(default)]
    pub prefer: String,
    #[serde(skip)]
    pub dtype: usize,
    #[serde(skip)]
    pub hits_land: bool,
    #[serde(skip)]
    pub hits_air: bool,
}

impl WeaponDef {
    /// A machine gun: small-arms direct fire with no set-up hold. Its unit fires on the move.
    pub fn is_machine_gun(&self) -> bool {
        self.damage_type == "SmallArms" && self.kind == WeaponKind::Direct && self.hold <= 0.0 && !self.snipe
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum ColorSpec {
    /// "team", "light" (pale team colour), "dark", "metal".
    Name(String),
    Rgb([f32; 3]),
}

#[derive(Deserialize, Clone, Debug)]
pub struct BoxDef {
    pub pos: [f32; 3],
    pub size: [f32; 3],
    pub color: ColorSpec,
    /// Degrees per second around the vertical axis.
    #[serde(default)]
    pub spin: Option<f32>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct SpinDef {
    pub bone: String,
    pub axis: [f32; 3],
    pub speed: f32,
}

// **Model scale**: mod's own models (UEX/ULX/UXA/UBX: tanks, trooper/commander,
// buggy, radar car, delivery boy, windmill, solar, heavy battery, HMG/gauss turrets) use 2.5x blueprint's
// `UniformScale`, sizes and footprints to match; buggy enlarged further x1.75 on request. Our own models
// (`art/`) are made in world units at `scale` 1, at sizes replaced stock models had been enlarged to
// (engineers about length of their tier's tanks). Civilian map buildings doubled
// on request (Mining Town 5x; box models, sizes and footprints too: house takes 2x2
// cells). Towns are dense: one free cell (street ~1.5 tanks wide) between footprints, never touching
// (footprints block movement) - editor's `add_settlements` packs lots nearest town centre, `osm_map.py`
// places with `margin=1`.
/// Either a glTF mesh (with optional textures) or a list of coloured boxes.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct ModelDef {
    #[serde(default)]
    pub mesh: Option<String>,
    #[serde(default)]
    pub albedo: Option<String>,
    #[serde(default)]
    pub team_mask: Option<String>,
    #[serde(default)]
    pub normal: Option<String>,
    #[serde(default = "one")]
    pub scale: f32,
    /// Multiplier on the albedo texture's colours. The mod's textures are dark (default 2.1);
    /// textures painted for this game (`tools/blend.py`) use 1.
    #[serde(default = "albedo_brightness")]
    pub brightness: f32,
    #[serde(default)]
    pub spin: Vec<SpinDef>,
    #[serde(default)]
    pub boxes: Vec<BoxDef>,
    /// A low-poly version of the model with its own textures, drawn at low and medium building detail
    /// (`Settings::building_detail` below 2, `view::models::ModelCache::low_poly`).
    #[serde(default)]
    pub mesh_low: Option<String>,
    #[serde(default)]
    pub albedo_low: Option<String>,
    #[serde(default)]
    pub team_mask_low: Option<String>,
}

impl ModelDef {
    /// The mesh, albedo and team mask paths of the full or (when `low` and there is one) the low-poly version.
    pub fn paths(&self, low: bool) -> (Option<&String>, Option<&String>, Option<&String>) {
        if low && self.mesh_low.is_some() {
            (self.mesh_low.as_ref(), self.albedo_low.as_ref(), self.team_mask_low.as_ref())
        } else {
            (self.mesh.as_ref(), self.albedo.as_ref(), self.team_mask.as_ref())
        }
    }
}

// **Icons**: `icon: {shape, glyphs, no_tier}` plus one vertical tick per tier under body (SupCom style);
// loader rejects two units with same icon (playable factions only; map buildings share icons by kind). Shapes: land (diamond), bot, air (triangle), structure
// (square), factory (wide block), commander, civilian. Glyphs: plus = direct fire, dot = artillery,
// arc = anti-air, chevron = missile (anti-air, drones), line = anti-tank missile, ring = scout, wave = radar, eng (wrench; beside second glyph it sits on left), mass (funnel), bolt, store (tray under a
// stored resource), cargo (transports), frame, bar, mine (disc with prongs: mines), land / tri (outlines of what factory builds).
/// Strategic icon: a base shape plus overlaid glyphs; the tier adds pips underneath.
/// Every unit must have a unique combination (checked at load).
#[derive(Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconDef {
    pub shape: String,
    #[serde(default)]
    pub glyphs: Vec<String>,
    /// Leave the tier ticks out (storage buildings and the like, as in SupCom).
    #[serde(default)]
    pub no_tier: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct UnitDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub desc: String,
    // **Tiers**: `tier` on unit, `build.tier` on builder. Factories and pumps upgrade in place (`upgrade`).
    // Assignment follows mod's blueprint TechLevel where it differs from Basic (engineers, factories, pumps,
    // gunship, solar); mod's all-T1 custom land roster was spread out: T1 Buggy/Trooper/Pike/MBFAG/
    // radar car, T2 Overtaker/Dragoon/Robin, T3 Bohdana (Overtaker moved from T1 on request; Crony moved to T1 on request). Change `tier` in JSON to move unit.
    // Our own additions (not in mod; reuse trooper model): T2 AT Trooper (guided missile) and
    // SAM Trooper (homing AA missile). Also ours: Radar Tower Mk2/Mk3 (lattice masts), UC-02R/03R mobile radars
    // (radar car mesh with raised dish / radome), T3 Swift airdrop transport plane (winged cargo plane with turboprops, real `plane`: 2x Stork speed, 8 slots like Stork; moved from T2 on request; see **Airdrops**). T3 Cyclone interceptor (stealth fighter model, stealth 2, own
    // T3 radar 80 so it finds stealthed aircraft) and T3 Phalanx Railgun Battery (own model, own T3 radar 120). (A T1 Flak Trooper existed and was removed on request.)
    // Mobile anti-air beyond T1 MBFAG (requested; no T3 SAM trooper, only T2 one): T2 Hailstorm
    // (`flak_carrier`, Dragoon mesh + twin flak guns, airburst flak, air only) and T3 Skylance (`mobile_sam`, Robin mesh + missile box, own level-2
    // radar, heavy homing missile, air only). `--combattest` air: 2 Hornets beat MBFAG and narrowly Hailstorm, Skylance downs both.
    // T1 Porter interceptor weakened on request (damage 25 -> 22, turn 85 -> 80) so T2 Harrier fighter-bombers
    // beat as many Porters (`--combattest` air: 1v1 to 4v4, all won), while 3 Porters (same mass) still beat 2 Harriers.
    #[serde(default)]
    pub tier: u8,
    pub hp: f32,
    /// Hit points it heals by itself per second (troopers), up to `hp`. 0 = none.
    #[serde(default)]
    pub regen: f32,
    pub armor: String,
    pub cost: Cost,
    /// Collision box: width (x), height (y), length (z).
    pub size: [f32; 3],
    /// What shots and blasts hit: a box turning with the unit, width (x), height (y), length (z),
    /// standing on the unit's base and centred on it, measured from the model (gun barrels left out).
    /// Absent = `size`.
    #[serde(default)]
    pub hit_box: Option<[f32; 3]>,
    /// Structures: side length in grid cells.
    #[serde(default)]
    pub footprint: i32,
    #[serde(default, rename = "move")]
    pub mv: Move,
    #[serde(default)]
    pub vision: f32,
    /// Seconds an enemy team must have it in view before it counts as seen, while it keeps still
    /// and holds its fire (0 = at once). Closer than `rules.near_sight` it is seen at once.
    #[serde(default)]
    pub spot_time: f32,
    /// The same while it moves or has fired within its reload time.
    #[serde(default)]
    pub spot_time_moving: f32,
    /// A long, narrow view cone on top of `vision` (infantry spotters).
    #[serde(default)]
    pub binoculars: Option<BinocularsDef>,
    /// Radar range against unstealthed units (radar level 1).
    #[serde(default)]
    pub radar: f32,
    /// Level 2 radar range: also finds stealth level 1 units.
    #[serde(default)]
    pub radar2: f32,
    /// Level 3 radar range: also finds stealth level 2 units.
    #[serde(default)]
    pub radar3: f32,
    /// Radar stealth level: shows only on radar of a higher level (within that level's range).
    /// 3 = never on radar (infantry); it has to be seen.
    #[serde(default)]
    pub stealth: u8,
    /// Old form of `stealth: 3` (kept so older presets still load).
    #[serde(default)]
    pub radar_stealth: bool,
    #[serde(default)]
    pub eco: Eco,
    #[serde(default)]
    pub build: Option<BuildCap>,
    /// Build category ("land", "air", "structure"...). None = cannot be built by anyone.
    #[serde(default)]
    pub built_by: Option<String>,
    #[serde(default = "yes")]
    pub buildable: bool,
    #[serde(default)]
    pub needs_deposit: bool,
    #[serde(default)]
    pub upgrade: Option<String>,
    #[serde(default)]
    pub weapons: Vec<WeaponDef>,
    pub model: ModelDef,
    pub icon: IconDef,
    #[serde(default)]
    pub portrait: Option<String>,
    #[serde(default)]
    pub death: Option<Blast>,
    #[serde(default = "yes")]
    pub wreck: bool,
    #[serde(default)]
    pub categories: Vec<String>,
    /// Carries land units (transport plane, APC).
    #[serde(default)]
    pub transport: Option<TransportDef>,
    /// Slots this unit takes in a transport; 0 = cannot be carried.
    #[serde(default = "one_u8")]
    pub cargo: u8,
    /// Infantry: close-quarters damage per second when storming an occupied building or holding
    /// one against those storming it. 0 = cannot storm buildings.
    #[serde(default)]
    pub assault: f32,
    /// Sandbags, trenches: cover that is built (see `FieldworkDef`).
    #[serde(default)]
    pub fieldwork: Option<FieldworkDef>,
    /// Explosive reactive armor (see `ReactiveDef`).
    #[serde(default)]
    pub reactive: Option<ReactiveDef>,
    /// A mine (see `MineDef`).
    #[serde(default)]
    pub mine: Option<MineDef>,
    /// Sound played when the unit is selected (one of `view::sound::UI_SOUNDS`); empty = by role.
    #[serde(default)]
    pub select_sound: String,
    /// Structures: built on a shore, of any steepness (naval factory): its footprint takes both
    /// ground and water deep enough for ships (`sim::can_place`).
    #[serde(default)]
    pub shore: bool,
    /// The drone it keeps in the air (see `DroneDef`).
    #[serde(default)]
    pub drone: Option<DroneDef>,
    /// Brings down enemy drones near it (see `JammerDef`).
    #[serde(default)]
    pub jammer: Option<JammerDef>,
    /// False radar echoes it puts out (see `DecoyDef`).
    #[serde(default)]
    pub decoys: Option<DecoyDef>,
    /// A false radar echo (see `DecoyDef`): never hit, never seen.
    #[serde(default)]
    pub decoy: bool,
    /// Radar over the whole map (see `SatelliteDef`).
    #[serde(default)]
    pub satellite: Option<SatelliteDef>,
    /// Insurgence: this building is not built from the ground but fitted into an existing building
    /// of the right size (see `ConvertDef`).
    #[serde(default)]
    pub convert: Option<ConvertDef>,
    /// Shown to every other side as the building it was converted from (`sim::Disguise`): never an
    /// automatic target, like any neutral building (shots at it still land when it is ordered).
    #[serde(default)]
    pub covert: bool,
    /// Infantry that can also capture factories when ordered to (`sim::can_seize_def`; Insurgence). Slower than other
    /// buildings (`Rules.infantry_factory_secs` per man); the factory comes over empty, with the former owner's list.
    #[serde(default)]
    pub seize_factories: bool,

    #[serde(skip)]
    pub idx: DefId,
    #[serde(skip)]
    pub faction: u8,
    #[serde(skip)]
    pub upgrade_id: Option<DefId>,
    #[serde(skip)]
    pub armor_id: usize,
    /// What this unit can build, resolved from categories and tiers.
    #[serde(skip)]
    pub builds: Vec<DefId>,
    /// Some unit's drone or some building's decoy: it is made by that unit, never built, and the
    /// AI leaves it alone.
    #[serde(skip)]
    pub spawned: bool,
    /// Categories `infantry`, `armored`, `drone` (bits `CAT_*`), worked out at load: hot paths test
    /// them for every candidate, and a string compare over `categories` showed up there.
    #[serde(skip)]
    pub cat_bits: u8,
}

pub const CAT_INFANTRY: u8 = 1;
pub const CAT_ARMORED: u8 = 2;
pub const CAT_DRONE: u8 = 4;

impl UnitDef {
    pub fn is_structure(&self) -> bool {
        self.mv.kind == MoveKind::None
    }
    pub fn is_air(&self) -> bool {
        matches!(self.mv.kind, MoveKind::Plane | MoveKind::Hover)
    }
    pub fn is_plane(&self) -> bool {
        self.mv.kind == MoveKind::Plane
    }
    /// A ship (`move.naval`).
    pub fn is_naval(&self) -> bool {
        self.mv.naval && self.mv.kind == MoveKind::Land
    }
    /// How it gets about on the occupancy grid (`map::WAY_LAND`, `WAY_AMPH`, `WAY_SEA`).
    pub fn way(&self) -> u8 {
        if self.is_naval() {
            crate::map::WAY_SEA
        } else if self.mv.amphibious {
            crate::map::WAY_AMPH
        } else {
            crate::map::WAY_LAND
        }
    }
    /// Stands on the water's surface rather than the bottom (amphibious units, ships).
    pub fn floats(&self) -> bool {
        self.mv.amphibious || self.is_naval()
    }
    /// A drone (category `drone`): radar towers with a `jammer` bring it down.
    pub fn is_drone(&self) -> bool {
        self.cat_bits & CAT_DRONE != 0
    }
    /// A false radar echo (`decoy`).
    pub fn is_decoy(&self) -> bool {
        self.decoy && !self.is_structure()
    }
    pub fn is_factory(&self) -> bool {
        self.is_structure() && self.build.as_ref().map_or(false, |b| !b.categories.is_empty())
    }
    pub fn is_station(&self) -> bool {
        self.build.as_ref().map_or(false, |b| b.station)
    }
    /// Mobile constructor (engineer, commander).
    pub fn is_engineer(&self) -> bool {
        !self.is_structure() && self.build.as_ref().map_or(false, |b| !b.categories.is_empty())
    }
    pub fn is_scavenger(&self) -> bool {
        self.build.as_ref().map_or(false, |b| b.scavenger)
    }
    /// Scavenger, or a builder with `build.revive`: may revive wrecks.
    pub fn can_revive(&self) -> bool {
        self.build.as_ref().map_or(false, |b| b.scavenger || b.revive)
    }
    pub fn revive_speed(&self) -> f32 {
        self.build.as_ref().map_or(1.0, |b| if b.revive { b.revive_speed } else { 1.0 })
    }
    pub fn revive_bonus(&self) -> f32 {
        self.build.as_ref().map_or(0.0, |b| if b.revive { b.revive_bonus } else { 0.0 })
    }
    pub fn can_assist(&self) -> bool {
        self.is_engineer() || self.is_station()
    }
    pub fn build_rate(&self) -> f32 {
        self.build.as_ref().map_or(0.0, |b| b.rate)
    }
    pub fn build_range(&self) -> f32 {
        self.build.as_ref().map_or(0.0, |b| b.range)
    }
    pub fn radius(&self) -> f32 {
        if self.footprint > 0 {
            self.footprint as f32 * crate::map::CELL * 0.5
        } else {
            self.size[0].max(self.size[2]) * 0.5
        }
    }
    pub fn height(&self) -> f32 {
        self.size[1]
    }
    /// How much of its bounding volume a building fills, 0.1-1: its footprint (mean side of the hit box) against its
    /// height, to the power 1.5. Squat buildings are 1; a windmill (thin, 3.8 across for 9.7 high) about 0.25. Decides
    /// how much rubble a ruin leaves (`rules.mound`, `sim::systems::ruins`).
    pub fn bulk(&self) -> f32 {
        let hb = self.hit_box();
        let side = (hb[0].max(0.1) * hb[2].max(0.1)).sqrt();
        (side / hb[1].max(0.1)).clamp(0.1, 1.0).powf(1.5)
    }
    /// The box shots and blasts hit: width, height, length (`hit_box`, else `size`).
    pub fn hit_box(&self) -> [f32; 3] {
        self.hit_box.unwrap_or(self.size)
    }
    // **Radar levels and stealth**: unit has up to three radar ranges, `radar` (level 1), `radar2`, `radar3`, and a
    // `stealth` level 0-3 (`radar_stealth: true` is old form of 3). Radar of level L finds stealth below L, so a
    // unit of stealth s shows within `UnitDef::radar_vs(s)` = largest range of levels above s; stealth 3
    // (infantry) never shows. T2 aircraft (Harrier, Hornet, Stork), T3 Swift and operator drones are stealth 1, Delivery Boy 2. Radar
    // towers T1 160 / T2 250+160 / T3 360+250+150 (upgrade in place, U), mobile radars UC-01R/02R/03R; build cost
    // rises ~4x and upkeep ~3x per tier. Faust SAM's own radar is level 2. Rings drawn per level
    // (blue, violet, orange); fog shows furthest reach. `--combattest` prints radar-vs-stealth matrix. Vision needs it too and is also blocked by standing trees, rocks and wrecks and by finished buildings
    // (`sim::sight_block` -> `map::SightBlock`: per-cell blocker height plus building standing there; `map.sight_line`;
    // end cells never block, nor building viewer looks out of or at, so garrisons see from roof). Within 6
    // units everything is seen. Fog view (`intel.rs`) uses same blockers.
    /// How far its radar finds a unit of this stealth level (0 = none): the largest range among
    /// the radar levels above it.
    pub fn radar_vs(&self, stealth: u8) -> f32 {
        let r = [self.radar, self.radar2, self.radar3];
        r.iter().skip(stealth as usize).fold(0.0, |a, b| a.max(*b))
    }
    /// Its furthest radar range (against unstealthed units).
    pub fn radar_reach(&self) -> f32 {
        self.radar_vs(0)
    }
    pub fn has_radar(&self) -> bool {
        self.radar_reach() > 0.0
    }
    /// The highest radar level it has (0 = no radar).
    pub fn radar_level(&self) -> u8 {
        [self.radar, self.radar2, self.radar3].iter().rposition(|r| *r > 0.0).map_or(0, |i| i as u8 + 1)
    }
    pub fn armed(&self) -> bool {
        !self.weapons.is_empty()
    }
    pub fn max_range(&self) -> f32 {
        self.weapons.iter().map(|w| w.range).fold(0.0, f32::max)
    }
    pub fn has_category(&self, c: &str) -> bool {
        self.categories.iter().any(|x| x == c)
    }
    /// Foot soldiers (category "infantry"): they take cover and can occupy buildings.
    pub fn is_infantry(&self) -> bool {
        self.cat_bits & CAT_INFANTRY != 0
    }
    /// Tanks and other heavy vehicles (category "armored"): what cannons go for first.
    pub fn is_armored(&self) -> bool {
        self.cat_bits & CAT_ARMORED != 0
    }
    /// A building infantry can occupy and fire from (a structure with a `transport` block).
    pub fn is_garrison(&self) -> bool {
        self.is_structure() && self.transport.is_some()
    }
    /// How much further infantry inside this building see (vision and binoculars).
    pub fn roof_vision(&self, rules: &Rules) -> f32 {
        self.transport.as_ref().and_then(|t| t.vision).filter(|v| *v > 0.0).unwrap_or(rules.garrison_vision)
    }
    /// Built cover (sandbags, a trench piece), see `FieldworkDef`.
    pub fn is_fieldwork(&self) -> bool {
        self.fieldwork.is_some() && self.is_structure()
    }
    /// A mine (`MineDef`).
    pub fn is_mine(&self) -> bool {
        self.mine.is_some() && self.is_structure()
    }
    /// Does mine `self` go off under a unit of type `o`?
    pub fn mine_hits(&self, o: &UnitDef) -> bool {
        self.mine.as_ref().is_some_and(|m| !o.is_structure() && !o.is_air() && !o.is_decoy() && !o.is_naval() && o.is_infantry() == m.infantry)
    }
    /// Cover share and dug depth of a field work.
    pub fn work(&self) -> Option<(f32, f32)> {
        self.fieldwork.as_ref().filter(|_| self.is_structure()).map(|f| (f.cover.clamp(0.0, 1.0), f.dig.max(0.0)))
    }
}

#[derive(Deserialize)]
struct FactionFile {
    id: String,
    name: String,
    #[serde(default)]
    playable: bool,
    #[serde(default)]
    commander: Option<String>,
    /// Units that come with the commander at the start (a car beside him).
    #[serde(default)]
    start_units: Vec<String>,
    /// The side is not beaten by losing its commander: it fights on until it has nothing left.
    #[serde(default)]
    last_stand: bool,
    /// A last stand side with this many units and buildings left or fewer starts the countdown to its defeat ...
    #[serde(default = "twenty")]
    last_stand_units: u32,
    /// ... which runs this many seconds and stops if it climbs back above that number.
    #[serde(default = "two_minutes")]
    last_stand_secs: f32,
    /// Work in progress: the lobby marks it and the AIs do not play it.
    #[serde(default)]
    experimental: bool,
    /// Extra share of mass its builders get out of what they reclaim (0.5 = half as much again); see `Faction::reclaim_mult`.
    #[serde(default)]
    reclaim_bonus: f32,
    units: Vec<UnitDef>,
}

#[derive(Clone, Debug)]
pub struct Faction {
    pub id: String,
    pub name: String,
    pub playable: bool,
    pub commander: Option<DefId>,
    pub units: Vec<DefId>,
    /// Units that start beside the commander.
    pub start_units: Vec<DefId>,
    /// Losing the commander does not end the side (`sim::victory`).
    pub last_stand: bool,
    pub last_stand_units: u32,
    pub last_stand_secs: f32,
    /// The AIs cannot play it.
    pub experimental: bool,
    /// Extra share of reclaimed mass (faction JSON `reclaim_bonus`).
    pub reclaim_bonus: f32,
}

impl Faction {
    /// What reclaimed mass is multiplied by. For a wreck or a standing building (`wreck` true) never so much that it
    /// gives back more than the thing cost: it holds `wreck_mass_fraction` of the cost, so building, destroying and
    /// reclaiming it can never make mass. Trees and rocks do not come back, so they get the whole bonus.
    pub fn reclaim_mult(&self, rules: &Rules, wreck: bool) -> f32 {
        let m = 1.0 + self.reclaim_bonus.max(0.0);
        if wreck && rules.wreck_mass_fraction > 0.0 {
            m.min(1.0 / rules.wreck_mass_fraction).max(1.0)
        } else {
            m
        }
    }
}

/// The text of every data file of one data set (the built-in data or a preset). This is what
/// `Defs` is built from, what a preset is on disk, and what the host sends to the other players.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct DataPack {
    /// Name of the preset; empty for the built-in data.
    pub name: String,
    pub rules: String,
    /// (file name, text) of every faction file, in file-name order.
    pub factions: Vec<(String, String)>,
    /// Asset files the data refers to that the standard game does not have: (path below `assets`, content).
    #[serde(default)]
    pub files: Vec<(String, Vec<u8>)>,
}

/// Folder below `assets/data` that holds the presets shipped with the game, one sub-folder each.
pub fn presets_dir(root: &Path) -> PathBuf {
    root.join("data/presets")
}

/// The player's own presets (made in the preset editor, or kept from a host's game), in the user
/// folder so they survive a new version. A preset here hides a shipped one of the same name.
pub fn user_presets_dir() -> PathBuf {
    crate::settings::base_dir().join("presets")
}

/// The player's own maps (premade maps kept from a host's game), in the user folder.
pub fn user_maps_dir() -> PathBuf {
    crate::settings::base_dir().join("maps")
}

/// Folder of a premade map: the player's own copy if there is one, else the one shipped in `assets/maps`.
pub fn map_dir(name: &str) -> PathBuf {
    let name = split_map(name).0;
    let own = user_maps_dir().join(name);
    if own.join("map.json").exists() { own } else { asset_root().join("maps").join(name) }
}

/// A lobby map entry is a folder name, or `folder#k` for variant k of a map that has several
/// (`MapData::variant`): the folder and the variant.
pub fn split_map(name: &str) -> (&str, Option<usize>) {
    match name.rsplit_once('#') {
        Some((folder, k)) if k.parse::<usize>().is_ok() => (folder, k.parse().ok()),
        _ => (name, None),
    }
}

/// Loads a lobby map entry (see `split_map`): the map of that variant, ready to play.
pub fn load_map(name: &str) -> Result<crate::map::MapData, String> {
    let (_, variant) = split_map(name);
    let m = crate::map::MapData::load(&map_dir(name))?;
    Ok(match variant {
        Some(k) => m.variant(k),
        None => m,
    })
}

/// The premade maps as the lobby lists them: one entry per map, with the number of players it takes.
/// A map that has several variants (`MapData::variant`) is listed once, as its variant with the most
/// starts (`folder#k`); a game with fewer players leaves slots empty and `MapData::adapt` drops the
/// deposits of those starts, so the smaller variants are not offered as maps of their own.
pub fn map_entries(root: &Path) -> Vec<(String, usize)> {
    let mut out = vec![];
    for name in crate::map::MapData::list(root) {
        let counts = crate::map::MapData::start_counts(&map_dir(&name));
        if counts.len() > 1 {
            // The first of equal counts wins (`max_by_key` would take the last).
            let (k, c) = counts.iter().enumerate().fold((0, 0), |best, (k, c)| if *c > best.1 { (k, *c) } else { best });
            out.push((format!("{name}#{k}"), c));
        } else {
            out.push((name, counts.first().copied().unwrap_or(0)));
        }
    }
    out
}

/// A name that is safe as a folder name.
pub fn clean_name(name: &str) -> String {
    name.trim().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(32).collect::<String>().trim().to_string()
}

/// A path below `assets` that a data pack may bring along: model and picture files only, in the
/// folders the game keeps them in, with plain names (no `..`, nothing hidden, nothing absolute).
pub fn safe_asset_path(p: &str) -> bool {
    let parts: Vec<&str> = p.split('/').collect();
    let ext = p.rsplit('.').next().unwrap_or("");
    parts.len() >= 2
        && ["models", "icons"].contains(&parts[0])
        && ["glb", "png"].contains(&ext)
        && parts.iter().all(|s| !s.is_empty() && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
}

impl DataPack {
    /// Reads `rules.json` and `factions/*.json` from a data folder.
    pub fn read(dir: &Path, name: &str) -> Result<DataPack, String> {
        let rules_path = dir.join("rules.json");
        let rules = std::fs::read_to_string(&rules_path).map_err(|e| format!("{}: {e}", rules_path.display()))?;
        let fdir = dir.join("factions");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&fdir)
            .map_err(|e| format!("{}: {e}", fdir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().map_or(false, |x| x == "json"))
            .collect();
        files.sort();
        let mut factions = vec![];
        for f in files {
            let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            factions.push((f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), text));
        }
        Ok(DataPack { name: name.to_string(), rules, factions, files: vec![] })
    }

    /// The built-in data (`assets/data`).
    pub fn builtin(root: &Path) -> Result<DataPack, String> {
        DataPack::read(&root.join("data"), "")
    }

    /// A preset by name; the empty name is the built-in data.
    pub fn preset(root: &Path, name: &str) -> Result<DataPack, String> {
        if name.is_empty() {
            DataPack::builtin(root)
        } else {
            let own = user_presets_dir().join(name);
            DataPack::read(&if own.join("rules.json").exists() { own } else { presets_dir(root).join(name) }, name)
        }
    }

    /// Whether a preset of that name exists, the player's own or a shipped one.
    pub fn exists(root: &Path, name: &str) -> bool {
        user_presets_dir().join(name).join("rules.json").exists() || presets_dir(root).join(name).join("rules.json").exists()
    }

    /// Names of the presets on disk (the player's own and the shipped ones).
    pub fn list(root: &Path) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for dir in [user_presets_dir(), presets_dir(root)] {
            if let Ok(rd) = std::fs::read_dir(dir) {
                out.extend(rd.filter_map(|e| e.ok()).filter(|e| e.path().join("rules.json").exists()).filter_map(|e| e.file_name().into_string().ok()));
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Writes the pack as preset `self.name` in the user folder (replacing what is there).
    pub fn save(&self) -> Result<(), String> {
        let name = clean_name(&self.name);
        if name.is_empty() {
            return Err("A preset needs a name (letters, digits, spaces, - and _).".into());
        }
        let dir = user_presets_dir().join(&name);
        let fdir = dir.join("factions");
        std::fs::create_dir_all(&fdir).map_err(|e| format!("{}: {e}", fdir.display()))?;
        std::fs::write(dir.join("rules.json"), &self.rules).map_err(|e| e.to_string())?;
        // Faction files that are no longer part of the pack go away.
        if let Ok(rd) = std::fs::read_dir(&fdir) {
            for e in rd.filter_map(|e| e.ok()) {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.ends_with(".json") && !self.factions.iter().any(|f| f.0 == n) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        for (n, text) in &self.factions {
            if !n.ends_with(".json") || n.contains(['/', '\\']) {
                return Err(format!("bad faction file name '{n}'"));
            }
            std::fs::write(fdir.join(n), text).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn delete(root: &Path, name: &str) -> Result<(), String> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err("The built-in data cannot be deleted.".into());
        }
        // The player's own copy goes first (a shipped preset of that name shows again); a shipped one can be deleted too.
        let own = user_presets_dir().join(&name);
        let dir = if own.exists() { own } else { presets_dir(root).join(&name) };
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
    }

    /// Adds the asset files this data needs that `standard` (the built-in data) does not refer to,
    /// so players without them can still show the units. Big or odd files are left out.
    pub fn attach_assets(&mut self, root: &Path, defs: &Defs, standard: &Defs) {
        let known = standard.asset_paths();
        let mut total = 0usize;
        self.files.clear();
        for p in defs.asset_paths() {
            if known.contains(&p) || !safe_asset_path(&p) || self.files.iter().any(|f| f.0 == p) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(root.join(&p)) {
                if bytes.len() <= 8 << 20 && total + bytes.len() <= 40 << 20 {
                    total += bytes.len();
                    self.files.push((p, bytes));
                }
            }
        }
    }

    /// Stores the asset files that came with the pack where the game looks for them. Files that
    /// already exist are never replaced. Returns how many were written.
    pub fn store_assets(&self, root: &Path) -> usize {
        let mut n = 0;
        for (p, bytes) in &self.files {
            let path = root.join(p);
            if !safe_asset_path(p) || path.exists() || bytes.len() > 8 << 20 {
                continue;
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&path, bytes).is_ok() {
                n += 1;
            }
        }
        n
    }
}

#[derive(Resource, Clone)]
pub struct Defs {
    pub rules: Rules,
    pub units: Vec<UnitDef>,
    pub by_name: HashMap<String, DefId>,
    pub factions: Vec<Faction>,
    /// Feature type id -> index into `rules.features`.
    pub feature_by_name: HashMap<String, u16>,
    /// Hash of all data files; host and clients must match.
    pub hash: u64,
    /// The files this was built from.
    pub pack: Arc<DataPack>,
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= *b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

/// A preset, a host's data (`S2C::Start`) or a replay can be a saved copy of older data: give
/// every unit whose id also exists in `standard` (the built-in data) that unit's current visuals
/// (`model`, `portrait`, `icon`), so it shows an update's new models and portraits even though it
/// was saved before the update. Kept as the pack had it: a unit whose own visuals use an asset
/// path `standard` does not (custom art it brought along, see `attach_assets`/`store_assets`).
/// Visuals only, never anything the simulation reads (stats, `size`/`hit_box`; weapon
/// `turret`/`muzzle_bone` are bone names into the mesh, but belong to `WeaponDef`, which this
/// never touches).
fn use_standard_visuals(units: &mut [UnitDef], standard: &Defs) {
    let known = standard.asset_paths();
    for u in units.iter_mut() {
        let Some(&sid) = standard.by_name.get(&u.id) else { continue };
        let custom = [&u.model.mesh, &u.model.albedo, &u.model.team_mask, &u.model.normal, &u.model.mesh_low, &u.model.albedo_low, &u.model.team_mask_low, &u.portrait]
            .into_iter()
            .flatten()
            .any(|p| !known.contains(p));
        if custom {
            continue;
        }
        let s = standard.get(sid);
        u.model = s.model.clone();
        u.portrait = s.portrait.clone();
        u.icon = s.icon.clone();
    }
}

impl Defs {
    pub fn get(&self, id: DefId) -> &UnitDef {
        &self.units[id as usize]
    }
    pub fn id(&self, name: &str) -> Option<DefId> {
        self.by_name.get(name).copied()
    }
    /// The field work infantry dig under themselves (`Order::DigIn`): the smallest structure with a
    /// `fieldwork.dig` (a trench piece), of the digger's faction when it has one.
    pub fn dig_in_work(&self, faction: u8) -> Option<DefId> {
        let best = |own: bool| {
            self.units.iter().filter(|d| d.footprint > 0 && d.work().is_some_and(|w| w.1 > 0.0) && (!own || d.faction == faction)).min_by_key(|d| (d.footprint, d.idx)).map(|d| d.idx)
        };
        best(true).or_else(|| best(false))
    }
    /// Feature type by id.
    pub fn feature_id(&self, name: &str) -> Option<u16> {
        self.feature_by_name.get(name).copied()
    }
    pub fn armor_mult(&self, dtype: usize, armor: usize) -> f32 {
        self.rules.armor_table.get(armor).and_then(|r| r.get(dtype)).copied().unwrap_or(1.0)
    }
    /// The variant of `d`'s conversion group that fits a building of `footprint` cells a side.
    pub fn convert_variant(&self, d: DefId, footprint: i32) -> Option<DefId> {
        let g = &self.get(d).convert.as_ref()?.group;
        let f = self.get(d).faction;
        // The exact size, else the biggest one that is not bigger than the building (odd sizes of buildings that are not houses).
        self.units.iter().filter(|u| u.faction == f && u.footprint <= footprint && u.convert.as_ref().is_some_and(|c| c.group == *g)).max_by_key(|u| (u.footprint, std::cmp::Reverse(u.tier))).map(|u| u.idx)
    }

    pub fn playable_factions(&self) -> Vec<usize> {
        (0..self.factions.len()).filter(|i| self.factions[*i].playable).collect()
    }

    /// Every asset file the units refer to (models, textures, portraits), as paths below `assets`.
    pub fn asset_paths(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for u in &self.units {
            for p in [&u.model.mesh, &u.model.albedo, &u.model.team_mask, &u.model.normal, &u.model.mesh_low, &u.model.albedo_low, &u.model.team_mask_low, &u.portrait].into_iter().flatten() {
                if !out.contains(p) {
                    out.push(p.clone());
                }
            }
        }
        out
    }

    /// The built-in game data in `assets/data`.
    pub fn load(root: &Path) -> Result<Defs, String> {
        Defs::from_pack(DataPack::builtin(root)?)
    }

    /// A preset by name (empty = built-in).
    pub fn load_preset(root: &Path, name: &str) -> Result<Defs, String> {
        Defs::from_pack(DataPack::preset(root, name)?)
    }

    pub fn from_pack(pack: DataPack) -> Result<Defs, String> {
        let mut hash = 0xcbf29ce484222325u64;
        let text = &pack.rules;
        fnv(&mut hash, text.as_bytes());
        let mut rules: Rules = serde_json::from_str(text).map_err(|e| format!("rules.json: {e}"))?;
        let mut armor_names: Vec<String> = rules.armor.keys().cloned().collect();
        armor_names.sort();
        rules.armor_table = armor_names
            .iter()
            .map(|a| rules.damage_types.iter().map(|d| rules.armor[a].get(d).copied().unwrap_or(1.0)).collect())
            .collect();
        rules.armor_names = armor_names;
        if rules.player_colors.is_empty() || rules.damage_types.is_empty() {
            return Err("rules.json: player_colors and damage_types must not be empty".into());
        }
        let mut feature_by_name = HashMap::new();
        for (k, f) in rules.features.iter().enumerate() {
            if feature_by_name.insert(f.id.clone(), k as u16).is_some() {
                return Err(format!("rules.json: duplicate feature id '{}'", f.id));
            }
            if !(f.mass >= 0.0 && f.energy >= 0.0 && f.size > 0.0 && f.weight >= 0.0) {
                return Err(format!("rules.json: feature '{}' needs mass, energy and weight >= 0 and size > 0", f.id));
            }
        }
        if rules.features.len() >= u16::MAX as usize {
            return Err("rules.json: too many features".into());
        }

        let mut units: Vec<UnitDef> = vec![];
        let mut factions = vec![];
        let mut commanders = vec![];
        if pack.factions.is_empty() {
            return Err("no faction files".into());
        }
        for (fname, text) in &pack.factions {
            fnv(&mut hash, text.as_bytes());
            let ff: FactionFile = serde_json::from_str(text).map_err(|e| format!("{fname}: {e}"))?;
            let fi = factions.len() as u8;
            let mut ids = vec![];
            for mut u in ff.units {
                u.idx = units.len() as DefId;
                u.faction = fi;
                ids.push(u.idx);
                units.push(u);
            }
            commanders.push((ff.commander, ff.start_units));
            factions.push(Faction { id: ff.id, name: ff.name, playable: ff.playable, commander: None, units: ids, start_units: vec![], last_stand: ff.last_stand, last_stand_units: ff.last_stand_units, last_stand_secs: ff.last_stand_secs, experimental: ff.experimental, reclaim_bonus: ff.reclaim_bonus });
        }
        let mut by_name = HashMap::new();
        for u in &units {
            if by_name.insert(u.id.clone(), u.idx).is_some() {
                return Err(format!("duplicate unit id '{}'", u.id));
            }
        }
        for (fi, (c, start)) in commanders.into_iter().enumerate() {
            if let Some(c) = c {
                factions[fi].commander = Some(*by_name.get(&c).ok_or(format!("unknown commander '{c}'"))?);
            }
            for s in start {
                factions[fi].start_units.push(*by_name.get(&s).ok_or(format!("unknown start unit '{s}'"))?);
            }
        }
        // Resolve references.
        // Drones and decoys are made by the units that carry them, never built.
        let mut spawned: Vec<DefId> = vec![];
        for u in units.iter_mut() {
            if let Some(dr) = u.drone.as_mut() {
                dr.def = *by_name.get(&dr.unit).ok_or(format!("{}: unknown drone '{}'", u.id, dr.unit))?;
                spawned.push(dr.def);
            }
            if let Some(dc) = u.decoys.as_mut() {
                dc.def = *by_name.get(&dc.unit).ok_or(format!("{}: unknown decoy '{}'", u.id, dc.unit))?;
                spawned.push(dc.def);
            }
        }
        for d in spawned {
            units[d as usize].spawned = true;
        }
        for u in units.iter_mut() {
            u.cat_bits = [("infantry", CAT_INFANTRY), ("armored", CAT_ARMORED), ("drone", CAT_DRONE)]
                .iter()
                .filter(|(c, _)| u.has_category(c))
                .fold(0, |a, (_, b)| a | b);
        }
        let snapshot = units.clone();
        let mut icons: HashMap<(u8, IconDef, u8), String> = HashMap::new();
        for u in units.iter_mut() {
            u.armor_id = rules.armor_names.iter().position(|a| *a == u.armor).ok_or(format!("{}: unknown armor '{}'", u.id, u.armor))?;
            if let Some(up) = &u.upgrade {
                u.upgrade_id = Some(*by_name.get(up).ok_or(format!("{}: unknown upgrade '{up}'", u.id))?);
            }
            for w in u.weapons.iter_mut() {
                w.dtype = rules.damage_types.iter().position(|d| *d == w.damage_type).ok_or(format!("{}: unknown damage type '{}'", u.id, w.damage_type))?;
                w.hits_land = w.targets.iter().any(|t| t == "land");
                w.hits_air = w.targets.iter().any(|t| t == "air");
                w.splash_share = w.splash.unwrap_or(if w.kind == WeaponKind::Direct { rules.splash_direct } else { 1.0 }).max(0.0);
            }
            if let Some(b) = &u.build {
                u.builds = snapshot
                    .iter()
                    .filter(|o| o.faction == u.faction && o.buildable && o.tier <= b.tier)
                    .filter(|o| o.built_by.as_ref().map_or(false, |c| b.categories.contains(c)))
                    .filter(|o| o.convert.as_ref().map_or(true, |c| !snapshot.iter().any(|v| v.faction == o.faction && (v.footprint < o.footprint || (v.footprint == o.footprint && v.tier < o.tier)) && v.convert.as_ref().is_some_and(|x| x.group == c.group))))
                    .map(|o| o.idx)
                    .collect();
            }
            if u.radar_stealth && u.stealth == 0 {
                u.stealth = 3;
            }
            if !(u.hp > 0.0 && u.cost.time > 0.0) {
                return Err(format!("{}: hp and cost.time must be above 0", u.id));
            }
            if u.hit_box().iter().any(|x| !(*x > 0.0)) {
                return Err(format!("{}: hit_box (or size, without one) must be above 0 in every direction", u.id));
            }
            // An upgrade happens in place: the occupancy grid and the unit's components stay.
            if let Some(t) = u.upgrade_id.map(|t| &snapshot[t as usize]) {
                if !u.is_structure() || !t.is_structure() || t.footprint != u.footprint {
                    return Err(format!("{}: upgrade '{}' must be a structure with the same footprint", u.id, t.id));
                }
            }
            if u.stealth > 3 {
                return Err(format!("{}: stealth goes from 0 to 3", u.id));
            }
            if u.reactive.is_some_and(|r| !(0.0..=1.0).contains(&r.block)) {
                return Err(format!("{}: reactive armor block goes from 0 to 1", u.id));
            }
            if let Some(m) = u.mine.as_mut() {
                m.dtype = rules.damage_types.iter().position(|d| *d == m.damage_type).ok_or(format!("{}: unknown damage type '{}'", u.id, m.damage_type))?;
                m.infantry = match m.targets.as_str() {
                    "infantry" => true,
                    "vehicles" => false,
                    t => return Err(format!("{}: mine targets are \"vehicles\" or \"infantry\", not '{t}'", u.id)),
                };
                if u.mv.kind != MoveKind::None || u.footprint <= 0 || m.clear < 0 {
                    return Err(format!("{}: a mine is a structure with a footprint, and clear is 0 or more", u.id));
                }
            }
            if u.mv.amphibious && u.mv.kind != MoveKind::Land {
                return Err(format!("{}: only land units can be amphibious", u.id));
            }
            if u.mv.naval && (u.mv.kind != MoveKind::Land || u.mv.amphibious) {
                return Err(format!("{}: only land units that are not amphibious can be naval", u.id));
            }
            if u.drone.as_ref().is_some_and(|dr| snapshot[dr.def as usize].is_structure()) || u.decoys.as_ref().is_some_and(|dc| !snapshot[dc.def as usize].is_decoy()) {
                return Err(format!("{}: a drone must be a mobile unit, a decoy a mobile unit with \"decoy\": true", u.id));
            }
            if u.convert.as_ref().is_some_and(|c| c.group.is_empty() || !u.is_structure() || !u.covert) || (u.covert && u.convert.is_none()) {
                return Err(format!("{}: a conversion is a covert structure with a group", u.id));
            }
            if u.shore && !u.is_structure() {
                return Err(format!("{}: only structures are built on a shore", u.id));
            }
            if !u.is_structure() && u.footprint != 0 {
                return Err(format!("{}: mobile units must not have a footprint", u.id));
            }
            if u.is_structure() && u.footprint <= 0 {
                return Err(format!("{}: structures need a footprint", u.id));
            }
            // Playable units need telling apart; map buildings (non-playable factions) may share
            // an icon by kind (homes, civic buildings, industry).
            let playable_unit = factions.get(u.faction as usize).map_or(true, |f: &Faction| f.playable);
            if playable_unit {
                if let Some(other) = icons.insert((u.faction, u.icon.clone(), u.tier), u.id.clone()) {
                    return Err(format!("units '{}' and '{}' share the same strategic icon; every unit of a faction needs a unique one", other, u.id));
                }
            }
        }
        if units.len() >= DefId::MAX as usize {
            return Err("too many units".into());
        }
        // A side is defeated with its commander (and `Resign` kills it): every playable faction needs one.
        if let Some(f) = factions.iter().find(|f: &&Faction| f.playable && f.commander.is_none()) {
            return Err(format!("playable faction '{}' has no commander", f.id));
        }
        if !factions.iter().any(|f: &Faction| f.playable) {
            return Err("no playable faction".into());
        }
        // Built-in data (`pack.name` empty) has no standard to copy from, and this must not
        // recurse into loading itself.
        if !pack.name.is_empty() {
            if let Ok(standard) = Defs::load(&asset_root()) {
                use_standard_visuals(&mut units, &standard);
            }
        }
        Ok(Defs { rules, units, by_name, factions, feature_by_name, hash, pack: Arc::new(pack) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A saved copy of older data shows the current models; art it brought along stays its own.
    #[test]
    fn packs_take_standard_visuals() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let standard = Defs::from_pack(DataPack::builtin(&root).unwrap()).unwrap();
        let mut units = vec![standard.units[0].clone(), standard.units[1].clone()];
        units[0].model.mesh = standard.units[1].model.mesh.clone().or(Some("models/x.glb".into()));
        units[0].portrait = None;
        units[1].model.mesh = Some("models/custom_only_here.glb".into());
        use_standard_visuals(&mut units, &standard);
        assert_eq!(units[0].model.mesh, standard.units[0].model.mesh);
        assert_eq!(units[0].portrait, standard.units[0].portrait);
        assert_eq!(units[1].model.mesh.as_deref(), Some("models/custom_only_here.glb"));
    }

    /// The lobby lists every premade map once; a map with variants as the one with the most starts.
    #[test]
    fn lobby_lists_each_map_once() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let entries = map_entries(&root);
        let mut folders: Vec<&str> = entries.iter().map(|(e, _)| split_map(e).0).collect();
        let n = folders.len();
        folders.sort();
        folders.dedup();
        assert_eq!(n, folders.len(), "a map is listed twice: {entries:?}");
        for (e, count) in &entries {
            let most = crate::map::MapData::start_counts(&map_dir(e)).into_iter().max().unwrap_or(0);
            assert_eq!(*count, most, "{e} is not the variant with the most starts");
        }
        assert!(entries.iter().any(|(e, c)| split_map(e).0 == "jablonec" && *c == 8), "{entries:?}");
    }

    /// Every preset shipped in `assets/data/presets` loads and passes validation.
    #[test]
    fn presets_load() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        Defs::load(&root).expect("built-in data");
        let mut n = 0;
        for e in std::fs::read_dir(presets_dir(&root)).expect("presets folder") {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            Defs::load_preset(&root, &name).unwrap_or_else(|err| panic!("preset {name}: {err}"));
            n += 1;
        }
        assert!(n > 0);
    }
}
