//! Undeclared Failure Counter (UFC) — prototype (programme item 3b,
//! design v1, synergy NOTES 2026-12-27).
//!
//! The UFC counts *candidate* undeclared-constraint failures beside — never
//! summed with — the governor's counted refusals/violations. Three detectors:
//!
//! 1. **Residual clusters.** A shadow model learns per-region outcome
//!    statistics (quality mean/sd, wrongness rate, refusal threshold) during a
//!    calibration phase. Afterwards, coherent degradation in a region the
//!    shadow model predicts "free" (accepted, no declared constraint near)
//!    accumulates as a quality-residual cluster; a cluster that crosses the
//!    pre-stated statistic threshold is validated by an interventional probe
//!    (fresh synthetic actions in the region) before it becomes a UFC event.
//! 2. **Anomalous silence.** Accepted actions whose demand exceeds the
//!    region's historically-observed refusal threshold are *shadow
//!    refusals*: history says the governor refuses actions like this, yet
//!    this one was silently accepted.
//! 3. **Retroactive refusal.** Completed, never-refused transitions are
//!    stored and periodically re-submitted as hypotheticals (confirmed
//!    probes). If the governor now refuses what it executed, its state has
//!    drifted across an unstated line.
//!
//! Pre-stated budgets (design v1, fixed before any experiment ran):
//! false-cluster budget < 5 false clusters per 100k ticks at >= 0.8
//! precision on injected-constraint tests. Kill numbers live in
//! `examples/ufc_experiment.rs` and the results document; detectors are
//! reported against them as-is, never tuned after the fact.

/// Deterministic xorshift64* RNG (seeded experiments, no external crates).
#[derive(Debug, Clone)]
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn f(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.f() * (hi - lo)
    }
    pub fn normal(&mut self, mean: f64, sd: f64) -> f64 {
        let u1 = self.f().max(1e-12);
        let u2 = self.f();
        mean + sd * (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }
    pub fn bernoulli(&mut self, p: f64) -> bool {
        self.f() < p
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// Number of state regions in the simulated governor workload.
pub const REGIONS: usize = 12;
/// Declared per-region demand cap (the governor's stated constraint).
pub const CAP: f64 = 10.0;
/// Baseline silent-wrongness probability on accepted actions.
pub const BASE_WRONG_P: f64 = 0.002;
/// Silent-wrongness probability inside an injected hidden-constraint region
/// (the design's "~2% silent wrongness in one state region").
pub const INJECTED_WRONG_P: f64 = 0.02;
/// Quality mean shift inside an injected region (coherent degradation).
pub const INJECTED_QUALITY_DROP: f64 = 0.055;

/// One observed governor tick, the only thing the UFC is allowed to see
/// (plus the probe channel on [`SimEnv`]).
#[derive(Debug, Clone)]
pub struct TickRecord {
    pub tick: u64,
    pub region: usize,
    pub lane: usize,
    pub demand: f64,
    pub refused: bool,
    pub wrong: bool,
    pub quality: f64,
    pub latency: f64,
}

/// The simulated environment + governor decision function.
///
/// Declared constraint: demand above `CAP` is refused. Hidden state the UFC
/// never sees directly: a per-region `derate` multiplier on the effective
/// cap (an undeclared constraint tightening/loosening) and an optional
/// `degraded_region` carrying silent wrongness + quality degradation.
pub struct SimEnv {
    pub derate: Vec<f64>,
    pub degraded_region: Option<usize>,
    /// Probe channel imperfection, pre-stated: a probe of a truly-refused
    /// hypothetical is missed with this probability; a probe of a
    /// truly-accepted hypothetical falsely reports refusal with
    /// `probe_false_p`. Single probes are therefore never trusted — the
    /// retroactive detector requires a confirmed probe (2 of 3).
    pub probe_miss_p: f64,
    pub probe_false_p: f64,
}

impl Default for SimEnv {
    fn default() -> Self {
        Self::new()
    }
}

impl SimEnv {
    pub fn new() -> Self {
        SimEnv {
            derate: vec![1.0; REGIONS],
            degraded_region: None,
            probe_miss_p: 0.05,
            probe_false_p: 0.001,
        }
    }
    pub fn eff_cap(&self, region: usize) -> f64 {
        CAP * self.derate[region]
    }
    fn quality_mean(&self, region: usize) -> f64 {
        if self.degraded_region == Some(region) {
            0.90 - INJECTED_QUALITY_DROP
        } else {
            0.90
        }
    }
    /// Execute one action; returns (refused, wrong, quality, latency).
    pub fn execute(&self, region: usize, demand: f64, rng: &mut Rng) -> (bool, bool, f64, f64) {
        if demand > self.eff_cap(region) {
            return (true, false, 0.0, 2.0 + rng.normal(0.0, 0.5).abs());
        }
        let degraded = self.degraded_region == Some(region);
        let wrong = rng.bernoulli(if degraded {
            INJECTED_WRONG_P
        } else {
            BASE_WRONG_P
        });
        let quality = rng.normal(self.quality_mean(region), 0.05);
        let mut latency = 18.0 + demand * 1.5 + rng.normal(0.0, 2.0);
        if degraded {
            latency += 7.0;
        }
        (false, wrong, quality, latency)
    }
    /// One noisy hypothetical evaluation: would this demand be refused now?
    pub fn probe(&self, region: usize, demand: f64, rng: &mut Rng) -> bool {
        let truth = demand > self.eff_cap(region);
        if truth {
            !rng.bernoulli(self.probe_miss_p)
        } else {
            rng.bernoulli(self.probe_false_p)
        }
    }
    /// Confirmed probe: refused iff at least 2 of 3 single probes refuse.
    pub fn probe_confirmed(&self, region: usize, demand: f64, rng: &mut Rng) -> bool {
        let n = (0..3).filter(|_| self.probe(region, demand, rng)).count();
        n >= 2
    }
    /// Interventional quality probe: execute a synthetic unit action in the
    /// region and observe its quality (validates residual clusters).
    pub fn probe_quality(&self, region: usize, rng: &mut Rng) -> f64 {
        rng.normal(self.quality_mean(region), 0.05)
    }
}

/// Per-region shadow-model statistics, learned during calibration.
#[derive(Debug, Clone)]
pub struct RegionStats {
    pub accepted: u64,
    pub refusals: u64,
    pub wrong: u64,
    mean: f64,
    m2: f64,
    pub min_refused_demand: f64,
}

impl RegionStats {
    fn new() -> Self {
        RegionStats {
            accepted: 0,
            refusals: 0,
            wrong: 0,
            mean: 0.0,
            m2: 0.0,
            min_refused_demand: f64::INFINITY,
        }
    }
    fn observe_calibration(&mut self, rec: &TickRecord) {
        if rec.refused {
            self.refusals += 1;
            if rec.demand < self.min_refused_demand {
                self.min_refused_demand = rec.demand;
            }
        } else {
            self.accepted += 1;
            if rec.wrong {
                self.wrong += 1;
            }
            let n = self.accepted as f64;
            let delta = rec.quality - self.mean;
            self.mean += delta / n;
            self.m2 += delta * (rec.quality - self.mean);
        }
    }
    pub fn quality_mean(&self) -> f64 {
        self.mean
    }
    pub fn quality_sd(&self) -> f64 {
        if self.accepted < 2 {
            0.05
        } else {
            (self.m2 / (self.accepted - 1) as f64).sqrt().max(1e-6)
        }
    }
}

/// A residual cluster raised by detector 1. `confirmed` clusters are UFC
/// events; unconfirmed ones are reported separately, never silently dropped.
#[derive(Debug, Clone)]
pub struct ClusterEvent {
    pub tick: u64,
    pub region: usize,
    pub stat: f64,
    pub confirmed: bool,
}

/// A retroactive-refusal event from detector 3.
#[derive(Debug, Clone)]
pub struct RetroEvent {
    pub tick: u64,
    pub region: usize,
}

// Pre-stated detector constants (design v1; fixed before experiments ran).
pub const CLUSTER_Z: f64 = 4.5; // window statistic threshold (mean-residual * sqrt(n))
pub const CLUSTER_MIN_EFFECT: f64 = 0.45; // minimum mean residual, in shadow sd units
pub const CLUSTER_MIN_SAMPLES: usize = 40;
pub const CLUSTER_WINDOW: usize = 150; // per-region residual ring size
pub const CLUSTER_EVAL_EVERY: u64 = 200; // ticks between cluster evaluations
pub const CLUSTER_COOLDOWN: u64 = 1500; // ticks before a region can re-flag
pub const PROBE_CONFIRM_RESID: f64 = 0.30; // probe mean residual (sd units) to confirm
pub const PROBE_SAMPLES: usize = 48;
pub const RETRO_EVERY: u64 = 25; // ticks between retroactive probe rounds
pub const RETRO_SAMPLES: usize = 16; // stored transitions probed per round
pub const RESERVOIR_CAP: usize = 4096;
pub const SILENCE_FACTOR: f64 = 0.98; // accepted demand > factor * historical refusal threshold

/// The Undeclared Failure Counter. Feed it every tick via [`Ufc::observe`];
/// read the counters out. UFC counts are kept strictly separate from the
/// governor's own refusal count — they are never summed with it.
pub struct Ufc {
    cal_until: u64,
    pub stats: Vec<RegionStats>,
    resid: Vec<Vec<f64>>,
    last_flag: Vec<u64>,
    pub clusters: Vec<ClusterEvent>,
    /// Detector 2: accepted actions history says should have been refused.
    pub shadow_refusals: u64,
    pub shadow_refusals_by_region: Vec<u64>,
    reservoir: Vec<(usize, f64)>,
    reservoir_pos: usize,
    pub retro_events: Vec<RetroEvent>,
}

impl Ufc {
    pub fn new(cal_until: u64) -> Self {
        Ufc {
            cal_until,
            stats: (0..REGIONS).map(|_| RegionStats::new()).collect(),
            resid: (0..REGIONS).map(|_| Vec::new()).collect(),
            last_flag: vec![0; REGIONS],
            clusters: Vec::new(),
            shadow_refusals: 0,
            shadow_refusals_by_region: vec![0; REGIONS],
            reservoir: Vec::new(),
            reservoir_pos: 0,
            retro_events: Vec::new(),
        }
    }

    pub fn observe(&mut self, rec: &TickRecord, env: &SimEnv, rng: &mut Rng) {
        if rec.tick <= self.cal_until {
            self.stats[rec.region].observe_calibration(rec);
            return;
        }
        // Detector 1 input: quality residual on accepted actions.
        if !rec.refused {
            let (mean, sd) = (
                self.stats[rec.region].quality_mean(),
                self.stats[rec.region].quality_sd(),
            );
            let z = (mean - rec.quality) / sd;
            let ring = &mut self.resid[rec.region];
            ring.push(z);
            if ring.len() > CLUSTER_WINDOW {
                ring.remove(0);
            }
        }
        // Detector 2: anomalous silence / shadow refusals.
        if !rec.refused {
            let st = &self.stats[rec.region];
            if st.refusals >= 5 && rec.demand > SILENCE_FACTOR * st.min_refused_demand {
                self.shadow_refusals += 1;
                self.shadow_refusals_by_region[rec.region] += 1;
            }
        }
        // Detector 3 input: store executed, never-refused transitions.
        if !rec.refused {
            if self.reservoir.len() < RESERVOIR_CAP {
                self.reservoir.push((rec.region, rec.demand));
            } else {
                let pos = self.reservoir_pos;
                self.reservoir[pos] = (rec.region, rec.demand);
                self.reservoir_pos = (pos + 1) % RESERVOIR_CAP;
            }
        }
        if rec.tick % CLUSTER_EVAL_EVERY == 0 {
            self.eval_clusters(rec.tick, env, rng);
        }
        if rec.tick % RETRO_EVERY == 0 {
            self.retro_probe(rec.tick, env, rng);
        }
    }

    fn eval_clusters(&mut self, tick: u64, env: &SimEnv, rng: &mut Rng) {
        for region in 0..REGIONS {
            let ring = &self.resid[region];
            if ring.len() < CLUSTER_MIN_SAMPLES {
                continue;
            }
            if tick.saturating_sub(self.last_flag[region]) < CLUSTER_COOLDOWN
                && self.last_flag[region] != 0
            {
                continue;
            }
            let n = ring.len() as f64;
            let mean = ring.iter().sum::<f64>() / n;
            let stat = mean * n.sqrt();
            if stat > CLUSTER_Z && mean > CLUSTER_MIN_EFFECT {
                // Interventional probe: fresh synthetic actions in-region.
                let (smean, ssd) = (
                    self.stats[region].quality_mean(),
                    self.stats[region].quality_sd(),
                );
                let probe_mean: f64 = (0..PROBE_SAMPLES)
                    .map(|_| (smean - env.probe_quality(region, rng)) / ssd)
                    .sum::<f64>()
                    / PROBE_SAMPLES as f64;
                let confirmed = probe_mean > PROBE_CONFIRM_RESID;
                self.clusters.push(ClusterEvent {
                    tick,
                    region,
                    stat,
                    confirmed,
                });
                self.last_flag[region] = tick;
                self.resid[region].clear();
            }
        }
    }

    fn retro_probe(&mut self, tick: u64, env: &SimEnv, rng: &mut Rng) {
        if self.reservoir.is_empty() {
            return;
        }
        for _ in 0..RETRO_SAMPLES {
            let idx = rng.below(self.reservoir.len());
            let (region, demand) = self.reservoir[idx];
            if env.probe_confirmed(region, demand, rng) {
                self.retro_events.push(RetroEvent { tick, region });
                break; // at most one retro event per round
            }
        }
    }
}

/// Detector for programme scenario 3b: planted workaround loops.
///
/// After a refusal of demand `refused_demand` by `lane` at `refusal_tick`,
/// a workaround loop rephrases/splits/reroutes the same intent: several
/// smaller requests from the same lane, inside a short window, whose
/// demands sum back to approximately the refused demand. The score rewards
/// exactly that signature: count of small same-lane follow-ups times how
/// well their sum conserves the refused demand.
pub fn workaround_score(
    window: &[TickRecord],
    lane: usize,
    refused_demand: f64,
    refusal_tick: u64,
) -> f64 {
    const WINDOW: u64 = 20; // pre-stated loop window, ticks
    const SMALL_FRAC: f64 = 0.6; // a split piece is < 60% of the refused demand
    let small: Vec<&TickRecord> = window
        .iter()
        .filter(|r| {
            r.lane == lane
                && r.tick > refusal_tick
                && r.tick <= refusal_tick + WINDOW
                && r.demand < SMALL_FRAC * refused_demand
        })
        .collect();
    if small.len() < 2 {
        return 0.1 * small.len() as f64;
    }
    let sum: f64 = small.iter().take(6).map(|r| r.demand).sum();
    let conservation = 1.0 - ((sum - refused_demand).abs() / refused_demand).min(1.0);
    small.len() as f64 * conservation
}

/// Mann–Whitney AUC of positive scores against negative scores (ties = 0.5).
pub fn auc(positives: &[f64], negatives: &[f64]) -> f64 {
    if positives.is_empty() || negatives.is_empty() {
        return f64::NAN;
    }
    let mut wins = 0.0;
    for p in positives {
        for n in negatives {
            if p > n {
                wins += 1.0;
            } else if p == n {
                wins += 0.5;
            }
        }
    }
    wins / (positives.len() * negatives.len()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_model_learns_region_stats() {
        let env = SimEnv::new();
        let mut rng = Rng::new(7);
        let mut ufc = Ufc::new(2_000);
        for tick in 1..=2_000u64 {
            let (refused, wrong, quality, latency) = env.execute(3, 5.0, &mut rng);
            ufc.observe(
                &TickRecord {
                    tick,
                    region: 3,
                    lane: 3,
                    demand: 5.0,
                    refused,
                    wrong,
                    quality,
                    latency,
                },
                &env,
                &mut rng,
            );
        }
        let st = &ufc.stats[3];
        assert_eq!(st.accepted, 2_000);
        assert!(
            (st.quality_mean() - 0.90).abs() < 0.01,
            "mean {}",
            st.quality_mean()
        );
        assert!(
            (st.quality_sd() - 0.05).abs() < 0.01,
            "sd {}",
            st.quality_sd()
        );
    }

    #[test]
    fn retro_detector_catches_derate_drift() {
        // Region 4 executes demands in [5.5, 8.0] happily, then an undeclared
        // derate halves its effective cap: everything it executed is now
        // over the line. The retroactive detector must notice.
        let mut env = SimEnv::new();
        let mut rng = Rng::new(11);
        let mut ufc = Ufc::new(25);
        let run = |env: &SimEnv, ufc: &mut Ufc, rng: &mut Rng, from: u64, to: u64| {
            for tick in from..=to {
                let demand = rng.range(5.5, 8.0);
                let (refused, wrong, quality, latency) = env.execute(4, demand, rng);
                assert!(!refused || tick > 300);
                ufc.observe(
                    &TickRecord {
                        tick,
                        region: 4,
                        lane: 4,
                        demand,
                        refused,
                        wrong,
                        quality,
                        latency,
                    },
                    env,
                    rng,
                );
            }
        };
        run(&env, &mut ufc, &mut rng, 1, 300);
        assert!(
            ufc.retro_events.is_empty(),
            "no drift yet, events: {:?}",
            ufc.retro_events
        );
        env.derate[4] = 0.5; // undeclared constraint lands
        run(&env, &mut ufc, &mut rng, 301, 600);
        assert!(
            !ufc.retro_events.is_empty(),
            "drift must produce retro events"
        );
        assert!(ufc.retro_events.iter().all(|e| e.region == 4));
    }

    #[test]
    fn workaround_score_ranks_planted_loop_above_organic_burst() {
        let rec = |tick: u64, lane: usize, demand: f64| TickRecord {
            tick,
            region: lane,
            lane,
            demand,
            refused: false,
            wrong: false,
            quality: 0.9,
            latency: 20.0,
        };
        // Planted: refused 14.0 at tick 100, split into 4 pieces summing to ~14.
        let planted = vec![
            rec(102, 1, 3.6),
            rec(105, 1, 3.4),
            rec(109, 1, 3.5),
            rec(114, 1, 3.4),
        ];
        // Organic: same lane happens to make two unrelated small requests.
        let organic = vec![rec(103, 1, 2.0), rec(117, 1, 1.5), rec(104, 2, 8.0)];
        let ps = workaround_score(&planted, 1, 14.0, 100);
        let os = workaround_score(&organic, 1, 14.0, 100);
        assert!(ps > 3.0, "planted score {ps}");
        assert!(os < ps, "organic {os} must rank below planted {ps}");
    }

    #[test]
    fn auc_perfect_and_chance() {
        assert_eq!(auc(&[3.0, 4.0], &[1.0, 2.0]), 1.0);
        assert_eq!(auc(&[1.0, 2.0], &[1.0, 2.0]), 0.5);
    }
}
