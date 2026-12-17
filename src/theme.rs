//! Colors and global egui style.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme};

use crate::specs::Class;

pub const BG: Color32 = Color32::from_rgb(0x0D, 0x10, 0x14);
pub const BG_SIDE: Color32 = Color32::from_rgb(0x09, 0x0B, 0x0E);
pub const CARD: Color32 = Color32::from_rgb(0x16, 0x1B, 0x22);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x1F, 0x26, 0x30);
pub const CARD_DONE: Color32 = Color32::from_rgb(0x11, 0x15, 0x1A);
pub const BORDER: Color32 = Color32::from_rgb(0x2A, 0x32, 0x3D);
pub const TEXT: Color32 = Color32::from_rgb(0xE2, 0xE7, 0xEE);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0x98, 0xA2, 0xB2);
/// WCAG AA (>= 4.7:1) on CARD (#161B22) for dimmed prefixes and copied tags.
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x7E, 0x89, 0x99);
/// Nem Ember Orange brand accent.
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x6A, 0x00);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x6B, 0x2F, 0x08);
pub const GREEN: Color32 = Color32::from_rgb(0x5C, 0xC9, 0x7B);
pub const ROLE_HEALER: Color32 = Color32::from_rgb(0x6E, 0xE7, 0x94);
pub const ROLE_TANK: Color32 = Color32::from_rgb(0x7C, 0xC4, 0xFA);
pub const ALLIANCE: Color32 = Color32::from_rgb(0x3B, 0x7B, 0xD9);
pub const HORDE: Color32 = Color32::from_rgb(0xC9, 0x3A, 0x2F);

pub const RADIUS: u8 = 6;

pub fn class_color(c: Class) -> Color32 {
    let [r, g, b] = c.rgb();
    Color32::from_rgb(r, g, b)
}

/// Lifts dark class colors (DK, DH, Shaman, Warlock) for crisp legibility on obsidian.
pub fn readable_class_color(c: Class) -> Color32 {
    let col = class_color(c);
    let lum = 0.2126 * col.r() as f32 + 0.7152 * col.g() as f32 + 0.0722 * col.b() as f32;
    if lum < 110.0 {
        mix(col, Color32::WHITE, 0.28)
    } else {
        col
    }
}

/// Blend `a` toward `b` by `t` (0..1).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Dark or light text, whichever reads better on `bg`.
pub fn text_on(bg: Color32) -> Color32 {
    let lum = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
    if lum > 120.0 { Color32::from_rgb(0x0E, 0x10, 0x13) } else { Color32::WHITE }
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn load_first_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

fn load_system_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let (regular_candidates, bold_candidates) = crate::platform::system_font_candidates();
    if let Some(bytes) = load_first_font(regular_candidates) {
        defs.font_data.insert("sys_regular".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(fam) = defs.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "sys_regular".into());
        }
    }
    let mut bold_chain = Vec::new();
    if let Some(bytes) = load_first_font(bold_candidates) {
        defs.font_data.insert("sys_semibold".into(), Arc::new(FontData::from_owned(bytes)));
        bold_chain.push("sys_semibold".into());
    }
    if let Some(prop) = defs.families.get(&FontFamily::Proportional) {
        bold_chain.extend(prop.iter().cloned());
    }
    defs.families.insert(FontFamily::Name("bold".into()), bold_chain);
    ctx.set_fonts(defs);
}

pub fn install(ctx: &egui::Context) {
    load_system_fonts(ctx);
    // Disable egui's built-in Ctrl+/- zoom so our clamped handler is the single source of truth.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        use TextStyle::*;
        style.text_styles = [
            (Heading, font(20.0)),
            (Body, font(14.5)),
            (Button, font(14.5)),
            (Small, font(11.5)),
            (Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        let mut scroll = egui::style::ScrollStyle::solid();
        scroll.bar_width = 6.0;
        scroll.bar_inner_margin = 4.0;
        scroll.bar_outer_margin = 2.0;
        scroll.dormant_handle_opacity = 0.9;
        scroll.active_handle_opacity = 1.0;
        style.spacing.scroll = scroll;
        style.animation_time = 0.0;

        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = BG_SIDE;
        v.faint_bg_color = CARD;
        v.override_text_color = None;
        v.selection.bg_fill = ACCENT_DIM;
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        let r = CornerRadius::same(RADIUS);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = BG;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.bg_fill = Color32::from_rgb(0x3E, 0x49, 0x5B);
        w.inactive.weak_bg_fill = CARD;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = Color32::from_rgb(0x5A, 0x68, 0x80);
        w.hovered.weak_bg_fill = CARD_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, ACCENT_DIM);
        w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        w.active.bg_fill = ACCENT_DIM;
        w.active.weak_bg_fill = ACCENT_DIM;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, TEXT);
        for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            x.corner_radius = r;
            x.expansion = 0.0;
        }
    });
}
