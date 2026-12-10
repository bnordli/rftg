# Coach mode: card detail modal with power text and strategy notes

Date: 2026-12-09 · Branch: `coach-mode` · Crates touched: `rftg-gui` (and read-only use of `rftg-core` card data)

## Intent

The player wants to improve at Race for the Galaxy while playing against the AI,
without leaving the game to look things up. Right-clicking any face-up card
opens a modal focused on that card, showing:

1. **What the card does**, in plain English (the powers, VP, bonuses), so the
   player doesn't have to decode the iconography.
2. **How to play it**, from notes aggregated from the web: what strategies it
   fits, when to take it, what it combos with, and when to pass on it.

The notes are researched once (by parallel research agents), stored as
committed text in the repo, and compiled into the app. They are a curated
dataset the player can read, diff, and hand-edit.

## The player's setup (drives research priority)

- Expansion level: **Rebel vs Imperium** (includes The Gathering Storm).
- **Takeovers disabled.**
- **Promo cards on** ("New Worlds": the 6 promo start worlds).

Cards in that deck: **156 designs**: the 6 promo, 95 base, 19 The Gathering
Storm and 37 Rebel vs Imperium designs, minus the base-game *Gambling World*,
which RvI replaces with its own version (`E@0:1@2:-1`). "In scope" means: the
design's cumulative `E@` count at expansion level 2 is > 0.

## Goals

- Right-click on any face-up card, anywhere `RftgApp::card()` draws one (live
  game and replay viewer, `crates/rftg-gui/src/app.rs:289`), opens the modal.
- Plain-English power text for **all 280 designs**, generated from the engine's
  power codes so it always matches what the engine actually does.
- Researched coach notes for the **156 in-scope designs**.
- Combo cards in the notes that the player currently has **in their tableau or
  hand** are visually highlighted.
- Notes point out when a power is irrelevant in the player's usual setup
  (e.g. takeover powers with takeovers disabled).
- Data is plain JSON, committed, diffable, embedded in the binary.

## Non-goals

- Coach notes for The Brink of War, Alien Artifacts, Xeno Invasion (their
  modal shows power text and "No coach notes yet"). Follow-up work.
- Notes on goals (TGS/RvI goal tiles). Follow-up.
- Live, state-aware advice ("you should play this now"). The AI already does
  that in the analysis feature; this is reference material.
- Runtime web access. Everything is offline and embedded.
- A SQLite database (considered; see Approaches).

## Anti-goals

- **Copied text.** Notes must be written in the agents' own words, with source
  links. No pasting of forum posts, articles, or the printed card text.
- **Invented card names.** Every combo reference must resolve to a real design
  in `cards.txt` (enforced by a test).
- **Wrong rules.** Generated power text must come from the engine's data, not
  from memory of the printed card. Coach notes that contradict the power text
  are a bug.
- Getting in the way of play: hover-to-zoom stays exactly as it is; the modal
  never opens on left-click and never blocks the AI thread.

## Approaches considered

| | Approach | Trade-off |
|---|---|---|
| **A (chosen)** | JSON files per card set, embedded with `include_str!`, parsed with `serde_json` (already a dependency) | No new dependencies, diffable in review, hand-editable. Not queryable with SQL. |
| B | Committed SQLite file (`rusqlite`, bundled) | Queryable, but adds a C build of SQLite, binary diffs, needs tooling to edit. |
| C | JSON source + generated SQLite | Both, at the cost of a generation step; only worth it for querying outside the game. |

The player picked **A**.

## Design

### 1. Coach data files

Location: `crates/rftg-gui/data/coach/`, one file per card set:

- `promo.json`, `base.json`, `gathering-storm.json`, `rebel-vs-imperium.json`

Each file is a JSON object:

```json
{
  "set": "base",
  "cards": [
    {
      "name": "Galactic Federation",
      "summary": "One or two sentences: what role this card plays in a tableau.",
      "strategies": ["develop"],
      "how_to_play": ["Short bullet.", "Short bullet."],
      "combos": [
        { "card": "Investment Credits", "why": "Short reason." }
      ],
      "synergies": ["Free-text synergy with a card class, e.g. 'any 6-cost development'."],
      "skip_when": ["Short bullet."],
      "setup_notes": ["E.g. 'Takeover power is unused with takeovers disabled.'"],
      "sources": [
        { "title": "BoardGameGeek thread: ...", "url": "https://..." }
      ]
    }
  ]
}
```

Field rules:

- `name` must equal a `N:` name in `cards.txt` exactly. Two names occur twice
  with different powers: *Gambling World* (base vs RvI) and *Rebel Resistance*
  (Alien Artifacts vs Xeno Invasion). An entry is matched to the design in the
  file's own set; a `combos[].card` reference may add `"set": "<set>"` to pick
  one, otherwise it resolves to the design present at the current game's
  expansion level (falling back to the first match). Only the RvI *Gambling
  World* gets notes.
- `strategies` is drawn from a fixed vocabulary defined in code:
  `military`, `produce-consume`, `trade`, `develop`, `explore`, `six-cost`,
  `prestige`, `alien`, `rebel`, `imperium`, `uplift`, `genes`, `novelty`,
  `rare`, `start-world`. The vocabulary may grow; unknown tags fail the test.
- `combos[].card` must resolve to a design in `cards.txt` (any set; the modal
  greys out combos that aren't in the player's current expansion level).
- `sources` has at least one entry per card. Notes with no findable web
  discussion may cite a general strategy source and say so.
- All prose fields are optional except `summary` and `sources`.

### 2. Plain-English power text

New module `crates/rftg-gui/src/coach/power_text.rs`. Input: a `Design`.
Output: lines grouped by phase (Explore, Develop, Settle, Consume, Produce),
plus VP, cost, good type, flags (military, windfall, Rebel/Alien/Uplift/
Imperium/etc.), and 6-cost VP bonuses (`V:` lines, `VP_NAME` codes).

- Driven by `Power { phase, code, value, times }` and the code tables in
  `crates/rftg-core/src/cards.rs` (`POWER_NAME`, `VP_NAME`). Codes are
  bitmasks; a power may combine several flags (e.g. consume `CONSUME_ANY |
  GET_VP` with `value`/`times`), so the generator composes phrases rather than
  mapping one code to one sentence.
- Wording follows the rulebook's terms (e.g. "Consume: trade any good for +2
  cards", "+1 Military against Rebel worlds"), not the printed card text.
- With takeovers disabled in the current game, takeover-related lines are
  shown dimmed with "(takeovers off)".
- A test walks every power on every one of the 280 designs and fails if any
  code combination falls through to a generic fallback.

### 3. The modal

- `RftgApp::card()` checks `resp.secondary_clicked()`; if so it records
  `self.coach_card = Some(design)`. Hover zoom is unchanged.
- Rendered once per frame from `update()` with `egui::Modal` (egui 0.33),
  closed by Esc, clicking outside, or a Close button.
- Layout (left: image, right: scrolling text):

```
┌───────────────────────────────────────────────────────────────┐
│ Galactic Federation              Development · cost 6 · 0 VP  │
├──────────────┬────────────────────────────────────────────────┤
│              │ POWERS                                          │
│  [card       │  Develop: −2 cost                               │
│   image]     │  VP: +2 per 6-cost dev, +1 per other dev        │
│              │                                                 │
│              │ COACH NOTES               strategies: develop   │
│              │  Summary…                                       │
│              │  How to play  • … • …                           │
│              │  Combos  [Investment Credits ★] [Space Marines] │
│              │          (★ = in your tableau/hand)             │
│              │  Synergies • …                                  │
│              │  Skip when • …                                  │
│              │  Your setup • takeover power unused             │
│              │  Sources  BGG thread ↗ · Strategy guide ↗       │
├──────────────┴────────────────────────────────────────────────┤
│                                                     [Close]   │
└───────────────────────────────────────────────────────────────┘
```

- Combo chips: highlighted if that design is in the human player's tableau or
  hand in the current game (or the current replay frame); hovering a chip
  shows that card's image like elsewhere; clicking a chip switches the modal
  to that card.
- When images are missing, the existing `card_text()` fallback is replaced by
  the generated power text (same function serves the tooltip and the modal).
- Cards with no notes show "No coach notes yet" under Powers.
- Face-down / hidden cards are never drawn through `card()` with a real
  design, so they can't leak; the builder verifies this.

### 4. Loading

`crates/rftg-gui/src/coach/mod.rs` parses the four embedded JSON files once
(`OnceLock`) into a `HashMap<design index, CoachNote>`. Parse or name-resolution
errors panic in debug and are caught by tests; release builds log and skip the
bad entry.

### 5. Research process (producing the data)

- Batches of ~10 in-scope cards, grouped by set and theme (so related cards
  share context), dispatched to ~15 parallel research agents.
- Each agent gets: the card's name, set, and generated power text (so notes
  match engine behaviour), the player's setup, the JSON schema, the strategy
  vocabulary, and the anti-goals above.
- Agents search BoardGameGeek forums/strategy threads, published strategy
  guides, and similar, and write one JSON entry per card in their own words,
  with source URLs.
- Agent output is collected in a scratch directory, merged into the four
  files, then checked by the validation tests and a spot-check review pass
  (rules consistency against power text, no copied prose, URLs present).
- The research prompt is saved to `docs/coach/research-prompt.md` so later
  sets (Brink of War etc.) can be done the same way.

### 6. Tests

- Every `name` and `combos[].card` resolves to a design.
- Every one of the 156 in-scope designs has an entry; no duplicates.
- Every `strategies` tag is in the vocabulary; every entry has ≥1 source with an
  `https://` URL.
- Power text covers every power code combination on all 280 designs.
- Snapshot tests of power text for a handful of well-known cards.

## Calls made without asking (correct any)

- No on/off "Coach mode" toggle: right-click is unused today, so it's always
  available. The modal is titled "Coach".
- Notes are written for an intermediate player (knows the rules, learning
  strategy).
- Coach data lives in `rftg-gui`, not `rftg-core`: it's presentation, not rules.
- Power text is generated, not researched, and covers all 280 designs.
- Notes assume 1–3 AI opponents with goals on (the player's usual games);
  only goals that exist at Rebel vs Imperium level may be named (tested).
- `setup_notes` are always shown, under a heading saying they're written for
  the usual setup, rather than being conditional on the current game.
- A `caveat` field holds "little was written about this card" remarks, shown
  small beside the sources, so they don't clutter the advice.

## As built: research limits

- The session's shared web-search budget (200 searches) ran out partway
  through the fan-out, and BoardGameGeek refused page fetches (403). Most
  BGG sources were seen as search results, not read in full. Many notes lean
  on the agents' analysis of the engine data; cards where that's the main
  basis carry a `caveat`.
- A fan card list whose author says it is partly AI-generated was dropped
  as a source.
- The six "New Worlds" promo cards were placeholders in `cards.txt` (0-cost,
  0-VP worlds with no powers and no START flag, shuffled into the draw deck).
  Keldon added their real definitions in 0.9.2 and blanked them six days
  later in 0.9.3, presumably because the promo wasn't public yet (it was
  released in 2017). Those 0.9.2 definitions are now restored in both
  `src/cards.txt` and `crates/rftg-core/data/cards.txt`. They agree with the
  public descriptions we could find (BGA start-world list, BGA forum
  comments); no source with full card text was reachable.

## Second pass: more sources and online statistics

- **Online statistics.** `data/coach/stats-rvi.json` holds per-card win
  rates and partner cards from 66,151 Rebel vs Imperium games on Keldon's
  and the Flex servers (2009–2012), from the game records published with
  RFTGStats (Apache-2.0). `tools/coach/card_stats.py` regenerates it; the
  script's docstring defines every number. The modal shows them in their
  own section with their limits (mostly two-player; takeovers unknown;
  late-game cards look stronger because winners play more cards).
- **Source crawl.** Six agents (`docs/coach/source-research-prompt.md`)
  read pages in full: the BGA forum's whole RftG section, strategy blogs
  (Linnaeus, Tao of Gaming with Tom Lehmann's comments, Steelowl, a French
  blog), Steam discussions including the Temple Gates developer, rulebooks,
  BGA wiki pages in other languages, and French and Spanish forums. 784
  findings; reddit.com and boardgamegeek.com refuse automated access and
  weren't used.
- **Merge.** Eight agents (`docs/coach/merge-prompt.md`) folded the
  findings into the notes, checking each rule claim against `cards.txt`
  and the engine, and fixed rule errors from the first pass (e.g. cards
  said to score twice under one 6-cost development). A new `opinions`
  field ("What players say") holds attributed strength judgements. A last
  check traced every opinion and caveat to a finding and removed those
  credited to sources nobody read.

## Left to the builder

- Exact phrasing table for each power code.
- Modal sizing, fonts, colours, and scroll behaviour within the layout above.
- How the human player's seat/hand/tableau are read in live vs replay mode.
- Batch composition for research agents.
