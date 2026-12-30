//! Colors, typography, and global egui style (Nem Desktop Suite — Nem-Obsidian standard).

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Theme,
};

use crate::specs::Class;

// Canonical Nem-Obsidian Neutral Surface Ladder (zero blue-grey drift).
/// Deepest inset wells, recessed tab-bar wells, progress tracks (`#090909`).
pub const WELL: Color32 = Color32::from_rgb(0x09, 0x09, 0x09);
/// Main window canvas (`#0D0D0D`).
pub const BG: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0D);
/// Top navigation bar and fixed side rails (`#111111`).
pub const RAIL: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
/// Primary cards and content panes (`#161616`).
pub const SURFACE: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
/// Elevated inner cards, interactive buttons, popovers (`#1E1E1E`).
pub const SURFACE2: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x1E);
/// Hover fill for buttons and selectable rows (`#262626`).
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
/// Hairline row separators and section dividers (`#222222`).
pub const ROW_LINE: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
/// Panel and card borders (`#2D2D2D`).
pub const BORDER: Color32 = Color32::from_rgb(0x2D, 0x2D, 0x2D);
/// Control/input borders and focused containers (`#424242`).
pub const BORDER_HI: Color32 = Color32::from_rgb(0x42, 0x42, 0x42);

/// Primary text (`>= 15.5:1` on `SURFACE`, `#F3F3F3`).
pub const INK: Color32 = Color32::from_rgb(0xF3, 0xF3, 0xF3);
/// Secondary body copy (`>= 10.5:1` on `SURFACE`, `#C8C8C8`).
pub const INK2: Color32 = Color32::from_rgb(0xC8, 0xC8, 0xC8);
/// Labels & metadata (`>= 6.3:1` WCAG AA+ on `SURFACE`, `#9E9E9E`).
pub const MUTED: Color32 = Color32::from_rgb(0x9E, 0x9E, 0x9E);

/// Active focal point & primary CTA (`#FF6A00`).
pub const ORANGE: Color32 = Color32::from_rgb(0xFF, 0x6A, 0x00);
/// Secondary warm highlight, passive status text, sub-accent (`#E09548`).
#[allow(dead_code)]
pub const BRONZE: Color32 = Color32::from_rgb(0xE0, 0x95, 0x48);
/// Subtle 12% ember tint for active rows/tabs (`#261810`).
pub const ORANGE_BG: Color32 = Color32::from_rgb(0x26, 0x18, 0x10);
/// High-contrast warm ember text on `ORANGE_BG` (`#FFB273`).
pub const ORANGE_TEXT: Color32 = Color32::from_rgb(0xFF, 0xB2, 0x73);
/// Gold status dot for pending/warning utility badges (`#F5B841`).
pub const GOLD: Color32 = Color32::from_rgb(0xF5, 0xB8, 0x41);
/// Emerald status dot for active utility indicators (`#38D399`).
pub const STATUS_GREEN: Color32 = Color32::from_rgb(0x38, 0xD3, 0x99);

// Suite-aligned aliases for existing UI call sites.
pub const BG_SIDE: Color32 = WELL;
pub const CARD: Color32 = SURFACE;
pub const CARD_HOVER: Color32 = SURFACE_HI;
pub const CARD_DONE: Color32 = RAIL;
pub const TEXT: Color32 = INK;
pub const TEXT_WEAK: Color32 = INK2;
pub const TEXT_DIM: Color32 = MUTED;
pub const ACCENT: Color32 = ORANGE;
pub const ACCENT_DIM: Color32 = ORANGE_BG;

// Protected semantic, role, and faction colors (kept vibrant on obsidian).
pub const GREEN: Color32 = Color32::from_rgb(0x5C, 0xC9, 0x7B);
pub const ROLE_HEALER: Color32 = Color32::from_rgb(0x6E, 0xE7, 0x94);
pub const ROLE_TANK: Color32 = Color32::from_rgb(0x7C, 0xC4, 0xFA);
pub const ALLIANCE: Color32 = Color32::from_rgb(0x3B, 0x7B, 0xD9);
pub const HORDE: Color32 = Color32::from_rgb(0xC9, 0x3A, 0x2F);

/// Canonical top-bar chrome height (`52px`).
pub const TOP_BAR_HEIGHT: f32 = 52.0;
/// Canonical top-left app icon size (`28×28px`).
pub const TOP_BAR_ICON_SIZE: f32 = 28.0;

// 5-Step Typography Scale (`12px` minimum).
pub const FONT_META: f32 = 12.0;
pub const FONT_CONTROL: f32 = 13.0;
pub const FONT_BODY: f32 = 14.0;
pub const FONT_TITLE: f32 = 16.0;
pub const FONT_HERO: f32 = 20.0;

pub const RADIUS: u8 = 6;
pub const CARD_RADIUS: u8 = 8;
pub const PANEL_RADIUS: u8 = 10;

pub fn class_color(c: Class) -> Color32 {
    let [r, g, b] = c.rgb();
    Color32::from_rgb(r, g, b)
}

/// Lifts dark class colors (DK, DH, Shaman, Warlock) for crisp legibility on obsidian.
pub fn readable_class_color(c: Class) -> Color32 {
    match c {
        // Explicit high-contrast roster chip colors (>= 6:1 against #0B0B0B ink).
        Class::DemonHunter => Color32::from_rgb(0xC7, 0x63, 0xEB),
        Class::Shaman => Color32::from_rgb(0x4B, 0xA3, 0xFF),
        _ => {
            let col = class_color(c);
            let lum = 0.2126 * col.r() as f32 + 0.7152 * col.g() as f32 + 0.0722 * col.b() as f32;
            if lum < 110.0 {
                mix(col, Color32::WHITE, 0.28)
            } else {
                col
            }
        }
    }
}

/// Blend `a` toward `b` by `t` (0..1).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Dark (`#0B0B0B`) or light text, whichever reads better on `bg`.
pub fn text_on(bg: Color32) -> Color32 {
    let lum = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
    if lum > 120.0 {
        Color32::from_rgb(0x0B, 0x0B, 0x0B)
    } else {
        Color32::WHITE
    }
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn monob(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("monob".into()))
}

pub fn font(size: f32) -> FontId {
    body(size)
}

pub fn font_bold(size: f32) -> FontId {
    semi(size)
}

/// A font that ships with Windows, read from `%WINDIR%\Fonts`. Nothing is bundled or copied.
#[cfg(windows)]
fn system_font(file: &str, weight: Option<f32>) -> Option<FontData> {
    let root = std::env::var_os("WINDIR")?;
    let bytes = std::fs::read(std::path::Path::new(&root).join("Fonts").join(file)).ok()?;
    let mut data = FontData::from_owned(bytes);
    if let Some(w) = weight {
        data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", w)]);
    }
    Some(data)
}

#[cfg(not(windows))]
fn system_font(_file: &str, _weight: Option<f32>) -> Option<FontData> {
    None
}

/// Installs the Nem Desktop Suite font chain (`Segoe UI` 400, `Segoe UI Semibold` 600,
/// `Bahnschrift Bold` 700, `Cascadia Mono` 400/700, with bundled SIL OFL 1.1 `Barlow` and
/// `IBM Plex Mono` fallbacks).
fn load_suite_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let bundled: [(&str, &'static [u8]); 5] = [
        (
            "barlow",
            include_bytes!("../assets/fonts/Barlow-Medium.ttf"),
        ),
        (
            "barlow-semi",
            include_bytes!("../assets/fonts/Barlow-SemiBold.ttf"),
        ),
        (
            "barlow-bold",
            include_bytes!("../assets/fonts/BarlowSemiCondensed-Bold.ttf"),
        ),
        (
            "plex",
            include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
        ),
        (
            "plex-bold",
            include_bytes!("../assets/fonts/IBMPlexMono-SemiBold.ttf"),
        ),
    ];
    for (name, bytes) in bundled {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let families = [
        (
            FontFamily::Proportional,
            "segoeui.ttf",
            None,
            "barlow",
            "plex",
        ),
        (
            FontFamily::Name("semi".into()),
            "seguisb.ttf",
            None,
            "barlow-semi",
            "plex",
        ),
        (
            FontFamily::Name("display".into()),
            "bahnschrift.ttf",
            Some(700.0),
            "barlow-bold",
            "plex",
        ),
        (
            FontFamily::Monospace,
            "CascadiaMono.ttf",
            Some(400.0),
            "plex",
            "barlow",
        ),
        (
            FontFamily::Name("monob".into()),
            "CascadiaMono.ttf",
            Some(700.0),
            "plex-bold",
            "barlow",
        ),
    ];
    // Symbol fallbacks so UI glyphs never render as missing boxes on Windows.
    let mut symbol_fallbacks: Vec<String> = Vec::new();
    for (name, file) in [
        ("system-sym-mono", "CascadiaMono.ttf"),
        ("system-sym-ui", "seguisym.ttf"),
    ] {
        if let Some(data) = system_font(file, None) {
            fonts.font_data.insert(name.into(), Arc::new(data));
            symbol_fallbacks.push(name.into());
        }
    }
    for (i, (family, file, weight, fallback, last)) in families.into_iter().enumerate() {
        let mut chain = vec![fallback.to_string(), last.to_string()];
        if let Some(data) = system_font(file, weight) {
            let name = format!("system-{i}");
            fonts.font_data.insert(name.clone(), Arc::new(data));
            chain.insert(0, name);
        }
        for sym in &symbol_fallbacks {
            if !chain.contains(sym) {
                chain.push(sym.clone());
            }
        }
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}

pub fn install(ctx: &egui::Context) {
    load_suite_fonts(ctx);
    // Disable egui's built-in Ctrl+/- zoom so our clamped handler is the single source of truth.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        use TextStyle::*;
        style.text_styles = [
            (Heading, display(FONT_HERO)),
            (Body, body(FONT_BODY)),
            (Button, semi(FONT_CONTROL)),
            (Small, body(FONT_META)),
            (Monospace, mono(FONT_CONTROL)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        let mut scroll = egui::style::ScrollStyle::solid();
        scroll.bar_width = 6.0;
        scroll.bar_inner_margin = 4.0;
        scroll.bar_outer_margin = 2.0;
        scroll.foreground_color = false;
        scroll.dormant_handle_opacity = 1.0;
        scroll.active_handle_opacity = 1.0;
        style.spacing.scroll = scroll;
        style.animation_time = 0.0;

        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = SURFACE2;
        v.window_stroke = Stroke::new(1.0, BORDER_HI);
        v.extreme_bg_color = WELL;
        v.faint_bg_color = SURFACE;
        v.override_text_color = None;
        v.selection.bg_fill = ORANGE_BG;
        v.selection.stroke = Stroke::new(1.0, ORANGE);
        let r = CornerRadius::same(RADIUS);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = BG;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
        // Solid ScrollArea handles read widgets.{inactive,hovered,active}.bg_fill
        // (locked Nem-Obsidian #424242 idle / #9E9E9E hovered & active).
        w.inactive.bg_fill = BORDER_HI;
        w.inactive.weak_bg_fill = SURFACE2;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0, INK);
        w.hovered.bg_fill = MUTED;
        w.hovered.weak_bg_fill = SURFACE_HI;
        w.hovered.bg_stroke = Stroke::new(1.0, BORDER_HI);
        w.hovered.fg_stroke = Stroke::new(1.0, INK);
        w.active.bg_fill = MUTED;
        w.active.weak_bg_fill = ORANGE_BG;
        w.active.bg_stroke = Stroke::new(1.0, ORANGE);
        w.active.fg_stroke = Stroke::new(1.0, INK);
        w.open.bg_fill = SURFACE2;
        w.open.weak_bg_fill = SURFACE2;
        w.open.bg_stroke = Stroke::new(1.0, BORDER_HI);
        w.open.fg_stroke = Stroke::new(1.0, INK);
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
    fn canonical_nem_obsidian_surface_ladder_has_zero_blue_drift() {
        assert_eq!(WELL, Color32::from_rgb(9, 9, 9));
        assert_eq!(BG, Color32::from_rgb(13, 13, 13));
        assert_eq!(RAIL, Color32::from_rgb(17, 17, 17));
        assert_eq!(SURFACE, Color32::from_rgb(22, 22, 22));
        assert_eq!(SURFACE2, Color32::from_rgb(30, 30, 30));
        assert_eq!(SURFACE_HI, Color32::from_rgb(38, 38, 38));
        assert_eq!(ROW_LINE, Color32::from_rgb(34, 34, 34));
        assert_eq!(BORDER, Color32::from_rgb(45, 45, 45));
        assert_eq!(BORDER_HI, Color32::from_rgb(66, 66, 66));
        assert_eq!(INK, Color32::from_rgb(243, 243, 243));
        assert_eq!(INK2, Color32::from_rgb(200, 200, 200));
        assert_eq!(MUTED, Color32::from_rgb(158, 158, 158));
        assert_eq!(ORANGE, Color32::from_rgb(255, 106, 0));
        assert_eq!(BRONZE, Color32::from_rgb(224, 149, 72));
        assert_eq!(ORANGE_BG, Color32::from_rgb(38, 24, 16));

        // Every neutral surface, border, and ink token must have R == G == B (zero cool-blue drift).
        for neutral in [
            WELL, BG, RAIL, SURFACE, SURFACE2, SURFACE_HI, ROW_LINE, BORDER, BORDER_HI, INK, INK2,
            MUTED, BG_SIDE, CARD, CARD_HOVER, CARD_DONE, TEXT, TEXT_WEAK, TEXT_DIM,
        ] {
            assert_eq!(
                (neutral.r(), neutral.g(), neutral.b()),
                (neutral.r(), neutral.r(), neutral.r()),
                "neutral token {neutral:?} has non-neutral chroma drift"
            );
        }
    }

    #[test]
    fn top_bar_and_five_step_typography_constants_match_suite_benchmark() {
        assert_eq!(TOP_BAR_HEIGHT, 52.0);
        assert_eq!(TOP_BAR_ICON_SIZE, 28.0);
        assert_eq!(FONT_META, 12.0);
        assert_eq!(FONT_CONTROL, 13.0);
        assert_eq!(FONT_BODY, 14.0);
        assert_eq!(FONT_TITLE, 16.0);
        assert_eq!(FONT_HERO, 20.0);
    }

    #[test]
    fn palette_text_and_semantic_tokens_meet_wcag_contrast_thresholds() {
        for surface in [WELL, BG, RAIL, SURFACE, SURFACE2, SURFACE_HI] {
            let ratio = contrast_ratio(INK, surface);
            assert!(
                ratio >= 11.0,
                "INK contrast on {surface:?} dropped to {ratio:.2}"
            );
        }
        assert!(contrast_ratio(INK, SURFACE) >= 15.5);
        assert!(contrast_ratio(INK2, SURFACE) >= 10.5);
        let muted_on_surface = contrast_ratio(MUTED, SURFACE);
        assert!(
            muted_on_surface >= 6.3,
            "MUTED on SURFACE contrast was {muted_on_surface:.2}, expected >= 6.3"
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
    fn p4_high_contrast_roster_chip_colors_for_dh_and_shaman() {
        let dh = readable_class_color(Class::DemonHunter);
        let shaman = readable_class_color(Class::Shaman);
        let dark_ink = Color32::from_rgb(0x0B, 0x0B, 0x0B);

        assert_eq!(dh, Color32::from_rgb(0xC7, 0x63, 0xEB));
        assert_eq!(text_on(dh), dark_ink);
        let dh_ratio = contrast_ratio(dh, dark_ink);
        assert!(
            dh_ratio >= 6.0,
            "Devourer DH chip contrast against #0B0B0B ink was {dh_ratio:.2}, expected >= 6.0"
        );

        assert_eq!(shaman, Color32::from_rgb(0x4B, 0xA3, 0xFF));
        assert_eq!(text_on(shaman), dark_ink);
        let sh_ratio = contrast_ratio(shaman, dark_ink);
        assert!(
            sh_ratio >= 6.0,
            "Enh Shaman chip contrast against #0B0B0B ink was {sh_ratio:.2}, expected >= 6.0"
        );
    }

    #[test]
    fn mix_and_text_on_behave_predictably_across_palette() {
        assert_eq!(mix(BG, ACCENT, 0.0), BG);
        assert_eq!(mix(BG, ACCENT, 1.0), ACCENT);
        assert_eq!(
            mix(Color32::BLACK, Color32::WHITE, 0.5),
            Color32::from_rgb(128, 128, 128)
        );

        assert_eq!(text_on(Color32::WHITE), Color32::from_rgb(0x0B, 0x0B, 0x0B));
        assert_eq!(text_on(ACCENT), Color32::from_rgb(0x0B, 0x0B, 0x0B));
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
    fn install_sets_nem_obsidian_visuals_neutral_buttons_and_suite_font_chain() {
        let ctx = egui::Context::default();
        install(&ctx);

        assert!(!ctx.options(|o| o.zoom_with_keyboard));
        assert_eq!(ctx.theme(), Theme::Dark);
        let style = ctx.style_of(Theme::Dark);
        assert_eq!(style.animation_time, 0.0);
        assert_eq!(style.visuals.panel_fill, BG);
        assert_eq!(style.visuals.window_fill, SURFACE2);
        assert_eq!(style.visuals.extreme_bg_color, WELL);
        assert_eq!(style.visuals.faint_bg_color, SURFACE);
        assert_eq!(style.visuals.selection.bg_fill, ORANGE_BG);
        assert_eq!(
            style.visuals.widgets.inactive.corner_radius,
            CornerRadius::same(RADIUS)
        );

        // P6: solid scrollbar thumb colors use locked Nem-Obsidian #424242 (idle) / #9E9E9E (hovered/active),
        // while weak_bg_fill preserves neutral obsidian surfaces with zero legacy blue-grey (#3E495B / #5A6880).
        let legacy_inactive = Color32::from_rgb(0x3E, 0x49, 0x5B);
        let legacy_hovered = Color32::from_rgb(0x5A, 0x68, 0x80);
        assert!(!style.spacing.scroll.floating);
        assert!(!style.spacing.scroll.foreground_color);
        assert_eq!(
            style.visuals.widgets.inactive.bg_fill,
            Color32::from_rgb(0x42, 0x42, 0x42)
        );
        assert_eq!(style.visuals.widgets.inactive.weak_bg_fill, SURFACE2);
        assert_ne!(style.visuals.widgets.inactive.bg_fill, legacy_inactive);
        assert_eq!(
            style.visuals.widgets.hovered.bg_fill,
            Color32::from_rgb(0x9E, 0x9E, 0x9E)
        );
        assert_eq!(style.visuals.widgets.hovered.weak_bg_fill, SURFACE_HI);
        assert_ne!(style.visuals.widgets.hovered.bg_fill, legacy_hovered);
        assert_eq!(
            style.visuals.widgets.active.bg_fill,
            Color32::from_rgb(0x9E, 0x9E, 0x9E)
        );
        assert_eq!(style.visuals.widgets.active.weak_bg_fill, ORANGE_BG);

        // 5-step typography scale and suite font families.
        assert_eq!(
            style.text_styles.get(&TextStyle::Heading),
            Some(&display(FONT_HERO))
        );
        assert_eq!(
            style.text_styles.get(&TextStyle::Body),
            Some(&body(FONT_BODY))
        );
        assert_eq!(
            style.text_styles.get(&TextStyle::Button),
            Some(&semi(FONT_CONTROL))
        );
        assert_eq!(
            style.text_styles.get(&TextStyle::Small),
            Some(&body(FONT_META))
        );
        assert_eq!(
            style.text_styles.get(&TextStyle::Monospace),
            Some(&mono(FONT_CONTROL))
        );
        assert_eq!(
            font_bold(16.0),
            FontId::new(16.0, FontFamily::Name("semi".into()))
        );
        assert_eq!(
            display(16.0),
            FontId::new(16.0, FontFamily::Name("display".into()))
        );
        assert_eq!(
            monob(13.0),
            FontId::new(13.0, FontFamily::Name("monob".into()))
        );
    }
}
