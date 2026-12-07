use serde_json::Value;
use std::process::Command;

fn error(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_covit"))
        .args(args)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    report["error"].as_str().unwrap().to_owned()
}

#[test]
fn toolkit_argv_is_accepted_without_opening_a_browser_on_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.flac");
    assert!(
        error(&[
            "--address",
            "covers.musichoarders.xyz",
            "--input",
            missing.to_str().unwrap(),
            "--primary-output",
            "cover",
            "--primary-overwrite",
            "--remote-agent",
            "Riley COV Toolkit",
            "--remote-text",
            "Using COV at https://covers.musichoarders.xyz/",
            "--primary-command",
            "cov embed \"@covit_path@\"",
            "--query-artist",
            "Test",
            "--query-album",
            "Demo",
            "--query-resolution",
            "1000",
            "--query-sources",
            "itunes,deezer"
        ])
        .contains("audio file")
    );
}

#[test]
fn unattended_mode_rejects_picker_only_flags_before_any_network_request() {
    for mode in ["auto", "query"] {
        assert!(
            error(&[
                mode,
                "--artist",
                "Test",
                "--album",
                "Demo",
                "--query-identifier",
                "123456"
            ])
            .contains("pick mode")
        );
    }
}

#[test]
fn private_cov_endpoints_are_not_page_sources() {
    let out = Command::new(env!("CARGO_BIN_EXE_covit"))
        .env("COVIT_PAGE_HOSTS", "covers.musichoarders.xyz")
        .args([
            "query",
            "--artist",
            "Test",
            "--album",
            "Demo",
            "--page",
            "https://covers.musichoarders.xyz/",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["status"],
        "error"
    );
}

#[test]
fn folder_preview_groups_discs_and_skips_covered_albums() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for rel in [
        "Covered/CD1/a.FLAC",
        "Covered/CD2/b.flac",
        "Covered/FRONT.WebP",
        "Plain/01.mp3",
        "Two Discs/CD1/b.flac",
        "Two Discs/CD1/a.flac",
        "Two Discs/Disk 02/c.flac",
        ".hidden/d.mp3",
    ] {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, []).unwrap();
    }
    for args in [vec![], vec!["auto"], vec!["auto", "--input"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_covit"))
            .args(args)
            .arg(&root)
            .arg("--dry-run")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["covered"], 1);
        let rows = report["albums"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["album_dir"], serde_json::json!(root.join("Plain")));
        assert_eq!(
            rows[1]["input"],
            serde_json::json!(root.join("Two Discs/CD1/a.flac"))
        );
        assert_eq!(
            rows[1]["output"],
            serde_json::json!(root.join("Two Discs/cover"))
        );
        assert_eq!(rows[1]["status"], "missing");
    }
}

#[test]
fn folder_run_preserves_existing_cover_without_reading_tags() {
    let dir = tempfile::tempdir().unwrap();
    let cover = dir.path().join("Folder.JPEG");
    std::fs::write(&cover, b"keep me").unwrap();
    std::fs::write(dir.path().join("01.mp3"), b"invalid audio").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_covit"))
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["covered"], 1);
    assert_eq!(report["albums"], serde_json::json!([]));
    assert_eq!(std::fs::read(cover).unwrap(), b"keep me");
}
