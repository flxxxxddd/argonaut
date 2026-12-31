mod common;
use argonaut_engine::{compact, context::Api, generation::Request, list, s, storage::*};
use common::server::*;
use serde_json::{Value as V, json};
use std::fs;

fn tool(id: &str, command: &str, state: &str, code: V, told: String) -> V {
    json!({"type":"tool","id":id,"call":format!("call-{id}"),"step":0,"command":command,"why":"","root":false,"state":state,"code":code,"output":told,"told":told})
}
fn chat(turns: usize, size: usize) -> V {
    let mut messages = vec![];
    for i in 0..turns {
        messages.push(json!({"id":format!("u{i}"),"role":"user","text":format!("request {i}"),"files":[{"name":"gone.txt","kind":"text","path":"/nonexistent/gone.txt"}]}));
        messages.push(json!({"id":format!("a{i}"),"role":"assistant","took":1,"parts":[
            tool(&format!("d{i}"), &format!("cat {i}"), "done", json!(0), "x".repeat(size)),
            tool(&format!("e{i}"), &format!("rm {i}"), "refused", V::Null, "The user refused this command.".into()),
            {"type":"text","step":1,"text":format!("answer {i}")}]}))
    }
    json!({"id":"aa","title":"t","named":true,"model":"a/claude-opus-5-6","updated":1,"messages":messages})
}
fn setup(api: &str, chat: &V, input: Option<u64>) -> Server {
    let server = Server::new(api);
    let root = server.root.path();
    store(&root.join("state/argonaut/chats/aa.json"), chat).unwrap();
    let path = root.join("cfg/argonaut/config.json");
    let mut cfg = read(&path).unwrap();
    cfg["agent"]["compact"] = json!("local");
    if let Some(n) = input {
        cfg["providers"][0]["models"][0]["limits"] = json!({"input":n})
    }
    store(&path, &cfg).unwrap();
    server
}
/// The same with a quick model that retells.
fn told(api: &str, chat: &V, input: u64) -> Server {
    let server = setup(api, chat, Some(input));
    let path = server.root.path().join("cfg/argonaut/config.json");
    let mut cfg = read(&path).unwrap();
    cfg["agent"]["compact"] = json!("auto");
    cfg["aliases"] = json!([{"id":"fast","name":"fast","model":"a/quick"}]);
    cfg["providers"][0]["models"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"quick","name":"quick","limits":{"input":100000}}));
    store(&path, &cfg).unwrap();
    server
}
const TALE: &str = "## Goal\nBuild the shell.\n## Decisions\nThe port is 8080.\n## State\nThe tests pass.\n## Open\nThe panel.\n## Facts\n~/src/panel.qml";
fn says(api: &str, text: &str) -> V {
    if api == "openai" {
        json!({"choices":[{"message":{"content":text},"finish_reason":"stop"}]})
    } else {
        answer(text)
    }
}
fn wordy(turns: usize) -> V {
    let mut c = chat(turns, 10);
    for i in 0..turns {
        c["messages"][i * 2]["text"] = json!(format!("request {i} {}", "w".repeat(6000)))
    }
    c
}
fn stored(server: &Server) -> V {
    read(server.root.path().join("state/argonaut/chats/aa.json")).unwrap()
}
fn reply(api: &str) -> V {
    if api == "openai" {
        json!({"choices":[{"message":{"content":"yes"},"finish_reason":"stop"}]})
    } else {
        answer("yes")
    }
}
/// Every call has its result right after it, whatever was folded.
fn paired(api: &str, body: &V) {
    let messages = list(&body["messages"]);
    for (i, m) in messages.iter().enumerate() {
        let mut calls: Vec<_> = list(&m["tool_calls"]).iter().map(|c| s(&c["id"])).collect();
        calls.extend(
            list(&m["content"])
                .iter()
                .filter(|p| p["type"] == "tool_use")
                .map(|p| s(&p["id"])),
        );
        let results: Vec<_> = if api == "openai" {
            messages[i + 1..]
                .iter()
                .take(calls.len())
                .map(|m| s(&m["tool_call_id"]))
                .collect()
        } else if calls.is_empty() {
            vec![]
        } else {
            list(&messages[i + 1]["content"])
                .iter()
                .map(|p| s(&p["tool_use_id"]))
                .collect()
        };
        assert_eq!(calls, results)
    }
}
async fn load(server: &Server, chat: &V, text: &str) -> u64 {
    let cfg = read(server.root.path().join("cfg/argonaut/config.json")).unwrap();
    let mut r = Request::resolve(&cfg, "a/claude-opus-5-6", true).unwrap();
    r.view = chat["view"].clone();
    let mut messages = list(&chat["messages"]).to_vec();
    messages.push(json!({"role":"user","text":text}));
    let snap = r.snapshot(&messages, &[], r.max(), false).await.unwrap();
    compact::load(&snap.report)
}
#[tokio::test]
async fn thresholds_choose_the_mildest_step() {
    // Large results are cut first; only a chat made of text needs a fold.
    for (api, wordy) in [
        ("anthropic", false),
        ("openai", false),
        ("anthropic", true),
        ("openai", true),
    ] {
        let chat = if wordy { self::wordy(6) } else { chat(6, 6000) };
        let probe = setup(api, &chat, None);
        let size = load(&probe, &chat, "hi").await;
        drop(probe);
        // Usable is 95% of the limit, see the safety margin.
        for percent in [69, 75, 85, 95, 140] {
            let level = match (percent, wordy) {
                (69, _) | (75, true) => 0,
                (_, false) => 1,
                _ => 2,
            };
            let limit = size * 10000 / percent / 95 + 2;
            let server = setup(api, &chat, Some(limit));
            let mut h = server.hub();
            server.json(reply(api));
            send(&mut h);
            let done = h.wait("message");
            assert!(done["message"].get("error").is_none(), "{percent} {done}");
            let body = server.sent();
            paired(api, &body);
            let view = stored(&server)["view"].clone();
            let text = body.to_string();
            match level {
                0 => assert!(view.is_null()),
                1 => {
                    assert!(list(&view["covered"]).is_empty());
                    assert!(view["results"].get("d0").is_some());
                    assert!(text.contains("left out by the shell") || text.contains("same output"))
                }
                _ => {
                    assert!(text.contains("without a model"));
                    // Refusals outlive the fold, the last full turn stays as it was.
                    assert!(text.contains("Refused by the user") && text.contains("rm 0"));
                    assert!(text.contains("request 5"))
                }
            }
            if level > 0 {
                assert!(view["after"].as_u64() < view["before"].as_u64());
                assert!(
                    compact::load(&json!({"floor":view["after"]})) * 100 / (limit * 95 / 100) < 80
                );
            }
            assert_eq!(
                compact::hash(&json!(
                    stored(&server)["messages"].as_array().unwrap()[..12]
                )),
                compact::hash(&chat["messages"])
            );
            assert_eq!(server.calls(), "");
        }
    }
}
#[test]
fn a_question_that_cannot_fit_is_not_sent() {
    let server = setup("anthropic", &chat(2, 10), Some(2500));
    let mut h = server.hub();
    h.send(json!({"do":"send","chat":"aa","text":"y".repeat(20000)}));
    let done = h.wait("message");
    let error = s(&done["message"]["error"]);
    assert!(error.contains("Nothing was sent") && error.contains("your last message"));
    assert!(server.rx.try_recv().is_err());
    // Nothing is lost: the question is in the chat and can be retried.
    assert_eq!(s(&stored(&server)["messages"][4]["text"]).len(), 20000)
}
#[test]
fn overflow_rebuilds_once_and_repeats_no_command() {
    for api in ["anthropic", "openai"] {
        for again in [false, true] {
            // No known limit: only the server can say that it is too much.
            let server = setup(api, &chat(5, 6000), None);
            let mut h = server.hub();
            h.send(json!({"do":"trust","chat":"aa","on":true}));
            let args = json!({"command":"make it","why":"w"});
            server.json(if api == "openai" {
                json!({"choices":[{"message":{"tool_calls":[{"id":"c1","type":"function","function":{"name":"run_command","arguments":args.to_string()}}]},"finish_reason":"tool_calls"}]})
            } else {
                json!({"content":[{"type":"tool_use","id":"c1","name":"run_command","input":args}],"stop_reason":"tool_use"})
            });
            let refuse = || {
                server
                    .tx
                    .send((400, "application/json".into(), json!({"error":{"message":"This model's maximum context length is 9000 tokens"}}).to_string()))
                    .unwrap()
            };
            refuse();
            if again {
                refuse()
            } else {
                server.json(reply(api))
            }
            send(&mut h);
            let done = h.wait("message");
            server.sent();
            let (full, small) = (server.sent(), server.sent());
            assert!(small.to_string().len() * 2 < full.to_string().len());
            paired(api, &small);
            assert_eq!(server.calls(), "make it\n");
            assert_eq!(done["message"].get("error").is_some(), again);
            assert!(server.rx.try_recv().is_err());
        }
    }
}
#[test]
fn preview_apply_undo_and_edit() {
    let original = chat(5, 6000);
    let server = setup("anthropic", &original, None);
    let mut h = server.hub();
    h.send(json!({"do":"compact","chat":"aa","keep":"the port is 8080"}));
    let offer = h.wait("compaction");
    assert_eq!(offer["paid"], false);
    assert!(s(&offer["digest"]).contains("the port is 8080"));
    assert_eq!(stored(&server), original);
    h.send(json!({"do":"compact-apply","chat":"aa","id":"other"}));
    assert!(h.wait("compaction")["error"].is_string());
    h.send(json!({"do":"compact","chat":"aa","keep":"the port is 8080"}));
    let offer = h.wait("compaction");
    h.send(json!({"do":"compact-apply","chat":"aa","id":offer["id"]}));
    assert_eq!(h.wait("compacted")["view"]["id"], offer["id"]);
    drop(h);
    // The view is used after a restart, and the chat itself is as it was.
    let mut h = server.hub();
    assert_eq!(stored(&server)["messages"], original["messages"]);
    h.send(json!({"do":"inspect","seq":1,"chat":"aa","text":"hi"}));
    let seen = h.wait("inspection");
    assert_eq!(seen["view"]["id"], offer["id"]);
    assert!(
        list(&seen["sources"])
            .iter()
            .any(|v| v["status"] == "omitted" && s(&v["reason"]).contains("shortened"))
    );
    server.json(answer("yes"));
    send(&mut h);
    h.wait("message");
    let body = server.sent();
    assert_eq!(seen["context"]["bytes"], body.to_string().len());
    assert!(body.to_string().contains("the port is 8080"));
    h.send(json!({"do":"compact-undo","chat":"aa"}));
    assert!(h.wait("compacted")["view"].is_null());
    assert!(stored(&server).get("view").is_none());
    // An edit inside the folded part takes the view away.
    h.send(json!({"do":"compact","chat":"aa"}));
    let offer = h.wait("compaction");
    h.send(json!({"do":"compact-apply","chat":"aa","id":offer["id"]}));
    h.wait("compacted");
    server.json(answer("yes"));
    h.send(json!({"do":"edit","chat":"aa","id":"u1","text":"another"}));
    h.wait("message");
    assert!(stored(&server).get("view").is_none());
    assert!(!server.sent().to_string().contains("without a model"));
}
#[test]
fn manual_mode_shortens_nothing() {
    let server = setup("anthropic", &chat(6, 6000), Some(9000));
    let mut h = server.hub();
    h.send(json!({"do":"compact-mode","mode":"else"}));
    assert!(s(&h.wait("note")).contains("local"));
    h.send(json!({"do":"compact-mode","mode":"manual"}));
    assert_eq!(h.wait("compact"), "manual");
    send(&mut h);
    assert!(h.wait("message")["message"]["error"].is_string());
    assert!(stored(&server).get("view").is_none());
    assert!(server.rx.try_recv().is_err())
}
#[test]
fn old_results_of_the_same_answer_are_trimmed() {
    let big = "z".repeat(9000);
    let mut a = vec![
        json!({"role":"assistant","content":[{"type":"thinking","thinking":"t","signature":"sig"},{"type":"tool_use","id":"1"}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"1","content":big}]}),
        json!({"role":"assistant","content":[{"type":"tool_use","id":"2"}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"2","content":big}]}),
    ];
    let first = a[0].clone();
    assert!(compact::trim(Api::Anthropic, &mut a));
    assert_eq!(a[0], first);
    assert!(s(&a[1]["content"][0]["content"]).len() < 1500);
    assert_eq!(a[3]["content"][0]["content"], big);
    assert!(!compact::trim(Api::Anthropic, &mut a));
}
#[test]
fn a_changed_source_or_unknown_step_voids_the_view() {
    let c = chat(3, 10);
    let mut m = list(&c["messages"]).to_vec();
    let view = json!({"v":1,"covered":["u0","a0"],"hash":compact::hash(&json!(m[..2])),"digest":"d","results":{"d1":"x"}});
    assert!(compact::valid(&m, &view));
    assert_eq!(compact::apply(&m, &view)[0]["context"][0]["text"], "d");
    let mut other = view.clone();
    other["results"] = json!({"nope":"x"});
    assert!(!compact::valid(&m, &other));
    m[1]["parts"][2]["text"] = json!("changed");
    assert!(!compact::valid(&m, &view));
    assert_eq!(compact::apply(&m, &view), m);
}
#[test]
fn large_history_folds_quickly() {
    let big = chat(125, 16000);
    let server = setup("anthropic", &big, Some(60000));
    let at = std::time::Instant::now();
    let mut h = server.hub();
    server.json(answer("yes"));
    send(&mut h);
    h.wait("message");
    let took = at.elapsed();
    eprintln!("2 mb, 250 blocks: {took:?}");
    assert!(
        fs::metadata(server.root.path().join("state/argonaut/chats/aa.json"))
            .unwrap()
            .len()
            > 2_000_000
    );
    assert!(server.sent().to_string().len() < 170_000);
}
#[tokio::test]
async fn duplicate_step_ids_and_changed_sources_never_reuse_the_wrong_result() {
    let c = chat(5, 6000);
    let mut m = list(&c["messages"]).to_vec();
    let server = setup("anthropic", &c, None);
    let cfg = read(server.root.path().join("cfg/argonaut/config.json")).unwrap();
    let mut req = Request::resolve(&cfg, s(&c["model"]), true).unwrap();
    let view = compact::plan(&mut req, &m, &[], false, "", 0, false)
        .await
        .unwrap()
        .unwrap();
    assert!(compact::valid(&m, &view));
    let mut changed = view.clone();
    changed["results"]["d0"] = json!("bad");
    assert!(!compact::valid(&m, &changed));
    m[1]["parts"][0]["told"] = json!("changed");
    assert!(!compact::valid(&m, &view));
    m[3]["parts"][0]["id"] = json!("d0");
    assert!(
        compact::plan(&mut req, &m, &[], false, "", 0, false)
            .await
            .is_err()
    );
}
#[tokio::test]
async fn even_an_uncalibrated_estimate_stops_at_ninety_percent() {
    let c = chat(0, 0);
    let probe = setup("anthropic", &c, None);
    let text = "z".repeat(30000);
    let size = load(&probe, &c, &text).await;
    for percent in [89, 91] {
        let server = setup("anthropic", &c, Some(size * 10000 / percent / 95));
        let mut h = server.hub();
        server.json(answer("ok"));
        h.send(json!({"do":"send","chat":"aa","text":text}));
        let end = h.wait("message");
        if percent == 89 {
            assert!(end["message"]["error"].is_null());
            server.sent();
        } else {
            assert!(s(&end["message"]["error"]).contains("Nothing was sent"));
            assert!(server.rx.try_recv().is_err());
        }
    }
}
#[tokio::test]
async fn a_quick_model_retells_and_the_shell_keeps_what_must_stay() {
    for api in ["anthropic", "openai"] {
        let c = wordy(6);
        let probe = setup(api, &c, None);
        let size = load(&probe, &c, "hi").await;
        drop(probe);
        let server = told(api, &c, size * 10000 / 90 / 95);
        let mut h = server.hub();
        server.json(says(api, TALE));
        server.json(says(api, "yes"));
        send(&mut h);
        let event = h.wait("compacted");
        assert_eq!(event["view"]["method"], "model");
        assert_eq!(event["view"]["model"], "quick");
        assert_eq!(event["view"]["spent"]["attempts"], 1);
        assert!(h.wait("message")["message"].get("error").is_none());
        let (asked, body) = (server.sent(), server.sent());
        assert_eq!(asked["model"], "quick");
        assert!(asked.get("tools").is_none());
        assert!(
            asked.to_string().contains("request 0") && !asked.to_string().contains("request 5")
        );
        paired(api, &body);
        let text = body.to_string();
        // The tale, and beside it what no model may lose: refusals and the words of the user.
        assert!(text.contains("The port is 8080.") && text.contains("request 5"));
        assert!(text.contains("rm 0") && text.contains("- request 0"));
        assert!(!text.contains("without a model"));
        // The chat has all of it, the price is on this answer, the size of its own request too.
        let saved = stored(&server);
        assert_eq!(list(&saved["messages"])[..12], list(&c["messages"])[..]);
        let usage = &saved["messages"][13]["usage"];
        assert_eq!(usage["attempts"], 2);
        assert_eq!(usage["last"]["context"]["model"], "claude-opus-5-6");
        // The next question does not pay for it again.
        server.json(says(api, "again"));
        send(&mut h);
        h.wait("message");
        assert!(server.sent().to_string().contains("The port is 8080."));
        assert!(server.rx.try_recv().is_err());
    }
}
#[tokio::test]
async fn a_bad_retelling_leaves_the_work_to_the_shell() {
    let c = wordy(6);
    let probe = setup("anthropic", &c, None);
    let size = load(&probe, &c, "hi").await;
    drop(probe);
    for bad in [
        (200, says("anthropic", "Sure! It was about a shell.")),
        (400, json!({"error":{"message":"no such model"}})),
    ] {
        let server = told("anthropic", &c, size * 10000 / 90 / 95);
        let mut h = server.hub();
        server
            .tx
            .send((bad.0, "application/json".into(), bad.1.to_string()))
            .unwrap();
        server.json(answer("yes"));
        send(&mut h);
        assert_eq!(h.wait("compacted")["view"]["method"], "local");
        let done = h.wait("message");
        assert!(done["message"].get("error").is_none());
        assert!(done["message"]["run"]["untold"].is_string());
        server.sent();
        assert!(server.sent().to_string().contains("without a model"));
    }
}
#[test]
fn a_retelling_by_hand_is_shown_with_its_price_first() {
    let c = chat(5, 6000);
    let server = told("anthropic", &c, 100000);
    let mut h = server.hub();
    server.json(answer(TALE));
    h.send(json!({"do":"compact","chat":"aa","by":"model","keep":"the blue one"}));
    let offer = h.wait("compaction");
    assert_eq!(offer["paid"], true);
    assert_eq!(offer["spent"]["attempts"], 1);
    assert!(s(&offer["digest"]).contains("the blue one"));
    assert!(server.sent().to_string().contains("the blue one"));
    // Nothing is shortened yet, but what was paid is on the bill.
    let saved = stored(&server);
    assert!(saved.get("view").is_none());
    assert_eq!(saved["service"]["attempts"], 1);
    h.send(json!({"do":"compact-apply","chat":"aa","id":offer["id"]}));
    assert_eq!(h.wait("compacted")["view"]["method"], "model");
    // Taken by the shell later on, the paid text stays.
    drop(h);
    let mut h = server.hub();
    h.send(json!({"do":"open","chat":"aa"}));
    assert_eq!(h.wait("dialog")["view"]["method"], "model");
}
#[test]
fn steps_of_a_long_answer_are_retold_too() {
    let mut added: Vec<V> = vec![];
    for i in 0..9 {
        added.push(json!({"role":"assistant","content":[{"type":"tool_use","id":format!("{i}"),"name":"grep","input":{}}]}));
        added.push(json!({"role":"user","content":[{"type":"tool_result","tool_use_id":format!("{i}"),"content":"x"}]}));
    }
    assert_eq!(compact::tail(&added[..8]), 0);
    let at = compact::tail(&added);
    assert_eq!(added[at]["content"][0]["id"], "6");
    compact::note(&mut added, at, "tale");
    assert_eq!(added.len(), 7);
    assert!(s(&added[0]["content"]).contains("tale"));
    paired("anthropic", &json!({"messages":added}));
}
#[tokio::test]
async fn the_server_counts_what_an_estimate_cannot() {
    use std::sync::atomic::Ordering;
    let c = wordy(6);
    let probe = setup("anthropic", &c, None);
    let size = load(&probe, &c, "hi").await;
    drop(probe);
    // Guessed at 95%, counted at a half: nothing has to be shortened.
    let limit = size * 10000 / 95 / 95;
    let server = setup("anthropic", &c, Some(limit));
    server.count.store(size / 2, Ordering::Relaxed);
    let mut h = server.hub();
    server.json(answer("yes"));
    send(&mut h);
    let done = h.wait("message");
    assert!(done["message"].get("error").is_none());
    assert!(stored(&server).get("view").is_none());
    let context = &stored(&server)["messages"][13]["usage"]["last"]["context"];
    assert_eq!(context["method"], "counted");
    assert_eq!(context["estimate"], size / 2);
    // And the other way round: it fits by the guess, but not in truth.
    let server = setup("anthropic", &chat(0, 0), Some(limit));
    server.count.store(limit, Ordering::Relaxed);
    let mut h = server.hub();
    h.send(json!({"do":"send","chat":"aa","text":"z".repeat((limit as usize) * 3 * 7 / 10)}));
    assert!(s(&h.wait("message")["message"]["error"]).contains("Nothing was sent"));
    assert!(server.rx.try_recv().is_err());
}
#[test]
fn the_panel_gets_a_guess_at_once_and_then_the_count() {
    use std::sync::atomic::Ordering;
    let server = setup("anthropic", &chat(3, 10), None);
    server.count.store(777, Ordering::Relaxed);
    let mut h = server.hub();
    h.send(json!({"do":"inspect","seq":1,"chat":"aa","text":"hi"}));
    assert_ne!(h.wait("inspection")["context"]["method"], "counted");
    h.send(json!({"do":"inspect","seq":2,"chat":"aa","text":"hi","exact":true}));
    assert_eq!(h.wait("inspection")["seq"], 2);
    let second = h.wait("inspection");
    assert_eq!(second["seq"], 2);
    assert_eq!(second["context"]["method"], "counted");
    assert_eq!(second["context"]["estimate"], 777);
}
