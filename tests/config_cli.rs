use std::{fs, process::Command};

use framers::preferences::{self, Preferences};

#[test]
fn generate_config_honors_override_and_refuses_to_overwrite() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("nested").join("settings.toml");
    let output = Command::new(env!("CARGO_BIN_EXE_framers"))
        .args(["--gen-config", "--config"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(preferences::load(&path).unwrap(), Preferences::default());
    assert!(String::from_utf8_lossy(&output.stdout).contains("settings.toml"));

    fs::write(&path, "border = 'double'\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_framers"))
        .args(["--config"])
        .arg(&path)
        .arg("--gen-config")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("refusing to overwrite"));
    assert_eq!(fs::read_to_string(path).unwrap(), "border = 'double'\n");
}

#[cfg(unix)]
#[test]
fn generate_config_uses_home_dot_config_even_when_xdg_is_set() {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_framers"))
        .arg("--gen-config")
        .env("HOME", temp.path())
        .env("XDG_CONFIG_HOME", temp.path().join("other-config"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = temp.path().join(".config/framers/config.toml");
    assert!(path.is_file());
    assert_eq!(preferences::load(&path).unwrap(), Preferences::default());
    assert!(
        !temp
            .path()
            .join("other-config/framers/config.toml")
            .exists()
    );
}
