//! Forecaster report card: Brier-inspired measurements of how well people's
//! predictions matched reality.
//!
//! Most players only submit a ranking, so we have to make a leap: rank `r` out
//! of `n` is read as an implied probability `r / (n + 1)` (for n = 27: rank 27 ≈ 96%,
//! rank 1 ≈ 4%). Applied to everyone, a proper scoring rule on those implied
//! probabilities collapses into "sum of g(rank) over the YES questions" for some
//! increasing g — the game score is just the g(r) = r version. So plain Brier
//! is mostly a relabeling of the leaderboard. The measurements here lean on
//! things the game score ignores:
//!
//! * **Peer score** (Metaculus-style): per question, your log score minus the
//!   average log score of everyone else. Zero-sum, rewards being right when the
//!   room was wrong, and — unlike the game — credits correctly burying the NOs.
//! * **Surprise**: how unexpected each outcome was to the crowd, and who saw it.
//! * **Monkey test**: what fraction of random rankings your score beats.
//! * **Calibration tiers**: hit rate of your top / middle / bottom ranks.
//! * **Real Brier** for anyone who wrote down actual percentages.

use crate::{calculate_points, GameData};

/// Contestants whose name contains this are synthetic (e.g. the wisdom-of-crowds
/// bot) and are left out of the "crowd" average so they don't double-count.
pub const CROWD_BOT_MARKER: &str = "WISCROWD";

const SPARKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const TIERS: usize = 5;
/// Keep log scores finite when someone says 0% or 100%.
const P_FLOOR: f64 = 0.001;

pub fn implied_prob(rank: u32, n: usize) -> f64 {
    rank as f64 / (n as f64 + 1.0)
}

fn clamp_p(p: f64) -> f64 {
    p.clamp(P_FLOOR, 1.0 - P_FLOOR)
}

pub fn log_score(p: f64, outcome: char) -> f64 {
    let p = clamp_p(p);
    if outcome == 'y' { p.ln() } else { (1.0 - p).ln() }
}

pub fn brier(p: f64, outcome: char) -> f64 {
    let o = if outcome == 'y' { 1.0 } else { 0.0 };
    (p - o).powi(2)
}

fn is_bot(name: &str) -> bool {
    name.contains(CROWD_BOT_MARKER)
}

/// The crowd's implied P(yes) for each question: the mean rank-implied
/// probability across (human) contestants.
pub fn crowd_probs(predictions: &[(String, Vec<u32>)], n: usize) -> Vec<f64> {
    let mut pool: Vec<&Vec<u32>> = predictions.iter()
        .filter(|(name, _)| !is_bot(name))
        .map(|(_, r)| r)
        .collect();
    if pool.is_empty() {
        pool = predictions.iter().map(|(_, r)| r).collect();
    }
    (0..n)
        .map(|q| pool.iter().map(|r| implied_prob(r[q], n)).sum::<f64>() / pool.len() as f64)
        .collect()
}

pub fn crowd_mean_rank(predictions: &[(String, Vec<u32>)], q: usize) -> f64 {
    let humans: Vec<&Vec<u32>> = predictions.iter()
        .filter(|(name, _)| !is_bot(name))
        .map(|(_, r)| r)
        .collect();
    humans.iter().map(|r| r[q] as f64).sum::<f64>() / humans.len().max(1) as f64
}

/// Fraction of uniformly random rankings that `score` beats (ties count half),
/// given `k` YES questions out of `n`. Exact, via subset-sum counting.
pub fn monkey_beat_fraction(score: u32, k: usize, n: usize) -> f64 {
    let max_sum = n * (n + 1) / 2;
    // ways[j][s] = number of j-element subsets of {1..=n} summing to s
    let mut ways = vec![vec![0f64; max_sum + 1]; k + 1];
    ways[0][0] = 1.0;
    for v in 1..=n {
        for j in (1..=k.min(v)).rev() {
            for s in (v..=max_sum).rev() {
                ways[j][s] += ways[j - 1][s - v];
            }
        }
    }
    let s = (score as usize).min(max_sum);
    let total: f64 = ways[k].iter().sum();
    let below: f64 = ways[k][..s].iter().sum();
    (below + 0.5 * ways[k][s]) / total
}

fn sparkline(tiers: &[(u32, u32)]) -> String {
    tiers.iter()
        .map(|&(hits, total)| {
            if total == 0 {
                '·'
            } else {
                let rate = hits as f64 / total as f64;
                SPARKS[((rate * SPARKS.len() as f64) as usize).min(SPARKS.len() - 1)]
            }
        })
        .collect()
}

fn tier_of(rank: u32, n: usize) -> usize {
    ((rank as usize - 1) * TIERS / n).min(TIERS - 1)
}

fn tier_label(t: usize, n: usize) -> String {
    let lo = (0..n).find(|&r| tier_of(r as u32 + 1, n) == t).map(|r| r + 1).unwrap_or(0);
    let hi = (0..n).rev().find(|&r| tier_of(r as u32 + 1, n) == t).map(|r| r + 1).unwrap_or(0);
    format!("{:>2}–{:<2}", lo, hi)
}

fn signed(x: f64) -> String {
    if x >= 0.0 { format!("+{:.0}", x) } else { format!("−{:.0}", -x) }
}

fn verdict(outcome: char) -> &'static str {
    if outcome == 'y' { "it happened" } else { "it didn't" }
}

pub struct PlayerCard {
    pub name: String,
    pub game_score: u32,
    /// Mean Brier over resolved questions, using rank-implied probabilities.
    pub brier: f64,
    /// Sum of per-question peer scores (×100).
    pub peer: f64,
    /// (question index, peer score) for each resolved question.
    pub per_q_peer: Vec<(usize, f64)>,
    pub monkey: f64,
    /// (hits, resolved) per rank tier, lowest ranks first.
    pub tiers: Vec<(u32, u32)>,
}

pub fn build_cards(predictions: &[(String, Vec<u32>)], outcomes: &[char]) -> Vec<PlayerCard> {
    let n = outcomes.len();
    let m = predictions.len();
    let resolved: Vec<usize> = (0..n).filter(|&q| outcomes[q] != 'm').collect();
    let k_yes = outcomes.iter().filter(|&&o| o == 'y').count();

    let ls: Vec<Vec<f64>> = predictions.iter()
        .map(|(_, r)| {
            (0..n)
                .map(|q| if outcomes[q] == 'm' { 0.0 } else { log_score(implied_prob(r[q], n), outcomes[q]) })
                .collect()
        })
        .collect();

    predictions.iter()
        .enumerate()
        .map(|(i, (name, ranks))| {
            let per_q_peer: Vec<(usize, f64)> = resolved.iter()
                .map(|&q| {
                    if m < 2 {
                        return (q, 0.0);
                    }
                    let others = (0..m).filter(|&j| j != i).map(|j| ls[j][q]).sum::<f64>() / (m - 1) as f64;
                    (q, 100.0 * (ls[i][q] - others))
                })
                .collect();
            let brier_mean = if resolved.is_empty() {
                0.0
            } else {
                resolved.iter().map(|&q| brier(implied_prob(ranks[q], n), outcomes[q])).sum::<f64>()
                    / resolved.len() as f64
            };
            let mut tiers = vec![(0u32, 0u32); TIERS];
            for &q in &resolved {
                let t = tier_of(ranks[q], n);
                tiers[t].1 += 1;
                if outcomes[q] == 'y' {
                    tiers[t].0 += 1;
                }
            }
            let game_score = calculate_points(ranks, outcomes);
            PlayerCard {
                name: name.clone(),
                game_score,
                brier: brier_mean,
                peer: per_q_peer.iter().map(|(_, p)| p).sum(),
                per_q_peer,
                monkey: monkey_beat_fraction(game_score, k_yes, n),
                tiers,
            }
        })
        .collect()
}

/// Real-probability forecaster summary.
pub struct ProbCard {
    pub name: String,
    pub brier: f64,
    pub log: f64,
    /// (sum of stated p, hits, count) per 20%-wide bin.
    pub bins: Vec<(f64, u32, u32)>,
    pub best: Option<(usize, f64)>,
    pub worst: Option<(usize, f64)>,
}

pub fn build_prob_card(name: &str, probs_pct: &[f64], outcomes: &[char]) -> ProbCard {
    let resolved: Vec<usize> = (0..outcomes.len()).filter(|&q| outcomes[q] != 'm').collect();
    let p = |q: usize| probs_pct[q] / 100.0;
    let count = resolved.len().max(1) as f64;
    let mut bins = vec![(0.0, 0u32, 0u32); 5];
    for &q in &resolved {
        let b = ((p(q) * 5.0) as usize).min(4);
        bins[b].0 += p(q);
        bins[b].2 += 1;
        if outcomes[q] == 'y' {
            bins[b].1 += 1;
        }
    }
    let by_brier = |a: &(usize, f64), b: &(usize, f64)| a.1.partial_cmp(&b.1).unwrap();
    let scored: Vec<(usize, f64)> = resolved.iter().map(|&q| (q, brier(p(q), outcomes[q]))).collect();
    ProbCard {
        name: name.to_string(),
        brier: scored.iter().map(|(_, b)| b).sum::<f64>() / count,
        log: resolved.iter().map(|&q| log_score(p(q), outcomes[q])).sum::<f64>() / count,
        bins,
        best: scored.iter().copied().min_by(by_brier),
        worst: scored.iter().copied().max_by(by_brier),
    }
}

// ============================================================================
// Printing
// ============================================================================

pub fn print_report(data: &GameData) {
    let predictions = data.predictions_vec();
    let outcomes = data.outcomes_vec();
    let qids = data.question_ids();
    let n = outcomes.len();
    let desc = |q: usize| data.questions.get(&qids[q]).map(|s| s.as_str()).unwrap_or("?");

    let resolved: Vec<usize> = (0..n).filter(|&q| outcomes[q] != 'm').collect();
    let yes = outcomes.iter().filter(|&&o| o == 'y').count();
    let pending = n - resolved.len();

    println!("\n=== 🎯 Forecaster Report Card ===");
    println!(
        "Scored on {} resolved questions ({} yes, {} no); {} still pending.",
        resolved.len(), yes, resolved.len() - yes, pending
    );
    println!(
        "Rankings are read as probabilities: rank r → r/{} (rank {} ≈ {:.0}%, rank 1 ≈ {:.0}%).",
        n + 1, n, implied_prob(n as u32, n) * 100.0, implied_prob(1, n) * 100.0
    );
    if resolved.is_empty() {
        println!("Nothing resolved yet — come back later!");
        return;
    }

    let mut cards = build_cards(&predictions, &outcomes);

    // Game-score rank for comparison
    let mut by_game: Vec<(String, u32)> = cards.iter().map(|c| (c.name.clone(), c.game_score)).collect();
    by_game.sort_by(|a, b| b.1.cmp(&a.1));
    let game_rank = |name: &str| by_game.iter().position(|(nm, _)| nm == name).unwrap() + 1;

    cards.sort_by(|a, b| b.peer.partial_cmp(&a.peer).unwrap());

    println!("\n--- Peer-score leaderboard ---");
    println!("Peer = Σ over resolved questions of (your log score − everyone else's average) × 100.");
    println!("Zero-sum across players. Unlike the game, burying a NO near rank 1 earns credit too.");
    println!("Brier: lower is better. Rank-implied probabilities average 50%, so in a year with lots of");
    println!("YESes everyone's Brier looks worse than a coin flip (0.25) — compare people to each other.");
    println!("🐒 = % of random rankings your game score beats.");
    println!("Tiers: hit rate of your ranks {}, low → high. A ramp ▁▃▅▇ means your ordering had signal.\n",
        (0..TIERS).map(|t| tier_label(t, n).trim().to_string()).collect::<Vec<_>>().join(" | "));
    println!("  #    Peer   Brier   🐒   Game   vs game  Tiers  Name");
    for (i, c) in cards.iter().enumerate() {
        let delta = game_rank(&c.name) as i64 - (i as i64 + 1);
        let delta_s = match delta {
            0 => "   ·".to_string(),
            d if d > 0 => format!("  ↑{}", d),
            d => format!("  ↓{}", -d),
        };
        println!(
            " {:>2}  {:>6}   {:.3}  {:>3.0}%   {:>4}  {:>7}   {}  {}",
            i + 1, signed(c.peer), c.brier, c.monkey * 100.0, c.game_score, delta_s, sparkline(&c.tiers), c.name
        );
    }

    // Monkey summary
    let k_yes = yes;
    let median_monkey = {
        // smallest score that beats ≥ 50% of random rankings
        let lo = (k_yes * (k_yes + 1) / 2) as u32;
        let hi = (n * (n + 1) / 2 - (n - k_yes) * (n - k_yes + 1) / 2) as u32;
        (lo..=hi).find(|&s| monkey_beat_fraction(s, k_yes, n) >= 0.5).unwrap_or(lo)
    };
    let beat = cards.iter().filter(|c| c.monkey > 0.5).count();
    println!(
        "\n🐒 A random ranking scores about {} right now. {} of {} players beat the median monkey.",
        median_monkey, beat, cards.len()
    );

    // Highlights
    println!("\n--- Best calls & faceplants (vs the room) ---");
    for c in &cards {
        let best = c.per_q_peer.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        let worst = c.per_q_peer.iter().min_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        let ranks = &predictions.iter().find(|(nm, _)| *nm == c.name).unwrap().1;
        println!("{}", c.name);
        for (label, item) in [("🎯 best call", best), ("🤦 faceplant", worst)] {
            if let Some(&(q, score)) = item {
                println!(
                    "    {}: {} ({}) — you ranked it {}, room avg {:.1}, {} ({})",
                    label, qids[q], desc(q), ranks[q], crowd_mean_rank(&predictions, q), verdict(outcomes[q]), signed(score)
                );
            }
        }
    }

    // Surprise
    let crowd = crowd_probs(&predictions, n);
    let mut surprises: Vec<(usize, f64)> = resolved.iter()
        .map(|&q| {
            let p_actual = if outcomes[q] == 'y' { crowd[q] } else { 1.0 - crowd[q] };
            (q, p_actual)
        })
        .collect();
    surprises.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    println!("\n--- 🤯 Surprise-o-meter ---");
    println!("How likely the room (avg implied probability) thought what ACTUALLY happened was.");
    println!("Oracle = the player who gained the most peer score on that question.\n");
    for &(q, p_actual) in &surprises {
        let oracle = cards.iter()
            .filter(|c| !is_bot(&c.name))
            .max_by(|a, b| {
                let pa = a.per_q_peer.iter().find(|(qq, _)| *qq == q).unwrap().1;
                let pb = b.per_q_peer.iter().find(|(qq, _)| *qq == q).unwrap().1;
                pa.partial_cmp(&pb).unwrap()
            })
            .unwrap();
        let oracle_rank = predictions.iter().find(|(nm, _)| *nm == oracle.name).unwrap().1[q];
        let bar_len = (p_actual * 20.0).round() as usize;
        println!(
            "  {} {:>3.0}% {}{}  {} {} — oracle: {} (rank {})",
            if outcomes[q] == 'y' { "✅" } else { "❌" },
            p_actual * 100.0,
            "█".repeat(bar_len),
            "░".repeat(20 - bar_len),
            qids[q], desc(q), oracle.name, oracle_rank
        );
    }

    // Room reliability diagram
    println!("\n--- Room reliability diagram (all players pooled) ---");
    println!("If rank carried signal, higher-rank tiers should come true more often.\n");
    println!("  ranks   'said'   reality");
    for t in 0..TIERS {
        let mut hits = 0u32;
        let mut total = 0u32;
        let mut said = 0.0;
        for (name, ranks) in &predictions {
            if is_bot(name) {
                continue;
            }
            for &q in &resolved {
                if tier_of(ranks[q], n) == t {
                    total += 1;
                    said += implied_prob(ranks[q], n);
                    if outcomes[q] == 'y' {
                        hits += 1;
                    }
                }
            }
        }
        if total == 0 {
            continue;
        }
        let rate = hits as f64 / total as f64;
        let bar_len = (rate * 20.0).round() as usize;
        println!(
            "  {}   {:>4.0}%    {}{} {:>3.0}% ({}/{})",
            tier_label(t, n), said / total as f64 * 100.0,
            "█".repeat(bar_len), "░".repeat(20 - bar_len), rate * 100.0, hits, total
        );
    }

    print_prob_forecasters(data, &cards);
}

fn print_prob_forecasters(data: &GameData, cards: &[PlayerCard]) {
    if data.probabilities.is_empty() {
        return;
    }
    let outcomes = data.outcomes_vec();
    let qids = data.question_ids();
    let n = outcomes.len();
    let desc = |q: usize| data.questions.get(&qids[q]).map(|s| s.as_str()).unwrap_or("?");

    let mut pcards: Vec<ProbCard> = data.probabilities.iter()
        .map(|(name, probs)| build_prob_card(name, probs, &outcomes))
        .collect();
    pcards.sort_by(|a, b| a.brier.partial_cmp(&b.brier).unwrap());

    let humans: Vec<&PlayerCard> = cards.iter().filter(|c| !is_bot(&c.name)).collect();
    let room_brier = humans.iter().map(|c| c.brier).sum::<f64>() / humans.len().max(1) as f64;
    let best_rank = humans.iter().min_by(|a, b| a.brier.partial_cmp(&b.brier).unwrap());

    println!("\n--- 📊 Real-percentage forecasters (true Brier, no leap required) ---");
    println!("For folks who wrote down actual probabilities. Lower Brier is better; 0.25 = coin flip.\n");
    println!("   Brier   log/q   Name");
    for pc in &pcards {
        println!("   {:.3}  {:>6.3}   {}", pc.brier, pc.log, pc.name);
    }
    println!("   {:.3}      —    (room average, rank-implied)", room_brier);
    if let Some(b) = best_rank {
        println!("   {:.3}      —    (best rank-implied: {})", b.brier, b.name);
    }

    for pc in &pcards {
        println!("\n{} — calibration", pc.name);
        println!("    stated     reality");
        for (b, &(sum_p, hits, count)) in pc.bins.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let said = sum_p / count as f64;
            let rate = hits as f64 / count as f64;
            let bar_len = (rate * 20.0).round() as usize;
            let gap = rate - said;
            let note = if count < 3 {
                ""
            } else if gap > 0.15 {
                "  ← underconfident"
            } else if gap < -0.15 {
                "  ← overconfident"
            } else {
                ""
            };
            println!(
                "    {:>3}–{:<5} {:>3.0}%  {}{} {:>3.0}% ({}/{}){}",
                b * 20, format!("{}%", (b + 1) * 20), said * 100.0,
                "█".repeat(bar_len), "░".repeat(20 - bar_len), rate * 100.0, hits, count, note
            );
        }
        let probs = &data.probabilities[&pc.name];
        if let Some((q, _)) = pc.best {
            println!("    🎯 sharpest: {} ({}) — said {:.0}%, {}", qids[q], desc(q), probs[q], verdict(outcomes[q]));
        }
        if let Some((q, _)) = pc.worst {
            println!("    🤦 ouch:     {} ({}) — said {:.0}%, {}", qids[q], desc(q), probs[q], verdict(outcomes[q]));
        }
    }

    let pending: Vec<usize> = (0..n).filter(|&q| outcomes[q] == 'm').collect();
    if !pending.is_empty() {
        let crowd = crowd_probs(&data.predictions_vec(), n);
        let mut names: Vec<&String> = data.probabilities.keys().collect();
        names.sort();
        println!("\nStill pending — stated P(yes):");
        println!(
            "         {}   room",
            names.iter().map(|nm| format!("{:>8}", truncate(nm, 8))).collect::<Vec<_>>().join(" ")
        );
        for &q in &pending {
            println!(
                "    {}    {}   {:>3.0}%   {}",
                qids[q],
                names.iter().map(|nm| format!("{:>7.0}%", data.probabilities[*nm][q])).collect::<Vec<_>>().join(" "),
                crowd[q] * 100.0,
                desc(q)
            );
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn implied_prob_spans_open_interval() {
        assert!((implied_prob(26, 26) - 26.0 / 27.0).abs() < 1e-12);
        assert!((implied_prob(1, 26) - 1.0 / 27.0).abs() < 1e-12);
    }

    #[test]
    fn monkey_small_case() {
        // k=1 of n=3: random scores are 1,2,3 equally. Score 2 beats 1, ties 2.
        assert!((monkey_beat_fraction(2, 1, 3) - 0.5).abs() < 1e-12);
        assert!((monkey_beat_fraction(3, 1, 3) - (2.0 + 0.5) / 3.0).abs() < 1e-12);
    }

    #[test]
    fn monkey_extremes() {
        // perfect score for k=13 of 26 beats essentially everything
        let perfect: u32 = (14..=26).sum();
        assert!(monkey_beat_fraction(perfect, 13, 26) > 0.999);
        let worst: u32 = (1..=13).sum();
        assert!(monkey_beat_fraction(worst, 13, 26) < 0.001);
    }

    #[test]
    fn peer_scores_are_zero_sum() {
        let preds = vec![
            ("a".to_string(), vec![1, 2, 3, 4]),
            ("b".to_string(), vec![4, 3, 2, 1]),
            ("c".to_string(), vec![2, 4, 1, 3]),
        ];
        let outcomes = vec!['y', 'n', 'y', 'm'];
        let cards = build_cards(&preds, &outcomes);
        let total: f64 = cards.iter().map(|c| c.peer).sum();
        assert!(total.abs() < 1e-9, "peer total was {}", total);
        assert_eq!(cards[0].per_q_peer.len(), 3);
    }

    #[test]
    fn prob_card_brier() {
        let card = build_prob_card("x", &[100.0, 0.0, 50.0], &['y', 'n', 'm']);
        assert!(card.brier.abs() < 1e-12);
    }
}
