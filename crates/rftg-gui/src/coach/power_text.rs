//! Plain-English text for card powers, generated from the engine's power codes
//! (`cards.txt` `P:` and `V:` lines), so it always matches what the engine does.

use rftg_core::cards::{Design, Power, VpBonus};
use rftg_core::consts::*;

/// One line of a card's rules text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerLine {
    /// Phase (`PHASE_EXPLORE`..`PHASE_PRODUCE`), or `-1` for end-game VP.
    pub phase: i32,
    pub text: String,
    /// The line only matters when takeovers are enabled.
    pub takeover: bool,
}

/// Rules text of a whole card: powers in phase order, then VP bonuses.
///
/// Unknown code combinations fall back to the raw code names (the coverage test
/// makes sure no card in `cards.txt` needs that).
pub fn card_lines(d: &Design) -> Vec<PowerLine> {
    let mut out: Vec<PowerLine> = d
        .powers
        .iter()
        .map(|p| PowerLine {
            phase: p.phase,
            text: describe_power(p).unwrap_or_else(|raw| raw),
            takeover: is_takeover_power(p),
        })
        .collect();
    out.sort_by_key(|l| l.phase);
    if d.bonuses.len() > 1 {
        out.push(PowerLine {
            phase: -1,
            text:
                "Each card in your tableau scores once, for the first line below that it matches."
                    .into(),
            takeover: false,
        });
    }
    for b in &d.bonuses {
        out.push(PowerLine {
            phase: -1,
            text: describe_bonus(b).unwrap_or_else(|raw| raw),
            takeover: false,
        });
    }
    out
}

/// Short phase heading.
pub fn phase_name(phase: i32) -> &'static str {
    match phase {
        PHASE_EXPLORE => "Explore",
        PHASE_DEVELOP => "Develop",
        PHASE_SETTLE => "Settle",
        PHASE_CONSUME => "Consume",
        PHASE_PRODUCE => "Produce",
        -1 => "End of game",
        _ => "Other",
    }
}

/// One-line summary: kind, cost, VP, good, flags.
pub fn header(d: &Design) -> String {
    let mut parts = Vec::new();
    if d.type_ == TYPE_WORLD {
        let mut w = String::new();
        if d.flags & FLAG_START != 0 {
            w.push_str("Start world");
        } else if d.flags & FLAG_MILITARY != 0 {
            w.push_str("Military world");
        } else {
            w.push_str("World");
        }
        parts.push(w);
        if d.flags & FLAG_MILITARY != 0 {
            parts.push(format!("defense {}", d.cost));
        } else {
            parts.push(format!("cost {}", d.cost));
        }
    } else {
        parts.push("Development".into());
        parts.push(format!("cost {}", d.cost));
    }
    parts.push(format!("{} VP", d.vp));
    if d.type_ == TYPE_WORLD && d.good_type > 0 {
        let kind = good_name(d.good_type);
        if d.flags & FLAG_WINDFALL != 0 {
            parts.push(format!("{kind} windfall"));
        } else {
            parts.push(format!("produces {kind}"));
        }
    }
    let tags: Vec<&str> = [
        (FLAG_REBEL, "Rebel"),
        (FLAG_IMPERIUM, "Imperium"),
        (FLAG_ALIEN, "Alien"),
        (FLAG_UPLIFT, "Uplift"),
        (FLAG_CHROMO, "chromosome"),
        (FLAG_TERRAFORMING, "Terraforming"),
        (FLAG_XENO, "Xeno"),
        (FLAG_ANTI_XENO, "Anti-Xeno"),
        (FLAG_PRESTIGE, "Prestige"),
    ]
    .iter()
    .filter(|(f, _)| d.flags & f != 0)
    .map(|&(_, n)| n)
    .collect();
    if !tags.is_empty() {
        parts.push(tags.join(", "));
    }
    parts.join(" · ")
}

/// Rules notes that come from flags rather than powers (start worlds etc.).
pub fn flag_notes(d: &Design) -> Vec<String> {
    let mut v = Vec::new();
    if d.flags & FLAG_START_RED != 0 {
        v.push("Red start world (dealt to one of the players at setup).".into());
    }
    if d.flags & FLAG_START_BLUE != 0 {
        v.push("Blue start world (dealt to one of the players at setup).".into());
    }
    if d.flags & FLAG_STARTHAND_3 != 0 {
        v.push(
            "Start with 3 fewer cards to choose from… see setup: your starting hand is 3 cards."
                .into(),
        );
    }
    if d.flags & FLAG_START_SAVE != 0 {
        v.push("At setup, save one card under this world; take it later.".into());
    }
    if d.flags & FLAG_DISCARD_TO_12 != 0 {
        v.push("Hand limit at end of round is 12 instead of 10.".into());
    }
    if d.flags & FLAG_GAME_END_14 != 0 {
        v.push("Game ends when a player has 14 cards in their tableau (not 12).".into());
    }
    if d.flags & FLAG_TAKE_DISCARDS != 0 {
        v.push("Take the cards other players discard at the end of a round.".into());
    }
    if d.flags & FLAG_SELECT_LAST != 0 {
        v.push("Choose your action after seeing the others' choices.".into());
    }
    if d.flags & FLAG_EXTRA_SURVEY != 0 {
        v.push("Extra survey (Alien Artifacts orb game).".into());
    }
    if d.flags & FLAG_NO_PRODUCE != 0 {
        v.push("Does not produce in the Produce phase.".into());
    }
    if d.flags & FLAG_DISCARD_PRODUCE != 0 {
        v.push("Goods here are produced by discarding a card.".into());
    }
    v
}

/// Whether a power only does anything with takeovers enabled.
pub fn is_takeover_power(p: &Power) -> bool {
    p.phase == PHASE_SETTLE
        && p.code & (P3_TAKEOVER_MASK | P3_DESTROY | P3_TAKEOVER_DEFENSE | P3_PREVENT_TAKEOVER) != 0
}

fn good_name(g: i32) -> &'static str {
    match g {
        GOOD_ANY => "any",
        GOOD_NOVELTY => "Novelty",
        GOOD_RARE => "Rare",
        GOOD_GENE => "Genes",
        GOOD_ALIEN => "Alien",
        _ => "?",
    }
}

fn article(word: &str) -> &'static str {
    if word.starts_with(['A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    }
}

fn cards(n: i32) -> String {
    if n == 1 {
        "1 card".into()
    } else {
        format!("{n} cards")
    }
}

fn signed(n: i32) -> String {
    if n >= 0 {
        format!("+{n}")
    } else {
        format!("−{}", -n)
    }
}

fn times_suffix(times: i32) -> String {
    if times > 1 {
        format!(" (up to {times} times)")
    } else {
        String::new()
    }
}

/// Removes `bits` from `code`, returning whether all of them were set.
fn take(code: &mut u64, bits: u64) -> bool {
    if *code & bits == bits {
        *code &= !bits;
        true
    } else {
        false
    }
}

/// Text for one power. `Err` carries a raw fallback when a code is unknown.
pub fn describe_power(p: &Power) -> Result<String, String> {
    let mut code = p.code;
    let text = match p.phase {
        PHASE_EXPLORE => explore(&mut code, p),
        PHASE_DEVELOP => develop(&mut code, p),
        PHASE_SETTLE => settle(&mut code, p),
        PHASE_CONSUME => consume(&mut code, p),
        PHASE_PRODUCE => produce(&mut code, p),
        _ => None,
    };
    match text {
        Some(t) if code == 0 => Ok(t),
        _ => Err(raw_power(p)),
    }
}

fn raw_power(p: &Power) -> String {
    let names = rftg_core::cards::POWER_NAME
        .get(p.phase as usize)
        .copied()
        .unwrap_or(&[]);
    let codes: Vec<&str> = (0..64)
        .filter(|b| p.code & (1u64 << b) != 0)
        .map(|b| names.get(b).copied().unwrap_or("?"))
        .collect();
    format!(
        "[{}] {} (value {}, times {})",
        phase_name(p.phase),
        codes.join(" | "),
        p.value,
        p.times
    )
}

fn explore(code: &mut u64, p: &Power) -> Option<String> {
    let v = p.value;
    if take(code, P1_DRAW | P1_PER_REBEL_MILITARY) {
        return Some(format!(
            "Draw {} more per Rebel military world you have.",
            cards(v)
        ));
    }
    if take(code, P1_DRAW) {
        return Some(format!("Draw {} more when exploring.", cards(v)));
    }
    if take(code, P1_KEEP) {
        return Some(format!("Keep {} more when exploring.", cards(v)));
    }
    if take(code, P1_DISCARD_ANY) {
        return Some(
            "Add the explored cards to your hand first, then discard from your whole hand.".into(),
        );
    }
    if take(code, P1_DISCARD_PRESTIGE) {
        return Some(format!(
            "You may discard a card from hand to gain {v} prestige."
        ));
    }
    if take(code, P1_ORB_MOVEMENT) {
        return Some(format!("Orb game: +{v} movement."));
    }
    None
}

fn develop(code: &mut u64, p: &Power) -> Option<String> {
    let v = p.value;
    Some(if take(code, P2_REDUCE) {
        format!("Developments cost {v} less.")
    } else if take(code, P2_DRAW) {
        format!("Draw {} at the start of the phase.", cards(v))
    } else if take(code, P2_DRAW_AFTER) {
        format!("Draw {} after placing a development.", cards(v))
    } else if take(code, P2_EXPLORE) {
        format!("Draw {}, then discard 1.", cards(v))
    } else if take(code, P2_DISCARD_REDUCE) {
        format!(
            "You may discard this card from your tableau to reduce a development's cost by {v}."
        )
    } else if take(code, P2_SAVE_COST) {
        "Save one card you pay with under this card.".into()
    } else if take(code, P2_PRESTIGE_REBEL) {
        format!("Gain {v} prestige after placing a Rebel development.")
    } else if take(code, P2_PRESTIGE_SIX) {
        format!("Gain {v} prestige after placing a 6-cost development.")
    } else if take(code, P2_PRESTIGE) {
        format!("Gain {v} prestige after placing a development.")
    } else if take(code, P2_CONSUME_RARE) {
        format!("You may consume a Rare good to reduce a development's cost by {v}.")
    } else {
        return None;
    })
}

/// "Novelty", "Rare", ... worlds a settle power is limited to.
fn settle_kind(code: &mut u64) -> Option<&'static str> {
    for (bit, name) in [
        (P3_NOVELTY, "Novelty"),
        (P3_RARE, "Rare"),
        (P3_GENE, "Genes"),
        (P3_ALIEN, "Alien"),
    ] {
        if take(code, bit) {
            return Some(name);
        }
    }
    None
}

/// What a settle power consumes or discards to work, if anything.
fn settle_cost(code: &mut u64) -> Option<&'static str> {
    for (bit, name) in [
        (P3_CONSUME_ANY, "Consume any good"),
        (P3_CONSUME_NOVELTY, "Consume a Novelty good"),
        (P3_CONSUME_RARE, "Consume a Rare good"),
        (P3_CONSUME_GENE, "Consume a Genes good"),
        (P3_CONSUME_ALIEN, "Consume an Alien good"),
        (P3_CONSUME_PRESTIGE, "Spend 1 prestige"),
        (P3_DISCARD_HAND, "Discard a card from hand"),
        (P3_DISCARD, "Discard this card from your tableau"),
    ] {
        if take(code, bit) {
            return Some(name);
        }
    }
    None
}

fn settle(code: &mut u64, p: &Power) -> Option<String> {
    let v = p.value;

    if take(code, P3_XENO_DEFENSE) {
        let what = format!("{} defense against Xeno invasions", signed(v));
        return Some(match settle_cost(code) {
            Some(c) => format!("{c}: {what} this round{}.", times_suffix(p.times)),
            None => format!("{what}."),
        });
    }

    if take(code, P3_EXTRA_MILITARY) {
        let cost = settle_cost(code);
        let mut what = format!("{} Military", signed(v));
        if take(code, P3_PER_PEACEFUL) {
            what = "+1 Military per non-military world you have".into();
        } else if take(code, P3_PER_MILITARY) {
            what = format!("{} Military per military world you have", signed(v));
        } else if take(code, P3_PER_CHROMO) {
            what = format!(
                "{} Military per Uplift (chromosome) world you have",
                signed(v)
            );
        } else if take(code, P3_PER_IMPERIUM) {
            what = format!("{} Military per Imperium card you have", signed(v));
        } else if take(code, P3_PER_REBEL_MILITARY) {
            what = format!("{} Military per Rebel military world you have", signed(v));
        }
        let mut target = String::new();
        if let Some(kind) = settle_kind(code) {
            target = format!(" for {kind} worlds");
        } else if take(code, P3_AGAINST_REBEL) {
            target = " against Rebel military worlds".into();
        } else if take(code, P3_XENO) {
            target = " against Xeno worlds".into();
        }
        if take(code, P3_IF_IMPERIUM) {
            return Some(format!("{what} if you have an Imperium card."));
        }
        return Some(match cost {
            Some(c) => format!("{c}: {what}{target} this phase."),
            None => format!("{what}{target}."),
        });
    }

    if take(code, P3_REDUCE) {
        if let Some(c) = settle_cost(code) {
            return Some(format!("{c}: non-military worlds cost {v} less."));
        }
        return Some(match settle_kind(code) {
            Some(kind) => format!("Non-military {kind} worlds cost {v} less."),
            None => format!("Non-military worlds cost {v} less."),
        });
    }
    if take(code, P3_DISCARD | P3_REDUCE_ZERO) {
        return Some(
            "Discard this card from your tableau to place a non-military, non-Alien world for free."
                .into(),
        );
    }
    if take(code, P3_DISCARD | P3_PLACE_ZERO) {
        return Some(
            "Discard this card from your tableau to place an extra non-military world (from hand) for free."
                .into(),
        );
    }
    if take(code, P3_DISCARD | P3_PLACE_MILITARY) {
        return Some(
            "Discard this card from your tableau to place a second world, a military one, this phase."
                .into(),
        );
    }
    if take(code, P3_CONQUER_SETTLE) {
        let discard = take(code, P3_DISCARD);
        let mut s = format!(
            "{}conquer a non-military world with Military instead of paying ({} Military).",
            if discard {
                "Discard this card from your tableau to "
            } else {
                "You may "
            },
            signed(v)
        );
        if take(code, P3_NO_TAKEOVER) {
            s.push_str(" The world can't be taken over.");
        }
        if take(code, P3_PRESTIGE) {
            s.push_str(" Gain 1 prestige.");
        }
        if !discard {
            s = s[..1].to_uppercase() + &s[1..];
        }
        return Some(s);
    }
    if take(code, P3_MILITARY_HAND) {
        return Some(if v == 1 {
            "Discard a card from hand for +1 Military this phase.".into()
        } else {
            format!("Discard up to {v} cards from hand for +1 Military each this phase.")
        });
    }
    if take(code, P3_PAY_MILITARY) {
        let target = if take(code, P3_ALIEN) {
            "an Alien military world"
        } else if take(code, P3_AGAINST_REBEL) {
            "a Rebel military world"
        } else if take(code, P3_AGAINST_CHROMO) {
            "an Uplift (chromosome) military world"
        } else {
            "a non-Alien military world"
        };
        return Some(if v != 0 {
            format!("You may pay for {target} instead of conquering it, cost reduced by {v}.")
        } else {
            format!("You may pay for {target} instead of conquering it (full cost).")
        });
    }
    if take(code, P3_PAY_DISCOUNT) {
        return Some(format!("Paying for military worlds costs {v} less."));
    }
    if take(code, P3_PAY_PRESTIGE) {
        return Some(format!(
            "Gain {v} prestige when you pay for a military world."
        ));
    }

    // Takeovers.
    if *code & (P3_TAKEOVER_MASK | P3_DESTROY) != 0 {
        let discard = take(code, P3_DISCARD);
        let destroy = take(code, P3_DESTROY);
        let what = if take(code, P3_TAKEOVER_REBEL) {
            "a Rebel military world".to_string()
        } else if take(code, P3_TAKEOVER_IMPERIUM) {
            "a military world in a tableau with an Imperium card (+2 Military per Rebel military world you have)".to_string()
        } else if take(code, P3_TAKEOVER_MILITARY) {
            "any military world".to_string()
        } else if take(code, P3_TAKEOVER_PRESTIGE) {
            "a military world by spending 1 prestige".to_string()
        } else {
            return None;
        };
        let verb = if destroy { "Destroy" } else { "Take over" };
        let mut s = format!("{verb} {what}.");
        if v != 0 && !s.contains("Military") {
            s = format!("{verb} {what} ({} Military).", signed(v));
        }
        if discard {
            s = format!(
                "Discard this card from your tableau to {}",
                s[..1].to_lowercase() + &s[1..]
            );
        }
        return Some(s);
    }
    if take(code, P3_TAKEOVER_DEFENSE) {
        return Some("+Military defending against takeovers (per Rebel/Imperium card).".into());
    }
    if take(code, P3_PREVENT_TAKEOVER) {
        return Some("Discard this card to block one takeover attempt.".into());
    }

    Some(if take(code, P3_DRAW_AFTER) {
        format!("Draw {} after placing a world.", cards(v))
    } else if take(code, P3_EXPLORE_AFTER) {
        format!("After placing a world, draw {}, then discard 1.", cards(v))
    } else if take(code, P3_PRESTIGE_REBEL) {
        format!("Gain {v} prestige after placing a Rebel world.")
    } else if take(code, P3_SAVE_COST) {
        "Save one card you pay with under this card.".into()
    } else if take(code, P3_PLACE_TWO) {
        "You may place a second world this phase.".into()
    } else if take(code, P3_PLACE_LEFTOVER) {
        "After conquering a world, you may place a second military world using the leftover Military."
            .into()
    } else if take(code, P3_AUTO_PRODUCE) {
        "Each production world you place starts with a good on it.".into()
    } else if take(code, P3_PRODUCE_PRESTIGE) {
        format!("Gain {v} prestige when you place a production world.")
    } else if take(code, P3_UPGRADE_WORLD) {
        format!(
            "You may replace a world in your tableau with a world from hand of the same kind costing up to {v} more."
        )
    } else if take(code, P3_FLIP_ZERO) {
        "Flip the top card of the deck; if it is a world, you may place it for free.".into()
    } else {
        return None;
    })
}

fn consume(code: &mut u64, p: &Power) -> Option<String> {
    let v = p.value;

    // Trade bonuses.
    if take(code, P4_TRADE_ANY) {
        return Some(format!("Trade: +{} for any good.", cards(v)));
    }
    for (bit, kind) in [
        (P4_TRADE_NOVELTY, "Novelty"),
        (P4_TRADE_RARE, "Rare"),
        (P4_TRADE_ALIEN, "Alien"),
    ] {
        if take(code, bit) {
            return Some(format!("Trade: +{} for a {kind} good.", cards(v)));
        }
    }
    if take(code, P4_TRADE_GENE | P4_TRADE_BONUS_CHROMO) {
        return Some(
            "Trade: +1 card per Uplift (chromosome) world you have for a Genes good.".into(),
        );
    }
    if take(code, P4_TRADE_GENE) {
        return Some(format!("Trade: +{} for a Genes good.", cards(v)));
    }
    if take(code, P4_TRADE_THIS) {
        return Some(format!("Trade: +{} for this world's good.", cards(v)));
    }
    if take(code, P4_NO_TRADE) {
        return Some("Goods on this world can't be traded.".into());
    }
    if take(code, P4_TRADE_ACTION | P4_TRADE_NO_BONUS) {
        return Some("Trade a good, without any trade bonuses.".into());
    }
    if take(code, P4_TRADE_ACTION) {
        return Some("Trade a good (as with the Trade bonus).".into());
    }

    // Standalone consume-phase effects.
    if take(code, P4_DRAW) {
        return Some(format!("Draw {}.", cards(v)));
    }
    if take(code, P4_VP) {
        return Some(format!("Gain {v} VP."));
    }
    if take(code, P4_DRAW_LUCKY) {
        return Some(
            "Gamble: guess a cost, then flip the top card; keep it if its cost matches your guess."
                .into(),
        );
    }
    if take(code, P4_ANTE_CARD) {
        return Some(
            "Gamble: ante a card from hand for a chance to win more cards (you may lose the ante)."
                .into(),
        );
    }

    // Consume powers: what goes in, what comes out.
    let mut rewards = Vec::new();
    if take(code, P4_GET_VP) {
        rewards.push(format!("{v} VP"));
    }
    if take(code, P4_GET_CARD) {
        rewards.push("1 card".into());
    }
    if take(code, P4_GET_2_CARD) {
        rewards.push("2 cards".into());
    }
    if take(code, P4_GET_3_CARD) {
        rewards.push("3 cards".into());
    }
    if take(code, P4_GET_PRESTIGE) {
        rewards.push(format!("{v} prestige"));
    }
    if rewards.is_empty() {
        return None;
    }
    let reward = format!("+{}", rewards.join(", +"));

    let two = take(code, P4_CONSUME_TWO);
    let mut kinds: Vec<&str> = Vec::new();
    for (bit, kind) in [
        (P4_CONSUME_NOVELTY, "Novelty"),
        (P4_CONSUME_RARE, "Rare"),
        (P4_CONSUME_GENE, "Genes"),
        (P4_CONSUME_ALIEN, "Alien"),
    ] {
        if take(code, bit) {
            kinds.push(kind);
        }
    }
    let any = take(code, P4_CONSUME_ANY);
    let this = take(code, P4_CONSUME_THIS);

    if take(code, P4_CONSUME_3_DIFF) {
        return Some(format!("Consume 3 goods of different kinds: {reward}."));
    }
    if take(code, P4_CONSUME_N_DIFF) {
        return Some(format!(
            "Consume any number of goods of different kinds: {reward} per good."
        ));
    }
    if take(code, P4_CONSUME_ALL) {
        return Some(format!(
            "Consume all your goods: {reward} per good after the first."
        ));
    }
    if take(code, P4_CONSUME_PRESTIGE) {
        return Some(format!(
            "Spend 1 prestige: {reward}{}.",
            times_suffix(p.times)
        ));
    }
    if take(code, P4_DISCARD_HAND) {
        if two {
            return Some(format!(
                "Discard 2 cards from hand: {reward}{}.",
                times_suffix(p.times)
            ));
        }
        return Some(format!(
            "Discard a card from hand: {reward}{}.",
            times_suffix(p.times)
        ));
    }

    let input = if two {
        match (kinds.as_slice(), any) {
            ([], _) => "2 goods".to_string(),
            ([k], false) => format!("2 {k} goods"),
            ([k], true) => format!("{} {k} good plus any other good", article(k)),
            ([a, b], _) => format!("{} {a} good and {} {b} good", article(a), article(b)),
            _ => return None,
        }
    } else {
        let one = match (kinds.as_slice(), any) {
            ([], true) | ([], false) => "any good".to_string(),
            ([k], false) => format!("{} {k} good", article(k)),
            _ => return None,
        };
        if this {
            format!("{one} from this world")
        } else {
            one
        }
    };
    if !two && !any && kinds.is_empty() && !this {
        return None;
    }
    Some(format!(
        "Consume {input}: {reward}{}.",
        times_suffix(p.times)
    ))
}

fn produce(code: &mut u64, p: &Power) -> Option<String> {
    let v = p.value;
    let discard = take(code, P5_DISCARD);
    let prefix = if discard {
        "Discard a card from hand to "
    } else {
        ""
    };

    if take(code, P5_PRODUCE) {
        return Some(if discard {
            format!("{prefix}produce a good here.")
        } else {
            "Produce a good here.".into()
        });
    }
    for (bit, kind) in [
        (P5_WINDFALL_ANY, ""),
        (P5_WINDFALL_NOVELTY, "Novelty "),
        (P5_WINDFALL_RARE, "Rare "),
        (P5_WINDFALL_GENE, "Genes "),
        (P5_WINDFALL_ALIEN, "Alien "),
    ] {
        if take(code, bit) {
            let other = if take(code, P5_NOT_THIS) {
                " other"
            } else {
                ""
            };
            let s = format!("put a good on one of your{other} empty {kind}windfall worlds.");
            return Some(if discard {
                format!("{prefix}{s}")
            } else {
                s[..1].to_uppercase() + &s[1..]
            });
        }
    }
    if discard {
        return None;
    }
    Some(if take(code, P5_DRAW) {
        format!("Draw {}.", cards(v))
    } else if take(code, P5_DRAW_IF) {
        format!("Draw {} if this world produced a good.", cards(v))
    } else if take(code, P5_PRESTIGE_IF) {
        format!("Gain {v} prestige if this world produced a good.")
    } else if take(code, P5_DRAW_EACH_NOVELTY) {
        format!("Draw {} per Novelty good you produced.", cards(v))
    } else if take(code, P5_DRAW_EACH_RARE) {
        format!("Draw {} per Rare good you produced.", cards(v))
    } else if take(code, P5_DRAW_EACH_GENE) {
        format!("Draw {} per Genes good you produced.", cards(v))
    } else if take(code, P5_DRAW_EACH_ALIEN) {
        format!("Draw {} per Alien good you produced.", cards(v))
    } else if take(code, P5_DRAW_WORLD_GENE) {
        format!("Draw {} per Genes world you have.", cards(v))
    } else if take(code, P5_DRAW_WORLD_RARE) {
        format!("Draw {} per Rare world you have.", cards(v))
    } else if take(code, P5_DRAW_MOST_PRODUCED) {
        format!(
            "Draw {} if you produced more goods than every other player.",
            cards(v)
        )
    } else if take(code, P5_DRAW_DIFFERENT) {
        "Draw 1 card per kind of good you produced.".into()
    } else if take(code, P5_DRAW_MOST_NOVELTY) {
        format!("Draw {} if you produced the most Novelty goods.", cards(v))
    } else if take(code, P5_DRAW_MOST_RARE) {
        format!("Draw {} if you produced the most Rare goods.", cards(v))
    } else if take(code, P5_DRAW_MOST_GENE) {
        format!("Draw {} if you produced the most Genes goods.", cards(v))
    } else if take(code, P5_PRESTIGE_MOST_CHROMO) {
        format!("Gain {v} prestige if you have the most Uplift (chromosome) worlds.")
    } else if take(code, P5_DRAW_MILITARY) {
        format!("Draw {} per military world you have.", cards(v))
    } else if take(code, P5_DRAW_TWO_MILITARY) {
        format!("Draw {} per two military worlds you have.", cards(v))
    } else if take(code, P5_DRAW_REBEL) {
        format!("Draw {} per Rebel world you have.", cards(v))
    } else if take(code, P5_DRAW_REBEL_MILITARY) {
        format!("Draw {} per Rebel military world you have.", cards(v))
    } else if take(code, P5_DRAW_XENO_MILITARY) {
        format!("Draw {} per Xeno military world you have.", cards(v))
    } else if take(code, P5_DRAW_IMPERIUM) {
        format!("Draw {} per Imperium card you have.", cards(v))
    } else if take(code, P5_DRAW_CHROMO) {
        format!("Draw {} per Uplift (chromosome) world you have.", cards(v))
    } else if take(code, P5_DRAW_5_DEV) {
        format!(
            "Draw {} per development of cost 5 or more you have.",
            cards(v)
        )
    } else if take(code, P5_DRAW_EVERY_TWO) {
        "Draw 1 card per two goods you produced.".into()
    } else if take(code, P5_TAKE_SAVED) {
        "Take all the cards saved under this card into your hand.".into()
    } else if take(code, P5_SHIFT_RARE) {
        "You may move a Rare good you just produced to another world.".into()
    } else if take(code, P5_REPAIR) {
        "Repair one of your damaged worlds.".into()
    } else {
        return None;
    })
}

/// Text for a 6-cost development's end-game bonus.
pub fn describe_bonus(b: &VpBonus) -> Result<String, String> {
    let p = b.point;
    let per = |what: &str| format!("{p} VP per {what}.");
    let idx = rftg_core::cards::VP_NAME
        .iter()
        .position(|&n| n == b.name)
        .map(|i| i as i32)
        .unwrap_or(b.type_ as i32);
    Ok(match idx {
        VP_NOVELTY_PRODUCTION => per("Novelty production world"),
        VP_RARE_PRODUCTION => per("Rare production world"),
        VP_GENE_PRODUCTION => per("Genes production world"),
        VP_ALIEN_PRODUCTION => per("Alien production world"),
        VP_NOVELTY_WINDFALL => per("Novelty windfall world"),
        VP_RARE_WINDFALL => per("Rare windfall world"),
        VP_GENE_WINDFALL => per("Genes windfall world"),
        VP_ALIEN_WINDFALL => per("Alien windfall world"),
        VP_DEVEL_EXPLORE => per("development with an Explore power"),
        VP_WORLD_EXPLORE => per("world with an Explore power"),
        VP_DEVEL_TRADE => per("development with a Trade power"),
        VP_WORLD_TRADE => per("world with a Trade power"),
        VP_DEVEL_CONSUME => per("development with a Consume power"),
        VP_WORLD_CONSUME => per("world with a Consume power"),
        VP_SIX_DEVEL => per("6-cost development (including this one)"),
        VP_DEVEL => per("development"),
        VP_WORLD => per("world"),
        VP_NONMILITARY_WORLD => per("non-military world"),
        VP_NONMILITARY_TRADE => per("non-military world with a Trade power"),
        VP_REBEL_FLAG => per("Rebel card"),
        VP_ALIEN_FLAG => per("Alien card"),
        VP_TERRAFORMING_FLAG => per("Terraforming card"),
        VP_UPLIFT_FLAG => per("Uplift card"),
        VP_IMPERIUM_FLAG => per("Imperium card"),
        VP_CHROMO_FLAG => per("Uplift (chromosome) world"),
        VP_MILITARY => per("military world"),
        VP_TOTAL_MILITARY => per("point of total Military"),
        VP_NEGATIVE_MILITARY => per("point of negative Military"),
        VP_REBEL_MILITARY => per("Rebel military world"),
        VP_THREE_VP => format!("{p} VP per 3 VP chips."),
        VP_KIND_GOOD => {
            "VP for the kinds of good worlds you have (1/3/6/10 for 1/2/3/4 kinds).".into()
        }
        VP_PRESTIGE => per("prestige"),
        VP_ALIEN_HISTORY | VP_ALIEN_SCIENCE | VP_ALIEN_UPLIFT => {
            per("matching Alien Artifacts card")
        }
        VP_NAME => format!("{p} VP if you also have {}.", b.name),
        VP_ANTI_XENO_FLAG => per("Anti-Xeno card"),
        VP_ANTI_XENO_WORLD => per("Anti-Xeno world"),
        VP_ANTI_XENO_DEVEL => per("Anti-Xeno development"),
        VP_XENO_MILITARY => per("Xeno military world"),
        _ => return Err(format!("{p} VP: {}", b.name)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rftg_core::cards::library;

    #[test]
    fn every_power_on_every_card_has_text() {
        let mut missing = Vec::new();
        for d in &library().designs {
            for p in &d.powers {
                if let Err(raw) = describe_power(p) {
                    missing.push(format!("{}: {raw}", d.name));
                }
            }
            for b in &d.bonuses {
                if let Err(raw) = describe_bonus(b) {
                    missing.push(format!("{}: {raw}", d.name));
                }
            }
        }
        assert!(missing.is_empty(), "no text for:\n{}", missing.join("\n"));
    }

    /// Prints the text of every card: `cargo test -p rftg-gui dump_power_text -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_power_text() {
        for d in &library().designs {
            println!("## {} — {}", d.name, header(d));
            for l in card_lines(d) {
                println!("  {:<11} {}", phase_name(l.phase), l.text);
            }
        }
    }

    fn lines(name: &str) -> Vec<String> {
        let d = library().designs.iter().find(|d| d.name == name).unwrap();
        card_lines(d).into_iter().map(|l| l.text).collect()
    }

    #[test]
    fn known_cards() {
        assert_eq!(
            lines("Old Earth"),
            vec![
                "Trade: +1 card for any good.",
                "Consume any good: +1 VP (up to 2 times)."
            ]
        );
        assert_eq!(
            lines("Investment Credits"),
            vec!["Developments cost 1 less."]
        );
        assert!(
            lines("Galactic Federation")
                .iter()
                .any(|l| l == "2 VP per 6-cost development (including this one).")
        );
    }
}
