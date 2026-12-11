use std::process::Command;

#[test]
fn every_command_fails_as_not_implemented() {
    let output = Command::new(env!("CARGO_BIN_EXE_nsh-firebase"))
        .arg("setup")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("not implemented"));
}
