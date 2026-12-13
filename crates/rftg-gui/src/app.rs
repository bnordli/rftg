//! The egui application: new-game dialog, table view and decision panel.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use rftg_core::cards::GOAL_NAME;
use rftg_core::consts::*;
use rftg_core::engine::*;
use rftg_core::game::{EXP_INFO, GOOD_PRINTABLE, Game, PLAIN_ACTNAME};
use rftg_core::library;

mod coach_ui;
mod replay_ui;

use crate::GuiOptions;
use crate::control::{AiPool, GameHandle, GameSetup, ToUi, spawn_game};
use crate::decision::{DecisionRequest, Selection, Widget, Zone};
use crate::images::{ImageBundle, ImageKey};
use crate::labels::{ACTION_LABEL, action_name};
use crate::record::GameRecord;
use crate::recorder::{Recorder, autosave, autosave_dir, default_file_name};

const CARD_W: f32 = 84.0;
const CARD_RATIO: f32 = 520.0 / 372.0;
const ZOOM_W: f32 = 300.0;

/// State of the "New game" dialog.
struct NewGameDialog {
    setup: GameSetup,
    custom_seed: bool,
    seed_text: String,
}

/// Visual state of a drawn card.
#[derive(Clone, Copy, Default)]
struct CardLook {
    eligible: bool,
    selected: bool,
    red: bool,
    goods: i32,
    width: f32,
}

pub struct RftgApp {
    opts: GuiOptions,
    images: Option<ImageBundle>,
    image_note: String,
    textures: HashMap<(ImageKey, bool), Option<TextureHandle>>,
    pool: AiPool,
    handle: Option<GameHandle>,
    game: Option<Game>,
    log: Vec<(String, String)>,
    request: Option<DecisionRequest>,
    sel: Selection,
    legal: Option<(Selection, bool)>,
    over: bool,
    error: Option<String>,
    dialog: Option<NewGameDialog>,
    last_setup: GameSetup,
    games_started: u32,
    /// Record of the current (or last) live game.
    live_rec: Option<Arc<Mutex<Recorder>>>,
    /// The live game was already autosaved.
    autosaved: bool,
    /// Last export/autosave message.
    notice: Option<String>,
    /// Saved game open in the replay viewer.
    replay: Option<replay_ui::ReplayState>,
    /// Card design index by name (replay viewer).
    design_cache: HashMap<String, Option<usize>>,
    /// Card shown in the coach modal (right-click on a card).
    coach_card: Option<usize>,
    recommendation_rx: Option<Receiver<Result<String, String>>>,
    recommendation: Option<String>,
}

fn time_seed() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(1)
}

impl RftgApp {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: GuiOptions) -> Self {
        let (images, image_note) = match ImageBundle::load(opts.images.as_deref()) {
            Some((b, p)) => (Some(b), format!("Images: {}", p.display())),
            None => (
                None,
                "images.data not found: showing text cards".to_string(),
            ),
        };
        let last_setup = opts.setup.clone().unwrap_or_default();
        let mut app = RftgApp {
            opts,
            images,
            image_note,
            textures: HashMap::new(),
            pool: Arc::new(Mutex::new(Vec::new())),
            handle: None,
            game: None,
            log: Vec::new(),
            request: None,
            sel: Selection::default(),
            legal: None,
            over: false,
            error: None,
            dialog: None,
            last_setup,
            games_started: 0,
            live_rec: None,
            autosaved: false,
            notice: None,
            replay: None,
            design_cache: HashMap::new(),
            coach_card: None,
            recommendation_rx: None,
            recommendation: None,
        };
        // A replay file opens the viewer; a preset setup starts a game right
        // away; otherwise ask.
        if let Some(path) = app.opts.replay.clone() {
            match GameRecord::load(&path) {
                Ok(rec) => app.replay = Some(replay_ui::ReplayState::new(rec, Some(path))),
                Err(e) => app.notice = Some(format!("Could not open: {e:#}")),
            }
            return app;
        }
        match app.opts.setup.clone() {
            Some(setup) => app.start_game(&cc.egui_ctx, setup),
            None => app.open_dialog(),
        }
        app
    }

    fn open_dialog(&mut self) {
        self.dialog = Some(NewGameDialog {
            setup: self.last_setup.clone(),
            custom_seed: false,
            seed_text: String::new(),
        });
    }

    fn start_game(&mut self, ctx: &egui::Context, mut setup: GameSetup) {
        self.autosave_live();
        self.replay = None;
        self.handle = None; // disconnects (and so aborts) any running game
        self.games_started += 1;
        self.last_setup = setup.clone();
        if setup.seed == 0 {
            setup.seed = time_seed().wrapping_add(self.games_started);
        }
        self.game = None;
        self.log.clear();
        self.request = None;
        self.recommendation_rx = None;
        self.recommendation = None;
        self.sel = Selection::default();
        self.legal = None;
        self.over = false;
        self.error = None;
        let ctx2 = ctx.clone();
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx2.request_repaint());
        self.log.push((
            format!("Starting game (seed {}).\n", setup.seed),
            String::new(),
        ));
        match spawn_game(setup, self.opts.net_dirs.clone(), self.pool.clone(), notify) {
            Ok(h) => {
                self.live_rec = Some(h.recorder.clone());
                self.autosaved = false;
                self.handle = Some(h);
            }
            Err(e) => self.error = Some(format!("Could not start game thread: {e}")),
        }
    }

    fn poll(&mut self) {
        let Some(h) = &self.handle else { return };
        let mut disconnected = false;
        let mut finished = false;
        loop {
            match h.rx.try_recv() {
                Ok(ToUi::Snapshot(g)) => self.game = Some(*g),
                Ok(ToUi::Log(m, t)) => self.log.push((m, t)),
                Ok(ToUi::Decision(r)) => {
                    self.game = Some(r.game.clone());
                    self.sel = r.initial.clone();
                    self.legal = None;
                    self.request = Some(*r);
                    self.recommendation_rx = None;
                    self.recommendation = None;
                }
                Ok(ToUi::GameOver(g)) => {
                    self.game = Some(*g);
                    self.over = true;
                    finished = true;
                }
                Ok(ToUi::Error(e)) => self.error = Some(e),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected && !self.over && self.error.is_none() {
            self.error = Some("The game thread stopped unexpectedly.".into());
        }
        if disconnected {
            self.handle = None;
        }
        if finished {
            self.autosave_live();
        }
    }

    /// The live game's record so far, if any decision was made.
    fn live_record(&self) -> Option<GameRecord> {
        let r = self.live_rec.as_ref()?.lock().ok()?;
        (r.decisions() > 0).then(|| r.record())
    }

    fn poll_recommendation(&mut self) {
        let Some(rx) = &self.recommendation_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.recommendation = Some(match result {
                    Ok(text) => format!("AI recommends: {text}"),
                    Err(error) => format!("Could not get recommendation: {error}"),
                });
                self.recommendation_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.recommendation = Some("Could not get recommendation.".into());
                self.recommendation_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    fn request_recommendation(&mut self) {
        let Some(req) = self.request.clone() else {
            return;
        };
        if self.recommendation_rx.is_some() {
            return;
        }
        let dirs = self.opts.net_dirs.clone();
        let (tx, rx) = channel();
        self.recommendation = None;
        self.recommendation_rx = Some(rx);
        let _ = std::thread::Builder::new()
            .name("rftg-coach".into())
            .stack_size(crate::control::AI_STACK)
            .spawn(move || {
                let result = crate::analyze::recommend(&req, &dirs).map_err(|e| format!("{e:#}"));
                let _ = tx.send(result);
            });
    }

    /// Save the live game to the autosave folder (once per game).
    fn autosave_live(&mut self) {
        if self.autosaved {
            return;
        }
        let Some(rec) = self.live_record() else {
            return;
        };
        self.autosaved = true;
        self.notice = Some(match autosave(&rec) {
            Ok(p) => format!("Game saved to {}", p.display()),
            Err(e) => format!("Autosave failed: {e:#}"),
        });
    }

    /// The record that Export writes.
    fn export_record(&self) -> Option<GameRecord> {
        match &self.replay {
            Some(r) => Some(r.rec.clone()),
            None => self.live_record(),
        }
    }

    fn export(&mut self) {
        let Some(rec) = self.export_record() else {
            return;
        };
        let _ = std::fs::create_dir_all(autosave_dir());
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export game log")
            .set_directory(autosave_dir())
            .set_file_name(default_file_name(rec.setup.seed))
            .add_filter("Game log (JSON)", &["json"])
            .save_file()
        else {
            return;
        };
        self.notice = Some(match rec.save(&path) {
            Ok(()) => format!("Exported to {}", path.display()),
            Err(e) => format!("Export failed: {e:#}"),
        });
    }

    fn texture(
        &mut self,
        ctx: &egui::Context,
        key: ImageKey,
        full: bool,
    ) -> Option<egui::TextureId> {
        if let Some(t) = self.textures.get(&(key, full)) {
            return t.as_ref().map(|t| t.id());
        }
        let img = self
            .images
            .as_ref()
            .and_then(|b| b.decode(key, if full { None } else { Some(186) }));
        let tex = img.map(|(w, h, px)| {
            let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
            ctx.load_texture(format!("{key:?}{full}"), ci, TextureOptions::LINEAR)
        });
        let id = tex.as_ref().map(|t| t.id());
        self.textures.insert((key, full), tex);
        id
    }

    fn tex_size(&self, key: ImageKey, full: bool) -> Option<Vec2> {
        let t = self.textures.get(&(key, full))?.as_ref()?;
        let [w, h] = t.size();
        Some(Vec2::new(w as f32, h as f32))
    }

    /// Draw a card; returns the click response.
    fn card(&mut self, ui: &mut Ui, design: usize, look: CardLook) -> egui::Response {
        let w = if look.width > 0.0 { look.width } else { CARD_W };
        let size = Vec2::new(w, w * CARD_RATIO);
        // Every card senses clicks: right-click opens the coach modal. Left
        // clicks only count on eligible cards (see `card_row`).
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if resp.secondary_clicked() {
            self.coach_card = Some(design);
        }
        let ctx = ui.ctx().clone();
        let tex = self.texture(&ctx, ImageKey::Card(design), false);
        let painter = ui.painter_at(rect.expand(4.0));
        let d = &library().designs[design];
        let lift = if look.selected { -6.0 } else { 0.0 };
        let r = rect.translate(Vec2::new(0.0, lift));
        match tex {
            Some(id) => {
                painter.image(
                    id,
                    r,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let fill = if d.type_ == TYPE_WORLD {
                    match d.good_type {
                        GOOD_NOVELTY => Color32::from_rgb(70, 90, 150),
                        GOOD_RARE => Color32::from_rgb(120, 85, 50),
                        GOOD_GENE => Color32::from_rgb(60, 120, 60),
                        GOOD_ALIEN => Color32::from_rgb(150, 140, 40),
                        _ => Color32::from_rgb(70, 70, 80),
                    }
                } else {
                    Color32::from_rgb(90, 60, 110)
                };
                painter.rect_filled(r, CornerRadius::same(5), fill);
                let mut text = format!("{}\n", d.name);
                if d.type_ == TYPE_WORLD {
                    if d.flags & FLAG_MILITARY != 0 {
                        text.push_str(&format!("Military {}\n", d.cost));
                    } else {
                        text.push_str(&format!("Cost {}\n", d.cost));
                    }
                    if d.good_type > 0 {
                        text.push_str(&format!(
                            "{}{}\n",
                            GOOD_PRINTABLE[d.good_type as usize],
                            if d.flags & FLAG_WINDFALL != 0 {
                                " (windfall)"
                            } else {
                                ""
                            }
                        ));
                    }
                } else {
                    text.push_str(&format!("Dev cost {}\n", d.cost));
                }
                text.push_str(&format!("{} VP", d.vp));
                let galley = painter.layout(
                    text,
                    FontId::proportional((w / 8.0).clamp(8.0, 12.0)),
                    Color32::WHITE,
                    r.width() - 6.0,
                );
                painter.galley(r.min + Vec2::new(3.0, 3.0), galley, Color32::WHITE);
            }
        }
        if look.goods > 0 {
            let c = r.center() + Vec2::new(0.0, r.height() * 0.1);
            let gr = Rect::from_center_size(c, Vec2::new(w * 0.45, w * 0.3));
            painter.rect_filled(
                gr,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(20, 20, 20, 220),
            );
            let label = if look.goods > 1 {
                format!("good x{}", look.goods)
            } else {
                "good".into()
            };
            painter.text(
                gr.center(),
                egui::Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.0),
                Color32::YELLOW,
            );
        }
        if look.eligible {
            let color = if look.selected {
                if look.red {
                    Color32::RED
                } else {
                    Color32::from_rgb(40, 220, 40)
                }
            } else {
                Color32::from_rgb(240, 220, 60)
            };
            let width = if look.selected { 4.0 } else { 2.0 };
            painter.rect_stroke(
                r,
                CornerRadius::same(5),
                Stroke::new(width, color),
                StrokeKind::Outside,
            );
        } else if look.selected {
            painter.rect_stroke(
                r,
                CornerRadius::same(5),
                Stroke::new(3.0, Color32::LIGHT_BLUE),
                StrokeKind::Outside,
            );
        }
        let full = self.texture(&ctx, ImageKey::Card(design), true);
        let resp = resp.on_hover_ui(|ui| {
            if let Some(id) = full {
                ui.add(egui::Image::new((
                    id,
                    Vec2::new(ZOOM_W, ZOOM_W * CARD_RATIO),
                )));
            } else {
                card_text(ui, design);
            }
        });
        if look.eligible {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        }
    }

    /// Draw a list of cards in a wrapping row; returns the clicked card.
    fn card_row(&mut self, ui: &mut Ui, cards: &[i32], width: f32) -> Option<i32> {
        let mut clicked = None;
        let game = self.game.clone();
        let Some(g) = game.as_ref() else { return None };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 10.0);
            for &c in cards {
                let card = &g.deck[c as usize];
                let (eligible, red) = match self.request.as_ref().and_then(|r| r.eligible_for(c)) {
                    Some(e) => (true, e.red),
                    None => (false, false),
                };
                let look = CardLook {
                    eligible,
                    selected: self.sel.cards.contains(&c),
                    red,
                    goods: if card.where_ as i32 == WHERE_ACTIVE {
                        card.num_goods as i32
                    } else {
                        0
                    },
                    width,
                };
                if self.card(ui, card.d as usize, look).clicked() && eligible {
                    clicked = Some(c);
                }
            }
        });
        clicked
    }

    fn click_card(&mut self, c: i32) {
        if let Some(r) = &self.request {
            r.click(&mut self.sel, c);
        }
    }

    fn is_legal(&mut self) -> bool {
        let Some(r) = &self.request else { return false };
        if let Some((s, ok)) = &self.legal
            && *s == self.sel
        {
            return *ok;
        }
        let ok = r.is_legal(&self.sel);
        self.legal = Some((self.sel.clone(), ok));
        ok
    }

    fn submit(&mut self) {
        let Some(r) = self.request.take() else { return };
        self.recommendation_rx = None;
        self.recommendation = None;
        let ans = r.answer(&self.sel);
        if let Some(h) = &self.handle
            && h.tx.send(ans).is_err()
        {
            self.error = Some("The game thread is gone.".into());
        }
        self.sel = Selection::default();
        self.legal = None;
    }

    fn human_seat(g: &Game) -> i32 {
        (0..g.num_players)
            .find(|&i| g.p[i as usize].ai == 0)
            .unwrap_or(0)
    }

    fn menu(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("Game", |ui| {
                    if ui.button("New game…").clicked() {
                        self.open_dialog();
                        ui.close();
                    }
                    let can_export = self.export_record().is_some();
                    if ui
                        .add_enabled(can_export, egui::Button::new("Export game log…"))
                        .clicked()
                    {
                        ui.close();
                        self.export();
                    }
                    if ui.button("Open game log…").clicked() {
                        ui.close();
                        self.open_replay();
                    }
                    if self.replay.is_some() && ui.button("Close replay").clicked() {
                        ui.close();
                        self.replay = None;
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ui.close();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.weak(&self.image_note);
                });
            });
        });
    }

    fn dialog(&mut self, ctx: &egui::Context) {
        let Some(dlg) = self.dialog.as_mut() else {
            return;
        };
        let mut start = false;
        let mut cancel = false;
        egui::Window::new("New game")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let s = &mut dlg.setup;
                ui.horizontal(|ui| {
                    ui.label("Player name:");
                    ui.text_edit_singleline(&mut s.name);
                });
                let camp = s.campaign.map(|c| &library().campaigns[c]);
                ui.add_enabled_ui(camp.is_none(), |ui| {
                    ui.columns(2, |cols| {
                        cols[0].strong("Expansion level");
                        let mut exps: Vec<usize> = (0..EXP_INFO.len()).collect();
                        exps.sort_by_key(|&i| EXP_INFO[i].display_order);
                        for i in exps {
                            cols[0].radio_value(&mut s.expansion, i as i32, EXP_INFO[i].name);
                        }
                        cols[1].strong("Number of players");
                        let max = EXP_INFO[s.expansion as usize].max_players;
                        s.players = s.players.clamp(2, max);
                        for n in 2..=max {
                            cols[1].radio_value(&mut s.players, n, format!("{n} players"));
                        }
                    });
                    ui.separator();
                    ui.strong("Game options");
                    let info = &EXP_INFO[s.expansion as usize];
                    if s.players != 2 {
                        s.advanced = false;
                    }
                    ui.add_enabled(
                        s.players == 2,
                        egui::Checkbox::new(&mut s.advanced, "Two-player advanced"),
                    );
                    ui.checkbox(&mut s.promo, "Include promo cards");
                    ui.add_enabled(
                        info.has_goals,
                        egui::Checkbox::new(&mut s.disable_goals, "Disable goals"),
                    );
                    ui.add_enabled(
                        info.has_takeovers,
                        egui::Checkbox::new(&mut s.disable_takeovers, "Disable takeovers"),
                    );
                });
                ui.separator();
                ui.strong("Campaign");
                let label = camp
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "None".into());
                egui::ComboBox::from_id_salt("campaign")
                    .selected_text(label)
                    .width(300.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut s.campaign, None, "None");
                        for (i, c) in library().campaigns.iter().enumerate() {
                            let sep = c.name.starts_with("===") || c.name.starts_with("---");
                            ui.add_enabled_ui(!sep, |ui| {
                                ui.selectable_value(&mut s.campaign, Some(i), &c.name);
                            });
                        }
                    });
                if let Some(c) = s.campaign.map(|c| &library().campaigns[c]) {
                    ui.label(RichText::new(&c.desc).small());
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut dlg.custom_seed, "Custom seed");
                    ui.add_enabled(
                        dlg.custom_seed,
                        egui::TextEdit::singleline(&mut dlg.seed_text).desired_width(100.0),
                    );
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Start game").clicked() {
                        start = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if start {
            let mut setup = dlg.setup.clone();
            setup.seed = if dlg.custom_seed {
                dlg.seed_text.trim().parse().unwrap_or(0)
            } else {
                0
            };
            self.dialog = None;
            let mut remembered = setup.clone();
            remembered.seed = 0;
            self.start_game(ctx, setup);
            self.last_setup = remembered;
        } else if cancel {
            self.dialog = None;
        }
    }

    fn log_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("log")
            .resizable(true)
            .default_width(330.0)
            .show(ctx, |ui| {
                ui.heading("Game log");
                ui.separator();
                ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        for (m, tag) in &self.log {
                            let text = m.trim_end();
                            let rt = RichText::new(text);
                            let rt = match tag.as_str() {
                                FORMAT_EM => rt.strong().color(Color32::LIGHT_BLUE),
                                FORMAT_PHASE => rt.strong(),
                                FORMAT_TAKEOVER => rt.color(Color32::from_rgb(255, 120, 120)),
                                FORMAT_GOAL => rt.color(Color32::from_rgb(230, 200, 90)),
                                FORMAT_PRESTIGE => rt.color(Color32::from_rgb(200, 140, 255)),
                                FORMAT_VERBOSE | FORMAT_DRAW | FORMAT_DISCARD => rt.weak(),
                                _ => rt,
                            };
                            ui.label(rt);
                        }
                    });
            });
    }

    fn decision_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("decision")
            .resizable(true)
            .min_height(220.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                if let Some(e) = &self.error {
                    ui.colored_label(Color32::RED, format!("Error: {e}"));
                }
                if let Some(n) = &self.notice {
                    ui.weak(n);
                }
                let prompt = match (&self.request, &self.game) {
                    (Some(r), _) => r.prompt.clone(),
                    _ if self.over => "Game over".into(),
                    (None, Some(_)) if self.handle.is_some() => "Waiting for opponents…".into(),
                    _ => "Use Game ▸ New game to start.".into(),
                };
                let legal = self.is_legal();
                let mut done = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&prompt).size(18.0).strong());
                    if self.request.is_some() {
                        ui.add_space(12.0);
                        let busy = self.recommendation_rx.is_some();
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(if busy { "Thinking…" } else { "Coach Me" }),
                            )
                            .clicked()
                        {
                            self.request_recommendation();
                        }
                        let b = ui.add_enabled(
                            legal,
                            egui::Button::new(RichText::new("Done").size(16.0)),
                        );
                        if b.clicked() {
                            done = true;
                        }
                        if !legal {
                            ui.weak("(select a legal choice)");
                        }
                    } else if self.handle.is_some() && !self.over {
                        ui.spinner();
                    }
                });
                if let Some(text) = &self.recommendation {
                    ui.label(RichText::new(text).color(Color32::LIGHT_BLUE));
                }
                self.decision_widgets(ui);
                if done {
                    self.submit();
                }
                ui.separator();
                self.hand_area(ui);
            });
        if self.request.is_some()
            && ctx.input(|i| i.key_pressed(egui::Key::Enter))
            && self.is_legal()
        {
            self.submit();
        }
    }

    fn decision_widgets(&mut self, ui: &mut Ui) {
        let Some(r) = self.request.clone() else {
            return;
        };
        match &r.widget {
            Widget::Actions {
                buttons,
                previous,
                prestige_toggle,
                ..
            } => {
                let mut click = None;
                let mut prest = false;
                ui.horizontal_wrapped(|ui| {
                    for &a in buttons {
                        let chosen = self.sel.actions.contains(&a);
                        let fixed = *previous >= 0 && previous & ACT_MASK == a;
                        let mut label = ACTION_LABEL[a as usize].to_string();
                        if self.sel.prestige == a {
                            label = format!("★ {label}");
                        }
                        let img_idx = match a {
                            ACT_DEVELOP2 => ACT_DEVELOP,
                            ACT_SETTLE2 => ACT_SETTLE,
                            x => x,
                        } as usize;
                        let ctx = ui.ctx().clone();
                        let tex = self.texture(&ctx, ImageKey::Action(img_idx), false);
                        ui.vertical(|ui| {
                            let resp = if let Some(id) = tex {
                                let img =
                                    egui::Image::new((id, Vec2::new(70.0, 70.0 * CARD_RATIO)));
                                ui.add_enabled(
                                    !fixed,
                                    egui::Button::image(img).selected(chosen || fixed),
                                )
                            } else {
                                ui.add_enabled(
                                    !fixed,
                                    egui::Button::new(&label).selected(chosen || fixed),
                                )
                            };
                            ui.label(RichText::new(&label).small());
                            if resp.clicked() {
                                click = Some(a);
                            }
                        });
                    }
                    if *prestige_toggle {
                        ui.add_space(10.0);
                        if ui
                            .add(
                                egui::Button::new("Prestige boost")
                                    .selected(self.sel.prestige >= 0),
                            )
                            .on_hover_text("Use your prestige action on one of the chosen actions")
                            .clicked()
                        {
                            prest = true;
                        }
                    }
                });
                if let Some(a) = click {
                    r.click_action(&mut self.sel, a);
                }
                if prest {
                    r.click_prestige(&mut self.sel);
                }
            }
            Widget::Options { labels } => {
                ui.horizontal_wrapped(|ui| {
                    for (i, l) in labels.iter().enumerate() {
                        ui.radio_value(&mut self.sel.option, i, l);
                    }
                });
            }
            Widget::Number => {
                ui.horizontal(|ui| {
                    ui.label("Number (1-7):");
                    ui.add(egui::DragValue::new(&mut self.sel.number).range(1..=7));
                });
            }
            Widget::Cards => {}
        }
        // Cards offered that are not in the hand or tableau, and cards shown.
        let extra: Vec<i32> = r
            .eligible
            .iter()
            .filter(|e| e.extra)
            .map(|e| e.card)
            .collect();
        if !extra.is_empty() || !r.shown.is_empty() {
            ui.horizontal(|ui| {
                ui.label("Choices:");
                let mut all = extra.clone();
                all.extend(r.shown.iter().copied());
                if let Some(c) = self.card_row(ui, &all, CARD_W) {
                    self.click_card(c);
                }
            });
        }
    }

    fn hand_area(&mut self, ui: &mut Ui) {
        let Some(g) = self.game.clone() else { return };
        let me = Self::human_seat(&g);
        let mut hand: Vec<i32> = (0..g.deck_size)
            .filter(|&i| {
                let c = &g.deck[i as usize];
                c.owner as i32 == me && c.where_ as i32 == WHERE_HAND
            })
            .collect();
        hand.sort_by_key(|&i| {
            let d = g.d(i);
            (
                if d.type_ == TYPE_WORLD { 0 } else { 1 },
                d.cost,
                d.name.clone(),
            )
        });
        // Exclude cards already shown in the choices strip.
        if let Some(r) = &self.request {
            hand.retain(|&c| !r.eligible.iter().any(|e| e.card == c && e.extra));
        }
        ui.label(RichText::new(format!("Your hand ({})", hand.len())).strong());
        ScrollArea::vertical().id_salt("hand").show(ui, |ui| {
            if let Some(c) = self.card_row(ui, &hand, CARD_W * 1.15) {
                self.click_card(c);
            }
        });
    }

    fn table_area(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(g) = self.game.clone() else {
                ui.centered_and_justified(|ui| ui.heading("Race for the Galaxy"));
                return;
            };
            self.status_line(ui, &g);
            ui.separator();
            let me = Self::human_seat(&g);
            let mut scored = g.clone();
            for i in 0..g.num_players {
                score_game_player(&mut scored, i);
            }
            ScrollArea::vertical()
                .id_salt("table")
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    // Opponents in seat order after us, then us.
                    let n = g.num_players;
                    for k in 1..=n {
                        let who = (me + k) % n;
                        self.player_area(ui, &g, &scored, who, who == me);
                        ui.separator();
                    }
                });
        });
    }

    fn status_line(&mut self, ui: &mut Ui, g: &Game) {
        let count = |w: i32| {
            (0..g.deck_size)
                .filter(|&i| g.deck[i as usize].where_ as i32 == w)
                .count()
        };
        let phase = match g.cur_action {
            ACT_GAME_START => "Game start".to_string(),
            ACT_ROUND_START => "Choosing actions".to_string(),
            a if (0..=MAX_ACTION).contains(&a) => PLAIN_ACTNAME[a as usize].to_string(),
            _ => String::new(),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Round {}", g.round.max(1))).strong());
            ui.label(format!("Phase: {phase}"));
            ui.label(format!("Deck: {}", count(WHERE_DECK)));
            ui.label(format!("Discard: {}", count(WHERE_DISCARD)));
            ui.label(format!("VP pool: {}", g.vp_pool));
            ui.label(format!(
                "{}{}",
                EXP_INFO[g.expanded as usize].name,
                if g.advanced != 0 { ", advanced" } else { "" }
            ));
            if let Some(c) = g.campaign() {
                ui.label(format!("Campaign: {}", c.name));
            }
        });
        if goals_enabled(&mut g.clone()) != 0 {
            let ctx = ui.ctx().clone();
            ui.horizontal_wrapped(|ui| {
                ui.label("Goals:");
                for i in 0..MAX_GOAL {
                    if g.goal_active[i as usize] == 0 {
                        continue;
                    }
                    let owners: Vec<String> = (0..g.num_players)
                        .filter(|&p| g.p[p as usize].goal_claimed[i as usize] != 0)
                        .map(|p| g.name(p).to_string())
                        .collect();
                    let avail = g.goal_avail[i as usize] != 0;
                    let mut text = GOAL_NAME[i as usize].to_string();
                    if !owners.is_empty() {
                        text.push_str(&format!(" [{}]", owners.join(", ")));
                    } else if !avail {
                        text.push_str(" [gone]");
                    }
                    let rt = if avail {
                        RichText::new(text)
                    } else {
                        RichText::new(text).weak()
                    };
                    let tex = self.texture(&ctx, ImageKey::Goal(i as usize), true);
                    let img = tex.map(|id| {
                        let sz = self
                            .tex_size(ImageKey::Goal(i as usize), true)
                            .unwrap_or(Vec2::new(220.0, 300.0));
                        (id, sz * (220.0 / sz.x.max(1.0)))
                    });
                    ui.label(rt).on_hover_ui(|ui| {
                        ui.horizontal_top(|ui| {
                            if let Some(img) = img {
                                ui.add(egui::Image::new(img));
                            }
                            ui.vertical(|ui| {
                                crate::goals::goal_tooltip(ui, i as usize, Some(g));
                            });
                        });
                    });
                }
            });
        }
    }

    fn player_area(&mut self, ui: &mut Ui, g: &Game, scored: &Game, who: i32, me: bool) {
        let w = who as usize;
        let p = &g.p[w];
        let mut gc = g.clone();
        let hand = count_player_area(&mut gc, who, WHERE_HAND);
        let military = total_military(&mut gc, who);
        let revealed = g.cur_action >= ACT_SEARCH;
        let acts: Vec<String> = p
            .action
            .iter()
            .filter(|&&a| a >= 0)
            .map(|&a| action_name(a))
            .collect();
        ui.horizontal_wrapped(|ui| {
            let name = if me {
                format!("{} (you)", g.name(who))
            } else {
                g.name(who).to_string()
            };
            let mut head = RichText::new(name).size(16.0).strong();
            if p.winner != 0 && self.over {
                head = head.color(Color32::GOLD);
            }
            ui.label(head);
            let vp = if self.over {
                p.end_vp
            } else {
                scored.p[w].end_vp
            };
            ui.label(format!("Score: {vp}"))
                .on_hover_text("Current score: VP chips + tableau + bonuses + goals");
            ui.label(format!("VP chips: {}", p.vp));
            ui.label(format!("Hand: {hand}"));
            ui.label(format!("Military: {military}"));
            if EXP_INFO[g.expanded as usize].has_prestige {
                ui.label(format!(
                    "Prestige: {}{}",
                    p.prestige,
                    if p.prestige_action_used != 0 {
                        " (action used)"
                    } else {
                        ""
                    }
                ));
            }
            if revealed && !acts.is_empty() {
                ui.label(
                    RichText::new(format!("Actions: {}", acts.join(", ")))
                        .color(Color32::LIGHT_GREEN),
                );
            }
            let goals: Vec<usize> = (0..MAX_GOAL as usize)
                .filter(|&i| p.goal_claimed[i] != 0)
                .collect();
            if !goals.is_empty() {
                let gold = Color32::from_rgb(230, 200, 90);
                ui.label(RichText::new("Goals:").color(gold));
                for i in goals {
                    ui.label(RichText::new(GOAL_NAME[i]).color(gold))
                        .on_hover_ui(|ui| crate::goals::goal_tooltip(ui, i, Some(g)));
                }
            }
        });
        let mut table: Vec<i32> = (0..g.deck_size)
            .filter(|&i| {
                let c = &g.deck[i as usize];
                c.owner as i32 == who && c.where_ as i32 == WHERE_ACTIVE
            })
            .collect();
        table.sort_by_key(|&i| g.deck[i as usize].order);
        if table.is_empty() {
            ui.weak("(no cards)");
        } else if let Some(c) = self.card_row(ui, &table, CARD_W) {
            self.click_card(c);
        }
        let _ = Zone::Hand;
    }
}

/// Text description of a card (tooltip fallback when there are no images).
fn card_text(ui: &mut Ui, design: usize) {
    let d = &library().designs[design];
    ui.strong(&d.name);
    let kind = if d.type_ == TYPE_WORLD {
        "World"
    } else {
        "Development"
    };
    ui.label(format!("{kind} — cost {} — {} VP", d.cost, d.vp));
    if d.type_ == TYPE_WORLD {
        if d.flags & FLAG_MILITARY != 0 {
            ui.label("Military world");
        }
        if d.good_type > 0 {
            ui.label(format!(
                "Good: {}{}",
                GOOD_PRINTABLE[d.good_type as usize],
                if d.flags & FLAG_WINDFALL != 0 {
                    " (windfall)"
                } else {
                    ""
                }
            ));
        }
    }
    for b in &d.bonuses {
        ui.label(format!("Bonus: {} ({} VP)", b.name, b.point));
    }
}

impl eframe::App for RftgApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        self.poll_recommendation();
        self.poll_analysis();
        self.menu(ctx);
        if self.replay.is_some() {
            self.replay_ui(ctx);
        } else {
            self.log_panel(ctx);
            self.decision_panel(ctx);
            self.table_area(ctx);
        }
        self.dialog(ctx);
        self.coach_ui(ctx);
        if self.handle.is_some() && self.request.is_none() && !self.over {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.recommendation_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.autosave_live();
    }
}
