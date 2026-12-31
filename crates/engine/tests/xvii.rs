mod common;
use argonaut_engine::storage::*;
use common::Hub;
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
};
#[test]
fn plugin_and_account() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let script = r#"#!/bin/sh
[ "$1" = api ] && [ "$2" = ai ] && [ "$NO_COLOR" = 1 ] || exit 5
printf '%s\n' "$3" >> "$HOME/log"
case "$3" in
 me) printf '%s\n' '{"user":{"name":"test"},"url":"GATEWAY"}' ;;
 list_keys) if [ -f "$HOME/made" ];then echo '{"items":[{"prefix":"sk-fix","disabled":false}]}';else echo '[]';fi ;;
 create_key) [ "$5" = personal=true ] && [ "$6" = --yes ] || exit 4; echo yes > "$HOME/made"; echo '{"secret":"sk-fixture"}' ;;
 *) exit 2 ;;
esac
"#;
    fs::create_dir_all(root.join("bin")).unwrap();
    let bin = root.join("bin/xvii");
    fs::write(&bin, script.replace("GATEWAY", &url)).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir_all(root.join("cfg/quickshell/shell/plugins/xvii")).unwrap();
    let cfg = root.join("cfg/argonaut/config.json");
    let mut hub = Hub::start(root);
    hub.wait("config");
    let first = hub.wait("config");
    assert_eq!(first["xvii"]["off"], "");
    assert!(!root.join("made").exists());
    let copy = cfg.clone();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        assert_eq!(read(copy).unwrap()["xvii_made"]["key"], "sk-fixture");
        let request: Vec<_> = BufReader::new(&sock)
            .lines()
            .map_while(Result::ok)
            .take_while(|l| !l.is_empty())
            .collect();
        assert!(request[0].starts_with("GET /v1/models "));
        assert!(!request.iter().any(|l| l.contains("anthropic-version")));
        write!(
            sock,
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n[\"A\",\"gpt-6.1-sol\"]"
        )
        .unwrap()
    });
    hub.send(json!({"do":"xvii","add":true}));
    hub.wait("config");
    let ready = hub.wait("config");
    assert_eq!(ready["model"], "xvii/gpt-6.1-sol");
    assert!(ready.get("xvii_made").is_none());
    server.join().unwrap();
    hub.send(json!({"do":"provider-drop","id":"xvii"}));
    assert_eq!(hub.wait("config")["xvii"]["dropped"], true);
    drop(hub);
    assert_eq!(
        fs::read_to_string(root.join("log"))
            .unwrap()
            .matches("create_key")
            .count(),
        1
    )
}
#[test]
fn off_and_signed_out() {
    let root = tempfile::tempdir().unwrap();
    // The desktop shell is there, and its switch is off.
    fs::create_dir_all(root.path().join("cfg/quickshell/shell")).unwrap();
    let mut hub = Hub::start(root.path());
    hub.wait("config");
    assert_eq!(hub.wait("config")["xvii"]["off"], "the xvii plugin is off");
    fs::create_dir_all(root.path().join("cfg/quickshell/shell/plugins/xvii")).unwrap();
    fs::create_dir_all(root.path().join("bin")).unwrap();
    let bin = root.path().join("bin/xvii");
    fs::write(&bin, "#!/bin/sh\necho '401 sk-fixture' >&2; exit 1\n").unwrap();
    fs::set_permissions(bin, fs::Permissions::from_mode(0o700)).unwrap();
    hub.send(json!({"do":"xvii"}));
    assert_eq!(hub.wait("config")["xvii"]["off"], "signed out of xvii")
}
