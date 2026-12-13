//! Plain-language goal descriptions and the hover tooltip that shows them.
//!
//! The wording follows the engine's checks in `rftg_core::engine::goals`
//! (`check_goal_player`, `goal_minimum`) and the goal scoring in
//! `score_game_player`.

use eframe::egui::{Color32, RichText, Ui};
use rftg_core::cards::GOAL_NAME;
use rftg_core::consts::*;
use rftg_core::engine::{check_goal_player, goal_minimum};
use rftg_core::game::Game;

/// What each goal asks for, indexed like `GOAL_NAME`.
pub const GOAL_DESC: [&str; MAX_GOAL as usize] = [
    // GOAL_FIRST_5_VP
    "First to have 5 or more VP chips.",
    // GOAL_FIRST_4_TYPES
    "First to have worlds of all four good kinds in your tableau: \
     Novelty (blue), Rare (brown), Genes (green) and Alien (yellow). \
     Windfall worlds count; Oort Cloud's 'any' kind counts as one kind.",
    // GOAL_FIRST_3_ALIEN
    "First to have 3 Alien cards (worlds or developments with the Alien keyword) \
     in your tableau.",
    // GOAL_FIRST_DISCARD
    "First to discard cards at the end of a round because you have more than 10 \
     cards in hand.",
    // GOAL_FIRST_PHASE_POWER
    "First to have a power for every phase: Explore (I), Develop (II), Settle (III), \
     Consume (IV), Produce (V), plus a Trade power. Your start world's powers count.",
    // GOAL_FIRST_SIX_DEVEL
    "First to place a 6-cost development (the ones worth '?' VP at game end).",
    // GOAL_FIRST_3_UPLIFT
    "First to have 3 Uplift cards in your tableau.",
    // GOAL_FIRST_4_GOODS
    "First to have 4 goods on your worlds at the same time.",
    // GOAL_FIRST_8_ACTIVE
    "First to have 8 cards (worlds and developments) in your tableau.",
    // GOAL_FIRST_NEG_MILITARY
    "First to have at least 2 worlds and either negative total Military, \
     or at least 2 military worlds plus a takeover power.",
    // GOAL_FIRST_2_PRESTIGE
    "First to have at least 2 prestige and at least 3 VP chips at the same time.",
    // GOAL_FIRST_4_MILITARY
    "First to have 3 Imperium cards or 4 military (red-bordered) worlds in your \
     tableau.",
    // GOAL_MOST_MILITARY
    "Most total Military, at least 6.",
    // GOAL_MOST_BLUE_BROWN
    "Most Novelty (blue) and Rare (brown) worlds combined, at least 3. \
     Windfall worlds count.",
    // GOAL_MOST_DEVEL
    "Most developments in your tableau, at least 4.",
    // GOAL_MOST_PRODUCTION
    "Most production worlds (worlds that make a good each Produce phase; \
     windfall worlds don't count), at least 4.",
    // GOAL_MOST_EXPLORE
    "Most cards with an Explore (I) power, at least 3.",
    // GOAL_MOST_REBEL
    "Most Rebel military worlds, at least 3.",
    // GOAL_MOST_PRESTIGE
    "Most prestige, at least 3.",
    // GOAL_MOST_CONSUME
    "Most cards with a Consume (IV) power, at least 3. Trade-only powers \
     don't count.",
];

/// Whether a goal is a "first to" goal (as opposed to a "most" goal).
pub fn is_first_goal(i: usize) -> bool {
    i <= GOAL_FIRST_4_MILITARY as usize
}

/// How a goal scores and can be won or lost, by goal kind.
fn goal_rules(i: usize) -> &'static str {
    if is_first_goal(i) {
        "'First' goal: worth 3 VP. The first player to meet it keeps it for the \
         rest of the game. If several players meet it in the same phase, they all \
         get 3 VP."
    } else {
        "'Most' goal: worth 5 VP. It goes to the player strictly ahead of everyone \
         else and moves if someone passes them; a player who only ties the holder \
         doesn't take it. At game end, players tied with the holder (and meeting \
         the minimum) score 3 VP."
    }
}

/// Index of the goal with this name, if any.
pub fn goal_index(name: &str) -> Option<usize> {
    GOAL_NAME.iter().position(|n| *n == name)
}

/// Render the tooltip for goal `i`: name, description, scoring rules and,
/// when the live game is known, each player's progress.
pub fn goal_tooltip(ui: &mut Ui, i: usize, g: Option<&Game>) {
    ui.set_max_width(320.0);
    ui.label(
        RichText::new(GOAL_NAME[i])
            .strong()
            .color(Color32::from_rgb(230, 200, 90)),
    );
    ui.label(GOAL_DESC[i]);
    ui.add_space(4.0);
    ui.label(RichText::new(goal_rules(i)).weak());
    let Some(g) = g else { return };
    ui.add_space(4.0);
    ui.label(RichText::new("Progress").strong());
    let min = goal_minimum(i as i32);
    for p in 0..g.num_players {
        let n = check_goal_player(&mut g.clone(), i as i32, p);
        let status = if min <= 1 {
            if n >= 1 { "met" } else { "not yet" }.to_string()
        } else {
            format!("{n} / {min}")
        };
        let mut line = format!("{}: {status}", g.name(p));
        if g.p[p as usize].goal_claimed[i] != 0 {
            line.push_str(" (has it)");
        }
        ui.label(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_goal_has_a_description() {
        for (i, d) in GOAL_DESC.iter().enumerate() {
            assert!(!d.trim().is_empty(), "{} has no description", GOAL_NAME[i]);
        }
    }

    #[test]
    fn minimums_in_descriptions_match_engine() {
        for i in 0..MAX_GOAL as usize {
            let min = goal_minimum(i as i32);
            if !is_first_goal(i) {
                assert!(
                    GOAL_DESC[i].contains(&format!("at least {min}")),
                    "{}: description should mention minimum {min}",
                    GOAL_NAME[i]
                );
            }
        }
    }

    #[test]
    fn goal_index_round_trips() {
        for (i, n) in GOAL_NAME.iter().enumerate() {
            assert_eq!(goal_index(n), Some(i));
        }
        assert_eq!(goal_index("Not a goal"), None);
    }
}
