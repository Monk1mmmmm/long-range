//! The preset editor of the main menu (game data presets: form view or raw JSON).

use super::*;

/// The preset editor: a preset is a named copy of the game data that can be changed freely.
#[derive(Default)]
pub(crate) struct PresetUi {
    pub(crate) names: Vec<String>,
    /// The preset being edited (with changes that may not be saved yet).
    pub(crate) pack: Option<DataPack>,
    pub(crate) new_name: String,
    /// 0 = rules.json, k = faction file k - 1.
    pub(crate) file: usize,
    /// Units of the open faction file: (id, name).
    pub(crate) units: Vec<(String, String)>,
    pub(crate) unit: usize,
    /// The JSON being edited: the rules file, or one unit.
    pub(crate) text: String,
    pub(crate) msg: String,
    pub(crate) confirm_delete: bool,
    /// Edit the raw JSON instead of the form.
    pub(crate) raw: bool,
    /// `text` parsed, for the form (`Null` when it does not parse).
    pub(crate) value: serde_json::Value,
    /// Names the form's drop-down lists offer.
    pub(crate) ctx: longrange::preset_form::FormCtx,
}

impl PresetUi {
    pub(crate) fn new() -> PresetUi {
        PresetUi { names: DataPack::list(&asset_root()), ..Default::default() }
    }
    pub(crate) fn open(&mut self, name: &str) {
        match DataPack::preset(&asset_root(), name) {
            Ok(p) => {
                self.pack = Some(p);
                self.file = 0;
                self.unit = 0;
                self.msg.clear();
                self.show();
            }
            Err(e) => self.msg = e,
        }
        self.confirm_delete = false;
    }
    /// Puts the selected file or unit into the text box.
    pub(crate) fn show(&mut self) {
        let Some(pack) = &self.pack else { return };
        self.units.clear();
        self.ctx = longrange::preset_form::FormCtx::from_pack(pack);
        if self.file == 0 || self.file > pack.factions.len() {
            self.file = 0;
            self.text = pack.rules.clone();
            self.value = serde_json::from_str(&self.text).unwrap_or_default();
            return;
        }
        let v: serde_json::Value = serde_json::from_str(&pack.factions[self.file - 1].1).unwrap_or_default();
        let list = v["units"].as_array().cloned().unwrap_or_default();
        self.units = list.iter().map(|u| (u["id"].as_str().unwrap_or("?").to_string(), u["name"].as_str().unwrap_or("").to_string())).collect();
        self.unit = self.unit.min(list.len().saturating_sub(1));
        self.text = list.get(self.unit).map(|u| serde_json::to_string_pretty(u).unwrap_or_default()).unwrap_or_default();
        self.value = serde_json::from_str(&self.text).unwrap_or_default();
    }
    /// The form changed `value`: the text follows it (that is what `edited` and saving read).
    pub(crate) fn form_changed(&mut self) {
        self.text = serde_json::to_string_pretty(&self.value).unwrap_or_default();
        if self.file > 0 {
            if let Some(u) = self.units.get_mut(self.unit) {
                *u = (self.value["id"].as_str().unwrap_or("?").to_string(), self.value["name"].as_str().unwrap_or("").to_string());
            }
        }
    }
    /// The pack with the text box written back into it.
    pub(crate) fn edited(&self) -> Result<DataPack, String> {
        let mut pack = self.pack.clone().ok_or("no preset open")?;
        if self.file == 0 {
            serde_json::from_str::<serde_json::Value>(&self.text).map_err(|e| format!("rules.json: {e}"))?;
            pack.rules = self.text.clone();
        } else {
            let f = pack.factions.get_mut(self.file - 1).ok_or("no such file")?;
            let mut v: serde_json::Value = serde_json::from_str(&f.1).map_err(|e| e.to_string())?;
            let u: serde_json::Value = serde_json::from_str(&self.text).map_err(|e| format!("unit JSON: {e}"))?;
            let list = v["units"].as_array_mut().ok_or("the faction file has no units")?;
            match list.get_mut(self.unit) {
                Some(slot) => *slot = u,
                None => list.push(u),
            }
            f.1 = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        }
        Ok(pack)
    }
    /// Checks the edited data the way the game loads it, and writes the preset if it is sound.
    pub(crate) fn save(&mut self) {
        let done = self.edited().and_then(|pack| {
            Defs::from_pack(pack.clone())?;
            pack.save()?;
            Ok(pack)
        });
        match done {
            Ok(pack) => {
                self.msg = tr!("preset_editor.saved", pack.name);
                self.pack = Some(pack);
                self.show();
            }
            Err(e) => self.msg = tr!("preset_editor.not_saved", e),
        }
    }
    /// Adds a copy of the open unit behind it, or removes the open unit (kept in memory until saved).
    pub(crate) fn change_units(&mut self, copy: bool) {
        let Ok(mut pack) = self.edited() else {
            self.msg = tr!("preset_editor.fix_json_text").into();
            return;
        };
        let Some(f) = pack.factions.get_mut(self.file.wrapping_sub(1)) else { return };
        let mut v: serde_json::Value = serde_json::from_str(&f.1).unwrap_or_default();
        let Some(list) = v["units"].as_array_mut() else { return };
        if self.unit >= list.len() {
            return;
        }
        if copy {
            let mut u = list[self.unit].clone();
            u["id"] = format!("{}_copy", u["id"].as_str().unwrap_or("unit")).into();
            u["name"] = format!("{} copy", u["name"].as_str().unwrap_or("Unit")).into();
            list.insert(self.unit + 1, u);
            self.unit += 1;
            self.msg = tr!("preset_editor.unit_copied").into();
        } else {
            list.remove(self.unit);
            self.msg = tr!("preset_editor.unit_removed").into();
        }
        f.1 = serde_json::to_string_pretty(&v).unwrap_or_default();
        self.pack = Some(pack);
        self.show();
    }
}

/// The preset editor. Returns true when the player goes back to the main menu.
pub(crate) fn presets_ui(ctx: &egui::Context, p: &mut PresetUi) -> bool {
    let mut back = false;
    let open_name = p.pack.as_ref().map(|k| k.name.clone());
    // Fill the screen: the text column takes whatever width is left, the lists the height.
    let screen = ctx.content_rect();
    let total_w = (screen.width() - 48.0).max(1040.0);
    let body_h = (screen.height() - 150.0).max(400.0);
    let list_w = 260.0;
    let text_w = total_w - 230.0 - list_w - 2.0 * 8.0;
    egui::Area::new(egui::Id::new("presets")).anchor(egui::Align2::CENTER_TOP, [0.0, 16.0]).show(ctx, |ui| {
        ui.set_width(total_w);
        ui.label(egui::RichText::new(tr!("preset_editor.title")).size(30.0).color(egui::Color32::from_rgb(255, 215, 100)));
        ui.label(tr!("preset_editor.intro"));
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            // --- the presets
            ui.vertical(|ui| {
                ui.set_width(230.0);
                ui.label(egui::RichText::new(tr!("preset_editor.presets")).strong());
                let mut open: Option<String> = None;
                for n in &p.names {
                    if ui.add_sized([220.0, 26.0], egui::Button::selectable(open_name.as_deref() == Some(n.as_str()), n.as_str())).clicked() {
                        open = Some(n.clone());
                    }
                }
                if p.names.is_empty() {
                    ui.label(egui::RichText::new(tr!("preset_editor.none_yet")).weak());
                }
                if let Some(n) = open {
                    p.open(&n);
                }
                ui.add_space(10.0);
                ui.label(tr!("preset_editor.new_preset"));
                ui.add(egui::TextEdit::singleline(&mut p.new_name).desired_width(214.0).char_limit(32).hint_text("name"));
                let from = open_name.clone().unwrap_or_default();
                if ui.add_sized([220.0, 26.0], egui::Button::new(if from.is_empty() { tr!("preset_editor.create_from_the_built_in_data").to_string() } else { tr!("preset_editor.create_as_a_copy_of", from) })).clicked() {
                    let name = longrange::data::clean_name(&p.new_name);
                    let made = if name.is_empty() {
                        Err(tr!("preset_editor.name_needed").to_string())
                    } else if p.names.contains(&name) {
                        Err(tr!("preset_editor.name_taken", name))
                    } else {
                        // Unsaved edits of the open preset are part of the copy.
                        p.edited().or_else(|_| DataPack::preset(&asset_root(), &from)).and_then(|mut pack| {
                            pack.name = name.clone();
                            pack.save()
                        })
                    };
                    match made {
                        Ok(()) => {
                            p.names = DataPack::list(&asset_root());
                            p.new_name.clear();
                            p.open(&name);
                            p.msg = tr!("preset_editor.created", name);
                        }
                        Err(e) => p.msg = e,
                    }
                }
                if let Some(n) = open_name.clone() {
                    ui.add_space(10.0);
                    if ui.add_sized([220.0, 26.0], egui::Button::new(if p.confirm_delete { tr!("preset_editor.really_delete", n) } else { tr!("preset_editor.delete", n) })).clicked() {
                        if p.confirm_delete {
                            p.msg = match DataPack::delete(&asset_root(), &n) {
                                Ok(()) => tr!("preset_editor.deleted", n),
                                Err(e) => e,
                            };
                            p.names = DataPack::list(&asset_root());
                            p.pack = None;
                            p.confirm_delete = false;
                        } else {
                            p.confirm_delete = true;
                        }
                    }
                }
                ui.add_space(14.0);
                if ui.add_sized([220.0, 32.0], egui::Button::new(tr!("common.back"))).clicked() {
                    back = true;
                }
            });
            let Some(pack) = p.pack.clone() else {
                ui.label(tr!("preset_editor.pick_preset"));
                return;
            };
            // --- its files and units
            ui.vertical(|ui| {
                ui.set_width(list_w);
                ui.label(egui::RichText::new(tr!("preset_editor.files")).strong());
                let mut pick: Option<usize> = None;
                if ui.add_sized([list_w - 10.0, 24.0], egui::Button::selectable(p.file == 0, "rules.json")).clicked() {
                    pick = Some(0);
                }
                for (k, f) in pack.factions.iter().enumerate() {
                    if ui.add_sized([list_w - 10.0, 24.0], egui::Button::selectable(p.file == k + 1, f.0.as_str())).clicked() {
                        pick = Some(k + 1);
                    }
                }
                let mut pick_unit: Option<usize> = None;
                if p.file > 0 {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(tr!("preset_editor.units")).strong());
                    let units_h = (body_h - 60.0 - 28.0 * (pack.factions.len() + 1) as f32).max(150.0);
                    egui::ScrollArea::vertical()
                        .id_salt("preset_units")
                        .auto_shrink([false, false])
                        .min_scrolled_height(units_h)
                        .max_height(units_h)
                        .show(ui, |ui| {
                        for (k, (id, name)) in p.units.iter().enumerate() {
                            let label = if name.is_empty() { id.clone() } else { format!("{name}  ({id})") };
                            if ui.add_sized([list_w - 22.0, 22.0], egui::Button::selectable(p.unit == k, label)).clicked() {
                                pick_unit = Some(k);
                            }
                        }
                    });
                }
                // Switching keeps what was typed, as long as it is valid JSON.
                if pick.is_some() || pick_unit.is_some() {
                    match p.edited() {
                        Ok(e) => {
                            p.pack = Some(e);
                            p.file = pick.unwrap_or(p.file);
                            p.unit = pick_unit.unwrap_or(if pick.is_some() { 0 } else { p.unit });
                            p.msg.clear();
                            p.show();
                        }
                        Err(e) => p.msg = tr!("preset_editor.fix_before_switching", e),
                    }
                }
            });
            // --- the text
            ui.vertical(|ui| {
                ui.set_width(text_w);
                ui.horizontal(|ui| {
                    if ui.add_sized([150.0, 28.0], egui::Button::new(tr!("preset_editor.check_and_save"))).on_hover_text(tr!("preset_editor.check_and_save_tip")).clicked() {
                        p.save();
                    }
                    let label = if p.raw { tr!("preset_editor.form_view") } else { tr!("preset_editor.json_view") };
                    let tip = if p.raw { tr!("preset_editor.form_view_tip") } else { tr!("preset_editor.json_view_tip") };
                    if ui.add_sized([110.0, 28.0], egui::Button::new(label)).on_hover_text(tip).clicked() {
                        if p.raw {
                            match serde_json::from_str(&p.text) {
                                Ok(v) => {
                                    p.value = v;
                                    p.raw = false;
                                    p.msg.clear();
                                }
                                Err(e) => p.msg = tr!("preset_editor.fix_the_json_first", e),
                            }
                        } else {
                            p.raw = true;
                        }
                    }
                    if p.file > 0 {
                        if ui.add_sized([110.0, 28.0], egui::Button::new(tr!("preset_editor.copy_unit"))).clicked() {
                            p.change_units(true);
                        }
                        if ui.add_sized([110.0, 28.0], egui::Button::new(tr!("preset_editor.remove_unit"))).clicked() {
                            p.change_units(false);
                        }
                    }
                });
                if !p.msg.is_empty() {
                    ui.colored_label(egui::Color32::from_rgb(255, 210, 100), &p.msg);
                }
                let text_h = body_h - 40.0 - if p.msg.is_empty() { 0.0 } else { 20.0 };
                egui::ScrollArea::vertical()
                    .id_salt("preset_text")
                    .auto_shrink([false, false])
                    .min_scrolled_height(text_h)
                    .max_height(text_h)
                    .show(ui, |ui| {
                        if p.raw {
                            ui.add(egui::TextEdit::multiline(&mut p.text).code_editor().desired_width(text_w - 14.0).min_size(egui::vec2(text_w - 14.0, text_h - 4.0)));
                        } else if !p.value.is_object() {
                            ui.label(tr!("preset_editor.not_json"));
                        } else {
                            ui.set_width(text_w - 14.0);
                            let changed = if p.file == 0 {
                                longrange::preset_form::rules_form(ui, &mut p.value, &p.ctx)
                            } else {
                                longrange::preset_form::unit_form(ui, &mut p.value, &p.ctx)
                            };
                            if changed {
                                p.form_changed();
                            }
                        }
                    });
            });
        });
    });
    back
}
