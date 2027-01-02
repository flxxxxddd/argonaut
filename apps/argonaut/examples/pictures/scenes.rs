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
        json!({"hello": {"deltas": true, "tools": true, "shells": true, "ideas": true, "recipes": true, "git": true, "bring": true, "race": true, "film": true, "screens": true, "v": 1}}),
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
        ideas(false),
    ]
}
/// What is worth a question: at first, and some time later.
pub fn ideas(later: bool) -> Value {
    let one = |id: &str, icon: &str, title: &str, detail: &str| json!({"id": id, "icon": icon, "title": title, "detail": detail, "text": title, "with": []});
    let review = one("review", "eye", "review my changes", "12 files in argonaut");
    let error = one(
        "clip-error",
        "alert-triangle",
        "explain this error",
        "it is in the clipboard",
    );
    let asks = json!({"id": "chat-c", "icon": "bell", "title": "Release notes for 0.3", "detail": "it waits for your answer", "chat": "c"});
    let rest = [
        one(
            "disk",
            "database",
            "make room on the disk",
            "41 GB left, 91% full",
        ),
        one(
            "yesterday",
            "history",
            "where was I?",
            "the last days in argonaut",
        ),
        one(
            "updates",
            "package",
            "review updates",
            "37 packages, what can break",
        ),
    ];
    let mut all = vec![
        asks,
        if later {
            one(
                "failed",
                "heartbeat",
                "find the problem",
                "bluetooth has failed",
            )
        } else {
            error
        },
        review,
    ];
    all.extend(rest);
    if later {
        all[4] = one(
            "sum",
            "writing",
            "sum up the day",
            "from the commits in argonaut",
        )
    }
    json!({"ideas": all})
}
fn chats() -> Vec<Value> {
    let at = |h: u64| now() - h * HOUR;
    vec![
        json!({"id": "a", "title": "Why the engine does not build", "updated": at(0), "count": 6, "busy": false, "project": "/home/me/projects/argonaut"}),
        json!({"id": "b", "title": "A plan for the new parser", "updated": at(1), "count": 4, "pinned": true, "project": "/home/me/projects/parser"}),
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
                tool("s5", "", json!({}), json!({"command": "cargo update -p zstd && cargo fmt", "output": "    Updating zstd v0.13.1 -> v0.13.3\n", "code": 0, "took": 2.4,
                    "changed": {"count": 2, "files": [{"path": "Cargo.lock", "added": 6, "removed": 6}, {"path": "src/pack.rs", "added": 1, "removed": 2}]}})),
                {"type": "text", "text": "Done. A symbol of **zstd** was missing: the crate took the library of the system, and that one is older.\n\n```toml\nzstd = { version = \"0.13\", features = [\"bindgen\"] }\n```\n\n| what | before | now |\n|:--|--:|--:|\n| build | an error | 12 s |\n| tests | — | 41 of 41 |\n\nI can pin the version in `Cargo.lock`, if you like."}
            ]}
    ]}})
}
/// An answer that is nothing but text.
pub fn says(question: &str, text: &str) -> Value {
    json!({"dialog": {"id": "a", "model": "alias:smart", "mode": "agent", "messages": [
        {"id": "m1", "role": "user", "at": now() - HOUR / 6, "text": question},
        {"id": "m2", "role": "assistant", "at": now() - HOUR / 7, "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "took": 9.2,
            "parts": [{"type": "text", "text": text}]}
    ]}})
}
pub const SUMS: &str = r"The energy of a particle at rest is $E = mc^2$, and with a momentum $p$ it is $E^2 = (pc)^2 + (mc^2)^2$, so for a photon with $m = 0$ nothing is left but $E = pc = h\nu$.

The bell curve has an area of one:

$$\int_{-\infty}^{\infty} \frac{1}{\sigma\sqrt{2\pi}}\, e^{-\frac{(x-\mu)^2}{2\sigma^2}}\,dx = 1$$

1. a sum in a line, $\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$, makes it higher
2. а по-русски: $f(x) = \begin{cases} 1, & \text{если } x > 0 \\ 0, & \text{иначе} \end{cases}$
3. water burns as \(\ce{2H2 + O2 -> 2H2O}\), for $5 or $10 a litre

| what | formula | in code |
|:--|:-:|:--|
| a length | $\lVert x \rVert = \sqrt{x_1^2 + x_2^2}$ | `hypot(a, b)` |
| a turn | $\begin{pmatrix} \cos\theta & -\sin\theta \\ \sin\theta & \cos\theta \end{pmatrix}$ | `rotate(t)` |

\[
\begin{aligned}
\nabla \cdot \vec{E} &= \frac{\rho}{\varepsilon_0} & \nabla \times \vec{E} &= -\frac{\partial \vec{B}}{\partial t} \\
\nabla \cdot \vec{B} &= 0 & \nabla \times \vec{B} &= \mu_0 \vec{J} + \mu_0\varepsilon_0 \frac{\partial \vec{E}}{\partial t}
\end{aligned}
\]";
pub const FLOW: &str = r#"A question goes this way:

```mermaid
flowchart LR
    A[You ask] --> B{Is it in the cache?}
    B -->|yes| C[Answer at once]
    B -->|no| D[(Database)]
    subgraph engine [The engine]
      D --> E([Model])
      E -.-> F{{Tools}}
      F ==> E
    end
    E --> C
    C --> G((Done))
    style G fill:#4ade80,color:#052e16
```

The model may use its tools as often as it wants."#;
pub const SEQUENCE: &str = r#"And this is what the window and the engine say to each other:

```mermaid
sequenceDiagram
    autonumber
    participant U as You
    participant W as Window
    participant E as Engine
    U->>W: вопрос
    W->>+E: ask {text}
    loop while there is work
        E->>E: run tools
        E-->>W: event
    end
    E-->>-W: done
    Note over W,E: one socket for everything
    W-->>U: answer
```"#;
pub const KINDS: &str = r#"| what | who |
|:--|:--|
| a chat | the engine |

```mermaid
classDiagram
    class Chat {
      +String id
      +Vec~Message~ messages
      +send(text) Result
    }
    class Message {
      +Role role
      +String text
    }
    Chat "1" *-- "many" Message : holds
    Engine ..> Chat : runs
    Engine <|-- LocalEngine
```

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Working : ask
    Working --> Waiting : needs a yes
    Waiting --> Working : allowed
    Working --> Idle : done
    Idle --> [*]
```

```mermaid
pie showData title Tokens
    "Cache" : 72
    "Input" : 18
    "Output" : 10
```"#;
pub const PLANS: &str = r#"```mermaid
gantt
    title Release
    dateFormat YYYY-MM-DD
    section Engine
    Git page      :done, a1, 2026-12-20, 5d
    Diagrams      :active, a2, after a1, 4d
    section Window
    Film          :a3, after a2, 6d
    Voice         :crit, 3d
```

```mermaid
mindmap
  root((Argonaut))
    Engine
      Tools
      Sandbox
    Window
      Chats
      Git
    Sync
```

```mermaid
gitGraph
    commit id: "init"
    branch feature
    commit
    commit
    checkout main
    commit
    merge feature tag: "v0.3"
```"#;
pub const BROKEN: &str = r#"This one is not finished:

```mermaid
flowchart TD
    A[You ask] --> B{Is it
```

The rest of the answer stays as it is."#;
/// Several that work at once; `later` one of them asks for something.
pub fn many(later: bool) -> Vec<Value> {
    let row = |id: &str, title: &str, ago: u64, busy: bool, asks: bool, project: &str| json!({"id": id, "title": title, "updated": now() - ago, "count": 3, "busy": busy, "asks": asks, "project": project});
    let engine = "/home/me/projects/engine";
    let mut out = vec![json!({"chats": [
        row("a", "Why the engine does not build", HOUR / 6, false, false, engine),
        row("b", "Release notes for 0.3", 60_000, true, true, engine),
        row("c", "Port the parser to the new types", 120_000, true, later, "/home/me/projects/parser"),
        row("d", "Which index does this query need", 180_000, true, false, "/home/me/work/shop"),
        row("e", "Перевести письмо", HOUR, false, false, ""),
        row("f", "Move the photos to the new disk", 2 * HOUR, true, true, ""),
        row("g", "Rename the module without breaking anyone", 30 * HOUR, false, false, engine),
        row("h", "A plan for the new parser", 50 * HOUR, false, false, "/home/me/projects/parser"),
    ]})];
    let c = if later {
        json!({"chat": "c", "does": "asks", "step": "9", "why": "run the tests of the parser", "what": "cargo test -p parser", "brief": true, "steps": 15, "last": "", "at": now() - 95_000})
    } else {
        json!({"chat": "c", "does": "runs", "step": "8", "why": "look for the old types", "what": "rg \"OldNode\" src --stats", "steps": 14, "at": now() - 92_000,
            "last": "Two thirds of the modules use the new types now. What is left are the error paths and the printer.\n\nNext I look where the old node is still made by hand."})
    };
    out.push(json!({"tiles": [
        {"chat": "a", "does": "", "steps": 4, "took": 74.2, "last": "Done. A symbol of **zstd** was missing: the crate took the library of the system, and that one is older.\n\nI can pin the version in `Cargo.lock`, if you like."},
        {"chat": "b", "does": "asks", "step": "4", "why": "see what has changed since the last release", "what": "git log --oneline v0.2.0..HEAD", "brief": true, "steps": 3, "last": "", "at": now() - 40_000},
        c,
        {"chat": "d", "does": "writes", "steps": 2, "at": now() - 12_000, "last": "The query filters by `shop_id` and sorts by `created_at`, so one index over both is enough. The one that is there covers only the first, and the database sorts eleven thousand rows by hand each time"},
        {"chat": "e", "does": "", "last": "Dear Ms. Berger,\n\nthank you for your letter of 12 December. We are glad to confirm the date."},
        {"chat": "f", "does": "question", "step": "2", "what": "Some photos are on both disks with different dates. Which one should stay?", "steps": 6, "last": "", "at": now() - 300_000},
        {"chat": "g", "does": "", "error": "the server does not answer: 529, overloaded", "last": ""},
        {"chat": "h", "does": "", "last": "1. Types first, with a test for each.\n2. The reader next, behind a flag.\n3. Then the old one goes."},
    ]}));
    out
}
/// Questions that were kept. `project` is the folder that the front chat works in.
pub fn recipes(project: &str) -> Value {
    let one = |name: &str, from: &str, about: &str, text: &str| json!({"name": name, "from": from, "about": about, "text": text, "fresh": false, "path": ""});
    json!({"recipes": {"project": project, "problem": "", "saved": "", "rows": [
        one("review", "yours", "", "Review {file} as a strict colleague would. Look for {what} first.\nSay what is wrong and where, the worst first. Change nothing."),
        one("commit", "yours", "", "Look at what was changed here and commit it. One change in one commit."),
        one("release-notes", "yours", "what is new, for people who do not read code", "Write what is new since {tag}."),
        one("fix-issue", "claude", "find and fix an issue", "Fix issue {number}."),
        one("bench", "project", "how fast it is now", "Run the benchmarks and compare them with the last ones."),
    ]}})
}
/// What can be named for these letters.
pub fn paths(q: &str) -> Value {
    let found = match q {
        "" => json!([
            {"path": "Cargo.toml", "near": true}, {"path": "src/pack.rs", "near": true},
            {"path": "src/composer/mod.rs"}, {"path": "src/main.rs"}, {"path": "docs/protocol.md"},
            {"path": "assets/logo.png"}, {"path": "src/schedule.rs"}, {"path": "README.md"}]),
        _ => json!([
            {"path": "src/composer/"}, {"path": "src/composer/mod.rs"}, {"path": "src/composer/files.rs"},
            {"path": "src/composer/send.rs"}, {"path": "src/engine/compact.rs"}, {"path": "docs/composer.md"}]),
    };
    json!({"paths": {"chat": "a", "q": q, "found": found}})
}
/// A question that names two files.
/// Chats of two other agents, in five folders.
pub fn foreign() -> Value {
    let day = 24 * HOUR;
    let row = |i: u64, from: &str, title: &str, project: &str, branch: &str, kb: u64| {
        let home = std::env::var("HOME").unwrap_or_default();
        let project = match project {
            "" => String::new(),
            p => format!("{home}/{p}"),
        };
        json!({"id": format!("{from}:{i}"), "from": from, "title": title, "project": project, "branch": branch,
            "at": now() - i * i * day / 9, "size": kb * 1000})
    };
    #[rustfmt::skip]
    let mut rows = vec![
        row(0, "claude", "Why do the sockets hang after a reconnect?", "code/harbor", "main", 2410),
        row(1, "claude", "Port the listener to tokio", "code/harbor", "async-listener", 18_230),
        row(2, "codex", "Write a migration for the sessions table", "code/ledger", "main", 920),
        row(3, "claude", "Слишком долго открывается список заказов, найди почему", "code/ledger", "fix/slow-orders", 7_120),
        row(4, "codex", "Clean up the release script and test it on a fork", "code/ledger", "main", 640),
        row(5, "claude", "Make the site readable on a phone", "sites/blog", "", 3_050),
        row(6, "codex", "Explain the borrow checker error in parser.rs", "code/harbor", "main", 210),
        row(7, "claude", "Rename everything that is called manager", "code/harbor", "names", 41_700),
        row(8, "codex", "What eats the battery of this laptop?", "", "", 88),
        row(9, "claude", "A small shader with rain on glass", "play/rain", "main", 1_330),
    ];
    rows[3]["here"] = json!("c1");
    rows[1]["here"] = json!("c2");
    rows[1]["grown"] = json!(true);
    json!({"bring": {"rows": rows}})
}
pub fn brought(id: &str, problem: &str, left: u64) -> Value {
    let chat = if problem.is_empty() { "c9" } else { "" };
    json!({"brought": {"id": id, "chat": chat, "problem": problem, "left": left}})
}
pub fn with_files() -> Value {
    let mut v = finished();
    let all = v["dialog"]["messages"].as_array_mut().unwrap();
    all.push(json!({"id": "m3", "role": "user", "text": "why does @src/composer/mod.rs:40-80 open twice? see @docs/composer.md too, or write to me@home.org", "at": now(),
        "context": [{"name": "src/composer/mod.rs:40-80", "at": "/p/src/composer/mod.rs"}, {"name": "docs/composer.md", "at": "/p/docs/composer.md"}, {"name": "clipboard"}]}));
    all.push(json!({"id": "m4", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "took": 4.0,
        "parts": [{"type": "text", "text": "Both keys lead to the same function, and nothing says that it is open already."}]}));
    v
}
/// The first answers there are.
pub fn first_day() -> Value {
    let all = json!({"answers": 3, "input": 48_200, "output": 2_100, "cached": 30_000, "cost": 0.21, "steps": 9, "added": 12, "removed": 4});
    let with = |k: &str, v: Value| {
        let mut all = all.clone();
        all[k] = v;
        all
    };
    let mut day = with("day", "2026-12-30".into());
    day["models"] = json!([{"model": "xvii/claude-opus-5-6", "tokens": 50_300, "cost": 0.21}]);
    let mut hours = vec![vec![0u64; 24]; 7];
    hours[2][15] = 3;
    json!({"spending": {
        "today": "2026-12-30", "total": all, "days": [day], "models": [with("id", "xvii/claude-opus-5-6".into())],
        "hours": hours, "currency": "USD", "projects": [with("path", "".into())], "chats": [with("chat", "a".into())],
        "streak": 1, "longestStreak": 1, "longest": 74.2, "longestChat": "a", "month": 0.21, "stop": true
    }})
}
/// A year of work that never was.
pub fn spending(days: i64) -> Value {
    // the same dice each time
    let mut seed = 7u64;
    let mut dice = move || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let today = argonaut_client::spent::number("2026-12-30").unwrap();
    let models = [
        ("xvii/claude-opus-5-6", 0.52, 11.0),
        ("xvii/claude-haiku-5-5", 0.2, 1.1),
        ("xvii/gpt-5.5", 0.14, 7.0),
        ("home/qwen3-coder", 0.09, 0.),
        ("xvii/gemini-3-pro", 0.05, 5.),
    ];
    let whole = |v: &mut Value, a: &Value| {
        for (k, n) in a.as_object().unwrap() {
            if k == "cost" {
                v[k] = json!(v[k].as_f64().unwrap_or(0.) + n.as_f64().unwrap())
            } else if let Some(n) = n.as_u64() {
                v[k] = json!(v[k].as_u64().unwrap_or(0) + n)
            }
        }
    };
    let (mut rows, mut total, mut by, mut hours) = (
        vec![],
        json!({}),
        vec![json!({}); models.len()],
        vec![vec![0u64; 24]; 7],
    );
    for ago in (0..330i64).rev() {
        let d = today - ago;
        let week = argonaut_client::spent::weekday(d);
        let free = dice() < if week > 4 { 0.62 } else { 0.14 } || (150..163).contains(&ago);
        let grows = 0.25 + 0.75 * (330 - ago) as f64 / 330.;
        if free && ago > 11 {
            continue;
        }
        let n = (dice() * dice() * 52. * grows) as u64 + 2;
        let tokens = n as f64 * (38_000. + 60_000. * dice());
        let mut parts = vec![];
        for (i, (id, part, price)) in models.iter().enumerate() {
            let t = (tokens * part * (0.4 + 1.2 * dice())) as u64;
            let cost = t as f64 * price / 9e6;
            parts.push(json!({"model": id, "tokens": t, "cost": cost}));
            if ago < days {
                whole(
                    &mut by[i],
                    &json!({"answers": (n as f64 * part) as u64, "input": t * 96 / 100, "output": t * 4 / 100, "cached": t * 70 / 100, "cost": cost, "steps": n * 3}),
                )
            }
        }
        let sum: u64 = parts.iter().map(|p| p["tokens"].as_u64().unwrap()).sum();
        let cost: f64 = parts.iter().map(|p| p["cost"].as_f64().unwrap()).sum();
        let (y, m, day) = argonaut_client::spent::date(d);
        let mut row = json!({"answers": n, "input": sum * 96 / 100, "output": sum * 4 / 100, "cached": sum * 70 / 100, "cost": cost, "steps": n * 7, "added": n * 31, "removed": n * 12});
        if ago < days {
            whole(&mut total, &row);
        }
        row["day"] = format!("{y}-{m:02}-{day:02}").into();
        row["models"] = parts.into();
        rows.push(row);
        for _ in 0..n {
            let h = 9. + 15. * (dice() + dice() + dice()) / 3. + if week > 4 { 2. } else { 0. };
            hours[week as usize][h as usize % 24] += 1
        }
    }
    let models: Vec<_> = models
        .iter()
        .zip(by)
        .map(|(m, mut v)| {
            v["id"] = m.0.into();
            v
        })
        .collect();
    let part = |of: f64| {
        let mut v = json!({});
        for (k, n) in total.as_object().unwrap() {
            v[k] = match k.as_str() {
                "cost" => json!(n.as_f64().unwrap() * of),
                _ => json!((n.as_f64().unwrap() * of) as u64),
            }
        }
        v
    };
    let place = |path: &str, of: f64| {
        let mut v = part(of);
        v["path"] = path.into();
        v
    };
    let chat = |id: &str, of: f64| {
        let mut v = part(of);
        v["chat"] = id.into();
        v
    };
    json!({"spending": {
        "today": "2026-12-30", "total": total, "days": rows, "models": models, "hours": hours, "currency": "USD",
        "projects": [place("/home/me/projects/engine", 0.41), place("/home/me/projects/parser", 0.27), place("/home/me/work/shop", 0.19), place("", 0.13)],
        "chats": [chat("a", 0.17), chat("h", 0.12), chat("c", 0.1), chat("d", 0.06), chat("g", 0.05), chat("f", 0.03)],
        "saved": 412.6, "streak": 12, "longestStreak": 31, "longest": 2840.0, "longestChat": "h",
        "guessed": 61, "month": 82.4, "limit": 100.0, "stop": true, "back": days
    }})
}
/// The same as it comes when it is opened: what a step has printed is not there.
pub fn unprinted() -> Value {
    let mut v = finished();
    let p = &mut v["dialog"]["messages"][1]["parts"][4];
    p["lazy"] = true.into();
    p.as_object_mut().unwrap().remove("output");
    v
}
pub fn whole() -> Value {
    json!({"detail": {"chat": "a", "part": finished()["dialog"]["messages"][1]["parts"][4]}})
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
/// A step in another folder than that of the chat, and the question of the agent to go there.
pub fn elsewhere(asked: bool) -> Value {
    let part = match asked {
        true => {
            json!({"type": "tool", "id": "s2", "name": "work_in", "state": "ask", "at": now(), "command": "/home/me/projects/landing", "why": "The page is a project of its own, the rest of the work is there.", "elsewhere": "/home/me/projects/landing"})
        }
        false => {
            json!({"type": "tool", "id": "s2", "name": "", "state": "ask", "at": now(), "command": "cd ~/projects/landing && npm create vite@latest .", "why": "The page gets a folder of its own.", "elsewhere": "/home/me/projects/landing", "place": "outside", "outside": true})
        }
    };
    json!({"dialog": {"id": "c", "model": "alias:smart", "mode": "agent", "project": "/home/me/Desktop", "messages": [
        user("m1", "make a page for the release"),
        {"id": "m2", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "busy": "asks",
            "run": {"id": "r", "seq": 3, "steps": 2},
            "parts": [{"type": "text", "text": "I begin with an empty project."}, part]}
    ]}})
}
/// Nobody is asked about anything.
pub fn skips() -> Value {
    let mut all = begin();
    let mut config = all.remove(2);
    config["config"]["agent"]["skip"] = true.into();
    config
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
/// The same work as it goes on: `step` says how far it is, `said` how much of the answer is there,
/// and `at` when it was asked.
pub fn story(step: usize, said: usize, at: u64) -> Value {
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
        7 => parts.push(cmd(
            "running",
            json!({"began": at, "terminal": true, "output": ""}),
        )),
        _ => parts.push(cmd(
            "done",
            json!({"code": 0, "took": 14.2, "output": "test result: ok. 41 passed\n"}),
        )),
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
/// The earlier part of a chat in pieces. `step` 0: they are only told, later they get smaller.
pub fn pieces(seq: u64, step: usize) -> Value {
    let mut v = weighed(seq).pop().unwrap();
    let told = [
        ("the start: what the cache is for", 3, [0, 0, 1]),
        ("Почему старт медленный", 1, [0, 1, 3]),
        ("a hash for every parsed file", 2, [0, 1, 2]),
        ("the place of the cache and its version", 3, [0, 0, 0]),
        ("tests on the big project, two fixes", 2, [0, 0, 0]),
    ];
    let inspection = &mut v["inspection"];
    if step == 0 {
        inspection["ready"] = json!(told.len());
        return v;
    }
    let rows: Vec<_> = told
        .iter()
        .enumerate()
        .map(|(i, (title, weight, levels))| json!({"id": format!("p{i}"), "title": title, "weight": weight, "level": levels[step - 1], "messages": 4}))
        .collect();
    inspection["view"] = json!({"id": "v", "at": now(), "method": "model", "model": "Haiku 5.5", "before": 148_000, "after": 61_000, "covered": 20, "results": 3, "layers": rows});
    v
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
    let mut by_command = edit("s6", "Cargo.lock", 6, 6, "applied");
    by_command["by"] = json!("s5");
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
            edit("s5", "tests/pack.rs", 31, 0, "applied"), by_command],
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
/// An answer is on its way in all of these.
pub fn all_busy(ids: &[&str]) -> Value {
    let mut rows = chats();
    for r in &mut rows {
        r["busy"] = ids.iter().any(|id| r["id"] == *id).into()
    }
    json!({"chats": rows})
}
/// A chat where several commands run at once, each on a screen of its own that is full.
pub fn shells(chat: &str, n: usize, before: usize) -> Vec<Value> {
    let mut messages = vec![];
    for i in 0..before {
        messages.push(json!({"id": format!("q{i}"), "role": "user", "at": now(), "text": format!("and what about part {i}?")}));
        let parts = finished()["dialog"]["messages"][1]["parts"].clone();
        messages.push(json!({"id": format!("a{i}"), "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "took": 9.0, "parts": parts}));
    }
    let steps: Vec<Value> = (0..n)
        .map(|i| json!({"type": "tool", "id": format!("{chat}-t{i}"), "name": "", "why": format!("Watch log {i}"), "state": "running", "terminal": true, "at": now(), "began": now() - 9000, "command": format!("tail -f /tmp/log-{i}"), "output": ""}))
        .collect();
    messages.push(json!({"id": "m1", "role": "user", "at": now(), "text": "watch all of them"}));
    messages.push(json!({"id": "m2", "role": "assistant", "at": now(), "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "busy": "runs a command", "run": {"id": "r", "seq": 3, "steps": 2}, "parts": steps}));
    let mut out = vec![
        json!({"dialog": {"id": chat, "model": "alias:smart", "mode": "agent", "messages": messages}}),
    ];
    out.extend((0..n).map(|i| screen(chat, i, 0)));
    out
}
/// What one of them shows after `tick` lines.
pub fn screen(chat: &str, i: usize, tick: usize) -> Value {
    let line = |n: usize| {
        json!([
            {"t": format!("{:>6} ", n), "f": 8},
            {"t": "INFO ", "f": 2, "s": 1},
            {"t": format!("request {} took {} ms ", n * 7, n % 90), "f": null},
            {"t": "path=/v1/messages status=200", "f": "#8aadf4"},
        ])
    };
    let lines: Vec<Value> = (0..24).map(|r| line(tick + r)).collect();
    json!({"terminal": {"chat": chat, "step": format!("{chat}-t{i}"), "seq": tick + 1, "cols": 90, "rows": 24, "cwd": "/home/me/projects/engine", "elapsed": 9, "first": 0, "bottom": tick, "end": tick, "top": tick, "cursor": [23, 4], "lines": lines}})
}

// ── the film ──
/// The list of three chats, while some of them work.
pub fn crew(works: &[&str]) -> Value {
    const NAMES: [(&str, &str); 3] = [
        ("a", "Why the engine does not build"),
        ("b", "Make the parser faster"),
        ("c", "Look after the servers"),
    ];
    let chat = |(id, title): &(&str, &str)| json!({"id": id, "title": title, "updated": now(), "count": 4, "busy": works.contains(id)});
    json!({"chats": NAMES.iter().map(chat).collect::<Vec<_>>()})
}
/// Each of them runs a command: the tests, a measurement, and something that looks after servers.
pub fn mate(id: &str, began: u64) -> Value {
    let (asked, said, why, command) = match id {
        "a" => (
            "fix the build, then run all tests",
            "It builds again. Now all of the tests.",
            "Run every test",
            "cargo test --workspace",
        ),
        "b" => (
            "make the parser twice as fast",
            "Two loops are one now. Let me measure it.",
            "Measure it",
            "cargo bench parser",
        ),
        _ => (
            "tell me when a server is slow",
            "I watch all four of them.",
            "Watch the servers",
            "./watch --all",
        ),
    };
    json!({"dialog": {"id": id, "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/engine", "messages": [
        {"id": "m1", "role": "user", "at": began, "text": asked},
        {"id": "m2", "role": "assistant", "at": began, "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "busy": "runs a command",
            "run": {"id": "r", "seq": 3, "steps": 2}, "parts": [
                {"type": "text", "text": said},
                {"type": "tool", "id": format!("{id}-t"), "name": "", "why": why, "state": "running", "terminal": true, "at": began, "began": began, "command": command, "output": ""}]}
    ]}})
}
const DIM: u8 = 8;
const ROWS: usize = 15;
fn letters(t: impl Into<String>, f: impl Into<Value>, bold: bool) -> Value {
    json!({"t": t.into(), "f": f.into(), "s": bold as u8})
}
fn shown(chat: &str, tick: usize, lines: Vec<Vec<Value>>) -> Value {
    json!({"terminal": {"chat": chat, "step": format!("{chat}-t"), "seq": tick + 1, "cols": 46, "rows": ROWS, "cwd": "/home/me/projects/engine", "elapsed": tick.saturating_sub(330) / 30, "first": 0, "bottom": tick, "end": tick, "top": tick, "cursor": [ROWS - 1, 0], "lines": lines}})
}
/// The command of the story, on a screen of its own.
pub fn tested(tick: usize) -> Value {
    let mut all = busy(tick * 2)[0].clone();
    let t = &mut all["terminal"];
    (t["chat"], t["step"], t["elapsed"]) = ("a".into(), "s3".into(), (tick / 9).into());
    let rows = t["lines"].as_array().expect("lines").len();
    // it fills from above
    let lines = t["lines"].as_array_mut().expect("lines");
    for r in lines.iter_mut().skip((tick * 2).min(rows)) {
        *r = json!([])
    }
    all
}
/// A number that only looks like chance.
fn chance(n: usize) -> usize {
    let n = (n as u64 + 7).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    ((n ^ (n >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 40) as usize
}
/// What their terminals show. `tick` is a thirtieth of a second.
pub fn busy(tick: usize) -> Vec<Value> {
    const OF: [&str; 7] = ["parser", "pack", "cache", "index", "query", "wire", "store"];
    const DOES: [&str; 8] = [
        "reads_a_long_file",
        "keeps_its_order",
        "gives_up_in_time",
        "finds_every_word",
        "is_the_same_again",
        "holds_when_full",
        "tells_what_is_wrong",
        "starts_anew",
    ];
    let tests = (0..ROWS).map(|r| {
        let n = tick / 2 + r;
        vec![
            letters("test ", DIM, false),
            letters(
                format!("{}::{} ", OF[chance(n) % 7], DOES[chance(n * 3 + 1) % 8]),
                Value::Null,
                false,
            ),
            letters("... ", DIM, false),
            letters("ok", 2, true),
        ]
    });
    let bars = (0..ROWS).map(|r| {
        const NAMES: [&str; 5] = ["tokens", "tree", "names", "types", "whole"];
        if r % 3 == 2 {
            return vec![];
        }
        let i = r / 3;
        if r % 3 == 0 {
            let ms = 41.8
                / (1.
                    + (tick.saturating_sub(490) as f32 / 18. - i as f32 * 0.4).clamp(0., 4.) * 0.3);
            return vec![
                letters(format!("{:<9}", NAMES[i]), Value::Null, true),
                letters(format!("{ms:>6.1} ms "), 6, false),
                letters(format!("{:>+5.0}%", (ms / 41.8 - 1.) * 100.), 2, true),
            ];
        }
        let full = (((tick as f32 * 0.9 + i as f32 * 9.) % 60.) * 0.75) as usize;
        let full = full.min(36);
        const WARM: [&str; 5] = ["#8aadf4", "#91d7e3", "#a6da95", "#eed49f", "#f5a97f"];
        vec![
            letters("━".repeat(full), WARM[i], true),
            letters("━".repeat(36 - full), DIM, false),
        ]
    });
    let load = (0..ROWS).map(|r| {
        const AT: [&str; 4] = ["ams-1", "ams-2", "fra-1", "hel-1"];
        if r % 4 == 3 || r / 4 > 3 {
            return vec![];
        }
        let i = r / 4;
        let wave = |x: f32| {
            let x = x + i as f32 * 5.;
            ((x * 0.31).sin() + (x * 0.17 + 2.).sin() * 0.8 + 1.8) / 3.6
        };
        if r % 4 == 0 {
            let ms = 12. + wave(tick as f32 * 0.25 + 30.) * 30.;
            let mut line = vec![
                letters("● ", 2, false),
                letters(format!("{}  ", AT[i]), Value::Null, true),
            ];
            line.extend([
                letters(
                    format!("{ms:>4.0} ms  "),
                    if ms > 36. { 3 } else { 6 },
                    false,
                ),
                letters(
                    format!("{} requests", 900 + chance(tick / 8 + i) % 300),
                    DIM,
                    false,
                ),
            ]);
            return line;
        }
        // two rows of blocks, the upper one is what does not fit into the lower one
        let row: String = (0..36)
            .map(|x| {
                let high = wave(x as f32 + tick as f32 * 0.25) * 16.;
                let part = if r % 4 == 1 { high - 8. } else { high };
                [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][part.round().clamp(0., 8.) as usize]
            })
            .collect();
        const INK: [&str; 4] = ["#c6a0f6", "#8aadf4", "#8bd5ca", "#f5bde6"];
        vec![letters(row, INK[i], false)]
    });
    vec![
        shown("a", tick, tests.collect()),
        shown("b", tick, bars.collect()),
        shown("c", tick, load.collect()),
    ]
}

/// What the user has run in the chat themselves: it goes on, or it is over.
/// A command of the user that went wrong.
pub fn broken() -> Value {
    let mut v = by_hand(false).remove(0);
    let all = v["dialog"]["messages"].as_array_mut().unwrap();
    let step = &mut all.last_mut().unwrap()["parts"][0];
    step["code"] = 101.into();
    step["output"] = "running 3 tests\ntest queue::nothing_is_lost ... FAILED\n\nthread 'queue::nothing_is_lost' panicked at src/queue.rs:81:9:\nassertion failed: left == right".into();
    v
}
/// The same in a terminal of their own.
pub fn fails(id: &str) -> Value {
    let mut v = prompt(id);
    let t = &mut v["terminal"];
    t["seq"] = 2.into();
    t["over"] = json!({"n": 1, "command": "cargo build --release", "code": 101, "bad": true});
    v
}
pub fn by_hand(runs: bool) -> Vec<Value> {
    let mut chat = finished();
    let mut step = tool("h1", "", json!({}), json!({}));
    step["command"] = "cargo test -p engine".into();
    step["cwd"] = "/home/me/projects/engine".into();
    step["terminal"] = true.into();
    step["began"] = (now() - 3000).into();
    step["state"] = if runs { "running" } else { "done" }.into();
    if !runs {
        step["code"] = 0.into();
        step["took"] = 4.2.into();
        step["output"] = "running 3 tests\ntest clock::it_wakes_up ... ok\ntest queue::the_first_is_first ... ok\ntest queue::nothing_is_lost ... ok\n\ntest result: ok. 3 passed; 0 failed".into()
    }
    let said = json!({"id": "h0", "role": "user", "at": now(), "text": "", "parts": [step]});
    chat["dialog"]["messages"]
        .as_array_mut()
        .unwrap()
        .push(said);
    let mut out = vec![chat];
    if runs {
        let green = |name: &str| json!([{"t": format!("test {name} ... ")}, {"t": "ok", "f": 2}]);
        out.push(json!({"terminal": {"chat": "a", "step": "h1", "seq": 1, "cols": 90, "rows": 24, "elapsed": 3, "cwd": "/home/me/projects/engine",
            "cursor": [4, 0], "lines": [[{"t": "   Compiling", "f": 10, "s": 1}, {"t": " engine v0.4.0"}], [], [{"t": "running 3 tests"}], green("clock::it_wakes_up")]}}))
    }
    out
}
/// A shell beside the chats that waits for a line.
pub fn prompt(id: &str) -> Value {
    json!({"terminal": {"chat": "", "step": id, "seq": 1, "cols": 90, "rows": 14, "title": "~/projects/engine", "cwd": "/home/me/projects/engine", "pastes": true,
        "first": 0, "bottom": 40, "top": 40, "end": 54, "cursor": [7, 11], "lines": [
            [{"t": "engine", "f": 12, "s": 1}, {"t": " on "}, {"t": " main", "f": 13}, {"t": " ❯ ", "f": 2}, {"t": "git status"}],
            [{"t": "On branch main"}],
            [{"t": "Changes not staged for commit:"}],
            [{"t": "\tmodified:   src/queue.rs".replace('\t', "        "), "f": 1}],
            [{"t": "no changes added to commit (use "}, {"t": "\"git add\"", "s": 2}, {"t": ")"}],
            [],
            [{"t": "engine", "f": 12, "s": 1}, {"t": " on "}, {"t": " main", "f": 13}],
            [{"t": "❯ ", "f": 2}, {"t": "cargo", "f": 4}, {"t": " run"}, {"t": " --release", "f": 8}]]}})
}
/// A program that draws all of it: frames, wide letters, the other way round.
pub fn drawn(id: &str) -> Value {
    let wide = 46;
    let edge = |a: &str, z: &str| json!([{"t": format!("{a}{}{z}", "─".repeat(wide)), "f": 6}]);
    let row = |text: &str, more: Value| {
        let long = text
            .chars()
            .map(|c| if c > '\u{2fff}' { 2 } else { 1 })
            .sum::<usize>();
        let mut inside = json!({"t": format!(" {text}{}", " ".repeat(wide - 1 - long))});
        for (k, v) in more.as_object().unwrap() {
            inside[k] = v.clone()
        }
        json!([{"t": "│", "f": 6}, inside, {"t": "│", "f": 6}])
    };
    json!({"terminal": {"chat": "", "step": id, "seq": 2, "cols": 90, "rows": 14, "title": "htop", "cwd": "/home/me/projects/engine", "alternate": true, "arrows": true,
        "lines": [
            edge("┌", "┐"),
            row("PID  CPU  MEM  COMMAND", json!({"s": 1})),
            edge("├", "┤"),
            row("412  31%  2.1  engine serve", json!({"s": 4})),
            row("977   4%  0.8  日本語の名前", json!({})),
            row("1204  1%  0.2  кириллица", json!({"b": "#3b4261"})),
            edge("└", "┘"),
            [{"t": "F1", "s": 1}, {"t": "Help ", "f": 0, "b": 6}, {"t": "F9", "s": 1}, {"t": "Kill ", "f": 0, "b": 6}]]}})
}

/// A repository in the middle of some work.
pub fn repo(project: &str, against: &str, waits: bool, ahead: u64) -> Value {
    let file = |path: &str, state: &str, added: u64, removed: u64| {
        json!({"path": path, "from": if state == "moved" { "src/wire.rs" } else { "" }, "state": state,
            "staged": false, "added": added, "removed": removed, "binary": path.ends_with(".png"),
            "secret": path == ".env", "seal": "1"})
    };
    let files = match against {
        _ if !waits => vec![],
        "chat" => vec![file("src/listener.rs", "changed", 11, 6)],
        _ => vec![
            file(".env", "new", 3, 0),
            file("README.md", "changed", 4, 1),
            file("assets/harbour.png", "new", 0, 0),
            file("src/link.rs", "moved", 2, 2),
            file("src/listener.rs", "changed", 11, 6),
            file("src/old/poll.rs", "gone", 0, 88),
            file("tests/drop_order.rs", "new", 41, 0),
        ],
    };
    let now = now();
    let commit = |id: &str, title: &str, hours: u64, pushed: bool| json!({"id": id, "title": title, "at": now - hours * 3_600_000, "who": "Mara Lind", "pushed": pushed});
    let branch = |name: &str, hours: u64| json!({"name": name, "at": now - hours * 3_600_000, "upstream": format!("origin/{name}")});
    json!({"git": {"chat": "a", "project": project, "against": against, "root": project, "prefix": "", "branch": "drop-order",
        "born": true, "upstream": "origin/drop-order", "ahead": ahead, "behind": 0, "base": "origin/main", "waiting": files.len(),
        "files": files, "remote": true, "host": "gitlab.com", "repo": "harbour/harbour", "doing": null,
        "log": [
            commit("9c1f2ab", "fix: the writer is dropped after the last frame", 1, ahead < 1),
            commit("77e0d41", "test: a frame that is cut in two", 3, ahead < 2),
            commit("b0a9913", "feat: frames are packed with zstd", 26, true),
            commit("41d7c08", "docs: how a port is chosen", 51, true),
            commit("0e55fa2", "fix: wait for the socket before the first write", 75, true),
            commit("e1b2c77", "refactor: one place for all timeouts", 99, true)],
        "branches": [branch("drop-order", 1), branch("main", 26), branch("packed-frames", 30), branch("one-timeout", 120)]}})
}
pub fn diff(project: &str, whole: bool) -> Value {
    let head = "use std::{net::TcpListener, sync::Arc};\n\nuse crate::{frame::Frame, link::Link};\n\n/// Waits for links, and hands every one of them to a thread of its own.\n";
    let text = "@@ -12,12 +12,17 @@ impl Listener {\n     pub fn serve(self: Arc<Self>) -> io::Result<()> {\n         for socket in self.inner.incoming() {\n-            let link = Link::new(socket?);\n-            let me = self.clone();\n-            thread::spawn(move || me.talk(link));\n+            let link = Link::new(socket?, self.limit);\n+            let me = Arc::clone(&self);\n+            // the writer must outlive the last frame, so it is dropped by hand\n+            let work = thread::spawn(move || {\n+                let writer = me.talk(link);\n+                drop(writer)\n+            });\n+            self.works.lock().unwrap().push(work);\n         }\n         Ok(())\n     }\n \n     fn limit(&self) -> usize {\n-        4096\n+        64 * 1024\n     }\n@@ -48,5 +53,5 @@ impl Drop for Listener {\n     fn drop(&mut self) {\n-        self.stop.store(true, Ordering::Relaxed);\n-        // nobody waits for the threads\n+        self.stop.store(true, Ordering::Release);\n+        for work in self.works.get_mut().unwrap().drain(..) { let _ = work.join(); }\n     }\n }\n";
    let text = match whole {
        true => {
            let lines: String = head.lines().map(|l| format!(" {l}\n")).collect();
            let places = text.split_inclusive('\n').filter(|l| !l.starts_with("@@"));
            let all = lines + &places.collect::<String>();
            let side = |other: char| all.lines().filter(|l| !l.starts_with(other)).count();
            format!("@@ -1,{} +1,{} @@\n{all}", side('+'), side('-'))
        }
        false => text.to_owned(),
    };
    json!({"gitDiff": {"chat": "a", "project": project, "against": "work", "path": "src/listener.rs", "whole": whole, "diff": text}})
}
pub fn git_said(project: &str, act: &str, ok: bool, text: &str) -> Value {
    json!({"gitSaid": {"chat": "a", "project": project, "act": act, "ok": ok, "text": text}})
}

/// Three models answer the same: who is done already, and who has changed what.
pub const RIVALS: [(&str, &str, &str); 3] = [
    ("x0", "xvii/claude-opus-5-6", "Claude Opus 5.6"),
    ("x1", "xvii/claude-sonnet-5-6", "Claude Sonnet 5.6"),
    ("x2", "home/qwen3-32b", "Qwen3 32B"),
];
const JUMPS: &str = "the list jumps when a row is opened, find out why and fix it";
pub fn race(done: [bool; 3]) -> Vec<Value> {
    let mut rows: Vec<Value> = RIVALS
        .iter()
        .enumerate()
        .map(|(i, (id, model, _))| {
            json!({"id": id, "title": "The list jumps when a row opens", "updated": now(), "count": 2, "model": model,
                "busy": !done[i], "race": "r1", "project": "/home/me/projects/engine"})
        })
        .collect();
    rows.extend(chats());
    let mut all = vec![json!({"chats": rows})];
    all.extend((0..3).map(|i| rival(i, done[i])));
    all
}
fn rival(i: usize, done: bool) -> Value {
    let (id, model, name) = RIVALS[i];
    let say = [
        "The height of a row is measured **before** its text is wrapped, so the list keeps the old one until the next frame.\n\nNow it is measured again when a row opens, in `rows.rs`, and what is read stays where it is. All 41 tests pass.",
        "`splice` tells the list only how many rows there are. I call `remeasure` for the row that was opened, and the jump is gone.",
        "I have moved the measuring into the row itself. The list now waits for it, which costs a frame.",
    ][i];
    let (added, removed) = [(14, 3), (4, 1), (38, 22)][i];
    let edit = tool(
        &format!("e{i}"),
        "edit_file",
        json!({"path": "src/rows.rs"}),
        json!({"change": {"path": "/home/me/projects/engine/src/rows.rs", "shown": "src/rows.rs", "added": added, "removed": removed},
            "diff": "@@ -41,3 +41,4 @@\n     let row = self.rows.get(i);\n-    self.list.splice(i..i + 1, 1);\n+    self.list.splice(i..i + 1, 1);\n+    self.list.remeasure(i);\n     cx.notify()"}),
    );
    let mut answer = json!({"id": format!("m{i}"), "role": "assistant", "at": now() - 21_000, "model": model, "name": name,
        "run": {"id": format!("r{i}"), "seq": 4, "steps": 3},
        "parts": [
            tool(&format!("s{i}"), "read_file", json!({"path": "src/rows.rs"}), json!({"why": "read a file", "command": "read_file src/rows.rs", "output": "use gpui::*;"})),
            edit]});
    if done {
        answer["took"] = json!([38.4, 12.1, 71.][i]);
        let (wrote, cost) = [(1840, "0.1240"), (620, "0.0310"), (3910, "0")][i];
        answer["receipt"] = json!({"reported": {"input": 21_000, "output": wrote}, "cost": {"currency": "USD", "amount": cost}});
        answer["parts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "text", "text": say}))
    } else {
        answer["busy"] = json!("working")
    }
    json!({"dialog": {"id": id, "model": model, "mode": "free", "trusted": false, "project": "/home/me/projects/engine",
        "race": {"id": "r1", "of": "", "at": i, "n": 3, "mode": "agent", "copy": true},
        "messages": [{"id": "q", "role": "user", "at": now() - 22_000, "text": JUMPS}, answer]}})
}
/// One of them goes on.
pub fn taken() -> Value {
    let mut d = rival(1, true);
    let c = &mut d["dialog"];
    c["race"] = Value::Null;
    c["mode"] = json!("agent");
    c["messages"][0]["beat"] =
        json!([{"model": RIVALS[0].1, "took": 38.4}, {"model": RIVALS[2].1, "took": 71.}]);
    d
}
/// A question from the small window: it is answered, and has an answer.
pub fn quick(done: bool) -> Vec<Value> {
    let text = match done {
        false => "It is **04:12** in Tokyo, on Saturday",
        true => {
            "It is **04:12** in Tokyo, on Saturday: nine hours ahead of you.\n\n| where | time |\n|:--|--:|\n| Tokyo | 04:12 |\n| here | 19:12 |\n\nA call at 09:00 there is midnight for you."
        }
    };
    let mut answer = json!({"id": "m2", "role": "assistant", "at": now() - 4000, "model": "xvii/claude-haiku-5-5", "name": "Claude Haiku 5.5", "busy": "writes",
        "parts": [{"type": "text", "text": text}]});
    let mut row = chats()[0].clone();
    row["id"] = "q1".into();
    row["title"] = "how late is it in Tokyo?".into();
    row["busy"] = (!done).into();
    if done {
        answer["busy"] = "".into();
        answer["took"] = 2.4.into()
    }
    let mut rows = vec![row];
    rows.extend(chats());
    vec![
        json!({"chats": rows}),
        json!({"dialog": {"id": "q1", "model": "alias:fast", "mode": "agent", "messages": [
            user("m1", "how late is it in Tokyo?"), answer]}}),
    ]
}
/// The same one wants to run something.
pub fn quick_asks() -> Value {
    json!({"dialog": {"id": "q1", "model": "alias:fast", "mode": "agent", "messages": [
        user("m3", "restart the network"),
        {"id": "m4", "role": "assistant", "at": now(), "model": "xvii/claude-haiku-5-5", "name": "Claude Haiku 5.5", "busy": "asks",
            "parts": [{"type": "tool", "id": "s2", "name": "", "state": "ask", "at": now(), "command": "systemctl restart NetworkManager", "why": "It hangs on the old address."}]}
    ]}})
}

/// All lines of a file as a diff: each one with its sign, and nothing else.
fn wholly(lines: &str) -> String {
    let side = |other: char| lines.lines().filter(|l| !l.starts_with(other)).count();
    let (old, new) = (side('+'), side('-'));
    let first = |n: usize| n.min(1);
    format!("@@ -{},{old} +{},{new} @@\n{lines}", first(old), first(new))
}
const LISTENER: &str = include_str!("film/listener.diff");
const TESTS: &str = include_str!("film/drop_order.diff");
const LINK: &str = include_str!("film/link.diff");
const AGAIN: &str = include_str!("film/listener-again.diff");
fn lines(diff: &str, sign: char) -> usize {
    diff.lines().filter(|l| l.starts_with(sign)).count()
}
/// The steps of a chat, and the files around each of them.
pub fn reel(back: bool) -> Vec<Value> {
    let now = now();
    let at = |minutes: u64| now - minutes * 60_000;
    let turn = |id: &str, path: &str, state: &str, diff: &str| json!({"id": id, "path": path, "state": state, "added": lines(diff, '+'), "removed": lines(diff, '-')});
    let edit = |id: &str, at: u64, say: &str, why: &str, files: Value| json!({"id": id, "kind": "edit", "message": if at < now - 20 * 60_000 {"m1"} else {"m2"}, "at": at, "say": say, "why": why, "files": files});
    let command = |id: &str,
                   at: u64,
                   why: &str,
                   command: &str,
                   code: i64,
                   took: f64,
                   output: &str| json!({"id": id, "kind": "command", "message": if at < now - 20 * 60_000 {"m1"} else {"m2"}, "at": at, "why": why, "command": command, "code": code, "took": took, "output": output, "files": []});
    let mut moved = command(
        "s6",
        at(11),
        "one timeout for all of them",
        "sed -i 's/Duration::from_secs(30)/crate::WAIT/' src/link.rs src/poll.rs && git mv src/old/poll.rs src/poll.rs",
        0,
        0.2,
        "",
    );
    moved["files"] = json!([
        turn("s6a", "src/link.rs", "changed", LINK),
        turn("s6b", "src/old/poll.rs", "gone", "-a\n-b\n")
    ]);
    let mut shots = vec![
        command(
            "s1",
            at(42),
            "what fails and where",
            "cargo test --test frames",
            101,
            8.4,
            "running 6 tests\ntest frames::cut_in_two ... ok\ntest frames::empty ... ok\ntest frames::last_one_arrives ... FAILED\ntest frames::many ... ok\n\nfailures:\n    frames::last_one_arrives: the writer was dropped before the last frame\n\ntest result: FAILED. 5 passed; 1 failed; finished in 0.41s",
        ),
        edit(
            "s2",
            at(40),
            "The listener lets its threads go and never waits for them. So the writer can be dropped while a frame is still on its way. I keep the handles and wait for them in `drop`.",
            "wait for every thread",
            json!([turn("s2", "src/listener.rs", "changed", LISTENER)]),
        ),
        edit(
            "s3",
            at(38),
            "Now a test that is red without this.",
            "a test for it",
            json!([turn("s3", "tests/drop_order.rs", "new", TESTS)]),
        ),
        command(
            "s4",
            at(36),
            "do they pass now",
            "cargo test",
            0,
            21.0,
            "running 31 tests\n...............................\ntest result: ok. 31 passed; 0 failed; finished in 2.10s",
        ),
        edit(
            "s5",
            at(13),
            "A thread that hangs would keep the whole program from ending, so there is a limit now.",
            "no wait without an end",
            json!([turn("s5", "src/listener.rs", "changed", AGAIN)]),
        ),
        moved,
        command(
            "s7",
            at(9),
            "everything once more",
            "cargo test && cargo clippy --all-targets",
            0,
            34.0,
            "running 33 tests\n.................................\ntest result: ok. 33 passed; 0 failed; finished in 2.31s\n    Finished `dev` profile in 12.02s",
        ),
    ];
    if back {
        shots.push(json!({"id": "b1", "kind": "back", "to": "s4", "at": at(0), "files": [turn("b1", "src/listener.rs", "changed", AGAIN)]}))
    }
    let asks = json!([{"message": "u1", "text": "The last frame is lost when the listener goes first. Find out why and fix it.", "at": at(43)},
        {"message": "u2", "text": "Good. And what if a thread hangs for ever?", "at": at(14)}]);
    let frame = |id: &str, diff: &str| json!({"id": id, "diff": wholly(diff)});
    let frames = json!([frame("s2", LISTENER), frame("s3", TESTS), frame("s5", AGAIN), frame("s6a", LINK), frame("b1", AGAIN),
        {"id": "s6b", "problem": "there is no copy of it any more"}]);
    vec![
        json!({"film": {"chat": "a", "shots": shots, "asks": asks}}),
        json!({"film": {"chat": "a", "frames": frames}}),
    ]
}
pub fn returns(done: bool) -> Value {
    let file = |path: &str, how: &str, added: u64, removed: u64| json!({"path": path, "how": how, "added": added, "removed": removed});
    json!({"film": {"chat": "a", "back": {"to": "s4", "preview": !done, "done": done, "stay": 1, "files": [
        file("src/link.rs", "back", 2, 2), file("src/listener.rs", "joined", 3, 9),
        file("src/old/poll.rs", "back", 88, 0), file("src/poll.rs", "goes", 0, 88), file("Cargo.lock", "conflict", 0, 0)]}}})
}

// ── what is looked at beside a chat ──
/// A chat that builds a small shop, and looks at it.
pub fn shop(later: bool) -> Value {
    let mut parts = vec![
        json!({"type": "text", "text": "The cart counted every click twice. I take the second listener out, and look at the page."}),
        tool(
            "s1",
            "edit_file",
            json!({"path": "src/cart.ts"}),
            json!({
            "change": {"path": "/home/me/projects/shop/src/cart.ts", "shown": "src/cart.ts", "added": 2, "removed": 5},
            "diff": "@@ -8,3 +8,3 @@\n-button.onclick = add\n+button.addEventListener('click', add)"}),
        ),
        tool(
            "s2",
            "screen",
            json!({"action": "look", "screen": "s1"}),
            json!({"why": "look at the page", "command": "look at http://localhost:5173/", "act": "look", "screen": "s1", "output": "1 button Cart · 2\n2 button Shop the spring harvest"}),
        ),
    ];
    if later {
        parts.push(tool(
            "s3",
            "screen",
            json!({"action": "tap", "screen": "s1"}),
            json!({"why": "put a tea into the cart", "command": "tap button Add", "act": "tap", "screen": "s1", "output": "Cart · 3"}),
        ));
        parts.push(json!({"type": "text", "text": "One click is one tea now. On a phone the title was cut off as well, so I made it smaller there."}))
    }
    json!({"dialog": {"id": "shop", "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/shop", "messages": [
        {"id": "m1", "role": "user", "at": now() - HOUR / 6, "text": "the cart counts twice, fix it"},
        {"id": "m2", "role": "assistant", "at": now() - HOUR / 7, "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6", "took": 31.,
            "run": {"id": "r", "seq": 9, "steps": 3}, "parts": parts}
    ]}})
}
/// The same chat with pictures of what was seen in it. The last one is how it was before and how it is now.
pub fn looked([page, dark, phone]: &[String; 3]) -> Value {
    let mut v = shop(true);
    let all = &mut v["dialog"]["messages"];
    all[0]["context"] = json!([{"name": "button Cart · 2", "point": true}]);
    let shot = |name: &str, path: &str, w: u32, h: u32| json!({"name": name, "path": path, "w": w, "h": h});
    let parts = all[1]["parts"].as_array_mut().unwrap();
    parts[2]["shots"] = json!([
        shot("computer", page, 1280, 800),
        shot("phone", phone, 390, 844)
    ]);
    all[1]["seen"] = json!({"before": page, "after": dark, "w": 1280, "h": 800, "part": 0.34, "screen": "s1", "place": "http://localhost:5173/"});
    v
}
/// It wants to look at a page of others.
pub fn strange() -> Value {
    json!({"dialog": {"id": "shop", "model": "alias:smart", "mode": "agent", "project": "/home/me/projects/shop", "messages": [
        {"id": "m1", "role": "user", "at": now() - HOUR / 6, "text": "make it look like the shop of the others"},
        {"id": "m2", "role": "assistant", "at": now() - 4000, "model": "xvii/claude-opus-5-6", "name": "Claude Opus 5.6",
            "run": {"id": "r", "seq": 3, "steps": 1}, "parts": [
            {"type": "text", "text": "I look at theirs first."},
            {"type": "tool", "id": "p1", "name": "screen", "state": "ask", "why": "see how theirs is laid out", "command": "open https://example.com/tea",
                "act": "open", "host": "example.com", "args": {"action": "open"}, "output": ""}]}
    ]}})
}
pub fn scene(id: &str, kind: &str, more: Value) -> Value {
    let size = match kind {
        "phone" => json!({"w": 390, "h": 844, "dots": 3., "hand": true}),
        _ => json!({"w": 1280, "h": 800, "dots": 1., "hand": false}),
    };
    let mut v = json!({"id": id, "chat": "shop", "kind": kind, "what": "http://localhost:5173/", "title": "Leaf & Kettle",
        "place": "http://localhost:5173/", "size": size, "dark": false, "loading": false, "wait": "", "error": "",
        "back": true, "forward": false, "does": "", "film": false, "gone": false});
    for (k, x) in more.as_object().unwrap() {
        v[k] = x.clone()
    }
    v
}
/// What can be opened: on a computer with everything, or with nothing at all.
pub fn can(all: bool) -> Value {
    match all {
        true => {
            json!({"browsers": [{"id": "helium", "name": "Helium"}, {"id": "chrome", "name": "Chrome"}],
            "obscura": {"bytes": 75_000_000, "version": "0.3.0"}, "desktop": null, "x86sim": true, "xcode": false, "axe": false,
            "adb": true, "mac": false, "ffmpeg": true, "film": 6,
            "ways": [{"command": "npm run dev", "name": "vite", "at": "/home/me/projects/shop"}, {"command": "npm run storybook", "name": "storybook", "at": "/home/me/projects/shop"}]})
        }
        false => {
            json!({"browsers": [], "obscura": {"bytes": 75_000_000, "version": "0.3.0"},
            "desktop": "a hidden screen needs Xvfb, which is not here: install xorg-server-xvfb", "x86sim": false, "xcode": false,
            "axe": false, "adb": false, "mac": false, "ffmpeg": false, "ways": []})
        }
    }
}
pub fn open(all: bool, scenes: Vec<Value>) -> Value {
    json!({"screens": {"chat": "shop", "open": scenes, "can": can(all)}})
}
pub fn phones() -> Value {
    let one = |kind: &str, id: &str, name: &str, os: &str, on: bool, shape: &str| json!({"kind": kind, "id": id, "name": name, "os": os, "on": on, "real": false, "shape": shape});
    json!({"screen-devices": {"rows": [
        one("x86sim", "a", "iPhone 17 Pro", "iOS 27.2", true, "phone"),
        one("x86sim", "b", "iPhone 17e", "iOS 27.2", false, "phone"),
        one("x86sim", "c", "iPad Air", "iPadOS 27.2", false, "tablet"),
        one("android", "d", "Pixel 11", "Android 17", false, "phone")]}})
}
/// A picture of the small shop.
pub fn frame(id: &str, which: &str) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let data: &[u8] = match which {
        "phone" => include_bytes!("phone.jpg"),
        "dark" => include_bytes!("page-dark.jpg"),
        _ => include_bytes!("page.jpg"),
    };
    json!({"frame": {"id": id, "n": 1, "kind": "image/jpeg", "data": STANDARD.encode(data), "sharp": true}})
}
pub fn log(id: &str) -> Value {
    let one = |n: u64, kind: &str, text: &str, from: &str, more: Value| {
        let mut v =
            json!({"n": n, "at": now() - 9000 + n * 400, "kind": kind, "text": text, "from": from});
        for (k, x) in more.as_object().unwrap() {
            v[k] = x.clone()
        }
        v
    };
    json!({"screen-log": {"id": id, "clear": false, "rows": [
        one(1, "server", "VITE v8.0.3  ready in 212 ms", "", json!({})),
        one(2, "net", "GET /src/main.ts", "http://localhost:5173/src/main.ts", json!({"status": 200, "ms": 4, "bytes": 2210})),
        one(3, "net", "GET /api/teas", "http://localhost:5173/api/teas", json!({"status": 200, "ms": 38, "bytes": 18_420})),
        one(4, "log", "the cart is ready", "http://localhost:5173/src/cart.ts:4:11", json!({})),
        one(5, "warn", "Image elements do not have explicit width and height", "http://localhost:5173/", json!({"times": 4})),
        one(6, "net", "POST /api/cart", "http://localhost:5173/api/cart", json!({"status": 500, "ms": 112, "bytes": 91})),
        one(7, "error", "Uncaught TypeError: cart.items is undefined", "http://localhost:5173/src/cart.ts:31:19", json!({})),
    ]}})
}
/// The pictures of the shop lie in files of their own.
pub fn laid(dir: &str) -> [String; 3] {
    let of = |name: &str, data: &[u8]| {
        let at = format!("{dir}/.{name}");
        std::fs::write(&at, data).expect("a picture");
        at
    };
    [
        of("page.jpg", include_bytes!("page.jpg")),
        of("page-dark.jpg", include_bytes!("page-dark.jpg")),
        of("phone.jpg", include_bytes!("phone.jpg")),
    ]
}
