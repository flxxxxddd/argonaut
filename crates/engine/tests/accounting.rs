use argonaut_engine::{accounting::*, context::Api, generation::Request, providers::*};
use serde_json::{Value as V, json};
#[test]
fn inclusive_usage_and_partial_coverage() {
    let a = normalize(
        Api::Anthropic,
        &json!({"input_tokens":20,"output_tokens":8,"cache_read_input_tokens":10,"cache_creation_input_tokens":5,"cache_creation":{"ephemeral_5m_input_tokens":5}}),
    );
    assert_eq!(a["input"], 35);
    let b = normalize(
        Api::OpenAI,
        &json!({"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":75},"completion_tokens_details":{"reasoning_tokens":8}}),
    );
    assert_eq!(b["input"], 100);
    assert_eq!(b["output"], 20);
    assert_eq!(b["reasoning"], 8);
    let mut m = json!({"role":"assistant"});
    for (attempts, whole, usage) in [(2, true, a), (1, false, b)] {
        record(
            &mut m["usage"],
            Entry {
                attempts,
                whole,
                snapshot: V::Null,
                usage,
            },
        );
    }
    let t = report(&json!({"messages":[{"role":"assistant"},m]}));
    assert_eq!(t["conversation"]["attempts"], 3);
    assert_eq!(t["conversation"]["untrackedRuns"], 1);
    assert_eq!(t["conversation"]["incomplete"], 2);
    assert_eq!(t["conversation"]["reported"]["input"], 135);
    assert_eq!(t["conversation"]["samples"]["writes"], 1);
    assert!(t["run"]["last"]["usage"]["writes"].is_null());
}
#[tokio::test]
async fn resolved_route_exact_size_and_reserves() {
    for api in ["openai", "anthropic"] {
        let mut p = json!({"type":api,"id":"server","key":"private","url":"https://invalid.test"});
        let cfg =
            |p: &V| json!({"providers":[p],"aliases":[{"id":"fast","model":"server/name/v1"}]});
        for (fields, usable) in [
            (json!({"context_length":10000}), 7600),
            (json!({"max_input_tokens":10000}), 9500),
            (
                json!({"max_input_tokens":6000,"context_length":10000}),
                5700,
            ),
        ] {
            let mut m = fields;
            m["id"] = json!("name/v1");
            m["max_output_tokens"] = json!(2000);
            put_models(&mut p, catalog(&json!([m])).unwrap());
            let r = Request::resolve(&cfg(&p), "alias:fast", true).unwrap();
            assert_eq!(r.max(), 2000);
            let before =
                json!([{"role":"user","text":"secret prompt 🦀","context":[{"text":"file"}]}]);
            let added = r
                .api()
                .results(&[("c".into(), "result".repeat(500), false)]);
            let snap = r
                .snapshot(before.as_array().unwrap(), &added, r.max(), false)
                .await
                .unwrap();
            let report = snap.report;
            assert_eq!(report["usable"], usable);
            assert_eq!(report["model"], "name/v1");
            let sizes = report["breakdownBytes"].as_object().unwrap();
            assert_eq!(
                sizes.values().map(|n| n.as_u64().unwrap()).sum::<u64>(),
                serde_json::to_vec(&snap.body).unwrap().len() as u64
            );
            for k in [
                "instructions",
                "tools",
                "prompt",
                "attachments",
                "results",
                "protocol",
            ] {
                assert!(sizes[k].as_u64().unwrap() > 0)
            }
            for k in ["private", "secret", "invalid.test", "resultresult"] {
                assert!(!report.to_string().contains(k))
            }
        }
        put_models(&mut p, catalog(&json!(["name/v1"])).unwrap());
        let r = Request::resolve(&cfg(&p), "alias:fast", true).unwrap();
        let media = r.api().results(&[]);
        let snap = r.snapshot(&[], &media, r.max(), false).await.unwrap();
        assert!(snap.report["usable"].is_null());
        assert!(snap.report["free"].is_null());
    }
}
#[test]
fn route_change_keeps_legacy_display_only_until_refresh() {
    let mut cfg = json!({"providers":[{"id":"p","url":"https://old.invalid","type":"anthropic","models":[{"id":"m","most":5000,"limits":{"input":4000,"output":3000}}]}]});
    let max = |cfg: &V| Request::resolve(cfg, "p/m", true).unwrap().max();
    assert_eq!(max(&cfg), 3000);
    argonaut_engine::config::change(
        &mut cfg,
        &json!({"do":"provider","id":"p","url":"https://new.invalid","type":"anthropic"}),
    )
    .unwrap();
    assert_eq!(max(&cfg), 64000);
    assert_eq!(
        argonaut_engine::config::shown(&cfg)["providers"][0]["models"][0]["most"],
        5000
    );
    put_models(
        &mut cfg["providers"][0],
        catalog(&json!([{"id":"m","max_tokens":7000}])).unwrap(),
    );
    assert_eq!(max(&cfg), 7000);
}

fn priced(api: Api, counters: V) -> Entry {
    let path = match api {
        Api::Anthropic => "/messages",
        Api::OpenAI => "/chat/completions",
    };
    Entry {
        attempts: 1,
        whole: true,
        snapshot: json!({"path":path,"pricing":{"currency":"USD","unit":"per_million_tokens","source":"server_catalog","input":"2","output":"5","cache_read":"0.5","cache_write":"3"}}),
        usage: normalize(api, &counters),
    }
}
fn hit() -> Entry {
    priced(
        Api::OpenAI,
        json!({"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":80},"completion_tokens_details":{"reasoning_tokens":8}}),
    )
}
fn cold() -> Entry {
    priced(
        Api::Anthropic,
        json!({"input_tokens":20,"output_tokens":8,"cache_read_input_tokens":0,"cache_creation_input_tokens":5}),
    )
}
fn run(e: Entry) -> V {
    let mut m = json!({"role":"assistant"});
    record(&mut m["usage"], e);
    m
}
#[test]
fn exact_inclusive_cost_net_savings_and_weighted_ratio() {
    let mut m = run(cold());
    let ledger = &mut m["usage"];
    assert_eq!(ledger["cost"]["amount"], "0.000095");
    assert_eq!(ledger["cost"]["savings"], "-0.000005");
    assert_eq!(summary(ledger)["cacheHitRatio"], 0.0);
    record(ledger, hit());
    assert_eq!(ledger["last"]["cost"]["amount"], "0.00018");
    assert_eq!(ledger["last"]["cost"]["savings"], "0.00012");
    assert_eq!(ledger["cost"]["amount"], "0.000275");
    assert_eq!(ledger["cost"]["savings"], "0.000115");
    let service = run(hit());
    let r = report(&json!({"messages":[run(cold()),m],"service":service["usage"]}));
    assert_eq!(r["conversation"]["cost"]["amount"], "0.00037");
    assert_eq!(r["conversation"]["cost"]["savings"], "0.00011");
    assert_eq!(r["conversation"]["samples"]["cost"], 3);
    assert_eq!(r["conversation"]["cacheHitRatio"], 80.0 / 150.0);
    assert_eq!(r["run"]["cacheHitRatio"], 80.0 / 125.0);
    assert_eq!(r["service"]["cost"]["amount"], "0.00018");
    assert!(r["service"].get("last").is_none());
}
#[test]
fn missing_counters_rates_or_currency_agreement_do_not_become_a_total() {
    let mut stopped = run(hit());
    stopped["usage"]["stopped"] = json!(true);
    let mut retry = hit();
    retry.attempts = 2;
    let retry = run(retry);
    assert!(retry["usage"]["last"]["cost"].is_object());
    let mut broken = cold();
    broken.whole = false;
    let broken = run(broken);
    assert!(broken["usage"]["last"].get("cost").is_none());
    let mut other = hit();
    other.snapshot["pricing"]["currency"] = json!("EUR");
    let mut mixed = run(hit());
    record(&mut mixed["usage"], other);
    assert!(mixed["usage"].get("cost").is_none());
    let mut missing = cold();
    missing.usage["output"] = V::Null;
    let missing = run(missing);
    assert_eq!(missing["usage"]["cost"]["savings"], "-0.000005");
    for middle in [
        retry,
        broken,
        stopped,
        mixed,
        missing,
        json!({"role":"assistant"}),
        json!({"role":"assistant","usage":{"attempts":1}}),
    ] {
        let t = report(&json!({"messages":[run(hit()),middle,run(hit())]}));
        assert!(t["conversation"]["cost"]["amount"].is_null());
        assert_eq!(t["run"]["cost"]["amount"], "0.00018");
    }
    let mut euro = hit();
    euro.snapshot["pricing"]["currency"] = json!("EUR");
    let t = report(&json!({"messages":[run(hit()),run(euro),run(hit())]}));
    assert!(t["conversation"].get("cost").is_none());
    assert_eq!(t["conversation"]["cacheHitRatio"], 0.8);
    for (mut e, field) in [(hit(), "cached"), (cold(), "writes"), (hit(), "input")] {
        e.usage[field] = V::Null;
        let t = report(&json!({"messages":[run(hit()),run(e)]}));
        assert!(t["conversation"].get("cost").is_none());
        assert!(t["conversation"].get("cacheHitRatio").is_none());
    }
    for (mut e, key) in [(hit(), "cache_read"), (cold(), "cache_write")] {
        argonaut_engine::remove(&mut e.snapshot["pricing"], key);
        assert!(run(e)["usage"].get("cost").is_none());
    }
}
#[test]
fn explicit_zero_tiny_prices_and_impossible_counters() {
    let mut e = priced(
        Api::OpenAI,
        json!({"prompt_tokens":1,"completion_tokens":0,"prompt_tokens_details":{"cached_tokens":0}}),
    );
    argonaut_engine::remove(&mut e.snapshot["pricing"], "cache_read");
    e.snapshot["pricing"]["input"] = json!("0");
    let mut m = run(e);
    assert_eq!(m["usage"]["cost"]["amount"], "0");
    for _ in 0..10 {
        let mut tiny = hit();
        tiny.snapshot["pricing"]["cache_read"] = json!("0.000001");
        tiny.usage = json!({"input":1,"cached":1,"output":0});
        record(&mut m["usage"], tiny);
    }
    assert_eq!(m["usage"]["cost"]["amount"], "0.00000000001");
    let mut invalid = hit();
    invalid.usage["cached"] = json!(101);
    let t = report(&json!({"messages":[run(invalid)]}));
    assert!(t["conversation"].get("cacheHitRatio").is_none());
    assert!(t["conversation"].get("cost").is_none());
    let mut overflow = hit();
    overflow.snapshot["pricing"]["output"] = json!("10000000000000000000000000000000");
    assert!(run(overflow)["usage"]["cost"]["amount"].is_null());
}
#[tokio::test]
async fn a_known_model_is_measured_when_the_server_names_no_limit() {
    for (api, model, usable) in [
        ("openai", "gpt-6.3-astra", Some(875900)),
        ("openai", "openai/gpt-5.6-sol", Some(875900)),
        // Newer than the table.
        ("openai", "gpt-5.99-other", Some(258400)),
        ("anthropic", "claude-opus-5-6", Some(931000)),
        ("anthropic", "claude-opus-4-5-20251101", Some(171000)),
        ("openai", "a-model-nobody-knows", None),
    ] {
        let mut m = json!({"id":model,"most":20000});
        let cfg = |m: &V| json!({"providers":[{"type":api,"id":"p","key":"k","url":"https://invalid.test","models":[m]}]});
        let report = async |cfg: V| {
            let r = Request::resolve(&cfg, &format!("p/{model}"), true).unwrap();
            let report = r
                .snapshot(&[], &r.api().results(&[]), r.max(), false)
                .await
                .unwrap()
                .report;
            (r.limited(), report)
        };
        let (limited, a) = report(cfg(&m)).await;
        assert_eq!(limited, usable.is_some());
        assert_eq!(a["usable"].as_u64(), usable, "{model}");
        assert_eq!(
            a["limitSource"],
            if usable.is_some() {
                "estimate"
            } else {
                "unknown"
            }
        );
        // What the owner has set is worth more than what is known in general.
        m["ownInput"] = json!(10000);
        let (_, b) = report(cfg(&m)).await;
        assert_eq!(
            (&b["usable"], &b["limitSource"]),
            (&json!(9500), &json!("owner"))
        );
    }
}
