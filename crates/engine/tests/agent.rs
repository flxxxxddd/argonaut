mod common;
use argonaut_engine::{context::*, list, s, storage::*};
use common::server::*;
use serde_json::{Value as V, json};
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
#[test]
fn allow_once_refuse_root_and_queue() {
    let server = Server::new("anthropic");
    let mut hub = server.hub();
    server
        .json(json!({"content":[command("c1",false),command("c2",true)],"stop_reason":"tool_use"}));
    send(&mut hub);
    let part = ask(&hub);
    assert_eq!(part["command"], "printf 'a b'");
    assert_eq!(server.calls(), "");
    hub.send(json!({"do":"allow","chat":"aa","step":"stale","allow":true}));
    hub.send(json!({"do":"trust","chat":"aa","on":true}));
    let root = ask(&hub);
    assert_eq!(root["root"], true);
    assert_eq!(server.calls(), "printf 'a b'\n");
    for (i, text) in ["second", "third"].iter().enumerate() {
        hub.send(json!({"do":"send","chat":"aa","text":text,"followup":true}));
        loop {
            let m = hub.wait("live");
            if list(&m["message"]["queued"]).len() == i + 1 {
                break;
            }
        }
    }
    server.json(answer("ok"));
    for yes in [false, true] {
        hub.send(json!({"do":"allow","chat":"aa","step":root["id"],"allow":yes}))
    }
    hub.wait("sync");
    let done = hub.wait("message");
    assert_eq!(done["message"]["parts"][0]["text"], "ok");
    server.sent();
    let messages = &server.sent()["messages"];
    assert_eq!(
        messages[2]["content"][1]["content"],
        "The user refused this command."
    );
    assert_eq!(messages[3]["content"], "second");
    assert_eq!(messages[4]["content"], "third");
    assert_eq!(server.calls(), "printf 'a b'\n")
}
#[test]
fn limit_and_continuation() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server
        .tx
        .send((
            400,
            "application/json".into(),
            "max_tokens: 64000 > 32000".into(),
        ))
        .unwrap();
    server.events(vec![json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"fixture","signature":"sig"}}),json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":"one"}}),json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}}),json!({"type":"message_stop"})]);
    server.json(answer("two"));
    send(&mut h);
    let m = &h.wait("message")["message"];
    assert_eq!(m["parts"][2]["text"], "two");
    assert_eq!(server.sent()["max_tokens"], 64000);
    assert_eq!(server.sent()["max_tokens"], 32000);
    let last = server.sent();
    assert_eq!(last["messages"][1]["content"][0]["signature"], "sig");
    assert_eq!(last["messages"][2]["content"], CUT)
}
#[test]
fn incomplete_call_and_retry() {
    let server = Server::new("openai");
    let mut h = server.hub();
    server.events(vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c","function":{"name":"run_command","arguments":"{\"command\":"}}]},"finish_reason":"length"}]})]);
    server.events(vec![json!({"choices":[{"delta":{"content":"partial"}}]})]);
    server.json(json!({"choices":[{"message":{"content":"complete"},"finish_reason":"stop"}]}));
    send(&mut h);
    let m = &h.wait("message")["message"];
    assert_eq!(m["halves"], json!([0]));
    assert_eq!(m["parts"][0]["text"], "complete");
    assert_eq!(server.calls(), "");
    server.sent();
    let second = server.sent();
    assert_eq!(second["messages"][3]["content"], CUT_COMMAND);
    assert_eq!(server.sent(), second)
}
#[test]
fn stop_then_edit_retry() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server.json(json!({"content":[command("c1",false)],"stop_reason":"tool_use"}));
    send(&mut h);
    let p = ask(&h);
    h.send(json!({"do":"stop","chat":"aa"}));
    assert_eq!(h.wait("message")["message"]["note"], "stopped");
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    h.send(json!({"do":"open","chat":"aa"}));
    let d = h.wait("dialog");
    server.json(answer("edited"));
    h.send(json!({"do":"edit","chat":"aa","id":d["messages"][0]["id"],"text":"changed"}));
    let m = h.wait("message");
    assert_eq!(m["message"]["parts"][0]["text"], "edited");
    server
        .tx
        .send((
            401,
            "application/json".into(),
            "unauthorized sk-fixture".into(),
        ))
        .unwrap();
    h.send(json!({"do":"retry","chat":"aa","id":m["message"]["id"]}));
    assert!(s(&h.wait("message")["message"]["error"]).contains("401"));
    assert_eq!(server.calls(), "");
    server.sent();
    assert_eq!(server.sent()["messages"][0]["content"], "changed")
}
#[test]
fn quick_and_title() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server.json(answer("fixed"));
    h.send(json!({"do":"quick","act":"fix","text":"a","id":"q"}));
    loop {
        let q = h.wait("quick");
        if q["done"] == true {
            assert_eq!(q["text"], "fixed");
            break;
        }
    }
    assert!(server.sent().get("tools").is_none());
    server.json(answer("hello"));
    server.json(answer("**Short title.**"));
    h.send(json!({"do":"send","chat":"","text":"hi"}));
    let id = h.wait("dialog")["id"].clone();
    h.wait("message");
    loop {
        let chats = h.wait("chats");
        if list(&chats)
            .iter()
            .any(|c| c["id"] == id && c["title"] == "Short title")
        {
            break;
        }
    }
    server.sent();
    assert!(server.sent().get("tools").is_none())
}
#[test]
fn retry_does_not_repeat_tools() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server.json(json!({"content":[command("c1",false)],"stop_reason":"tool_use"}));
    server.events(vec![json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"partial"}})]);
    server
        .tx
        .send((529, "application/json".into(), "busy".into()))
        .unwrap();
    server
        .tx
        .send((502, "application/json".into(), "bad gateway".into()))
        .unwrap();
    server.json(answer("whole"));
    send(&mut h);
    let p = ask(&h);
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    let m = h.wait("message");
    assert_eq!(server.calls(), "printf 'a b'\n");
    assert_eq!(m["message"]["parts"][1]["text"], "whole");
    server.sent();
    let sent = server.sent();
    for _ in 0..3 {
        assert_eq!(server.sent(), sent)
    }
}
#[test]
fn refusal_and_cut_budget() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    for _ in 0..7 {
        server.json(json!({"content":[{"type":"text","text":"one"}],"stop_reason":"max_tokens"}))
    }
    send(&mut h);
    assert_eq!(
        h.wait("message")["message"]["note"],
        "cut off: the answer got too long"
    );
    server.events(vec![json!({"type":"message_delta","delta":{"stop_reason":"refusal","stop_details":{"explanation":"fixture"}}})]);
    send(&mut h);
    assert_eq!(
        h.wait("message")["message"]["error"],
        "the model declined to answer this: fixture"
    )
}
#[test]
fn independent_chats_and_stop_during_backoff() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server.json(json!({"content":[command("c",false)],"stop_reason":"tool_use"}));
    send(&mut h);
    ask(&h);
    server.events(vec![
        json!({"type":"error","error":{"type":"overloaded_error"}}),
    ]);
    h.send(json!({"do":"send","chat":"bb","text":"other"}));
    loop {
        let live = h.wait("live");
        if live["chat"] == "bb" && s(&live["message"]["wait"]).contains("529") {
            break;
        }
    }
    h.send(json!({"do":"stop","chat":"bb"}));
    let m = h.wait("message");
    assert_eq!(m["chat"], "bb");
    assert_eq!(m["message"]["note"], "stopped");
    h.send(json!({"do":"open","chat":"aa"}));
    assert_eq!(h.wait("dialog")["messages"][1]["parts"][0]["state"], "ask");
    assert_eq!(server.calls(), "")
}
#[test]
fn queued_during_final_text() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    send(&mut h);
    for text in ["second", "third"] {
        h.send(json!({"do":"send","chat":"aa","text":text,"followup":true}));
        loop {
            let update = h.wait("live");
            if list(&update["message"]["queued"])
                .last()
                .is_some_and(|m| m["text"] == text)
            {
                break;
            }
        }
    }
    server.json(answer("first"));
    server.json(answer("last"));
    h.wait("sync");
    let m = h.wait("message");
    assert_eq!(m["message"]["parts"][0]["text"], "last");
    server.sent();
    let b = server.sent();
    assert_eq!(b["messages"][2]["content"], "second");
    assert_eq!(b["messages"][3]["content"], "third");
    assert_eq!(b.to_string().matches("second").count(), 1)
}
#[test]
fn cached_limit_resets_on_server_edit() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server
        .tx
        .send((
            400,
            "application/json".into(),
            "max_tokens: 64000 > 16000".into(),
        ))
        .unwrap();
    for _ in 0..2 {
        server.json(answer("ok"));
        send(&mut h);
        h.wait("message");
    }
    assert_eq!(server.sent()["max_tokens"], 64000);
    assert_eq!(server.sent()["max_tokens"], 16000);
    assert_eq!(server.sent()["max_tokens"], 16000);
    let cfg = read(server.root.path().join("cfg/argonaut/config.json")).unwrap();
    let p = &cfg["providers"][0];
    h.send(json!({"do":"provider","id":"a","url":p["url"],"type":"anthropic","key":"replacement-fixture","name":"new"}));
    h.wait("saved");
    server.json(answer("next"));
    send(&mut h);
    h.wait("message");
    assert_eq!(server.sent()["max_tokens"], 64000)
}
#[test]
fn terminate_and_reconnect() {
    use nix::{
        sys::signal::{Signal, kill},
        unistd::Pid,
    };
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server.json(json!({"content":[command("c",false)],"stop_reason":"tool_use"}));
    send(&mut h);
    let p = ask(&h);
    h.send(json!({"do":"send","chat":"aa","text":"later","followup":true}));
    loop {
        let live = h.wait("live");
        if !list(&live["message"]["queued"]).is_empty() {
            break;
        }
    }
    kill(Pid::from_raw(h.child.id() as i32), Signal::SIGTERM).unwrap();
    assert!(h.child.wait().unwrap().success());
    drop(h);
    let mut h = server.hub();
    h.send(json!({"do":"open","chat":"aa"}));
    let m = &h.wait("dialog")["messages"][1];
    assert_eq!(m["cut"], true);
    assert_eq!(m["parts"][0]["state"], "stopped");
    assert_eq!(m["unsent"][0]["text"], "later");
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    drop(h);
    assert_eq!(server.calls(), "")
}
#[cfg(target_os = "linux")]
#[test]
fn stop_during_capture() {
    let server = Server::new("anthropic");
    let bin = server.root.path().join("bin/grim");
    fs::write(&bin, "#!/bin/sh\nprintf '\\211PNGfixture' > \"$1\"\n").unwrap();
    fs::set_permissions(bin, fs::Permissions::from_mode(0o700)).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"send","chat":"","with":["screenshot"],"text":"cancelled"}));
    h.send(json!({"do":"stop","chat":""}));
    assert_eq!(h.wait("shot"), true);
    assert_eq!(h.wait("back")["text"], "cancelled");
    assert_eq!(
        fs::read_dir(server.root.path().join("state/argonaut/files"))
            .unwrap()
            .count(),
        0
    );
    h.send(json!({"do":"open","chat":"aa"}));
    assert_eq!(h.wait("dialog")["messages"], json!([]))
}
#[test]
fn check_and_cancel_quick() {
    let server = Server::new("openai");
    let mut hub = server.hub();
    hub.send(json!({"do":"check","id":null,"type":"openai","url":""}));
    let check = hub.wait("checked");
    assert_eq!(check["id"], "");
    assert_eq!(check["ok"], false);
    assert_eq!(check["text"], "the address is missing");
    hub.send(json!({"do":"quick","id":"first","text":"hello","act":"explain"}));
    hub.send(json!({"do":"quick-stop"}));
    hub.send(json!({"do":"open","chat":"aa"}));
    assert_eq!(hub.wait("dialog")["messages"], json!([]));
    assert_eq!(server.calls(), "")
}
#[test]
fn xvii_read_and_change() {
    let server = Server::new("anthropic");
    let bin = server.root.path().join("bin/xvii");
    fs::write(
        &bin,
        r#"#!/bin/sh
[ "$1" = api ] && [ "$2" = apps ] || exit 5
if [ "$#" = 2 ]; then printf 'list GET /apps none List\ndeploy POST /apps high Deploy\n';exit 0;fi
printf '%s\n' "$@" >> "$HOME/calls"
printf '{"token":"sk-fixture","status":"ok"}'
"#,
    )
    .unwrap();
    fs::set_permissions(bin, fs::Permissions::from_mode(0o700)).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.wait("trusted");
    let tool = |id: &str, op: &str| json!({"type":"tool_use","id":id,"name":"xvii","input":{"service":"apps","operation":op,"params":{"id":"a b"},"why":"fixture"}});
    server.json(json!({"stop_reason":"tool_use","content":[tool("a",""),tool("b","list"),tool("c","deploy")]}));
    server.json(answer("done"));
    send(&mut h);
    let p = ask(&h);
    assert_eq!(p["command"], "xvii api apps deploy 'id=a b'");
    assert_eq!(server.calls(), "api\napps\nlist\nid=a b\n--yes\n");
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":false}));
    h.wait("message");
    server.sent();
    let body = server.sent();
    assert!(body.to_string().contains("(hidden)"));
    assert!(!body.to_string().contains("sk-fixture"));
    assert!(body.to_string().contains("The user refused this command."));
    assert_eq!(server.calls(), "api\napps\nlist\nid=a b\n--yes\n")
}
#[test]
fn stop_running_group() {
    let server = Server::new("anthropic");
    let root = server.root.path();
    fs::write(root.join("bin/bash"),"#!/bin/sh\n( PATH=/usr/bin:/bin sleep 1; echo leaked > \"$HOME/leaked\" ) &\necho started > \"$HOME/started\"\nwait\n").unwrap();
    let mut h = server.hub();
    server.json(json!({"content":[command("c",false)],"stop_reason":"tool_use"}));
    send(&mut h);
    let p = ask(&h);
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    for _ in 0..100 {
        if root.join("started").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!(root.join("started").exists());
    h.send(json!({"do":"stop","chat":"aa"}));
    let m = h.wait("message");
    assert_eq!(m["message"]["parts"][0]["state"], "stopped");
    std::thread::sleep(Duration::from_millis(1150));
    assert!(!root.join("leaked").exists())
}
#[test]
fn exhausted_retries_leave_the_last_incomplete_answer() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    for i in 0..9 {
        server.events(vec![json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":format!("partial {i}")}})])
    }
    send(&mut h);
    let m = h.wait("message");
    assert_eq!(m["message"]["error"], "the answer broke off");
    assert_eq!(m["message"]["parts"][0]["text"], "partial 8");
    assert_eq!(list(&m["message"]["parts"]).len(), 1);
    assert_eq!(server.calls(), "")
}
fn open_text(text: &str, reason: &str) -> V {
    json!({"choices":[{"message":{"content":text},"finish_reason":reason}]})
}
fn open_command(id: &str, raw: &str, reason: V) -> V {
    json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":"run_command","arguments":raw}}]},"finish_reason":reason}]})
}
#[test]
fn refused_requests_are_not_repeated() {
    for status in [401, 403, 429] {
        let server = Server::new("anthropic");
        let mut h = server.hub();
        server
            .tx
            .send((status, "application/json".into(), "no".into()))
            .unwrap();
        send(&mut h);
        let m = h.wait("message");
        assert!(s(&m["message"]["error"]).contains(&status.to_string()));
        assert!(m["message"].get("wait").is_none());
        server.sent();
        assert!(server.rx.try_recv().is_err())
    }
}
#[test]
fn adaptive_limits_preserve_the_next_turn() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    for refusal in [
        "input length and `max_tokens` exceed context limit: 180000 + 64000 > 200000",
        "max_tokens is too large",
    ] {
        let times = if refusal.starts_with("input") { 1 } else { 2 };
        for _ in 0..times {
            server
                .tx
                .send((400, "application/json".into(), refusal.into()))
                .unwrap()
        }
        server.json(answer("ok"));
        send(&mut h);
        assert_eq!(h.wait("message")["message"]["parts"][0]["text"], "ok")
    }
    for n in [64000, 19900, 64000, 32000, 8000] {
        assert_eq!(server.sent()["max_tokens"], n)
    }
    let server = Server::new("anthropic");
    let cfg = server.root.path().join("cfg/argonaut/config.json");
    let mut data = read(&cfg).unwrap();
    data["providers"][0]["models"][0]["most"] = json!(8192);
    store(&cfg, &data).unwrap();
    let mut h = server.hub();
    server.json(answer("ok"));
    send(&mut h);
    h.wait("message");
    assert_eq!(server.sent()["max_tokens"], 8192)
}
#[test]
fn unsigned_thinking_and_openai_continuation() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server.json(
        json!({"content":[{"type":"thinking","thinking":"fixture"}],"stop_reason":"max_tokens"}),
    );
    server.json(answer("two"));
    send(&mut h);
    h.wait("message");
    server.sent();
    assert_eq!(
        server.sent()["messages"][1]["content"],
        json!([{"type":"text","text":"(empty)"}])
    );
    let server = Server::new("openai");
    let mut h = server.hub();
    server.json(open_text("one", "length"));
    server.json(open_text("two", "stop"));
    send(&mut h);
    loop {
        let update = h.wait("live");
        if s(&update["message"]["wait"]).contains("going on") {
            break;
        }
    }
    let m = h.wait("message");
    assert!(m["message"].get("wait").is_none());
    assert!(m["message"].get("note").is_none());
    assert_eq!(m["message"]["parts"][0]["text"], "one");
    assert_eq!(m["message"]["parts"][1]["text"], "two");
    server.sent();
    let sent = server.sent();
    assert_eq!(sent["messages"][3], json!({"role":"user","content":CUT}));
    server.json(open_text("three", "stop"));
    send(&mut h);
    h.wait("message");
    let next = server.sent();
    assert_eq!(next["messages"][3], sent["messages"][3]);
    assert_eq!(next["messages"][4]["content"], "two")
}
#[test]
fn truncated_commands_never_reach_approval() {
    for api in ["anthropic", "openai"] {
        let server = Server::new(api);
        let mut h = server.hub();
        h.send(json!({"do":"trust","chat":"aa","on":true}));
        h.wait("trusted");
        for raw in ["{\"command\":", r#"{"command":"never"}"#] {
            if api == "anthropic" {
                server.events(vec![json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","name":"run_command","id":"c","input":{}}}),json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":raw}}),json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}}),json!({"type":"message_stop"})])
            } else {
                server.events(vec![open_command("c", raw, json!("length"))])
            }
        }
        server.json(if api == "anthropic" {
            answer("ok")
        } else {
            open_text("ok", "stop")
        });
        send(&mut h);
        let done = h.wait("message");
        assert_eq!(done["message"]["halves"], json!([0, 1]));
        assert_eq!(done["message"]["parts"][0]["text"], "ok");
        assert_eq!(server.calls(), "");
        server.sent();
        assert_eq!(
            list(&server.sent()["messages"]).last().unwrap()["content"],
            CUT_COMMAND
        )
    }
}
#[test]
fn broken_command_never_runs() {
    for api in ["anthropic", "openai"] {
        let server = Server::new(api);
        let mut h = server.hub();
        h.send(json!({"do":"trust","chat":"aa","on":true}));
        h.wait("trusted");
        if api == "anthropic" {
            server.events(vec![
                json!({"type":"content_block_start","index":0,"content_block":command("a",false)}),
            ]);
            server.json(answer("ok"))
        } else {
            server.events(vec![open_command("b", r#"{"command":"bad"}"#, V::Null)]);
            server.json(open_text("ok", "stop"))
        }
        send(&mut h);
        let done = h.wait("message");
        assert_eq!(done["message"]["parts"][0]["text"], "ok");
        assert_eq!(server.calls(), "")
    }
}
#[test]
fn openai_follows_a_complete_batch() {
    let server = Server::new("openai");
    let mut h = server.hub();
    server.events(vec![open_command(
        "c",
        r#"{"command":"echo test","why":"test"}"#,
        json!("tool_calls"),
    )]);
    send(&mut h);
    let p = ask(&h);
    for (i, text) in ["second", "third"].iter().enumerate() {
        h.send(json!({"do":"send","chat":"aa","text":text,"followup":true}));
        loop {
            let m = h.wait("live");
            if list(&m["message"]["queued"]).len() == i + 1 {
                break;
            }
        }
    }
    server.json(open_text("last", "stop"));
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    h.wait("sync");
    let m = h.wait("message");
    assert_eq!(m["message"]["parts"][0]["text"], "last");
    assert_eq!(server.calls(), "echo test\n");
    server.sent();
    let request = server.sent();
    let msgs = list(&request["messages"]);
    assert_eq!(msgs[3]["role"], "tool");
    assert_eq!(msgs[4]["content"], "second");
    assert_eq!(msgs[5]["content"], "third");
    assert_eq!(request.to_string().matches("second").count(), 1)
}
#[test]
fn openai_backoff_keeps_tool_evidence() {
    let server = Server::new("openai");
    let mut h = server.hub();
    server.events(vec![open_command(
        "c",
        r#"{"command":"echo test","why":"test"}"#,
        json!("tool_calls"),
    )]);
    server.events(vec![json!({"choices":[{"delta":{"content":"partial"}}]})]);
    for code in [529, 502] {
        server
            .tx
            .send((code, "application/json".into(), "busy".into()))
            .unwrap()
    }
    server.json(open_text("whole", "stop"));
    send(&mut h);
    let p = ask(&h);
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    for phrase in ["broke off", "529", "502"] {
        loop {
            let update = h.wait("live");
            if s(&update["message"]["wait"]).contains(phrase) {
                break;
            }
        }
    }
    let m = h.wait("message");
    assert_eq!(server.calls(), "echo test\n");
    assert_eq!(m["message"]["parts"][1]["text"], "whole");
    assert!(m["message"].get("error").is_none());
    server.sent();
    let sent = server.sent();
    for _ in 0..3 {
        assert_eq!(server.sent(), sent)
    }
}
#[test]
fn error_inside_stream_discards_partial() {
    let server = Server::new("anthropic");
    let mut hub = server.hub();
    server.events(vec![json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"partial"}}),json!({"type":"error","error":{"type":"overloaded_error"}})]);
    server.json(answer("whole"));
    send(&mut hub);
    let m = hub.wait("message");
    assert_eq!(m["message"]["parts"][0]["text"], "whole");
    assert!(m["message"].get("error").is_none());
    assert_eq!(server.sent(), server.sent())
}
#[test]
fn openai_queue_during_final_text() {
    let server = Server::new("openai");
    let mut hub = server.hub();
    send(&mut hub);
    for word in ["second", "third"] {
        hub.send(json!({"do":"send","chat":"aa","text":word,"followup":true}));
        loop {
            let live = hub.wait("live");
            if list(&live["message"]["queued"])
                .last()
                .is_some_and(|v| v["text"] == word)
            {
                break;
            }
        }
    }
    server.json(open_text("first", "stop"));
    server.json(open_text("last", "stop"));
    hub.wait("sync");
    let done = hub.wait("message");
    assert_eq!(done["message"]["parts"][0]["text"], "last");
    server.sent();
    let body = server.sent();
    assert_eq!(body["messages"][3]["content"], "second");
    assert_eq!(body["messages"][4]["content"], "third");
    assert_eq!(body.to_string().matches("second").count(), 1)
}
#[test]
fn usage_survives_reload_without_transcript_or_extra_request() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    let mut reply = answer("private reply");
    reply["usage"] = json!({"input_tokens":123,"output_tokens":5,"cache_read_input_tokens":9,"private":"opaque"});
    server.json(reply);
    send(&mut h);
    let done = h.wait("message");
    assert!(done["message"].get("usage").is_none());
    let wire = server.sent();
    drop(h);
    let mut h = server.hub();
    h.send(json!({"do":"usage","chat":"aa"}));
    let u = h.wait("usage");
    assert_eq!(u["run"]["last"]["context"]["bytes"], wire.to_string().len());
    assert_eq!(u["conversation"]["reported"]["input"], 132);
    assert_eq!(u["conversation"]["reported"]["output"], 5);
    assert!(!u.to_string().contains("private"));
    assert!(!u.to_string().contains("opaque"));
    assert!(server.rx.try_recv().is_err());
}
#[test]
fn inspect_matches_send_without_side_effects() {
    let server = Server::new("openai");
    let mut h = server.hub();
    let path = server.root.path().join("state/argonaut/chats/aa.json");
    let original = fs::read(&path).unwrap();
    h.send(json!({"do":"inspect","seq":4,"chat":"aa","with":["clipboard","screenshot"]}));
    let captures = h.wait("inspection");
    assert_eq!(captures["partial"], true);
    assert_eq!(captures["sources"][1]["status"], "omitted");
    h.send(json!({"do":"inspect","seq":5,"chat":"aa","text":"hi"}));
    let viewed = h.wait("inspection");
    assert_eq!(viewed["seq"], 5);
    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(server.calls(), "");
    server.json(json!({"choices":[{"message":{"content":"yes"},"finish_reason":"stop"}]}));
    send(&mut h);
    h.wait("message");
    assert_eq!(viewed["context"]["bytes"], server.sent().to_string().len());
    h.send(json!({"do":"usage","chat":"aa"}));
    assert_eq!(h.wait("usage")["run"]["last"]["context"], viewed["context"]);
}
#[test]
fn draft_files_are_counted_in_place_and_watched() {
    for api in ["openai", "anthropic"] {
        let server = Server::new(api);
        let root = server.root.path();
        let mut h = server.hub();
        let (text, blob) = (root.join("note.txt"), root.join("blob"));
        // Windows-1251, so a raw read would give another size than Send does.
        fs::write(&text, [0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2]).unwrap();
        fs::write(&blob, [0, 1, 2]).unwrap();
        let draft = json!({"do":"inspect","seq":1,"chat":"aa","text":"hi","files":[text,blob,root.join("gone")]});
        h.send(draft.clone());
        let a = h.wait("inspection");
        let status: Vec<_> = list(&a["sources"])
            .iter()
            .map(|v| s(&v["status"]))
            .collect();
        assert_eq!(status, ["included", "local", "blocked"]);
        assert_eq!(a["partial"], true);
        assert!(!root.join("state/argonaut/files").exists());
        let mut whole = draft;
        whole["files"] = json!([text, blob]);
        h.send(whole.clone());
        let a = h.wait("inspection");
        assert_eq!(a["partial"], false);
        whole["do"] = json!("send");
        server.json(if api == "openai" {
            json!({"choices":[{"message":{"content":"yes"},"finish_reason":"stop"}]})
        } else {
            answer("yes")
        });
        h.send(whole.clone());
        h.wait("message");
        assert_eq!(a["context"]["bytes"], server.sent().to_string().len());
        whole["do"] = json!("inspect");
        h.send(whole);
        assert_eq!(h.wait("inspection")["sources"][0]["draft"], V::Null);
        fs::write(&text, "a longer text").unwrap();
        assert_eq!(h.wait("inspection")["stale"], true)
    }
}
#[test]
fn local_input_limit_is_scoped_and_reversible() {
    let server = Server::new("openai");
    let mut hub = server.hub();
    let inspect = json!({"do":"inspect","seq":1,"chat":"aa","text":"hi"});
    hub.send(inspect.clone());
    let a = hub.wait("inspection");
    assert_eq!(a["context"]["limitSource"], "estimate");
    hub.send(json!({"do":"context-limit","route":a["route"],"input":0}));
    hub.wait("note");
    hub.send(json!({"do":"context-limit","route":a["route"],"input":12000}));
    hub.wait("config");
    hub.send(json!({"do":"context-limit","route":a["route"],"input":1}));
    hub.wait("note");
    hub.send(inspect.clone());
    let b = hub.wait("inspection");
    assert_eq!(b["context"]["limitSource"], "owner");
    assert_eq!(b["context"]["usable"], 11400);
    hub.send(json!({"do":"context-limit","route":b["route"],"input":null}));
    hub.wait("config");
    hub.send(inspect);
    let c = hub.wait("inspection");
    assert_eq!(c["context"]["limitSource"], "estimate");
    assert_eq!(c["context"]["usable"], a["context"]["usable"]);
}
#[test]
fn inspector_respects_the_next_mode_and_lists_only_wire_tools() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    let dir = server.root.path().join("work");
    fs::create_dir(&dir).unwrap();
    h.send(json!({"do":"project","chat":"aa","path":dir}));
    h.wait("project");
    h.send(json!({"do":"inspect","seq":9,"mode":"plan","chat":"aa","text":"hi"}));
    let view = h.wait("inspection");
    assert_eq!(view["mode"], "plan");
    assert!(s(&view["destination"]).starts_with("http://127.0.0.1:"));
    assert!(!view["tools"].to_string().contains("remember"));
    assert!(server.rx.try_recv().is_err());
    server.json(answer("yes"));
    h.send(json!({"do":"send","mode":"plan","chat":"aa","text":"hi"}));
    h.wait("message");
    let wire = server.sent();
    assert_eq!(view["context"]["bytes"], wire.to_string().len());
    let names = |v: &V| {
        list(v)
            .iter()
            .map(|t| t["name"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&view["tools"]), names(&wire["tools"]));
}
