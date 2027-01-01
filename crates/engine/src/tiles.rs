//! What goes on in the chats, in a few words for each: for a window that shows many of them at once.
use crate::{chats::by_hand, *};

/// So much of the end of what was said comes along.
const LAST: usize = 600;

fn end(text: &str, most: usize) -> &str {
    let text = text.trim();
    match text.char_indices().rev().nth(most) {
        // not from the middle of a word
        Some((i, _)) => {
            let cut = &text[i..];
            cut.find(char::is_whitespace)
                .map_or(cut, |w| cut[w..].trim_start())
        }
        None => text,
    }
}
/// What is done by this step, in the words of the model, and the thing itself.
fn step(p: &V, out: &mut V) {
    let change = s(&p["change"]["shown"]);
    out["step"] = p["id"].clone();
    out["why"] = json!(match s(&p["why"]) {
        "" if !change.is_empty() => "edit a file",
        why => why,
    });
    out["what"] = json!(match (change, s(&p["command"])) {
        ("", command) => end(command, 400),
        (change, _) => change,
    });
}
/// It can be allowed at a glance: all of it is there, and it does nothing unusual.
fn brief(p: &V) -> bool {
    let command = s(&p["command"]);
    p["state"] == "ask"
        && p.get("change").is_none()
        && s(&p["diff"]).is_empty()
        && p["root"] != true
        && p["outside"] != true
        && s(&p["reach"]).is_empty()
        && (1..180).contains(&command.chars().count())
        && command.lines().count() < 4
}
pub fn tile(c: &V) -> V {
    let msgs = list(&c["messages"]);
    let mut out = json!({"chat":c["id"],"does":"","last":""});
    let Some(m) = msgs.last() else { return out };
    let parts = list(&m["parts"]);
    let said = msgs.iter().rev().take(4).find_map(|m| {
        let of = |p: &&V| p["type"] == "text" && !s(&p["text"]).trim().is_empty();
        let text = match m["role"] == "user" {
            true => s(&m["text"]),
            false => s(&list(&m["parts"]).iter().rev().find(of)?["text"]),
        };
        (!text.is_empty()).then(|| end(text, LAST))
    });
    out["last"] = json!(said.unwrap_or_default());
    out["steps"] = json!(parts.iter().filter(|p| p["type"] == "tool").count());
    if m["role"] == "user" {
        if let Some(p) = by_hand(m).filter(|p| p["state"] == "running") {
            out["does"] = json!("runs");
            step(p, &mut out)
        }
        return out;
    }
    out["error"] = json!(s(&m["error"]));
    out["took"] = m["took"].clone();
    if let Some(p) = parts
        .iter()
        .find(|p| matches!(s(&p["state"]), "ask" | "question"))
    {
        out["does"] = json!(match (s(&p["state"]), s(&p["name"])) {
            ("ask", _) => "asks",
            (_, "ask_user") => "question",
            _ => "plan",
        });
        step(p, &mut out);
        out["brief"] = json!(brief(p));
        let args = &p["args"];
        match s(&p["name"]) {
            "ask_user" => out["what"] = args["questions"][0]["title"].clone(),
            "propose_plan" => out["what"] = args["goal"].clone(),
            "propose_exit_plan" => out["what"] = args["plan"]["goal"].clone(),
            _ => {}
        }
    } else if m.get("took").is_none() {
        out["at"] = m["at"].clone();
        match parts.last() {
            Some(p) if p["type"] == "text" => out["does"] = json!("writes"),
            Some(p) if p["type"] == "tool" && p["state"] == "running" => {
                out["does"] = json!("runs");
                step(p, &mut out)
            }
            _ => out["does"] = json!("thinks"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_in_a_few_words() {
        let chat = |parts: V, more: V| {
            let mut m = json!({"role":"assistant","at":5,"parts":parts});
            for (k, v) in more.as_object().unwrap() {
                m[k] = v.clone()
            }
            tile(&json!({"id":"aa","messages":[{"role":"user","text":"do it"},m]}))
        };
        let text = json!({"type":"text","text":"well "});
        let t = chat(json!([]), json!({}));
        assert_eq!(
            (&t["does"], &t["last"]),
            (&json!("thinks"), &json!("do it"))
        );
        let t = chat(json!([text]), json!({}));
        assert_eq!((&t["does"], &t["last"]), (&json!("writes"), &json!("well")));
        let run = json!({"type":"tool","id":"1","state":"running","command":"ls","why":"look"});
        let t = chat(json!([text, run]), json!({}));
        assert_eq!(
            (&t["does"], &t["what"], &t["last"]),
            (&json!("runs"), &json!("ls"), &json!("well"))
        );
        let ask = json!({"type":"tool","id":"2","state":"ask","command":"rm x","change":{"shown":"a.rs"}});
        let t = chat(json!([ask]), json!({}));
        assert_eq!(
            (&t["does"], &t["what"], &t["why"]),
            (&json!("asks"), &json!("a.rs"), &json!("edit a file"))
        );
        // only what can be read in full is allowed from there
        assert_eq!(t["brief"], false);
        let may = |more: V| {
            let mut p = json!({"type":"tool","id":"2","state":"ask","command":"make"});
            for (k, v) in more.as_object().unwrap() {
                p[k] = v.clone()
            }
            chat(json!([p]), json!({}))["brief"] == true
        };
        assert!(may(json!({})));
        for no in [
            json!({"root":true}),
            json!({"reach":"keys"}),
            json!({"outside":true}),
            json!({"command":"x ".repeat(99)}),
            json!({"command":"a\nb\nc\nd"}),
        ] {
            assert!(!may(no))
        }
        let q = json!({"type":"tool","id":"3","name":"ask_user","state":"question","args":{"questions":[{"title":"Which?"}]}});
        assert_eq!(chat(json!([q]), json!({}))["what"], "Which?");
        let t = chat(json!([text]), json!({"took":2.0,"error":"no"}));
        assert_eq!((&t["does"], &t["error"]), (&json!(""), &json!("no")));
        assert_eq!(tile(&json!({"id":"aa"}))["does"], "");
    }
    #[test]
    fn the_end_begins_with_a_word() {
        assert_eq!(end("one two three", 8), "three");
        assert_eq!(end("one two three", 90), "one two three");
        assert_eq!(end("раздватри", 3), "атри");
    }
}
