//! Look & feel: spacing, rounding and an accent color for both themes.

use crate::config::ThemeChoice;
use eframe::egui::{self, Color32, CornerRadius, Stroke, Theme, ThemePreference};

/// Rust orange, matching the app icon.
pub const ACCENT: Color32 = Color32::from_rgb(222, 98, 52);
pub const GREEN: Color32 = Color32::from_rgb(46, 160, 90);
pub const RED: Color32 = Color32::from_rgb(208, 64, 56);
pub const AMBER: Color32 = Color32::from_rgb(230, 150, 30);

/// Install the custom styles for both themes (called once at startup).
pub fn install(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        // A bit larger than egui's defaults (12.5 body / 9 small).
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles = [
            (TextStyle::Small, FontId::new(12.0, Proportional)),
            (TextStyle::Body, FontId::new(14.0, Proportional)),
            (TextStyle::Button, FontId::new(14.0, Proportional)),
            (TextStyle::Heading, FontId::new(20.0, Proportional)),
            (TextStyle::Monospace, FontId::new(13.5, egui::FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 3.0);
        s.spacing.interact_size.y = 24.0;
        let v = &mut s.visuals;
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(6);
        }
        v.widgets.hovered.expansion = 0.0;
        v.widgets.active.expansion = 0.0;
        v.hyperlink_color = ACCENT;
    });

    ctx.style_mut_of(Theme::Dark, |s| {
        let v = &mut s.visuals;
        v.panel_fill = Color32::from_gray(24);
        v.window_fill = Color32::from_gray(32);
        v.extreme_bg_color = Color32::from_gray(18); // text/number fields
        v.widgets.inactive.weak_bg_fill = Color32::from_gray(48);
        v.widgets.inactive.bg_fill = Color32::from_gray(48);
        v.widgets.hovered.weak_bg_fill = Color32::from_gray(60);
        v.widgets.hovered.bg_fill = Color32::from_gray(60);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.8));
        v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(255, 190, 160));
    });

    ctx.style_mut_of(Theme::Light, |s| {
        let v = &mut s.visuals;
        v.panel_fill = Color32::from_gray(240);
        v.window_fill = Color32::from_gray(252);
        v.extreme_bg_color = Color32::WHITE;
        v.widgets.inactive.weak_bg_fill = Color32::from_gray(226);
        v.widgets.inactive.bg_fill = Color32::from_gray(226);
        v.widgets.hovered.weak_bg_fill = Color32::from_gray(214);
        v.widgets.hovered.bg_fill = Color32::from_gray(214);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(150, 50, 15));
    });
}

pub fn apply_theme(ctx: &egui::Context, t: ThemeChoice) {
    ctx.set_theme(match t {
        ThemeChoice::System => ThemePreference::System,
        ThemeChoice::Light => ThemePreference::Light,
        ThemeChoice::Dark => ThemePreference::Dark,
    });
}

/// A titled card used for each settings section.
pub fn section<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let dark = ui.visuals().dark_mode;
    let (fill, stroke) = if dark {
        (Color32::from_gray(32), Color32::from_gray(44))
    } else {
        (Color32::WHITE, Color32::from_gray(218))
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(title).size(15.5).strong().color(ACCENT));
            ui.add_space(2.0);
            add(ui)
        })
        .inner
}
