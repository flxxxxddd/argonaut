use argonaut_engine::{remove, storage::store};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn legacy_events() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let mut cfg: Value = serde_json::from_str(include_str!("fixtures/config.json")).unwrap();
    remove(&mut cfg, "extra");
    remove(&mut cfg, "xvii_made");
    remove(&mut cfg["providers"][0], "future");
    // what the look at the platform finds here too, so it changes nothing whenever it ends
    cfg["xvii"] = json!({"off":"the xvii program is not installed"});
    store(&root.join("cfg/argonaut/config.json"), &cfg).unwrap();
    store(
        &root.join("state/argonaut/chats/aa.json"),
        &serde_json::from_str::<serde_json::Value>(include_str!("fixtures/chat.json")).unwrap(),
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_argonaut-engine"))
        .env_clear()
        .env("HOME", root)
        .env("PATH", root.join("bin"))
        .env("XDG_CONFIG_HOME", root.join("cfg"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_RUNTIME_DIR", root.join("run"))
        .env("XDG_SESSION_ID", "fixture")
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(include_bytes!("fixtures/commands.jsonl"))
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let parse = |data: &str| {
        data.lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        parse(&String::from_utf8(result.stdout).unwrap()),
        parse(include_str!("fixtures/golden.jsonl"))
    )
}
