//! Regenerates the README's measured table on your machine.
//!
//! `cargo run --release --example bench [ticks] [seed]`
//!
//! Harness (seeded, deterministic): 3 resources with caps 1 / 4 / 21 and
//! floors 0 / 0.5 / 1; 12 lanes, 4 per resource. Each lane is an on/off
//! burst process (off->on 5%, on->off 20% per tick); an "on" lane demands
//! a uniform 0.25..1.0 of half its resource's cap. Resource demand is the
//! sum of its lanes, so bursts reach twice the cap.
//!
//! Utility of a policy is the demand it serves within the caps,
//! `sum min(alloc, demand, cap)`, divided by what an oracle that
//! reallocates every tick serves, `sum min(max(demand, floor), cap)`
//! clipped to demand. A cap violation is a resource-tick with
//! `alloc > cap`.

use std::hint::black_box;
use std::time::Instant;

use constraint_governor::{Governor, Verifier};

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
}

const CAPS: [f64; 3] = [1.0, 4.0, 21.0];
const FLOORS: [f64; 3] = [0.0, 0.5, 1.0];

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

fn main() {
    let mut args = std::env::args().skip(1);
    let ticks: usize = args.next().map_or(100_000, |s| s.parse().expect("ticks"));
    let seed: u64 = args.next().map_or(42, |s| s.parse().expect("seed"));
    let trace = demand_trace(ticks, seed);
    let best: f64 = trace.iter().map(|d| oracle(d)).sum();

    println!("{ticks} ticks, seed {seed}, 3 resources (caps 1 / 4 / 21), 12 bursty lanes\n");
    println!("| policy | cap violations / {} | utility vs oracle | reallocations | refusals | ns/tick | audit ns/record |", ticks * 3);
    println!("|---|---|---|---|---|---|---|");

    // Unconstrained greedy: allocate demand (raised to the floor), no cap.
    let (mut viol, mut srv) = (0u64, 0.0);
    for d in &trace {
        let a: Vec<f64> = (0..3).map(|r| d[r].max(FLOORS[r])).collect();
        viol += (0..3).filter(|&r| a[r] > CAPS[r]).count() as u64;
        srv += served(&a, d);
    }
    let viol_greedy = viol;
    println!(
        "| unconstrained greedy | {viol} | {:.4} | {ticks} | - | - | - |",
        srv / best
    );

    for deadband in [0.05, 0.1, 0.25, 0.5] {
        let mut g = Governor::new(CAPS.to_vec(), FLOORS.to_vec(), deadband);
        let mut srv = 0.0;
        let mut viol = 0u64;
        let mut certs = Vec::with_capacity(ticks);
        let t0 = Instant::now();
        for d in &trace {
            certs.push(g.tick(d));
        }
        let tick_ns = t0.elapsed().as_nanos() as f64 / ticks as f64;
        for (c, d) in certs.iter().zip(&trace) {
            srv += served(&c.allocation, d);
            viol += (0..3).filter(|&r| c.allocation[r] > CAPS[r]).count() as u64;
        }
        let t1 = Instant::now();
        let mut v = Verifier::new(g.config().clone());
        for c in &certs {
            v.push(c).expect("honest chain verifies");
        }
        let report = black_box(v.finish(&g.head()).expect("anchor matches"));
        let audit_ns = t1.elapsed().as_nanos() as f64 / ticks as f64;
        assert_eq!(
            report.refusals, viol_greedy,
            "refusals = demand-above-cap resource-ticks"
        );
        println!(
            "| governor, deadband {deadband}x cap | {viol} | {:.4} | {} | {} | {tick_ns:.0} | {audit_ns:.0} |",
            srv / best,
            report.reallocations,
            report.refusals
        );
    }
}
