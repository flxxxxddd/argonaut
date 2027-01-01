//! Chats that were held with Claude Code or Codex go on here. Their files are written by hand for it.
mod common;
use argonaut_engine::storage::read;
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// A file of Claude Code: every line hangs on the one before it, unless it says another one.
struct Claude {
    cwd: PathBuf,
    lines: Vec<V>,
    last: V,
    minute: u32,
}
impl Claude {
    fn line(&mut self, id: &str, more: V) -> &mut Self {
        self.minute += 1;
        let mut v = json!({"uuid":id,"parentUuid":self.last,"isSidechain":false,"sessionId":"s","cwd":self.cwd,"gitBranch":"main",
            "timestamp":format!("2026-05-07T10:{:02}:00.500Z", self.minute)});
        v.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        self.last = json!(id);
        self.lines.push(v);
        self
    }
    fn after(&mut self, id: &str) -> &mut Self {
        self.last = json!(id);
        self
    }
    fn asks(&mut self, id: &str, content: V) -> &mut Self {
        self.line(
            id,
            json!({"type":"user","message":{"role":"user","content":content}}),
        )
    }
    fn says(&mut self, id: &str, message: &str, block: V) -> &mut Self {
        self.line(id, json!({"type":"assistant","message":{"role":"assistant","id":message,"model":"claude-opus-5-6","content":[block]}}))
    }
    fn hears(&mut self, id: &str, call: &str, text: &str, bad: bool, more: V) -> &mut Self {
        let block = json!({"type":"tool_result","tool_use_id":call,"content":text,"is_error":bad});
        self.line(
            id,
            json!({"type":"user","toolUseResult":more,"message":{"role":"user","content":[block]}}),
        )
    }
    fn store(&self, home: &Path, name: &str) -> PathBuf {
        let dir = home.join(".claude/projects/-work");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.jsonl"));
        let lines: String = self.lines.iter().map(|l| format!("{l}\n")).collect();
        fs::write(&path, lines).unwrap();
        path
    }
}
fn text(t: &str) -> V {
    json!({"type":"text","text":t})
}
fn uses(id: &str, name: &str, input: V) -> V {
    json!({"type":"tool_use","id":id,"name":name,"input":input})
}
fn claude(cwd: &Path) -> Claude {
    let mut c = Claude {
        cwd: cwd.into(),
        lines: vec![json!({"type":"ai-title","aiTitle":"Mend the parser"})],
        last: V::Null,
        minute: 0,
    };
    let file = cwd.join("src/parser.rs");
    let picture =
        json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":PIXEL}});
    c.asks("u1", json!([text("Mend the parser"), picture]))
        .says("a1", "m1", json!({"type":"thinking","thinking":"hidden thoughts"}))
        .says("a2", "m1", text("I look at it first."))
        .says("a3", "m1", uses("t1", "Bash", json!({"command":"cargo test","description":"Run the tests"})))
        .says("a4", "m1", uses("t2", "Read", json!({"file_path":file,"offset":10,"limit":5})))
        // both were asked for at once, so one of the results hangs beside the way
        .after("a3")
        .hears("r1", "t1", "Exit code 101\none failed", true, json!("Error"))
        .after("a4")
        .hears("r2", "t2", "    10\tlet a = 1;\n\n<system-reminder>\nbe careful\n</system-reminder>", false, json!({"type":"text"}))
        .says("a5", "m2", uses("t3", "Edit", json!({"file_path":file,"old_string":"let a = 1;","new_string":"let a = 2;"})))
        .hears("r3", "t3", "The file has been updated.", false, json!({"filePath":file,"oldString":"let a = 1;",
            "structuredPatch":[{"oldStart":9,"oldLines":2,"newStart":9,"newLines":2,"lines":[" fn b() {","-let a = 1;","+let a = 2;"]}]}))
        .says("a6", "m3", text("It is mended."))
        // asked, and then asked again another way
        .asks("u2", json!("Wrong words"))
        .says("a7", "m4", text("An answer to the wrong words"))
        .after("a6")
        .asks("u3", json!("And the tests?"))
        .says("a8", "m5", uses("t4", "Bash", json!({"command":"rm -rf target"})))
        .hears("r4", "t4", "The user doesn't want to proceed with this tool use. The tool use was rejected", true, json!("User rejected tool use"))
        .asks("u4", json!([text("[Request interrupted by user for tool use]")]))
        .asks("u5", json!("<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>the &lt;parser&gt;</command-args>"))
        .line("u6", json!({"type":"user","isMeta":true,"message":{"role":"user","content":[text("Review it with great care")]}}))
        .says("a9", "m6", text("It reads well."))
        .asks("u7", json!("<command-name>/model</command-name>\n<command-args></command-args>"))
        .asks("u8", json!("<local-command-stdout>Set model to opus</local-command-stdout>"))
        .asks("u9", json!("<bash-input>git status &amp;&amp; ls</bash-input>"))
        .asks("u10", json!("<bash-stdout>clean\n</bash-stdout><bash-stderr></bash-stderr>"))
        .says("a10", "m7", uses("t5", "mcp__maps__find_way", json!({"to":"home"})))
        .hears("r5", "t5", "left, then right", false, json!("left"))
        .line("q1", json!({"type":"attachment","attachment":{"type":"queued_command","commandMode":"prompt","prompt":"be quick","source_uuid":"u11"}}))
        .asks("u11", json!("be quick"))
        .says("a11", "m8", text("I am."))
        .asks("u14", json!("<task-notification>\n<summary>Background command &quot;build&quot; completed</summary>\n</task-notification>"))
        .says("a14", "m11", text("It is built."));
    c
}
fn folded(c: &mut Claude) {
    c.line("s1", json!({"type":"system","subtype":"compact_boundary","parentUuid":null,"logicalParentUuid":"a14"}))
        .line("u12", json!({"type":"user","isCompactSummary":true,"isVisibleInTranscriptOnly":true,"message":{"role":"user",
            "content":"This session is being continued.\n\nSummary: the parser is mended.\n\nIf you need specific details from before compaction, read /a/secret/place.jsonl"}}))
        .says("a12", "m9", text("I go on."))
        .asks("u13", json!("What is left?"))
        .says("a13", "m10", text("Only the docs."));
}
fn project(server: &Server) -> PathBuf {
    let root = server.root.path().join("project");
    fs::create_dir_all(root.join("src")).unwrap();
    root
}
fn take(h: &mut Hub, id: &str) -> V {
    h.send(json!({"do":"bring","act":"take","ids":[id]}));
    h.wait("brought")
}
fn stored(server: &Server, id: &V) -> V {
    let name = format!("state/argonaut/chats/{}.json", id.as_str().unwrap());
    read(server.root.path().join(name)).unwrap()
}
/// What was said, in short: who it was, the words, and how each step has ended.
fn told(chat: &V) -> Vec<String> {
    let of = |m: &V| {
        let mut out = vec![];
        if m["auto"] == true {
            out.push("auto".to_owned())
        }
        if m["role"] == "user" && !m["text"].as_str().unwrap().is_empty() && m["auto"] != true {
            out.push(format!("> {}", m["text"].as_str().unwrap()))
        }
        for p in m["parts"].as_array().into_iter().flatten() {
            let w = |k: &str| p[k].as_str().unwrap_or_default();
            out.push(match w("type") {
                "text" => format!("{} {}", p["step"], w("text")),
                _ => format!(
                    "{} [{}] {} {} {}",
                    p["step"],
                    w("name"),
                    w("command"),
                    w("state"),
                    p["code"]
                ),
            })
        }
        out
    };
    chat["messages"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(of)
        .collect()
}

#[test]
fn a_chat_of_claude_code_goes_on_here() {
    let server = Server::new("anthropic");
    let (home, root) = (server.root.path(), project(&server));
    let c = claude(&root);
    let path = c.store(home, "one");
    let before = fs::read(&path).unwrap();
    fs::write(path.with_file_name("agent-two.jsonl"), &before).unwrap();
    fs::write(
        path.with_file_name("empty.jsonl"),
        "{\"type\":\"summary\",\"summary\":\"none\"}\nno json\n",
    )
    .unwrap();

    let mut h = server.hub();
    h.send(json!({"do":"bring"}));
    let rows = h.wait("bring")["rows"].clone();
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    let of = |k: &str| rows[0][k].clone();
    assert_eq!(
        (of("id"), of("from"), of("branch")),
        (json!("claude:one"), json!("claude"), json!("main"))
    );
    assert_eq!(
        (of("title"), of("project")),
        (json!("Mend the parser"), json!(root))
    );
    assert_eq!((of("here"), of("size")), (V::Null, json!(before.len())));

    let said = take(&mut h, "claude:one");
    assert_eq!(
        (&said["problem"], &said["left"]),
        (&V::Null, &json!(0)),
        "{said}"
    );
    let chat = stored(&server, &said["chat"]);
    assert_eq!(
        told(&chat),
        [
            "> Mend the parser",
            "0 I look at it first.",
            "0 [] cargo test done 101",
            "0 [read_file] read_file src/parser.rs:10-14 done 0",
            "1 [edit_file] edit_file src/parser.rs done 0",
            "2 It is mended.",
            "> And the tests?",
            "0 [] rm -rf target refused null",
            "> /review the <parser>",
            "0 It reads well.",
            "null [] git status && ls done 0",
            r#"0 [mcp__maps__find_way] {"to":"home"} done 0"#,
            "> be quick",
            "0 I am.",
            "auto",
            "0 It is built.",
        ]
    );
    let msgs = chat["messages"].as_array().unwrap();
    let parts = msgs[1]["parts"].as_array().unwrap();
    assert_eq!(
        (&parts[1]["why"], &parts[1]["output"]),
        (&json!("Run the tests"), &json!("one failed"))
    );
    assert_eq!(parts[1]["told"], "exit code 101\none failed");
    assert_eq!(parts[2]["output"], "    10\tlet a = 1;");
    let change = json!({"path":root.join("src/parser.rs"),"shown":"src/parser.rs","added":1,"removed":1,"new":false,"outside":false});
    assert_eq!(parts[3]["change"], change);
    assert_eq!(
        parts[3]["diff"],
        "@@ -9,2 +9,2 @@\n fn b() {\n-let a = 1;\n+let a = 2;\n"
    );
    assert_eq!(
        (&msgs[1]["took"], &msgs[1]["model"]),
        (&json!(540), &json!("claude-opus-5-6"))
    );
    assert_eq!(
        (&msgs[3]["note"], &msgs[4]["context"][0]["text"]),
        (&json!("stopped"), &json!("Review it with great care"))
    );
    assert!(
        !chat.to_string().contains("hidden thoughts") && !chat.to_string().contains("be careful")
    );
    let told = &msgs[msgs.len() - 2];
    assert_eq!(told["note"], "Background command \"build\" completed");
    let picture = &msgs[0]["files"][0];
    assert_eq!(
        (&picture["kind"], &picture["mime"]),
        (&json!("image"), &json!("image/png"))
    );
    assert!(
        fs::read(picture["path"].as_str().unwrap())
            .unwrap()
            .starts_with(b"\x89PNG")
    );
    assert_eq!(
        (&chat["project"], &chat["model"]),
        (&json!(root), &json!("a/claude-opus-5-6"))
    );
    assert_eq!(chat["title"], "Mend the parser");
    assert_eq!(chat["trusted"], V::Null);

    // all of it goes along with the next question, and every call has its end
    server.json(answer("yes"));
    h.send(json!({"do":"send","chat":said["chat"],"text":"go on"}));
    h.wait("message");
    let sent = server.sent()["messages"].clone();
    let blocks: Vec<&V> = sent
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["content"].as_array().into_iter().flatten())
        .collect();
    let ids = |kind: &str, key: &str| -> Vec<String> {
        let of = blocks.iter().filter(|b| b["type"] == kind);
        of.map(|b| b[key].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(ids("tool_use", "id"), ["t1", "t2", "t3", "t4", "t5"]);
    assert_eq!(ids("tool_use", "id"), ids("tool_result", "tool_use_id"));
    assert_eq!(blocks.iter().filter(|b| b["type"] == "image").count(), 1);
    assert_eq!(
        fs::read(&path).unwrap(),
        before,
        "their file stays as it was"
    );
}

#[test]
fn what_was_folded_there_stays_folded() {
    let server = Server::new("anthropic");
    let root = project(&server);
    let mut c = claude(&root);
    folded(&mut c);
    c.store(server.root.path(), "one");
    let mut h = server.hub();
    let said = take(&mut h, "claude:one");
    let chat = stored(&server, &said["chat"]);
    let all = told(&chat);
    assert_eq!(
        all[all.len() - 4..],
        ["auto", "0 I go on.", "> What is left?", "0 Only the docs."]
    );
    let view = &chat["view"];
    assert_eq!(
        view["covered"].as_array().unwrap().len(),
        chat["messages"].as_array().unwrap().len() - 4
    );
    assert_eq!(
        (&view["model"], &view["method"]),
        (&json!("Claude Code"), &json!("model"))
    );
    let digest = view["digest"].as_str().unwrap();
    for words in ["the parser is mended", "rm -rf target", "- And the tests?"] {
        assert!(digest.contains(words), "{words}: {digest}")
    }
    assert!(!digest.contains("/a/secret/place"));

    server.json(answer("yes"));
    h.send(json!({"do":"send","chat":said["chat"],"text":"go on"}));
    h.wait("message");
    let sent = server.sent()["messages"].clone();
    assert!(
        sent[0].to_string().contains("the parser is mended")
            && !sent.to_string().contains("one failed"),
        "{sent}"
    );
    assert_eq!(sent.as_array().unwrap().len(), 5);
}

#[test]
fn a_chat_that_has_grown_is_taken_again() {
    let server = Server::new("anthropic");
    let (home, root) = (server.root.path(), project(&server));
    let mut c = claude(&root);
    c.store(home, "one");
    let mut h = server.hub();
    let first = take(&mut h, "claude:one")["chat"].clone();
    // nothing is new: it is the same one
    assert_eq!(take(&mut h, "claude:one")["chat"], first);
    h.send(json!({"do":"rename","chat":first,"title":"Mine"}));
    h.wait("chats");

    c.asks("u20", json!("One more thing"))
        .says("a20", "m20", text("Gladly."));
    c.store(home, "one");
    h.send(json!({"do":"bring"}));
    let row = h.wait("bring")["rows"][0].clone();
    assert_eq!((&row["here"], &row["grown"]), (&first, &json!(true)));
    assert_eq!(take(&mut h, "claude:one")["chat"], first);
    let chat = stored(&server, &first);
    assert_eq!(told(&chat).last().unwrap(), "0 Gladly.");
    assert_eq!(chat["title"], "Mine");
    let files = fs::read_dir(
        home.join("state/argonaut/files")
            .join(first.as_str().unwrap()),
    );
    assert_eq!(files.unwrap().count(), 1);

    // it has gone on in both places: what was said here is not touched
    server.json(answer("yes"));
    h.send(json!({"do":"send","chat":first,"text":"go on here"}));
    h.wait("message");
    c.asks("u21", json!("And there"))
        .says("a21", "m21", text("There too."));
    c.store(home, "one");
    let second = take(&mut h, "claude:one")["chat"].clone();
    assert_ne!(second, first);
    assert!(told(&stored(&server, &first)).contains(&"> go on here".to_owned()));
    assert_eq!(
        told(&stored(&server, &second)).last().unwrap(),
        "0 There too."
    );
    // the newer one is meant from now on
    assert_eq!(take(&mut h, "claude:one")["chat"], second);
    // a name is a name, never a way to a file
    for id in ["claude:../one", "claude:two", "other:one", ""] {
        let said = take(&mut h, id);
        assert!(
            said["chat"].is_null() && !said["problem"].as_str().unwrap().is_empty(),
            "{said}"
        )
    }
}

fn codex(home: &Path, name: &str, rows: &[(&str, V)]) -> PathBuf {
    let dir = home.join(".codex/sessions/2026/05/07");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("rollout-2026-05-07T17-24-21-{name}.jsonl"));
    let line = |(i, (kind, p)): (usize, &(&str, V))| {
        let at = format!("2026-05-07T17:{:02}:00.000Z", i);
        format!("{}\n", json!({"timestamp":at,"type":kind,"payload":p}))
    };
    fs::write(&path, rows.iter().enumerate().map(line).collect::<String>()).unwrap();
    path
}
const ONE: &str = "5973b6c0-94b8-487b-a530-2aeb6098ae0e";
const TWO: &str = "5973b6c0-94b8-487b-a530-2aeb6098ae0f";

#[test]
fn a_chat_of_codex_goes_on_here() {
    let server = Server::new("openai");
    let (home, root) = (server.root.path(), project(&server));
    let message = |role: &str, kind: &str, t: &str| json!({"type":"message","role":role,"content":[{"type":kind,"text":t}]});
    let user = |t: &str| message("user", "input_text", t);
    let call = |id: &str, name: &str, args: V| json!({"type":"function_call","name":name,"arguments":args.to_string(),"call_id":id});
    let end = |id: &str, t: &str| json!({"type":"function_call_output","call_id":id,"output":t});
    let asks = |t: &str| json!({"type":"user_message","message":t,"images":[]});
    let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-one\n+two\n*** Add File: src/b.rs\n+new\n+file\n*** End Patch";
    let rows = [
        (
            "session_meta",
            json!({"id":ONE,"cwd":root,"source":"cli","git":{"branch":"dev"},"base_instructions":{"text":"be good"}}),
        ),
        ("turn_context", json!({"cwd":root,"model":"gpt-6.3-astra"})),
        (
            "response_item",
            user("<environment_context>\n  <cwd>/other</cwd>\n</environment_context>"),
        ),
        ("response_item", user("Look at it")),
        ("event_msg", asks("Look at it")),
        (
            "response_item",
            json!({"type":"reasoning","summary":[],"encrypted_content":"hidden"}),
        ),
        (
            "response_item",
            message("assistant", "output_text", "I look."),
        ),
        (
            "event_msg",
            json!({"type":"agent_message","message":"I look."}),
        ),
        (
            "response_item",
            call(
                "c1",
                "shell",
                json!({"command":["bash","-lc","ls -la"],"justification":"to see"}),
            ),
        ),
        (
            "response_item",
            call("c2", "exec_command", json!({"cmd":"make"})),
        ),
        (
            "response_item",
            end(
                "c1",
                "{\"output\":\"a\\nb\\n\",\"metadata\":{\"exit_code\":0,\"duration_seconds\":0.1}}",
            ),
        ),
        (
            "response_item",
            end(
                "c2",
                "Wall time: 1.2 seconds\nProcess exited with code 2\nOriginal token count: 3\nOutput:\nno rule",
            ),
        ),
        (
            "response_item",
            json!({"type":"custom_tool_call","name":"apply_patch","input":patch,"call_id":"c3"}),
        ),
        (
            "event_msg",
            json!({"type":"patch_apply_end","call_id":"c3","success":true,"changes":{
            root.join("src/a.rs").to_str().unwrap():{"type":"update","unified_diff":"@@ -1 +1 @@\n-one\n+two\n","move_path":null},
            root.join("src/b.rs").to_str().unwrap():{"type":"add","content":"new\nfile\n"}}}),
        ),
        (
            "response_item",
            json!({"type":"custom_tool_call_output","call_id":"c3","output":"Exit code: 0\nWall time: 0 seconds\nOutput:\nSuccess."}),
        ),
        (
            "response_item",
            call(
                "c4",
                "update_plan",
                json!({"plan":[{"step":"look","status":"completed"},{"step":"mend","status":"in_progress"}]}),
            ),
        ),
        ("response_item", end("c4", "Plan updated")),
        (
            "response_item",
            json!({"type":"web_search_call","status":"completed","action":{"type":"search","query":"make rules"}}),
        ),
        (
            "response_item",
            message("assistant", "output_text", "Mended."),
        ),
        ("event_msg", asks("A mistake")),
        (
            "response_item",
            message("assistant", "output_text", "An answer to it"),
        ),
        (
            "event_msg",
            json!({"type":"thread_rolled_back","num_turns":1}),
        ),
        ("event_msg", asks("Once more")),
        (
            "response_item",
            call("c5", "shell_command", json!({"command":"sleep 99"})),
        ),
        (
            "event_msg",
            json!({"type":"turn_aborted","reason":"interrupted"}),
        ),
        (
            "response_item",
            user(
                "<user_shell_command>\n<command>\nls\n</command>\n<result>\nExit code: 1\nDuration: 0.1 seconds\nOutput:\nnothing\n</result>\n</user_shell_command>",
            ),
        ),
    ];
    codex(home, ONE, &rows);
    // one that was begun by another is not a chat of the user
    codex(
        home,
        TWO,
        &[
            (
                "session_meta",
                json!({"id":TWO,"cwd":root,"source":{"subagent":"review"}}),
            ),
            ("event_msg", asks("Review")),
        ],
    );
    fs::write(
        home.join(".codex/session_index.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"id":ONE,"thread_name":"First","updated_at":"x"}),
            json!({"id":ONE,"thread_name":"The rules","updated_at":"y"})
        ),
    )
    .unwrap();

    let mut h = server.hub();
    h.send(json!({"do":"bring"}));
    let rows = h.wait("bring")["rows"].clone();
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    assert_eq!(
        (&rows[0]["title"], &rows[0]["branch"], &rows[0]["from"]),
        (&json!("The rules"), &json!("dev"), &json!("codex"))
    );
    let said = take(&mut h, rows[0]["id"].as_str().unwrap());
    let chat = stored(&server, &said["chat"]);
    assert_eq!(
        told(&chat),
        [
            "> Look at it",
            "0 I look.",
            "0 [] ls -la done 0",
            "0 [] make done 2",
            "1 [apply_patch] apply_patch src/a.rs done 0",
            "1 [apply_patch] apply_patch src/b.rs done 0",
            "2 [todo] todo done 0",
            "3 [search_web] search_web \"make rules\" done 0",
            "3 Mended.",
            "> Once more",
            "0 [] sleep 99 stopped null",
            "null [] ls done 1",
        ]
    );
    let parts = &chat["messages"][1]["parts"];
    assert_eq!(
        (&parts[1]["why"], &parts[1]["output"], &parts[2]["output"]),
        (&json!("to see"), &json!("a\nb"), &json!("no rule"))
    );
    assert_eq!(
        (&parts[3]["diff"], &parts[3]["change"]["new"]),
        (&json!("@@ -1 +1 @@\n-one\n+two\n"), &json!(false))
    );
    assert_eq!(
        (&parts[4]["diff"], &parts[4]["change"]["added"]),
        (&json!("@@ -0,0 +1,2 @@\n+new\n+file\n"), &json!(2))
    );
    assert_eq!(
        parts[5]["args"]["items"][1],
        json!({"id":"2","text":"mend","state":"active"})
    );
    assert_eq!(
        (&chat["title"], &chat["model"]),
        (&json!("The rules"), &json!("a/claude-opus-5-6"))
    );
    assert!(
        !chat.to_string().contains("environment_context") && !chat.to_string().contains("hidden")
    );
}

#[test]
fn old_and_packed_files_of_codex_are_read() {
    let server = Server::new("anthropic");
    let home = server.root.path();
    // the first versions had no wrapper around a line, and told nothing beside
    let line = |v: V| format!("{v}\n");
    let message = |role: &str, t: &str| {
        line(
            json!({"type":"message","id":null,"role":role,"content":[{"type":"input_text","text":t}]}),
        )
    };
    let old = [
        line(json!({"id":ONE,"timestamp":"2025-05-07T17:24:21.597Z","instructions":null})),
        message("user", "<environment_context>\nCurrent working directory: /gone\n</environment_context>"),
        line(json!({"record_type":"state"})),
        message("user", "How old is this?"),
        line(json!({"type":"function_call","name":"shell","arguments":"{\"command\":[\"git\",\"log\",\"--format=%an %ad\"]}","call_id":"x"})),
        line(json!({"type":"function_call_output","call_id":"x","output":"{\"output\":\"old\",\"metadata\":{\"exit_code\":0}}"})),
        line(json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"Very old."}]})),
    ]
    .concat();
    let dir = home.join(".codex/archived_sessions");
    fs::create_dir_all(&dir).unwrap();
    let packed = dir.join(format!("rollout-2025-05-07T17-24-21-{ONE}.jsonl.zst"));
    let plain = ruzstd::encoding::compress_to_vec(
        old.as_bytes(),
        ruzstd::encoding::CompressionLevel::Fastest,
    );
    fs::write(packed, plain).unwrap();
    // a file that is cut off in the middle of a line
    codex(
        home,
        TWO,
        &[
            (
                "session_meta",
                json!({"id":TWO,"cwd":"/gone","source":"cli"}),
            ),
            ("event_msg", json!({"type":"user_message","message":"Hm"})),
        ],
    );
    let path = home.join(format!(
        ".codex/sessions/2026/05/07/rollout-2026-05-07T17-24-21-{TWO}.jsonl"
    ));
    let whole = fs::read_to_string(&path).unwrap();
    fs::write(&path, whole + "{\"timestamp\":\"2026").unwrap();

    let mut h = server.hub();
    h.send(json!({"do":"bring"}));
    assert_eq!(h.wait("bring")["rows"].as_array().unwrap().len(), 2);
    let ids = [ONE, TWO].map(|id| format!("codex:{id}"));
    h.send(json!({"do":"bring","act":"take","ids":ids}));
    let (first, second) = (h.wait("brought"), h.wait("brought"));
    assert_eq!((&first["left"], &second["left"]), (&json!(1), &json!(0)));
    let chat = stored(&server, &first["chat"]);
    assert_eq!(
        told(&chat),
        [
            "> How old is this?",
            "0 [] git log '--format=%an %ad' done 0",
            "1 Very old."
        ]
    );
    assert_eq!(chat["project"], V::Null);
    assert_eq!(told(&stored(&server, &second["chat"])), ["> Hm"]);
}
