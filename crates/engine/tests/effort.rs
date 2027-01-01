mod common;
use argonaut_engine::{capabilities, generation, list, providers, s, storage::*};
use common::server::*;
use serde_json::{Value as V, json};

fn setup(api: &str, rows: V) -> Server {
    let server = Server::new(api);
    let path = server.root.path().join("cfg/argonaut/config.json");
    let mut cfg = read(&path).unwrap();
    let mut second = cfg["providers"][0].clone();
    second["id"] = json!("b");
    providers::put_models(&mut cfg["providers"][0], providers::catalog(&rows).unwrap());
    // The same model id on another account, with another set of levels.
    providers::put_models(
        &mut second,
        providers::catalog(
            &json!([{"id":"claude-opus-5-6","reasoning":{"control":"enum","values":["turbo"]}}]),
        )
        .unwrap(),
    );
    cfg["providers"].as_array_mut().unwrap().push(second);
    cfg["aliases"] = json!([{"id":"x","name":"x","model":"b/claude-opus-5-6"}]);
    store(&path, &cfg).unwrap();
    server
}
fn levels() -> V {
    json!([{"id":"claude-opus-5-6","capabilities":{"effort":{"supported":true,"max":{"supported":true},"low":{"supported":true},"high":{"supported":true},"xhigh":{"supported":false},"galactic":{"supported":true}}}}])
}
fn reply(api: &str) -> V {
    if api == "openai" {
        json!({"choices":[{"message":{"content":"yes"},"finish_reason":"stop"}]})
    } else {
        answer("yes")
    }
}
fn wire(api: &str, body: &V) -> V {
    if api == "openai" {
        assert!(body.get("output_config").is_none());
        body["reasoning_effort"].clone()
    } else {
        assert!(body.get("reasoning_effort").is_none());
        body["output_config"]["effort"].clone()
    }
}
#[test]
fn catalogs_name_levels_or_stay_silent() {
    let read = |m: V| capabilities::reasoning(&m);
    let r = read(levels()[0].clone()).unwrap();
    assert_eq!(r["values"], json!(["low", "high", "max", "galactic"]));
    assert!(r["default"].is_null());
    for silent in [
        json!({"id":"gpt-6.3"}),
        json!({"reasoning":true}),
        json!({"reasoning":{"control":"enum","values":[]}}),
        json!({"reasoning":{"control":"enum","values":["low",7]}}),
        json!({"reasoning":{"control":"enum","values":["<b>low</b>"]}}),
        json!({"reasoning":{"control":"token_budget","min":0,"max":9}}),
        json!({"reasoning":{"control":"slider"}}),
    ] {
        assert!(read(silent.clone()).is_none(), "{silent}")
    }
    // The way of OpenRouter.
    let routed = json!({"reasoning":{"mandatory":true,"supported_efforts":["max","high","low"],"default_effort":"high"}});
    let routed = read(routed).unwrap();
    assert_eq!(routed["values"], json!(["low", "high", "max"]));
    assert_eq!(routed["default"], "high");
    assert!(read(json!({"reasoning":{"supported_efforts":null}})).is_none());
    let none = json!({"capabilities":{"effort":{"supported":false}}});
    assert_eq!(read(none).unwrap()["status"], "unsupported");
}
#[test]
fn precedence_and_routes_on_the_wire() {
    for api in ["anthropic", "openai"] {
        let server = setup(api, levels());
        let mut h = server.hub();
        h.send(json!({"do":"capabilities","chat":"aa"}));
        assert_eq!(h.wait("effort")["record"]["status"], "supported");
        let turn = |h: &mut common::Hub, extra: V| {
            let mut c = json!({"do":"send","chat":"aa","text":"hi"});
            for (k, v) in extra.as_object().unwrap() {
                c[k] = v.clone()
            }
            server.json(reply(api));
            h.send(c);
            let done = h.wait("message");
            (wire(api, &server.sent()), done["message"]["effort"].clone())
        };
        // Nothing chosen: nothing sent, and no receipt is made up.
        assert_eq!(turn(&mut h, json!({})), (V::Null, V::Null));
        for (scope, value) in [("global", "low"), ("model", "high"), ("chat", "max")] {
            h.send(json!({"do":"effort","chat":"aa","scope":scope,"value":value}));
            assert_eq!(h.wait("effort")["next"]["sent"], value);
            let (sent, receipt) = turn(&mut h, json!({}));
            assert_eq!(sent, value);
            assert_eq!(receipt["from"], scope);
        }
        assert_eq!(turn(&mut h, json!({"effort":"low"})).0, "low");
        assert_eq!(turn(&mut h, json!({})).0, "max");
        // Explicit default stops inheritance, inherit removes the override.
        h.send(json!({"do":"effort","chat":"aa","scope":"chat","value":"default"}));
        assert!(h.wait("effort")["next"]["sent"].is_null());
        assert!(turn(&mut h, json!({})).0.is_null());
        h.send(json!({"do":"effort","chat":"aa","scope":"chat","value":"inherit"}));
        assert_eq!(h.wait("effort")["next"]["sent"], "high");
        h.send(json!({"do":"effort","chat":"aa","scope":"chat","value":"ultra"}));
        h.wait("note");
        // A value this server never named stays off the wire, with the reason shown.
        let (sent, receipt) = turn(&mut h, json!({"effort":"ultra"}));
        assert!(sent.is_null() && receipt["reason"].is_string());
        // The other account has other levels; the global wish does not fit there.
        h.send(json!({"do":"model","chat":"aa","model":"alias:x"}));
        h.wait("config");
        h.send(json!({"do":"capabilities","chat":"aa"}));
        let other = h.wait("effort");
        assert_eq!(other["record"]["values"], json!(["turbo"]));
        assert!(other["next"]["sent"].is_null());
        drop(h);
        let mut h = server.hub();
        h.send(json!({"do":"capabilities","chat":"aa","model":"a/claude-opus-5-6"}));
        assert_eq!(h.wait("effort")["next"]["sent"], "high");
    }
}
#[test]
fn a_silent_server_gets_the_documented_levels() {
    let record = |api: &str, id: &str| {
        capabilities::record(
            &json!({"id":"a","type":api,"url":"http://x"}),
            &json!({"id":id}),
        )
    };
    let opus = record("anthropic", "claude-opus-5-6");
    assert_eq!(
        opus["values"],
        json!(["low", "medium", "high", "xhigh", "max"])
    );
    assert_eq!(
        (&opus["default"], &opus["source"]),
        (&json!("medium"), &json!("documentation"))
    );
    // Not every protocol has a word for no reasoning at all.
    let luna = |api| record(api, "gpt-5.6-luna")["values"][0].clone();
    assert_eq!(
        (luna("openai"), luna("anthropic")),
        (json!("none"), json!("low"))
    );
    // An older model takes tokens, and only its own protocol can say so.
    let haiku = |api| record(api, "claude-haiku-4-5-20251001");
    assert_eq!(haiku("anthropic")["min"], 1024);
    assert_eq!(haiku("openai")["status"], "unsupported");
    assert_eq!(record("openai", "gpt-4o")["status"], "unsupported");
    assert_eq!(record("openai", "my-own")["status"], "unknown");
    assert_eq!(record("openai", "")["control"], "none");

    let server = setup("anthropic", json!([{"id":"claude-opus-5-6"}]));
    let mut h = server.hub();
    h.send(json!({"do":"effort","chat":"aa","scope":"model","value":"xhigh"}));
    assert_eq!(h.wait("effort")["next"]["sent"], "xhigh");
    server.json(answer("yes"));
    send(&mut h);
    h.wait("message");
    assert_eq!(server.sent()["output_config"]["effort"], "xhigh");
}
#[test]
fn an_unknown_model_gets_only_a_level_chosen_by_name() {
    let server = setup("openai", json!([{"id":"own-model"}]));
    let mut h = server.hub();
    let model = "a/own-model";
    h.send(json!({"do":"model","chat":"aa","model":model}));
    h.wait("config");
    h.send(json!({"do":"effort","chat":"aa","model":model,"scope":"global","value":"auto"}));
    let e = h.wait("effort");
    assert_eq!(e["record"]["status"], "unknown");
    assert_eq!(e["record"]["values"], json!(["low", "medium", "high"]));
    assert!(e["next"]["sent"].is_null() && e["next"]["reason"].is_string());
    // It names its levels while refusing one, and they are remembered.
    server
        .tx
        .send((
            400,
            "application/json".into(),
            json!({"error":{"message":"level \"low\" not supported, valid levels: high, max"}})
                .to_string(),
        ))
        .unwrap();
    h.send(json!({"do":"send","chat":"aa","text":"hi","effort":"low"}));
    let done = h.wait("message");
    assert_eq!(server.sent()["reasoning_effort"], "low");
    assert!(s(&done["message"]["error"]).contains("another level"));
    h.send(json!({"do":"capabilities","chat":"aa","model":model}));
    assert_eq!(h.wait("effort")["record"]["values"], json!(["high", "max"]));
    assert!(capabilities::named("effort: low is not supported").is_empty());
}
#[test]
fn refused_levels() {
    for (policy, retried) in [("auto", true), ("high", false)] {
        let server = setup("anthropic", levels());
        let mut h = server.hub();
        h.send(json!({"do":"effort","chat":"aa","scope":"chat","value":policy}));
        h.wait("effort");
        server
            .tx
            .send((
                400,
                "application/json".into(),
                json!({"error":{"message":"output_config.effort: high is not supported"}})
                    .to_string(),
            ))
            .unwrap();
        if retried {
            server.json(answer("yes"))
        }
        send(&mut h);
        let done = h.wait("message");
        assert_eq!(wire("anthropic", &server.sent()), "high");
        assert_eq!(done["message"].get("error").is_none(), retried);
        if retried {
            assert!(wire("anthropic", &server.sent()).is_null());
            assert!(s(&done["message"]["effort"]["reason"]).contains("refused high"))
        } else {
            assert!(s(&done["message"]["error"]).contains("another level"))
        }
        h.send(json!({"do":"capabilities","chat":"aa"}));
        let left = h.wait("effort");
        assert!(!list(&left["record"]["values"]).contains(&json!("high")));
        assert!(server.rx.try_recv().is_err());
    }
}
#[test]
fn an_auth_error_does_not_touch_the_level() {
    let server = setup("anthropic", levels());
    let mut h = server.hub();
    server
        .tx
        .send((
            401,
            "application/json".into(),
            json!({"error":{"message":"bad key, no effort"}}).to_string(),
        ))
        .unwrap();
    h.send(json!({"do":"send","chat":"aa","text":"hi","effort":"high"}));
    h.wait("message");
    h.send(json!({"do":"capabilities","chat":"aa"}));
    assert!(list(&h.wait("effort")["record"]["values"]).contains(&json!("high")));
}
#[test]
fn paid_cache_is_opt_in_and_survives_a_refusal() {
    let server = setup("anthropic", levels());
    let mut h = server.hub();
    let turn = |h: &mut common::Hub| {
        let mut a = answer("yes");
        a["usage"] = json!({"input_tokens":10,"cache_read_input_tokens":90,"cache_creation_input_tokens":5,"output_tokens":1});
        server.json(a);
        h.send(json!({"do":"send","chat":"aa","text":"hi"}));
        h.wait("message");
        server.sent()
    };
    let plain = turn(&mut h);
    assert!(plain.get("cache_control").is_none());
    h.send(json!({"do":"cache","chat":"aa","on":true}));
    assert_eq!(h.wait("effort")["cache"]["on"], true);
    let a = turn(&mut h);
    assert_eq!(a["cache_control"], json!({"type":"ephemeral"}));
    // What went before stays byte for byte, or there is nothing to read back.
    let b = turn(&mut h);
    let plain = |m: &V| {
        let mut m = m.clone();
        if let Some(part) = m["content"].get_mut(0).filter(|p| p["type"] == "text") {
            m["content"] = part["text"].take()
        }
        m
    };
    let bare = |v: &V| list(&v["messages"]).iter().map(plain).collect::<Vec<_>>();
    let prefix = bare(&a);
    assert_eq!(bare(&b)[..prefix.len()], prefix);
    // The last two questions are places to read on from, however long the answer between them was.
    let marked: Vec<bool> = list(&b["messages"])
        .iter()
        .map(|m| m["content"][0]["cache_control"]["type"] == "ephemeral")
        .collect();
    assert_eq!(marked, [false, false, true, false, true]);
    assert_eq!((&a["system"], &a["tools"]), (&b["system"], &b["tools"]));
    h.send(json!({"do":"usage","chat":"aa"}));
    assert_eq!(h.wait("usage")["conversation"]["reported"]["cached"], 270);
    server
        .tx
        .send((
            400,
            "application/json".into(),
            json!({"error":{"message":"cache_control: unknown field"}}).to_string(),
        ))
        .unwrap();
    let refused = turn(&mut h);
    assert!(refused.get("cache_control").is_some());
    assert!(!server.sent().to_string().contains("cache_control"));
    assert!(turn(&mut h).get("cache_control").is_none());
}
#[test]
fn signed_reasoning_of_another_history_is_dropped_once() {
    let server = setup("anthropic", levels());
    let mut h = server.hub();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    server.json(json!({"content":[{"type":"thinking","thinking":"t","signature":"sig"},command("c1", false)],"stop_reason":"tool_use"}));
    server.tx.send((400, "application/json".into(), json!({"error":{"message":"messages.1.content.0: Invalid `signature` in `thinking` block. The block is bound to a different conversation."}}).to_string())).unwrap();
    server.json(answer("yes"));
    send(&mut h);
    let done = h.wait("message");
    assert!(done["message"].get("error").is_none());
    server.sent();
    assert!(server.sent().to_string().contains("\"signature\""));
    let last = server.sent();
    assert!(!last.to_string().contains("\"signature\""));
    // The feature itself was not at fault and stays on.
    assert!(last.get("thinking").is_some());
    assert_eq!(server.calls().lines().count(), 1);
    assert!(!generation::unsign(&mut [
        json!({"role":"user","content":"x"})
    ]));
}
#[test]
fn a_budget_needs_the_right_adapter_fresh_account_and_room_for_an_answer() {
    let rows = json!([{"id":"claude-opus-5-6","max_output_tokens":4096,"reasoning":{"control":"token_budget","min":1024,"max":8000}}]);
    for api in ["openai", "anthropic"] {
        let server = setup(api, rows.clone());
        let mut h = server.hub();
        let caps = |h: &mut common::Hub| {
            h.send(json!({"do":"capabilities","chat":"aa"}));
            h.wait("effort")["record"].clone()
        };
        let record = caps(&mut h);
        assert!(record.get("binding").is_none());
        if api == "openai" {
            assert_eq!(record["status"], "unsupported");
        } else {
            assert_eq!(record["max"], 4095);
        }
        server.json(reply(api));
        h.send(json!({"do":"send","chat":"aa","text":"hi","effort":"2048"}));
        let m = h.wait("message");
        let body = server.sent();
        if api == "openai" {
            assert!(m["message"]["effort"]["sent"].is_null());
            assert!(body.get("reasoning_effort").is_none());
        } else {
            assert_eq!(body["thinking"]["budget_tokens"], 2048);
        }
        drop(h);
        let path = server.root.path().join("cfg/argonaut/config.json");
        let cfg = read(&path).unwrap();
        for (k, v) in [
            ("key", json!("other")),
            ("url", json!("http://127.0.0.1:1")),
        ] {
            let mut changed = cfg.clone();
            changed["providers"][0][k] = v;
            store(&path, &changed).unwrap();
            let mut h = server.hub();
            assert_eq!(caps(&mut h)["source"], "documentation");
        }
        // An old list is marked and still counts.
        let mut old = cfg.clone();
        old["providers"][0]["fetched"] = json!(argonaut_engine::now() - 86401);
        store(&path, &old).unwrap();
        let record = caps(&mut server.hub());
        assert_eq!(record["stale"] == true, api == "anthropic");
        assert_ne!(record["source"], "documentation");
    }
}
