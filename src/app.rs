//! GUI. egui is reactive: it only repaints on input or explicit request, so idle CPU is ~0.

use crate::clicker::{new_enigo, Clicker};
use crate::config::{ClickType, Config, Hotkey, MouseButton, Settings, ThemeChoice};
use crate::hotkey::{self, Hotkeys};
use crate::style::{self, section};
use eframe::egui::{self, Align, Button, ComboBox, DragValue, Layout, RichText, TextEdit};
use enigo::{Enigo, Mouse};
use std::time::{Duration, Instant};

const PICK_SECONDS: u64 = 3;
pub const WINDOW_WIDTH: f32 = 520.0;

enum NameDialog {
    SaveAs(String),
    Rename(String),
}

pub struct App {
    cfg: Config,          // mirrors what's on disk
    profile: String,      // selected profile name
    cur: Settings,        // working copy shown in the UI
    clicker: Clicker,
    hotkeys: Option<Hotkeys>,
    elevated: bool,
    name_dialog: Option<NameDialog>,
    hotkey_dialog: Option<Hotkey>,
    picking: Option<Instant>,
    enigo: Option<Enigo>,
    status: String,
    window_pos: Option<[f32; 2]>, // last known non-minimized position, saved on exit
    trim_at: Option<Instant>,     // when to do the one-time post-startup memory trim
    was_minimized: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let cfg = Config::load();
        style::install(&cc.egui_ctx);
        style::apply_theme(&cc.egui_ctx, cfg.theme);
        let profile = cfg.last_profile.clone();
        let cur = cfg.profiles.get(&profile).cloned().unwrap_or_default();

        let clicker = Clicker::new(cur.clone(), cc.egui_ctx.clone());
        // The hotkey toggles the clicker directly from its own thread, so it
        // works even when the GUI isn't getting frames (e.g. behind a game).
        let hk_clicker = clicker.clone();
        let hotkeys = Hotkeys::new(move || hk_clicker.toggle());

        let mut app = Self {
            cfg,
            profile,
            cur,
            clicker,
            hotkeys: None,
            elevated: hotkey::is_elevated(),
            name_dialog: None,
            hotkey_dialog: None,
            picking: None,
            enigo: None,
            status: String::new(),
            window_pos: None,
            trim_at: Some(Instant::now() + Duration::from_secs(2)),
            was_minimized: false,
        };
        match hotkeys {
            Ok(h) => {
                app.hotkeys = Some(h);
                if let Err(e) = app.register_hotkey(Some(app.cfg.hotkey)) {
                    app.status = e;
                }
            }
            Err(e) => app.status = format!("Global hotkey unavailable: {e}"),
        }
        app
    }

    fn register_hotkey(&mut self, hk: Option<Hotkey>) -> Result<(), String> {
        self.hotkeys.as_ref().ok_or("Global hotkey unavailable")?.set(hk)
    }

    /// Restart elevated so clicks and the hotkey reach games running as admin.
    fn restart_as_admin(&mut self, ctx: &egui::Context) {
        self.clicker.stop();
        // Free the hotkey first so the new instance can register it.
        let _ = self.register_hotkey(None);
        match hotkey::relaunch_elevated() {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => {
                self.status = e;
                if let Err(e) = self.register_hotkey(Some(self.cfg.hotkey)) {
                    self.status = e;
                }
            }
        }
    }

    fn persist(&mut self, ok_msg: &str) {
        self.status = match self.cfg.save() {
            Ok(()) => ok_msg.to_owned(),
            Err(e) => format!("Save failed: {e}"),
        };
    }

    fn dirty(&self) -> bool {
        self.cfg.profiles.get(&self.profile) != Some(&self.cur)
    }

    fn toggle(&mut self) {
        self.clicker.set_settings(&self.cur);
        self.clicker.toggle();
    }

    fn select_profile(&mut self, name: String) {
        if let Some(s) = self.cfg.profiles.get(&name) {
            self.cur = s.clone();
            self.profile = name.clone();
            self.cfg.last_profile = name;
            self.persist("");
        }
    }

    // ---------- UI sections ----------

    fn profile_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(dlg) = &mut self.name_dialog {
                let (label, buf) = match dlg {
                    NameDialog::SaveAs(b) => ("Save as:", b),
                    NameDialog::Rename(b) => ("Rename to:", b),
                };
                ui.label(label);
                let r = ui.add(TextEdit::singleline(buf).desired_width(170.0));
                r.request_focus();
                let name = buf.trim().to_owned();
                let valid = !name.is_empty() && !self.cfg.profiles.contains_key(&name);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ok = ui.add_enabled(valid, Button::new("OK")).clicked() || (enter && valid);
                let cancel = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                if ok {
                    match self.name_dialog.take() {
                        Some(NameDialog::SaveAs(_)) => {
                            self.cfg.profiles.insert(name.clone(), self.cur.clone());
                        }
                        Some(NameDialog::Rename(_)) => {
                            if let Some(s) = self.cfg.profiles.remove(&self.profile) {
                                self.cfg.profiles.insert(name.clone(), s);
                            }
                        }
                        None => {}
                    }
                    self.profile = name.clone();
                    self.cfg.last_profile = name.clone();
                    self.persist(&format!("Saved \"{name}\""));
                } else if cancel {
                    self.name_dialog = None;
                }
                return;
            }

            ui.label("Profile:");
            let mut selected = self.profile.clone();
            ComboBox::from_id_salt("profile")
                .width(140.0)
                .selected_text(&selected)
                .show_ui(ui, |ui| {
                    for name in self.cfg.profiles.keys() {
                        ui.selectable_value(&mut selected, name.clone(), name);
                    }
                });
            if selected != self.profile {
                self.select_profile(selected);
            }
            let dirty = self.dirty();
            if ui.add_enabled(dirty, Button::new("Save")).on_hover_text("Save changes to this profile").clicked() {
                self.cfg.profiles.insert(self.profile.clone(), self.cur.clone());
                self.cfg.last_profile = self.profile.clone();
                self.persist(&format!("Saved \"{}\"", self.profile));
            }
            if ui.button("Save as…").clicked() {
                self.name_dialog = Some(NameDialog::SaveAs(String::new()));
            }
            if ui.button("Rename").clicked() {
                self.name_dialog = Some(NameDialog::Rename(self.profile.clone()));
            }
            let can_delete = self.cfg.profiles.len() > 1;
            if ui.add_enabled(can_delete, Button::new("Delete")).clicked() {
                self.cfg.profiles.remove(&self.profile);
                let first = self.cfg.profiles.keys().next().cloned().unwrap_or_default();
                let deleted = std::mem::take(&mut self.profile);
                self.select_profile(first);
                self.status = format!("Deleted \"{deleted}\"");
            }
            if dirty {
                ui.label(RichText::new("●").color(style::AMBER))
                    .on_hover_text("Unsaved changes");
            }
        });
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.cur;

        section(ui, "Click interval", |ui| {
            ui.horizontal(|ui| {
                num(ui, &mut s.hours, 999);
                ui.label("hours");
                num(ui, &mut s.mins, 59);
                ui.label("mins");
                num(ui, &mut s.secs, 59);
                ui.label("secs");
                num(ui, &mut s.millis, 999);
                ui.label("ms");
                let ms = s.interval().as_secs_f64() * 1000.0;
                if ms < 1000.0 {
                    let per_tick = if s.click_type == ClickType::Double { 2.0 } else { 1.0 };
                    ui.label(RichText::new(format!("≈ {:.0}/s", per_tick * 1000.0 / ms)).weak())
                        .on_hover_text("Clicks per second");
                }
            });
        });

        ui.columns(2, |cols| {
            section(&mut cols[0], "Click options", |ui| {
                egui::Grid::new("opts").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Mouse button:");
                    ComboBox::from_id_salt("btn")
                        .width(80.0)
                        .selected_text(format!("{:?}", s.button))
                        .show_ui(ui, |ui| {
                            for b in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
                                ui.selectable_value(&mut s.button, b, format!("{b:?}"));
                            }
                        });
                    ui.end_row();
                    ui.label("Click type:");
                    ComboBox::from_id_salt("type")
                        .width(80.0)
                        .selected_text(format!("{:?}", s.click_type))
                        .show_ui(ui, |ui| {
                            for t in [ClickType::Single, ClickType::Double] {
                                ui.selectable_value(&mut s.click_type, t, format!("{t:?}"));
                            }
                        });
                    ui.end_row();
                });
            });
            section(&mut cols[1], "Click repeat", |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut s.repeat_until_stopped, false, "Repeat");
                    ui.add_enabled(
                        !s.repeat_until_stopped,
                        DragValue::new(&mut s.repeat_count).range(1..=u32::MAX),
                    );
                    ui.label("times");
                });
                ui.radio_value(&mut s.repeat_until_stopped, true, "Repeat until stopped");
            });
        });

        section(ui, "Cursor position", |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut s.use_fixed_pos, false, "Current location");
                ui.add_space(12.0);
                ui.radio_value(&mut s.use_fixed_pos, true, "");
                let label = match self.picking {
                    Some(t) => {
                        let left = PICK_SECONDS.saturating_sub(t.elapsed().as_secs());
                        format!("Move mouse… {left}")
                    }
                    None => "Pick location".to_owned(),
                };
                if ui
                    .add_sized([124.0, 24.0], Button::new(label))
                    .on_hover_text(format!("Captures the cursor position after {PICK_SECONDS} s"))
                    .clicked()
                {
                    self.picking = if self.picking.is_some() { None } else { Some(Instant::now()) };
                }
                ui.label("X");
                ui.add(DragValue::new(&mut s.x));
                ui.label("Y");
                ui.add(DragValue::new(&mut s.y));
            });
        });
    }

    fn update_picking(&mut self, ctx: &egui::Context) {
        let Some(t) = self.picking else { return };
        if self.enigo.is_none() {
            match new_enigo() {
                Ok(e) => self.enigo = Some(e),
                Err(e) => {
                    self.status = format!("Can't read cursor: {e}");
                    self.picking = None;
                    return;
                }
            }
        }
        if let Some(Ok((x, y))) = self.enigo.as_ref().map(|e| e.location()) {
            self.cur.x = x;
            self.cur.y = y;
        }
        if t.elapsed() >= Duration::from_secs(PICK_SECONDS) {
            self.picking = None;
            self.cur.use_fixed_pos = true;
            self.status = format!("Picked ({}, {})", self.cur.x, self.cur.y);
        } else {
            ctx.request_repaint_after(Duration::from_millis(33)); // only while picking
        }
    }

    fn hotkey_modal(&mut self, ctx: &egui::Context) {
        let Some(hk) = &mut self.hotkey_dialog else { return };
        let mut apply = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("hotkey_modal")).show(ctx, |ui| {
            ui.heading("Start / Stop hotkey");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut hk.ctrl, "Ctrl");
                ui.checkbox(&mut hk.shift, "Shift");
                ui.checkbox(&mut hk.alt, "Alt");
                ComboBox::from_id_salt("fkey")
                    .width(60.0)
                    .selected_text(format!("F{}", hk.fkey))
                    .show_ui(ui, |ui| {
                        for k in 1..=12u8 {
                            ui.selectable_value(&mut hk.fkey, k, format!("F{k}"));
                        }
                    });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                apply = ui.button("OK").clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if modal.should_close() {
            close = true;
        }
        if apply {
            let new = *hk;
            let old = self.cfg.hotkey;
            match self.register_hotkey(Some(new)) {
                Ok(()) => {
                    self.cfg.hotkey = new;
                    self.persist(&format!("Hotkey set to {new}"));
                }
                Err(e) => {
                    let _ = self.register_hotkey(Some(old));
                    self.status = e;
                }
            }
            close = true;
        }
        if close {
            self.hotkey_dialog = None;
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The hotkey itself is handled off this thread (see hotkey.rs); here we
        // only reflect what the clicker is doing.
        if self.clicker.is_running() {
            self.picking = None;
            ctx.request_repaint_after(Duration::from_millis(200)); // live click count
        }
        if let Some(e) = self.clicker.take_error() {
            self.status = e;
        }
        self.update_picking(ctx);
        self.clicker.set_settings(&self.cur);

        // Track position; skip while minimized (Windows reports ~-32000 then).
        let minimized = ctx.input(|i| {
            let vp = i.viewport();
            if vp.minimized != Some(true)
                && let Some(r) = vp.outer_rect
            {
                self.window_pos = Some([r.min.x, r.min.y]);
            }
            vp.minimized == Some(true)
        });

        // Release memory that's only touched during startup (mostly OpenGL driver
        // init) once the UI has settled, and again whenever the window is minimized.
        match self.trim_at {
            Some(at) if Instant::now() >= at => {
                self.trim_at = None;
                trim_working_set();
            }
            Some(at) => ctx.request_repaint_after(at - Instant::now()),
            None => {}
        }
        if minimized && !self.was_minimized {
            trim_working_set();
        }
        self.was_minimized = minimized;
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Only the position is written: self.cfg mirrors disk, so unsaved
        // profile edits (kept in self.cur) are not persisted by this.
        if self.window_pos.is_some() && self.window_pos != self.cfg.window_pos {
            self.cfg.window_pos = self.window_pos;
            let _ = self.cfg.save();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let running = self.clicker.is_running();
        let hk = self.cfg.hotkey;

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_enabled_ui(!running && self.hotkey_dialog.is_none(), |ui| {
                self.profile_bar(ui);
                ui.add_space(2.0);
                self.settings_ui(ui);
            });

            ui.add_space(4.0);
            let w = ui.available_width();
            // One big Start/Stop toggle.
            let (text, fill) = if running {
                (format!("■  Stop   ({hk})"), style::RED)
            } else {
                (format!("▶  Start   ({hk})"), style::GREEN)
            };
            let big = Button::new(RichText::new(text).size(16.0).strong().color(egui::Color32::WHITE))
                .fill(fill)
                .corner_radius(8)
                .min_size(egui::vec2(w, 42.0));
            if ui.add(big).clicked() {
                self.toggle();
            }
            let half = egui::vec2((w - ui.spacing().item_spacing.x) / 2.0, 30.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!running, Button::new(format!("Hotkey: {hk}")).min_size(half))
                    .on_hover_text("Change the start/stop hotkey")
                    .clicked()
                {
                    self.hotkey_dialog = Some(self.cfg.hotkey);
                }
                ui.add_enabled(false, Button::new("Record & Playback").min_size(half))
                    .on_disabled_hover_text("Not implemented yet");
            });

            ui.add_space(2.0);
            ui.separator();
            self.status_bar(ui, &ctx, running);

            // Size the window to its content, so nothing is ever clipped
            // (font metrics differ between systems and DPI settings).
            let needed = ui.min_rect().bottom() + 8.0;
            let current = ctx.input(|i| i.viewport().inner_rect.map(|r| r.height()));
            if current.is_some_and(|h| (h - needed).abs() > 1.0) {
                let size = egui::vec2(WINDOW_WIDTH, needed);
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
        });

        self.hotkey_modal(&ctx);
        self.clicker.set_settings(&self.cur);
    }
}

impl App {
    /// Bottom line: run state + click count, last message, theme and admin buttons.
    fn status_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, running: bool) {
        let row = egui::vec2(ui.available_width(), 28.0);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            let (icon, name) = match self.cfg.theme {
                ThemeChoice::System => ("◐", "Auto"),
                ThemeChoice::Light => ("☀", "Light"),
                ThemeChoice::Dark => ("☾", "Dark"),
            };
            if ui
                .add(Button::new(format!("{icon}  {name}")).min_size(egui::vec2(88.0, 26.0)))
                .on_hover_text("Theme (click to switch: Auto → Light → Dark)")
                .clicked()
            {
                self.cfg.theme = self.cfg.theme.next();
                style::apply_theme(ctx, self.cfg.theme);
                self.persist("");
            }
            if !self.elevated {
                let r = ui
                    .add_enabled(!running, Button::new("Restart as admin").min_size(egui::vec2(0.0, 26.0)))
                    .on_hover_text(
                        "Games running as administrator ignore clicks and hotkeys \
                         from non-admin programs. Restart with admin rights to fix that.",
                    );
                if r.clicked() {
                    self.restart_as_admin(ctx);
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let clicks = self.clicker.clicks();
                let (dot, state) = if running {
                    (style::GREEN, format!("Running · {}", count(clicks)))
                } else if clicks > 0 {
                    (ui.visuals().weak_text_color(), format!("Stopped · {}", count(clicks)))
                } else {
                    (ui.visuals().weak_text_color(), "Ready".to_owned())
                };
                ui.label(RichText::new("●").color(dot));
                ui.label(state);
                if !self.status.is_empty() {
                    ui.label(RichText::new("—").weak());
                    // One line only: long messages are cut with "…" (full text on hover).
                    ui.add(egui::Label::new(RichText::new(&self.status).weak()).truncate());
                }
            });
        });
    }
}

// ---------- helpers ----------

/// "1 click" / "1,234 clicks".
fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out} click{}", if n == 1 { "" } else { "s" })
}

fn num(ui: &mut egui::Ui, v: &mut u32, max: u32) {
    ui.add_sized([60.0, 24.0], DragValue::new(v).range(0..=max).speed(0.2));
}

/// Ask Windows to page out memory the process isn't actively using. Pages that
/// are needed again come back transparently; startup-only memory (GPU driver
/// init, font loading) stays out, which is what Task Manager reports.
#[cfg(windows)]
fn trim_working_set() {
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSize(process: isize, min: usize, max: usize) -> i32;
    }
    // (usize::MAX, usize::MAX) = "trim as much as possible" per the Win32 docs.
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
fn trim_working_set() {}
