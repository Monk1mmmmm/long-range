//! Post-game statistics window (`hud::hud` shows its button when the game is over): what every
//! player produced, reclaimed, spent and wasted (graphs over time, column charts, a table), and
//! what they built, destroyed and lost, in total and by unit type. Everything comes from
//! `Game.stats`, which the simulation keeps (`sim::Stats`), so replays and observers see it too.
//! The window draws a `replay::StatsSheet` (the same numbers without the game): in a game one made
//! from `Game.stats`, in the replay list the one the file kept (`replay::stats`).

use crate::replay::StatsSheet;
use crate::sim::{Count, Tally};
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Sense, Stroke};

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

const TEXT: Color32 = Color32::from_rgb(200, 208, 218);
const DIM: Color32 = Color32::from_rgb(130, 140, 153);
const GRID: Color32 = Color32::from_rgb(44, 51, 62);
const AXIS: Color32 = Color32::from_rgb(90, 100, 115);
const GOLD: Color32 = Color32::from_rgb(255, 215, 100);

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

/// 1234 -> "1.2k", 2500000 -> "2.5M".
fn compact(v: f64) -> String {
    let a = v.abs();
    if a >= 1.0e6 {
        format!("{:.2}M", v / 1.0e6)
    } else if a >= 1.0e4 {
        format!("{:.1}k", v / 1.0e3)
    } else if a >= 1.0e3 {
        format!("{:.2}k", v / 1.0e3)
    } else {
        format!("{:.0}", v)
    }
}

fn clock(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A round step so that `max` takes about `n` of them, and the top of the axis.
fn nice_axis(max: f64, n: f64) -> (f64, f64) {
    let raw = (max.max(1.0) / n).max(1e-9);
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|k| k * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
    (step, (max / step).ceil().max(1.0) * step)
}

/// Whether the window is open, and which tab and metric it shows.
#[derive(Clone, Copy, Default, Debug)]
pub struct StatsUi {
    pub open: bool,
    pub tab: u8,
    pub metric: u8,
}

/// One player's cumulative production over time: (seconds, amount), from the samples taken every
/// `STATS_EVERY` ticks and, last, the total now. `which` 0 = mass, 1 = energy.
fn curve(game: &StatsSheet, p: usize, which: usize) -> Vec<(f32, f32)> {
    let mut pts = vec![(0.0, 0.0)];
    if let Some(s) = game.series.get(p) {
        for (i, v) in s.iter().enumerate() {
            pts.push(((i as u32 + 1) as f32 * game.every.max(1) as f32 / 10.0, v[which]));
        }
    }
    let end = game.tick as f32 / 10.0;
    let t = tally(game, p);
    let now = if which == 0 { t.mass_in } else { t.energy_in } as f32;
    if pts.last().map_or(true, |l| l.0 < end) {
        pts.push((end, now));
    }
    pts
}

fn value_at(pts: &[(f32, f32)], t: f32) -> f32 {
    for w in pts.windows(2) {
        if t <= w[1].0 {
            let k = ((t - w[0].0) / (w[1].0 - w[0].0).max(1e-6)).clamp(0.0, 1.0);
            return w[0].1 + (w[1].1 - w[0].1) * k;
        }
    }
    pts.last().map_or(0.0, |l| l.1)
}

/// Lines over time, one per player, with a guide and a tooltip under the pointer.
fn line_chart(ui: &mut egui::Ui, size: egui::Vec2, title: &str, lines: &[(Color32, String, Vec<(f32, f32)>)]) {
    let (resp, painter) = ui.allocate_painter(size, Sense::hover());
    let r = resp.rect;
    painter.rect_filled(r, 0.0, rgba(12, 15, 20, 255));
    painter.text(Pos2::new(r.min.x + 10.0, r.min.y + 8.0), Align2::LEFT_TOP, title, font(14.0), GOLD);
    let plot = egui::Rect::from_min_max(Pos2::new(r.min.x + 56.0, r.min.y + 30.0), Pos2::new(r.max.x - 14.0, r.max.y - 24.0));
    let xmax = lines.iter().flat_map(|l| l.2.last()).map(|p| p.0).fold(10.0f32, f32::max);
    let ymax = lines.iter().flat_map(|l| l.2.last()).map(|p| p.1 as f64).fold(1.0, f64::max);
    let (ystep, ytop) = nice_axis(ymax, 4.0);
    let at = |x: f32, y: f64| Pos2::new(plot.min.x + plot.width() * x / xmax, plot.max.y - plot.height() * (y / ytop) as f32);
    let mut y = 0.0;
    while y <= ytop + ystep * 0.01 {
        let p = at(0.0, y);
        painter.line_segment([p, Pos2::new(plot.max.x, p.y)], Stroke::new(1.0, if y == 0.0 { AXIS } else { GRID }));
        painter.text(Pos2::new(plot.min.x - 6.0, p.y), Align2::RIGHT_CENTER, compact(y), font(11.0), DIM);
        y += ystep;
    }
    let xstep = [30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0].into_iter().find(|s| xmax / s <= 7.0).unwrap_or(3600.0);
    let mut x = 0.0;
    while x <= xmax + 0.01 {
        let p = at(x, 0.0);
        painter.line_segment([p, Pos2::new(p.x, plot.min.y)], Stroke::new(1.0, GRID));
        painter.text(Pos2::new(p.x, plot.max.y + 4.0), Align2::CENTER_TOP, clock(x), font(11.0), DIM);
        x += xstep;
    }
    for (c, _, pts) in lines {
        let shape: Vec<Pos2> = pts.iter().map(|p| at(p.0, p.1 as f64)).collect();
        painter.add(egui::Shape::line(shape, Stroke::new(2.0, *c)));
    }
    if let Some(m) = resp.hover_pos().filter(|m| plot.contains(*m)) {
        let t = (m.x - plot.min.x) / plot.width() * xmax;
        painter.line_segment([Pos2::new(m.x, plot.min.y), Pos2::new(m.x, plot.max.y)], Stroke::new(1.0, rgba(255, 255, 255, 90)));
        for (c, _, pts) in lines {
            painter.circle_filled(at(t, value_at(pts, t) as f64), 3.5, *c);
        }
        resp.on_hover_ui_at_pointer(|ui| {
            ui.label(egui::RichText::new(clock(t)).strong().color(GOLD));
            let mut rows: Vec<_> = lines.iter().map(|(c, n, pts)| (value_at(pts, t), *c, n)).collect();
            rows.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (v, c, n) in rows {
                ui.label(egui::RichText::new(format!("{}: {}", n, compact(v as f64))).color(c));
            }
        });
    }
}

/// Groups of columns: one group per category, one column per player in the player's colour.
fn column_chart(ui: &mut egui::Ui, size: egui::Vec2, title: &str, cats: &[(&str, Vec<f64>)], players: &[(Color32, String)]) {
    let (resp, painter) = ui.allocate_painter(size, Sense::hover());
    let r = resp.rect;
    painter.rect_filled(r, 0.0, rgba(12, 15, 20, 255));
    painter.text(Pos2::new(r.min.x + 10.0, r.min.y + 8.0), Align2::LEFT_TOP, title, font(14.0), GOLD);
    let plot = egui::Rect::from_min_max(Pos2::new(r.min.x + 56.0, r.min.y + 46.0), Pos2::new(r.max.x - 14.0, r.max.y - 26.0));
    let ymax = cats.iter().flat_map(|c| c.1.iter().copied()).fold(1.0, f64::max);
    let (ystep, ytop) = nice_axis(ymax, 4.0);
    let ypos = |y: f64| plot.max.y - plot.height() * (y / ytop) as f32;
    let mut y = 0.0;
    while y <= ytop + ystep * 0.01 {
        let py = ypos(y);
        painter.line_segment([Pos2::new(plot.min.x, py), Pos2::new(plot.max.x, py)], Stroke::new(1.0, if y == 0.0 { AXIS } else { GRID }));
        painter.text(Pos2::new(plot.min.x - 6.0, py), Align2::RIGHT_CENTER, compact(y), font(11.0), DIM);
        y += ystep;
    }
    let slot = plot.width() / cats.len().max(1) as f32;
    let n = players.len().max(1) as f32;
    let col_w = ((slot * 0.8) / n).min(46.0);
    for (k, (name, vals)) in cats.iter().enumerate() {
        let cx = plot.min.x + slot * (k as f32 + 0.5);
        let x0 = cx - col_w * n * 0.5;
        for (i, v) in vals.iter().enumerate() {
            let top = ypos(*v);
            let c = players.get(i).map_or(TEXT, |p| p.0);
            let col = egui::Rect::from_min_max(Pos2::new(x0 + col_w * i as f32 + 1.0, top.min(plot.max.y - 1.0)), Pos2::new(x0 + col_w * (i as f32 + 1.0) - 1.0, plot.max.y));
            painter.rect_filled(col, 0.0, c);
            if col_w >= 30.0 && *v > 0.0 {
                painter.text(Pos2::new(col.center().x, col.min.y - 2.0), Align2::CENTER_BOTTOM, compact(*v), font(10.5), TEXT);
            }
        }
        painter.text(Pos2::new(cx, plot.max.y + 5.0), Align2::CENTER_TOP, *name, font(12.0), TEXT);
    }
    if let Some(m) = resp.hover_pos().filter(|m| plot.contains(*m)) {
        let k = (((m.x - plot.min.x) / slot) as usize).min(cats.len().saturating_sub(1));
        if let Some((name, vals)) = cats.get(k) {
            resp.on_hover_ui_at_pointer(|ui| {
                ui.label(egui::RichText::new(*name).strong().color(GOLD));
                for (i, v) in vals.iter().enumerate() {
                    if let Some((c, n)) = players.get(i) {
                        ui.label(egui::RichText::new(format!("{}: {}", n, compact(*v))).color(*c));
                    }
                }
            });
        }
    }
}

/// One player's pair of stacked columns: in (earned below, reclaimed on top) and out (spent
/// below, wasted on top). Same colour for the player, the top part lighter.
struct Pair {
    colour: Color32,
    name: String,
    /// `[column][part]`: column 0 = in, 1 = out; part 0 = earned / spent, 1 = reclaimed / wasted.
    v: [[f64; 2]; 2],
}

fn light(c: Color32) -> Color32 {
    let k = |x: u8| (x as f32 + (255.0 - x as f32) * 0.55) as u8;
    Color32::from_rgb(k(c.r()), k(c.g()), k(c.b()))
}

/// Per player two stacked columns: what came in (earned + reclaimed) and what went out (spent +
/// wasted). `parts` names the four pieces in the tooltip: earned, reclaimed, spent, wasted.
fn stacked_chart(ui: &mut egui::Ui, size: egui::Vec2, title: &str, pairs: &[Pair], ends: [&str; 2], parts: [&str; 4]) {
    let (resp, painter) = ui.allocate_painter(size, Sense::hover());
    let r = resp.rect;
    painter.rect_filled(r, 0.0, rgba(12, 15, 20, 255));
    painter.text(Pos2::new(r.min.x + 10.0, r.min.y + 8.0), Align2::LEFT_TOP, title, font(14.0), GOLD);
    let plot = egui::Rect::from_min_max(Pos2::new(r.min.x + 56.0, r.min.y + 46.0), Pos2::new(r.max.x - 14.0, r.max.y - 44.0));
    let ymax = pairs.iter().flat_map(|p| p.v.iter().map(|c| c[0] + c[1])).fold(1.0, f64::max);
    let (ystep, ytop) = nice_axis(ymax, 5.0);
    let ypos = |y: f64| plot.max.y - plot.height() * (y / ytop) as f32;
    let mut y = 0.0;
    while y <= ytop + ystep * 0.01 {
        let py = ypos(y);
        painter.line_segment([Pos2::new(plot.min.x, py), Pos2::new(plot.max.x, py)], Stroke::new(1.0, if y == 0.0 { AXIS } else { GRID }));
        painter.text(Pos2::new(plot.min.x - 6.0, py), Align2::RIGHT_CENTER, compact(y), font(11.0), DIM);
        y += ystep;
    }
    let slot = plot.width() / pairs.len().max(1) as f32;
    let col_w = (slot * 0.36).min(90.0);
    let gap = (slot * 0.04).min(10.0);
    for (k, pair) in pairs.iter().enumerate() {
        let cx = plot.min.x + slot * (k as f32 + 0.5);
        for (j, col) in pair.v.iter().enumerate() {
            let x0 = if j == 0 { cx - gap - col_w } else { cx + gap };
            let mut base = 0.0;
            for (i, v) in col.iter().enumerate() {
                let (y0, y1) = (ypos(base), ypos(base + v));
                base += v;
                if *v <= 0.0 {
                    continue;
                }
                let rect = egui::Rect::from_min_max(Pos2::new(x0, y1.min(y0 - 1.0)), Pos2::new(x0 + col_w, y0));
                painter.rect_filled(rect, 0.0, if i == 0 { pair.colour } else { light(pair.colour) });
                if rect.height() >= 15.0 && col_w >= 38.0 {
                    painter.text(rect.center(), Align2::CENTER_CENTER, compact(*v), font(11.0), if i == 0 { Color32::WHITE } else { Color32::BLACK });
                }
            }
            let mid = x0 + col_w * 0.5;
            let top = ypos(base).min(plot.max.y - 1.0);
            if base > 0.0 && col_w >= 38.0 {
                painter.text(Pos2::new(mid, top - 2.0), Align2::CENTER_BOTTOM, compact(base), font(11.0), TEXT);
            }
            painter.text(Pos2::new(mid, plot.max.y + 4.0), Align2::CENTER_TOP, ends[j], font(11.0), DIM);
        }
        painter.text(Pos2::new(cx, plot.max.y + 20.0), Align2::CENTER_TOP, &pair.name, font(13.0), pair.colour);
    }
    if let Some(m) = resp.hover_pos().filter(|m| plot.contains(*m)) {
        let k = (((m.x - plot.min.x) / slot) as usize).min(pairs.len().saturating_sub(1));
        if let Some(pair) = pairs.get(k) {
            resp.on_hover_ui_at_pointer(|ui| {
                ui.label(egui::RichText::new(&pair.name).strong().color(pair.colour));
                for (n, v) in [(parts[0], pair.v[0][0]), (parts[1], pair.v[0][1]), (parts[2], pair.v[1][0]), (parts[3], pair.v[1][1])] {
                    ui.label(egui::RichText::new(format!("{}: {}", n, compact(v))).color(TEXT));
                }
            });
        }
    }
}

fn legend(ui: &mut egui::Ui, players: &[(Color32, String)]) {
    ui.horizontal_wrapped(|ui| {
        for (c, n) in players {
            let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, *c);
            ui.label(egui::RichText::new(n).color(*c));
            ui.add_space(8.0);
        }
    });
}

fn tally(game: &StatsSheet, p: usize) -> Tally {
    game.total.get(p).copied().unwrap_or_default()
}

fn economy(ui: &mut egui::Ui, game: &StatsSheet, players: &[(Color32, String)], w: f32, h: f32) {
    legend(ui, players);
    ui.add_space(4.0);
    let half = ((w - 12.0) * 0.5).floor();
    ui.horizontal(|ui| {
        for (which, title) in [(0usize, tr!("hud_stats.mass_graph")), (1, tr!("hud_stats.energy_graph"))] {
            let lines: Vec<_> = players.iter().enumerate().map(|(p, (c, n))| (*c, n.clone(), curve(game, p, which))).collect();
            line_chart(ui, egui::vec2(half, (h * 0.5).max(260.0)), title, &lines);
        }
    });
    ui.add_space(6.0);
    ui.label(egui::RichText::new(tr!("hud_stats.stack_note")).color(DIM));
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        for (which, title) in [(0usize, tr!("hud_stats.mass_columns")), (1, tr!("hud_stats.energy_columns"))] {
            let pairs: Vec<Pair> = players
                .iter()
                .enumerate()
                .map(|(p, (c, n))| {
                    let t = tally(game, p);
                    let v = if which == 0 { [[t.mass_in, t.mass_reclaimed], [t.mass_spent, t.mass_wasted]] } else { [[t.energy_in, t.energy_reclaimed], [t.energy_spent, t.energy_wasted]] };
                    Pair { colour: *c, name: n.clone(), v }
                })
                .collect();
            let parts = [tr!("hud_stats.earned"), tr!("hud_stats.reclaimed"), tr!("hud_stats.spent"), tr!("hud_stats.wasted")];
            stacked_chart(ui, egui::vec2(half, (h * 0.45).max(260.0)), title, &pairs, [tr!("hud_stats.col_in"), tr!("hud_stats.col_out")], parts);
        }
    });
    ui.add_space(8.0);
    // Exact numbers. The share wasted is of everything that came in (produced + reclaimed).
    egui::Grid::new("stats_eco").num_columns(11).spacing([14.0, 4.0]).striped(true).show(ui, |ui| {
        let head = |ui: &mut egui::Ui, t: &str, tip: &str| {
            ui.label(egui::RichText::new(t).strong().color(GOLD)).on_hover_text(tip);
        };
        ui.label("");
        ui.label(egui::RichText::new(tr!("hud_stats.mass")).strong().color(rgba(120, 200, 255, 255)));
        for _ in 0..4 {
            ui.label("");
        }
        ui.label(egui::RichText::new(tr!("hud_stats.energy")).strong().color(rgba(255, 220, 90, 255)));
        for _ in 0..4 {
            ui.label("");
        }
        ui.end_row();
        head(ui, tr!("hud_stats.player"), "");
        for _ in 0..2 {
            head(ui, tr!("hud_stats.earned"), tr!("hud_stats.earned_tip"));
            head(ui, tr!("hud_stats.reclaimed"), tr!("hud_stats.reclaimed_tip"));
            head(ui, tr!("hud_stats.spent"), tr!("hud_stats.spent_tip"));
            head(ui, tr!("hud_stats.wasted"), tr!("hud_stats.wasted_tip"));
            head(ui, tr!("hud_stats.waste_share"), tr!("hud_stats.waste_share_tip"));
        }
        ui.end_row();
        for (p, (c, n)) in players.iter().enumerate() {
            let t = tally(game, p);
            ui.label(egui::RichText::new(n).strong().color(*c));
            for (a, b, s, wst) in [(t.mass_in, t.mass_reclaimed, t.mass_spent, t.mass_wasted), (t.energy_in, t.energy_reclaimed, t.energy_spent, t.energy_wasted)] {
                ui.label(compact(a));
                ui.label(compact(b));
                ui.label(compact(s));
                ui.label(compact(wst));
                ui.label(if a + b > 0.0 { format!("{:.1}%", 100.0 * wst / (a + b)) } else { "-".to_string() });
            }
            ui.end_row();
        }
    });
}

fn units(ui: &mut egui::Ui, game: &StatsSheet, players: &[(Color32, String)], metric: &mut u8, w: f32) {
    let n = players.len();
    let sum = |p: usize, f: fn(&Count) -> u32| -> f64 { game.units.iter().filter(|u| u.player as usize == p).map(|u| f(&u.count) as f64).sum() };
    let cats: Vec<(&str, Vec<f64>)> = vec![
        (tr!("hud_stats.built"), (0..n).map(|p| sum(p, |c| c.built)).collect()),
        (tr!("hud_stats.killed"), (0..n).map(|p| sum(p, |c| c.killed)).collect()),
        (tr!("hud_stats.lost"), (0..n).map(|p| sum(p, |c| c.lost)).collect()),
    ];
    legend(ui, players);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let cw = (w * 0.45).floor();
        column_chart(ui, egui::vec2(cw, 280.0), tr!("hud_stats.units_totals"), &cats, players);
        ui.vertical(|ui| {
            egui::Grid::new("stats_units_total").num_columns(4).spacing([18.0, 5.0]).striped(true).show(ui, |ui| {
                ui.label("");
                for (name, _) in &cats {
                    ui.label(egui::RichText::new(*name).strong().color(GOLD));
                }
                ui.end_row();
                for (p, (c, name)) in players.iter().enumerate() {
                    ui.label(egui::RichText::new(name).strong().color(*c));
                    for (_, v) in &cats {
                        ui.label(format!("{}", v[p] as u32));
                    }
                    ui.end_row();
                }
            });
        });
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tr!("hud_stats.by_type")).strong().color(GOLD));
        ui.add_space(10.0);
        for (k, (name, _)) in cats.iter().enumerate() {
            ui.selectable_value(metric, k as u8, *name);
        }
    });
    ui.add_space(4.0);
    let pick = |c: &Count| match *metric {
        0 => c.built,
        1 => c.killed,
        _ => c.lost,
    };
    // (first index in `game.units`, unit) and counts by player.
    let mut rows: Vec<((usize, &crate::replay::SheetUnit), Vec<u32>)> = vec![];
    for (k, u) in game.units.iter().enumerate() {
        let p = u.player as usize;
        let v = pick(&u.count);
        if p >= n || v == 0 {
            continue;
        }
        match rows.iter_mut().find(|r| r.0 .1.id == u.id) {
            Some(r) => r.1[p] += v,
            None => {
                let mut counts = vec![0; n];
                counts[p] = v;
                rows.push(((k, u), counts));
            }
        }
    }
    rows.sort_by_key(|r| (std::cmp::Reverse(r.1.iter().sum::<u32>()), r.0 .0));
    if rows.is_empty() {
        ui.label(egui::RichText::new(tr!("hud_stats.nothing")).color(DIM));
        return;
    }
    let max = rows.iter().flat_map(|r| r.1.iter().copied()).max().unwrap_or(1).max(1);
    let name_w = 180.0;
    let cell_w = ((w - name_w - 70.0) / n as f32).clamp(54.0, 110.0);
    egui::Grid::new("stats_units_types").num_columns(n + 2).spacing([4.0, 3.0]).show(ui, |ui| {
        ui.label("");
        for (c, name) in players {
            ui.add_sized([cell_w, 16.0], egui::Label::new(egui::RichText::new(name).strong().color(*c)).truncate());
        }
        ui.label(egui::RichText::new(tr!("hud_stats.total")).strong().color(GOLD));
        ui.end_row();
        for ((_, u), counts) in &rows {
            let name = crate::i18n::data_text(&format!("units.{}.name", u.id), &u.name);
            ui.add_sized([name_w, 18.0], egui::Label::new(egui::RichText::new(name).color(TEXT)).truncate());
            for (p, v) in counts.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(egui::vec2(cell_w, 18.0), Sense::hover());
                if *v > 0 {
                    let bar = egui::Rect::from_min_size(r.min, egui::vec2(r.width() * *v as f32 / max as f32, r.height()));
                    ui.painter().rect_filled(bar, 0.0, players[p].0.gamma_multiply(0.45));
                    ui.painter().text(Pos2::new(r.min.x + 5.0, r.center().y), Align2::LEFT_CENTER, format!("{}", v), font(13.0), Color32::WHITE);
                } else {
                    ui.painter().text(Pos2::new(r.min.x + 5.0, r.center().y), Align2::LEFT_CENTER, "-", font(13.0), DIM);
                }
            }
            ui.label(egui::RichText::new(format!("{}", counts.iter().sum::<u32>())).strong());
            ui.end_row();
        }
    });
}

/// The window: shown while `view.open`. Esc or the close button shuts it. `subtitle`: shown
/// after the game time (the replay list names the game).
pub fn stats_window(ctx: &egui::Context, view: &mut StatsUi, game: &StatsSheet, subtitle: &str, esc: bool) {
    if !view.open {
        return;
    }
    let players: Vec<(Color32, String)> = game.players.iter().map(|pl| (Color32::from_rgb(pl.rgb[0], pl.rgb[1], pl.rgb[2]), pl.name.clone())).collect();
    let screen = ctx.content_rect();
    // The whole screen (less the window frame's margin and stroke).
    let (w, h) = ((screen.width() - 16.0).max(560.0), (screen.height() - 16.0).max(300.0));
    let mut close = esc;
    egui::Window::new("game_stats").title_bar(false).resizable(false).collapsible(false).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).fixed_size([w, h]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr!("hud_stats.title")).size(22.0).strong().color(Color32::WHITE));
            ui.add_space(12.0);
            ui.label(egui::RichText::new(clock(game.tick as f32 / 10.0)).size(16.0).color(DIM));
            if !subtitle.is_empty() {
                ui.add_space(8.0);
                ui.add(egui::Label::new(egui::RichText::new(subtitle).size(14.0).color(DIM)).truncate());
            }
            ui.add_space(20.0);
            ui.selectable_value(&mut view.tab, 0, tr!("hud_stats.tab_economy"));
            ui.selectable_value(&mut view.tab, 1, tr!("hud_stats.tab_units"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr!("hud_stats.close")).clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let inner = w - 40.0;
            if view.tab == 0 {
                economy(ui, game, &players, inner, h - 70.0);
            } else {
                units(ui, game, &players, &mut view.metric, inner);
            }
        });
    });
    if close {
        view.open = false;
    }
}

/// The button under the VICTORY / DEFEAT banner: opens the window.
pub fn stats_button(ctx: &egui::Context, view: &mut StatsUi, sw: f32, y: f32) {
    if view.open {
        return;
    }
    egui::Area::new(egui::Id::new("stats_button")).order(egui::Order::Foreground).pivot(Align2::CENTER_TOP).fixed_pos(Pos2::new(sw * 0.5, y)).show(ctx, |ui| {
        // The main menu's plate button (cut corners, bold caps, amber bar on hover).
        if crate::theme::menu_button(ui, &tr!("hud_stats.button"), egui::vec2(260.0, 40.0), true).clicked() {
            view.open = true;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Defs;
    use crate::sim::{Game, Player};
    use bevy::prelude::default;

    /// Runs the window through egui with a made-up game: both tabs and every metric, at a few
    /// window sizes, with and without data. Catches panics and egui's layout asserts.
    #[test]
    fn window_runs() {
        let defs = Defs::load(&crate::data::asset_root()).expect("game data");
        let mut game = Game::default();
        for k in 0..4u8 {
            game.players.push(Player { name: format!("Player {k}"), team: k % 2, color: k, alive: true, ..default() });
        }
        let mut view = StatsUi::default();
        let draw = |game: &Game, view: &mut StatsUi, w: f32, h: f32| {
            let sheet = StatsSheet::new(game, &defs);
            let ctx = egui::Context::default();
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h)));
            for _ in 0..2 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    let ctx = ui.ctx().clone();
                    stats_button(&ctx, view, w, 100.0);
                    stats_window(&ctx, view, &sheet, "Map", false);
                });
                out.textures_delta.clear();
                assert!(!out.shapes.is_empty());
            }
        };
        view.open = true;
        for (w, h) in [(1280.0, 800.0), (700.0, 500.0)] {
            for tab in 0..2 {
                for metric in 0..3 {
                    view.tab = tab;
                    view.metric = metric;
                    draw(&game, &mut view, w, h);
                }
            }
        }
        // With numbers.
        game.tick = 3000;
        for p in 0..4usize {
            for i in 0..30 {
                game.stats.sample(4);
                let t = game.stats.tally(p as u8);
                t.mass_in += 10.0 * (p + 1) as f64 * i as f64;
                t.energy_in += 300.0 * (p + 1) as f64;
                t.mass_wasted += 5.0;
            }
            for d in 0..8u16 {
                *game.stats.count(p as u8, d) = Count { built: d as u32 + 1, killed: p as u32, lost: d as u32 };
            }
        }
        for (w, h) in [(1280.0, 800.0), (700.0, 500.0)] {
            for tab in 0..2 {
                for metric in 0..3 {
                    view.tab = tab;
                    view.metric = metric;
                    draw(&game, &mut view, w, h);
                }
            }
        }
    }
}
