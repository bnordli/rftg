//! Replay mode: step through a saved game record and run the AI coach.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, RichText, ScrollArea, Ui};
use rftg_core::library;

use super::{CARD_W, CardLook, RftgApp};
use crate::record::{GameRecord, PlayerView, Step, StepKind};
use crate::recorder::autosave_dir;
use crate::replay::{AnalysisJob, ReplayNav, spawn_analysis};

/// A record open in the viewer.
pub(super) struct ReplayState {
    pub path: Option<PathBuf>,
    pub rec: GameRecord,
    pub nav: ReplayNav,
    pub job: Option<AnalysisJob>,
    pub msg: Option<String>,
}

impl ReplayState {
    pub fn new(rec: GameRecord, path: Option<PathBuf>) -> ReplayState {
        let nav = ReplayNav::new(rec.steps.len());
        ReplayState {
            path,
            rec,
            nav,
            job: None,
            msg: None,
        }
    }

    fn analyzed(&self) -> bool {
        self.rec.analysis.is_some()
    }
}

/// Design index by card name.
pub(super) fn design_of(cache: &mut HashMap<String, Option<usize>>, name: &str) -> Option<usize> {
    *cache
        .entry(name.to_string())
        .or_insert_with(|| library().designs.iter().position(|d| d.name == name))
}

fn pct(x: f64) -> String {
    format!("{:.0}%", x * 100.0)
}

impl RftgApp {
    pub(super) fn open_replay(&mut self) {
        let _ = std::fs::create_dir_all(autosave_dir());
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open game log")
            .set_directory(autosave_dir())
            .add_filter("Game log (JSON)", &["json"])
            .pick_file()
        else {
            return;
        };
        match GameRecord::load(&path) {
            Ok(rec) => {
                self.replay = Some(ReplayState::new(rec, Some(path)));
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("Could not open: {e:#}")),
        }
    }

    /// Pick up a finished analysis.
    pub(super) fn poll_analysis(&mut self) {
        let Some(r) = self.replay.as_mut() else {
            return;
        };
        let Some(job) = r.job.as_mut() else { return };
        if !job.finished() {
            return;
        }
        let res = job.take();
        r.job = None;
        match res {
            Some(Ok(out)) => {
                r.rec = out;
                let info = r.rec.analysis.as_ref();
                let mut msg = info
                    .map(|i| {
                        format!(
                            "Analyzed {} decisions: you matched the AI on {}{}.",
                            i.decisions,
                            i.agreed,
                            if i.partial { " (unfinished game)" } else { "" }
                        )
                    })
                    .unwrap_or_default();
                if let Some(p) = &r.path {
                    match r.rec.save(p) {
                        Ok(()) => msg.push_str(&format!(" Saved to {}.", p.display())),
                        Err(e) => msg.push_str(&format!(" Could not save: {e:#}")),
                    }
                }
                r.msg = Some(msg);
            }
            Some(Err(e)) => r.msg = Some(format!("Analysis failed: {e:#}")),
            None => {}
        }
    }

    fn start_analysis(&mut self, ctx: &egui::Context) {
        let dirs = self.opts.net_dirs.clone();
        let Some(r) = self.replay.as_mut() else {
            return;
        };
        let ctx2 = ctx.clone();
        match spawn_analysis(
            r.rec.clone(),
            dirs,
            std::sync::Arc::new(move || ctx2.request_repaint()),
        ) {
            Ok(j) => {
                r.job = Some(j);
                r.msg = None;
            }
            Err(e) => r.msg = Some(format!("Could not start analysis: {e}")),
        }
    }

    pub(super) fn replay_ui(&mut self, ctx: &egui::Context) {
        self.replay_keys(ctx);
        self.replay_nav(ctx);
        self.replay_log(ctx);
        self.replay_decision(ctx);
        self.replay_table(ctx);
        if self.replay.as_ref().is_some_and(|r| r.job.is_some()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    fn replay_keys(&mut self, ctx: &egui::Context) {
        let Some(r) = self.replay.as_mut() else {
            return;
        };
        if ctx.wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            let big = i.modifiers.shift;
            if i.key_pressed(egui::Key::ArrowRight) {
                r.nav.step(if big { 5 } else { 1 });
            }
            if i.key_pressed(egui::Key::ArrowLeft) {
                r.nav.step(if big { -5 } else { -1 });
            }
            if i.key_pressed(egui::Key::Home) {
                r.nav.start();
            }
            if i.key_pressed(egui::Key::End) {
                r.nav.end();
            }
        });
    }

    fn replay_nav(&mut self, ctx: &egui::Context) {
        let mut analyze = false;
        let mut close = false;
        let notice = self.notice.clone();
        let Some(r) = self.replay.as_mut() else {
            return;
        };
        egui::TopBottomPanel::top("replay_nav").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("⏮ Start").on_hover_text("Home").clicked() {
                    r.nav.start();
                }
                if ui.button("−5").on_hover_text("Shift+←").clicked() {
                    r.nav.step(-5);
                }
                if ui.button("◀ Prev").on_hover_text("←").clicked() {
                    r.nav.step(-1);
                }
                let s = &r.rec.steps[r.nav.idx.min(r.rec.steps.len().saturating_sub(1))];
                ui.label(
                    RichText::new(format!(
                        "Step {} / {} · Round {} · {}",
                        r.nav.idx + 1,
                        r.nav.len,
                        s.round.max(1),
                        s.phase
                    ))
                    .strong(),
                );
                if ui.button("Next ▶").on_hover_text("→").clicked() {
                    r.nav.step(1);
                }
                if ui.button("+5").on_hover_text("Shift+→").clicked() {
                    r.nav.step(5);
                }
                if ui.button("End ⏭").on_hover_text("End").clicked() {
                    r.nav.end();
                }
                ui.separator();
                let analyzed = r.analyzed();
                if ui
                    .add_enabled(analyzed, egui::Button::new("⚑ Next disagreement"))
                    .on_disabled_hover_text("Analyze the game first")
                    .clicked()
                    && !r.nav.next_disagreement(&r.rec)
                {
                    r.msg = Some("No more steps where your choice differed from the AI's.".into());
                }
                ui.separator();
                match &r.job {
                    Some(job) => {
                        let done = job.progress.done.load(Ordering::Relaxed);
                        let total = job.progress.total.load(Ordering::Relaxed).max(1);
                        ui.add(
                            egui::ProgressBar::new(done as f32 / total as f32)
                                .desired_width(160.0)
                                .text(format!("Analyzing {done}/{total}")),
                        );
                        if ui.button("Cancel").clicked() {
                            job.progress.cancel.store(true, Ordering::Relaxed);
                        }
                    }
                    None => {
                        let label = if analyzed {
                            "Re-analyze"
                        } else {
                            "Analyze game"
                        };
                        if ui.button(label).clicked() {
                            analyze = true;
                        }
                    }
                }
                if ui.button("Close replay").clicked() {
                    close = true;
                }
            });
            if let Some(m) = &r.msg {
                ui.weak(m);
            }
            if let Some(n) = &notice {
                ui.weak(n);
            }
            ui.add_space(2.0);
        });
        if analyze {
            self.start_analysis(ctx);
        }
        if close {
            self.replay = None;
        }
    }

    fn current_step(&self) -> Option<Step> {
        let r = self.replay.as_ref()?;
        r.rec.steps.get(r.nav.idx).cloned()
    }

    fn replay_log(&mut self, ctx: &egui::Context) {
        let Some(s) = self.current_step() else { return };
        egui::SidePanel::right("replay_log")
            .resizable(true)
            .default_width(330.0)
            .show(ctx, |ui| {
                ui.heading("Log for this step");
                ui.separator();
                ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        if s.log.is_empty() {
                            ui.weak("(nothing logged)");
                        }
                        for l in &s.log {
                            ui.label(l);
                        }
                    });
            });
    }

    fn replay_decision(&mut self, ctx: &egui::Context) {
        let Some(s) = self.current_step() else { return };
        let analyzed = self.replay.as_ref().is_some_and(|r| r.analyzed());
        egui::TopBottomPanel::bottom("replay_decision")
            .resizable(true)
            .min_height(160.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                let Some(d) = &s.decision else {
                    let t = match s.kind {
                        StepKind::Start => "Game start".to_string(),
                        StepKind::Phase => format!("{} phase begins", s.phase),
                        StepKind::End => "Game over".to_string(),
                        StepKind::Decision => String::new(),
                    };
                    ui.label(RichText::new(t).size(18.0).strong());
                    self.replay_hand(ui, &s.view.you);
                    return;
                };
                ui.label(
                    RichText::new(format!("{} — {}", d.kind, d.prompt))
                        .size(18.0)
                        .strong(),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label("Options:");
                    ui.weak(d.options.join(" · "));
                });
                if !d.shown.is_empty() {
                    ui.label(format!("Shown: {}", d.shown.join(", ")));
                }
                ui.horizontal(|ui| {
                    ui.columns(2, |cols| {
                        let ui = &mut cols[0];
                        ui.label(RichText::new(format!("You chose: {}", d.you_chose)).strong());
                        match (&d.ai_would_choose, d.agree) {
                            (Some(ai), Some(agree)) => {
                                let c = if agree {
                                    Color32::LIGHT_GREEN
                                } else {
                                    Color32::from_rgb(255, 120, 120)
                                };
                                let mark = if agree {
                                    "✔ same as you"
                                } else {
                                    "✘ differs"
                                };
                                ui.label(
                                    RichText::new(format!("AI would choose: {ai}  {mark}"))
                                        .color(c)
                                        .strong(),
                                );
                            }
                            _ if analyzed => {
                                ui.weak("(not analyzed: the game ended here)");
                            }
                            _ => {
                                ui.weak("Not analyzed yet — use “Analyze game” above.");
                            }
                        }
                        if let Some(w) = d.win_prob {
                            ui.label(format!(
                                "Your win chance before this choice (AI estimate): {}",
                                pct(w)
                            ));
                        }
                        let ui = &mut cols[1];
                        if let Some(sc) = &d.option_scores {
                            ui.label(RichText::new("AI rating of each role").strong());
                            egui::Grid::new("role_scores").striped(true).show(ui, |ui| {
                                for o in sc {
                                    let mut t = RichText::new(&o.option);
                                    if o.option == d.you_chose {
                                        t = t.strong().color(Color32::LIGHT_BLUE);
                                    }
                                    if Some(&o.option) == d.ai_would_choose.as_ref() {
                                        t = t.underline();
                                    }
                                    ui.label(t);
                                    ui.label(pct(o.score));
                                    ui.end_row();
                                }
                            });
                            ui.weak("Blue: your pick · underlined: AI's pick");
                        }
                    });
                });
                ui.separator();
                self.replay_hand(ui, &s.view.you);
            });
    }

    fn cards(&mut self, ui: &mut Ui, names: &[String], goods: &[String], width: f32) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::new(6.0, 10.0);
            for n in names {
                match design_of(&mut self.design_cache, n) {
                    Some(d) => {
                        let look = CardLook {
                            goods: goods.contains(n) as i32,
                            width,
                            ..Default::default()
                        };
                        self.card(ui, d, look);
                    }
                    None => {
                        ui.label(n);
                    }
                }
            }
        });
    }

    fn replay_hand(&mut self, ui: &mut Ui, you: &PlayerView) {
        let hand = you.hand.clone().unwrap_or_default();
        ui.label(RichText::new(format!("Your hand ({})", hand.len())).strong());
        ScrollArea::vertical()
            .id_salt("replay_hand")
            .show(ui, |ui| {
                self.cards(ui, &hand, &[], CARD_W * 1.15);
            });
    }

    fn player_header(ui: &mut Ui, p: &PlayerView) {
        ui.horizontal_wrapped(|ui| {
            let name = if p.you {
                format!("{} (you)", p.name)
            } else {
                p.name.clone()
            };
            ui.label(RichText::new(name).size(16.0).strong());
            ui.label(format!("Score: {}", p.score));
            ui.label(format!("VP chips: {}", p.vp_chips));
            ui.label(format!("Hand: {}", p.hand_count));
            ui.label(format!("Military: {}", p.military));
            if let Some(pr) = p.prestige {
                ui.label(format!("Prestige: {pr}"));
            }
            if !p.actions.is_empty() {
                ui.label(
                    RichText::new(format!("Actions: {}", p.actions.join(", ")))
                        .color(Color32::LIGHT_GREEN),
                );
            }
            if !p.goals.is_empty() {
                let gold = Color32::from_rgb(230, 200, 90);
                ui.label(RichText::new("Goals:").color(gold));
                for name in &p.goals {
                    let resp = ui.label(RichText::new(name).color(gold));
                    if let Some(i) = crate::goals::goal_index(name) {
                        resp.on_hover_ui(|ui| crate::goals::goal_tooltip(ui, i, None));
                    }
                }
            }
        });
    }

    fn replay_table(&mut self, ctx: &egui::Context) {
        let Some(s) = self.current_step() else { return };
        egui::CentralPanel::default().show(ctx, |ui| {
            let v = &s.view;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Round {}", s.round.max(1))).strong());
                ui.label(format!("Phase: {}", s.phase));
                ui.label(format!("Deck: {}", v.deck));
                ui.label(format!("Discard: {}", v.discard));
                ui.label(format!("VP pool: {}", v.vp_pool));
            });
            if !v.goals.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Goals:");
                    for g in &v.goals {
                        let mut t = g.name.clone();
                        if !g.claimed_by.is_empty() {
                            t.push_str(&format!(" [{}]", g.claimed_by.join(", ")));
                        } else if !g.available {
                            t.push_str(" [gone]");
                        }
                        let resp = if g.available { ui.label(t) } else { ui.weak(t) };
                        if let Some(i) = crate::goals::goal_index(&g.name) {
                            resp.on_hover_ui(|ui| crate::goals::goal_tooltip(ui, i, None));
                        }
                    }
                });
            }
            ui.separator();
            ScrollArea::vertical()
                .id_salt("replay_table")
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    for p in v.players.iter().chain(std::iter::once(&v.you)) {
                        Self::player_header(ui, p);
                        if p.tableau.is_empty() {
                            ui.weak("(no cards)");
                        } else {
                            self.cards(ui, &p.tableau, &p.goods_on, CARD_W);
                        }
                        ui.separator();
                    }
                });
        });
    }
}
