//! The way the files have gone in a chat, step by step, and the way back to any moment of it. Everything comes from the
//! copies that are kept of each edit, so there is nothing to record while the agent works.
use super::{worktree::joined, *};
use crate::{edits::Edit, repo};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// How a file of the project is called there.
fn named<'a>(root: Option<&Path>, path: &'a Path) -> Option<&'a Path> {
    let root = root?;
    let real = || path.strip_prefix(root.canonicalize().ok()?).ok();
    path.strip_prefix(root).ok().or_else(real)
}

/// What a command has printed at its end is enough to see how it went.
const LINES: usize = 14;
const LETTERS: usize = 1600;
/// What was taken back with one click has one moment.
const ONCE: u64 = 1500;

/// A file before and after one of the steps.
#[derive(Clone)]
struct Turn {
    record: usize,
    /// it was taken back
    back: bool,
}
struct Shot {
    at: u64,
    data: V,
    turns: Vec<Turn>,
}
/// All of a chat, as one can go through it.
struct Film {
    records: Vec<V>,
    shots: Vec<Shot>,
    asks: Vec<V>,
}
/// Where the content of a file is to be found: the record, and whether it is what came out of it.
type Side = (usize, bool);

fn short(text: &str, most: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let end = lines[lines.len().saturating_sub(LINES)..].join("\n");
    let from = end.chars().count().saturating_sub(LETTERS);
    end.chars().skip(from).collect()
}

impl Film {
    fn of(paths: &Paths, chat: &V, root: Option<&Path>) -> Self {
        let mut records = edits::changes(paths, s(&chat["id"]));
        // one that was stopped before it has written anything, and those in a copy for a helper or a race
        let apart = ["argonaut-worktrees", "nautilus-worktrees", "argonaut-races"];
        let apart = apart.map(|n| paths.state.with_file_name(n));
        records.retain(|r| {
            let path = Path::new(s(&r["path"]));
            (r["state"] != "prepared" || r["now"] == "applied")
                && (named(root, path).is_some() || !apart.iter().any(|a| path.starts_with(a)))
        });
        let mut shots: Vec<Shot> = vec![];
        let mut asks = vec![];
        let mut used = vec![false; records.len()];
        for m in list(&chat["messages"]) {
            if m["role"] == "user" {
                let text = short(s(&m["text"]), 400);
                if m["auto"] != true && chats::by_hand(m).is_none() {
                    asks.push(json!({"message":m["id"],"text":text,"at":m["at"]}))
                }
                continue;
            }
            let mut say = String::new();
            for p in list(&m["parts"]) {
                if p["type"] == "text" {
                    say = s(&p["text"]).into();
                    continue;
                }
                let id = s(&p["id"]);
                let path = |t: &Turn| s(&records[t.record]["path"]).to_owned();
                let mine = |r: &V| r["step"] == id || r["by"] == id;
                let mut turns: Vec<_> = (0..records.len())
                    .filter(|i| !id.is_empty() && mine(&records[*i]))
                    .map(|record| Turn {
                        record,
                        back: false,
                    })
                    .collect();
                turns.sort_by_key(path);
                // a plain command has no name
                let command = s(&p["name"]).is_empty() && p["state"] == "done";
                if turns.is_empty() && !command {
                    continue;
                }
                for t in &turns {
                    used[t.record] = true
                }
                let mut data = json!({"id":id,"message":m["id"],"why":p["why"],"say":short(&say, 400),
                    "kind":if command {"command"} else {"edit"}});
                if command {
                    data["command"] = json!(short(s(&p["command"]), 2000));
                    data["code"] = p["code"].clone();
                    data["output"] = json!(tail(s(&p["output"])));
                    data["took"] = p["took"].clone();
                    data["more"] = p["changed"]["more"].clone()
                }
                let at = turns.iter().map(|t| &records[t.record]["at"]);
                let at = at.chain([&p["began"], &p["at"], &m["at"]]);
                let at = at.filter_map(V::as_u64).next().unwrap_or(0);
                say.clear();
                shots.push(Shot { at, data, turns })
            }
        }
        // what was done by hand, or came from somewhere else, has its place by the time
        let mut others: BTreeMap<(u64, String), Vec<Turn>> = BTreeMap::new();
        let mut add = |at: u64, by: &str, turn: Turn| {
            let near = others
                .iter_mut()
                .find(|(k, _)| k.1 == by && at.abs_diff(k.0) < ONCE);
            match near {
                Some((_, all)) => all.push(turn),
                None => drop(others.insert((at, by.into()), vec![turn])),
            }
        };
        for (i, r) in records.iter().enumerate() {
            if !used[i] {
                let turn = Turn {
                    record: i,
                    back: false,
                };
                add(r["at"].as_u64().unwrap_or(0), s(&r["by"]), turn)
            }
        }
        // the newest was taken back first
        for (i, r) in records.iter().enumerate().rev() {
            if r["state"] == "undone" {
                let turn = Turn {
                    record: i,
                    back: true,
                };
                add(r["undone_at"].as_u64().unwrap_or(u64::MAX), "undo", turn)
            }
        }
        for ((at, by), turns) in others {
            let (kind, to) = match by.split_once(':') {
                Some(("back", to)) => ("back", to),
                _ => match &*by {
                    k @ ("undo" | "race" | "helper") => (k, ""),
                    _ => ("other", ""),
                },
            };
            let first = &turns[0];
            let side = if first.back { "-" } else { "" };
            let id = format!("{side}{}", s(&records[first.record]["step"]));
            let shot = Shot {
                at,
                data: json!({"id":id,"kind":kind,"to":to}),
                turns,
            };
            let place = shots.iter().position(|s| s.at > at).unwrap_or(shots.len());
            shots.insert(place, shot)
        }
        for shot in &mut shots {
            let files = shot.turns.iter().map(|t| {
                let r = &records[t.record];
                let path = Path::new(s(&r["path"]));
                let name = named(root, path).unwrap_or(path);
                let (new, gone) = (r["existed"] == false, r["gone"] == true);
                let (new, gone) = if t.back { (gone, new) } else { (new, gone) };
                let (added, removed) = match t.back {
                    true => (&r["removed"], &r["added"]),
                    false => (&r["added"], &r["removed"]),
                };
                let id = format!("{}{}", if t.back { "-" } else { "" }, s(&r["step"]));
                json!({"id":id,"path":name,"added":added,"removed":removed,
                    "state":if new {"new"} else if gone {"gone"} else {"changed"}})
            });
            shot.data["files"] = files.collect();
            shot.data["at"] = json!(if shot.at == u64::MAX { 0 } else { shot.at });
        }
        Self {
            records,
            shots,
            asks,
        }
    }
    /// What a file is before or after a step. The outer one is for a copy that is gone.
    fn content(&self, paths: &Paths, chat: &str, (record, after): Side) -> Option<Option<Vec<u8>>> {
        let r = &self.records[record];
        if after && r["gone"] == true || !after && r["existed"] == false {
            return Some(None);
        }
        let side = if after { "after" } else { "before" };
        let at = edits::folder(paths, chat).join(format!("{}.{side}", s(&r["step"])));
        let data = std::fs::read(at).ok()?;
        (compact::hex(&data) == s(&r[side])).then_some(Some(data))
    }
    /// How each file was after this many shots, as far as they say it.
    fn after(&self, n: usize) -> BTreeMap<PathBuf, Side> {
        let turns = self.shots[..n].iter().flat_map(|s| &s.turns);
        turns
            .map(|t| {
                let path = PathBuf::from(s(&self.records[t.record]["path"]));
                (path, (t.record, !t.back))
            })
            .collect()
    }
    /// How each file that changes later was after this many shots.
    fn wanted(&self, n: usize) -> BTreeMap<PathBuf, Side> {
        let then = self.after(n);
        let mut out = BTreeMap::new();
        for t in self.shots[n..].iter().flat_map(|s| &s.turns) {
            let path = PathBuf::from(s(&self.records[t.record]["path"]));
            let first = then.get(&path).copied().unwrap_or((t.record, t.back));
            out.entry(path).or_insert(first);
        }
        out
    }
    /// A file without what the steps after so many shots have done to it. What somebody has written there between them
    /// stays. Nothing when the two can not be told apart.
    fn without(
        &self,
        paths: &Paths,
        chat: &str,
        path: &Path,
        now: &Option<Vec<u8>>,
        n: usize,
    ) -> Result<Option<Option<Vec<u8>>>, String> {
        let mut now = now.clone();
        let turns = self.shots[n..].iter().flat_map(|s| &s.turns).rev();
        for t in turns.filter(|t| Path::new(s(&self.records[t.record]["path"])) == path) {
            let sides = [t.back, !t.back].map(|side| self.content(paths, chat, (t.record, side)));
            let [Some(old), Some(new)] = sides else {
                return Ok(None);
            };
            now = match (&old, &now, &new) {
                _ if now == new => old,
                (Some(o), Some(is), Some(n)) => match joined(n, is, o)? {
                    Some(all) => Some(all),
                    None => return Ok(None),
                },
                _ => return Ok(None),
            }
        }
        Ok(Some(now))
    }
    fn frame(&self, paths: &Paths, chat: &str, id: &str) -> V {
        let (back, step) = match id.strip_prefix('-') {
            Some(step) => (true, step),
            None => (false, id),
        };
        let Some(i) = self.records.iter().position(|r| r["step"] == step) else {
            return json!({"id":id,"problem":"there is no copy of it any more"});
        };
        let sides = [(i, back), (i, !back)].map(|side| self.content(paths, chat, side));
        let [Some(old), Some(new)] = sides else {
            return json!({"id":id,"problem":"there is no copy of it any more"});
        };
        let mut frame = repo::whole(
            old.as_deref().unwrap_or_default(),
            new.as_deref().unwrap_or_default(),
        );
        frame["id"] = json!(id);
        frame
    }
    /// The project goes back to how it was after the shot `to`, or before all of them. What somebody else has written
    /// in the files stays where that can be. `leave`: files in which it can not are left as they are.
    fn back(&self, paths: &Paths, chat: &str, root: Option<&Path>, c: &V) -> Result<V, String> {
        let to = s(&c["back"]);
        let n = match self.shots.iter().position(|s| s.data["id"] == to) {
            Some(i) => i + 1,
            None if to.is_empty() => 0,
            None => return Err("This moment is not there any more".into()),
        };
        let last = self.after(self.shots.len());
        let (mut ready, mut files, mut stay) = (vec![], vec![], 0);
        for (path, want) in self.wanted(n) {
            let name = named(root, &path);
            let shown = name.unwrap_or(&path).display().to_string();
            let mut tell = |how: &str, edit: Option<&Edit>| {
                let (added, removed) = edit.map_or((0, 0), |e| (e.added, e.removed));
                files.push(json!({"path":shown,"how":how,"added":added,"removed":removed}))
            };
            if root.is_some() && name.is_none() {
                stay += 1;
                tell("outside", None);
                continue;
            }
            let all = (
                self.content(paths, chat, last[&path]),
                self.content(paths, chat, want),
                edits::content(&path),
            );
            let (Some(base), Some(want), Ok(now)) = all else {
                stay += 1;
                tell("lost", None);
                continue;
            };
            let mode = self.records[last[&path].0]["mode"].as_u64();
            let without = self.without(paths, chat, &path, &now, n)?;
            let (how, new) = match without {
                Some(new) if new == now => continue,
                Some(None) => ("goes", None),
                Some(new) if new == want => ("back", new),
                Some(new) => ("joined", new),
                // what was written in between goes as well, and nothing of it is lost: this is a step too
                None if now == base && now != want => ("over", want),
                None if now == want => continue,
                None => ("conflict", None),
            };
            if how == "conflict" {
                stay += 1;
                tell(how, None);
                continue;
            }
            let edit =
                Edit::turns(&path, now, new, mode.map(|m| m as u32)).part_of(&format!("back:{to}"));
            tell(how, Some(&edit));
            ready.push(edit)
        }
        let mut told =
            json!({"to":to,"preview":c["preview"]==true,"files":files,"stay":stay,"done":false});
        if c["preview"] == true || stay > 0 && c["leave"] != true {
            return Ok(told);
        }
        let mut done = vec![];
        for edit in &ready {
            let step = token();
            if let Err(e) = edit.apply(paths, chat, &step) {
                // all of it or nothing
                done.reverse();
                edits::undo(paths, chat, &done, false);
                return Err(e);
            }
            done.push(json!(step));
            let gone = !edit.path.exists();
            let folders = edit.path.ancestors().skip(1);
            for dir in
                folders.take_while(|d| gone && root.is_some_and(|r| *d != r && d.starts_with(r)))
            {
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
            }
        }
        told["done"] = json!(true);
        Ok(told)
    }
}

/// What the user has put back by hand since the last answer, for the one who remembers it otherwise.
pub(super) fn put_back(paths: &Paths, chat: &V) -> Option<V> {
    let since = list(&chat["messages"]).last()?["at"].as_u64()?;
    let mut all: Vec<String> = edits::records(paths, s(&chat["id"]))
        .iter()
        .filter(|r| {
            let by = s(&r["by"]);
            let here = by == "undo" || by.starts_with("back:");
            let at = if here { &r["at"] } else { &r["undone_at"] };
            at.as_u64().is_some_and(|at| at > since)
        })
        .map(|r| s(&r["path"]).to_owned())
        .collect();
    all.sort();
    all.dedup();
    let n = all.len();
    if n == 0 {
        return None;
    }
    all.truncate(40);
    let more = match n - all.len() {
        0 => String::new(),
        n => format!("\nand {n} more"),
    };
    let text = format!(
        "Since your last answer the user has put these files back to an earlier state, by hand. What you remember of them is out of date: read them again before you work on them, and do not bring back what was there without being asked.\n{}{more}",
        all.join("\n")
    );
    Some(json!({"name":"put back","text":text}))
}

impl Owner {
    /// `film {chat}` tells all steps, with `frames` how files look around some of them, and `back` goes to one.
    pub(super) fn film(&mut self, c: &V) -> io::Result<()> {
        let to = protocol::asker();
        let id = s(&c["chat"]).to_owned();
        let Some(chat) = self.chats.items.get(&id) else {
            return emit(json!({"note":"Chat no longer exists"}));
        };
        let goes = c["back"].is_string();
        if goes && c["preview"] != true && self.busy(&id) {
            return emit(json!({"note":"Wait for the current response"}));
        }
        let root = self.scope(chat).root;
        let (chat, c, tx, paths) = (chat.clone(), c.clone(), self.tx.clone(), self.paths.clone());
        tokio::task::spawn_blocking(move || {
            let film = Film::of(&paths, &chat, root.as_deref());
            let mut told = json!({"chat":id});
            let mut again = false;
            if c["frames"].is_array() {
                let frames = list(&c["frames"]).iter().take(16);
                told["frames"] = frames.map(|f| film.frame(&paths, &id, s(f))).collect()
            } else if goes {
                told["back"] = match film.back(&paths, &id, root.as_deref(), &c) {
                    Ok(v) => v,
                    Err(e) => json!({"to":c["back"],"problem":e}),
                };
                again = told["back"]["done"] == true;
            }
            let film = if again {
                Film::of(&paths, &chat, root.as_deref())
            } else {
                film
            };
            if again || !goes && c["frames"].is_null() {
                told["shots"] = film.shots.into_iter().map(|s| s.data).collect();
                told["asks"] = json!(film.asks)
            }
            let _ = tx.blocking_send(Event::Answer(to, json!({"film":told})));
        });
        Ok(())
    }
}
