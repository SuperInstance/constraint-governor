//! Golden test vectors. `tests/vectors/chain-v3.log` and the head below
//! pin the byte layout in `SPEC.md`: an independent verifier must accept
//! this log against this head, and this crate must keep producing it.
//!
//! Regenerate only for a deliberate format change (which also bumps the
//! chain version): `CG_BLESS=1 cargo test --test vectors`.

use constraint_governor::{audit_log, genesis, log_header, ChainHead, Config, Governor};

const GOLDEN: &str = include_str!("vectors/chain-v3.log");
const GENESIS: &str = "82913b3a902c1b65efefe28b123f6f27011c672b4d5679eda5fe897369f43b3d";
const HEAD: &str = "6:ed350f52e4e30f9aa66537834444779b6a69e9dd125daefcb29c255704d7684e";

fn scenario() -> (String, ChainHead, Config) {
    let config = Config::new(vec![1.0, 4.0], vec![0.0, 0.5], 0.1).unwrap();
    let mut g = Governor::from_config(config.clone());
    let mut text = log_header(&config);
    for d in [
        [2.0, 3.0],  // refuse r0, reallocate
        [1.05, 3.1], // refuse r0 inside the deadband, no move
        [0.2, 3.1],  // r0 drops: reallocate
        [0.25, 0.1], // r1 below floor: target the floor, reallocate
        [0.25, 0.4], // quiet
        [-0.0, 9.5], // negative zero, refuse r1, reallocate
    ] {
        text.push_str(&format!("{}\n", g.tick(&d)));
    }
    (text, g.head(), config)
}

#[test]
fn golden_log_is_reproduced_and_verifies() {
    let (text, head, config) = scenario();
    if std::env::var_os("CG_BLESS").is_some() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/chain-v3.log");
        std::fs::write(path, &text).unwrap();
        println!("GENESIS {}\nHEAD {}", genesis(&config), head);
        return;
    }
    assert_eq!(text, GOLDEN, "chain format changed");
    assert_eq!(genesis(&config).to_string(), GENESIS);
    assert_eq!(head.to_string(), HEAD);
    let report = audit_log(GOLDEN, &HEAD.parse().unwrap()).unwrap();
    assert_eq!(report.certificates, 6);
    assert_eq!(report.refusals, 3);
}
