mod common;
use argonaut_engine::{providers::*, storage::*};
use common::Hub;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
};
#[test]
fn sorting_and_custom() {
    let mut p = json!({"models":[{"id":"M","name":"Old"},{"id":"custom","own":true}]});
    let models = catalog(
        &json!({"data":["a/M","M",{"id":"M","max_tokens":8000,"private":true},{"name":"Z"},null]}),
    )
    .unwrap();
    put_models(&mut p, models);
    assert_eq!(
        p["models"],
        json!([{"id":"custom","own":true},{"id":"M","name":"Old","most":8000},{"id":"Z","name":"Z"},{"id":"a/M","name":"a/M"}])
    );
    assert!(catalog(&json!({"bad":[]})).is_err())
}
#[test]
fn versioned_and_stale() {
    let t = tempfile::tempdir().unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    let cfg = t.path().join("cfg/argonaut/config.json");
    store(&cfg,&json!({"providers":[{"type":"anthropic","name":"test","id":"p","url":url,"key":"sk-fixture","models":[]}]})).unwrap();
    let (ready, rx) = mpsc::channel();
    let (go, block) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        for i in 0..4 {
            let (mut sock, _) = server.accept().unwrap();
            let lines: Vec<_> = BufReader::new(&sock)
                .lines()
                .map_while(Result::ok)
                .take_while(|l| !l.is_empty())
                .map(|l| l.to_lowercase())
                .collect();
            assert!(
                lines
                    .iter()
                    .any(|v| v == "authorization: bearer sk-fixture")
            );
            assert!(lines.iter().any(|v| v == "x-api-key: sk-fixture"));
            assert_eq!(
                lines.iter().any(|v| v.starts_with("anthropic-version:")),
                i == 1
            );
            if i == 1 {
                assert!(lines[0].contains("?limit=1000"))
            }
            if i >= 2 {
                assert!(lines[0].contains("/v1/models"))
            }
            if i == 3 {
                ready.send(()).unwrap();
                block.recv().unwrap()
            }
            let (code, body) = if i < 2 {
                ("404 Not Found", "{} ")
            } else {
                ("200 OK", r#"{"data":["group/Model"]}"#)
            };
            write!(
                sock,
                "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap()
        }
    });
    let mut hub = Hub::start(t.path());
    hub.wait("config");
    hub.wait("config");
    let fetch = json!({"do":"fetch","id":"p"});
    hub.send(fetch.clone());
    assert_eq!(hub.wait("checked")["ok"], true);
    assert_eq!(
        read(&cfg).unwrap()["providers"][0]["models"][0]["id"],
        "group/Model"
    );
    hub.send(fetch);
    rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
    hub.send(json!({"do":"provider-drop","id":"p"}));
    assert_eq!(hub.wait("config")["providers"], json!([]));
    go.send(()).unwrap();
    assert_eq!(hub.wait("checked")["ok"], false);
    thread.join().unwrap();
    assert_eq!(read(cfg).unwrap()["providers"], json!([]))
}
#[tokio::test]
async fn redirect_and_refusal() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        for status in ["401 Unauthorized", "302 Found"] {
            let (mut sock, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&sock);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && !line.ends_with("\r\n\r\n") {}
            assert!(!line.contains("x-api-key"));
            let body = r#"{"error":{"message":"bad sk-fixture"}}"#;
            write!(sock,"HTTP/1.1 {status}\r\nLocation: /wrong\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap()
        }
    });
    let p = json!({"type":"openai","url":url,"key":"sk-fixture"});
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    for expected in ["401", "redirects"] {
        let err = listed(&client, &p, false).await.unwrap_err();
        assert!(err.message().contains(expected));
        assert!(!err.message().contains("sk-fixture"))
    }
    thread.join().unwrap()
}
#[test]
fn preserve_unknown_local_metadata() {
    let mut p = json!({"models":[{"id":"org/name","name":"Old","most":4096,"custom":{"tags":[false,0,null]}}]});
    put_models(
        &mut p,
        vec![json!({"id":"org/name","name":"New","most":8192})],
    );
    let m = &p["models"][0];
    assert_eq!(m["custom"]["tags"], json!([false, 0, null]));
    assert_eq!(m["most"], 8192);
    assert_eq!(m["name"], "New")
}

#[test]
fn pricing_requires_an_unambiguous_id_and_explicit_flat_units() {
    let good = json!({"unit":"per_million_tokens","currency":"EUR","input":0,"output":2.25,"cache_read":0.000001});
    let row = |p| catalog(&json!([{"id":"m","pricing":p}])).unwrap().remove(0);
    let m = row(good.clone());
    assert_eq!(m["pricing"]["rates"]["input"], "0");
    assert_eq!(m["pricing"]["rates"]["cache_read"], "0.000001");
    for (field, bad) in [
        ("unit", json!("tokens")),
        ("currency", json!("usd")),
        ("currency", json!("USD/key")),
        ("input", json!(-1)),
        ("output", json!(null)),
        ("cache_write", json!(true)),
        ("cache_read", json!("NaN")),
        ("cache_read", json!("0.0000001")),
        ("cache_read", json!(0.0000001)),
        ("input", json!(1e100)),
        ("tiers", json!([])),
        ("source", json!("private")),
    ] {
        let mut p = good.clone();
        p[field] = bad;
        assert!(row(p).get("pricing").is_none(), "{field}");
    }
    for rows in [
        json!([{"name":"m","pricing":good}]),
        json!([{"id":"m"},{"id":"m","pricing":good}]),
        json!([{"id":"m","pricing":{"currency":"USD","input":1,"output":2}}]),
        json!([{"id":"m","pricing":{"unit":"per_million_tokens","input":1,"output":2}}]),
    ] {
        assert!(catalog(&rows).unwrap()[0].get("pricing").is_none());
    }
}

#[test]
fn pricing_is_private_to_the_exact_fresh_route_and_replaced_on_refresh() {
    use argonaut_engine::generation::Request;
    let mut p =
        json!({"id":"a","type":"openai","key":"sk-fixture","url":"https://invalid.test/v1"});
    let rows = json!([{"id":"org/m","display_name":"same","pricing":{"currency":"EUR","unit":"per_million_tokens","input":2,"output":3}}, {"id":"other","display_name":"same"}]);
    put_models(&mut p, catalog(&rows).unwrap());
    let price = |provider: &serde_json::Value, model: &str| {
        let cfg = json!({"providers":[provider],"aliases":[{"id":"fast","model":format!("{}/{}",provider["id"].as_str().unwrap(),model)}]});
        Request::resolve(&cfg, "alias:fast", false)
            .unwrap()
            .pricing()
    };
    let tariff = price(&p, "org/m").unwrap();
    assert_eq!(tariff["source"], "server_catalog");
    assert_eq!(tariff["fetched"], p["fetched"]);
    assert_eq!(tariff["currency"], "EUR");
    assert!(tariff.get("route").is_none());
    assert!(price(&p, "other").is_none());
    assert!(price(&p, "same").is_none());
    for (k, v) in [
        ("id", json!("b")),
        ("url", json!("https://invalid.test/v2")),
        ("key", json!("other")),
        ("type", json!("anthropic")),
        ("fetched", json!(argonaut_engine::now() - 86401)),
        ("fetched", json!(u64::MAX)),
    ] {
        let mut changed = p.clone();
        changed[k] = v;
        assert!(price(&changed, "org/m").is_none(), "{k}");
    }
    let mut changed = p.clone();
    changed["models"][0]["id"] = json!("new");
    assert!(price(&changed, "new").is_none());
    put_models(&mut p, catalog(&json!(["org/m"])).unwrap());
    assert!(p["models"][0].get("pricing").is_none());
    assert!(price(&p, "org/m").is_none());
}

#[test]
fn receipt_uses_dispatch_catalog_not_the_current_one() {
    use common::server::{Server, answer, send};
    let server = Server::new("anthropic");
    let file = server.root.path().join("cfg/argonaut/config.json");
    let mut cfg = read(&file).unwrap();
    let rows = json!([{"id":"claude-opus-5-6","pricing":{"currency":"EUR","unit":"per_million_tokens","input":2,"output":5,"cache_read":0.5,"cache_write":3}}]);
    put_models(&mut cfg["providers"][0], catalog(&rows).unwrap());
    store(&file, &cfg).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"inspect","seq":1,"chat":"aa","with":["clipboard"]}));
    let partial = h.wait("inspection");
    assert_eq!(partial["partial"], true);
    assert!(partial["context"].get("estimatedInputCost").is_none());
    h.send(json!({"do":"inspect","seq":2,"chat":"aa","text":"hi"}));
    let snap = h.wait("inspection")["context"].clone();
    assert!(snap["estimatedInputCost"].is_string());
    assert!(server.rx.try_recv().is_err());
    let mut reply = answer("test");
    reply["usage"] = json!({"input_tokens":20,"output_tokens":8,"cache_read_input_tokens":10,"cache_creation_input_tokens":5});
    server.json(reply);
    send(&mut h);
    h.wait("message");
    assert!(!server.sent().to_string().contains("pricing"));
    drop(h);
    put_models(
        &mut cfg["providers"][0],
        catalog(&json!(["claude-opus-5-6"])).unwrap(),
    );
    store(&file, &cfg).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"inspect","seq":3,"chat":"aa"}));
    let after = h.wait("inspection");
    assert!(after["context"].get("pricing").is_none());
    let report = &after["usage"];
    assert_eq!(report["run"]["last"]["context"], snap);
    assert_eq!(
        report["conversation"]["cost"],
        json!({"currency":"EUR","source":"server_catalog","amount":"0.0001","savings":"0.00001"})
    );
    assert!(!report.to_string().contains("127.0.0.1"));
    assert!(server.rx.try_recv().is_err());
}
