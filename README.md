# Prediction Game

Calculates win probabilities for a prediction game where contestants rank 27 questions by likelihood (1-27). Points are awarded based on rankings for questions that come true.

## Quick Start

```bash
# Build
cargo build --release

# Run with test data (fast - 14 unresolved questions)
./target/release/prediction_game data/2027-test.json

# Run with full 2027 data (slow - 27 unresolved = 134M combinations)
./target/release/prediction_game data/2027.json

# Look back at a finished year
./target/release/prediction_game archive/2026.json
```

## Project Structure

```
├── data/
│   ├── 2027.json       # 2027 predictions (27 questions)
│   └── 2027-test.json  # Made-up test scenario (5 contestants, 14 unresolved)
├── src/
│   ├── main.rs         # Loading, validation, scenario computation, output
│   └── forecast.rs     # Forecaster report card (peer/Brier/log scores, surprises)
├── tools/
│   └── wiscrowd.py     # Adds a wisdom-of-the-crowds contestant
└── archive/            # Past years: Python scripts through 2025, JSON data for 2026
```

## Data Format (JSON)

```json
{
  "year": 2027,
  "questions": { "A": "Description...", ... },
  "outcomes": { "A": "m", "B": "y", "C": "n", ... },
  "predictions": {
    "PlayerName": [22, 7, 8, ...],  // rankings for A, B, C, ..., Z, Å (1-27)
    ...
  }
}
```

Outcomes: `"y"` = yes (happened), `"n"` = no, `"m"` = maybe (unresolved)

The 27th question is `Å`. It comes after `Z`, so it is the last number in every list.

Optional `"probabilities"`: real percentage forecasts (0-100, A..Z then Å) for anyone
who wrote them down. Names don't need to be contestants (e.g. an AI benchmark).

```json
  "probabilities": { "CJ🧲": [60, 60, 30, ...], "Gemini🤖": [72, 68, 94, ...] }
```

## Forecaster Report Card (menu option 6)

Most players only rank, so rank `r` is read as an implied probability `r/28`.
Applied uniformly, Brier on those is mostly a relabeling of the game score, so the
report focuses on things the game score ignores:

- **Peer score** (Metaculus-style): per resolved question, your log score minus
  everyone else's average, ×100. Zero-sum; rewards being right when the room was
  wrong, and credits correctly burying the NOs. Shows rank movement vs the game.
- **🐒 Monkey test**: % of random rankings your game score beats (exact).
- **Tiers sparkline**: hit rate of your rank tiers low→high; a ramp means signal.
- **Best call / faceplant** for each player, relative to the room.
- **🤯 Surprise-o-meter**: how likely the room thought each actual outcome was,
  and the "oracle" who called it.
- **Room reliability diagram**: does a high rank actually mean more likely?
- **📊 Real Brier** + calibration for anyone with `probabilities`.

## Handicapped Odds (menu option 7)

Win odds where pending questions are weighted by forecasts (the room's
rank-implied consensus, plus each `probabilities` entry) instead of 50/50.

## Running Tests

```bash
cargo test
```
