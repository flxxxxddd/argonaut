//! Lines as an engine writes them, and lines as it wants to read them.
use argonaut_protocol::*;
use serde_json::{Value, json};

fn one(line: Value) -> Event {
    let got = Line::read(&line.to_string());
    assert_eq!(got.faults, [""; 0]);
    assert_eq!(got.events.len(), 1, "{got:?}");
    got.events.into_iter().next().unwrap()
}
#[test]
fn the_first_word_has_its_company() {
    let line = json!({"engine":1,"detached":true,"compact":"local","release":"0.2.0","seq":4});
    let Event::Engine(e) = one(line) else {
        panic!()
    };
    assert!(e.version == 1 && e.detached && &*e.compact == "local" && &*e.release == "0.2.0");
}
#[test]
fn a_line_with_two_events_gives_the_words_back_first() {
    let got =
        Line::read(r#"{"note":"no model","back":{"text":"hi","files":[],"with":["window"]}}"#);
    assert!(matches!(&got.events[0], Event::Back(b) if &*b.text == "hi" && b.with.len() == 1));
    assert!(matches!(&got.events[1], Event::Note(n) if &**n == "no model"));
}
#[test]
fn what_cannot_be_read_is_empty_and_the_rest_stays() {
    let got = Line::read(
        &json!({"dialog":{"id":"aa","trusted":"yes","messages":[
            {"id":"u","role":"user","text":"hi","files":null},
            {"id":"m","role":"assistant","took":3,"effort":"high","parts":[
                {"type":"tool","id":"s","state":"dancing","command":"ls","args":true,"code":null}
            ]}
        ]}})
        .to_string(),
    );
    let Event::Dialog(d) = &got.events[0] else {
        panic!()
    };
    assert!(!d.trusted && d.messages.len() == 2 && &*d.messages[0].text == "hi");
    let m = &d.messages[1];
    assert_eq!(m.took, Some(3.));
    assert_eq!(&*m.effort.0.policy, "high");
    assert!(m.parts[0].short() && m.parts[0].state == State::Done);
    assert_eq!(got.faults.len(), 2, "{:?}", got.faults);
}
#[test]
fn a_newer_engine_breaks_nothing() {
    let got = Line::read(r#"{"dream":{"x":1},"note":"still here"}"#);
    assert_eq!(got.events.len(), 1);
    assert!(Line::read("not json").events.is_empty());
    assert!(Line::read("[1]").events.is_empty());
}
#[test]
fn a_clipboard_without_files_says_nothing() {
    assert_eq!(one(json!({"pasted":null})), Event::Pasted(None));
    assert_eq!(
        one(json!({"pasted":["/a b"]})),
        Event::Pasted(Some(vec!["/a b".into()]))
    );
}

fn said(c: &Command) -> Value {
    serde_json::from_str(&c.line(None)).unwrap()
}
#[test]
fn commands_are_flat() {
    assert_eq!(
        said(&Command::Allow {
            chat: "aa".into(),
            step: "s".into(),
            allow: true,
            terminal: false,
            follow: false,
        }),
        json!({"do":"allow","chat":"aa","step":"s","allow":true})
    );
    assert_eq!(
        said(&Command::Memory {
            chat: "aa".into(),
            act: MemoryAct::Change {
                scope: "project".into(),
                id: Some("f".into()),
                pinned: None,
                off: None,
                drop: Some(true),
                mode: None
            }
        }),
        json!({"do":"memory","chat":"aa","act":"change","scope":"project","id":"f","drop":true})
    );
    assert_eq!(
        said(&Command::Link(LinkAct::Join { code: "c".into() })),
        json!({"do":"link","act":"join","code":"c"})
    );
    assert_eq!(
        said(&Command::Link(LinkAct::default())),
        json!({"do":"link"})
    );
    assert_eq!(
        said(&Command::Hooks {
            chat: "".into(),
            act: Default::default()
        }),
        json!({"do":"hooks","chat":""})
    );
    assert_eq!(said(&Command::Wipe), json!({"do":"wipe"}));
}
#[test]
fn nothing_and_not_said_are_two_things() {
    let limits = |tokens| {
        said(&Command::Limits {
            chat: Some("aa".into()),
            steps: None,
            minutes: None,
            tokens,
            reset: false,
        })
    };
    assert_eq!(
        limits(Some(None)),
        json!({"do":"limits","chat":"aa","tokens":null})
    );
    assert_eq!(
        limits(Some(Some(9))),
        json!({"do":"limits","chat":"aa","tokens":9})
    );
    assert_eq!(limits(None), json!({"do":"limits","chat":"aa"}));
}
#[test]
fn a_question_goes_with_all_of_it() {
    let send = Command::Send(Box::new(Send {
        chat: "aa".into(),
        text: "hi".into(),
        mode: Some(Mode::Plan),
        ..Default::default()
    }));
    assert_eq!(
        serde_json::from_str::<Value>(&send.line(Some("w:1"))).unwrap(),
        json!({"do":"send","req":"w:1","chat":"aa","text":"hi","files":[],"with":[],"model":"","followup":false,"mode":"plan"})
    );
}
#[test]
fn a_key_is_never_in_a_log() {
    let p = Command::Provider(ProviderSet {
        key: Some("sk-secret".into()),
        ..Default::default()
    });
    assert!(p.line(None).contains("sk-secret") && !format!("{p:?}").contains("sk-secret"));
    let l = Command::Link(LinkAct::Join {
        code: "secret".into(),
    });
    assert!(!format!("{l:?}").contains("secret"));
}
