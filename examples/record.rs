//! Run a governor on a small demand script and write its certificate log.
//!
//! `cargo run --example record -- OUT_LOG`
//!
//! Prints the chain head to anchor. Check the log with
//! `cargo run --example audit -- OUT_LOG <printed head>`.

use std::fmt::Write as _;

use constraint_governor::{log_header, Governor};

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "governor.log".into());
    let mut g = Governor::new(vec![1.0, 4.0, 21.0], vec![0.0, 0.5, 1.0], 0.1);
    let mut log = log_header(g.config());
    for t in 0..1_000u32 {
        let phase = f64::from(t % 97) / 97.0;
        let demand = [1.4 * phase, 4.0 * (1.0 - phase), 30.0 * phase * phase];
        writeln!(log, "{}", g.tick(&demand)).expect("write to String");
    }
    std::fs::write(&path, log).expect("write log");
    println!("wrote {path}");
    println!("anchor this head: {}", g.head());
}
