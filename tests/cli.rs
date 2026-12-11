use std::process::Command;

#[test]
fn main_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_saf3d"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "saf3d 0.6.0\n");
}
