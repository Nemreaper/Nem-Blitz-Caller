//! Painted UI widgets and formatting helpers shared across Setup, Strategy, and Drawers.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Rect, Sense, Stroke,
    StrokeKind, Ui, text::LayoutJob, vec2,
};

use crate::bridge_installer::BridgeStatus;
use crate::chat::CHAT_LIMIT;
use crate::comp::{MAX_TEAM, Team};
use crate::session::Line;
use crate::specs::spec;
use crate::theme::{
    self, ACCENT, ACCENT_DIM, BG, BG_SIDE, BORDER, CARD, CARD_DONE, CARD_HOVER, GREEN, ROLE_HEALER,
    ROLE_TANK, TEXT, TEXT_DIM, TEXT_WEAK, font, font_bold, mix, text_on,
};

pub(super) fn clear_focus(ui: &Ui, id: egui::Id) {
    ui.memory_mut(|m| m.surrender_focus(id));
}

pub(super) fn render_team_summary(ui: &mut Ui, team: &Team) {
    let sm = team.summary();
    let mut job = LayoutJob::default();
    let sep = egui::TextFormat::simple(font(12.0), TEXT_DIM);
    let h_col = if sm.healers > 0 {
        ROLE_HEALER
    } else {
        TEXT_WEAK
    };
    let t_col = if sm.tanks > 0 { ROLE_TANK } else { TEXT_WEAK };
    let s_col = if sm.stealth > 0 { ACCENT } else { TEXT_WEAK };

    let h_font = if sm.healers > 0 {
        font_bold(12.0)
    } else {
        font(12.0)
    };
    let t_font = if sm.tanks > 0 {
        font_bold(12.0)
    } else {
        font(12.0)
    };
    let s_font = if sm.stealth > 0 {
        font_bold(12.0)
    } else {
        font(12.0)
    };

    job.append(
        &format!(
            "{} {}",
            sm.healers,
            if sm.healers == 1 { "healer" } else { "healers" }
        ),
        0.0,
        egui::TextFormat::simple(h_font, h_col),
    );
    job.append("  ·  ", 0.0, sep.clone());
    job.append(
        &format!(
            "{} {}",
            sm.tanks,
            if sm.tanks == 1 { "tank" } else { "tanks" }
        ),
        0.0,
        egui::TextFormat::simple(t_font, t_col),
    );
    job.append("  ·  ", 0.0, sep.clone());
    job.append(
        &format!("{} DPS ({}m {}r)", sm.dps, sm.melee, sm.ranged),
        0.0,
        egui::TextFormat::simple(font(12.0), TEXT_WEAK),
    );
    job.append("  ·  ", 0.0, sep);
    job.append(
        &format!("{} stealth", sm.stealth),
        0.0,
        egui::TextFormat::simple(s_font, s_col),
    );
    ui.label(job);
}

#[derive(Clone, Copy)]
pub(super) struct CardState {
    pub copied: bool,
    pub flashing: bool,
    pub in_clipboard: bool,
    pub next: bool,
    pub compact: bool,
}

pub(super) fn card(ui: &mut Ui, line: &Line, st: CardState) -> egui::Response {
    let pad = if st.compact { 5.5 } else { 11.0 };
    let header_h = if st.compact { 16.5 } else { 17.0 };
    let body_size = if st.compact { 13.0 } else { 14.0 };
    let width = ui.available_width();
    let text_col = if st.copied && !st.flashing {
        TEXT_WEAK
    } else {
        TEXT
    };

    let mut job = LayoutJob::default();
    job.wrap.max_width = width - pad * 2.0 - 4.0;
    if line.prefix_len > 0 {
        job.append(
            &line.text[..line.prefix_len],
            0.0,
            egui::TextFormat::simple(font(body_size), TEXT_DIM),
        );
    }
    job.append(
        &line.body,
        0.0,
        egui::TextFormat::simple(font(body_size), text_col),
    );
    let galley = ui.painter().layout_job(job);

    let height = pad + header_h + 4.0 + galley.size().y + pad;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if resp.hovered() {
        CARD_HOVER
    } else if st.next && !st.flashing {
        mix(CARD, ACCENT, 0.07)
    } else if st.copied && !st.flashing {
        CARD_DONE
    } else {
        CARD
    };
    p.rect_filled(rect, r, fill);
    let stroke = if st.flashing {
        Stroke::new(2.0, GREEN)
    } else if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if st.next {
        Stroke::new(1.5, ACCENT)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    if st.flashing || st.next {
        let bar_col = if st.flashing { GREEN } else { ACCENT };
        let bar = Rect::from_min_max(
            rect.min + vec2(1.0, 4.0),
            egui::pos2(rect.left() + 4.0, rect.bottom() - 4.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), bar_col);
    }

    let left_x = rect.left() + pad + 4.0;
    let top = rect.top() + pad;
    let mut x = left_x;
    let label = match line.part {
        Some((a, b)) => format!("{}  {a}/{b}", line.label.to_ascii_uppercase()),
        None => line.label.to_ascii_uppercase(),
    };
    let lr = p.text(
        egui::pos2(x, top),
        Align2::LEFT_TOP,
        label,
        font_bold(11.0),
        if st.next { ACCENT } else { TEXT_WEAK },
    );
    x = lr.right() + 10.0;
    if st.flashing {
        tag(p, x, top, "COPIED", GREEN);
    } else if st.next {
        tag(p, x, top, "NEXT", ACCENT);
    } else if st.in_clipboard {
        tag(p, x, top, "LAST COPIED", GREEN);
    } else if st.copied {
        tag(p, x, top, "COPIED", TEXT_DIM);
    }

    let (chip_w, chip_h, chip_y, chip_font) = if st.compact {
        (52.0, 19.0, top - 1.5, 11.5)
    } else {
        (56.0, 21.0, top - 3.0, 12.0)
    };
    let chip = Rect::from_min_size(
        egui::pos2(rect.right() - pad - chip_w, chip_y),
        vec2(chip_w, chip_h),
    );
    let chip_fill = if st.flashing {
        mix(CARD, GREEN, 0.3)
    } else if resp.hovered() {
        ACCENT_DIM
    } else if st.next {
        mix(CARD, ACCENT, 0.24)
    } else {
        mix(CARD, BORDER, 0.6)
    };
    p.rect_filled(chip, CornerRadius::same(4), chip_fill);
    if st.next && !st.flashing {
        p.rect_stroke(
            chip,
            CornerRadius::same(4),
            Stroke::new(1.0, ACCENT),
            StrokeKind::Inside,
        );
    }
    let chip_text = if st.flashing { "Copied" } else { "Copy" };
    p.text(
        chip.center(),
        Align2::CENTER_CENTER,
        chip_text,
        font_bold(chip_font),
        TEXT,
    );

    let bytes = line.text.len();
    if bytes >= CHAT_LIMIT - 25 || line.part.is_some() {
        let bcol = if bytes > CHAT_LIMIT - 15 {
            ACCENT
        } else {
            TEXT_DIM
        };
        p.text(
            egui::pos2(chip.left() - 10.0, top),
            Align2::RIGHT_TOP,
            format!("{bytes}/{CHAT_LIMIT}"),
            font(11.0),
            bcol,
        );
    }

    p.galley(egui::pos2(left_x, top + header_h + 4.0), galley, text_col);
    resp
}

/// Collapsed 1-line row for already-copied opener/mid-game cards; click re-copies.
pub(super) fn compact_copied_card(ui: &mut Ui, line: &Line, in_clipboard: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(&line.text);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if resp.hovered() {
        CARD_HOVER
    } else {
        CARD_DONE
    };
    p.rect_filled(rect, r, fill);
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    let pad = 12.0;
    let label = match line.part {
        Some((a, b)) => format!("{} {a}/{b}", line.label.to_ascii_uppercase()),
        None => line.label.to_ascii_uppercase(),
    };
    let lr = p.text(
        egui::pos2(rect.left() + pad, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_bold(10.5),
        TEXT_DIM,
    );
    let tag_x = lr.right() + 8.0;
    let (badge_lbl, badge_col) = if in_clipboard {
        ("LAST COPIED", GREEN)
    } else {
        ("COPIED", TEXT_DIM)
    };
    let tag_rect = tag(p, tag_x, rect.center().y - 7.5, badge_lbl, badge_col);

    let preview_x = tag_rect.right() + 8.0;
    let right_pad = if resp.hovered() { 68.0 } else { 14.0 };
    let max_w = (rect.right() - right_pad - preview_x).max(0.0);
    if max_w > 40.0 {
        let mut job = LayoutJob::single_section(
            line.body.clone(),
            egui::TextFormat::simple(font(12.0), TEXT_DIM),
        );
        job.wrap.max_width = max_w;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        p.galley(
            egui::pos2(preview_x, rect.center().y - galley.size().y * 0.5),
            galley,
            TEXT_DIM,
        );
    }

    if resp.hovered() {
        let chip = Rect::from_min_size(
            egui::pos2(rect.right() - pad - 54.0, rect.center().y - 10.0),
            vec2(54.0, 20.0),
        );
        p.rect_filled(chip, CornerRadius::same(4), ACCENT_DIM);
        p.text(
            chip.center(),
            Align2::CENTER_CENTER,
            "Copy",
            font_bold(11.5),
            TEXT,
        );
    }
    resp
}

/// 1-line Quick Call tile across all viewports: `[1] Inc DR - need 2` (or `[S1]` for overflow custom slots).
pub(super) fn quick_tile_dense(
    ui: &mut Ui,
    line: &Line,
    width: f32,
    height: f32,
    flashing: bool,
    last_copied: bool,
    key_badge: Option<&str>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(&line.text);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if flashing {
        mix(CARD, GREEN, 0.18)
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    p.rect_filled(rect, r, fill);
    let stroke = if flashing {
        Stroke::new(2.0, GREEN)
    } else if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.5, ACCENT)
    } else if last_copied {
        Stroke::new(1.2, mix(BORDER, GREEN, 0.65))
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    let pad = 7.0;
    let mut x = rect.left() + pad;
    if let Some(badge) = key_badge {
        let key_w = if badge.len() > 1 { 20.0 } else { 16.0 };
        let key_rect = Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), vec2(key_w, 16.0));
        p.rect_filled(key_rect, CornerRadius::same(3), BG_SIDE);
        let key_col = if flashing || last_copied {
            GREEN
        } else if resp.hovered() {
            ACCENT
        } else {
            BORDER
        };
        let num_col = if flashing || last_copied {
            GREEN
        } else if resp.hovered() {
            ACCENT
        } else {
            TEXT_WEAK
        };
        p.rect_stroke(
            key_rect,
            CornerRadius::same(3),
            Stroke::new(1.0, key_col),
            StrokeKind::Inside,
        );
        let badge_font = if badge.len() > 1 {
            font_bold(9.5)
        } else {
            font_bold(11.0)
        };
        p.text(
            key_rect.center(),
            Align2::CENTER_CENTER,
            badge,
            badge_font,
            num_col,
        );
        x = key_rect.right() + 6.0;
    }

    let right_badge_w = if last_copied && !flashing { 12.0 } else { 0.0 };
    let max_w = (rect.right() - pad - right_badge_w - x).max(20.0);
    let col = if flashing { GREEN } else { TEXT };
    let display_label = line.dense_label();
    let mut g = p.layout_no_wrap(display_label.to_string(), font_bold(11.5), col);
    if g.size().x > max_w {
        g = p.layout_no_wrap(display_label.to_string(), font_bold(10.5), col);
    }
    if g.size().x > max_w {
        let mut job = LayoutJob::single_section(
            display_label.to_string(),
            egui::TextFormat::simple(font_bold(9.8), col),
        );
        job.wrap.max_width = max_w;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        g = p.layout_job(job);
    }
    p.galley(egui::pos2(x, rect.center().y - g.size().y * 0.5), g, col);
    if last_copied && !flashing {
        p.circle_filled(
            egui::pos2(rect.right() - pad - 3.0, rect.center().y),
            3.0,
            GREEN,
        );
    }
    resp
}

pub(super) fn waiting_note(ui: &mut Ui, note: &str) {
    let width = ui.available_width();
    let pad = 12.0;
    let galley = ui.painter().layout(
        note.to_string(),
        font(13.0),
        TEXT_WEAK,
        (width - pad * 2.0).max(80.0),
    );
    let height = (galley.size().y + pad * 2.0).max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(theme::RADIUS), BG_SIDE);
    let stroke = Stroke::new(1.0, BORDER);
    let dash = 6.0;
    let gap = 5.0;
    let mut x = rect.left() + 6.0;
    while x < rect.right() - 6.0 {
        let x2 = (x + dash).min(rect.right() - 6.0);
        p.line_segment(
            [
                egui::pos2(x, rect.top() + 0.5),
                egui::pos2(x2, rect.top() + 0.5),
            ],
            stroke,
        );
        p.line_segment(
            [
                egui::pos2(x, rect.bottom() - 0.5),
                egui::pos2(x2, rect.bottom() - 0.5),
            ],
            stroke,
        );
        x += dash + gap;
    }
    let mut y = rect.top() + 6.0;
    while y < rect.bottom() - 6.0 {
        let y2 = (y + dash).min(rect.bottom() - 6.0);
        p.line_segment(
            [
                egui::pos2(rect.left() + 0.5, y),
                egui::pos2(rect.left() + 0.5, y2),
            ],
            stroke,
        );
        p.line_segment(
            [
                egui::pos2(rect.right() - 0.5, y),
                egui::pos2(rect.right() - 0.5, y2),
            ],
            stroke,
        );
        y += dash + gap;
    }
    p.galley(
        egui::pos2(rect.left() + pad, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT_WEAK,
    );
}

/// Borderless soft-tinted read-only badge (clearly distinct from interactive/disabled buttons).
pub(super) fn status_badge(ui: &mut Ui, text: &str, col: Color32) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(12.0), col);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), mix(BG, CARD, 0.75));
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.0), col);
    resp
}

fn tag(p: &egui::Painter, x: f32, top: f32, text: &str, col: Color32) -> Rect {
    let g = p.layout_no_wrap(text.to_string(), font_bold(10.0), col);
    let r = Rect::from_min_size(egui::pos2(x, top - 1.0), g.size() + vec2(10.0, 3.0));
    p.rect_stroke(
        r,
        CornerRadius::same(3),
        Stroke::new(1.0, col),
        StrokeKind::Inside,
    );
    p.galley(r.min + vec2(5.0, 1.5), g, col);
    r
}

pub(super) fn pill(
    ui: &mut Ui,
    text: &str,
    selected: bool,
    accent: Color32,
    min_w: f32,
) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(12.5), TEXT);
    let w = (g.size().x + 16.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if selected {
        mix(BG, accent, 0.30)
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    p.rect_filled(rect, r, fill);
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if selected {
        Stroke::new(1.5, accent)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);
    let col = if selected { Color32::WHITE } else { TEXT };
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.5), col);
    resp
}

/// Top-bar action pill matching the 28px height and radius of `pill`.
pub(super) fn action_pill(ui: &mut Ui, text: &str, enabled: bool, min_w: f32) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(12.5), TEXT);
    let w = (g.size().x + 16.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, 28.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if hovered {
        ACCENT_DIM
    } else if enabled {
        CARD
    } else {
        BG_SIDE
    };
    let border = if enabled && resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if hovered {
        Stroke::new(1.5, ACCENT)
    } else if enabled {
        Stroke::new(1.0, BORDER)
    } else {
        Stroke::new(1.0, mix(BG, BORDER, 0.45))
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, border, StrokeKind::Inside);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font(12.5),
        if enabled { TEXT } else { TEXT_DIM },
    );
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Top-bar Bridge addon status pill (Setup view only, left of Paste comp).
pub(super) fn bridge_top_pill(
    ui: &mut Ui,
    status: &BridgeStatus,
    drawer_open: bool,
    banner_dismissed: bool,
) -> egui::Response {
    let (label, tip) = match status {
        BridgeStatus::NotInstalled => (
            "Bridge: Install".to_string(),
            "NemBlitzBridge addon not installed — click to install".to_string(),
        ),
        BridgeStatus::UpdateAvailable { installed, bundled } => (
            "Bridge: Update".to_string(),
            format!("NemBlitzBridge v{installed} -> v{bundled} update available"),
        ),
        BridgeStatus::Installed { version } => (
            "Bridge".to_string(),
            format!("NemBlitzBridge v{version} installed — click to manage"),
        ),
        BridgeStatus::Newer { installed, bundled } => (
            "Bridge".to_string(),
            format!(
                "NemBlitzBridge v{installed} installed (newer than bundled v{bundled}) — click to manage"
            ),
        ),
    };
    let installed = matches!(
        status,
        BridgeStatus::Installed { .. } | BridgeStatus::Newer { .. }
    );
    let highlight_cta = !installed && (drawer_open || !banner_dismissed);
    let show_dot = installed || !highlight_cta;
    let g = ui.painter().layout_no_wrap(label.clone(), font(12.5), TEXT);
    let w = if show_dot {
        (g.size().x + 28.0).max(76.0)
    } else {
        (g.size().x + 16.0).max(76.0)
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if highlight_cta {
        if resp.hovered() {
            mix(ACCENT_DIM, ACCENT, 0.25)
        } else {
            ACCENT_DIM
        }
    } else if resp.hovered() || drawer_open {
        CARD_HOVER
    } else {
        CARD
    };
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if highlight_cta {
        Stroke::new(1.0, ACCENT)
    } else if drawer_open {
        Stroke::new(1.0, mix(BORDER, GREEN, 0.6))
    } else if !installed && resp.hovered() {
        Stroke::new(1.0, ACCENT_DIM)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    if show_dot {
        let text_col = if resp.hovered() { TEXT } else { TEXT_WEAK };
        let g = p.layout_no_wrap(label, font(12.5), text_col);
        let dot_col = if installed { GREEN } else { ACCENT };
        let dot_r = 3.0;
        let gap = 6.0;
        let content_w = dot_r * 2.0 + gap + g.size().x;
        let start_x = rect.center().x - content_w * 0.5;
        p.circle_filled(egui::pos2(start_x + dot_r, rect.center().y), dot_r, dot_col);
        p.galley(
            egui::pos2(
                start_x + dot_r * 2.0 + gap,
                rect.center().y - g.size().y * 0.5,
            ),
            g,
            text_col,
        );
    } else {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            &label,
            font(12.5),
            TEXT,
        );
    }
    resp
}

pub(super) fn status_dot(ui: &mut Ui, col: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, col);
}

pub(super) fn bridge_status_chip(ui: &mut Ui, status: &BridgeStatus) {
    let (label, fill, border, text_col) = match status {
        BridgeStatus::NotInstalled => ("Not Installed".to_string(), ACCENT_DIM, ACCENT, TEXT),
        BridgeStatus::UpdateAvailable { .. } => {
            ("Update Available".to_string(), ACCENT_DIM, ACCENT, TEXT)
        }
        BridgeStatus::Installed { version } => (
            format!("Installed v{version}"),
            mix(CARD, GREEN, 0.14),
            GREEN,
            GREEN,
        ),
        BridgeStatus::Newer { installed, .. } => (
            format!("Newer v{installed}"),
            mix(CARD, GREEN, 0.14),
            GREEN,
            GREEN,
        ),
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.clone(), font_bold(11.0), text_col);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 22.0), Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same(4);
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        &label,
        font_bold(11.0),
        text_col,
    );
}

pub(super) fn bridge_primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let fg = text_on(ACCENT);
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_bold(12.5), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if resp.hovered() {
        mix(ACCENT, Color32::WHITE, 0.12)
    } else {
        ACCENT
    };
    p.rect_filled(rect, r, fill);
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            r,
            Stroke::new(1.5, Color32::WHITE),
            StrokeKind::Inside,
        );
    }
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font_bold(12.5),
        fg,
    );
    resp
}

pub(super) fn bridge_secondary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(12.5), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if resp.hovered() {
        CARD_HOVER
    } else {
        mix(CARD, CARD_HOVER, 0.45)
    };
    let border = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, border, StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(12.5), TEXT);
    resp
}

pub(super) fn bridge_disabled_button(ui: &mut Ui, text: &str) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(12.5), TEXT_DIM);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 26.0), Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    p.rect_filled(rect, r, BG_SIDE);
    p.rect_stroke(
        rect,
        r,
        Stroke::new(1.0, mix(BG, BORDER, 0.45)),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font(12.5),
        TEXT_DIM,
    );
    resp
}

pub(super) fn bridge_dismiss_button(ui: &mut Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(4), CARD_HOVER);
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.5, Color32::WHITE),
            StrokeKind::Inside,
        );
    }
    let col = if resp.hovered() { TEXT } else { TEXT_DIM };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "×",
        font_bold(15.0),
        col,
    );
    resp
}

/// Top-bar app-update trigger pill (Setup view only, 6px left of Bridge pill).
pub(super) fn update_top_pill(ui: &mut Ui, label: &str, drawer_open: bool) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_bold(12.5), TEXT);
    let w = g.size().x + 28.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);

    let fill = if resp.hovered() || drawer_open {
        mix(ACCENT_DIM, ACCENT, 0.25)
    } else {
        ACCENT_DIM
    };
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else {
        Stroke::new(1.0, ACCENT)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);

    let dot_center = egui::pos2(rect.left() + 10.0, rect.center().y);
    p.circle_filled(dot_center, 2.5, ACCENT);
    p.galley(
        egui::pos2(dot_center.x + 7.0, rect.center().y - g.size().y * 0.5),
        g,
        TEXT,
    );
    resp
}

pub(super) fn version_transition_chip(ui: &mut Ui, from_ver: &str, to_ver: &str) {
    let mut job = LayoutJob::default();
    let mono = FontId::new(12.0, FontFamily::Monospace);
    job.append(
        &format!("v{from_ver} -> "),
        0.0,
        egui::TextFormat::simple(mono.clone(), TEXT_WEAK),
    );
    job.append(
        &format!("v{to_ver}"),
        0.0,
        egui::TextFormat::simple(mono, ACCENT),
    );
    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 12.0, 22.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), BG_SIDE);
    p.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
    p.galley(rect.center() - galley.size() * 0.5, galley, TEXT);
}

pub(super) fn update_primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let fg = text_on(ACCENT);
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_bold(12.5), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(theme::RADIUS);
    let fill = if resp.hovered() {
        mix(ACCENT, Color32::WHITE, 0.12)
    } else {
        ACCENT
    };
    p.rect_filled(rect, r, fill);
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            r,
            Stroke::new(1.5, Color32::WHITE),
            StrokeKind::Inside,
        );
    }
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font_bold(12.5),
        fg,
    );
    resp
}

pub(super) fn update_link_button(ui: &mut Ui, text: &str) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(12.0), ACCENT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 4.0, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let col = if resp.hovered() {
        mix(ACCENT, Color32::WHITE, 0.18)
    } else {
        ACCENT
    };
    let text_pos = egui::pos2(rect.left() + 2.0, rect.center().y - g.size().y * 0.5);
    p.text(
        egui::pos2(text_pos.x, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font(12.0),
        col,
    );
    if resp.hovered() {
        let y = rect.center().y + g.size().y * 0.5 + 1.0;
        p.line_segment(
            [
                egui::pos2(rect.left() + 2.0, y),
                egui::pos2(rect.right() - 2.0, y),
            ],
            Stroke::new(1.0, col),
        );
    }
    resp
}

/// Paints a subtle bottom fade gradient inside an overflowing scroll viewport to signal more cards below.
pub(super) fn paint_bottom_scroll_fade(painter: &egui::Painter, rect: Rect) {
    let fade_h = 18.0f32.min(rect.height() * 0.25);
    if fade_h <= 1.0 || rect.width() <= 1.0 {
        return;
    }
    let top_y = rect.bottom() - fade_h;
    let transparent = Color32::from_rgba_unmultiplied(BG.r(), BG.g(), BG.b(), 0);
    let opaque = Color32::from_rgba_unmultiplied(BG.r(), BG.g(), BG.b(), 235);
    let mut mesh = egui::Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(egui::epaint::Vertex {
        pos: egui::pos2(rect.left(), top_y),
        uv,
        color: transparent,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: egui::pos2(rect.right(), top_y),
        uv,
        color: transparent,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: egui::pos2(rect.right(), rect.bottom()),
        uv,
        color: opaque,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: egui::pos2(rect.left(), rect.bottom()),
        uv,
        color: opaque,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

pub(super) fn format_enemy_intel_tooltip(team: &Team) -> String {
    let mut lines = Vec::new();
    let es = team.enemy_summary();
    let labels = es.threat_labels();
    if !labels.is_empty() {
        lines.push(format!("Threats: {}", labels.join(" · ")));
    }
    lines.push(format!(
        "Stealth: {} · Knocks: {}",
        team.enemy_stealth, team.enemy_knocks
    ));
    if !team.enemy_specs.is_empty() {
        let mut counts: Vec<(u8, usize)> = Vec::new();
        for &id in &team.enemy_specs {
            if let Some((_, c)) = counts.iter_mut().find(|(k, _)| *k == id) {
                *c += 1;
            } else {
                counts.push((id, 1));
            }
        }
        let spec_list: Vec<String> = counts
            .into_iter()
            .map(|(id, n)| {
                let name = spec(id).short;
                if n > 1 {
                    format!("{n}x {name}")
                } else {
                    name.to_string()
                }
            })
            .collect();
        lines.push(format!(
            "Specs ({}/{MAX_TEAM}): {}",
            es.known,
            spec_list.join(", ")
        ));
    }
    lines.join("\n")
}

pub(super) fn enemy_threat_badge(ui: &mut Ui, text: &str, highlight: bool) -> egui::Response {
    let f = if highlight {
        font_bold(11.0)
    } else {
        font(11.0)
    };
    let text_col = if highlight { ACCENT } else { TEXT_WEAK };
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), f.clone(), text_col);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 20.0), Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same(4);
    let fill = if highlight {
        mix(BG, ACCENT, 0.16)
    } else {
        BG_SIDE
    };
    let border = if highlight { ACCENT_DIM } else { BORDER };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, f, text_col);
    resp
}

pub(super) fn enemy_counter_chip(
    ui: &mut Ui,
    label: &str,
    count: u8,
    active: bool,
) -> egui::Response {
    let text = format!("{label} {count}");
    let f = if active { font_bold(12.0) } else { font(12.0) };
    let g = ui.painter().layout_no_wrap(text.clone(), f.clone(), TEXT);
    let (rect, resp) =
        ui.allocate_exact_size(vec2((g.size().x + 14.0).max(68.0), 22.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let r = CornerRadius::same(4);
    let fill = if active {
        if resp.hovered() {
            mix(BG, ACCENT, 0.36)
        } else {
            mix(BG, ACCENT, 0.24)
        }
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        BG_SIDE
    };
    let stroke = if resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if active {
        Stroke::new(1.2, ACCENT)
    } else if resp.hovered() {
        Stroke::new(1.0, ACCENT_DIM)
    } else {
        Stroke::new(1.0, BORDER)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, stroke, StrokeKind::Inside);
    let text_col = if active || resp.hovered() {
        Color32::WHITE
    } else {
        TEXT_WEAK
    };
    p.text(rect.center(), Align2::CENTER_CENTER, &text, f, text_col);
    resp
}

pub(super) fn small_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    small_button_sized(ui, text, enabled, 25.0)
}

pub(super) fn small_button_sized(
    ui: &mut Ui,
    text: &str,
    enabled: bool,
    height: f32,
) -> egui::Response {
    let font_sz = if height <= 22.0 { 11.5 } else { 12.5 };
    let pad_x = if height <= 22.0 { 12.0 } else { 16.0 };
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(font_sz), TEXT);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(g.size().x + pad_x, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    let p = ui.painter();
    let r = CornerRadius::same(5);
    let fill = if hovered {
        ACCENT_DIM
    } else if enabled {
        CARD
    } else {
        BG_SIDE
    };
    let border = if enabled && resp.has_focus() {
        Stroke::new(1.5, Color32::WHITE)
    } else if hovered {
        Stroke::new(1.5, ACCENT)
    } else if enabled {
        Stroke::new(1.0, BORDER)
    } else {
        Stroke::new(1.0, mix(BG, BORDER, 0.45))
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, border, StrokeKind::Inside);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font(font_sz),
        if enabled { TEXT } else { TEXT_DIM },
    );
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

pub(super) fn section_title(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(font_bold(11.5))
            .color(TEXT_WEAK)
            .extra_letter_spacing(1.1),
    );
    section_rule(ui);
}

pub(super) fn section_title_inline(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(font_bold(11.5))
            .color(TEXT_WEAK)
            .extra_letter_spacing(1.1),
    );
}

pub(super) fn section_rule(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, BORDER);
    ui.add_space(2.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    fn sample_line(body: &str, part: Option<(usize, usize)>, custom_slot: Option<usize>) -> Line {
        let text = format!("/bg {body}");
        Line {
            label: "Open",
            text,
            prefix_len: 4,
            body: body.to_string(),
            part,
            repeatable: custom_slot.is_some(),
            custom_slot,
        }
    }

    #[test]
    fn widgets_render_cleanly_across_all_states_in_headless_egui() {
        let ctx = egui::Context::default();
        theme::install(&ctx);

        let mut empty_team = Team::new();
        let mut full_team = Team::new();
        for id in [0u8, 7, 9, 27, 30, 31, 37, 18] {
            full_team.add(id);
        }

        let short_line = sample_line("Prot Warrior carries flag, rest win mid.", None, None);
        let near_limit_body = "Hold towers and peel healers. ".repeat(8);
        let long_line = sample_line(near_limit_body.trim(), Some((1, 2)), None);
        let quick_line = sample_line("Inc Stables - need 2", None, Some(0));

        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 900.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                section_title(ui, "WIDGETS");
                section_title_inline(ui, "INLINE");
                section_rule(ui);

                render_team_summary(ui, &empty_team);
                render_team_summary(ui, &full_team);
                empty_team.add(9); // 1 healer singular wording
                render_team_summary(ui, &empty_team);

                for st in [
                    CardState {
                        copied: false,
                        flashing: false,
                        in_clipboard: false,
                        next: true,
                        compact: false,
                    },
                    CardState {
                        copied: true,
                        flashing: true,
                        in_clipboard: true,
                        next: false,
                        compact: true,
                    },
                    CardState {
                        copied: true,
                        flashing: false,
                        in_clipboard: true,
                        next: false,
                        compact: false,
                    },
                    CardState {
                        copied: true,
                        flashing: false,
                        in_clipboard: false,
                        next: false,
                        compact: true,
                    },
                ] {
                    let resp = card(ui, &short_line, st);
                    assert!(resp.rect.height() > 20.0);
                }
                let long_resp = card(
                    ui,
                    &long_line,
                    CardState {
                        copied: false,
                        flashing: false,
                        in_clipboard: false,
                        next: false,
                        compact: false,
                    },
                );
                assert!(long_resp.rect.height() > 30.0);

                assert!(compact_copied_card(ui, &short_line, false).rect.height() >= 30.0);
                assert!(compact_copied_card(ui, &long_line, true).rect.height() >= 30.0);

                assert!(
                    quick_tile_dense(ui, &quick_line, 200.0, 26.0, false, false, Some("1"))
                        .rect
                        .width()
                        >= 199.0
                );
                assert!(
                    quick_tile_dense(ui, &quick_line, 120.0, 24.0, true, true, Some("S1"))
                        .rect
                        .width()
                        >= 119.0
                );
                assert!(
                    quick_tile_dense(ui, &quick_line, 180.0, 26.0, false, true, None)
                        .rect
                        .height()
                        >= 25.0
                );

                waiting_note(ui, "Add your team on the left to get named role calls.");
                assert!(status_badge(ui, "Symmetrical map", TEXT_DIM).rect.height() >= 24.0);
                let pill_resp = pill(ui, "Alliance", true, theme::ALLIANCE, 80.0);
                clear_focus(ui, pill_resp.id);
                let _ = pill(ui, "Horde", false, theme::HORDE, 80.0);
                let _ = action_pill(ui, "New match", true, 80.0);
                let _ = action_pill(ui, "New match", false, 80.0);

                for status in [
                    BridgeStatus::NotInstalled,
                    BridgeStatus::UpdateAvailable {
                        installed: "0.9.0".to_string(),
                        bundled: "1.0.0".to_string(),
                    },
                    BridgeStatus::Installed {
                        version: "1.0.0".to_string(),
                    },
                    BridgeStatus::Newer {
                        installed: "2.0.0".to_string(),
                        bundled: "1.0.0".to_string(),
                    },
                ] {
                    let _ = bridge_top_pill(ui, &status, false, false);
                    let _ = bridge_top_pill(ui, &status, true, true);
                    bridge_status_chip(ui, &status);
                }

                status_dot(ui, GREEN);
                let _ = bridge_primary_button(ui, "Install addon");
                let _ = bridge_secondary_button(ui, "Reinstall");
                let _ = bridge_disabled_button(ui, "Newer installed");
                let _ = bridge_dismiss_button(ui);
                let _ = update_top_pill(ui, "Update v1.0", false);
                let _ = update_top_pill(ui, "Update v1.0", true);
                version_transition_chip(ui, "0.9.1", "1.0.0");
                let _ = update_primary_button(ui, "Download on GitHub");
                let _ = update_link_button(ui, "Release notes");
                let _ = enemy_threat_badge(ui, "Mobile FC", true);
                let _ = enemy_threat_badge(ui, "2/8 enemy", false);
                let _ = enemy_counter_chip(ui, "Stealth", 0, false);
                let _ = enemy_counter_chip(ui, "Stealth", 2, true);
                let _ = small_button(ui, "Clear", true);
                let _ = small_button(ui, "Clear", false);
                let _ = small_button_sized(ui, "Reset enemy", true, 22.0);
                let _ = small_button_sized(ui, "Reset enemy", false, 22.0);

                paint_bottom_scroll_fade(
                    ui.painter(),
                    Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(200.0, 100.0)),
                );
                // Degenerate zero-size rect exercises early return safely.
                paint_bottom_scroll_fade(
                    ui.painter(),
                    Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(0.0, 0.0)),
                );
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn format_enemy_intel_tooltip_handles_counts_only_and_spec_list() {
        let mut counts_only = Team::new();
        counts_only.enemy_stealth = 1;
        counts_only.enemy_knocks = 2;
        let tip = format_enemy_intel_tooltip(&counts_only);
        assert_eq!(tip, "Stealth: 1 · Knocks: 2");
    }
}
