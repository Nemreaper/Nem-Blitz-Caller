//! Colors and global egui style.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Theme,
};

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
    if lum > 120.0 {
        Color32::from_rgb(0x0E, 0x10, 0x13)
    } else {
        Color32::WHITE
    }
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
        defs.font_data
            .insert("sys_regular".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(fam) = defs.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "sys_regular".into());
        }
    }
    let mut bold_chain = Vec::new();
    if let Some(bytes) = load_first_font(bold_candidates) {
        defs.font_data
            .insert("sys_semibold".into(), Arc::new(FontData::from_owned(bytes)));
        bold_chain.push("sys_semibold".into());
    }
    if let Some(prop) = defs.families.get(&FontFamily::Proportional) {
        bold_chain.extend(prop.iter().cloned());
    }
    defs.families
        .insert(FontFamily::Name("bold".into()), bold_chain);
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
        scroll.bar_width = 7.0;
        scroll.bar_inner_margin = 4.0;
        scroll.bar_outer_margin = 2.0;
        scroll.dormant_handle_opacity = 1.0;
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
        for x in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            x.corner_radius = r;
            x.expansion = 0.0;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn srgb_to_linear(channel: u8) -> f32 {
        let c = channel as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(c: Color32) -> f32 {
        0.2126 * srgb_to_linear(c.r())
            + 0.7152 * srgb_to_linear(c.g())
            + 0.0722 * srgb_to_linear(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f32 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn palette_text_and_semantic_tokens_meet_wcag_contrast_thresholds() {
        for surface in [BG, BG_SIDE, CARD, CARD_HOVER, CARD_DONE] {
            let ratio = contrast_ratio(TEXT, surface);
            assert!(
                ratio >= 7.0,
                "TEXT contrast on {surface:?} dropped to {ratio:.2}"
            );
        }
        assert!(contrast_ratio(TEXT_WEAK, CARD) >= 4.5);
        assert!(contrast_ratio(TEXT_WEAK, BG) >= 4.5);
        // TEXT_DIM explicitly documents WCAG AA (>= 4.7:1) on CARD (#161B22).
        let dim_on_card = contrast_ratio(TEXT_DIM, CARD);
        assert!(
            dim_on_card >= 4.7,
            "TEXT_DIM on CARD contrast was {dim_on_card:.2}, expected >= 4.7"
        );
        for token in [ACCENT, GREEN, ROLE_HEALER, ROLE_TANK] {
            assert!(
                contrast_ratio(token, CARD) >= 4.5,
                "{token:?} contrast on CARD < 4.5"
            );
            assert!(
                contrast_ratio(token, BG) >= 4.5,
                "{token:?} contrast on BG < 4.5"
            );
        }
    }

    #[test]
    fn readable_class_color_lifts_dark_classes_and_preserves_bright_classes() {
        for class in Class::ALL {
            let raw = class_color(class);
            let lifted = readable_class_color(class);
            let lum = 0.2126 * raw.r() as f32 + 0.7152 * raw.g() as f32 + 0.0722 * raw.b() as f32;
            if lum < 110.0 {
                assert!(
                    relative_luminance(lifted) > relative_luminance(raw),
                    "dark class {class:?} should be lifted"
                );
            } else {
                assert_eq!(lifted, raw, "bright class {class:?} should stay unchanged");
            }
            let ratio = contrast_ratio(lifted, BG);
            assert!(
                ratio >= 4.5,
                "readable_class_color({class:?}) contrast on BG = {ratio:.2} < 4.5"
            );
        }
    }

    #[test]
    fn mix_and_text_on_behave_predictably_across_palette() {
        assert_eq!(mix(BG, ACCENT, 0.0), BG);
        assert_eq!(mix(BG, ACCENT, 1.0), ACCENT);
        assert_eq!(
            mix(Color32::BLACK, Color32::WHITE, 0.5),
            Color32::from_rgb(128, 128, 128)
        );

        assert_eq!(text_on(Color32::WHITE), Color32::from_rgb(0x0E, 0x10, 0x13));
        assert_eq!(text_on(Color32::BLACK), Color32::WHITE);
        assert_eq!(text_on(BG), Color32::WHITE);

        for bg in [ACCENT, GREEN, ALLIANCE, HORDE, CARD] {
            let fg = text_on(bg);
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 4.0,
                "text_on({bg:?}) -> {fg:?} contrast = {ratio:.2} too low"
            );
        }
        for class in Class::ALL {
            let bg = class_color(class);
            let fg = text_on(bg);
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 4.0,
                "text_on({class:?}) -> {fg:?} contrast = {ratio:.2} too low"
            );
        }
    }

    #[test]
    fn install_sets_dark_theme_visuals_fonts_and_disables_keyboard_zoom() {
        let ctx = egui::Context::default();
        install(&ctx);

        assert!(!ctx.options(|o| o.zoom_with_keyboard));
        assert_eq!(ctx.theme(), Theme::Dark);
        let style = ctx.style_of(Theme::Dark);
        assert_eq!(style.animation_time, 0.0);
        assert_eq!(style.visuals.panel_fill, BG);
        assert_eq!(style.visuals.window_fill, BG);
        assert_eq!(style.visuals.extreme_bg_color, BG_SIDE);
        assert_eq!(style.visuals.faint_bg_color, CARD);
        assert_eq!(style.visuals.selection.bg_fill, ACCENT_DIM);
        assert_eq!(
            style.visuals.widgets.inactive.corner_radius,
            CornerRadius::same(RADIUS)
        );

        assert_eq!(
            style.text_styles.get(&TextStyle::Heading),
            Some(&font(20.0))
        );
        assert_eq!(style.text_styles.get(&TextStyle::Body), Some(&font(14.5)));
        assert_eq!(style.text_styles.get(&TextStyle::Button), Some(&font(14.5)));
        assert_eq!(style.text_styles.get(&TextStyle::Small), Some(&font(11.5)));
        assert_eq!(
            style.text_styles.get(&TextStyle::Monospace),
            Some(&FontId::new(13.0, FontFamily::Monospace))
        );
        assert_eq!(
            font_bold(15.0),
            FontId::new(15.0, FontFamily::Name("bold".into()))
        );
    }
}
