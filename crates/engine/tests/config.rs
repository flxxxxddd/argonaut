use argonaut_engine::{config::*, storage::*};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};
fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/config.json")).unwrap()
}
#[test]
fn route() {
    let mut cfg = fixture();
    assert_eq!(resolve(&cfg, "alias:fast").unwrap().1, "org/team/M");
    assert_eq!(
        tidy(" 127.0.0.1:1/v1/chat/completions/ "),
        "http://127.0.0.1:1/v1"
    );
    assert_eq!(tidy("example.org/models"), "https://example.org");
    assert!(resolve(&cfg, "alias:none").is_err());
    for op in ["image", "look", "star"] {
        change(&mut cfg, &json!({"do":op,"model":"a/org/team/M","on":true})).unwrap();
    }
    change(&mut cfg, &json!({"do":"provider-drop","id":"a"})).unwrap();
    assert_eq!(cfg["stars"], json!([]));
    assert_eq!(cfg["aliases"][0]["model"], "");
    assert_eq!(cfg["look"], "");
    assert_eq!(cfg["image"], "")
}
#[test]
fn cli() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("cfg/argonaut/config.json");
    store(&path, &fixture()).unwrap();
    let run = |mode: &str, data: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_argonaut-engine"))
            .env_clear()
            .env("HOME", t.path())
            .env("XDG_CONFIG_HOME", t.path().join("cfg"))
            .env("XDG_STATE_HOME", t.path().join("state"))
            .env("XDG_RUNTIME_DIR", t.path().join("run"))
            .env("TEST_LOCAL_KEY", "local-fake")
            .arg(mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(data.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(run("models", ""), "Local: org/team/M\n");
    let result = run(
        "serve",
        r#"bad
{"do":"provider","id":"a","name":"Renamed","type":"openai","url":"localhost:1234","key":""}
{"do":"model-add","id":"a","model":"custom"}
{"do":"star","on":true,"model":"a/custom"}
{"do":"alias","id":"fast","model":"a/custom"}
"#,
    );
    for secret in ["never-expose", "local-fake", "TEST_LOCAL_KEY"] {
        assert!(!result.contains(secret))
    }
    let rows: Vec<Value> = result
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(rows.contains(&json!({"saved":"a"})));
    assert_eq!(rows[0]["config"]["providers"][0]["session"], true);
    let data = read(&path).unwrap();
    assert_eq!(data["extra"], fixture()["extra"]);
    assert_eq!(data["providers"][0]["key"], "{env:TEST_LOCAL_KEY}");
    assert_eq!(resolve(&data, "alias:fast").unwrap().1, "custom");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(run("models", ""), "Renamed: custom\nRenamed: org/team/M\n");
    fs::write(&path, "broken").unwrap();
    assert_eq!(run("models", ""), "\n");
    assert!(
        fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .any(|e| fs::read(e.path()).unwrap() == b"broken")
    )
}
