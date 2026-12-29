//! Offline auditor: verify a certificate log against an anchored head.
//!
//! `cargo run --example audit -- LOG_FILE TICK:HASH`
//!
//! Exit status 0 and a one-line report when the chain verifies; exit
//! status 1 and the first failing line otherwise; 2 for usage errors.

use std::process::ExitCode;

use constraint_governor::{audit_log, ChainHead};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, anchor] = args.as_slice() else {
        eprintln!("usage: audit LOG_FILE TICK:HASH");
        return ExitCode::from(2);
    };
    let anchor: ChainHead = match anchor.parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("bad anchor: {e}");
            return ExitCode::from(2);
        }
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    match audit_log(&text, &anchor) {
        Ok(r) => {
            println!(
                "OK {} certificates, head {}, {} refusals, {} reallocations",
                r.certificates, r.head, r.refusals, r.reallocations
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("FAIL {e}");
            ExitCode::from(1)
        }
    }
}
