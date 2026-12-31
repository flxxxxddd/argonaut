use argonaut_engine::{context::Api::*, generation::*, stream::*};
use serde_json::{Value, json};
#[test]
fn sse_boundaries() {
    let data = "data: {\"choices\":[{\"delta\":{\"content\":\"Привет🦀\"}}]}\r\n\r\ndata: {\"choices\":[{\"finish_reason\":\"stop\"}],\ndata: \"usage\":{\"completion_tokens\":4}}\n\ndata: [DONE]\n\n";
    for width in 1..data.len() {
        let mut frames = Frames::default();
        let mut d = Decoder::default();
        for piece in data.as_bytes().chunks(width) {
            frames
                .push(piece, |e| d.feed(OpenAI, e, false, &mut |_, _, _| {}))
                .unwrap()
        }
        let a = d.finish(OpenAI).unwrap();
        assert_eq!(a.said["content"], "Привет🦀");
        assert_eq!(a.usage["completion_tokens"], 4)
    }
    assert!(
        Frames::default()
            .push(b"data: {oops\n\n", |_| Ok(()))
            .is_err()
    )
}
#[test]
fn signed_and_truncated() {
    for signature in ["signed", ""] {
        let mut d = Decoder::default();
        d.feed(Anthropic,json!({"content":[{"type":"thinking","signature":signature,"thinking":"fixture"},{"type":"text","text":"ok"},{"type":"tool_use","id":"a","name":"run_command","input":{"command":"false"}}],"stop_reason":"max_tokens"}),true,&mut |_,_,_|{}).unwrap();
        let a = d.finish(Anthropic).unwrap();
        assert!(a.calls.is_empty());
        assert_eq!(a.why, "length-command");
        assert_eq!(
            a.said["content"].as_array().unwrap().len(),
            if signature.is_empty() { 1 } else { 2 }
        )
    }
}
#[test]
fn mixed_and_broken() {
    for (end, tail, good) in [
        ("tool_calls", "}", true),
        ("tool_calls", "", false),
        ("", "}", false),
        ("length", "", false),
    ] {
        let mut d = Decoder::default();
        for e in [
            json!({"choices":[{"delta":{"tool_calls":[{"index":1,"id":"a","function":{"name":"xvii","arguments":"{}"}},{"index":0,"id":"b","function":{"name":"run_command","arguments":"{\"command\":\"true\""}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":tail}}]},"finish_reason":end}]}),
        ] {
            d.feed(OpenAI, e, false, &mut |_, _, _| {}).unwrap()
        }
        let result = d.finish(OpenAI);
        if good {
            let a = result.unwrap();
            assert_eq!(a.calls.len(), 2);
            assert_eq!(a.calls[0].args["command"], "true");
            assert_eq!(a.calls[1].name, "xvii")
        } else {
            assert!(result.is_err() || result.unwrap().calls.is_empty())
        }
    }
}
#[test]
fn limits_and_bodies() {
    assert_eq!(
        shorter(
            64000,
            "input length and `max_tokens` exceed context limit: 180000 + 64000 > 200000"
        ),
        (19900, false)
    );
    assert_eq!(shorter(64000, "max_tokens: 64000 > 32,000"), (32000, true));
    assert_eq!(shorter(32000, "max_tokens is too large"), (8000, true));
    let mut cfg: Value = serde_json::from_str(include_str!("fixtures/config.json")).unwrap();
    let r = Request::resolve(&cfg, "alias:fast", true).unwrap();
    assert_eq!(r.max(), 4096);
    let (path, b) = r.body(vec![], r.max(), true);
    assert_eq!(path, "/chat/completions");
    assert_eq!(b["tools"][1]["function"]["name"], "xvii");
    assert!(b.get("max_tokens").is_none());
    cfg["providers"][0]["type"] = json!("anthropic");
    let r = Request::resolve(&cfg, "a/claude-opus-5-6", true).unwrap();
    let (path, b) = r.body(vec![], r.max(), false);
    assert_eq!(path, "/messages");
    assert_eq!(b["thinking"]["type"], "adaptive");
    assert_eq!(b["max_tokens"], 64000);
    assert_eq!(b["tools"].as_array().unwrap().len(), 1)
}
