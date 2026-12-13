//! Retrospective AI analysis ("coach") of a recorded game.
//!
//! The recorded choice logs are replayed through the engine. At each of the
//! human's decisions a dedicated analyst AI answers the same question on a
//! copy of the game (seeing only what the human could) and estimates the
//! human's chance to win. Must run on a thread with [`AI_STACK`] stack.
//!
//! [`AI_STACK`]: crate::control::AI_STACK

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use rftg_ai::Ai;
use rftg_ai::ai::{ai_initialize, clear_eval_cache, eval_game, simulate_game};
use rftg_core::Control;
use rftg_core::consts::*;
use rftg_core::engine::*;
use rftg_core::game::Game;

use crate::decision::DecisionRequest;
use crate::describe::describe_answer;
use crate::labels::action_name;
use crate::record::{AnalysisInfo, BUILD, GameRecord, OptionScore, StepKind};

/// Progress of an analysis, shared with the caller.
#[derive(Debug, Default)]
pub struct Progress {
    /// Decisions analyzed so far.
    pub done: AtomicUsize,
    /// Decisions to analyze.
    pub total: AtomicUsize,
    /// Set to stop the analysis.
    pub cancel: AtomicBool,
}

/// Ask the game's AI to answer a live human decision without changing the
/// game. Runs on the caller's worker thread (the AI needs a large stack).
pub fn recommend(req: &DecisionRequest, net_dirs: &[PathBuf]) -> anyhow::Result<String> {
    let mut analyst = Ai::new(rftg_ai::NetConfig {
        dirs: net_dirs.to_vec(),
        save_dir: None,
    });
    let mut g = req.game.clone();
    analyst.factor = 0.0;
    ai_initialize(&mut analyst, &mut g, req.who, 0.0);
    let before = g.p[req.who as usize].choice_size as usize;
    let mut list = req.list.clone();
    let mut special = req.special.clone();
    let mut nl = req.nl;
    let mut ns = req.ns;
    Control::make_choice(
        &mut analyst,
        &mut g,
        req.who,
        req.type_,
        &mut list,
        nl.as_mut(),
        &mut special,
        ns.as_mut(),
        req.arg1,
        req.arg2,
        req.arg3,
    );
    let (choice, _) = parse_choice(g.logs[req.who as usize].as_slice(), before)
        .ok_or_else(|| anyhow!("AI did not return a recommendation"))?;
    Ok(describe_answer(
        req,
        choice.rv,
        Some(&choice.list),
        Some(&choice.special),
    ))
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// One choice-log record.
#[derive(Clone, Debug, PartialEq)]
struct Choice {
    type_: i32,
    rv: i32,
    list: Vec<i32>,
    special: Vec<i32>,
}

/// Parse the record at `pos` (`[type, rv, nl, list.., ns, special..]`);
/// returns it and the position after it.
fn parse_choice(log: &[i32], pos: usize) -> Option<(Choice, usize)> {
    let get = |i: usize| log.get(i).copied();
    let type_ = get(pos)?;
    let rv = get(pos + 1)?;
    let nl = usize::try_from(get(pos + 2)?).ok()?;
    let list = log.get(pos + 3..pos + 3 + nl)?.to_vec();
    let ns_at = pos + 3 + nl;
    let ns = usize::try_from(get(ns_at)?).ok()?;
    let special = log.get(ns_at + 1..ns_at + 1 + ns)?.to_vec();
    Some((
        Choice {
            type_,
            rv,
            list,
            special,
        },
        ns_at + 1 + ns,
    ))
}

/// Whether two answers are the same choice.
fn same_choice(a: &Choice, b: &Choice) -> bool {
    let norm = |v: &[i32]| {
        let mut v: Vec<i32> = v.iter().copied().filter(|&x| x >= 0).collect();
        v.sort();
        v
    };
    let rv_matters = matches!(
        a.type_,
        CHOICE_PLACE
            | CHOICE_TAKEOVER
            | CHOICE_LUCKY
            | CHOICE_ANTE
            | CHOICE_KEEP
            | CHOICE_SEARCH_TYPE
            | CHOICE_SEARCH_KEEP
            | CHOICE_OORT_KIND
    );
    (!rv_matters || a.rv == b.rv)
        && norm(&a.list) == norm(&b.list)
        && norm(&a.special) == norm(&b.special)
}

/// The analyst's view of one decision.
struct Opinion {
    text: String,
    choice: Choice,
    win_prob: f64,
    role_scores: Option<Vec<OptionScore>>,
}

struct Feeder<'a> {
    analyst: Ai,
    human_log: &'a [i32],
    pos: usize,
    /// Non-automatic human decisions seen.
    k: usize,
    opinions: Vec<(Opinion, bool)>,
    progress: &'a Progress,
    partial: bool,
    error: Option<anyhow::Error>,
    recorded_build: &'a str,
}

impl Feeder<'_> {
    fn stop(&mut self, g: &mut Game, e: Option<anyhow::Error>) {
        if self.error.is_none() {
            self.error = e;
        }
        g.game_over = 1;
    }

    #[allow(clippy::too_many_arguments)]
    fn opinion(
        &mut self,
        g: &Game,
        req: &DecisionRequest,
        who: i32,
        type_: i32,
        list: &[i32],
        nl: Option<i32>,
        special: &[i32],
        ns: Option<i32>,
        args: [i32; 3],
    ) -> Opinion {
        let mut c = g.clone();
        let mut l = list.to_vec();
        let mut s = special.to_vec();
        let (mut nl, mut ns) = (nl, ns);
        let before = c.p[who as usize].choice_size as usize;
        self.analyst.capture_role_scores = type_ == CHOICE_ACTION;
        self.analyst.role_scores.clear();
        Control::make_choice(
            &mut self.analyst,
            &mut c,
            who,
            type_,
            &mut l,
            nl.as_mut(),
            &mut s,
            ns.as_mut(),
            args[0],
            args[1],
            args[2],
        );
        self.analyst.capture_role_scores = false;
        let (choice, _) =
            parse_choice(c.logs[who as usize].as_slice(), before).expect("the AI logs its answer");
        let text = describe_answer(req, choice.rv, Some(&choice.list), Some(&choice.special));
        let role_scores = (type_ == CHOICE_ACTION).then(|| {
            let mut v: Vec<OptionScore> = self
                .analyst
                .role_scores
                .iter()
                .map(|r| OptionScore {
                    option: r
                        .actions
                        .iter()
                        .filter(|&&a| a >= 0)
                        .map(|&a| action_name(a))
                        .collect::<Vec<_>>()
                        .join(" + "),
                    // The AI's rating is win probability + 0.1 + tie-breakers.
                    score: round3((r.score - 0.1).clamp(0.0, 1.0)),
                })
                .collect();
            v.sort_by(|a, b| b.score.total_cmp(&a.score));
            v
        });
        clear_eval_cache(&mut self.analyst);
        let mut sim = simulate_game(g, who);
        eval_game(&mut self.analyst, &mut sim, who);
        let win_prob = round3(self.analyst.eval.win_prob[0].clamp(0.0, 1.0));
        Opinion {
            text,
            choice,
            win_prob,
            role_scores,
        }
    }
}

impl Control for Feeder<'_> {
    fn make_choice(
        &mut self,
        g: &mut Game,
        who: i32,
        type_: i32,
        list: &mut [i32],
        nl: Option<&mut i32>,
        special: &mut [i32],
        ns: Option<&mut i32>,
        arg1: i32,
        arg2: i32,
        arg3: i32,
    ) {
        if self.error.is_some() {
            g.game_over = 1;
            return;
        }
        if self.progress.cancel.load(Ordering::Relaxed) {
            self.stop(g, Some(anyhow!("cancelled")));
            return;
        }
        // An AI ran out of recorded choices: the game was not finished.
        if g.p[who as usize].ai != 0 {
            self.partial = true;
            self.stop(g, None);
            return;
        }
        let Some((rec, next)) = parse_choice(self.human_log, self.pos) else {
            self.partial = true;
            self.stop(g, None);
            return;
        };
        if rec.type_ != type_ {
            let e = anyhow!(
                "replay diverged at your decision {} (recorded with build {}, this is {})",
                self.k + 1,
                self.recorded_build,
                BUILD
            );
            self.stop(g, Some(e));
            return;
        }
        let (nl, ns) = (nl.as_deref().copied(), ns.as_deref().copied());
        let req = DecisionRequest::new(
            g.clone(),
            who,
            type_,
            list,
            nl,
            special,
            ns,
            arg1,
            arg2,
            arg3,
        );
        if req.auto.is_none() {
            let op = self.opinion(
                g,
                &req,
                who,
                type_,
                list,
                nl,
                special,
                ns,
                [arg1, arg2, arg3],
            );
            let agree = same_choice(&rec, &op.choice);
            self.opinions.push((op, agree));
            self.k += 1;
            self.progress.done.store(self.k, Ordering::Relaxed);
        }
        g.log_choice(who, rec.type_, rec.rv, Some(&rec.list), Some(&rec.special));
        self.pos = next;
    }
}

/// Analyze a recorded game; returns a copy with the AI's opinion filled in.
pub fn analyze(
    rec: &GameRecord,
    net_dirs: &[PathBuf],
    progress: &Progress,
) -> anyhow::Result<GameRecord> {
    let steps: Vec<usize> = rec
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == StepKind::Decision && s.decision.is_some())
        .map(|(i, _)| i)
        .collect();
    progress.total.store(steps.len(), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    let replay = &rec.replay;
    if replay.logs.len() != replay.setup.players as usize {
        bail!("the record's replay data is incomplete");
    }

    let mut g = replay.setup.make_game();
    for (j, l) in replay.logs.iter().enumerate().skip(1) {
        g.set_log(j, l);
    }
    let mut analyst = Ai::new(rftg_ai::NetConfig {
        dirs: net_dirs.to_vec(),
        save_dir: None,
    });
    analyst.factor = 0.0;
    ai_initialize(&mut analyst, &mut g, 0, 0.0);
    let mut f = Feeder {
        analyst,
        human_log: &replay.logs[0],
        pos: 0,
        k: 0,
        opinions: Vec::new(),
        progress,
        partial: false,
        error: None,
        recorded_build: &replay.build,
    };
    begin_game(&mut g, &mut f);
    if g.game_over == 0 {
        while game_round(&mut g, &mut f) != 0 {}
    }
    if let Some(e) = f.error {
        return Err(e);
    }
    let mut partial = f.partial || rec.result.is_none();
    if !partial {
        score_game(&mut g, &mut f);
        declare_winner(&mut g, &mut f);
        let res = rec.result.as_ref().expect("checked");
        for i in 0..g.num_players {
            let want = res.scores.iter().find(|(n, _)| n == g.name(i)).map(|s| s.1);
            if want != Some(g.p[i as usize].end_vp) {
                bail!(
                    "replay diverged: final score of {} differs (recorded with build {}, this is {})",
                    g.name(i),
                    replay.build,
                    BUILD
                );
            }
        }
    }
    if f.opinions.len() < steps.len() {
        partial = true;
    }
    if f.opinions.len() > steps.len() {
        bail!("replay diverged: more decisions than recorded");
    }

    let mut out = rec.clone();
    let mut agreed = 0;
    for (&si, (op, agree)) in steps.iter().zip(f.opinions) {
        let d = out.steps[si].decision.as_mut().expect("decision step");
        d.ai_would_choose = Some(op.text);
        d.agree = Some(agree);
        d.win_prob = Some(op.win_prob);
        d.option_scores = op.role_scores;
        agreed += agree as usize;
    }
    let analyzed = steps.len().min(f.k);
    out.analysis = Some(AnalysisInfo {
        done: true,
        partial,
        decisions: analyzed,
        agreed,
        at_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        nets: net_dirs.iter().map(|d| d.display().to_string()).collect(),
        build: BUILD.to_string(),
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_compare_choices() {
        let log = [CHOICE_ACTION, 0, 2, 3, 5, 0, CHOICE_DISCARD, 0, 1, 42, 0];
        let (a, next) = parse_choice(&log, 0).unwrap();
        assert_eq!(a.list, vec![3, 5]);
        assert_eq!(next, 6);
        let (b, end) = parse_choice(&log, next).unwrap();
        assert_eq!(b.list, vec![42]);
        assert_eq!(end, log.len());
        assert!(parse_choice(&log, end).is_none());
        let swapped = Choice {
            list: vec![5, 3],
            rv: 7,
            ..a.clone()
        };
        assert!(same_choice(&a, &swapped));
        assert!(!same_choice(
            &a,
            &Choice {
                list: vec![3],
                ..a.clone()
            }
        ));
    }
}
