//! Whole situations: lines come in, commands go out.
use std::time::{Duration, Instant};

use argonaut_client::{
    Desk, MOST, Said, Scope,
    grid::{Seat, Side},
    protocol::{GitAct, Line, Mode, ReplyDraft, Text},
};
use serde_json::{Value, json};

struct Room {
    desk: Desk,
    at: Instant,
}
impl Room {
    fn new() -> Self {
        let mut r = Self {
            desk: Desk::new("w:"),
            at: Instant::now(),
        };
        r.desk.up();
        r.hear(json!({"config":{"model":"alias:fast","aliases":[{"id":"fast","name":"fast","model":"a/quick"}],
            "providers":[{"id":"a","name":"Mine","models":[{"id":"quick"},{"id":"large"}]}]}}));
        r.hear(json!({"engine":1}));
        r.hear(json!({"hello":{"tools":true,"deltas":true}}));
        r.hear(json!({"chats":[row("aa", false), row("bb", false)]}));
        r.said();
        r
    }
    fn hear(&mut self, v: Value) {
        let line = Line::read(&v.to_string());
        assert!(line.faults.is_empty(), "{:?}", line.faults);
        self.desk.take(line)
    }
    /// What was asked for since the last time.
    fn said(&mut self) -> Vec<Value> {
        self.desk
            .lines()
            .iter()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
    fn names(&mut self) -> Vec<String> {
        self.said()
            .iter()
            .map(|c| c["do"].as_str().unwrap().into())
            .collect()
    }
    fn later(&mut self, ms: u64) {
        self.at += Duration::from_millis(ms);
        self.desk.tick(self.at)
    }
    fn send(&mut self, text: &str) -> bool {
        let front = self.desk.front;
        self.desk
            .with(front, |t, d, now| t.send(text, None, d, now))
            .unwrap()
    }
    fn open(&mut self, id: &str, messages: Value) {
        self.desk.open(id);
        self.hear(
            json!({"dialog":{"id":id,"messages":messages,"model":"a/large","trusted":false}}),
        );
        self.said();
    }
}
fn row(id: &str, busy: bool) -> Value {
    json!({"id":id,"title":id,"updated":1,"model":"a/large","count":1,"busy":busy,"asks":false})
}
fn answer(seq: u64, parts: Value) -> Value {
    json!({"id":"m","role":"assistant","run":{"id":"r","seq":seq},"parts":parts})
}
fn text(t: &str) -> Value {
    json!({"type":"text","text":t})
}

#[test]
fn a_chat_that_is_done_is_told_until_one_looks() {
    let mut r = Room::new();
    r.hear(json!({"chats":[row("aa", true), row("bb", true)]}));
    r.hear(json!({"chats":[row("aa", false), row("bb", false)]}));
    assert_eq!(r.desk.done.len(), 2);
    // it works again
    r.hear(json!({"chats":[row("aa", true), row("bb", false)]}));
    assert!(!r.desk.done.contains("aa") && r.desk.done.contains("bb"));
    // it stands there, but something lies over it
    r.desk.covered = true;
    r.desk.watch(true);
    r.open("bb", json!([]));
    assert!(r.desk.done.contains("bb"));
    r.desk.covered = false;
    r.later(1);
    assert!(r.desk.done.is_empty());
}
#[test]
fn it_says_hello_and_knows_what_it_can_do() {
    let mut desk = Desk::new("w:");
    desk.up();
    desk.take(Line::read(r#"{"engine":1,"detached":true}"#));
    let lines = desk.lines();
    assert!(lines[0].contains(r#""do":"hello""#));
    // an engine of its own may hear a line twice after a break
    assert!(lines[0].contains(r#""req":"w:1""#) && lines[1].contains(r#""req":"w:2""#));
}
#[test]
fn a_new_chat_gets_its_name_with_the_first_answer() {
    let mut r = Room::new();
    assert_eq!(&*r.desk.front().model, "alias:fast");
    assert!(!r.send("  "));
    assert!(r.send("hello"));
    assert!(!r.send("too soon"), "one at a time until it was taken");
    let said = r.said();
    assert_eq!(said[0]["do"], "send");
    assert_eq!(said[0]["mode"], "agent");
    r.hear(json!({"dialog":{"id":"cc","messages":[{"id":"u","role":"user","text":"hello"},{"id":"m","role":"assistant","parts":[]}],"model":"alias:fast"}}));
    assert_eq!(&*r.desk.front().current, "cc");
    assert!(!r.desk.front().sent());
    assert_eq!(r.desk.front().blocks().len(), 2);
    // that it is busy comes a moment later, and nobody takes that for the end of the answer
    assert!(r.desk.front().busy(&r.desk));
    r.later(1000);
    assert!(!r.desk.front().busy(&r.desk));
}
#[test]
fn the_window_puts_the_clipboard_into_the_questions_that_want_it() {
    let mut r = Room::new();
    r.send("without it");
    assert_eq!(r.desk.clipped().count(), 0);
    let mut r = Room::new();
    r.desk
        .with(r.desk.front, |t, _, now| t.flip("clipboard", now));
    // the room takes what goes out, so it is asked for before that
    r.desk
        .with(r.desk.front, |t, d, now| t.send("with it", None, d, now));
    for s in r.desk.clipped() {
        s.clip = Some("words".into())
    }
    assert_eq!(r.desk.clipped().count(), 0, "once is enough");
    let said = r.said();
    let sent = said.iter().find(|s| s["do"] == "send").unwrap();
    assert_eq!(
        (&sent["clip"], &sent["with"]),
        (&json!("words"), &json!(["clipboard"]))
    );
}
#[test]
fn a_question_that_was_not_taken_comes_back() {
    let mut r = Room::new();
    r.desk
        .with(r.desk.front, |t, _, now| t.flip("clipboard", now));
    r.send("hello");
    assert!(r.desk.front().draft.is_empty() && r.desk.front().extra.is_empty());
    r.hear(json!({"note":"no key","back":{"text":"hello","files":["/a"],"with":["clipboard"]}}));
    let t = r.desk.front();
    assert_eq!(
        (&*t.draft, &*t.files[0], &*t.extra[0], &*t.note),
        ("hello", "/a", "clipboard", "no key")
    );
    r.later(7100);
    assert!(r.desk.front().note.is_empty());
}
#[test]
fn an_answer_grows_by_its_end() {
    let mut r = Room::new();
    r.open("aa", json!([answer(1, json!([text("one"), text("tw")]))]));
    let version = r.desk.front().version;
    r.hear(json!({"delta":{"chat":"aa","from":1,"previous":1,"parts":[text("two")],"message":{"id":"m","role":"assistant","run":{"id":"r","seq":2}}}}));
    let said = |r: &Room| r.desk.front().messages[0].said();
    assert_eq!(said(&r), "one\n\ntwo");
    assert!(r.desk.front().version > version);
    // an older one changes nothing
    r.hear(json!({"delta":{"chat":"aa","from":0,"previous":0,"parts":[],"message":{"id":"m","run":{"id":"r","seq":2}}}}));
    assert_eq!(said(&r), "one\n\ntwo");
    assert!(r.said().is_empty());
    // something is missing before it: all of it, please
    r.hear(json!({"delta":{"chat":"aa","from":2,"previous":7,"parts":[text("x")],"message":{"id":"m","run":{"id":"r","seq":8}}}}));
    assert_eq!(r.names(), ["open"]);
    // and what is said in other chats is not for this one
    r.hear(json!({"live":{"chat":"bb","message":answer(99, json!([text("no")]))}}));
    assert_eq!(said(&r), "one\n\ntwo");
}
#[test]
fn a_draft_is_kept_and_weighed_after_a_moment() {
    let mut r = Room::new();
    r.desk.watch(true);
    r.later(2000);
    r.said();
    r.desk.with(r.desk.front, |t, _, now| t.write("hello", now));
    assert!(r.said().is_empty());
    assert!(r.desk.due().is_some());
    r.later(2000);
    let said = r.said();
    assert_eq!(said[0], json!({"do":"draft","text":"hello","files":[]}));
    assert_eq!(said[1]["do"], "inspect");
    let seq = said[1]["seq"].clone();
    r.hear(json!({"inspection":{"seq":seq,"chat":"","context":{"estimate":10}}}));
    assert!(r.desk.front().inspection.is_some());
    // the next letter makes it old, but the ring has something to show
    r.desk
        .with(r.desk.front, |t, _, now| t.write("hello!", now));
    assert!(r.desk.front().inspection.is_none() && r.desk.front().counted.is_some());
    r.hear(json!({"inspection":{"seq":seq,"chat":"","context":{"estimate":11}}}));
    assert!(r.desk.front().inspection.is_none(), "it came too late");
}
#[test]
fn several_are_open_up_to_a_number() {
    let mut r = Room::new();
    r.open("aa", json!([]));
    let first = r.desk.front;
    let second = r.desk.beside("bb");
    assert_eq!(r.desk.front, second);
    assert_eq!(r.desk.beside("aa"), first, "it is open already");
    assert_eq!(r.desk.talks.len(), 2);
    // next to the one in front, not at the end
    let third = r.desk.beside("");
    assert_eq!(r.desk.place(third), Some(1));
    // and one under it
    let low = r.desk.add("", Seat::Talk(third), Side::Down);
    assert_eq!(r.desk.place(low), Some(2));
    assert_eq!(r.desk.grid.piles.len(), 3);
    while r.desk.talks.len() < MOST {
        r.desk.beside("");
    }
    let last = r.desk.front;
    assert_eq!(r.desk.beside(""), last, "no room for more");
    for id in r.desk.order() {
        if ![first, second, third].contains(&id) {
            r.desk.shut(id)
        }
    }
    r.desk.shut(third);
    r.desk.shut(second);
    r.desk.shut(first);
    assert_eq!(r.desk.talks.len(), 1);
    assert_eq!(r.desk.front, first);
}
#[test]
fn the_engine_knows_what_is_looked_at() {
    let mut r = Room::new();
    r.open("aa", json!([]));
    r.desk.beside("");
    r.desk.watch(true);
    let said = r.said();
    let last = said.iter().rev().find(|c| c["do"] == "watch").unwrap();
    assert_eq!(
        *last,
        json!({"do":"watch","chat":"","chats":["aa"],"visible":true,"quiet":false})
    );
    r.desk.watch(true);
    assert!(r.said().is_empty(), "nothing has changed");
}
#[test]
fn another_chat_brings_nothing_of_the_last_one() {
    let mut r = Room::new();
    r.open("aa", json!([]));
    r.hear(json!({"changes":{"chat":"aa","rows":[{"step":"s"}]}}));
    r.hear(json!({"skills":{"chat":"aa","rows":[]}}));
    r.hear(json!({"verify":{"rows":[]}}));
    r.desk.with(r.desk.front, |t, d, now| {
        t.set_effort(Scope::Message, "high".into(), d, now)
    });
    assert!(r.desk.front().changes.is_some() && r.desk.front().known.verify.is_some());
    r.open("bb", json!([]));
    let t = r.desk.front();
    assert!(t.changes.is_none() && t.known.skills.is_none() && t.once.is_empty());
}
#[test]
fn a_chat_that_was_deleted_elsewhere_makes_room() {
    let mut r = Room::new();
    r.open("aa", json!([{"id":"u","role":"user","text":"hi"}]));
    r.hear(json!({"chats":[row("bb", false)]}));
    let t = r.desk.front();
    assert!(t.current.is_empty() && t.messages.is_empty() && !t.note.is_empty());
}
#[test]
fn half_an_answer_outlives_a_look_at_another_chat() {
    let mut r = Room::new();
    let asks = json!([{"id":"m","role":"assistant","parts":[
        {"type":"tool","id":"s","name":"ask_user","state":"question","args":{"revision":3,"questions":[{"id":"q","title":"?","type":"text"}]}}
    ]}]);
    r.open("aa", asks);
    let half: ReplyDraft =
        serde_json::from_value(json!({"at":0,"rows":{"q":{"selected":[],"other":"ha"}}})).unwrap();
    r.desk.with(r.desk.front, |t, d, now| {
        t.reply(&"s".into(), half.clone(), d, now)
    });
    r.later(200);
    let said = r.said();
    assert_eq!(said[0]["do"], "reply-draft");
    assert_eq!(said[0]["revision"], 3);
    r.open("bb", json!([]));
    assert_eq!(r.desk.front().replies["s"], half);
    r.desk.open("aa");
    r.hear(json!({"dialog":{"id":"aa","messages":[]}}));
    r.hear(json!({"decided":{"chat":"aa","step":"s"}}));
    assert!(r.desk.front().replies.is_empty());
    assert!(matches!(&r.desk.said[..], [Said::Answered(_, s)] if &**s == "s"));
}
#[test]
fn plan_mode_goes_back_to_where_it_was() {
    let mut r = Room::new();
    let front = r.desk.front;
    r.desk
        .with(front, |t, d, now| t.set_mode(Mode::Autonomous, d, now));
    r.desk.with(front, |t, d, now| t.toggle(Mode::Plan, d, now));
    assert_eq!(r.desk.front().mode, Mode::Plan);
    r.desk.with(front, |t, d, now| t.toggle(Mode::Plan, d, now));
    assert_eq!(r.desk.front().mode, Mode::Autonomous);
}
#[test]
fn without_an_engine_nothing_is_asked_and_it_starts_over() {
    let mut r = Room::new();
    r.open("aa", json!([]));
    r.hear(json!({"chats":[row("aa", true)]}));
    assert!(r.desk.working());
    r.desk.down("it has ended".into());
    assert!(!r.desk.working() && !r.send("hello"));
    assert!(r.said().is_empty());
    r.desk.up();
    assert_eq!(r.names(), ["open"]);
}
#[test]
fn what_was_open_is_open_again() {
    let mut r = Room::new();
    r.open("aa", json!([]));
    let second = r.desk.beside("bb");
    r.hear(json!({"dialog":{"id":"bb","messages":[]}}));
    r.desk.with(second, |t, _, now| t.write("unsent", now));
    let first = r.desk.talks[0].id;
    r.desk.face(first);
    r.desk.grid.shift(Seat::Talk(second), Side::Down);
    let was = r.desk.opened();
    let mut n = Room::new();
    n.desk.reopen(&was);
    assert_eq!(n.desk.grid, r.desk.grid, "and stands as it stood");
    assert_eq!(n.names().iter().filter(|c| *c == "open").count(), 2);
    assert_eq!(n.desk.talks[1].draft, "unsent");
    assert_eq!(n.desk.place(n.desk.front), Some(0));
    assert_eq!(n.desk.said, [Said::Reopened], "the keyboard goes there too");
}
#[test]
fn a_picture_of_the_screen_has_the_window_out_of_it() {
    let mut r = Room::new();
    r.desk.with(r.desk.front, |t, d, now| {
        t.send("look", Some(vec!["screenshot".into()]), d, now)
    });
    let id = r.desk.front;
    assert_eq!(r.desk.said, [Said::StepAside(id)]);
    r.hear(json!({"shot":true}));
    assert_eq!(r.desk.said, [Said::StepAside(id), Said::StepBack(id)]);
    r.later(9000);
    assert_eq!(r.desk.said.len(), 2, "it comes back once");
}
#[test]
fn a_command_by_hand_needs_no_model() {
    let mut r = Room::new();
    r.hear(json!({"hello":{"tools":true,"deltas":true,"shells":true}}));
    let run = |r: &mut Room, text: &str| {
        let front = r.desk.front;
        r.desk
            .with(front, |t, d, now| t.by_hand(text, d, now))
            .unwrap()
    };
    // a new chat gets its name with it
    assert!(!run(&mut r, "  "));
    assert!(run(&mut r, " ls -la "));
    let said = r.said();
    assert_eq!(
        (&said[0]["do"], &said[0]["chat"], &said[0]["command"]),
        (&json!("shell"), &json!(""), &json!("ls -la"))
    );
    r.hear(json!({"dialog":{"id":"cc","messages":[{"id":"h","role":"user","text":"","parts":[
        {"type":"tool","id":"s1","name":"","command":"ls -la","state":"running","terminal":true}]}]}}));
    assert_eq!(&*r.desk.front().current, "cc");
    assert!(r.desk.front().draft.is_empty());
    // one chat answers at a time
    r.hear(json!({"chats":[row("aa", false), row("bb", false), row("cc", true)]}));
    r.desk.with(r.desk.front, |t, _, now| t.write("!pwd", now));
    assert!(!run(&mut r, "pwd"));
    assert_eq!(r.desk.front().draft, "!pwd");
}
#[test]
fn a_terminal_beside_the_chats_is_kept_by_the_engine() {
    let mut r = Room::new();
    r.hear(json!({"hello":{"tools":true,"deltas":true,"shells":true}}));
    r.open("aa", json!([]));
    let front = Seat::Talk(r.desk.front);
    let n = r.desk.terminal(front, Side::Down).unwrap();
    let id = r.desk.shell(n).unwrap().id.to_string();
    let said = r.said();
    assert_eq!(
        (&said[0]["do"], &said[0]["id"]),
        (&json!("shell-open"), &json!(id))
    );
    r.hear(json!({"terminal":{"chat":"","step":id,"seq":1,"cols":80,"rows":20,"cwd":"/tmp/x","lines":[]}}));
    r.hear(json!({"terminal":{"chat":"","step":"another","seq":1,"lines":[]}}));
    assert_eq!(&*r.desk.shell(n).unwrap().at, "/tmp/x");
    // what is in it goes along once
    let given = argonaut_client::given(&id);
    r.desk.with(r.desk.front, |t, _, now| t.flip(&given, now));
    assert!(r.send("what is wrong there?"));
    let said = r.said();
    assert_eq!(said[0]["with"], json!([format!("shell:{id}")]));

    // another window, or the same one after a while, has it in the same place
    let was = r.desk.opened();
    let mut w = Room::new();
    w.desk.reopen(&was);
    assert_eq!(w.desk.shells.len(), 1);
    assert_eq!(&*w.desk.shells[0].id, id.as_str());
    assert_eq!(w.desk.grid.sizes(), r.desk.grid.sizes());
    let opens = w.said();
    let open = opens.iter().find(|c| c["do"] == "shell-open").unwrap();
    assert_eq!(
        (&open["at"], &open["cols"]),
        (&json!("/tmp/x"), &json!(90)),
        "a shell that is gone begins where the last one was"
    );

    // it counts as one that is open
    while !r.desk.full() {
        r.desk.beside("");
    }
    assert_eq!(r.desk.grid.len(), MOST);
    assert!(r.desk.terminal(front, Side::Right).is_none());
    // a shell that ends leaves, and nothing of it goes along
    r.desk.with(r.desk.front, |t, _, now| t.flip(&given, now));
    r.hear(json!({"terminal":{"chat":"","step":id,"ended":true}}));
    assert!(r.desk.shells.is_empty() && r.desk.front().extra.is_empty());
    assert_eq!(r.desk.grid.len(), MOST - 1);
}

fn idea(id: &str) -> Value {
    json!({"id":id,"title":id,"text":format!("about {id}"),"with":[],"project":"/p"})
}
#[test]
fn an_empty_chat_asks_for_suggestions_and_they_keep_their_places() {
    let mut r = Room::new();
    r.hear(json!({"hello":{"tools":true,"deltas":true,"ideas":true}}));
    // nobody looks at it yet
    assert!(!r.names().iter().any(|n| n == "ideas"));
    r.desk.watch(true);
    assert!(r.names().iter().any(|n| n == "ideas"));
    r.hear(json!({"ideas":[idea("a"), idea("b"), idea("c")]}));
    assert!(!r.names().iter().any(|n| n == "ideas"));
    r.hear(json!({"ideas":[idea("x"), idea("c"), idea("a")]}));
    let now = r.desk.ideas.clone().unwrap();
    let ids: Vec<_> = now.iter().map(|i| &*i.id).collect();
    assert_eq!(ids, ["a", "x", "c"]);
    // they are old after a while, and looked up again
    r.later(100_000);
    assert!(r.names().iter().any(|n| n == "ideas"));
    // one is asked in the project it is about, and that it was useful is told
    let front = r.desk.front;
    r.desk.with(front, |t, d, now_| t.take_up(&now[1], d, now_));
    let said = r.said();
    let sent = said.iter().find(|c| c["do"] == "send").unwrap();
    assert_eq!(sent["text"], "about x");
    assert_eq!(sent["project"], "/p");
    assert!(said.iter().any(|c| c["do"] == "ideas" && c["used"] == "x"));
}
#[test]
fn a_suggestion_can_be_a_chat() {
    let mut r = Room::new();
    let front = r.desk.front;
    let to = serde_json::from_value(json!({"id":"chat-aa","chat":"aa"})).unwrap();
    r.desk.with(front, |t, d, now| t.take_up(&to, d, now));
    let said = r.said();
    assert!(said.iter().any(|c| c["do"] == "open" && c["chat"] == "aa"));
    assert!(!said.iter().any(|c| c["do"] == "send"));
}

#[test]
fn questions_that_are_kept_are_known_for_each_folder() {
    let rows = |names: &[&str]| -> Value {
        names
            .iter()
            .map(|n| json!({"name":n,"text":"look at {file}","from":"yours"}))
            .collect()
    };
    let asked = |r: &mut Room| {
        let all = r.said().into_iter();
        let all = all.filter(|c| c["do"] == "recipes");
        all.map(|c| c["project"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let mut r = Room::new();
    r.hear(json!({"hello":{"tools":true,"deltas":true}}));
    assert!(asked(&mut r).is_empty(), "an older engine has none");
    r.hear(json!({"hello":{"tools":true,"deltas":true,"ideas":true,"recipes":true}}));
    assert_eq!(asked(&mut r), [""]);
    r.hear(json!({"recipes":{"project":"","rows":rows(&["a"])}}));
    assert_eq!(r.desk.recipes("").len(), 1);
    assert!(asked(&mut r).is_empty(), "it is asked once");
    // another folder can have others
    let front = r.desk.front;
    r.desk.with(front, |t, d, now| t.work_in("/p", d, now));
    assert_eq!(asked(&mut r), ["/p"]);
    r.hear(json!({"recipes":{"project":"/p","rows":rows(&["a", "b"])}}));
    assert_eq!(r.desk.recipes("/p").len(), 2);
    // one was changed, by this window or by another one: what is known of the other folders is old
    r.hear(json!({"recipes":{"project":"/p","rows":rows(&["a", "b", "c"]),"saved":"c"}}));
    assert_eq!(&*r.desk.recipe_said.clone().unwrap().saved, "c");
    assert_eq!(r.desk.recipes("/p").len(), 3);
    assert!(r.desk.recipes("").is_empty());
}

#[test]
fn a_change_is_looked_at_and_the_notes_are_a_question() {
    let git = |r: &mut Room| -> Vec<Value> {
        r.said().into_iter().filter(|c| c["do"] == "git").collect()
    };
    let p: Text = "/p".into();
    let mut r = Room::new();
    let front = r.desk.front;
    r.hear(json!({"hello":{"tools":true,"deltas":true,"ideas":true}}));
    r.desk.look_at_changes(&"".into(), &p);
    assert!(git(&mut r).is_empty(), "an older engine knows none of it");
    r.hear(json!({"hello":{"tools":true,"deltas":true,"ideas":true,"git":true}}));
    r.desk.with(front, |t, d, now| t.work_in("/p", d, now));
    r.desk.look_at_changes(&"".into(), &p);
    r.desk.look_at_changes(&"".into(), &p);
    assert_eq!(
        git(&mut r),
        [json!({"do":"git","chat":"","project":"/p","against":"work"})]
    );
    let file = json!({"path":"app/a.rs","from":"","state":"changed","staged":true,"added":1,"removed":0,"binary":false,"secret":false,"seal":"1-2"});
    let now = json!({"git":{"project":"/p","against":"work","prefix":"app/","branch":"main","files":[file]}});
    r.hear(now.clone());
    let path: Text = "app/a.rs".into();
    for _ in 0..2 {
        r.desk.look_at_diff(&"".into(), &p, &path, false);
    }
    let asked = git(&mut r);
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (&asked[0]["act"], &asked[0]["path"]),
        (&json!("diff"), &json!("app/a.rs"))
    );
    r.hear(json!({"gitDiff":{"project":"/p","against":"work","path":"app/a.rs","diff":"@@ -1 +1,2 @@\n one\n+two\n"}}));

    // one step after another
    let files = r.desk.review("/p").unwrap().chosen();
    let commit = |r: &mut Room| {
        let (files, message) = (files.clone(), "fix: it".to_owned());
        r.desk
            .git_step(&"".into(), &p, GitAct::Commit { files, message })
    };
    commit(&mut r);
    commit(&mut r);
    let asked = git(&mut r);
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0]["files"],
        json!([{"path":"app/a.rs","state":"changed","added":1,"removed":0,"seal":"1-2"}])
    );
    r.desk.reviewing(&p).message = "fix: it".into();
    r.hear(json!({"gitSaid":{"project":"/p","act":"commit","ok":false,"text":"not today"}}));
    assert_eq!(r.desk.review("/p").unwrap().message, "fix: it");
    commit(&mut r);
    r.hear(json!({"gitSaid":{"project":"/p","act":"commit","ok":true,"text":"1 fix: it"}}));
    assert_eq!(r.desk.review("/p").unwrap().message, "");
    r.desk.said.clear();
    r.hear(json!({"gitSaid":{"project":"/p","act":"request","ok":true,"url":"https://h.org/x"}}));
    assert_eq!(r.desk.said, [Said::Visit("https://h.org/x".into())]);

    // a note goes to the chat, and what is written there stays
    git(&mut r);
    let review = r.desk.reviewing(&p);
    let diff = review.diff(&path, false).unwrap().0.clone();
    let mut note = review.about(&path, &diff, 1, 1).unwrap();
    note.text = "why two?".into();
    review.note(note);
    let sent = r.desk.with(front, |t, d, now| {
        t.write("half a question", now);
        t.send_notes(d, now)
    });
    assert_eq!(sent, Some(true));
    let said = r.said();
    let send = said.iter().find(|c| c["do"] == "send").unwrap();
    assert!(
        send["text"]
            .as_str()
            .unwrap()
            .ends_with("@a.rs:2\n   why two?")
    );
    assert_eq!(send["project"], "/p");
    assert_eq!(r.desk.front().draft, "half a question");
    assert!(r.desk.review("/p").unwrap().notes.is_empty());
}
#[test]
fn a_chat_of_another_agent_is_opened_when_it_is_here() {
    let mut r = Room::new();
    r.hear(json!({"hello":{"tools":true,"deltas":true,"bring":true}}));
    assert!(r.desk.brings);
    let rows = ["claude:1", "codex:2"].map(|id| json!({"id":id,"title":id,"project":"/p"}));
    r.hear(json!({"bring":{"rows":rows}}));
    r.said();
    let c = r.desk.bringing.take(vec!["codex:2".into()], true);
    r.desk.tell(c.unwrap());
    assert_eq!(
        r.said(),
        [json!({"do":"bring","act":"take","ids":["codex:2"]})]
    );
    r.hear(json!({"chats":[row("aa", false)]}));
    r.hear(json!({"brought":{"id":"codex:2","chat":"aa","left":0}}));
    assert_eq!(r.desk.bringing.opened.as_deref(), Some("aa"));
    assert!(r.said().contains(&json!({"do":"open","chat":"aa"})));
    // an engine that begins anew has forgotten what it was asked for
    let c = r.desk.bringing.take(vec!["claude:1".into()], false);
    assert!(c.is_some() && r.desk.bringing.coming.len() == 1);
    r.hear(json!({"hello":{"tools":true,"deltas":true}}));
    assert!(r.desk.bringing.coming.is_empty() && !r.desk.brings);
}

fn rival(id: &str, at: usize, model: &str, busy: bool) -> Value {
    json!({"id":id,"title":"why","updated":2,"model":model,"count":2,"busy":busy,"asks":false,"race":"r1","at":at})
}
fn rival_dialog(id: &str, at: usize, model: &str, took: Option<f64>, cost: &str) -> Value {
    let mut messages = vec![json!({"id":"q","role":"user","text":"why","parts":[text("why")]})];
    if let Some(took) = took {
        messages.push(
            json!({"id":"m","role":"assistant","parts":[text("so")],"took":took,
            "receipt":{"cost":{"currency":"USD","source":"s","amount":cost}}}),
        )
    }
    json!({"dialog":{"id":id,"messages":messages,"model":model,"trusted":true,"project":"/p",
        "race":{"id":"r1","of":"aa","at":at,"n":3,"mode":"agent","copy":true}}})
}
/// Three models answer what was asked in the chat "aa", beside another chat.
fn race() -> Room {
    let mut r = Room::new();
    r.hear(json!({"hello":{"tools":true,"deltas":true,"race":true}}));
    r.open("bb", json!([]));
    r.desk.beside("aa");
    r.hear(json!({"dialog":{"id":"aa","messages":[],"model":"a/large","trusted":false}}));
    r.said();
    let front = r.desk.front;
    r.desk.with(front, |t, _, _| {
        for m in ["a/quick", "a/large", "a/slow", "a/other", "a/too-many"] {
            t.also(&m.into())
        }
        assert_eq!(t.many().len(), 4);
        t.also(&"a/other".into())
    });
    assert!(r.send("why"));
    let said = r.said();
    assert_eq!(said[0]["do"], "race");
    assert_eq!(said[0]["act"], "start");
    assert_eq!(
        (&said[0]["chat"], &said[0]["text"]),
        (&json!("aa"), &json!("why"))
    );
    assert_eq!(said[0]["models"], json!(["a/quick", "a/large", "a/slow"]));
    r
}
fn started() -> Room {
    let mut r = race();
    r.hear(json!({"race":{"id":"r1","of":"aa","chats":["x0","x1","x2"]}}));
    let asked: Vec<_> = r
        .said()
        .into_iter()
        .filter(|c| c["do"] == "open")
        .map(|c| c["chat"].clone())
        .collect();
    assert_eq!(asked, ["x0", "x1", "x2"]);
    r.hear(
        json!({"chats":[rival("x0",0,"a/quick",true),rival("x1",1,"a/large",true),
        rival("x2",2,"a/slow",true),row("aa",false),row("bb",false)]}),
    );
    for (i, m) in ["a/quick", "a/large", "a/slow"].into_iter().enumerate() {
        r.hear(rival_dialog(&format!("x{i}"), i, m, None, ""))
    }
    r
}
fn open_now(r: &Room) -> Vec<String> {
    let of = |id| r.desk.talk(id).unwrap().current.to_string();
    r.desk.order().into_iter().map(of).collect()
}
#[test]
fn several_models_answer_beside_each_other() {
    let mut r = started();
    assert_eq!(open_now(&r), ["bb", "x0", "x1", "x2"]);
    assert_eq!(&*r.desk.front().current, "x0");
    let id = |r: &Room, chat: &str| r.desk.at(chat).unwrap();
    // nothing more is asked of one of them, and none can be taken yet
    assert!(!r.send("more"));
    assert!(!r.desk.front().may_be_taken(&r.desk));
    r.hear(
        json!({"chats":[rival("x0",0,"a/quick",false),rival("x1",1,"a/large",false),
        rival("x2",2,"a/slow",true),row("aa",false),row("bb",false)]}),
    );
    r.hear(rival_dialog("x0", 0, "a/quick", Some(900.), "0.02"));
    r.hear(rival_dialog("x1", 1, "a/large", Some(4000.), "0.01"));
    assert!(r.desk.front().may_be_taken(&r.desk));
    // who was the first is only known when all are done
    assert_eq!(r.desk.rank(id(&r, "x0")), Default::default());
    r.hear(
        json!({"chats":[rival("x0",0,"a/quick",false),rival("x1",1,"a/large",false),
        rival("x2",2,"a/slow",false),row("aa",false),row("bb",false)]}),
    );
    r.hear(rival_dialog("x2", 2, "a/slow", Some(5000.), "0.01"));
    assert!(r.desk.rank(id(&r, "x0")).quickest);
    // two that cost the same are both not the cheapest
    assert!((0..3).all(|i| !r.desk.rank(id(&r, &format!("x{i}"))).cheapest));
    r.hear(rival_dialog("x2", 2, "a/slow", Some(5000.), "0.03"));
    let second = r.desk.rank(id(&r, "x1"));
    assert!(second.cheapest && !second.quickest);
    r.said();

    let one = id(&r, "x1");
    r.desk.with(one, |t, d, _| {
        t.take_it(true, d);
        // once is enough
        t.take_it(true, d)
    });
    let said = r.said();
    assert_eq!(said.len(), 1);
    assert_eq!(
        (&said[0]["act"], &said[0]["chat"]),
        (&json!("take"), &json!("x1"))
    );
    // the project has changed in the same places
    r.hear(json!({"race":{"id":"r1","chat":"x1","conflicts":["src/a.rs"]}}));
    let t = r.desk.talk(one).unwrap();
    assert!(!t.taking && t.clash == ["src/a.rs".into()]);
    r.desk.with(one, |t, d, _| t.take_it(false, d));
    assert!(r.desk.talk(one).unwrap().clash.is_empty());
    r.said();
    r.hear(
        json!({"race":{"id":"r1","took":"x1","was":"aa","gone":["x0","x2"],"files":["src/a.rs"]}}),
    );
    assert_eq!(open_now(&r), ["bb", "x1"]);
    assert_eq!(&*r.desk.front().current, "x1");
    assert!(r.desk.front().note.contains("src/a.rs"));
    assert!(r.desk.back().is_none());
}
#[test]
fn none_of_them_was_good() {
    let mut r = started();
    r.said();
    // one goes, the others stay
    let one = r.desk.at("x1").unwrap();
    r.desk.with(one, |t, d, _| t.drop_it(d));
    assert_eq!(r.said()[0]["act"], "drop");
    r.hear(json!({"race":{"id":"r1","gone":["x1"]}}));
    assert_eq!(open_now(&r), ["bb", "x0", "x2"]);
    // then all of them: it is as it was, with the question to be written anew
    r.hear(json!({"race":{"id":"r1","gone":["x0","x2"],"took":"aa","text":"why"}}));
    r.hear(json!({"dialog":{"id":"aa","messages":[],"model":"a/large","trusted":false}}));
    assert_eq!(open_now(&r), ["bb", "aa"]);
    assert_eq!(r.desk.front().draft, "why");
}
#[test]
fn a_question_to_several_that_was_not_taken_comes_back() {
    let mut r = race();
    assert!(r.desk.front().draft.is_empty() && r.desk.front().several.is_empty());
    r.hear(json!({"back":{"text":"why","files":[],"with":[]},"note":"no room on the disk"}));
    assert_eq!(r.desk.front().draft, "why");
    assert_eq!(r.desk.front().many().len(), 3);
    // another window asked: nothing moves here
    r.hear(json!({"race":{"id":"r2","of":"aa","chats":["y0","y1"]}}));
    assert_eq!(open_now(&r), ["bb", "aa"]);
    // and there has to be room for all of them
    r.desk.beside("c");
    r.desk.beside("d");
    r.desk.beside("e");
    let id = r.desk.at("aa").unwrap();
    r.desk.face(id);
    r.said();
    assert!(!r.send("why"));
    assert!(
        r.desk.front().note.contains("room for 1"),
        "{}",
        r.desk.front().note
    );
    assert!(r.said().is_empty() && r.desk.front().draft == "why");
}

#[test]
fn the_small_window_has_a_chat_of_its_own() {
    let mut r = Room::new();
    r.hear(json!({"hello":{"tools":true,"deltas":true}}));
    r.open("bb", json!([]));
    let (front, small) = (r.desk.front, r.desk.small_opens(false));
    let watches = |r: &mut Room| {
        let said = r.said().into_iter().rfind(|c| c["do"] == "watch");
        said.map(|w| (w["chats"].clone(), w["visible"] == true))
    };
    // it stands nowhere in the large one
    assert_eq!((r.desk.count(), r.desk.front), (1, front));
    assert_eq!(watches(&mut r), Some((json!([]), true)));
    r.desk
        .with(small, |t, d, now| t.send("how late?", None, d, now));
    assert_eq!(r.said()[0]["do"], "send");
    r.hear(json!({"dialog":{"id":"s1","messages":[{"id":"q","role":"user","text":"how late?"}],"model":"a/large"}}));
    assert_eq!(&*r.desk.small().unwrap().current, "s1");
    assert_eq!(&*r.desk.front().current, "bb");
    r.desk.watch(true);
    assert_eq!(watches(&mut r), Some((json!(["bb", "s1"]), true)));
    r.desk.small_goes();
    assert_eq!(watches(&mut r), Some((json!(["bb"]), true)));
    // what is opened in the large one is opened there, also when the small one has it
    r.desk.beside("aa");
    r.desk.open("s1");
    assert_eq!(open_now(&r), ["bb", ""]);
    assert!(!r.desk.is_small(r.desk.front));
    r.hear(json!({"dialog":{"id":"s1","messages":[{"id":"q","role":"user","text":"how late?"}],"model":"a/large"}}));
    assert_eq!(open_now(&r), ["bb", "s1"]);
    // it is asked anew when it has been away for a while, but not while it works
    r.desk.small_opens(false);
    assert_eq!(&*r.desk.small().unwrap().current, "s1");
    r.hear(json!({"chats":[row("s1", true), row("bb", false)]}));
    r.desk.small_opens(true);
    assert_eq!(&*r.desk.small().unwrap().current, "s1");
    r.hear(json!({"chats":[row("s1", false), row("bb", false)]}));
    r.desk.small_opens(true);
    assert!(r.desk.small().unwrap().current.is_empty());
}
#[test]
fn the_small_chat_goes_over_as_it_is() {
    let mut r = Room::new();
    let small = r.desk.small_opens(false);
    r.desk
        .with(small, |t, d, now| t.send("hello", None, d, now));
    r.hear(json!({"dialog":{"id":"s1","messages":[],"model":"a/large"}}));
    r.desk.with(small, |t, _, now| t.write("and more", now));
    r.said();
    // the large one is empty, so it takes that place, and nothing is asked for again
    assert_eq!(r.desk.small_over(), Some(small));
    assert_eq!(open_now(&r), ["s1"]);
    assert_eq!(r.desk.front().draft, "and more");
    assert!(r.desk.small().is_none());
    assert!(!r.names().contains(&"open".into()));
    // beside another one
    let small = r.desk.small_opens(false);
    r.desk.with(small, |t, d, _| t.open("aa", d));
    r.hear(json!({"dialog":{"id":"aa","messages":[],"model":"a/large"}}));
    r.desk.small_over();
    assert_eq!(open_now(&r), ["s1", "aa"]);
    // one that is there already is only shown
    let small = r.desk.small_opens(false);
    r.desk.with(small, |t, d, _| t.open("s1", d));
    r.hear(json!({"dialog":{"id":"s1","messages":[],"model":"a/large"}}));
    r.desk.small_over();
    assert_eq!(open_now(&r), ["s1", "aa"]);
    assert_eq!(&*r.desk.front().current, "s1");
}
#[test]
fn a_film_is_asked_for_piece_by_piece_and_goes_on_with_the_chat() {
    let films = |r: &mut Room| -> Vec<Value> {
        let all = r.said().into_iter();
        all.filter(|c| c["do"] == "film").collect()
    };
    let shot = |id: &str| {
        json!({"id":id,"kind":"edit","message":"m","at":1,"files":[
            {"id":id,"path":"a.rs","state":"changed","added":1,"removed":1}]})
    };
    let mut r = Room::new();
    r.open("aa", json!([]));
    r.desk.watch_film(&"aa".into());
    assert_eq!(films(&mut r), [json!({"do":"film","chat":"aa"})]);
    r.desk.film_at(0.);
    assert!(films(&mut r).is_empty(), "nobody knows yet what there is");
    r.hear(json!({"film":{"chat":"aa","shots":[shot("s1"),shot("s2")],"asks":[]}}));
    for _ in 0..2 {
        r.desk.film_at(0.)
    }
    assert_eq!(
        films(&mut r),
        [json!({"do":"film","chat":"aa","frames":["s1","s2"]})]
    );
    let frame = json!({"id":"s1","diff":"@@ -1 +1 @@\n-a\n+b\n"});
    r.hear(json!({"film":{"chat":"aa","frames":[frame]}}));
    // of another chat
    r.hear(json!({"film":{"chat":"bb","shots":[]}}));
    let seen = |r: &Room, n: usize| r.desk.film.as_ref().unwrap().seen(n).is_some();
    assert!(seen(&r, 0) && !seen(&r, 1));

    // first one sees what would be
    r.desk.film_back(1, true);
    r.desk.film_back(0, false);
    assert_eq!(
        films(&mut r),
        [
            json!({"do":"film","chat":"aa","back":"s1","preview":true}),
            json!({"do":"film","chat":"aa","back":"","leave":true})
        ]
    );
    // another answer makes it longer
    r.hear(json!({"chats":[row("aa", true), row("bb", true)]}));
    r.hear(json!({"chats":[row("aa", true), row("bb", false)]}));
    assert!(films(&mut r).is_empty());
    r.hear(json!({"chats":[row("aa", false), row("bb", false)]}));
    assert_eq!(films(&mut r).len(), 1);
    // and what was on its way when the engine went is asked for again
    r.desk.down("gone".into());
    r.desk.up();
    r.hear(json!({"hello":{"tools":true,"deltas":true,"film":true}}));
    assert_eq!(films(&mut r), [json!({"do":"film","chat":"aa"})]);
    r.desk.film_at(0.);
    assert_eq!(films(&mut r)[0]["frames"], json!(["s2"]));
}
