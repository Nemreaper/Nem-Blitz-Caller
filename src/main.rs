#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use nem_blitz_caller::{bridge, chat, comp, specs, strategy};

mod bridge_installer;
mod clipboard;
mod platform;
mod prefs;
mod self_update;
mod session;
mod theme;
mod ui;
mod updater;

use std::sync::Arc;

use eframe::egui;

/// Window and taskbar icon: Nem Segmented Hex Bolt (64x64 RGBA).
fn icon() -> egui::IconData {
    const N: u32 = 64;
    egui::IconData {
        rgba: include_bytes!("../assets/icon_64.rgba").to_vec(),
        width: N,
        height: N,
    }
}

fn main() -> eframe::Result {
    let demo = std::env::args().skip_while(|a| a != "--demo-state").nth(1);
    let (init_size, min_size) = match demo.as_deref() {
        Some("min-960") => ([960.0, 620.0], [960.0, 620.0]),
        Some("match-520") => ([520.0, 680.0], [420.0, 480.0]),
        Some("match-420") => ([420.0, 480.0], [420.0, 480.0]),
        Some("wide-1600") => ([1600.0, 900.0], [960.0, 620.0]),
        _ => ([1180.0, 760.0], [960.0, 620.0]),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Nem: Blitz Caller")
            .with_inner_size(init_size)
            .with_min_inner_size(min_size)
            .with_icon(Arc::new(icon())),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Nem: Blitz Caller",
        options,
        Box::new(move |cc| Ok(Box::new(ui::BlitzApp::new(cc, demo.as_deref())))),
    )
}

#[cfg(test)]
mod tests {
    use super::icon;

    #[test]
    fn embedded_window_icon_is_valid_64x64_rgba() {
        let data = icon();
        assert_eq!(data.width, 64);
        assert_eq!(data.height, 64);
        assert_eq!(data.rgba.len(), 64 * 64 * 4);
        let non_zero_alpha = data.rgba.chunks_exact(4).filter(|px| px[3] > 0).count();
        assert!(
            non_zero_alpha > 0,
            "embedded icon must contain non-zero alpha pixels"
        );
    }
}
