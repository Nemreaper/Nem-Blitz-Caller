#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use nem_blitz_caller::{bridge, chat, comp, specs, strategy};

mod bridge_installer;
mod clipboard;
mod plan_store;
mod platform;
mod prefs;
mod self_update;
mod session;
mod theme;
mod ui;
mod updater;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

/// Parses supported CLI flags (`--demo-state <preset>`, `--plans-dir <path>`).
fn parse_cli_args(args: impl IntoIterator<Item = String>) -> (Option<String>, Option<PathBuf>) {
    let mut demo: Option<String> = None;
    let mut plans_dir: Option<PathBuf> = None;
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--demo-state" {
            if let Some(val) = iter.next()
                && !val.is_empty()
            {
                demo = Some(val);
            }
        } else if let Some(val) = arg.strip_prefix("--demo-state=") {
            if !val.is_empty() {
                demo = Some(val.to_string());
            }
        } else if arg == "--plans-dir" {
            if let Some(val) = iter.next()
                && !val.is_empty()
            {
                plans_dir = Some(PathBuf::from(val));
            }
        } else if let Some(val) = arg.strip_prefix("--plans-dir=")
            && !val.is_empty()
        {
            plans_dir = Some(PathBuf::from(val));
        }
    }
    (demo, plans_dir)
}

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
    let (demo, plans_dir) = parse_cli_args(std::env::args());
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
        Box::new(move |cc| {
            Ok(Box::new(ui::BlitzApp::new(
                cc,
                demo.as_deref(),
                plans_dir.as_deref(),
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::{icon, parse_cli_args};
    use std::path::PathBuf;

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

    #[test]
    fn parse_cli_args_extracts_demo_state_and_plans_dir() {
        let (demo, plans) = parse_cli_args(
            [
                "NemBlitzCaller",
                "--demo-state",
                "setup-eots",
                "--plans-dir",
                r"C:\Temp\plans",
            ]
            .into_iter()
            .map(String::from),
        );
        assert_eq!(demo.as_deref(), Some("setup-eots"));
        assert_eq!(plans, Some(PathBuf::from(r"C:\Temp\plans")));

        let (demo_eq, plans_eq) = parse_cli_args(
            [
                "NemBlitzCaller",
                "--plans-dir=/tmp/custom-plans",
                "--demo-state=match-520",
            ]
            .into_iter()
            .map(String::from),
        );
        assert_eq!(demo_eq.as_deref(), Some("match-520"));
        assert_eq!(plans_eq, Some(PathBuf::from("/tmp/custom-plans")));

        let (demo_empty, plans_empty) = parse_cli_args(
            ["NemBlitzCaller", "--plans-dir=", "--demo-state="]
                .into_iter()
                .map(String::from),
        );
        assert_eq!(demo_empty, None);
        assert_eq!(plans_empty, None);
    }
}
