//! Main menu screens: menu, lobby widgets, game browser, replays list, updater window.

use super::*;

pub(crate) enum Screen {
    Menu,
    Presets(PresetUi),
    HostLobby(HostLobby),
    ClientLobby(ClientLobby),
    /// The list of games to join.
    Browse(Browser),
    /// The saved replays.
    Replays(ReplayList),
    Game(Session),
}

/// The game browser: games hosts on the network announce, refreshed every second.
pub(crate) struct Browser {
    pub(crate) disc: Discovery,
    pub(crate) selected: Option<std::net::IpAddr>,
    /// Map pictures by host (keyed by a checksum of the pixels).
    pub(crate) thumbs: std::collections::HashMap<std::net::IpAddr, (u64, egui::TextureHandle)>,
    /// Whether a premade map is on this computer, by folder name (asked again on refresh).
    pub(crate) have_map: std::collections::HashMap<String, bool>,
}

impl Browser {
    pub(crate) fn new() -> Browser {
        Browser { disc: Discovery::new(), selected: None, thumbs: Default::default(), have_map: Default::default() }
    }
    pub(crate) fn has_map(&mut self, name: &str) -> bool {
        *self.have_map.entry(name.to_string()).or_insert_with(|| longrange::data::map_dir(name).join("map.json").exists())
    }
}

/// The replay browser: the files in `replay::dir()`, newest first.
pub(crate) struct ReplayList {
    pub(crate) items: Vec<replay::Summary>,
    pub(crate) selected: Option<usize>,
    /// The delete button was pressed once: the next press deletes.
    pub(crate) confirm: bool,
    /// The statistics window: the sheet shown (with the game's name), and its state.
    pub(crate) stats: Option<(replay::StatsSheet, String)>,
    pub(crate) stats_ui: view::stats::StatsUi,
}

impl ReplayList {
    pub(crate) fn new() -> ReplayList {
        let items = replay::list(&replay::dir());
        ReplayList { selected: (!items.is_empty()).then_some(0), items, confirm: false, stats: None, stats_ui: Default::default() }
    }
}

pub(crate) enum ReplayAction {
    Watch(std::path::PathBuf),
    Back,
}

/// "3 min ago", or the date (UTC) for anything older than a week.
pub(crate) fn replay_age(date: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let ago = now.saturating_sub(date);
    if ago < 60 {
        tr!("replays.just_now").into()
    } else if ago < 3600 {
        tr!("replays.minutes_ago", ago / 60)
    } else if ago < 86400 {
        tr!("replays.hours_ago", ago / 3600)
    } else if ago < 7 * 86400 {
        tr!("replays.days_ago", ago / 86400)
    } else {
        let (y, m, d, h, mi, _) = replay::utc(date);
        format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}")
    }
}

/// The players of a replay, team by team: "A, B vs C".
pub(crate) fn replay_players(info: &replay::ReplayInfo) -> String {
    let mut teams: Vec<u8> = info.players.iter().map(|p| p.team).collect();
    teams.sort();
    teams.dedup();
    teams.iter().map(|&t| info.players.iter().filter(|p| p.team == t).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join(tr!("replays.versus"))
}

pub(crate) fn replays_ui(ui: &mut egui::Ui, l: &mut ReplayList, message: &str, width: f32, height: f32) -> Option<ReplayAction> {
    use egui::Color32;
    let mut act = None;
    ui.label(egui::RichText::new(tr!("replays.title")).size(34.0).color(Color32::from_rgb(255, 215, 100)));
    ui.label(egui::RichText::new(tr!("replays.folder", replay::dir().display())).size(12.0).weak());
    ui.add_space(8.0);
    if l.items.is_empty() {
        ui.add_space(30.0);
        ui.label(tr!("replays.none"));
        ui.add_space(30.0);
    } else {
        let clock = |t: u32| {
            let s = t / 10;
            if s >= 3600 {
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            } else {
                format!("{}:{:02}", s / 60, s % 60)
            }
        };
        egui::ScrollArea::vertical().max_height((height - 170.0).max(200.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(width);
            egui::Grid::new("replays").striped(true).num_columns(6).spacing([16.0, 6.0]).show(ui, |ui| {
                for h in [tr!("replays.col_date"), tr!("replays.col_map"), tr!("replays.col_players"), tr!("replays.col_length"), tr!("replays.col_result"), tr!("replays.col_version")] {
                    ui.label(egui::RichText::new(h).strong());
                }
                ui.end_row();
                for (k, r) in l.items.iter().enumerate() {
                    let (y, m, d, h, mi, _) = replay::utc(r.info.date);
                    let resp = ui.selectable_label(l.selected == Some(k), replay_age(r.info.date)).on_hover_text(format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02} UTC\n{}", r.name()));
                    if resp.clicked() {
                        l.selected = Some(k);
                        l.confirm = false;
                    }
                    if resp.double_clicked() {
                        act = Some(ReplayAction::Watch(r.path.clone()));
                    }
                    ui.label(&r.info.map);
                    ui.add(egui::Label::new(replay_players(&r.info)).truncate()).on_hover_text(replay_players(&r.info));
                    ui.label(clock(r.ticks));
                    match r.winner {
                        Some(w) => {
                            let names: Vec<&str> = r.info.players.iter().filter(|p| p.team == w).map(|p| p.name.as_str()).collect();
                            ui.label(tr!("replays.won_by", names.join(", ")));
                        }
                        None if !r.finished => {
                            ui.label(egui::RichText::new(tr!("replays.cut_off")).weak()).on_hover_text(tr!("replays.cut_off_tip"));
                        }
                        None => {
                            ui.label("-");
                        }
                    }
                    if r.same_version() {
                        ui.label(&r.info.version);
                    } else {
                        ui.colored_label(Color32::from_rgb(255, 170, 90), &r.info.version).on_hover_text(tr!("replays.other_version_tip"));
                    }
                    ui.end_row();
                }
            });
        });
    }
    ui.add_space(10.0);
    let sel = l.selected.filter(|&k| k < l.items.len());
    ui.horizontal(|ui| {
        if ui.add_enabled(sel.is_some(), egui::Button::new(egui::RichText::new(tr!("replays.watch")).size(17.0)).min_size(egui::vec2(180.0, 38.0))).clicked() {
            if let Some(k) = sel {
                act = Some(ReplayAction::Watch(l.items[k].path.clone()));
            }
        }
        let del = if l.confirm { tr!("replays.delete_confirm") } else { tr!("replays.delete") };
        if ui.add_enabled(sel.is_some(), egui::Button::new(del).min_size(egui::vec2(150.0, 38.0))).clicked() {
            if let Some(k) = sel {
                if l.confirm {
                    let _ = std::fs::remove_file(&l.items[k].path);
                    l.items.remove(k);
                    l.selected = if l.items.is_empty() { None } else { Some(k.min(l.items.len() - 1)) };
                    l.confirm = false;
                } else {
                    l.confirm = true;
                }
            }
        }
        let has = sel.map_or(false, |k| l.items[k].has_stats);
        let b = ui.add_enabled(has, egui::Button::new(tr!("replays.stats")).min_size(egui::vec2(150.0, 38.0)));
        if b.clicked() {
            if let Some(k) = sel {
                let r = &l.items[k];
                match replay::stats(&r.path) {
                    Ok(sheet) => {
                        l.stats = Some((sheet, format!("{} - {}", r.info.map, replay_age(r.info.date))));
                        l.stats_ui.open = true;
                    }
                    Err(e) => warn!("replay statistics {}: {e}", r.path.display()),
                }
            }
        }
        if sel.is_some() && !has {
            b.on_disabled_hover_text(tr!("replays.no_stats_tip"));
        }
        if ui.add(egui::Button::new(tr!("replays.refresh")).min_size(egui::vec2(120.0, 38.0))).clicked() {
            *l = ReplayList::new();
        }
        if ui.add(egui::Button::new(tr!("common.back")).min_size(egui::vec2(120.0, 38.0))).clicked() {
            act = Some(ReplayAction::Back);
        }
    });
    // Delete / Refresh above may have shrunk the list: look the selection up again.
    if let Some(r) = l.selected.and_then(|k| l.items.get(k)) {
        if !r.same_version() {
            ui.colored_label(Color32::from_rgb(255, 170, 90), tr!("replays.other_version", &r.info.version));
        }
    }
    if !message.is_empty() {
        ui.add_space(8.0);
        ui.colored_label(Color32::from_rgb(255, 120, 105), message);
    }
    if let Some((sheet, title)) = &l.stats {
        let ctx = ui.ctx().clone();
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        view::stats::stats_window(&ctx, &mut l.stats_ui, sheet, title, esc);
        if !l.stats_ui.open {
            l.stats = None;
        }
    }
    act
}

/// Top-level application state (kept off the ECS threads: it owns sockets).
pub(crate) struct AppState {
    pub(crate) screen: Screen,
    pub(crate) name: String,
    pub(crate) ip: String,
    pub(crate) message: String,
    pub(crate) skirmish: bool,
    pub(crate) settings_open: bool,
    /// The "Check for updates" window (main menu), with its check or download running in the background.
    pub(crate) update: Option<longrange::update::Updater>,
    /// The built-in game data; a lobby or a host may put a preset in its place for one game.
    pub(crate) base_defs: Defs,
    /// The menu backdrop picture (`assets/ui/menu_bg.png`), loaded on the first menu frame.
    pub(crate) backdrop: Option<Option<egui::TextureHandle>>,
    /// The menu's copy of the current `Defs` (the menu needs it while it changes the world), made
    /// again only when the data (its hash) changes: cloning it every frame was a deep copy.
    pub(crate) menu_defs: Option<std::sync::Arc<Defs>>,
}

/// Back to the built-in game data (after a game or lobby that used a preset or the host's data).
pub(crate) fn restore_defs(world: &mut World, base: &Defs) {
    if world.resource::<Defs>().hash != base.hash {
        world.insert_resource(base.clone());
    }
}

pub(crate) enum ObserverClick {
    /// Move yourself to the observers (`true`) or into an open slot.
    Watch(bool),
    /// The host removes that observer.
    Remove(usize),
}

/// The observers under the slots, with the button that moves you between a slot and them.
/// `playing` / `watching`: where you are now; `open`: a slot is free.
pub(crate) fn observer_rows(ui: &mut egui::Ui, names: &[String], playing: bool, watching: bool, open: bool, host: bool, width: f32) -> Option<ObserverClick> {
    let mut clicked = None;
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tr!("lobby.observers", names.len(), MAX_OBSERVERS)).size(16.0));
        if playing && names.len() < MAX_OBSERVERS && ui.button(tr!("lobby.watch_instead")).on_hover_text(tr!("lobby.watch_tip")).clicked() {
            clicked = Some(ObserverClick::Watch(true));
        }
        if watching && ui.add_enabled(open, egui::Button::new(tr!("lobby.take_a_slot"))).on_hover_text(tr!("lobby.take_slot_tip")).on_disabled_hover_text(tr!("lobby.no_slot_is_open")).clicked() {
            clicked = Some(ObserverClick::Watch(false));
        }
    });
    if names.is_empty() {
        ui.label(egui::RichText::new(tr!("lobby.nobody")).weak());
    }
    for (k, n) in names.iter().enumerate() {
        let b = ui.add_sized([(width * 0.5).max(200.0), 26.0], egui::Button::new(n));
        if host && b.on_hover_text(tr!("lobby.remove_tip")).clicked() {
            clicked = Some(ObserverClick::Remove(k));
        }
    }
    clicked
}

/// What a slot's entry list can do.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SlotChoice {
    Open,
    Closed,
    Ai(u8),
    /// Swap this slot's player with slot `j`.
    Move(usize),
    /// Move yourself into this open slot.
    Take,
}

pub(crate) enum SlotEdit {
    Choice(SlotChoice),
    Team(u8),
    Color(u8),
    Faction,
}

pub(crate) fn rgb8(c: [f32; 3]) -> egui::Color32 {
    egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

/// The slot list: per slot its entry (open / closed / AI / player, with moves), team, colour and
/// faction. `host` may change everything; others only their own team, colour and faction, and
/// move into open slots.
pub(crate) fn slot_rows(ui: &mut egui::Ui, defs: &Defs, slots: &[SlotInfo], you: i8, observing: bool, host: bool, width: f32) -> Option<(usize, SlotEdit)> {
    let mut clicked = None;
    let team_w = 56.0;
    let color_w = 70.0;
    let faction_w = (width * 0.2).max(120.0);
    let name_w = (width - team_w - color_w - faction_w - 130.0).max(160.0);
    let palette = &defs.rules.player_colors;
    egui::Grid::new("slots").num_columns(5).spacing([10.0, 8.0]).show(ui, |ui| {
        for (k, s) in slots.iter().enumerate() {
            let mine = k as i8 == you;
            let c = palette[s.color as usize % palette.len()];
            ui.colored_label(rgb8(c), tr!("lobby.start_n", k + 1));
            // The slot's entry list.
            let label = match s.kind {
                0 => tr!("lobby.open").to_string(),
                1 => tr!("lobby.closed").to_string(),
                2 => format!("{}{}", s.name, if mine { tr!("lobby.you_suffix") } else { "" }),
                _ => tr!("lobby.slot_ai", longrange::i18n::ai_name(AiKind::from_id(s.ai))),
            };
            let mut entries: Vec<(String, SlotChoice, bool)> = vec![];
            if host && !mine {
                entries.push((tr!("lobby.open").to_string(), SlotChoice::Open, s.kind == 0));
                entries.push((tr!("lobby.closed").to_string(), SlotChoice::Closed, s.kind == 1));
                for a in longrange::ai::kinds_for(defs, s.faction).iter() {
                    entries.push((tr!("lobby.slot_ai", longrange::i18n::ai_name(*a)), SlotChoice::Ai(a.id()), s.kind == 3 && s.ai == a.id()));
                }
            }
            if s.kind >= 2 && (host || mine) {
                for (j, o) in slots.iter().enumerate().filter(|(j, o)| *j != k && if host { o.kind != 1 } else { o.kind == 0 }) {
                    let _ = o;
                    entries.push((tr!("lobby.move_to_slot", j + 1), SlotChoice::Move(j), false));
                }
            }
            if s.kind == 0 && (you >= 0 || observing || host) {
                entries.push((tr!("lobby.take_slot").to_string(), SlotChoice::Take, false));
            }
            let tip = if s.kind == 3 { Some(longrange::i18n::ai_desc(AiKind::from_id(s.ai))) } else { None };
            if entries.is_empty() {
                let b = ui.add_sized([name_w, 30.0], egui::Button::new(label).sense(egui::Sense::hover()));
                if let Some(t) = tip {
                    b.on_hover_text(t);
                }
            } else {
                let r = egui::ComboBox::from_id_salt(("slot_entry", k)).width(name_w).selected_text(label).show_ui(ui, |ui| {
                    for (text, choice, on) in &entries {
                        if ui.selectable_label(*on, text).clicked() {
                            clicked = Some((k, SlotEdit::Choice(*choice)));
                        }
                    }
                });
                if let Some(t) = tip {
                    r.response.on_hover_text(t);
                }
            }
            let can_edit = host || mine;
            ui.add_enabled_ui(can_edit, |ui| {
                egui::ComboBox::from_id_salt(("slot_team", k)).width(team_w).selected_text(format!("{}", s.team + 1)).show_ui(ui, |ui| {
                    for t in 0..slots.len() as u8 {
                        if ui.selectable_label(s.team == t, format!("{}", t + 1)).clicked() {
                            clicked = Some((k, SlotEdit::Team(t)));
                        }
                    }
                })
                .response
                .on_hover_text(tr!("lobby.team_tip"));
                egui::ComboBox::from_id_salt(("slot_color", k))
                    .width(color_w)
                    .selected_text(egui::RichText::new("\u{25A0}\u{25A0}\u{25A0}\u{25A0}").color(rgb8(c)))
                    .show_ui(ui, |ui| {
                        for (ci, col) in palette.iter().enumerate() {
                            let text = egui::RichText::new("\u{25A0}\u{25A0}\u{25A0}\u{25A0}\u{25A0}\u{25A0}").color(rgb8(*col));
                            if ui.selectable_label(s.color as usize == ci, text).clicked() {
                                clicked = Some((k, SlotEdit::Color(ci as u8)));
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr!("lobby.color_tip"));
            });
            let fname = defs.factions.get(s.faction as usize).map_or("?", |f| f.name.as_str());
            if ui.add_sized([faction_w, 30.0], egui::Button::new(fname)).clicked() && can_edit {
                clicked = Some((k, SlotEdit::Faction));
            }
            ui.end_row();
        }
    });
    clicked
}

/// The lobby's map picture with numbered start positions in the players' colours.
pub(crate) fn map_picture(ui: &mut egui::Ui, tex: Option<&egui::TextureHandle>, starts: &[(f32, f32)], colors: &[u8], points: &[(f32, f32)], defs: &Defs, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter_at(rect);
    match tex {
        Some(t) => {
            p.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        None => {
            p.rect_filled(rect, 4.0, egui::Color32::from_rgb(30, 34, 40));
            p.text(rect.center(), egui::Align2::CENTER_CENTER, tr!("lobby.no_preview"), egui::FontId::proportional(16.0), egui::Color32::GRAY);
        }
    }
    p.rect_stroke(rect.shrink(0.5), 0.0, egui::Stroke::new(1.0, egui::Color32::from_gray(90)), egui::StrokeKind::Inside);
    // Start markers grow with the picture.
    let r = (size / 35.0).clamp(9.0, 16.0);
    // Control points: white diamonds.
    for (x, y) in points {
        let at = rect.min + egui::vec2(x * size, y * size);
        let d = r * 0.6;
        let shape = vec![at + egui::vec2(0.0, -d), at + egui::vec2(d, 0.0), at + egui::vec2(0.0, d), at + egui::vec2(-d, 0.0)];
        p.add(egui::Shape::convex_polygon(shape, egui::Color32::from_rgb(235, 235, 235), egui::Stroke::new(1.5, egui::Color32::BLACK)));
    }
    for (k, (x, y)) in starts.iter().enumerate() {
        let c = defs.rules.player_colors[colors.get(k).map_or(k, |c| *c as usize) % defs.rules.player_colors.len()];
        let at = rect.min + egui::vec2(x * size, y * size);
        p.circle_filled(at, r, egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
        p.circle_stroke(at, r, egui::Stroke::new(1.5, egui::Color32::BLACK));
        p.text(at, egui::Align2::CENTER_CENTER, format!("{}", k + 1), egui::FontId::proportional(r * 1.35), egui::Color32::BLACK);
    }
}

pub(crate) enum BrowserAction {
    Join(String),
    Back,
}

/// Columns of the game browser after the map picture: (heading, share of the width).
pub(crate) const BROWSER_COLS: [(&str, f32); 8] = [
    (tx!("browser.col_host"), 0.16),
    (tx!("browser.col_map"), 0.22),
    (tx!("browser.col_players"), 0.11),
    (tx!("browser.col_mode"), 0.12),
    (tx!("browser.col_data"), 0.15),
    (tx!("browser.col_version"), 0.08),
    (tx!("browser.col_ping"), 0.06),
    (tx!("browser.col_status"), 0.10),
];

/// The game browser: a row per game found (map picture, host, map, players, mode, game data,
/// version, ping, state), Refresh, Join, and joining by address.
#[allow(clippy::too_many_arguments)]
pub(crate) fn browser_ui(ui: &mut egui::Ui, ctx: &egui::Context, b: &mut Browser, defs: &Defs, ip: &mut String, message: &str, width: f32, height: f32) -> Option<BrowserAction> {
    use egui::{pos2, vec2, Align2, Color32, FontId, Rect};
    let mut act = None;
    ui.label(egui::RichText::new(tr!("browser.title")).size(34.0).color(Color32::from_rgb(255, 215, 100)));
    ui.label(egui::RichText::new(tr!("browser.hint")).size(13.0).weak());
    ui.add_space(10.0);
    let pic = 56.0;
    let row_h = 66.0;
    let cols_w = width - pic - 40.0;
    let col_x = |left: f32, k: usize| left + pic + 16.0 + BROWSER_COLS[..k].iter().map(|c| c.1).sum::<f32>() * cols_w;
    let (head, _) = ui.allocate_exact_size(vec2(width, 22.0), egui::Sense::hover());
    for (k, (name, _)) in BROWSER_COLS.iter().enumerate() {
        ui.painter().text(pos2(col_x(head.min.x, k), head.center().y), Align2::LEFT_CENTER, tr(name), FontId::proportional(14.0), Color32::from_gray(160));
    }
    ui.separator();
    let amber = Color32::from_rgb(240, 200, 110);
    let red = Color32::from_rgb(255, 120, 105);
    let list_h = (height - 200.0).max(240.0);
    let mut joinable_sel: Option<std::net::IpAddr> = None;
    egui::ScrollArea::vertical().max_height(list_h).min_scrolled_height(list_h).show(ui, |ui| {
        if b.disc.found.is_empty() {
            ui.add_space(24.0);
            ui.label(egui::RichText::new(tr!("browser.searching")).size(16.0).weak());
        }
        for k in 0..b.disc.found.len() {
            let f = &b.disc.found[k];
            let (addr, ad, version, ping) = (f.ip, f.ad.clone(), f.version.clone(), f.ping_ms);
            let compatible = version == longrange::net::version();
            let open = ad.humans + ad.ais < ad.slots;
            // A started game takes back players whose connection broke (by name, `C2S::Hello`).
            let joinable = compatible && if ad.started { ad.away > 0 } else { open || ad.can_watch };
            let (rect, resp) = ui.allocate_exact_size(vec2(width, row_h), egui::Sense::click());
            let selected = b.selected == Some(addr);
            if selected && joinable {
                joinable_sel = Some(addr);
            }
            let fill = if selected {
                Color32::from_rgb(52, 68, 92)
            } else if resp.hovered() {
                Color32::from_rgb(36, 43, 53)
            } else if k % 2 == 0 {
                Color32::from_rgb(25, 29, 35)
            } else {
                Color32::from_rgb(20, 23, 28)
            };
            ui.painter().rect_filled(rect, 3.0, fill);
            // The map picture with the start positions.
            let pr = Rect::from_min_size(rect.min + vec2(8.0, (row_h - pic) / 2.0), vec2(pic, pic));
            let side = AD_PREVIEW;
            let sum = ad.preview.iter().step_by(31).fold(ad.preview.len() as u64, |h, v| h.wrapping_mul(31).wrapping_add(*v as u64));
            if ad.preview.len() == side * side * 3 && b.thumbs.get(&addr).map_or(true, |t| t.0 != sum) {
                let t = ctx.load_texture(format!("browse_{addr}"), egui::ColorImage::from_rgb([side, side], &ad.preview), egui::TextureOptions::LINEAR);
                b.thumbs.insert(addr, (sum, t));
            }
            match b.thumbs.get(&addr).filter(|_| !ad.preview.is_empty()) {
                Some((_, t)) => {
                    ui.painter().image(t.id(), pr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    ui.painter().rect_filled(pr, 3.0, Color32::from_rgb(40, 46, 54));
                    ui.painter().text(pr.center(), Align2::CENTER_CENTER, "?", FontId::proportional(22.0), Color32::GRAY);
                }
            }
            for (j, (x, y)) in ad.starts.iter().enumerate() {
                let c = defs.rules.player_colors[j % defs.rules.player_colors.len().max(1)];
                let at = pr.min + vec2(*x as f32 / 255.0 * pic, *y as f32 / 255.0 * pic);
                ui.painter().circle(at, 3.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8), egui::Stroke::new(1.0, Color32::BLACK));
            }
            // One or two lines of text per column, clipped to it.
            let cell = |col: usize, top: String, top_col: Color32, sub: Option<(String, Color32)>| {
                let x0 = col_x(rect.min.x, col);
                let clip = Rect::from_min_max(pos2(x0, rect.min.y), pos2(x0 + BROWSER_COLS[col].1 * cols_w - 8.0, rect.max.y));
                let p = ui.painter().with_clip_rect(clip);
                let dy = if sub.is_some() { -9.0 } else { 0.0 };
                p.text(pos2(x0, rect.center().y + dy), Align2::LEFT_CENTER, top, FontId::proportional(16.0), top_col);
                if let Some((t, c)) = sub {
                    p.text(pos2(x0, rect.center().y + 11.0), Align2::LEFT_CENTER, t, FontId::proportional(12.5), c);
                }
            };
            let text = Color32::from_gray(225);
            let weak = Color32::from_gray(140);
            let host = if ad.host.is_empty() { "?".to_string() } else { ad.host.clone() };
            cell(0, host, Color32::WHITE, Some((addr.to_string(), weak)));
            let map = match SIZES.iter().find(|s| s.0 == ad.cells as usize) {
                Some((n, name)) if ad.map.is_empty() => tr!("lobby.random_size", tr(name), *n as f32 * CELL, *n as f32 * CELL),
                _ => ad.map.clone(),
            };
            let map_sub = (!ad.map.is_empty() && !b.has_map(&ad.map)).then(|| (tr!("browser.map_download").to_string(), amber));
            cell(1, map, text, map_sub);
            let mut extra = vec![];
            if ad.ais > 0 {
                extra.push(tr!("browser.ais", ad.ais));
            }
            if ad.observers > 0 {
                extra.push(tr!("browser.watching", ad.observers));
            }
            cell(2, format!("{} / {}", ad.humans + ad.ais, ad.slots), text, (!extra.is_empty()).then(|| (extra.join(", "), weak)));
            cell(3, if ad.mode == MODE_POINTS { tr!("browser.mode_points") } else { tr!("browser.mode_annihilation") }.to_string(), text, None);
            let data = if ad.preset.is_empty() { tr!("lobby.built_in").to_string() } else { ad.preset.clone() };
            let data_sub = (compatible && ad.data_hash != defs.hash).then(|| (tr!("browser.data_download").to_string(), amber));
            cell(4, data, text, data_sub);
            cell(5, version.clone(), if compatible { text } else { red }, None);
            cell(6, tr!("browser.ms", ping), if ping < 60 { text } else { amber }, None);
            let (status, status_col) = if !compatible {
                (tr!("browser.status_other_version"), red)
            } else if ad.started && ad.away > 0 {
                (tr!("browser.status_rejoin"), amber)
            } else if ad.started {
                (tr!("browser.status_started"), weak)
            } else if open {
                (tr!("browser.status_open"), Color32::from_rgb(140, 220, 130))
            } else if ad.can_watch {
                (tr!("browser.status_watch"), amber)
            } else {
                (tr!("browser.status_full"), red)
            };
            cell(7, status.to_string(), status_col, None);
            let resp = if compatible { resp } else { resp.on_hover_text(tr!("browser.other_version_tip", version, longrange::net::version())) };
            if resp.clicked() {
                b.selected = Some(addr);
            }
            if resp.double_clicked() && joinable {
                act = Some(BrowserAction::Join(std::net::SocketAddr::new(addr, TCP_PORT).to_string()));
            }
            ui.add_space(2.0);
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.add_sized([150.0, 34.0], egui::Button::new(tr!("browser.refresh"))).clicked() || ui.input(|i| i.key_pressed(egui::Key::F5)) {
            b.disc.refresh();
            b.have_map.clear();
        }
        if ui.add_enabled(joinable_sel.is_some(), egui::Button::new(egui::RichText::new(tr!("browser.join")).size(16.0)).min_size(vec2(170.0, 34.0))).clicked() {
            if let Some(addr) = joinable_sel {
                act = Some(BrowserAction::Join(std::net::SocketAddr::new(addr, TCP_PORT).to_string()));
            }
        }
        ui.add_space(30.0);
        ui.label(tr!("browser.by_address"));
        let r = ui.add(egui::TextEdit::singleline(ip).desired_width(200.0).hint_text("192.168.1.20"));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_sized([110.0, 34.0], egui::Button::new(tr!("browser.join_address"))).clicked() || enter) && !ip.trim().is_empty() {
            act = Some(BrowserAction::Join(ip.trim().to_string()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_sized([150.0, 34.0], egui::Button::new(tr!("common.back"))).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                act = Some(BrowserAction::Back);
            }
        });
    });
    if !message.is_empty() {
        ui.add_space(8.0);
        ui.colored_label(Color32::from_rgb(255, 120, 105), message);
    }
    act
}

/// Main menu and lobbies.
/// The updater window; true when closed.
pub(crate) fn update_ui(ctx: &egui::Context, u: &longrange::update::Updater) -> bool {
    use longrange::update::{mb, State};
    let mut close = false;
    egui::Window::new(tr!("update.title")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.label(tr!("update.running", env!("CARGO_PKG_VERSION")));
        ui.add_space(6.0);
        match u.state() {
            State::Busy(t) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t);
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            State::UpToDate => {
                ui.label(tr!("update.up_to_date"));
            }
            State::Ready(p) => {
                ui.label(egui::RichText::new(tr!("update.available", p.tag)).strong());
                ui.label(tr!("update.size", p.files, p.removed, mb(p.bytes)));
                ui.add_space(4.0);
                ui.label(egui::RichText::new(tr!("update.changes")).strong());
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (k, (tag, body)) in p.notes.iter().enumerate() {
                        egui::CollapsingHeader::new(egui::RichText::new(tag).strong()).default_open(k == 0).show(ui, |ui| {
                            // The CHANGELOG section: category lines ("Graphics") and "- " bullets.
                            for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
                                if let Some(b) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("•");
                                        ui.label(egui::RichText::new(b).size(12.5));
                                    });
                                } else {
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new(line.trim_start_matches('#').trim()).strong());
                                }
                            }
                            if body.is_empty() {
                                ui.label(egui::RichText::new(tr!("update.no_notes")).weak());
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                if ui.button(tr!("update.install")).clicked() {
                    u.install(p.clone());
                }
            }
            State::Done(tag) => {
                ui.label(tr!("update.done", tag));
                if ui.button(tr!("update.restart")).clicked() {
                    match longrange::update::restart() {
                        Ok(()) => std::process::exit(0),
                        Err(e) => {
                            ui.colored_label(egui::Color32::from_rgb(255, 120, 105), e);
                        }
                    }
                }
            }
            State::Failed(e) => {
                ui.colored_label(egui::Color32::from_rgb(255, 120, 105), e);
                ui.hyperlink_to(tr!("update.releases_page"), format!("https://github.com/{}/releases", longrange::update::REPO));
            }
        }
        // No closing while a check or download runs.
        if !u.busy() {
            ui.add_space(6.0);
            if ui.button(tr!("update.close")).clicked() {
                close = true;
            }
        }
    });
    close
}

pub(crate) fn menu_ui(world: &mut World) {
    let Some(mut app) = world.remove_non_send::<AppState>() else { return };
    if matches!(app.screen, Screen::Game(_)) {
        world.insert_non_send(app);
        return;
    }
    let ctx = {
        let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
        match q.single_mut(world) {
            Ok(mut c) => c.get_mut().clone(),
            Err(_) => {
                world.insert_non_send(app);
                return;
            }
        }
    };
    let defs = {
        let now = world.resource::<Defs>();
        match &app.menu_defs {
            Some(d) if d.hash == now.hash => d.clone(),
            _ => {
                let d = std::sync::Arc::new(now.clone());
                app.menu_defs = Some(d.clone());
                d
            }
        }
    };
    let dt = world.resource::<Time>().delta_secs();
    let mut next: Option<Screen> = None;
    let playable = defs.playable_factions();
    let next_faction = |f: u8| -> u8 {
        let k = playable.iter().position(|x| *x == f as usize).unwrap_or(0);
        playable.get((k + 1) % playable.len().max(1)).copied().unwrap_or(0) as u8
    };
    // LR_HOST=1 opens a host lobby at once (it starts with an AI once a player joined), LR_JOIN=<ip>
    // joins that host at once: testing multiplayer without clicking through the menus. LR_REPLAY=<file>
    // watches that replay at once.
    static AUTO_NET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    if matches!(app.screen, Screen::Menu) && AUTO_NET.swap(false, std::sync::atomic::Ordering::Relaxed) {
        if std::env::var("LR_HOST").is_ok() {
            match new_lobby(&app.name, &defs) {
                Ok(l) => next = Some(Screen::HostLobby(l)),
                Err(e) => app.message = e,
            }
        } else if let Ok(addr) = std::env::var("LR_JOIN") {
            match Client::connect(&addr, &app.name, defs.hash) {
                Ok(client) => next = Some(Screen::ClientLobby(ClientLobby { client, info: None, pending: None, tex: None, have_map: None })),
                Err(e) => app.message = e.to_string(),
            }
        } else if let Ok(path) = std::env::var("LR_REPLAY") {
            match start_replay(world, std::path::Path::new(&path), &app.base_defs) {
                Ok(s) => next = Some(Screen::Game(s)),
                Err(e) => {
                    restore_defs(world, &app.base_defs);
                    app.message = tr!("replays.load_failed", e);
                }
            }
        }
    }
    if app.skirmish {
        // `--skirmish`: straight into a game against three AIs.
        app.skirmish = false;
        match new_lobby(&app.name, &defs) {
            Ok(mut l) => {
                for (k, s) in l.slots.iter_mut().skip(1).enumerate() {
                    s.kind = 3;
                    s.ai = AI_KINDS[k % 3];
                }
                // LR_MAP=<name> picks a premade map for --skirmish.
                if let Ok(m) = std::env::var("LR_MAP") {
                    if let Some(k) = l.maps.iter().position(|x| *x == m) {
                        l.map_choice = SIZES.len() + k;
                        l.resize_slots(0);
                        for (k, s) in l.slots.iter_mut().skip(1).enumerate() {
                            s.kind = 3;
                            s.ai = AI_KINDS[k % 3];
                        }
                    }
                }
                match start_game(world, l) {
                    Ok(s) => next = Some(Screen::Game(s)),
                    Err(e) => app.message = e,
                }
            }
            Err(e) => app.message = e,
        }
    }
    let backdrop = app.backdrop.get_or_insert_with(|| longrange::theme::load_backdrop(&ctx)).clone();
    // The picture shows in full behind the main menu; the busier screens darken it to keep their text legible.
    longrange::theme::backdrop(&ctx, backdrop.as_ref(), if matches!(app.screen, Screen::Menu) { 0 } else { 215 });
    // The lobby fills the screen like the preset editor: the players column and the map column share the
    // width, the map picture (kept small) grows with the height and the map list takes what is left under it.
    let screen = ctx.content_rect();
    let lobby_w = (screen.width() - 48.0).max(960.0);
    let lobby_h = (screen.height() - 120.0).max(560.0);
    let left_w = ((lobby_w - 36.0) * 0.52).floor();
    let right_w = lobby_w - 36.0 - left_w;
    let pic = ((right_w - 20.0).min(lobby_h * 0.6) * 0.45).max(160.0);
    let list_h = (lobby_h - pic - 100.0).max(300.0);
    // An area forced to the whole window's size: an Area's room is its own size from the last frame, so a
    // scroll area inside it stayed as short as the window was in the first frames (menu cropped, scrollable) after
    // the window or the interface scale changed. Scrolls when the screen is too short for the menu.
    egui::Area::new(egui::Id::new("menu")).fixed_pos(screen.min).constrain(false).show(&ctx, |ui| {
        ui.set_min_size(screen.size());
        ui.set_max_size(screen.size());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            let lobby = matches!(app.screen, Screen::HostLobby(_) | Screen::ClientLobby(_) | Screen::Browse(_) | Screen::Replays(_));
            ui.set_max_width(if lobby { lobby_w } else { 560.0 });
            match &mut app.screen {
                Screen::Menu => {
                    use longrange::theme;
                    ui.add_space(40.0);
                    theme::title(ui, tr!("main_menu.title"), 62.0);
                    ui.add_space(34.0);
                    // A plate behind the column, drawn once the column's height is known.
                    let slot = ui.painter().add(egui::Shape::Noop);
                    let top = ui.cursor().min.y;
                    let bw = 440.0;
                    let big = egui::vec2(bw, 46.0);
                    let small = egui::vec2(bw, 36.0);
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(egui::vec2(bw, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(tr!("common.name").to_uppercase()).font(theme::bold_font(ui.ctx(), 14.0)).color(theme::TEXT_DIM));
                        ui.add_space(6.0);
                        let edit = egui::TextEdit::singleline(&mut app.name).desired_width(ui.available_width()).char_limit(16).font(egui::FontId::proportional(16.0));
                        let r = ui.add(edit);
                        if r.changed() {
                            world.resource_mut::<longrange::settings::Settings>().name = app.name.clone();
                        }
                        if r.lost_focus() {
                            // Remembered for the next start (saved once typing is over).
                            world.resource::<longrange::settings::Settings>().save();
                        }
                    });
                    ui.add_space(14.0);
                    if theme::menu_button(ui, tr!("main_menu.host_game"), big, true).clicked() {
                        match new_lobby(&app.name, &defs) {
                            Ok(l) => {
                                next = Some(Screen::HostLobby(l));
                                app.message.clear();
                            }
                            Err(e) => app.message = e,
                        }
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("main_menu.join_game"), big, true).clicked() {
                        next = Some(Screen::Browse(Browser::new()));
                        app.message.clear();
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("main_menu.replays"), small, false).clicked() {
                        next = Some(Screen::Replays(ReplayList::new()));
                        app.message.clear();
                    }
                    ui.add_space(16.0);
                    if theme::menu_button(ui, tr!("main_menu.game_data_presets"), small, false).clicked() {
                        next = Some(Screen::Presets(PresetUi::new()));
                        app.message.clear();
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("main_menu.map_editor"), small, false).clicked() {
                        // The editor is this same program started with --editor, in its own window and process.
                        let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("--editor").spawn());
                        match started {
                            Ok(_) => app.message.clear(),
                            Err(e) => app.message = tr!("main_menu.editor_failed", e),
                        }
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("common.settings"), small, false).clicked() {
                        app.settings_open = true;
                    }
                    ui.add_space(6.0);
                    if theme::menu_button(ui, tr!("update.check"), small, false).clicked() && app.update.is_none() {
                        app.update = Some(longrange::update::Updater::check());
                    }
                    ui.add_space(16.0);
                    if theme::menu_button(ui, tr!("main_menu.quit"), small, false).clicked() {
                        world.write_message(AppExit::Success);
                    }
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(tr!("main_menu.fullscreen_hint")).size(13.0).color(theme::TEXT_DIM));
                    if !app.message.is_empty() {
                        ui.add_space(8.0);
                        ui.colored_label(egui::Color32::from_rgb(236, 120, 105), &app.message);
                    }
                    ui.add_space(16.0);
                    let cx = ui.max_rect().center().x;
                    let r = egui::Rect::from_min_max(egui::pos2(cx - bw * 0.5 - 20.0, top), egui::pos2(cx + bw * 0.5 + 20.0, ui.cursor().min.y));
                    ui.painter().set(slot, theme::plate_shape(r, 14.0, egui::Color32::from_rgba_unmultiplied(12, 16, 21, 215), theme::LINE));
                }
                Screen::HostLobby(l) => {
                    let first_faction = playable.first().copied().unwrap_or(0) as u8;
                    while let Ok(ev) = l.host.events.try_recv() {
                        match ev {
                            HostEvent::Msg(id, C2S::Hello { name, data_hash }) => {
                                // Different game data is fine: that player gets ours when the game starts.
                                // No open slot: they watch.
                                let name: String = name.chars().take(16).collect();
                                if let Some(s) = l.slots.iter_mut().find(|s| s.kind == 0) {
                                    s.kind = 2;
                                    s.name = name;
                                    s.conn = id;
                                    s.hash = data_hash;
                                } else if l.observers.len() < MAX_OBSERVERS {
                                    l.observers.push(Observer { name, conn: id, hash: data_hash });
                                } else {
                                    l.host.send_msg(id, &S2C::Kicked(tx!("connection.kicked_full").into()));
                                    l.host.kick(id);
                                }
                                l.dirty = true;
                            }
                            HostEvent::Msg(id, C2S::Faction(f)) => {
                                if let Some(s) = l.slots.iter_mut().find(|s| s.conn == id) {
                                    if playable.contains(&(f as usize)) {
                                        s.faction = f;
                                    }
                                }
                                l.dirty = true;
                            }
                            HostEvent::Msg(id, C2S::Observe(watch)) => {
                                l.observe(id, watch, first_faction);
                            }
                            HostEvent::Msg(id, C2S::Slot(to)) => {
                                l.take_slot(id, to as usize);
                            }
                            HostEvent::Msg(id, C2S::Team(t)) => {
                                let n = l.slots.len() as u8;
                                if let Some(s) = l.slots.iter_mut().find(|s| s.kind == 2 && s.conn == id) {
                                    s.team = t.min(n - 1);
                                    l.dirty = true;
                                }
                            }
                            HostEvent::Msg(id, C2S::Color(c)) => {
                                if let Some(k) = l.slot_of(id) {
                                    l.set_color(k, c % defs.rules.player_colors.len() as u8);
                                }
                            }
                            HostEvent::Left(id) => {
                                l.observers.retain(|o| o.conn != id);
                                for s in l.slots.iter_mut().filter(|s| s.conn == id) {
                                    s.kind = 0;
                                    s.name.clear();
                                    s.conn = 0;
                                }
                                l.dirty = true;
                            }
                            _ => {}
                        }
                    }
                    ui.label(egui::RichText::new(tr!("lobby.game_lobby")).size(34.0).color(egui::Color32::from_rgb(255, 215, 100)));
                    ui.label(tr!("lobby.lan_address", l.lan_ip, TCP_PORT));
                    ui.add_space(12.0);
                    let cur = world.resource::<Defs>().clone();
                    if let Err(e) = l.ensure_map(&cur) {
                        app.message = e;
                    }
                    let (mut start, mut back) = (false, false);
                    ui.horizontal_top(|ui| {
                        // Left: the players.
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            let me = l.slot_of(0);
                            let watching = l.observers.iter().any(|o| o.conn == 0);
                            if let Some((k, edit)) = slot_rows(ui, &cur, &l.info(0, &cur).slots, me.map_or(-1, |k| k as i8), watching, true, left_w) {
                                match edit {
                                    SlotEdit::Team(t) => l.slots[k].team = t,
                                    SlotEdit::Color(c) => l.set_color(k, c),
                                    SlotEdit::Faction => {
                                        let f = next_faction(l.slots[k].faction);
                                        l.slots[k].faction = f;
                                        // An AI slot keeps an AI type its faction has.
                                        l.slots[k].ai = longrange::ai::kind_for(&defs, f, l.slots[k].ai);
                                    }
                                    SlotEdit::Choice(SlotChoice::Move(j)) => l.slots.swap(k, j),
                                    SlotEdit::Choice(SlotChoice::Take) => {
                                        l.take_slot(0, k);
                                    }
                                    SlotEdit::Choice(choice) => {
                                        let s = &mut l.slots[k];
                                        if s.kind == 2 {
                                            l.host.send_msg(s.conn, &S2C::Kicked(tx!("connection.kicked_removed").into()));
                                            l.host.kick(s.conn);
                                            s.name.clear();
                                            s.conn = 0;
                                        }
                                        match choice {
                                            SlotChoice::Open => s.kind = 0,
                                            SlotChoice::Closed => s.kind = 1,
                                            SlotChoice::Ai(id) => (s.kind, s.ai) = (3, AiKind::from_id(id)),
                                            _ => {}
                                        }
                                    }
                                }
                                l.dirty = true;
                            }
                            ui.label(egui::RichText::new(tr!("lobby.slots_hint")).size(12.0).weak());
                            let names: Vec<String> = l.observers.iter().map(|o| if o.conn == 0 { tr!("lobby.observer_you", o.name) } else { o.name.clone() }).collect();
                            match observer_rows(ui, &names, me.is_some(), l.observers.iter().any(|o| o.conn == 0), l.slots.iter().any(|s| s.kind == 0), true, left_w) {
                                Some(ObserverClick::Watch(w)) => {
                                    l.observe(0, w, first_faction);
                                }
                                Some(ObserverClick::Remove(k)) => {
                                    let o = &l.observers[k];
                                    if o.conn != 0 {
                                        l.host.send_msg(o.conn, &S2C::Kicked(tx!("connection.kicked_removed").into()));
                                        l.host.kick(o.conn);
                                        l.observers.remove(k);
                                        l.dirty = true;
                                    }
                                }
                                None => {}
                            }
                            if !app.message.is_empty() {
                                ui.colored_label(egui::Color32::from_rgb(255, 120, 105), &app.message);
                            }
                            ui.add_space(14.0);
                            start = ui.add_sized([left_w - 20.0, 50.0], egui::Button::new(egui::RichText::new(tr!("lobby.start_button")).size(22.0))).clicked();
                            back = ui.add_sized([left_w - 20.0, 34.0], egui::Button::new(tr!("common.back"))).clicked();
                        });
                        ui.add_space(20.0);
                        // Right: the map and the tabs with the game settings.
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            if l.tex.is_none() && l.preview.len() == PREVIEW * PREVIEW * 4 {
                                l.tex = Some(ctx.load_texture("lobby_map", egui::ColorImage::from_rgba_unmultiplied([PREVIEW, PREVIEW], &l.preview), egui::TextureOptions::LINEAR));
                            }
                            map_picture(ui, l.tex.as_ref(), &l.starts, &l.slots.iter().map(|s| s.color).collect::<Vec<_>>(), if l.mode == MODE_POINTS { &l.points } else { &[] }, &cur, pic);
                            ui.label(egui::RichText::new(l.map_label()).strong());
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut l.tab, 0, egui::RichText::new(tr!("lobby.game_options")).size(16.0));
                                ui.selectable_value(&mut l.tab, 1, egui::RichText::new(tr!("lobby.map")).size(16.0));
                            });
                            ui.separator();
                            if l.tab == 0 {
                                if ui.add_sized([right_w - 20.0, 30.0], egui::Button::new(tr!("lobby.mode_button", l.mode_label()))).clicked() {
                                    l.mode = if l.mode == MODE_POINTS { MODE_ANNIHILATION } else { MODE_POINTS };
                                    l.dirty = true;
                                }
                                if l.mode == MODE_POINTS {
                                    // Typed in by hand; 0 = the game data's value until the host changes it.
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(tr!("lobby.starting_points")).size(15.0));
                                        let mut v = l.cp_points(&cur).round().max(1.0) as u32;
                                        if ui.add(egui::DragValue::new(&mut v).range(1..=1_000_000).speed(10.0)).changed() {
                                            l.cp_start = v;
                                            l.dirty = true;
                                        }
                                        if l.cp_start == 0 {
                                            ui.label(egui::RichText::new(tr!("lobby.points_default")).weak());
                                        } else if ui.button(tr!("common.default")).on_hover_text(tr!("lobby.default_points_tip", cur.rules.cp_start_points)).clicked() {
                                            l.cp_start = 0;
                                            l.dirty = true;
                                        }
                                    });
                                    let own = l.map.as_ref().map_or(false, |m| !m.1.points.is_empty());
                                    ui.label(egui::RichText::new(tr!("lobby.points_count", l.points.len(), if own { tr!("lobby.points_by_map") } else { tr!("lobby.points_auto") })).weak());
                                }
                                // Game data: the built-in values or one of the presets (main menu -> Game data presets).
                                if ui.add_sized([right_w - 20.0, 30.0], egui::Button::new(tr!("lobby.game_data_button", l.preset_label()))).clicked() && !l.presets.is_empty() {
                                    let k = (l.preset + 1) % (l.presets.len() + 1);
                                    let name = if k == 0 { String::new() } else { l.presets[k - 1].clone() };
                                    match Defs::load_preset(&asset_root(), &name) {
                                        Ok(d) => {
                                            l.preset = k;
                                            l.rubble_blocks = d.rules.rubble_blocks_paths;
                                            let f = d.playable_factions().first().copied().unwrap_or(0) as u8;
                                            for s in l.slots.iter_mut() {
                                                s.faction = f;
                                            }
                                            world.insert_resource(d);
                                            l.dirty = true;
                                            app.message.clear();
                                        }
                                        Err(e) => app.message = tr!("lobby.preset_unusable", name, e),
                                    }
                                }
                                if l.map_choice < SIZES.len() {
                                    ui.horizontal(|ui| {
                                        if ui.add_sized([(right_w - 28.0) / 2.0, 30.0], egui::Button::new(tr!("lobby.players_button", l.players))).clicked() {
                                            l.players = if l.players >= MAX_PLAYERS { 2 } else { l.players + 1 };
                                            l.resize_slots(first_faction);
                                        }
                                        if ui.add_sized([(right_w - 28.0) / 2.0, 30.0], egui::Button::new(tr!("lobby.new_random_map"))).clicked() {
                                            l.seed = l.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) | 1;
                                        }
                                    });
                                    let biome_label = |k: usize| match k.checked_sub(1).and_then(|k| longrange::surface::BIOMES.get(k)) {
                                        Some(b) => longrange::i18n::biome_name(*b).to_string(),
                                        None => tr!("lobby.random_biome", longrange::i18n::biome_name(longrange::surface::Biome::from_seed(l.seed))),
                                    };
                                    if ui.add_sized([right_w - 20.0, 30.0], egui::Button::new(tr!("lobby.terrain_button", biome_label(l.biome)))).on_hover_text(tr!("lobby.terrain_tip")).clicked() {
                                        l.biome = (l.biome + 1) % (longrange::surface::BIOMES.len() + 1);
                                    }
                                }
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(tr!("lobby.weather_label")).size(15.0));
                                    let tip = cur.rules.weather.get(l.weather).map_or_else(|| tr!("lobby.weather_random_tip").to_string(), |w| longrange::i18n::weather_desc(w).to_string());
                                    egui::ComboBox::from_id_salt("weather").width(right_w - 120.0).selected_text(l.weather_label(&cur)).show_ui(ui, |ui| {
                                        for (k, w) in cur.rules.weather.iter().enumerate() {
                                            if ui.selectable_value(&mut l.weather, k, longrange::i18n::weather_name(w)).on_hover_text(longrange::i18n::weather_desc(w)).changed() {
                                                l.dirty = true;
                                            }
                                        }
                                        let random = cur.rules.weather.len();
                                        if ui.selectable_value(&mut l.weather, random, tr!("lobby.weather_random")).on_hover_text(tr!("lobby.weather_random_tip")).changed() {
                                            l.dirty = true;
                                        }
                                    }).response.on_hover_text(tip);
                                });
                                if ui.checkbox(&mut l.reveal_props, tr!("lobby.reveal_props")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.infantry_capture, tr!("lobby.infantry_capture")).on_hover_text(tr!("lobby.infantry_capture_tip")).changed() {
                                    l.dirty = true;
                                }
                                // Infantry dig-in is a default now: no checkbox (`HostLobby.dig_in` stays true).
                                // if ui.checkbox(&mut l.dig_in, tr!("lobby.dig_in")).on_hover_text(tr!("lobby.dig_in_tip")).changed() {
                                //     l.dirty = true;
                                // }
                                if ui.checkbox(&mut l.speed_control, tr!("lobby.speed_control")).on_hover_text(tr!("lobby.speed_control_tip")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.eco_public, tr!("lobby.eco_public")).on_hover_text(tr!("lobby.eco_public_tip")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.rubble_blocks, tr!("lobby.rubble_blocks")).on_hover_text(tr!("lobby.rubble_blocks_tip")).changed() {
                                    l.dirty = true;
                                }
                                if ui.checkbox(&mut l.repair_under_fire, tr!("lobby.repair_under_fire")).on_hover_text(tr!("lobby.repair_under_fire_tip")).changed() {
                                    l.dirty = true;
                                }
                            } else {
                                // One thumbnail per frame, so opening the tab does not stall.
                                if let Some(k) = l.thumbs.iter().position(|t| t.is_none()) {
                                    let px = longrange::data::load_map(&l.maps[k]).map(|m| view::terrain::map_preview(&m, &cur, 64)).unwrap_or_else(|_| vec![60; 64 * 64 * 4]);
                                    l.thumbs[k] = Some(ctx.load_texture(format!("thumb_{k}"), egui::ColorImage::from_rgba_unmultiplied([64, 64], &px), egui::TextureOptions::LINEAR));
                                }
                                let mut pick = None;
                                egui::ScrollArea::vertical().max_height(list_h).min_scrolled_height(list_h).show(ui, |ui| {
                                    for c in 0..SIZES.len() + l.maps.len() {
                                        ui.horizontal(|ui| {
                                            let (rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
                                            match c.checked_sub(SIZES.len()).and_then(|k| l.thumbs.get(k)).and_then(|t| t.as_ref()) {
                                                Some(t) => {
                                                    ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                                                }
                                                None => {
                                                    ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(40, 46, 54));
                                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(22.0), egui::Color32::GRAY);
                                                }
                                            }
                                            let label = match SIZES.get(c) {
                                                Some((n, name)) => tr!("lobby.random_size", tr(name), *n as f32 * CELL, *n as f32 * CELL),
                                                None => {
                                                    let k = c - SIZES.len();
                                                    let starts = l.counts.get(k).copied().unwrap_or(0);
                                                    tr!("lobby.map_players", longrange::data::split_map(&l.maps[k]).0, starts)
                                                }
                                            };
                                            if ui.add_sized([right_w - 80.0, 48.0], egui::Button::selectable(l.map_choice == c, label)).clicked() {
                                                pick = Some(c);
                                            }
                                        });
                                    }
                                });
                                if let Some(c) = pick {
                                    if c != l.map_choice {
                                        l.map_choice = c;
                                        l.resize_slots(first_faction);
                                    }
                                }
                            }
                        });
                    });
                    if std::env::var("LR_HOST").is_ok() && l.slots.iter().any(|s| s.conn != 0) {
                        // Some seconds in the lobby first, the way people start.
                        static JOINED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
                        start = JOINED.get_or_init(std::time::Instant::now).elapsed().as_secs() >= 8;
                    }
                    if start && !l.slots.iter().any(|s| s.kind >= 2) {
                        app.message = tr!("lobby.nobody_plays").into();
                        start = false;
                    }
                    if l.dirty {
                        l.dirty = false;
                        let conns: Vec<u32> = l.slots.iter().map(|s| s.conn).chain(l.observers.iter().map(|o| o.conn)).filter(|c| *c != 0).collect();
                        let sum = {
                            use std::hash::{Hash, Hasher};
                            let mut h = std::collections::hash_map::DefaultHasher::new();
                            l.preview.hash(&mut h);
                            h.finish()
                        };
                        for c in conns {
                            let mut info = l.info(c, world.resource::<Defs>());
                            if l.sent_preview.contains(&(c, sum)) {
                                info.preview = vec![];
                                info.preview_same = true;
                            } else {
                                l.sent_preview.retain(|s| s.0 != c);
                                l.sent_preview.push((c, sum));
                            }
                            l.host.send_msg(c, &S2C::Lobby(info));
                        }
                        l.host.advertise(l.ad(world.resource::<Defs>()));
                    }
                    if start {
                        if let Screen::HostLobby(l) = std::mem::replace(&mut app.screen, Screen::Menu) {
                            match start_game(world, l) {
                                Ok(s) => next = Some(Screen::Game(s)),
                                Err(e) => app.message = e,
                            }
                        }
                    } else if back {
                        next = Some(Screen::Menu);
                    }
                }
                Screen::ClientLobby(l) => {
                    let mut lost: Option<String> = None;
                    let mut started: Option<(ClientSim, Option<Recorder>)> = None;
                    loop {
                        match l.client.frames.try_recv() {
                            Ok(Some((TAG_MSG, data))) => match bincode::deserialize::<S2C>(&data) {
                                Ok(S2C::Lobby(mut i)) => {
                                    if i.preview_same {
                                        i.preview = l.info.as_mut().map(|o| std::mem::take(&mut o.preview)).unwrap_or_default();
                                    }
                                    l.info = Some(i);
                                }
                                Ok(S2C::Start { map, you, data }) => {
                                    // The host plays with other game data than ours: use the host's for this game.
                                    let mut keep_pack = None;
                                    if let Some(pack) = data {
                                        match Defs::from_pack(pack.clone()) {
                                            Ok(d) => {
                                                pack.store_assets(&asset_root());
                                                world.insert_resource(d);
                                                keep_pack = Some(pack);
                                            }
                                            Err(e) => lost = Some(tr!("connection.host_data_unusable", e)),
                                        }
                                    }
                                    // A premade map or a preset this player lacks is theirs from now on.
                                    let file = l.info.as_ref().map(|i| i.map_file.clone()).unwrap_or_default();
                                    // (A variant of a map with several is the host's file; ours is the whole map.)
                                    let keep = (!file.is_empty() && longrange::data::split_map(&file).1.is_none()).then(|| (map.clone(), file));
                                    keep_downloads(keep, keep_pack);
                                    l.pending = Some((map, you));
                                }
                                Ok(S2C::Kicked(why)) => lost = Some(tr(&why).to_string()),
                                Ok(_) => {}
                                Err(_) => lost = Some(tr!("connection.protocol_mismatch").into()),
                            },
                            Ok(Some((_, data))) => {
                                if let (Some((map, you)), Ok(snap)) = (l.pending.take(), bincode::deserialize::<Snapshot>(&data)) {
                                    let rec = start_recording(world, &map, &snap, you);
                                    join_game(world, map, &snap);
                                    view::start_view(world, you, true);
                                    started = Some((ClientSim::new(you, snap), rec));
                                    break;
                                }
                            }
                            Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                lost.get_or_insert(tr!("connection.disconnected").into());
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    ui.label(egui::RichText::new(tr!("lobby.game_lobby")).size(34.0).color(egui::Color32::from_rgb(255, 215, 100)));
                    ui.add_space(12.0);
                    let mut back = false;
                    match l.info.clone() {
                        Some(i) => {
                            let side = i.preview_side as usize;
                            let sum = i.preview.iter().step_by(97).fold(i.preview.len() as u64, |h, b| h.wrapping_mul(31).wrapping_add(*b as u64));
                            if l.tex.as_ref().map_or(true, |t| t.0 != sum) && side > 0 && i.preview.len() == side * side * 4 {
                                l.tex = Some((sum, ctx.load_texture("lobby_map", egui::ColorImage::from_rgba_unmultiplied([side, side], &i.preview), egui::TextureOptions::LINEAR)));
                            }
                            ui.horizontal_top(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(left_w);
                                    if let Some((k, edit)) = slot_rows(ui, &defs, &i.slots, i.you, i.observing, false, left_w) {
                                        match edit {
                                            SlotEdit::Faction => l.client.send(&C2S::Faction(next_faction(i.slots[k].faction))),
                                            SlotEdit::Team(t) => l.client.send(&C2S::Team(t)),
                                            SlotEdit::Color(c) => l.client.send(&C2S::Color(c)),
                                            SlotEdit::Choice(SlotChoice::Move(j)) => l.client.send(&C2S::Slot(j as u8)),
                                            SlotEdit::Choice(SlotChoice::Take) => l.client.send(&C2S::Slot(k as u8)),
                                            SlotEdit::Choice(_) => {}
                                        }
                                    }
                                    if let Some(ObserverClick::Watch(w)) = observer_rows(ui, &i.observers, i.you >= 0, i.observing, i.slots.iter().any(|s| s.kind == 0), false, left_w) {
                                        l.client.send(&C2S::Observe(w));
                                    }
                                    ui.add_space(8.0);
                                    ui.label(tr!("lobby.waiting_for_host"));
                                    ui.add_space(14.0);
                                    back = ui.add_sized([left_w - 20.0, 34.0], egui::Button::new(tr!("lobby.leave"))).clicked();
                                });
                                ui.add_space(20.0);
                                ui.vertical(|ui| {
                                    ui.set_width(right_w);
                                    map_picture(ui, l.tex.as_ref().map(|t| &t.1), &i.starts, &i.slots.iter().map(|s| s.color).collect::<Vec<_>>(), &i.points, &defs, pic);
                                    ui.label(egui::RichText::new(&i.map_name).strong());
                                    // What the game will download from the host.
                                    if !i.map_file.is_empty() {
                                        if l.have_map.as_ref().map_or(true, |h| h.0 != i.map_file) {
                                            l.have_map = Some((i.map_file.clone(), longrange::data::map_dir(&i.map_file).join("map.json").exists()));
                                        }
                                        let have = l.have_map.as_ref().map_or(false, |h| h.1);
                                        ui.label(egui::RichText::new(if have { tr!("lobby.map_here") } else { tr!("lobby.map_download") }).weak());
                                    }
                                    let preset = if i.preset.is_empty() { tr!("lobby.built_in").to_string() } else { i.preset.clone() };
                                    if i.data_hash == defs.hash {
                                        ui.label(egui::RichText::new(tr!("lobby.data_same", preset)).weak());
                                    } else {
                                        ui.label(egui::RichText::new(tr!("lobby.data_download", preset)).color(egui::Color32::from_rgb(240, 200, 110)));
                                    }
                                    ui.add_space(6.0);
                                    ui.label(egui::RichText::new(tr!("lobby.game_options")).size(16.0));
                                    ui.separator();
                                    ui.label(&i.extra);
                                });
                            });
                        }
                        None => {
                            ui.label(tr!("lobby.connecting"));
                            ui.add_space(10.0);
                            back = ui.add_sized([left_w - 20.0, 34.0], egui::Button::new(tr!("lobby.leave"))).clicked();
                        }
                    }
                    if let Some((sim, rec)) = started {
                        if let Screen::ClientLobby(l) = std::mem::replace(&mut app.screen, Screen::Menu) {
                            next = Some(Screen::Game(Session { role: Role::Client { client: l.client, sim, heard: 0.0, rejoin: None, skip: vec![], verify: false }, acc: 0.0, paused: None, held: vec![], speed_sent: 1.0, rec }));
                        }
                    } else if let Some(why) = lost {
                        app.message = why;
                        next = Some(Screen::Browse(Browser::new()));
                    } else if back {
                        next = Some(Screen::Browse(Browser::new()));
                    }
                }
                Screen::Browse(b) => {
                    b.disc.poll(dt);
                    let join = browser_ui(ui, &ctx, b, &defs, &mut app.ip, &app.message, lobby_w, lobby_h);
                    match join {
                        Some(BrowserAction::Join(addr)) => match Client::connect(&addr, &app.name, defs.hash) {
                            Ok(client) => {
                                next = Some(Screen::ClientLobby(ClientLobby { client, info: None, pending: None, tex: None, have_map: None }));
                                app.message.clear();
                            }
                            Err(e) => app.message = e,
                        },
                        Some(BrowserAction::Back) => {
                            next = Some(Screen::Menu);
                            app.message.clear();
                        }
                        None => {}
                    }
                }
                Screen::Replays(r) => match replays_ui(ui, r, &app.message, lobby_w, lobby_h) {
                    Some(ReplayAction::Watch(path)) => match start_replay(world, &path, &app.base_defs) {
                        Ok(s) => {
                            next = Some(Screen::Game(s));
                            app.message.clear();
                        }
                        Err(e) => {
                            restore_defs(world, &app.base_defs);
                            app.message = tr!("replays.load_failed", e);
                        }
                    },
                    Some(ReplayAction::Back) => {
                        next = Some(Screen::Menu);
                        app.message.clear();
                    }
                    None => {}
                },
                Screen::Game(_) | Screen::Presets(_) => {}
            }
        });
        });
    });
    if let Screen::Presets(p) = &mut app.screen {
        if presets_ui(&ctx, p) {
            next = Some(Screen::Menu);
        }
    }
    if app.settings_open && next.is_none() {
        use longrange::settings::{settings_ui, RenderErrors, Settings, StartSettings};
        let mut s = world.resource::<Settings>().clone();
        let started = world.resource::<StartSettings>().0.clone();
        let errors = world.get_resource::<RenderErrors>().map(|e| e.0.clone()).unwrap_or_default();
        let adapter = longrange::settings::adapter_line(world);
        let mut close = false;
        egui::Window::new("settings").title_bar(false).resizable(false).frame(egui::Frame::NONE).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
            longrange::theme::panel(ui, egui::Color32::from_rgba_unmultiplied(12, 16, 21, 240), |ui| {
                egui::ScrollArea::vertical().max_height((screen.height() - 40.0).max(100.0)).auto_shrink([true, true]).show(ui, |ui| {
                    close = settings_ui(ui, &mut s, &started, &adapter, &errors, false);
                });
            });
        });
        if s != *world.resource::<Settings>() {
            world.insert_resource(s);
        }
        if close {
            app.settings_open = false;
        }
    }
    if matches!(app.screen, Screen::Menu) && next.is_none() {
        if let Some(u) = &app.update {
            if update_ui(&ctx, u) {
                app.update = None;
            }
        }
    }
    if let Some(n) = next {
        if matches!(n, Screen::Menu | Screen::Browse(_)) {
            restore_defs(world, &app.base_defs);
        }
        app.screen = n;
    }
    world.insert_non_send(app);
}
