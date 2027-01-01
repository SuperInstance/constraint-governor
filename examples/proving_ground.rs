//! Proving ground: every deterministic number in the README is printed here.
//!
//! `cargo run --release --example proving_ground` prints the README's tables.
//! `cargo run --release --example proving_ground -- json` prints the data the
//! figures are drawn from (`python3 docs/figures/make_figures.py` runs it).
//!
//! Timings are not printed here (they vary by machine); `examples/bench.rs`
//! measures them on the same harness as Table 1.
//!
//! Table 1 uses `examples/bench.rs`'s seeded harness unchanged, so its counts
//! and utilities equal bench's. Table 2 drives one resource with a slow ramp
//! and compares the governor (deadband anchored at the current allocation)
//! with a baseline written here that compares each demand with the previous
//! demand. Table 3 is a tamper campaign against the offline verifier.

use constraint_governor::{
    verify_chain, AuditErrorKind, Certificate, ChainHead, Config, Governor, Verifier,
};

// ------------------------------------------------------------------ harness
// Same generator, constants and seed as examples/bench.rs.

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
}

const CAPS: [f64; 3] = [1.0, 4.0, 21.0];
const FLOORS: [f64; 3] = [0.0, 0.5, 1.0];
const TICKS: usize = 100_000;
const SEED: u64 = 42;
const DEADBANDS: [f64; 4] = [0.05, 0.1, 0.25, 0.5];

fn demand_trace(ticks: usize, seed: u64) -> Vec<[f64; 3]> {
    let mut rng = Rng(seed | 1);
    let mut on = [false; 12];
    let mut size = [0.0; 12];
    (0..ticks)
        .map(|_| {
            let mut d = [0.0; 3];
            for lane in 0..12 {
                let r = lane / 4;
                let flip = rng.f();
                if on[lane] && flip < 0.20 {
                    on[lane] = false;
                } else if !on[lane] && flip < 0.05 {
                    on[lane] = true;
                    size[lane] = (0.25 + 0.75 * rng.f()) * CAPS[r] / 2.0;
                }
                if on[lane] {
                    d[r] += size[lane];
                }
            }
            d
        })
        .collect()
}

fn served(alloc: &[f64], demand: &[f64]) -> f64 {
    (0..3).map(|r| alloc[r].min(demand[r]).min(CAPS[r])).sum()
}

fn oracle(demand: &[f64]) -> f64 {
    (0..3)
        .map(|r| demand[r].max(FLOORS[r]).min(CAPS[r]).min(demand[r]))
        .sum()
}

/// The clamped target, as SPEC.md states the rule.
fn target(d: f64, floor: f64, cap: f64) -> f64 {
    let f = if d > floor { d } else { floor };
    if f > cap {
        cap
    } else {
        f
    }
}

/// 3158 -> "3,158".
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

struct Row {
    deadband: f64,
    violations: u64,
    utility: f64,
    reallocations: u64,
    refusals: u64,
    worst_gap: f64,
    worst_short: f64,
}

// ------------------------------------------------------------------ table 1
fn table1(trace: &[[f64; 3]]) -> (u64, f64, Vec<Row>, Vec<Certificate>) {
    let best: f64 = trace.iter().map(|d| oracle(d)).sum();
    let (mut viol_greedy, mut srv) = (0u64, 0.0);
    for d in trace {
        let a: Vec<f64> = (0..3).map(|r| d[r].max(FLOORS[r])).collect();
        viol_greedy += (0..3).filter(|&r| a[r] > CAPS[r]).count() as u64;
        srv += served(&a, d);
    }
    let greedy_utility = srv / best;
    let mut rows = Vec::new();
    let mut keep = Vec::new();
    for deadband in DEADBANDS {
        let mut g = Governor::new(CAPS.to_vec(), FLOORS.to_vec(), deadband);
        let mut certs = Vec::with_capacity(trace.len());
        let (mut srv, mut viol, mut worst_gap, mut worst_short) = (0.0, 0u64, 0.0f64, 0.0f64);
        for d in trace {
            let c = g.tick(d);
            srv += served(&c.allocation, d);
            for r in 0..3 {
                let a = c.allocation[r];
                if a > CAPS[r] || a < FLOORS[r] {
                    viol += 1;
                }
                let t = target(d[r], FLOORS[r], CAPS[r]);
                worst_gap = worst_gap.max((a - t).abs() / CAPS[r]);
                // Demand the oracle serves that the governor does not.
                let short = d[r].min(CAPS[r]) - a.min(d[r]);
                worst_short = worst_short.max(short.max(0.0) / CAPS[r]);
            }
            certs.push(c);
        }
        let report = verify_chain(g.config(), &certs, &g.head()).expect("honest chain");
        assert_eq!(report.refusals, viol_greedy);
        assert!(worst_gap <= deadband && worst_short <= deadband);
        rows.push(Row {
            deadband,
            violations: viol,
            utility: srv / best,
            reallocations: report.reallocations,
            refusals: report.refusals,
            worst_gap,
            worst_short,
        });
        if deadband == 0.1 {
            keep = certs;
        }
    }
    (viol_greedy, greedy_utility, rows, keep)
}

// ------------------------------------------------------------------ table 2
struct Drift {
    t: Vec<f64>,
    demand: Vec<f64>,
    anchored: Vec<f64>,
    consecutive: Vec<f64>,
    anchored_moves: u64,
    consecutive_moves: u64,
    anchored_worst: f64,
    consecutive_worst: f64,
    anchored_last: f64,
    consecutive_last: f64,
}

/// One resource, cap 10, floor 0, deadband 0.1 x cap (threshold 1.0).
/// Demand rises 0.04 per tick for 250 ticks, then holds at 10.
fn drift() -> Drift {
    let (cap, floor, db) = (10.0, 0.0, 0.1);
    let mut g = Governor::new(vec![cap], vec![floor], db);
    let mut held = floor; // consecutive-compare baseline's allocation
    let mut prev_demand = 0.0;
    let mut out = Drift {
        t: vec![],
        demand: vec![],
        anchored: vec![],
        consecutive: vec![],
        anchored_moves: 0,
        consecutive_moves: 0,
        anchored_worst: 0.0,
        consecutive_worst: 0.0,
        anchored_last: 0.0,
        consecutive_last: 0.0,
    };
    for i in 1..=300u32 {
        let d = (0.04 * f64::from(i.min(250))).min(cap);
        let c = g.tick(&[d]);
        // Baseline: move only when this demand differs from the last
        // demand by more than the deadband.
        if (d - prev_demand).abs() > db * cap {
            held = target(d, floor, cap);
            out.consecutive_moves += 1;
        }
        prev_demand = d;
        let tgt = target(d, floor, cap);
        out.anchored_worst = out.anchored_worst.max((c.allocation[0] - tgt).abs());
        out.consecutive_worst = out.consecutive_worst.max((held - tgt).abs());
        out.anchored_last = (c.allocation[0] - tgt).abs();
        out.consecutive_last = (held - tgt).abs();
        out.t.push(f64::from(i));
        out.demand.push(d);
        out.anchored.push(c.allocation[0]);
        out.consecutive.push(held);
    }
    out.anchored_moves = g.reallocations();
    out
}

/// Demand pinned at 1.5x cap for 100 ticks (cap 10, floor 0, deadband 0.1).
/// Returns reallocations by the governor and by a rule that compares raw
/// demand with the allocation (the 0.2.0 rule), plus refusals.
fn pinned() -> (u64, u64, u64) {
    let (cap, db) = (10.0, 0.1);
    let mut g = Governor::new(vec![cap], vec![0.0], db);
    let mut alloc: f64 = 0.0;
    let mut raw_moves = 0;
    for _ in 0..100 {
        g.tick(&[1.5 * cap]);
        if (1.5 * cap - alloc).abs() > db * cap {
            alloc = cap;
            raw_moves += 1;
        }
    }
    (g.reallocations(), raw_moves, g.refusals())
}

// ------------------------------------------------------------------ table 3
struct Campaign {
    name: &'static str,
    cases: usize,
    at_k: usize,
    at_next: usize,
    elsewhere: usize,
    accepted: usize,
}

fn flip_f64(v: f64, bit: u32) -> f64 {
    f64::from_bits(v.to_bits() ^ (1u64 << bit))
}

/// Every single-bit change to every field of every certificate.
fn one_bit_mutations(c: &Certificate) -> Vec<Certificate> {
    let mut out = Vec::new();
    for b in 0..64 {
        let mut m = c.clone();
        m.tick ^= 1 << b;
        out.push(m);
        let mut m = c.clone();
        m.refusals_total ^= 1 << b;
        out.push(m);
        let mut m = c.clone();
        m.reallocations_total ^= 1 << b;
        out.push(m);
        for r in 0..c.demand.len() {
            let mut m = c.clone();
            m.demand[r] = flip_f64(m.demand[r], b);
            out.push(m);
            let mut m = c.clone();
            m.allocation[r] = flip_f64(m.allocation[r], b);
            out.push(m);
        }
    }
    for b in 0..256 {
        let mut m = c.clone();
        m.prev = flip_digest(&m.prev, b);
        out.push(m);
        let mut m = c.clone();
        m.hash = flip_digest(&m.hash, b);
        out.push(m);
    }
    for r in 0..c.refused.len() {
        let mut m = c.clone();
        m.refused[r] = !m.refused[r];
        out.push(m);
    }
    let mut m = c.clone();
    m.reallocated = !m.reallocated;
    out.push(m);
    out
}

fn flip_digest(d: &constraint_governor::Digest, bit: usize) -> constraint_governor::Digest {
    let hex = d.to_string();
    let mut bytes: Vec<u8> = (0..32)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    bytes[bit / 8] ^= 1 << (bit % 8);
    let s: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    s.parse().unwrap()
}

fn tally(
    name: &'static str,
    config: &Config,
    anchor: &ChainHead,
    cases: Vec<(usize, Vec<Certificate>)>,
) -> Campaign {
    let mut c = Campaign {
        name,
        cases: cases.len(),
        at_k: 0,
        at_next: 0,
        elsewhere: 0,
        accepted: 0,
    };
    for (k, chain) in cases {
        match verify_chain(config, &chain, anchor) {
            Ok(_) => c.accepted += 1,
            Err(e) if e.index == k => c.at_k += 1,
            Err(e) if e.index == k + 1 => c.at_next += 1,
            Err(_) => c.elsewhere += 1,
        }
    }
    c
}

/// (log presented, per-record checks only, with the anchored head).
type AnchorRow = (String, String, String);

fn campaign() -> (Vec<Campaign>, Vec<AnchorRow>, usize, bool) {
    const N: usize = 40;
    let config = Config::new(CAPS.to_vec(), FLOORS.to_vec(), 0.1).unwrap();
    let trace = demand_trace(N, 7);
    let mut g = Governor::from_config(config.clone());
    let certs: Vec<Certificate> = trace.iter().map(|d| g.tick(d)).collect();
    let anchor = g.head();
    assert!(verify_chain(&config, &certs, &anchor).is_ok());

    let mut rows = Vec::new();

    // 1. Every one-bit change, stored hash left as it was.
    let mut cases = Vec::new();
    for k in 0..N {
        for m in one_bit_mutations(&certs[k]) {
            let mut ch = certs.clone();
            ch[k] = m;
            cases.push((k, ch));
        }
    }
    rows.push(tally(
        "one bit flipped in any field (hash not recomputed)",
        &config,
        &anchor,
        cases,
    ));

    // 2. A different allocation, hash recomputed so the record is self-consistent.
    let mut cases = Vec::new();
    for k in 0..N {
        for r in 0..3 {
            let mut ch = certs.clone();
            let a = ch[k].allocation[r];
            ch[k].allocation[r] = if a > FLOORS[r] { FLOORS[r] } else { CAPS[r] };
            ch[k].hash = ch[k].recompute_hash();
            cases.push((k, ch));
        }
    }
    rows.push(tally(
        "allocation changed, hash recomputed",
        &config,
        &anchor,
        cases,
    ));

    // 3. A different demand, hash recomputed: caught at k if the rule would
    //    have decided differently, else at k + 1 where the next link breaks.
    let mut cases = Vec::new();
    for k in 0..N {
        for r in 0..3 {
            let mut ch = certs.clone();
            ch[k].demand[r] += 0.01 * CAPS[r];
            ch[k].hash = ch[k].recompute_hash();
            cases.push((k, ch));
        }
    }
    rows.push(tally(
        "demand nudged by 1% of cap, hash recomputed",
        &config,
        &anchor,
        cases,
    ));

    // 4. One certificate dropped.
    let cases = (0..N)
        .map(|k| {
            let mut ch = certs.clone();
            ch.remove(k);
            (k, ch)
        })
        .collect();
    rows.push(tally("one certificate dropped", &config, &anchor, cases));

    // 5. Two neighbours swapped.
    let cases = (0..N - 1)
        .map(|k| {
            let mut ch = certs.clone();
            ch.swap(k, k + 1);
            (k, ch)
        })
        .collect();
    rows.push(tally("two neighbours swapped", &config, &anchor, cases));

    // What the anchor adds: per-record checks alone (Verifier::push, no
    // finish) against the full audit with the anchored head.
    let mut anchor_rows = Vec::new();
    let without = |cfg: &Config, ch: &[Certificate]| -> String {
        let mut v = Verifier::new(cfg.clone());
        for c in ch {
            if let Err(e) = v.push(c) {
                return format!("rejected at position {}", e.index);
            }
        }
        "consistent".to_string()
    };
    let with = |cfg: &Config, ch: &[Certificate]| -> String {
        match verify_chain(cfg, ch, &anchor) {
            Ok(r) => format!("verified ({} certificates)", r.certificates),
            Err(e) => match e.kind {
                AuditErrorKind::AnchorMismatch { .. } => {
                    "rejected: chain does not end at the anchor".to_string()
                }
                AuditErrorKind::BrokenLink { .. } => {
                    format!("rejected at position {}: broken link", e.index)
                }
                _ => format!("rejected at position {}", e.index),
            },
        }
    };
    anchor_rows.push((
        "the honest chain".to_string(),
        without(&config, &certs),
        with(&config, &certs),
    ));
    let mut forged_ok = true;
    for k in [1, N / 2, N - 1] {
        // A second governor replays the true demand up to k, then is fed
        // demand 1% of cap higher: every record is genuine output of the rule.
        let mut f = Governor::from_config(config.clone());
        let mut ch: Vec<Certificate> = certs[..k].iter().map(|c| f.tick(&c.demand)).collect();
        for d in trace.iter().skip(k) {
            ch.push(f.tick(&[
                d[0] + 0.01 * CAPS[0],
                d[1] + 0.01 * CAPS[1],
                d[2] + 0.01 * CAPS[2],
            ]));
        }
        let (a, b) = (without(&config, &ch), with(&config, &ch));
        forged_ok &= a == "consistent" && b.starts_with("rejected: chain does not end");
        anchor_rows.push((format!("a different history from position {k} on"), a, b));
    }
    anchor_rows.push((
        "the honest chain without its last certificate".to_string(),
        without(&config, &certs[..N - 1]),
        with(&config, &certs[..N - 1]),
    ));
    let other = Config::new(CAPS.to_vec(), FLOORS.to_vec(), 0.25).unwrap();
    anchor_rows.push((
        "the honest chain, audited with deadband 0.25".to_string(),
        without(&other, &certs),
        with(&other, &certs),
    ));
    (rows, anchor_rows, N, forged_ok)
}

// ------------------------------------------------------------------ output
fn json_arr(v: &[f64]) -> String {
    let parts: Vec<String> = v.iter().map(|x| format!("{x:.6}")).collect();
    format!("[{}]", parts.join(","))
}

fn main() {
    let json = std::env::args().nth(1).as_deref() == Some("json");
    let trace = demand_trace(TICKS, SEED);
    let (viol_greedy, greedy_utility, rows, certs01) = table1(&trace);
    let dr = drift();
    let (pin_gov, pin_raw, pin_ref) = pinned();
    let (camp, anchor_rows, n_chain, forged_ok) = campaign();

    if json {
        // Figure data: a 240-tick window of resource 1 (cap 4) at deadband
        // 0.1 and 0.25, the drift run, and the three tables.
        let r = 1usize;
        // The 120-tick window starts 50 ticks before the first time after tick 2000
        // that resource 1's demand is above its cap.
        let first = (2000..TICKS).find(|&t| trace[t][r] > CAPS[r]).unwrap();
        let (lo, hi) = (first - 50, first + 70);
        let d: Vec<f64> = trace[lo..hi].iter().map(|x| x[r]).collect();
        let a01: Vec<f64> = certs01[lo..hi].iter().map(|c| c.allocation[r]).collect();
        let realloc01: Vec<f64> = certs01[lo..hi]
            .iter()
            .map(|c| if c.reallocated { 1.0 } else { 0.0 })
            .collect();
        let mut g = Governor::new(CAPS.to_vec(), FLOORS.to_vec(), 0.25);
        let mut a025 = Vec::new();
        for (i, x) in trace[..hi].iter().enumerate() {
            let c = g.tick(x);
            if i >= lo {
                a025.push(c.allocation[r]);
            }
        }
        let rows_js: Vec<String> = rows
            .iter()
            .map(|w| {
                format!(
                    "{{\"deadband\":{},\"utility\":{:.4},\"reallocations\":{},\"worst_gap\":{:.4},\"worst_short\":{:.4}}}",
                    w.deadband, w.utility, w.reallocations, w.worst_gap, w.worst_short
                )
            })
            .collect();
        let camp_js: Vec<String> = camp
            .iter()
            .map(|c| {
                format!(
                    "{{\"name\":\"{}\",\"cases\":{},\"at_k\":{},\"at_next\":{},\"elsewhere\":{},\"accepted\":{}}}",
                    c.name, c.cases, c.at_k, c.at_next, c.elsewhere, c.accepted
                )
            })
            .collect();
        println!(
            "{{\"window\":{{\"start\":{lo},\"cap\":{},\"floor\":{},\"demand\":{},\"alloc_01\":{},\"realloc_01\":{},\"alloc_025\":{}}},\
             \"drift\":{{\"cap\":10,\"deadband\":0.1,\"t\":{},\"demand\":{},\"anchored\":{},\"consecutive\":{}}},\
             \"table1\":{{\"ticks\":{TICKS},\"greedy_utility\":{greedy_utility:.4},\"rows\":[{}]}},\
             \"campaign\":[{}]}}",
            CAPS[r],
            FLOORS[r],
            json_arr(&d),
            json_arr(&a01),
            json_arr(&realloc01),
            json_arr(&a025),
            json_arr(&dr.t),
            json_arr(&dr.demand),
            json_arr(&dr.anchored),
            json_arr(&dr.consecutive),
            rows_js.join(","),
            camp_js.join(",")
        );
        return;
    }

    println!(
        "Table 1. {} ticks, seed {SEED}, 3 resources (caps 1 / 4 / 21, floors 0 / 0.5 / 1), 12 bursty lanes.",
        thousands(TICKS as u64)
    );
    println!("Same harness as examples/bench.rs. Gap and shortfall are per resource-tick, in units of that resource's cap.\n");
    println!("| policy | cap violations / {} | utility vs oracle | reallocations | refusals | worst \\|alloc − target\\| | worst shortfall |", thousands(3 * TICKS as u64));
    println!("|---|---|---|---|---|---|---|");
    println!(
        "| unconstrained greedy | {} | {greedy_utility:.4} | {} | – | – | – |",
        thousands(viol_greedy),
        thousands(TICKS as u64)
    );
    for w in &rows {
        println!(
            "| governor, deadband {}× cap | {} | {:.4} | {} | {} | {:.4} | {:.4} |",
            w.deadband,
            w.violations,
            w.utility,
            thousands(w.reallocations),
            thousands(w.refusals),
            w.worst_gap,
            w.worst_short
        );
    }

    println!("\nTable 2. Slow drift: one resource, cap 10, floor 0, deadband 0.1× cap (1.0). Demand rises 0.04 per tick for 250 ticks, then holds at 10; 300 ticks.\n");
    println!("| deadband compares | reallocations | worst \\|alloc − target\\| | \\|alloc − target\\| at tick 300 |");
    println!("|---|---|---|---|");
    println!(
        "| target with current allocation (this crate) | {} | {:.2} | {:.2} |",
        dr.anchored_moves, dr.anchored_worst, dr.anchored_last
    );
    println!(
        "| demand with previous demand (baseline) | {} | {:.2} | {:.2} |",
        dr.consecutive_moves, dr.consecutive_worst, dr.consecutive_last
    );

    println!("\nTable 2b. Demand pinned at 1.5× cap: one resource, cap 10, floor 0, deadband 0.1× cap; 100 ticks.\n");
    println!("| deadband compares | reallocations |");
    println!("|---|---|");
    println!("| clamped target with current allocation (0.3.0) | {pin_gov} |");
    println!("| raw demand with current allocation (0.2.0) | {pin_raw} |");
    println!("\nRefusals counted by 0.3.0 over those 100 ticks: {pin_ref}.");

    println!("\nTable 3. Tamper campaign: a {n_chain}-certificate chain (deadband 0.1, seed 7), anchored at its head; each case is audited by verify_chain.\n");
    println!("| change | cases | reported at the changed certificate | reported at the next one | reported elsewhere | accepted |");
    println!("|---|---|---|---|---|---|");
    for c in &camp {
        println!(
            "| {} | {} | {} | {} | {} | {} |",
            c.name,
            thousands(c.cases as u64),
            thousands(c.at_k as u64),
            c.at_next,
            c.elsewhere,
            c.accepted
        );
    }
    println!("\nTable 4. What the anchored head adds. Without it: every certificate pushed through Verifier::push, no anchor. With it: verify_chain against the head anchored when the honest chain was issued.\n");
    println!("| log presented | per-record checks only | with the anchored head |");
    println!("|---|---|---|");
    for (a, b, c) in &anchor_rows {
        println!("| {a} | {b} | {c} |");
    }
    println!("\nChecks:");
    println!("- refusals equal greedy's cap violations at every deadband: true");
    println!("- worst |alloc - target| and worst shortfall are at most the deadband at every deadband: true");
    println!("- every forged history passes every per-record check and is rejected only by the anchor: {forged_ok}");
}
