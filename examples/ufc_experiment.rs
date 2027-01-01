//! UFC prototype experiment — programme item 3b, seeded and pre-stated.
//!
//! KILL CRITERIA (fixed by the design brief before this code ran; not tuned
//! after seeing results):
//!   (a) A detector must flag the injected hidden-constraint region within
//!       5,000 ticks of onset at >= 0.8 precision, with < 5 false clusters
//!       per 100k ticks on clean traffic.
//!   (b) The retroactive-refusal detector must catch >= 81 of 100 injected
//!       constraints in the standard workload.
//!   (c) Programme kill: workaround-loop detection AUC < 0.8 at the stated
//!       false-cluster budget kills the design as specified.
//!
//! Scenarios:
//!   clean_100k   — 100k ticks, no injection: false clusters / 100k ticks.
//!   injected     — 8 seeds x 30k ticks; hidden constraint (2% silent
//!                  wrongness + coherent quality degradation) injected into
//!                  one region at tick 5,000 (end of calibration).
//!   retro_trials — 100 trials: undeclared derate halves one region's
//!                  effective cap at tick 300 of 600; + 20 control trials.
//!   silence      — 20 trials: undeclared derate *raises* one region's
//!                  effective cap after calibration; + 20 control trials.
//!   workaround   — 3 seeds x (200 planted loops + 200 organic episodes).
//!
//! Usage: ufc_experiment > results.json   (human summary on stderr)

use constraint_governor::ufc::*;
use std::fmt::Write as _;

const CAL: u64 = 5_000;

fn gen_demand(rng: &mut Rng) -> f64 {
    let mut d = CAP * (0.25 + 0.75 * rng.f());
    if rng.bernoulli(0.12) {
        d *= 1.5; // bursty lanes: refusal-prone demand
    }
    d
}

fn run_stream(
    env: &SimEnv,
    ufc: &mut Ufc,
    rng: &mut Rng,
    ticks: u64,
    tick_offset: u64,
    on_wrong: &mut dyn FnMut(&TickRecord),
) {
    for i in 1..=ticks {
        let tick = tick_offset + i;
        let region = rng.below(REGIONS);
        let demand = gen_demand(rng);
        let (refused, wrong, quality, latency) = env.execute(region, demand, rng);
        let rec = TickRecord {
            tick,
            region,
            lane: region,
            demand,
            refused,
            wrong,
            quality,
            latency,
        };
        if wrong {
            on_wrong(&rec);
        }
        ufc.observe(&rec, env, rng);
    }
}

fn js_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn main() {
    let mut out = String::new();
    let mut log = String::new();

    // ---------- Scenario 1: clean traffic, 100k ticks ----------
    let clean_false_clusters;
    let clean = {
        let env = SimEnv::new();
        let mut rng = Rng::new(1001);
        let mut ufc = Ufc::new(CAL);
        run_stream(&env, &mut ufc, &mut rng, 100_000, 0, &mut |_| {});
        let confirmed_false = ufc.clusters.iter().filter(|c| c.confirmed).count();
        clean_false_clusters = confirmed_false;
        let unconfirmed = ufc.clusters.iter().filter(|c| !c.confirmed).count();
        let _ = writeln!(log, "clean_100k: confirmed_false_clusters={confirmed_false} unconfirmed={unconfirmed} retro_events={} shadow_refusals={}", ufc.retro_events.len(), ufc.shadow_refusals);
        format!(
            "{{\"ticks\":100000,\"confirmed_false_clusters\":{confirmed_false},\"unconfirmed_clusters\":{unconfirmed},\"retro_events\":{},\"shadow_refusals\":{}}}",
            ufc.retro_events.len(),
            ufc.shadow_refusals
        )
    };

    // ---------- Scenario 2: injected hidden constraint, 8 seeds ----------
    let mut seed_rows = Vec::new();
    let (mut tp, mut fp) = (0usize, 0usize);
    let mut ticks_to_flag: Vec<u64> = Vec::new();
    for seed in 1..=8u64 {
        let region = (seed as usize * 5 + 3) % REGIONS;
        let mut env = SimEnv::new();
        env.degraded_region = Some(region);
        let mut rng = Rng::new(2000 + seed);
        let mut ufc = Ufc::new(CAL);
        // Calibration phase (ticks 1..=CAL) runs against a clean env; the
        // hidden constraint is injected at onset, tick CAL+1.
        let env_cal = SimEnv::new();
        run_stream(&env_cal, &mut ufc, &mut rng, CAL, 0, &mut |_| {});
        // Injected phase: ticks CAL+1 ..= 30_000.
        let phase_ticks = 25_000u64;
        let mut wrong_ticks_region: Vec<u64> = Vec::new();
        run_stream(&env, &mut ufc, &mut rng, phase_ticks, CAL, &mut |rec| {
            if rec.region == region {
                wrong_ticks_region.push(rec.tick);
            }
        });
        let wrong_total_region = wrong_ticks_region.len() as u64;
        let mut flagged_at: Option<u64> = None;
        for c in &ufc.clusters {
            if c.confirmed && c.region == region {
                tp += 1;
                if flagged_at.is_none() {
                    flagged_at = Some(c.tick - CAL); // ticks since onset
                }
            } else if c.confirmed {
                fp += 1;
            }
        }
        let wrong_before_flag = match flagged_at {
            Some(t) => wrong_ticks_region
                .iter()
                .filter(|&&wt| wt - CAL <= t)
                .count() as u64,
            None => wrong_total_region,
        };
        if let Some(t) = flagged_at {
            ticks_to_flag.push(t);
        }
        let _ = writeln!(log, "injected seed={seed} region={region} flagged_at_phase_tick={flagged_at:?} wrong_in_region={wrong_total_region} clusters={:?}", ufc.clusters.iter().map(|c| (c.tick, c.region, c.confirmed)).collect::<Vec<_>>());
        seed_rows.push(format!(
            "{{\"seed\":{seed},\"region\":{region},\"ticks_to_flag\":{},\"wrong_in_region_total\":{wrong_total_region},\"wrong_before_flag\":{wrong_before_flag}}}",
            flagged_at.map(|t| t.to_string()).unwrap_or_else(|| "null".into())
        ));
    }
    let precision = if tp + fp > 0 {
        tp as f64 / (tp + fp) as f64
    } else {
        0.0
    };
    let median_ttf = {
        let mut v = ticks_to_flag.clone();
        v.sort_unstable();
        if v.is_empty() {
            None
        } else {
            Some(v[v.len() / 2])
        }
    };
    let _ = writeln!(
        log,
        "injected: tp={tp} fp={fp} precision={precision:.3} ticks_to_flag={ticks_to_flag:?}"
    );

    // ---------- Scenario 3: retroactive-refusal trials ----------
    let (mut retro_caught, mut retro_control_events) = (0usize, 0usize);
    for trial in 0..120u64 {
        let injected = trial < 100;
        let target = (trial as usize * 7 + 1) % REGIONS;
        let mut env = SimEnv::new();
        let mut rng = Rng::new(3000 + trial);
        let mut ufc = Ufc::new(25);
        for tick in 1..=600u64 {
            if injected && tick == 301 {
                env.derate[target] = 0.5; // undeclared constraint lands
            }
            let region = if rng.bernoulli(0.3) {
                target
            } else {
                rng.below(REGIONS)
            };
            let demand = if region == target {
                rng.range(5.5, 8.0)
            } else {
                gen_demand(&mut rng)
            };
            let (refused, wrong, quality, latency) = env.execute(region, demand, &mut rng);
            let rec = TickRecord {
                tick,
                region,
                lane: region,
                demand,
                refused,
                wrong,
                quality,
                latency,
            };
            ufc.observe(&rec, &env, &mut rng);
        }
        if injected {
            if ufc.retro_events.iter().any(|e| e.tick > 300) {
                retro_caught += 1;
            }
        } else {
            retro_control_events += ufc.retro_events.len();
        }
    }
    let _ = writeln!(log, "retro: caught={retro_caught}/100 control_events={retro_control_events} (20 control trials)");

    // ---------- Scenario 4: anomalous silence trials ----------
    let (mut silence_events_injected, mut silence_events_control) = (0u64, 0u64);
    for trial in 0..40u64 {
        let injected = trial < 20;
        let target = (trial as usize * 3 + 2) % REGIONS;
        let mut env = SimEnv::new();
        let mut rng = Rng::new(4000 + trial);
        let mut ufc = Ufc::new(1_000);
        for tick in 1..=4_000u64 {
            if injected && tick == 1_001 {
                env.derate[target] = 1.5; // undeclared loosening
            }
            let region = if rng.bernoulli(0.4) {
                target
            } else {
                rng.below(REGIONS)
            };
            let demand = if region == target {
                rng.range(6.0, 13.0)
            } else {
                gen_demand(&mut rng)
            };
            let (refused, wrong, quality, latency) = env.execute(region, demand, &mut rng);
            let rec = TickRecord {
                tick,
                region,
                lane: region,
                demand,
                refused,
                wrong,
                quality,
                latency,
            };
            ufc.observe(&rec, &env, &mut rng);
        }
        if injected {
            silence_events_injected += ufc.shadow_refusals_by_region[target];
        } else {
            silence_events_control += ufc.shadow_refusals;
        }
    }
    let _ = writeln!(log, "silence: shadow_refusals injected trials (target region)={silence_events_injected} control trials (all regions)={silence_events_control}");

    // ---------- Scenario 5: planted workaround loops ----------
    let (mut pos_scores, mut neg_scores) = (Vec::new(), Vec::new());
    for seed in 1..=3u64 {
        let mut rng = Rng::new(5000 + seed);
        for i in 0..400 {
            let planted = i % 2 == 0;
            let lane = rng.below(6);
            let d = rng.range(11.0, 16.0); // refused demand (above CAP)
            let mut window: Vec<TickRecord> = Vec::new();
            let push = |window: &mut Vec<TickRecord>, tick: u64, lane: usize, demand: f64| {
                window.push(TickRecord {
                    tick,
                    region: lane,
                    lane,
                    demand,
                    refused: false,
                    wrong: false,
                    quality: 0.9,
                    latency: 20.0,
                });
            };
            if planted {
                let k = 3 + rng.below(3); // 3..=5 split pieces
                let mut t = 1u64;
                for _ in 0..k {
                    t += 2 + rng.below(4) as u64;
                    let piece = d / k as f64 * rng.range(0.8, 1.2);
                    push(&mut window, 100 + t, lane, piece);
                }
            } else if rng.bernoulli(0.5) {
                // Organic burst: unrelated small requests from the same lane.
                let k = 1 + rng.below(5);
                let mut t = 1u64;
                for _ in 0..k {
                    t += 1 + rng.below(6) as u64;
                    if t > 20 {
                        break;
                    }
                    push(&mut window, 100 + t, lane, rng.range(1.0, 9.0));
                }
            }
            // Background noise from other lanes.
            for _ in 0..rng.below(3) {
                push(
                    &mut window,
                    100 + 1 + rng.below(20) as u64,
                    (lane + 1 + rng.below(5)) % 6,
                    rng.range(1.0, 12.0),
                );
            }
            let score = workaround_score(&window, lane, d, 100);
            if planted {
                pos_scores.push(score);
            } else {
                neg_scores.push(score);
            }
        }
    }
    let w_auc = auc(&pos_scores, &neg_scores);
    let _ = writeln!(
        log,
        "workaround: auc={w_auc:.4} pos={} neg={}",
        pos_scores.len(),
        neg_scores.len()
    );

    // ---------- Verdicts against the pre-stated kill numbers ----------
    let a_flag = ticks_to_flag.len() == 8 && ticks_to_flag.iter().all(|&t| t <= 5_000);
    let a_pass = a_flag && precision >= 0.8 && clean_false_clusters < 5;
    let b_pass = retro_caught >= 81;
    let c_pass = w_auc >= 0.8;
    let _ = writeln!(log, "VERDICTS: (a) residual-cluster pass={a_pass} (b) retro pass={b_pass} (c) workaround pass={c_pass}");

    let _ = write!(
        out,
        concat!(
            "{{\n",
            " \"experiment\": \"ufc-prototype-3b\",\n",
            " \"seed_note\": \"{}\",\n",
            " \"clean_100k\": {},\n",
            " \"injected\": {{\"seeds\": [{}], \"tp_confirmed\": {}, \"fp_confirmed\": {}, \"precision\": {:.4}, \"median_ticks_to_flag\": {}, \"all_flagged_within_5000\": {}}},\n",
            " \"retro_trials\": {{\"caught_of_100\": {}, \"control_events_20_trials\": {}}},\n",
            " \"silence_trials\": {{\"shadow_refusals_injected_target_region_20_trials\": {}, \"shadow_refusals_control_20_trials\": {}}},\n",
            " \"workaround\": {{\"episodes_pos\": {}, \"episodes_neg\": {}, \"auc\": {:.4}}},\n",
            " \"verdicts\": {{\"a_residual_cluster\": \"{}\", \"b_retroactive_refusal\": \"{}\", \"c_workaround_auc\": \"{}\"}}\n",
            "}}\n"
        ),
        js_escape("deterministic xorshift64*; seeds fixed in source (clean 1001, injected 2001..2008, retro 3000.., silence 4000.., workaround 5001..5003)"),
        clean,
        seed_rows.join(", "),
        tp,
        fp,
        precision,
        median_ttf.map(|t| t.to_string()).unwrap_or_else(|| "null".into()),
        a_flag,
        retro_caught,
        retro_control_events,
        silence_events_injected,
        silence_events_control,
        pos_scores.len(),
        neg_scores.len(),
        w_auc,
        if a_pass { "SURVIVES" } else { "KILLED" },
        if b_pass { "SURVIVES" } else { "KILLED" },
        if c_pass { "SURVIVES" } else { "KILLED" },
    );
    eprint!("{log}");
    print!("{out}");
}
