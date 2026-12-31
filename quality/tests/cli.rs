use std::process::Command;
use tempfile::tempdir;

fn cli(dir: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quality"));
    command.env("QUALITY_HOME", dir);
    command
}

#[test]
fn missing_engine_never_installs() {
    let home = tempdir().unwrap();
    let root = tempdir().unwrap();
    let out = cli(home.path())
        .arg("scan")
        .arg(root.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("quality packs plan")
    );
    assert_eq!(home.path().read_dir().unwrap().count(), 0);
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[test]
fn reports_must_stay_outside_source() {
    let root = tempdir().unwrap();
    let out = cli(&root.path().join("data"))
        .arg("scan")
        .arg(root.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[test]
fn invalid_pack_never_installs() {
    let home = tempdir().unwrap();
    let out = cli(home.path())
        .args(["packs", "install", "../../unknown", "--confirm"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(!home.path().join("packs").exists());
}

#[test]
fn unknown_profile_fails_before_scan() {
    let home = tempdir().unwrap();
    let out = cli(home.path())
        .args(["scan", "--profile", "arbitrary"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(home.path().read_dir().unwrap().count(), 0);
}

#[test]
fn planning_does_not_claim_installation_destination() {
    let parent = tempdir().unwrap();
    let destination = parent.path().join("new");
    let output = cli(&destination.join("data"))
        .args(["packs", "plan", "core"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(!destination.exists());
}
