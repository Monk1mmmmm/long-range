//! Long Range - game executable: window, main menu, lobby and the host/client session loop.
// Note: no `windows_subsystem = "windows"`: the console window carries the log, which is what
// people need when the game fails to start on their GPU (`longrange.exe > log.txt 2>&1`).

use bevy::prelude::*;
use bevy_egui::egui;
use longrange::ai::{Ai, AiKind, Ais, AI_KINDS};
use longrange::data::{asset_root, DataPack, Defs};
use longrange::i18n::tr;
use longrange::{tr, tx};
use longrange::map::*;
use longrange::net::*;
use longrange::netplay::{ClientSim, HostSim};
use longrange::replay::{self, Playback, Recorder, ReplayInfo, ReplayStart};
use longrange::sim::*;
use longrange::sim::Command;
use longrange::simrun::SimRun;
use longrange::view::{self, bench::Bench, terrain::MainCamera, LocalCommands, ViewState};

mod lobby;
mod menu;
mod presets;
mod selftest;
mod session;
use lobby::*;
// (Ours, not the Bevy prelude's: an explicit import outranks both globs.)
use lobby::Observer;
use menu::*;
use presets::*;
use selftest::*;
use session::*;

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Msaa::Off,
        Transform::from_xyz(0.0, 50.0, 50.0).looking_at(Vec3::ZERO, Vec3::Y),
        DistanceFog { color: Color::srgb(0.55, 0.62, 0.7), falloff: FogFalloff::Linear { start: 900.0, end: 4000.0 }, ..default() },
        MainCamera,
    ));
}

/// Developer aid: `LR_SHOT=<file.png>,<game seconds>[,<unit id>[,<camera distance>]]` saves one
/// screenshot of a running game and quits. With a unit id ("land_factory"), the local player's
/// units of that type are selected first, so the selection panel is in the picture. `esc` or `settings`
/// in that field opens the Esc menu or the settings window instead. A fifth field
/// `shore` points the camera at a steep shore near the map centre (water checks), `x:z` at that point.
#[allow(clippy::too_many_arguments)]
fn dev_screenshot(mut commands: Commands, game: Option<Res<Game>>, view: Option<ResMut<ViewState>>, defs: Res<Defs>, units: Query<&Unit>, time: Res<Time>, map: Option<Res<MapData>>, mut state: Local<(u8, f32)>, mut exit: MessageWriter<AppExit>) {
    static SPEC: std::sync::OnceLock<Option<(String, f32, String, f32)>> = std::sync::OnceLock::new();
    static SHORE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let shore = *SHORE.get_or_init(|| std::env::var("LR_SHOT").is_ok_and(|v| v.split(',').nth(4) == Some("shore")));
    // Or `x:z`, a point to look at.
    static AT: std::sync::OnceLock<Option<(f32, f32)>> = std::sync::OnceLock::new();
    let look = *AT.get_or_init(|| {
        let v = std::env::var("LR_SHOT").ok()?;
        let (x, z) = v.split(',').nth(4)?.split_once(':')?;
        Some((x.parse().ok()?, z.parse().ok()?))
    });
    let spec = SPEC.get_or_init(|| {
        let v = std::env::var("LR_SHOT").ok()?;
        let mut it = v.split(',');
        Some((it.next()?.to_string(), it.next().and_then(|s| s.parse().ok()).unwrap_or(5.0), it.next().unwrap_or("").to_string(), it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0)))
    });
    // `LR_SHOT=<file.png>,<seconds>,menu`: the main menu after that many seconds.
    if let (Some((path, at, select, _)), None) = (spec, &game) {
        if select == "menu" {
            match state.0 {
                0 if time.elapsed_secs() >= *at => {
                    commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path.clone()));
                    *state = (1, time.elapsed_secs());
                }
                1 if time.elapsed_secs() > state.1 + 1.0 => {
                    exit.write(AppExit::Success);
                }
                _ => {}
            }
            return;
        }
    }
    let (Some((path, at, select, dist)), Some(game), Some(mut view)) = (spec, game, view) else { return };
    match state.0 {
        0 if game.tick as f32 * DT >= *at => {
            if let Some(d) = defs.id(select) {
                view.sel = units.iter().filter(|u| u.owner == view.me && u.def == d).map(|u| u.id).collect();
            }
            // `esc` / `settings` open the in-game menu or its settings window instead of selecting.
            match select.as_str() {
                "esc" => view.menu_open = true,
                "settings" => view.settings_open = true,
                _ => {}
            }
            if *dist > 0.0 {
                view.cam_dist = *dist;
            }
            if let Some((x, z)) = look {
                view.cam_target = longrange::map::v2(x, z);
            }
            if let (true, Some(map)) = (shore, &map) {
                let (n, ny) = map.dims();
                let c = map.center();
                let wet = |x: usize, y: usize| map.vertex(x, y) < map.water_cell(x.min(n - 1), y.min(ny - 1));
                // A shore away from the border with high ground right behind it, so reflections show.
                let rise = |x: usize, y: usize| {
                    let mut h = f32::MIN;
                    for j in y.saturating_sub(4)..(y + 5).min(ny) {
                        for i in x.saturating_sub(4)..(x + 5).min(n) {
                            h = h.max(map.vertex(i, j));
                        }
                    }
                    h - map.water_cell(x, y)
                };
                let best = (8..ny.saturating_sub(8)).flat_map(|y| (8..n.saturating_sub(8)).map(move |x| (x, y))).filter(|&(x, y)| wet(x, y) != wet(x + 1, y + 1)).max_by(|a, b| {
                    let score = |p: (usize, usize)| rise(p.0, p.1).min(12.0) - (longrange::map::v2(p.0 as f32 * CELL, p.1 as f32 * CELL) - c).len() * 0.01;
                    score(*a).total_cmp(&score(*b))
                });
                if let Some((x, y)) = best {
                    view.cam_target = longrange::map::v2(x as f32 * CELL, y as f32 * CELL);
                }
            }
            *state = (1, time.elapsed_secs());
        }
        1 if time.elapsed_secs() > state.1 + 0.5 => {
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path.clone()));
            *state = (2, time.elapsed_secs());
        }
        2 if time.elapsed_secs() > state.1 + 1.5 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn fullscreen_toggle(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<longrange::settings::Settings>) {
    if keys.just_pressed(KeyCode::F11) {
        settings.fullscreen = !settings.fullscreen;
        settings.save();
    }
}

fn load_defs() -> Defs {
    // LR_PRESET=<name>: the headless tests play a data preset (assets/data/presets/<name>) instead of the built-in data.
    let loaded = match std::env::var("LR_PRESET") {
        Ok(name) => Defs::load_preset(&asset_root(), &name),
        Err(_) => Defs::load(&asset_root()),
    };
    match loaded {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Cannot load game data from {}: {e}", asset_root().display());
            std::process::exit(1);
        }
    }
}

/// Headless world with just the simulation.
fn headless(mut defs: Defs) -> App {
    // LR_TACTICS=0: units have no tactics of their own (`sim::tactics`), to compare.
    if std::env::var("LR_TACTICS").as_deref() == Ok("0") {
        defs.rules.tactics = false;
    }
    init_headless_pool();
    let mut app = App::new();
    app.insert_resource(defs);
    app.add_plugins(SimPlugin);
    app
}

#[derive(Resource)]
struct ClientAi(Option<Ai>, u32);

/// An AI playing a client's own player (testing): it thinks on the client's shown state and its
/// commands go the way a human's do (`ClientSim::issue`: predicted at once, sent to the host).
/// Runs at most once per shown tick (`last`).
fn client_ai(world: &mut World, ai: &mut Option<Ai>, last: &mut u32) -> Vec<Command> {
    use bevy::ecs::system::RunSystemOnce;
    let tick = world.resource::<Game>().tick;
    if tick == *last {
        return vec![];
    }
    *last = tick;
    let Some(a) = ai.take() else { return vec![] };
    world.insert_resource(Ais(vec![a]));
    let before = world.resource::<CommandQueue>().0.len();
    let _ = world.run_system_once(longrange::ai::ai_system);
    let cmds = world.resource_mut::<CommandQueue>().0.drain(before..).map(|(_, c)| c).collect();
    *ai = world.remove_resource::<Ais>().and_then(|mut a| a.0.pop());
    cmds
}

/// Developer aid: `--icons FILE.png` draws every strategic icon, order icon and mouse cursor
/// (at 64 and 32 px) into one picture.
fn icon_sheet(path: &str) {
    use longrange::view::{cursor, icons};
    let defs = load_defs();
    let orders = ["move", "attack_move", "patrol", "ground", "reclaim", "revive", "capture", "terraform", "load", "unload", "ferry", "assist", "stop", "pause", "resume", "repeat", "upgrade", "mass", "energy", "time", "power", "flag", "dig", "hold"];
    let (cell, cols) = (icons::ICON + 8, 12);
    let n0 = defs.units.len() + orders.len();
    let cur0 = (n0 + cols - 1) / cols * cols;
    let ncur = cursor::CursorKind::ALL.len();
    let n = cur0 + 2 * ncur;
    let rows = (n + cols - 1) / cols;
    let mut img = image::RgbaImage::from_pixel((cols * cell) as u32, (rows * cell) as u32, image::Rgba([40, 60, 45, 255]));
    let mut blit_sized = |k: usize, px: &[u8], tint: [f32; 3], size: usize| {
        let (ox, oy) = ((k % cols) * cell + 4, (k / cols) * cell + 4);
        for y in 0..size {
            for x in 0..size {
                let s = &px[(y * size + x) * 4..];
                let a = s[3] as f32 / 255.0;
                let dst = img.get_pixel_mut((ox + x) as u32, (oy + y) as u32);
                for c in 0..3 {
                    dst.0[c] = (dst.0[c] as f32 * (1.0 - a) + s[c] as f32 * tint[c] * a) as u8;
                }
            }
        }
    };
    for (k, d) in defs.units.iter().enumerate() {
        blit_sized(k, &icons::render(&d.icon, d.tier), [0.3, 0.6, 1.0], icons::ICON);
    }
    for (k, o) in orders.iter().enumerate() {
        blit_sized(defs.units.len() + k, &icons::render_order(o), icons::order_tint(o), icons::ICON);
    }
    for (k, c) in cursor::CursorKind::ALL.iter().enumerate() {
        blit_sized(cur0 + k, &c.pixels(64), [1.0, 1.0, 1.0], 64);
        blit_sized(cur0 + ncur + k, &c.pixels(32), [1.0, 1.0, 1.0], 32);
    }
    match img.save(path) {
        Ok(()) => println!("wrote {path}: {} unit icons in data order, {} order icons, then the {ncur} cursors at 64 and at 32 px", defs.units.len(), orders.len()),
        Err(e) => eprintln!("{path}: {e}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    longrange::update::cleanup();
    if args.iter().any(|a| a == "--editor") {
        return longrange::editor::run();
    }
    if args.iter().any(|a| a == "--selftest") {
        return selftest();
    }
    if args.iter().any(|a| a == "--combattest") {
        if std::env::var("LR_TEST").as_deref() == Ok("infantry") {
            return infantry_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("fieldworks") {
            return fieldwork_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("mines") {
            return mine_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("binoculars") {
            return binocular_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("air") {
            return air_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("turns") {
            return turn_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("aa") {
            return lead_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("tanks") {
            return tank_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("scavenger") {
            return scavenger_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("ferry") {
            return ferry_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("apc") {
            return apc_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("tactics") {
            return tactics_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("newunits") {
            return new_unit_tests(&load_defs());
        }
        if std::env::var("LR_TEST").as_deref() == Ok("insurgence") {
            return insurgence_tests(&load_defs());
        }
        return combattest();
    }
    if args.iter().any(|a| a == "--nettest") {
        return nettest();
    }
    if let Some(k) = args.iter().position(|a| a == "--replaytest") {
        return replaytest(args.get(k + 1).map_or("", |s| s.as_str()));
    }
    if let Some(k) = args.iter().position(|a| a == "--ground") {
        // Every ground texture side by side, with its measured average colour.
        let out = args.get(k + 1).map_or("ground.png", |s| s.as_str());
        for g in longrange::surface::KINDS {
            let m = view::surface::measured_color(g.id);
            println!("{:<13} table {:.2?}  measured [{:.2}, {:.2}, {:.2}]", g.id, g.color, m[0], m[1], m[2]);
        }
        match view::surface::ground_sheet(std::path::Path::new(out)) {
            Ok(()) => println!("wrote {out}"),
            Err(e) => eprintln!("failed: {e}"),
        }
        return;
    }
    if let Some(k) = args.iter().position(|a| a == "--skies") {
        return longrange::view::sky::preview_sheet(args.get(k + 1).map_or("skies.png", |s| s.as_str()));
    }
    if let Some(k) = args.iter().position(|a| a == "--icons") {
        return icon_sheet(args.get(k + 1).map_or("icons.png", |s| s.as_str()));
    }
    let defs = load_defs();
    let mut name = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "Player".into());
    name.truncate(16);
    let settings = longrange::settings::Settings::load();
    longrange::i18n::set_language(&settings.language);
    if !settings.name.trim().is_empty() {
        name = settings.name.clone();
    }
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        // Fullscreen from the start: switching right after the window opened made DX12's ResizeBuffers fail
        // ("window is in use") and the surface stayed unusable (black screen).
        primary_window: Some(Window {
            title: "Long Range".into(),
            resolution: bevy::window::WindowResolution::new(1280, 720),
            mode: if settings.fullscreen { bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary) } else { bevy::window::WindowMode::Windowed },
            ..default()
        }),
        ..default()
    }).set(longrange::settings::render_plugin(&settings)).set(longrange::settings::log_plugin()))
    // The egui context sits on `view::scale::UiCamera` (always full size), not on the first camera.
    .insert_resource(bevy_egui::EguiGlobalSettings { auto_create_primary_context: false, ..default() })
    .add_plugins(bevy_egui::EguiPlugin::default())
    // Nothing runs in Bevy's fixed timestep (the simulation has its own clock): at the default
    // 64 Hz its empty schedules ran several times a frame when the frame rate dropped late in a game.
    .insert_resource(Time::<bevy::time::Fixed>::from_seconds(1.0))
    .insert_resource(ClearColor(Color::srgb(0.06, 0.07, 0.09)))
    .insert_resource(defs.clone())
    .insert_resource(longrange::settings::StartSettings(settings.clone()))
    .insert_resource(settings)
    .insert_non_send(AppState { screen: Screen::Menu, name, ip: String::new(), message: String::new(), skirmish: args.iter().any(|a| a == "--skirmish" || a == "--bench"), settings_open: false, update: None, base_defs: defs, backdrop: None, menu_defs: None })
    .add_plugins((SimPlugin, view::ViewPlugin))
    .add_systems(Startup, setup)
    .add_systems(PreUpdate, session_update)
    .add_systems(Update, (fullscreen_toggle, longrange::settings::apply_settings).chain())
    .add_systems(Update, dev_screenshot)
    .add_systems(bevy_egui::EguiPrimaryContextPass, (longrange::settings::apply_ui_scale, longrange::theme::apply_theme, menu_ui));
    // `--bench [minutes]`: the benchmark (view/bench.rs). LR_PROFILE=1: frame and tick times in the log.
    let bench = args.iter().position(|a| a == "--bench").map(|k| args.get(k + 1).and_then(|s| s.parse::<f32>().ok()).unwrap_or(25.0));
    if bench.is_some() || std::env::var("LR_PROFILE").is_ok() {
        // GPU time per render pass (timestamp queries). Off on DirectX 12 unless LR_BENCH_GPU=1: an
        // RX 5700 XT lost the device ("GPU device instance has been suspended") with them on.
        let dx12 = app.world().resource::<longrange::settings::Settings>().effective_backend() == "dx12";
        let gpu = match std::env::var("LR_BENCH_GPU").as_deref() {
            Ok("0") => false,
            Ok(_) => true,
            Err(_) => !dx12,
        };
        view::perf::add_profiling(&mut app, gpu);
        app.insert_resource(view::perf::FrameProfile::default()).insert_resource(longrange::sim::systems::SimProfile::default());
    }
    if let Some(minutes) = bench {
        app.insert_resource(Bench::new(minutes)).insert_resource(view::perf::Benching).add_systems(Update, view::bench::bench_system);
    }
    longrange::settings::tolerate_render_errors(&mut app);
    longrange::settings::add_window_icon(&mut app);
    longrange::settings::gl_window_display(&mut app);
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map the host sent, saved here and loaded again, is still the same map: the next game on
    /// it must not store another copy.
    #[test]
    fn kept_map_counts_as_same() {
        let root = asset_root();
        let dir = std::env::temp_dir().join(format!("lr_keep_map_{}", std::process::id()));
        for name in ["duel", "liberec"] {
            let m = MapData::load(&root.join("maps").join(name)).unwrap();
            m.save(&dir).unwrap();
            let back = MapData::load(&dir).unwrap();
            assert!(same_map(&m, &back), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
