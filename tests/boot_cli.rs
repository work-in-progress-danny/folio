//! `--boot` on the host: a script starting with `hold` simulates a finger held at boot.

use std::process::Command;

fn folio(tag: &str, script: &str) -> i32 {
    let dir = std::env::temp_dir().join(format!("folio-bootcli-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_folio"))
        .args(["--no-png", "--boot", "--root"])
        .arg(&dir)
        .arg("--state-dir")
        .arg(&dir)
        .args(["--script", script])
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    out.status.code().unwrap()
}

#[test]
fn held_finger_exits_42() {
    assert_eq!(folio("hold", "hold"), 42);
}

#[test]
fn no_hold_runs_normally() {
    assert_eq!(folio("tick", "tick"), 0);
}
