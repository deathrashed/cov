//! Opt in with `cargo test --test live_pick -- --ignored --nocapture` and pick a cover in the browser.
use serde_json::Value;
use std::process::{Command, Stdio};

#[test]
#[ignore = "opens the official COV picker and waits for a human selection"]
fn public_site_returns_a_real_selection() {
    let out = Command::new(env!("CARGO_BIN_EXE_covit"))
        .args([
            "pick",
            "--artist",
            "Portishead",
            "--album",
            "Dummy",
            "--timeout",
            "120",
        ])
        .stderr(Stdio::inherit())
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success(), "{result}");
    assert_eq!(result["status"], "picked");
    assert!(matches!(
        result["pick"]["action"].as_str(),
        Some("primary" | "secondary")
    ));
    assert!(
        result["pick"]["bigCoverUrl"]
            .as_str()
            .unwrap()
            .starts_with("https://")
    );
}
