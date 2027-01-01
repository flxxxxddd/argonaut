//! Changes, commits and the way to a server, one step at a time, each because the user has clicked it.
use super::*;
use crate::repo::{self, Repo};
use std::path::{Path, PathBuf};

/// A server that its name does not tell is asked what it is.
async fn kind(http: &reqwest::Client, host: &str) -> &'static str {
    if let Some(k) = repo::kind(host) {
        return k;
    }
    let says = async |path: &str| {
        let wait = Duration::from_secs(4);
        let got = http.get(format!("https://{host}{path}")).timeout(wait);
        let got = got.send().await.ok()?;
        let json = got.headers().get("content-type")?.to_str().ok()?;
        json.contains("json").then(|| got.status().as_u16())
    };
    let (lab, forge) = tokio::join!(says("/api/v4/version"), says("/api/v1/version"));
    match (lab, forge) {
        (Some(200 | 401), _) => "gitlab",
        (_, Some(200 | 401 | 403)) => "forgejo",
        _ => "gitlab",
    }
}
/// The first address of a page in what a server has said after a push.
fn address(said: &str) -> Option<&str> {
    said.split_whitespace().find(|w| w.starts_with("https://"))
}
fn look(paths: &Paths, chat: &str, root: &Path, against: &str) -> V {
    let found = Repo::of(root);
    let mut v = match &found {
        Some(r) => r.look(against).unwrap_or_else(|e| json!({"problem":e})),
        None => json!({"none":true}),
    };
    if against == "chat" {
        v["files"] = json!(repo::of_chat(paths, chat, root))
    }
    v
}
fn step(c: &V, r: &Repo) -> Result<String, String> {
    match s(&c["act"]) {
        "commit" => r.commit(list(&c["files"]), s(&c["message"])),
        "push" => r.push(),
        "pull" => r.pull(),
        "fetch" => r.fetch(),
        "switch" => r.switch(s(&c["name"]), c["new"] == true),
        _ => Err("Unknown or invalid command".into()),
    }
}

impl Owner {
    pub(super) fn git(&mut self, c: &V) -> io::Result<()> {
        let to = protocol::asker();
        let mut answer = pick(c, &["chat", "project", "against"]);
        let Some(root) = self.root(c) else {
            answer["none"] = json!(true);
            return emit(json!({"git":answer}));
        };
        match s(&c["act"]) {
            "word" => {
                self.word(c, root, to);
                return Ok(());
            }
            "request" => {
                self.request(c, root, to);
                return Ok(());
            }
            _ => {}
        }
        let (mut c, tx, paths) = (c.clone(), self.tx.clone(), self.paths.clone());
        // only a chat that is there has written something
        if !self.chats.items.contains_key(s(&c["chat"])) {
            c["chat"] = json!("")
        }
        let one = self.git.clone();
        tokio::task::spawn_blocking(move || {
            let chat = s(&c["chat"]);
            let against = s(&c["against"]);
            let say = |v: V| tx.blocking_send(Event::Answer(to, v)).is_ok();
            let act = s(&c["act"]);
            if act == "diff" {
                let (path, whole) = (s(&c["path"]), c["whole"] == true);
                let got = match against {
                    "chat" => repo::diff_of_chat(&paths, chat, &root, path, whole),
                    _ => Repo::of(&root)
                        .ok_or_else(|| "this is no repository".to_owned())
                        .and_then(|r| r.diff(path, s(&c["from"]), against, whole)),
                };
                let got = got.unwrap_or_else(|e| json!({"problem":e}));
                merge(&mut answer, got);
                merge(&mut answer, pick(&c, &["path", "whole"]));
                say(json!({"gitDiff":answer}));
                return;
            }
            if !act.is_empty() {
                // one step after another, whoever has clicked
                let _one = one.lock().unwrap_or_else(|e| e.into_inner());
                let done = match Repo::of(&root) {
                    Some(r) => step(&c, &r),
                    None => Err("this is no repository".into()),
                };
                let (ok, text) = match done {
                    Ok(t) => (true, t),
                    Err(t) => (false, t),
                };
                let url = address(&text).filter(|_| act == "push");
                say(
                    json!({"gitSaid":{"chat":chat,"project":c["project"],"act":act,"ok":ok,"text":text,"url":url}}),
                );
            }
            merge(&mut answer, look(&paths, chat, &root, against));
            say(json!({"git":answer}));
        });
        Ok(())
    }
    /// The quick model finds the words for a commit, or for a request to merge.
    fn word(&self, c: &V, root: PathBuf, to: u64) {
        let chat = s(&c["chat"]).to_owned();
        let of = self.chats.items.get(&chat);
        let model = of.map_or(s(&self.cfg["model"]), |c| s(&c["model"]));
        let (request, files) = (c["request"] == true, list(&c["files"]).to_vec());
        let teller = self.quickest(model);
        let (http, tx) = (self.http.clone(), self.tx.clone());
        let about = pick(c, &["chat", "project", "act", "request"]);
        let known = of.is_some();
        tokio::spawn(async move {
            let found = async {
                let mut teller = teller?;
                let read = move || {
                    let r = Repo::of(&root).ok_or("this is no repository")?;
                    r.material(&files, request)
                };
                let material = tokio::task::spawn_blocking(read)
                    .await
                    .map_err(|_| "it could not be read")??;
                teller.brief = Some(4000);
                let prompt = repo::prompt(&material, request);
                let messages = [json!({"role":"user","content":prompt})];
                let mut text = String::new();
                let asked = teller
                    .ask(&http, &[], &messages, |kind, bit, _| {
                        if kind == "text" {
                            text += bit
                        }
                    })
                    .await;
                let spent = teller.settle();
                let _ = match (spent, known) {
                    (Some(e), true) => tx.send(Event::Aside(chat, e)).await,
                    (e, _) => tx.send(Event::Spent(e)).await,
                };
                asked.map_err(|e| e.message())?;
                Some(repo::message(&text))
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| "the model had no words for it".to_owned())
            };
            let got = found.await;
            let mut said = about;
            said["ok"] = json!(got.is_ok());
            said["text"] = json!(got.unwrap_or_else(|e| e));
            let _ = tx.send(Event::Answer(to, json!({"gitSaid":said}))).await;
        });
    }
    /// The address of the page where a request to merge is made. Nothing is sent there from here.
    fn request(&self, c: &V, root: PathBuf, to: u64) {
        let (title, body) = (s(&c["title"]).to_owned(), s(&c["body"]).to_owned());
        let (http, tx) = (self.http.clone(), self.tx.clone());
        let mut said = pick(c, &["chat", "project", "act"]);
        tokio::spawn(async move {
            let place = move || Repo::of(&root).ok_or("this is no repository")?.place();
            let place = tokio::task::spawn_blocking(place).await;
            let place = place.unwrap_or_else(|_| Err("it could not be read".into()));
            let got = match place {
                Ok((host, at, branch, base)) => {
                    let kind = kind(&http, &host).await;
                    repo::request(kind, (&host, &at), (&branch, &base), &title, &body)
                        .ok_or_else(|| "its server has no pages".to_owned())
                }
                Err(e) => Err(e),
            };
            said["ok"] = json!(got.is_ok());
            match got {
                Ok(url) => said["url"] = json!(url),
                Err(e) => said["text"] = json!(e),
            }
            let _ = tx.send(Event::Answer(to, json!({"gitSaid":said}))).await;
        });
    }
}
fn merge(into: &mut V, from: V) {
    if let (Some(a), V::Object(b)) = (into.as_object_mut(), from) {
        a.extend(b)
    }
}

#[cfg(test)]
mod tests {
    use super::address;

    #[test]
    fn a_server_says_where_to_go_on() {
        let said = "remote: \nremote: To create a merge request for work, visit:\nremote:   https://h.org/g/r/-/merge_requests/new?a=b\nremote:\nTo h.org:g/r.git";
        assert_eq!(
            address(said),
            Some("https://h.org/g/r/-/merge_requests/new?a=b")
        );
        assert_eq!(address("Everything up-to-date"), None);
    }
}
