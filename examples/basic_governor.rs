//! Narrated example 1 — governing scarce resources.
//!
//! Run: `cargo run --example basic_governor`
//!
//! Three resources (publish slots, GPU slices, bandwidth units),
//! bursty demand, one governor. Watch: allocations never leave
//! [floor, cap], refusals are counted (not silently clamped away),
//! and reallocations happen only on deadband crossings.
use constraint_governor::Governor;

fn main() {
    let mut g = Governor::new(vec![1.0, 4.0, 21.0], vec![0.0, 0.5, 1.0], 0.5);
    for demand in [[2.0, 3.0, 10.0], [2.0, 3.2, 11.0], [0.5, 9.0, 30.0]] {
        let cert = g.tick(&demand);
        println!(
            "tick {} demand {:?} -> allocation {:?} (refusals so far: {})",
            cert.tick, demand, cert.allocation, cert.refusals_total
        );
        assert_eq!(g.max_constraint_error(), 0.0);
    }
    println!(
        "done: {} reallocations, {} counted refusals, head {}",
        g.reallocations(),
        g.refusals(),
        g.head_hex()
    );
}
