//! Lines as an engine would say them.
use serde_json::{Value, json};

const HOUR: u64 = 3_600_000;

fn now() -> u64 {
    argonaut::time::now()
}
pub fn begin() -> Vec<Value> {
    let model = |id: &str| json!({"id": id});
    vec![
        json!({"engine": 1, "compact": "auto"}),
        json!({"hello": {"deltas": true, "tools": true, "v": 1}}),
        json!({"config": {
            "model": "alias:smart",
            "stars": ["xvii/claude-sonnet-5-6"],
            "aliases": [
                {"id": "smart", "name": "smart", "model": "xvii/claude-opus-5-6"},
                {"id": "efficient", "name": "efficient", "model": "xvii/claude-sonnet-5-6"},
                {"id": "fast", "name": "fast", "model": "xvii/claude-haiku-5-5"}],
            "providers": [
                {"id": "xvii", "name": "xvii ai", "type": "anthropic", "url": "https://ai.example/v1", "keyed": true,
                    "models": [model("claude-opus-5-6"), model("claude-sonnet-5-6"), model("claude-haiku-5-5")]},
                {"id": "home", "name": "at home", "type": "openai", "url": "http://127.0.0.1:8080/v1", "keyed": false,
                    "models": [model("qwen3-32b"), model("gemma-3-27b"), {"id": "mine", "own": true}]}],
            "agent": {"limits": {"steps": 200}, "web": {"on": true}, "workers": {"on": true, "mode": "auto", "parallel": 3}, "fence": {"on": true, "net": false}}
        }}),
        json!({"chats": chats()}),
    ]
}
fn chats() -> Vec<Value> {
    let at = |h: u64| now() - h * HOUR;
    vec![
        json!({"id": "a", "title": "Why the engine does not build", "updated": at(0), "count": 6, "busy": false}),
        json!({"id": "b", "title": "A plan for the new parser", "updated": at(1), "count": 4, "pinned": true}),
        json!({"id": "c", "title": "Release notes for 0.3", "updated": at(3), "count": 12, "asks": true}),
        json!({"id": "d", "title": "Which index does this query use", "updated": at(26), "count": 2, "from": "macbook"}),
        json!({"id": "e", "title": "Перевести письмо", "updated": at(80), "count": 2}),
        json!({"id": "f", "title": "Rename the module without breaking the tests", "updated": at(900), "count": 22}),
    ]
}
fn user(id: &str, text: &str) -> Value {
    json!({"id": id, "role": "user", "at": now() - HOUR / 6, "text": text})
}
fn tool(id: &str, name: &str, args: Value, more: Value) -> Value {
    let mut p = json!({"type": "tool", "id": id, "name": name, "args": args, "state": "done", "at": now(), "took": 0.4});
    for (k, v) in more.as_object().unwrap() {
        p[k] = v.clone()
    }
    p
}

/// Work with an end: thoughts, tools, a command, code and a table.
pub fn finished() -> Value {
    json!({"dialog": {"id": "a", "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/engine", "messages": [
        {"id": "m1", "role": "user", "at": now() - HOUR / 6, "text": "look why the engine does not build, and fix it",
            "files": [{"path": "/tmp/build.log", "name": "build.log", "kind": "text", "size": 18211}],
            "context": [{"name": "window", "text": "kitty, cargo build"}]},
        {"id": "m2", "role": "assistant", "at": now() - HOUR / 7, "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "took": 74.2,
            "receipt": {"reported": {"input": 48210, "output": 2210, "cached": 40100}, "cost": {"currency": "USD", "amount": "0.0412"}},
            "run": {"id": "r", "seq": 9, "steps": 5},
            "parts": [
                {"type": "thinking", "text": "The build stops in the linker, so the types are fine. The log speaks of a missing symbol.", "took": 6.0},
                {"type": "text", "text": "First the log, and what has changed since it worked."},
                tool("s1", "read_file", json!({"path": "Cargo.toml"}), json!({"why": "read a file", "command": "read_file Cargo.toml", "output": "[package]\nname = \"engine\"\n"})),
                tool("s2", "grep", json!({"pattern": "zstd", "path": "src"}), json!({"why": "search in files", "command": "grep \"zstd\" src", "output": "src/pack.rs:4: use zstd::Encoder;\nsrc/pack.rs:19: zstd::encode_all"})),
                tool("s3", "", json!({}), json!({"command": "cargo build -p engine", "output": "error: linking with `cc` failed\nundefined symbol: ZSTD_compress2", "code": 101, "took": 12.8})),
                tool("s4", "edit_file", json!({"path": "Cargo.toml"}), json!({
                    "change": {"path": "/home/me/projects/engine/Cargo.toml", "shown": "Cargo.toml", "added": 1, "removed": 1},
                    "diff": "@@ -8,3 +8,3 @@\n [dependencies]\n-zstd = \"0.13\"\n+zstd = { version = \"0.13\", features = [\"bindgen\"] }\n serde = \"1\""})),
                {"type": "text", "text": "Done. A symbol of **zstd** was missing: the crate took the library of the system, and that one is older.\n\n```toml\nzstd = { version = \"0.13\", features = [\"bindgen\"] }\n```\n\n| what | before | now |\n|:--|--:|--:|\n| build | an error | 12 s |\n| tests | — | 41 of 41 |\n\nI can pin the version in `Cargo.lock`, if you like."}
            ]}
    ]}})
}
/// It runs, and asks for one command.
pub fn asks() -> Vec<Value> {
    vec![
        json!({"dialog": {"id": "c", "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/engine", "messages": [
            user("m1", "write the release notes and push the tag"),
            {"id": "m2", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "busy": "asks",
                "run": {"id": "r", "seq": 3, "steps": 2},
                "parts": [
                    {"type": "thinking", "text": "The changelog has the last tag, so the notes begin there.", "took": 3.0},
                    tool("s1", "git_log", json!({"range": "v0.2.0..HEAD"}), json!({"why": "look at the history", "command": "git_log v0.2.0..HEAD", "output": "f8dc9ec feat: the engine\n42c89f4 feat: the protocol"})),
                    {"type": "tool", "id": "s2", "name": "", "state": "ask", "at": now(), "command": "git tag -a v0.3.0 -F notes.md && git push origin v0.3.0", "why": "The notes are ready, the tag starts the release."}
                ]}
        ]}}),
    ]
}
/// It writes.
pub fn writes(text: &str) -> Vec<Value> {
    let mut rows = chats();
    rows[0]["busy"] = true.into();
    vec![
        json!({"chats": rows}),
        json!({"dialog": {"id": "a", "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/engine", "messages": [
            user("m1", "объясни, как работает планировщик"),
            {"id": "m2", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "busy": "writes",
                "run": {"id": "r", "seq": 3, "steps": 2},
                "parts": [
                    tool("s1", "read_file", json!({"path": "src/schedule.rs"}), json!({"why": "read a file", "command": "read_file src/schedule.rs", "output": "…"})),
                    {"type": "tool", "id": "s2", "name": "", "state": "running", "at": now(), "began": now() - 4000, "command": "cargo test schedule", "output": "running 14 tests\ntest once_is_once ... ok\n"},
                    {"type": "text", "text": text}
                ]}
        ]}}),
    ]
}

const ANSWER: &str = "Fixed. A symbol of **zstd** was missing: the crate took the library of the system, and that one is older.\n\n```toml\nzstd = { version = \"0.13\", features = [\"bindgen\"] }\n```\n\n| what | before | now |\n|:--|--:|--:|\n| build | an error | 12 s |\n| tests | — | 41 of 41 |\n\nI can pin the version in `Cargo.lock`, if you like.";
pub const ASKED: &str = "why does the engine not build? fix it";
pub fn answer_length() -> usize {
    ANSWER.chars().count()
}
/// The same work as it goes on: `step` says how far it is, `said` how much of the answer is there.
pub fn story(step: usize, said: usize) -> Value {
    let at = now();
    let cmd = |state: &str, more: Value| {
        let mut p = tool("s3", "", json!({}), more);
        p["state"] = state.into();
        p["command"] = "cargo build -p engine && cargo test".into();
        p["why"] = "See whether it builds now, and whether the tests agree.".into();
        if state != "done" {
            p.as_object_mut().unwrap().remove("took");
        }
        p
    };
    let mut parts = vec![];
    let thought =
        "The build stops in the linker, so the types are fine. The log speaks of a missing symbol.";
    if step >= 1 {
        let mut p = json!({"type": "thinking", "text": thought});
        if step >= 2 {
            p["took"] = 6.0.into()
        }
        parts.push(p)
    }
    if step >= 2 {
        parts.push(
            json!({"type": "text", "text": "First the log, and what has changed since it worked."}),
        )
    }
    if step >= 3 {
        parts.push(tool("s1", "read_file", json!({"path": "Cargo.toml"}), json!({"why": "read a file", "command": "read_file Cargo.toml", "output": "[package]\nname = \"engine\"\n"})))
    }
    if step >= 4 {
        parts.push(tool("s2", "grep", json!({"pattern": "zstd", "path": "src"}), json!({"why": "search in files", "command": "grep \"zstd\" src", "output": "src/pack.rs:4: use zstd::Encoder;"})))
    }
    if step >= 5 {
        parts.push(tool("s4", "edit_file", json!({"path": "Cargo.toml"}), json!({
            "change": {"path": "/home/me/projects/engine/Cargo.toml", "shown": "Cargo.toml", "added": 1, "removed": 1},
            "diff": "@@ -8,3 +8,3 @@\n [dependencies]\n-zstd = \"0.13\"\n+zstd = { version = \"0.13\", features = [\"bindgen\"] }\n serde = \"1\""})))
    }
    match step {
        ..6 => {}
        6 => parts.push(cmd("ask", json!({}))),
        7 => parts.push(cmd("running", json!({"began": at - 1000, "output": "   Compiling engine v0.3.0\n    Finished in 12.1s\nrunning 41 tests\n"}))),
        _ => parts.push(cmd("done", json!({"code": 0, "took": 14.2, "output": "test result: ok. 41 passed\n"}))),
    }
    if said > 0 {
        let text: String = ANSWER.chars().take(said).collect();
        parts.push(json!({"type": "text", "text": text}))
    }
    let mut m = json!({"id": "m2", "role": "assistant", "at": at, "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6",
        "run": {"id": "r", "seq": step, "steps": step}, "parts": parts});
    match step {
        9.. => {
            m["took"] = 41.0.into();
            m["receipt"] = json!({"reported": {"input": 48210, "output": 2210, "cached": 40100}, "cost": {"currency": "USD", "amount": "0.0412"}})
        }
        6 => m["busy"] = "asks".into(),
        _ if said > 0 => m["busy"] = "writes".into(),
        _ => m["busy"] = "works".into(),
    }
    json!({"dialog": {"id": "a", "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/engine",
        "messages": [{"id": "m1", "role": "user", "at": at, "text": ASKED}, m]}})
}

fn waits(id: &str, mode: &str, name: &str, args: Value, more: Value) -> Value {
    let mut p = tool(
        "q1",
        name,
        args,
        json!({"state": "question", "command": name}),
    );
    for (k, v) in more.as_object().unwrap() {
        p[k] = v.clone()
    }
    json!({"dialog": {"id": id, "model": "alias:smart", "mode": mode, "project": "/home/me/projects/engine", "messages": [
        user("m1", "add a cache for the parsed files"),
        {"id": "m2", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "busy": "asks",
            "run": {"id": "r", "seq": 3, "steps": 2},
            "parts": [{"type": "text", "text": "There are two places where it could live."}, p]}
    ]}})
}
pub fn question() -> Value {
    waits(
        "b",
        "agent",
        "ask_user",
        json!({"revision": 1, "why": "It decides which files change.", "questions": [
            {"id": "where", "title": "Where should the cache be kept?", "type": "single", "required": true, "allow_other": true, "options": [
                {"id": "mem", "label": "In memory", "description": "Gone with the process, nothing to clean up.", "recommended": true},
                {"id": "disk", "label": "On disk", "description": "It stays, and has to be made invalid when the parser changes."},
                {"id": "both", "label": "Both"}]},
            {"id": "what", "title": "Which files are worth it?", "type": "multiple", "required": false, "min": 1, "max": 2, "options": [
                {"id": "big", "label": "Larger than 1 MB"}, {"id": "gen", "label": "Generated ones"}, {"id": "all", "label": "Everything"}]},
            {"id": "name", "title": "What should it be called?", "type": "text", "required": false}
        ]}),
        json!({}),
    )
}
pub fn plan() -> Value {
    let step =
        |id: &str, text: &str, files: &[&str]| json!({"id": id, "text": text, "files": files});
    waits(
        "b",
        "plan",
        "propose_plan",
        json!({
            "revision": 2, "digest": "d", "goal": "Keep parsed files between runs", "scope": "crates/engine",
            "rationale": "Parsing takes 70% of a start.",
            "steps": [
                step("a", "Give every parsed file a hash of its content", &["src/parse.rs"]),
                step("b", "Keep the result next to the hash, with the version of the parser", &["src/cache.rs", "src/lib.rs"]),
                step("c", "Throw out what was not used for a month", &["src/cache.rs"])],
            "risks": ["An old cache after an update of the parser"], "verification": ["cargo test", "a start with and without the cache"], "rollback": "Delete the folder"
        }),
        json!({"revisions": [{"goal": "Keep parsed files", "revision": 1, "steps": [
        step("a", "Give every parsed file a hash of its content", &[]), step("b", "Keep the result next to the hash", &[]), step("x", "Write a migration", &[])]}]}),
    )
}
/// A long run with a list of steps.
pub fn runs() -> Vec<Value> {
    let mut rows = chats();
    rows[1]["busy"] = true.into();
    let item = |id: &str, text: &str, state: &str| json!({"id": id, "text": text, "state": state});
    vec![
        json!({"chats": rows}),
        json!({"dialog": {"id": "b", "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/engine", "messages": [
            user("m1", "add a cache for the parsed files"),
            {"id": "m2", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "busy": "runs a command",
                "run": {"id": "r", "seq": 3, "steps": 2},
                "parts": [
                    {"type": "text", "text": "First the hash, then the place."},
                    tool("t", "todo", json!({"items": [item("1", "Hash every parsed file", "done"), item("2", "Keep the result next to the hash", "active"), item("3", "Throw out what is old", "open"), item("4", "Run the tests", "open")]}), json!({"command": "todo"})),
                    {"type": "tool", "id": "s2", "name": "", "why": "Build it", "state": "running", "at": now(), "began": now() - 9000, "command": "cargo build", "output": ""}
                ]}
        ]}}),
    ]
}
/// What the panels over the composer ask for.
/// An inspection answers the one question with its number, so `seq` has to be the last one.
pub fn weighed(seq: u64) -> Vec<Value> {
    let weight = json!({
        "limitSource": "estimate", "provider": "xvii", "model": "claude-opus-5-6", "bytes": 210_000,
        "breakdownBytes": {"history": 96_000, "results": 61_000, "attachments": 18_000, "prompt": 900, "instructions": 9000, "tools": 21_000, "protocol": 4100},
        "estimate": 64_200, "method": "json-bytes/3", "usable": 200_000,
        "pricing": {"currency": "EUR", "input": "2", "output": "5"}, "estimatedInputCost": "0.13"
    });
    let used = |input: u64, output: u64, amount: &str| json!({"reported": {"input": input, "output": output, "reasoning": 1200}, "cost": {"amount": amount, "currency": "EUR"}});
    vec![
        json!({"effort": {
            "chat": "a", "route": "xvii/claude-opus-5-6",
            "record": {"control": "enum", "status": "supported", "source": "server_catalog", "values": ["low", "medium", "high", "xhigh", "max"]},
            "next": {"policy": "high", "from": "server", "sent": "high"}, "cache": {"possible": true, "on": true}
        }}),
        json!({"limits": {"chat": "a", "now": {"steps": 200}}}),
        json!({"inspection": {
            "seq": seq, "chat": "a", "route": "5c88707c4698", "destination": "https://ai.example", "mode": "agent",
            "effort": {"policy": "high", "sent": "high"}, "context": weight,
            "usage": {"chat": "a", "run": used(48_000, 2300, "0.11"), "conversation": used(210_000, 9100, "0.48")},
            "tools": [{"name": "read_file"}, {"name": "grep"}, {"name": "run_command"}],
            "sources": [{"name": "Cargo.toml", "kind": "result", "status": "included", "size": 2100}]
        }}),
    ]
}
/// All that the panel beside a chat asks for.
pub fn known() -> Vec<Value> {
    let edit = |step: &str, path: &str, added: u64, removed: u64, now: &str| json!({"step": step, "path": path, "added": added, "removed": removed, "existed": true, "at": self::now() - HOUR / 8, "now": now});
    let fact = |id: &str, text: &str, more: Value| {
        let mut f = json!({"id": id, "text": text, "at": now(), "used": true});
        for (k, v) in more.as_object().unwrap() {
            f[k] = v.clone()
        }
        f
    };
    vec![
        json!({"limits": {"chat": "a", "now": {"steps": 200, "minutes": 30}, "own": {"minutes": 30}}}),
        json!({"profiles": {"chat": "a", "rows": [
            {"id": "coding", "name": "Coding", "mode": "agent", "effort": "high", "skills": ["rust"], "template": true},
            {"id": "review", "name": "Review", "mode": "ask", "effort": "high", "limits": {"steps": 40}, "tools": ["read_file", "grep"], "template": true, "edited": true},
            {"id": "own", "name": "по-быстрому", "mode": "agent", "effort": "low", "compact": "local"}],
            "change": {"id": "review", "seal": "s", "missing": ["qml"], "rows": [
                {"what": "mode", "from": "agent", "to": "ask"},
                {"what": "limits", "from": null, "to": {"steps": 40, "tokens": null}},
                {"what": "tools", "from": null, "to": ["read_file", "grep"]}]}}}),
        json!({"changes": {"chat": "a", "rows": [
            edit("s2", "src/pack/encoder.rs", 48, 12, "conflict"),
            edit("s3", "src/pack/mod.rs", 6, 2, "undone"),
            edit("s4", "Cargo.toml", 1, 1, "applied"),
            edit("s5", "tests/pack.rs", 31, 0, "applied")],
            "places": {"step": "s5", "rows": [
                {"index": 0, "diff": " use engine::pack;\n+use engine::Level;\n \n"},
                {"index": 1, "diff": "     let out = pack(&data);\n-    assert!(out.len() > 0);\n+    assert!(out.len() < data.len());\n+    assert_eq!(unpack(&out), data);\n }\n"}]}}}),
        json!({"instructions": {"chat": "a", "rows": [
            {"path": "AGENTS.md", "hash": "1", "tokens": 420, "state": "changed", "text": "# Engine\n\nRun `cargo test` before a commit.\nNo unwrap in the library."},
            {"path": "docs/AGENTS.md", "hash": "2", "tokens": 130, "state": "trusted", "text": "Short sentences."}]}}),
        json!({"skills": {"chat": "a", "rows": [
            {"id": "rust", "name": "Rust", "description": "Errors, traits and async without surprises", "source": "built in", "version": "2", "on": true, "pinned": true, "text": "# Rust"},
            {"id": "deploy", "name": "Deploy", "description": "How this project goes to its server", "source": "project", "state": "new", "path": ".agents/skills/deploy/SKILL.md", "hash": "3", "text": "# Deploy\n\nFirst the tests, then the tag."},
            {"id": "mail", "name": "Letters", "description": "Short letters in the voice of the user", "source": "yours", "on": false, "text": "# Letters"}]}}),
        json!({"memory": {"chat": "a", "root": "/home/me/projects/engine", "private": false,
            "project": {"mode": "ask", "facts": [
                fact("1", "The tests need the service on port 7070", json!({"pinned": true, "evidence": "make up && cargo test"})),
                fact("2", "zstd is built from source", json!({"learned": true}))]},
            "global": {"mode": "auto", "facts": [
                fact("3", "Ответы по-русски, код и комментарии по-английски", json!({})),
                fact("4", "Prefers small commits", json!({"used": false}))]}}}),
        json!({"verify": {"root": "/home/me/projects/engine", "rows": [
            {"id": "t", "label": "cargo test", "argv": ["cargo", "test"], "last": {"state": "failed", "code": 101, "seconds": 38.2, "at": now(), "output": "test pack::small ... FAILED\n\nassertion failed: out.len() < data.len()"}},
            {"id": "c", "label": "cargo clippy", "argv": ["cargo", "clippy"], "last": {"state": "passed", "code": 0, "seconds": 9.1, "at": now()}},
            {"id": "f", "label": "cargo fmt --check", "argv": ["cargo", "fmt", "--check"], "running": true}],
            "offers": [{"label": "npm test", "argv": ["npm", "test"]}, {"label": "make lint", "argv": ["make", "lint"]}]}}),
        json!({"doctor": {"done": true, "network": false, "rows": [
            {"name": "Configuration", "state": "ok", "text": "read and written"},
            {"name": "xvii ai", "provider": "xvii", "state": "ok", "models": 14, "text": "answers in 0.2 s"},
            {"name": "at home", "provider": "home", "state": "failed", "text": "nobody listens at 127.0.0.1:8080"},
            {"name": "ripgrep", "state": "missing", "text": "searches use grep and are slower"},
            {"name": "Notices", "state": "not_tested", "text": ""}]}}),
        json!({"handoff": {"chat": "a", "tokens": 180, "text": "Goal\nMake the engine build again.\n\nDone\n- zstd is built from source now, see Cargo.toml\n- 41 of 41 tests pass\n\nOpen\n- pin the version in Cargo.lock"}}),
        json!({"exportPreview": {"chat": "a", "format": "md", "seal": "x", "offset": 0, "end": 4000, "bytes": 18_300, "text": "# Why the engine does not build\n\n**you** · today\n\nlook why the engine does not build, and fix it\n\n**Claude Opus 5.6**\n\nFirst the log, and what has changed since it worked.\n"}}),
    ]
}
/// All that the settings ask for.
pub fn set() -> Vec<Value> {
    let at = |h: u64| now() + h * HOUR;
    let job = |id: &str, title: &str, more: Value| {
        let mut j = json!({"id": id, "title": title, "prompt": title, "seal": id, "model": "alias:smart", "resolved": "xvii ai, Claude Opus 5.6",
            "tools": ["read_file", "grep"], "limits": {"minutes": 15}, "preview": at(9)});
        for (k, v) in more.as_object().unwrap() {
            j[k] = v.clone()
        }
        j
    };
    vec![
        json!({"fence": {"missing": "", "error": ""}}),
        json!({"web": {"ok": true, "text": "it answers, 24 results"}}),
        json!({"copies": {"count": 41, "bytes": 18_300_000, "limitBytes": 268_435_456}}),
        json!({"effort": {"chat": "a", "route": "xvii/claude-opus-5-6",
            "record": {"control": "enum", "status": "supported", "source": "server", "values": ["low", "medium", "high", "xhigh", "max"], "default": "high"},
            "next": {"policy": "high", "sent": "high"},
            "saved": {"chat": "", "model": "high", "global": "medium", "roles": {"service": "low"}}}}),
        json!({"schedules": {"chat": "a", "works": true, "rows": [
            job("1", "Что нового в зависимостях?", json!({"when": {"kind": "daily", "time": "09:30", "days": [1, 3, 5]}, "on": true, "next": at(9), "last": {"state": "done", "chat": "b", "at": 1}})),
            job("2", "Look for tests that fail now and then", json!({"when": {"kind": "every", "minutes": 120}}))],
            "profiles": [{"id": "review", "name": "Review", "mode": "ask"}]}}),
        json!({"mcp": {"chat": "a", "rows": [
            {"id": "files", "argv": ["mcp-files", "--root", "/home/me/notes"], "env": ["HOME"], "on": true, "active": true,
                "tools": [{"name": "read_note", "description": "Reads a note"}, {"name": "find_note", "description": "Finds notes by their words"}], "off": ["find_note"]},
            {"id": "tracker", "argv": ["npx", "tracker-mcp"], "env": ["TRACKER_TOKEN"], "on": false, "active": false, "tools": []}]}}),
        json!({"mcp-look": {"chat": "a", "id": "tracker", "seal": "q", "tools": [
            {"name": "list_issues", "description": "Open issues of a project"}, {"name": "close_issue", "description": "Closes an issue"}]}}),
        json!({"hooks": {"chat": "a", "events": [], "rows": [
            {"id": "h1", "event": "after_tool", "argv": ["cargo", "fmt"], "timeout": 10, "blocking": false, "on": true, "state": "on", "seal": "1"},
            {"id": "h2", "event": "before_tool", "argv": ["./scripts/may.sh"], "timeout": 5, "blocking": true, "on": false, "state": "review", "seal": "2"}],
            "log": [{"hook": "h1", "id": "x", "event": "after_tool", "at": 1, "code": 0, "seconds": 0.2}]}}),
        json!({"link": {"on": false}}),
    ]
}
/// Chats that are on three computers.
pub fn linked() -> Value {
    json!({"link": {"on": true, "state": "ok", "server": "https://sync.example.org", "name": "desk", "chats": 128, "at": now() - 90_000, "bytes": 5_400_000,
        "devices": [
            {"name": "desk", "os": "linux", "at": now(), "here": true},
            {"name": "macbook", "os": "macos", "at": now() - 2 * HOUR, "here": false}],
        "left": ["a chat of 41 MB is too long"]}})
}
/// Names as they come: long ones, short ones, and a branch beside its chat.
pub fn named() -> Value {
    let at = |h: u64| now() - h * HOUR;
    json!({"chats": [
        {"id": "a", "title": "Look at what loads this computer right now (cpu, memory…", "updated": at(0), "count": 1},
        {"id": "b", "title": "Casual Greeting Exchange, branch", "updated": at(1), "count": 3},
        {"id": "c", "title": "Casual Greeting Exchange", "updated": at(2), "count": 2},
        {"id": "d", "title": "Почему не собирается движок", "updated": at(3), "count": 4},
    ]})
}
/// A command of one line with a lot of output, below it one that is long and prints a line.
pub fn printed() -> Value {
    let page: String = (1..60)
        .map(|n| format!("<link rel=\"stylesheet\" href=\"/assets/part-{n}.css\">\n"))
        .collect();
    let long: String = (1..30)
        .map(|n| format!("echo \"line {n}\" >> /tmp/lines.txt\n"))
        .collect();
    json!({"dialog": {"id": "a", "model": "alias:smart", "mode": "agent", "messages": [
        {"id": "m1", "role": "user", "at": now(), "text": "what is on the front page?"},
        {"id": "m2", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "took": 9.0,
            "parts": [
                tool("s1", "", json!({}), json!({"why": "Load the front page", "command": "curl -sL https://example.org | head -60", "output": page, "code": 0})),
                tool("s2", "", json!({}), json!({"why": "Write the lines", "command": long, "output": "30 lines", "code": 0})),
            ]}
    ]}})
}
