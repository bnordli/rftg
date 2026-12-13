//! Desktop GUI to play Race for the Galaxy against the neural-network AI.
//!
//! The rules engine runs on a worker thread ([`control::spawn_game`]); human
//! decisions are described by [`decision::DecisionRequest`] (a toolkit-free
//! port of gui.c's `gui_choose_*` functions) and answered from the egui UI
//! in [`app`].

pub mod analyze;
pub mod app;
pub mod coach;
pub mod control;
pub mod decision;
pub mod describe;
pub mod goals;
pub mod images;
mod labels;
pub mod record;
pub mod recorder;
pub mod replay;

use std::path::PathBuf;

/// Directory of the networks shipped with the source tree.
pub const SOURCE_NET_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/network");

/// Options for [`run`].
#[derive(Clone, Debug, Default)]
pub struct GuiOptions {
    /// Directories searched for `rftg.{eval,role}.*.net` files, in order.
    pub net_dirs: Vec<PathBuf>,
    /// `images.data` file (or a directory containing it). When `None`, the
    /// bundle is looked for next to the executable, in the current
    /// directory and in the source tree.
    pub images: Option<PathBuf>,
    /// Initial game parameters (player name, expansion, ...).
    pub setup: Option<control::GameSetup>,
    /// Game log to open in the replay viewer at startup.
    pub replay: Option<PathBuf>,
}

/// Default network search path: `network/` next to the executable, `./network`
/// and the source tree's `src/network`, keeping those that exist.
pub fn default_net_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(parent) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    {
        dirs.push(parent.join("network"));
    }
    dirs.push(PathBuf::from("network"));
    dirs.push(PathBuf::from(SOURCE_NET_DIR));
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

/// Open the window and run until it is closed.
pub fn run(opts: GuiOptions) -> anyhow::Result<()> {
    let native = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([800.0, 600.0])
            .with_title("Race for the Galaxy"),
        ..Default::default()
    };
    eframe::run_native(
        "Race for the Galaxy",
        native,
        Box::new(move |cc| Ok(Box::new(app::RftgApp::new(cc, opts)))),
    )
    .map_err(|e| anyhow::anyhow!("GUI error: {e}"))
}
