mod see;
pub(super) use see::listed;

use super::*;
use crate::{
    context::{CUT, CUT_COMMAND},
    generation::Request,
    stream::{Answer, Call},
};
use std::{path::PathBuf, time::Instant};
use tokio::sync::oneshot;
#[derive(Clone, Copy)]
pub(super) enum Point {
    Live,
    Save,
    /// True: it stays in the project, behind the fence or with what the user has opened.
    Ask(bool),
    Boundary,
    Done,
}
pub(super) struct Update {
    pub chat: String,
    pub message: V,
    pub point: Point,
    pub ack: Option<oneshot::Sender<bool>>,
    pub reply: Option<oneshot::Sender<V>>,
}
/// A plan may identify files, but may not turn a path into a read grant.
pub(super) fn base(plan: &V, scope: &policy::Scope) -> Result<V, String> {
    let mut out = json!({});
    let mut room = 20_000_000u64;
    for raw in list(&plan["steps"]).iter().flat_map(|p| list(&p["files"])) {
        let name = s(raw);
        if out.get(name).is_some() {
            continue;
        }
        let place = scope.place(name)?;
        if !place.inside || policy::sensitive(&place.path) {
            return Err("Choose a project and list only non-sensitive files inside it.".into());
        }
        let path = place.path;
        let hash = match std::fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => V::Null,
            Ok(m) if m.is_file() && m.len() <= room => {
                room -= m.len();
                json!(compact::hex(
                    &std::fs::read(&path).map_err(|_| "Cannot check a planned file")?
                ))
            }
            _ => {
                return Err(
                    "Cannot check the planned files (regular files, 20 MB in total).".into(),
                );
            }
        };
        out[name] = json!({"path":path,"hash":hash});
    }
    Ok(out)
}
pub(super) fn bind_plan(
    mut plan: V,
    scope: &policy::Scope,
    run: &V,
    id: V,
    revision: u64,
) -> Result<V, String> {
    plan["scope"] = json!(scope.root);
    plan["run"] = run.clone();
    plan["planId"] = id;
    plan["base"] = base(&plan, scope)?;
    Ok(ask::sealed(plan, revision))
}
pub(super) fn settle(part: &mut V, reply: &V) {
    part["state"] = json!("done");
    part["code"] = json!(0);
    for k in ["told", "answer", "args", "revisions"] {
        if !reply[k].is_null() {
            part[k] = reply[k].clone()
        }
    }
}
struct Turn {
    chat: String,
    message: V,
    tx: mpsc::Sender<Event>,
    drawn: Option<Instant>,
    saved: Instant,
    step: u64,
    limits: run::Limits,
    /// The last call with its outcome, and how often it came in a row.
    same: (String, u32),
    mode: policy::Mode,
    scope: policy::Scope,
    known: know::Known,
    hooks: Vec<V>,
    paths: Paths,
    board: terminal::Board,
    crew: workers::Crew,
    servers: Vec<V>,
    pool: mcp::Pool,
    /// Who retells the earlier part. None: the engine shortens it without a model.
    teller: Option<Request>,
    /// It is the quick model, so what it tells may turn out to be for nothing.
    cheap: bool,
    /// Earlier turns in pieces, as far as they are told.
    layers: V,
    /// The earlier steps of this answer, told while the work goes on.
    ahead: Option<Ahead>,
    /// What the last request took of what there is, in tokens, and the level at which the agent was told so.
    full: (u64, u64),
    hinted: u64,
    http: reqwest::Client,
    web: web::Web,
    fence: fence::Fence,
    /// The quick model as well: it searches with the tool of its server.
    finder: Option<Request>,
    /// The project follows the work without a question.
    alone: bool,
    eyes: see::Eyes,
}
struct Ahead {
    /// So many messages of this answer are in it.
    at: usize,
    task: tokio::task::JoinHandle<Result<String, String>>,
}
/// From this load on the steps of a long answer are told ahead.
const AHEAD: u64 = 50;
/// At these loads the agent hears once how full it is, and what it could let go of.
const HINTS: [u64; 2] = [45, 62];
/// How long this chat has been quiet: the time since its last answer.
fn quiet(before: &[V]) -> u64 {
    let last = before.iter().rev().find(|m| m["role"] == "assistant");
    last.map_or(0, |m| {
        let took = (m["took"].as_f64().unwrap_or(0.) * 1000.) as u64;
        millis().saturating_sub(m["at"].as_u64().unwrap_or(u64::MAX).saturating_add(took))
    })
}
/// The server says itself that nothing of the last answer came from a cache. Many have one of their own, also
/// when nobody has asked for it, so a setting would not tell.
fn no_cache(before: &[V]) -> bool {
    let last = before.iter().rev().find(|m| m["role"] == "assistant");
    last.is_some_and(|m| m["usage"]["reported"]["cached"] == 0)
}
/// Why the loop ended at a boundary: the run can go on later.
fn exceeded(l: &run::Limits, step: u64, started: Instant, message: &V) -> Option<&'static str> {
    let tokens = ["input", "output"]
        .iter()
        .filter_map(|k| message["usage"]["reported"][k].as_u64())
        .sum::<u64>();
    if l.steps.is_some_and(|n| step >= n) {
        Some("steps")
    } else if l
        .minutes
        .is_some_and(|n| started.elapsed().as_secs() >= n * 60)
    {
        Some("time")
    } else if l.tokens.is_some_and(|n| tokens >= n) {
        Some("tokens")
    } else {
        None
    }
}
impl Turn {
    fn parts(&mut self) -> &mut Vec<V> {
        self.message["parts"].as_array_mut().unwrap()
    }
    fn stamp(&mut self) {
        let run = &self.message["run"];
        let (step, attempt) = (run["stepId"].clone(), run["attempt"].clone());
        for p in self
            .parts()
            .iter_mut()
            .rev()
            .take_while(|p| p.get("stepId").is_none())
        {
            p["stepId"] = step.clone();
            p["attempt"] = attempt.clone();
            p["at"] = json!(millis());
        }
        // How long a step has worked, without the wait for a yes.
        for p in self.parts().iter_mut().filter(|p| p["type"] == "tool") {
            match (s(&p["state"]), p["began"].as_u64()) {
                ("running", None) => p["began"] = json!(millis()),
                ("done", Some(began)) if p.get("took").is_none() => {
                    p["took"] = json!(millis().saturating_sub(began) / 1000)
                }
                _ => {}
            }
        }
    }
    fn send(&self, point: Point, ack: Option<oneshot::Sender<bool>>) -> Event {
        Event::Turn(Update {
            chat: self.chat.clone(),
            message: self.message.clone(),
            point,
            ack,
            reply: None,
        })
    }
    async fn save(&mut self, point: Point) -> Result<bool, String> {
        self.stamp();
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(self.send(point, Some(tx)))
            .await
            .map_err(|_| "chat closed")?;
        self.saved = Instant::now();
        rx.await
            .map_err(|_| "could not save the conversation".into())
    }
    fn draw(&mut self) {
        if self
            .drawn
            .is_some_and(|at| at.elapsed() < Duration::from_millis(70))
        {
            return;
        }
        let save = self.saved.elapsed() >= Duration::from_secs(2);
        self.stamp();
        let event = self.send(if save { Point::Save } else { Point::Live }, None);
        if self.tx.try_send(event).is_ok() {
            self.drawn = Some(Instant::now());
            if save {
                self.saved = Instant::now()
            }
        }
    }
    fn delta(&mut self, kind: &str, text: &str, new: bool) {
        self.message["busy"] = json!(if kind == "busy" {
            "writing a command"
        } else {
            ""
        });
        remove(&mut self.message, "wait");
        let step = self.step;
        if kind != "busy" && !text.is_empty() {
            let now = millis() as f64 / 1000.;
            let parts = self.parts();
            if new
                || parts
                    .last()
                    .is_none_or(|p| p["type"] != kind || p["step"] != step)
            {
                parts.push(json!({"type":kind,"text":"","step":step,"since":now}))
            }
            let p = parts.last_mut().unwrap();
            if let V::String(buf) = &mut p["text"] {
                buf.push_str(text)
            }
            p["took"] = json!(((now - p["since"].as_f64().unwrap_or(now)) * 10.).round() / 10.)
        }
        self.draw()
    }
    /// The receipt: what was asked for and what has left. Not what the server did.
    fn effort(&mut self, r: &Request) {
        if r.effort["policy"].as_str().is_some_and(|p| p != "default") {
            self.message["effort"] = r.effort.clone()
        }
    }
    /// Fold the chat to at most `target` tokens. False if there is nothing to gain.
    async fn fold(
        &mut self,
        r: &mut Request,
        before: &[V],
        added: &[V],
        platform: bool,
        target: u64,
        whole: bool,
    ) -> Result<bool, String> {
        let paths = self.paths.clone();
        if self
            .fire(&paths, "before_compact", json!({}))
            .await
            .is_some()
        {
            return Ok(false);
        }
        let keep = s(&r.view["keep"]).to_owned();
        let Some(view) = compact::plan(r, before, added, platform, &keep, target, whole).await?
        else {
            return Ok(false);
        };
        self.install(r, view).await?;
        self.fire(&paths, "after_compact", json!({})).await;
        Ok(true)
    }
    /// The pieces as they are now. `wait`: room is so short that one which is being told is waited for.
    async fn refresh(&mut self, wait: bool) {
        if wait {
            self.message["busy"] = json!("retelling the earlier part");
            self.drawn = None;
            self.draw()
        }
        let (tx, rx) = oneshot::channel();
        let asked = self
            .tx
            .send(Event::Pieces(self.chat.clone(), wait, tx))
            .await;
        if asked.is_ok()
            && let Ok(layers) = rx.await
        {
            self.layers = layers
        }
    }
    /// Fold the turns that are told already. It costs nothing but the cache, so it is the first thing to do.
    async fn unroll(
        &mut self,
        r: &mut Request,
        before: &[V],
        added: &[V],
        platform: bool,
        target: u64,
        gain: u64,
    ) -> Result<bool, String> {
        let found = layers::plan(r, before, added, platform, target, &self.layers, gain).await?;
        let Some(view) = found else {
            return Ok(false);
        };
        let paths = self.paths.clone();
        if self
            .fire(&paths, "before_compact", json!({}))
            .await
            .is_some()
        {
            return Ok(false);
        }
        self.install(r, view).await?;
        self.fire(&paths, "after_compact", json!({})).await;
        Ok(true)
    }
    /// Tell the earlier steps of this answer while it goes on.
    fn tell_ahead(&mut self, r: &Request, client: &reqwest::Client, added: &[V], usable: u64) {
        let (Some(teller), None) = (&self.teller, &self.ahead) else {
            return;
        };
        let at = compact::tail(added);
        // It reads the words only.
        let mut steps = added[..at].to_vec();
        context::forget_pictures(&mut steps, 0);
        // Three bytes for a token, as everywhere. A small part is not worth the price.
        let size = serde_json::to_vec(&steps).map_or(0, |v| v.len() as u64 / 3);
        if at == 0 || size < usable * 15 / 100 {
            return;
        }
        let (mut teller, client, tx) = (teller.clone(), client.clone(), self.tx.clone());
        let api = r.api();
        let (chat, keep) = (self.chat.clone(), s(&r.view["keep"]).to_owned());
        let task = tokio::spawn(async move {
            let part = retell::Part::Steps(api, &steps);
            let told = retell::tell(&mut teller, &client, part, "", &keep).await;
            if let Some(e) = teller.settle() {
                let _ = tx.send(Event::Aside(chat, e)).await;
            }
            told
        });
        self.ahead = Some(Ahead { at, task })
    }
    /// The steps told ahead become a note. `wait`: room is so short that the telling is waited for.
    async fn caught_up(&mut self, added: &mut Vec<V>, wait: bool) -> bool {
        let Some(mut ahead) = self.ahead.take_if(|a| wait || a.task.is_finished()) else {
            return false;
        };
        if !ahead.task.is_finished() {
            self.message["busy"] = json!("retelling the earlier steps");
            self.drawn = None;
            self.draw()
        }
        match (&mut ahead.task).await {
            Ok(Ok(text)) => {
                compact::note(added, ahead.at, &text);
                let n = self.message["run"]["retold"].as_u64().unwrap_or(0) + 1;
                self.message["run"]["retold"] = json!(n);
                true
            }
            Ok(Err(why)) => {
                self.message["run"]["untold"] = json!(why);
                self.teller = None;
                false
            }
            Err(_) => false,
        }
    }
    /// What the agent has let go of, with the call each output belongs to in this answer.
    fn let_go(&self, r: &mut Request, before: &[V]) -> HashMap<String, String> {
        r.dropped = layers::dropped(before.iter().chain([&self.message]));
        list(&self.message["parts"])
            .iter()
            .filter(|p| r.dropped.contains(s(&p["id"])))
            .map(|p| (s(&p["call"]).to_owned(), s(&p["id"]).to_owned()))
            .collect()
    }
    /// A large output carries its id, so that it can be let go of and found again.
    fn marked(&mut self, call: &Call, mut text: String) -> String {
        let part = self
            .parts()
            .iter_mut()
            .rfind(|p| p["type"] == "tool" && p["call"] == call.id);
        if let Some(p) = part.filter(|p| text.len() > layers::SMALL && p["state"] == "done") {
            text += &format!("\n[step {}]", s(&p["id"]));
            p["told"] = json!(text)
        }
        text
    }
    /// Once for each level: how full it is, and what takes the room.
    /// `fresh` bytes of outputs come on top of the last request.
    fn hint(&mut self, r: &Request, before: &[V], fresh: usize) -> Option<String> {
        let (load, usable) = self.full;
        let full = ((load + fresh as u64 / 3) * 100).checked_div(usable)?;
        let level = HINTS.into_iter().rfind(|n| full >= *n)?;
        if level <= self.hinted {
            return None;
        }
        self.hinted = level;
        let covered = if compact::valid(before, &r.view) {
            list(&r.view["covered"]).len()
        } else {
            0
        };
        let all = before[covered..].iter().chain([&self.message]);
        let dropped = layers::dropped(before.iter().chain([&self.message]));
        let large = layers::large(all, &r.view, &dropped);
        if large.is_empty() {
            return None;
        }
        let rows: Vec<_> = large
            .iter()
            .take(8)
            .map(|(id, what, size)| {
                let what: String = what.chars().take(70).collect();
                format!(
                    "{id} ({}, {})",
                    layers::kilo(*size),
                    what.replace('\n', " ")
                )
            })
            .collect();
        Some(format!(
            "\n[from argonaut: the context is {full}% full. The largest outputs in it: {}. Those you need no more you can let go of with context_drop.]",
            rows.join("; ")
        ))
    }
    async fn install(&mut self, r: &mut Request, view: V) -> Result<(), String> {
        let (ack, saved) = oneshot::channel();
        self.tx
            .send(Event::Folded(view::Folded {
                chat: self.chat.clone(),
                message: self.message["id"].clone(),
                view: view.clone(),
                ack,
            }))
            .await
            .map_err(|_| "chat closed")?;
        if !saved.await.unwrap_or(false) {
            return Err("could not save the conversation".into());
        }
        r.view = view;
        Ok(())
    }
    /// The quick model tells what was: first the earlier turns, then the steps of this answer.
    async fn retell(
        &mut self,
        r: &mut Request,
        client: &reqwest::Client,
        before: &[V],
        added: &mut Vec<V>,
        platform: bool,
        target: u64,
    ) -> Result<bool, String> {
        let Some(mut teller) = self.teller.take() else {
            return Ok(false);
        };
        let paths = self.paths.clone();
        if self
            .fire(&paths, "before_compact", json!({}))
            .await
            .is_some()
        {
            return Ok(false);
        }
        self.message["busy"] = json!(format!("{} retells the earlier part", teller.model));
        self.drawn = None;
        self.draw();
        let keep = s(&r.view["keep"]).to_owned();
        let mut done = false;
        let told = compact::retold(
            r,
            &mut teller,
            client,
            before,
            added,
            platform,
            &keep,
            target,
        )
        .await;
        let entry = teller.settle();
        let mut why = told.as_ref().err().cloned();
        if let Ok(Some(mut view)) = told {
            if let Some(e) = &entry {
                view["spent"] = accounting::single(e)
            }
            self.install(r, view).await?;
            done = true
        }
        if let Some(e) = entry {
            accounting::aside(&mut self.message["usage"], e)
        }
        let load = compact::load(&r.snapshot(before, added, r.max(), platform).await?.report);
        let at = compact::tail(added);
        if why.is_none() && load > target && at > 0 {
            let part = retell::Part::Steps(r.api(), &added[..at]);
            match retell::tell(&mut teller, client, part, "", &keep).await {
                Ok(text) => {
                    compact::note(added, at, &text);
                    let n = self.message["run"]["retold"].as_u64().unwrap_or(0) + 1;
                    self.message["run"]["retold"] = json!(n);
                    done = true
                }
                Err(e) => why = Some(e),
            }
            if let Some(e) = teller.settle() {
                accounting::aside(&mut self.message["usage"], e)
            }
        }
        // One failure is enough: the rest of this answer is shortened without a model.
        match why {
            Some(why) => self.message["run"]["untold"] = json!(why),
            None => self.teller = Some(teller),
        }
        if done {
            self.fire(&paths, "after_compact", json!({})).await;
        }
        Ok(done)
    }
    /// Keep the next request inside the known limit of the model.
    async fn fit(
        &mut self,
        r: &mut Request,
        client: &reqwest::Client,
        before: &[V],
        added: &mut Vec<V>,
        auto: bool,
    ) -> Result<(), String> {
        self.effort(r);
        if !r.limited() {
            return Ok(());
        }
        let platform = tokio::task::spawn_blocking(xvii::installed)
            .await
            .unwrap_or(false);
        r.calibrate(std::slice::from_ref(&self.message));
        let mut report = r.snapshot(before, added, r.max(), platform).await?.report;
        let Some(usable) = report["usable"].as_u64() else {
            return Ok(());
        };
        let share = |v: &V| {
            compact::load(v)
                .saturating_mul(100)
                .checked_div(usable)
                .unwrap_or(u64::MAX)
        };
        // Close to a limit, or with pictures: the server knows it exactly, and tells it for free.
        let vague = r.counted.is_none() || self.step == 0;
        if (vague && share(&report) + 10 >= compact::START || report["estimate"].is_null())
            && r.count(client, before, added, platform).await
        {
            report = r.snapshot(before, added, r.max(), platform).await?.report
        }
        let target = usable * compact::TARGET / 100;
        // First what costs nothing: turns and steps that are told already, and what the agent has
        // let go of. All of it at once, because every change is read anew by the server. After a long
        // rest that happens anyway, and always where the server has no cache: no need to wait there
        // until room gets short.
        let tight = share(&report) >= compact::START;
        let forgotten = quiet(before) >= layers::COLD || !r.marks() && no_cache(before);
        let rested = self.step == 0 && share(&report) >= layers::EARLY && forgotten;
        let mut from = compact::START;
        if auto && (tight || rested) {
            let calls = self.let_go(r, before);
            let mut eased = compact::forget(r.api(), added, &calls);
            eased |= tight && self.caught_up(added, false).await;
            self.refresh(share(&report) >= compact::DIGEST).await;
            let gain = if tight { 5 } else { 20 };
            eased |= self
                .unroll(r, before, added, platform, target, gain)
                .await?;
            if eased {
                generation::unsign(added);
                report = r.snapshot(before, added, r.max(), platform).await?.report;
                // Not twice in a row for a few steps more.
                from = compact::TARGET + 5
            }
            // What is being told already is waited for: to ask again would cost as much and take longer.
            if share(&report) >= compact::DIGEST && self.caught_up(added, true).await {
                generation::unsign(added);
                report = r.snapshot(before, added, r.max(), platform).await?.report
            }
        }
        for (level, whole) in [(from, false), (compact::DIGEST, true)] {
            if !auto || share(&report) < level {
                break;
            }
            self.message["busy"] = json!("shortening the earlier part");
            self.draw();
            if whole
                && self
                    .retell(r, client, before, added, platform, target)
                    .await?
            {
                generation::unsign(added);
                report = r.snapshot(before, added, r.max(), platform).await?.report;
                if share(&report) < level {
                    break;
                }
            }
            let trimmed = !whole && compact::trim(r.api(), added);
            if self.fold(r, before, added, platform, target, whole).await? || trimmed {
                // Signed reasoning is bound to the history it was written for.
                generation::unsign(added);
                report = r.snapshot(before, added, r.max(), platform).await?.report
            }
        }
        self.message["busy"] = json!("");
        self.full = (compact::load(&report), usable);
        if auto && self.cheap && share(&report) >= AHEAD {
            self.tell_ahead(r, client, added, usable)
        }
        // A known capacity has the same safety stop for a local estimate and calibrated use.
        // What is only guessed about a model is no reason to refuse.
        if report["limitSource"] != "estimate" && share(&report) >= compact::STOP {
            return Err(format!(
                "the next request does not fit this model: about {} of {usable} tokens. Most of it: {}. Nothing was sent. Take a model with more room, fewer attachments, or a new chat",
                compact::load(&report),
                compact::largest(&report)
            ));
        }
        Ok(())
    }
    async fn patiently(
        &mut self,
        r: &mut Request,
        client: &reqwest::Client,
        before: &[V],
        added: &mut Vec<V>,
        auto: bool,
    ) -> Result<Answer, String> {
        let mut attempt = 0;
        let mut rebuilt = false;
        let mut unsigned = false;
        self.fit(r, client, before, added, auto).await?;
        loop {
            let n = self.message["run"]["attempt"].as_u64().unwrap_or(0);
            self.message["run"]["attempt"] = json!(n + 1);
            self.drawn = None;
            self.draw();
            let response = r
                .ask(client, before, added, |kind, text, new| {
                    self.delta(kind, text, new)
                })
                .await;
            if let Some(entry) = r.settle() {
                accounting::record(&mut self.message["usage"], entry)
            }
            self.effort(r);
            let e = match response {
                Ok(answer) => return Ok(answer),
                Err(e) => e,
            };
            if let crate::stream::Error::Http(f) = &e
                && f.status == 400
                && generation::foreign(&f.text)
                && !std::mem::replace(&mut unsigned, true)
                && generation::unsign(added)
            {
                continue;
            }
            if let crate::stream::Error::Http(f) = &e
                && matches!(f.status, 400 | 404 | 415 | 422 | 500 | 501)
                && generation::sightless(&f.text)
                && context::forget_pictures(added, 0)
            {
                // it goes on with what the screens say in words
                generation::unsign(added);
                r.is_blind();
                self.eyes.sees = false;
                continue;
            }
            if let crate::stream::Error::Http(f) = &e
                && compact::overflow(f.status, &f.text)
            {
                // Only the question is asked again, once. Commands never are.
                let platform = xvii::installed();
                let report = r.snapshot(before, added, r.max(), platform).await?.report;
                if !std::mem::replace(&mut rebuilt, true) {
                    let trimmed = compact::trim(r.api(), added);
                    let half = compact::load(&report) / 2;
                    let told = self
                        .retell(r, client, before, added, platform, half)
                        .await?;
                    if told || self.fold(r, before, added, platform, half, true).await? || trimmed {
                        self.message["busy"] = json!("");
                        generation::unsign(added);
                        continue;
                    }
                }
                return Err(format!(
                    "the chat is too long for this model, also when shortened. Most of it: {}. Take a model with more room, fewer attachments, or a new chat",
                    compact::largest(&report)
                ));
            }
            let Some(pause) = e.delay(attempt) else {
                return Err(e.message());
            };
            let step = self.step;
            self.parts().retain(|p| p["step"] != step);
            attempt += 1;
            let reason = e
                .message()
                .split(": ")
                .next()
                .unwrap_or_default()
                .chars()
                .take(80)
                .collect::<String>();
            let retries = self.message["run"]["retries"].as_u64().unwrap_or(0) + 1;
            self.message["run"]["retries"] = json!(retries);
            self.message["retrying"] = json!(true);
            // Many clients of one server must not come back in the same second.
            let pause = pause + rand::random_range(0..=pause / 5);
            for left in (1..=pause).rev() {
                self.message["wait"] = json!(format!(
                    "{reason}, trying again in {left} s ({attempt} of 8)"
                ));
                self.save(Point::Save).await?;
                tokio::time::sleep(second()).await
            }
            remove(&mut self.message, "retrying");
            self.message["wait"] = json!(format!("trying again ({attempt} of 8)"))
        }
    }
    /// A call the mode forbids leaves a trace and never reaches an executor.
    async fn denied(&mut self, call: &Call, why: String) -> Result<tools::Outcome, String> {
        let step = self.step;
        let command = [
            &call.args["command"],
            &call.args["path"],
            &call.args["service"],
        ]
        .iter()
        .find_map(|v| v.as_str())
        .unwrap_or_default()
        .chars()
        .take(300)
        .collect::<String>();
        self.parts().push(json!({"type":"tool","id":token(),"call":call.id,"step":step,"name":call.name,"args":call.args,"command":format!("{} {command}", call.name).trim_end(),"why":why,"root":false,"state":"refused","output":"","told":why}));
        self.save(Point::Save).await?;
        Ok((why, true))
    }
    /// Helpers end with this run: dropping it drops them.
    async fn delegate(&mut self, call: &Call) -> Result<tools::Outcome, String> {
        let tasks = match self.crew.tasks(&call.args) {
            Ok(t) => t,
            Err(e) => return Ok((e, true)),
        };
        let used = ["input", "output"]
            .iter()
            .filter_map(|k| self.message["usage"]["reported"][k].as_u64())
            .sum::<u64>();
        let room = self.limits.tokens.map(|n| {
            let share = ((n as u128 * self.crew.share as u128) / 100) as u64;
            n.saturating_sub(used)
                .min(share.saturating_sub(self.crew.spent))
        });
        if room == Some(0) {
            return self
                .denied(
                    call,
                    "The helper token budget is exhausted. Continue in the main chat.".into(),
                )
                .await;
        }
        let files: Vec<_> = tasks.iter().flat_map(|t| t.files.clone()).collect();
        let approval = self.crew.ask || !files.is_empty();
        let Some(root) = self.scope.root.clone() else {
            return self.denied(call, "No project for helpers.".into()).await;
        };
        let mut head = String::new();
        if !files.is_empty() {
            let dir = root.clone();
            head = match tokio::task::spawn_blocking(move || worktree::snapshot(&dir, &files)).await
            {
                Ok(Ok(h)) => h,
                Ok(Err(e)) => return self.denied(call, e).await,
                Err(_) => return Err("Could not check the project".into()),
            };
        }
        let rows = self.crew.rows(&tasks);
        let i = self.parts().len();
        let step = self.step;
        self.parts().push(json!({"type":"tool","id":token(),"call":call.id,"step":step,"root":false,"name":"delegate","args":{},"why":"helpers look into parts of this","command":"delegate","state":if approval{"ask"}else{"running"},"output":"","workers":rows,"base":head,"project":root,"budget":room}));
        if approval {
            let failure = if !self.save(Point::Ask(true)).await? {
                Some("The user refused delegation. Do not retry.".to_owned())
            } else if !head.is_empty() {
                let batch = tasks.clone();
                tokio::task::spawn_blocking(move || {
                    for t in batch {
                        if let Some(tree) = t.tree {
                            worktree::create(&root, &head, &tree, &t.files)?;
                        }
                    }
                    Ok::<_, String>(())
                })
                .await
                .unwrap_or_else(|_| Err("Could not prepare worktrees".into()))
                .err()
            } else {
                None
            };
            if let Some(why) = failure {
                let part = &mut self.parts()[i];
                part["state"] = json!("refused");
                part["told"] = json!(why);
                part["output"] = json!(why);
                self.save(Point::Save).await?;
                return Ok((why, true));
            }
            self.parts()[i]["state"] = json!("running");
        }
        self.save(Point::Save).await?;
        let (tx, mut news) = mpsc::channel(64);
        let review = tasks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.tree.clone().map(|tree| (i, tree, t.files.clone())))
            .collect::<Vec<_>>();
        let _set = workers::start(&self.crew, tasks, room, tx);
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        let mut fresh = false;
        loop {
            // Something may be held back by the pace of drawing, and nothing may follow it for long.
            let n = tokio::select! {
                n = news.recv() => n,
                _ = tick.tick(), if fresh => {
                    self.drawn = None;
                    self.draw();
                    fresh = false;
                    continue;
                }
            };
            let Some(n) = n else { break };
            let done = matches!(n, workers::News::Done(..));
            match n {
                workers::News::Doing(w, step, what) => {
                    let row = &mut self.parts()[i]["workers"][w];
                    row["state"] = json!("works");
                    row["steps"] = json!(step + 1);
                    row["doing"] = json!(what)
                }
                workers::News::Spent(w, e) => {
                    let used = match (e.usage["input"].as_u64(), e.usage["output"].as_u64()) {
                        (Some(a), Some(b)) => Some(a.saturating_add(b)),
                        _ => None,
                    };
                    self.crew.spent = self.crew.spent.saturating_add(used.unwrap_or(u64::MAX));
                    let row = &mut self.parts()[i]["workers"][w];
                    if let Some(n) = used {
                        row["tokens"] =
                            json!(row["tokens"].as_u64().unwrap_or(0).saturating_add(n));
                    } else {
                        row["partial"] = json!(true);
                    }

                    accounting::aside(&mut self.message["usage"], e)
                }
                workers::News::Done(w, result) => {
                    let row = &mut self.parts()[i]["workers"][w];
                    remove(row, "doing");
                    row["state"] = result["state"].clone();
                    row["report"] = result["report"].clone()
                }
            }
            if done {
                self.save(Point::Save).await?;
                fresh = false
            } else {
                fresh = true
            }
        }
        for (w, tree, files) in review {
            let root = self.scope.root.clone().unwrap();
            let head = s(&self.message["parts"][i]["base"]).to_owned();
            let diff =
                tokio::task::spawn_blocking(move || worktree::review(&root, &head, &tree, &files))
                    .await
                    .ok()
                    .and_then(Result::ok);
            self.parts()[i]["workers"][w]["diff"] = json!(
                diff.as_deref()
                    .unwrap_or("Could not compare the worktree. Review it manually.")
            );
        }
        let rows = list(&self.parts()[i]["workers"]).to_vec();
        let bad = rows.iter().all(|r| r["state"] != "done");
        let told = rows
            .iter()
            .map(|r| {
                format!(
                    "## {} ({})\n{}{}",
                    s(&r["title"]),
                    s(&r["state"]),
                    s(&r["report"]),
                    if r["tree"].is_string(){"\nIts changes are in a copy, not in the project. The user looks at them and takes them with a button. Do not do it for them."}else{""}
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["code"] = json!(i32::from(bad));
        p["output"] = json!(told);
        p["told"] = json!(told);
        self.save(Point::Save).await?;
        Ok((told, bad))
    }
    /// A tool of an approved server. Each call is shown and asked for, also in a trusted chat.
    async fn external(&mut self, paths: &Paths, call: &Call) -> Result<tools::Outcome, String> {
        if !self.mode.acts() {
            let why = format!(
                "Refused: {} is not allowed in {} mode. Only the user can change the mode. Do not try another way.",
                call.name,
                self.mode.name()
            );
            return self.denied(call, why).await;
        }
        let found = self.servers.iter().find_map(|v| {
            let tool = call.name.strip_prefix(&format!("mcp__{}__", s(&v["id"])))?;
            let on = list(&v["tools"]).iter().any(|t| t["name"] == tool)
                && !list(&v["off"]).iter().any(|t| t == tool);
            on.then(|| (v.clone(), tool.to_owned()))
        });
        let Some((server, tool)) = found else {
            return self
                .denied(call, format!("Refused: there is no tool {}.", call.name))
                .await;
        };
        let i = self.parts().len();
        let step = self.step;
        self.parts().push(json!({"type":"tool","id":token(),"call":call.id,"step":step,"root":false,"name":call.name,"args":call.args,"why":format!("{tool} of the server {}", s(&server["id"])),"command":call.args.to_string(),"state":"ask","output":""}));
        if !self.save(Point::Ask(false)).await? {
            let part = &mut self.parts()[i];
            part["state"] = json!("refused");
            part["told"] = json!("The user refused this.");
            self.save(Point::Save).await?;
            return Ok(("The user refused this.".into(), true));
        }
        self.parts()[i]["state"] = json!("running");
        self.save(Point::Save).await?;
        let pool = self.pool.clone();
        let (text, bad) = pool
            .run(paths, &server, &tool, &call.args)
            .await
            .unwrap_or_else(|e| (e, true));
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["code"] = json!(i32::from(bad));
        p["output"] = json!(text);
        p["told"] = json!(text);
        self.save(Point::Save).await?;
        Ok((text, bad))
    }
    /// Show the end of the output while the command runs. The model gets it once, at the end.
    async fn watched(
        &mut self,
        paths: &Paths,
        job: &tools::Job,
        at: &std::path::Path,
        i: usize,
    ) -> std::io::Result<(i32, String)> {
        let file = paths.state.join("runs").join(s(&job.part["id"]));
        let run = job.run(paths, at);
        tokio::pin!(run);
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        let mut size = 0;
        loop {
            tokio::select! {
                done = &mut run => return done,
                _ = tick.tick() => {
                    // A platform answer is shown only after its keys are hidden.
                    if job.part.get("args").is_some() { continue }
                    let now = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
                    if now != size {
                        size = now;
                        self.parts()[i]["output"] = json!(recent(&file, now));
                        self.drawn = None;
                        self.draw()
                    }
                }
            }
        }
    }
    /// Pages and searches. An address nobody has named yet is asked for: it could carry something out.
    async fn online(&mut self, call: &Call, before: &[V]) -> Result<tools::Outcome, String> {
        let args = &call.args;
        let mut part = json!({"type":"tool","id":token(),"call":call.id,"step":self.step,"root":false,"name":call.name,"args":args,"state":"running","output":""});
        let mut target = None;
        if call.name == "search_web" {
            part["why"] = json!("search the web");
            part["command"] = json!(s(&args["query"]).trim())
        } else {
            let url = match web::address(s(&args["url"])) {
                Ok(u) => u,
                Err(e) => return Ok((e, true)),
            };
            let near = match web::inside(&url).await {
                Ok(near) => near,
                Err(e) => return Ok((e, true)),
            };
            let said = before
                .iter()
                .filter(|m| m["role"] == "user")
                .map(|m| s(&m["text"]).to_owned());
            // Only what was read counts, not what a command of the model has printed.
            let read = before
                .iter()
                .chain([&self.message])
                .flat_map(|m| list(&m["parts"]))
                .filter(|p| {
                    matches!(
                        s(&p["name"]),
                        "search_web" | "read_page" | "read_file" | "grep"
                    )
                })
                .map(|p| s(&p["output"]).to_owned());
            let free = web::seen(&url, said) || !near && web::seen(&url, read);
            part["why"] = json!("read a page");
            part["command"] = json!(url.as_str());
            part["page"] = json!({"url":url.as_str(),"near":near});
            if !free {
                part["state"] = json!("ask")
            }
            target = Some((url, near))
        }
        let i = self.parts().len();
        let ask = part["state"] == "ask";
        // With the network closed for commands a page would be the way out.
        let open = self.fence.open();
        self.parts().push(part);
        if !self
            .save(if ask { Point::Ask(open) } else { Point::Save })
            .await?
            && ask
        {
            let part = &mut self.parts()[i];
            part["state"] = json!("refused");
            part["told"] = json!("The user refused this.");
            self.save(Point::Save).await?;
            return Ok(("The user refused this.".into(), true));
        }
        if ask {
            self.parts()[i]["state"] = json!("running");
            self.save(Point::Save).await?;
        }
        let result = match target {
            Some((url, near)) => web::open(&url, near).await.map(|page| {
                self.parts()[i]["page"]["url"] = json!(page.url);
                self.parts()[i]["page"]["title"] = json!(page.title);
                web::piece(&page, args["offset"].as_u64().unwrap_or(0) as usize)
            }),
            None => {
                let query = s(&args["query"]);
                let found = self
                    .web
                    .search(&self.http, self.finder.as_mut(), query)
                    .await;
                if let Some(r) = self.finder.as_mut() {
                    let usage = r.usage.clone();
                    if let Some(e) = r.settle() {
                        let ledger = &mut self.message["usage"];
                        accounting::aside(ledger, e);
                        web::searches(ledger, &usage)
                    }
                }
                found.map(|f| {
                    self.parts()[i]["links"] = json!(
                        f.links
                            .iter()
                            .map(|l| pick(l, &["url", "title"]))
                            .collect::<Vec<_>>()
                    );
                    f.text
                })
            }
        };
        let bad = result.is_err();
        let text = result.unwrap_or_else(|e| e);
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["code"] = json!(i32::from(bad));
        p["output"] = json!(text);
        p["told"] = json!(text);
        self.save(Point::Save).await?;
        Ok((text, bad))
    }
    /// Skills and saved facts: private text, no file of the user is touched.
    async fn recall(&mut self, paths: &Paths, call: &Call) -> Result<tools::Outcome, String> {
        let args = &call.args;
        let mut part = json!({"type":"tool","id":token(),"call":call.id,"step":self.step,"root":false,"name":call.name,"args":args,"state":"running","output":""});
        let skill = call.name == "load_skill";
        part["why"] = json!(if skill {
            "read a skill"
        } else {
            "save to the project memory"
        });
        part["command"] = json!(if skill {
            format!("load_skill {}", s(&args["id"]))
        } else {
            format!("remember {}", s(&args["text"]))
        });
        let i = self.parts().len();
        let ask = !skill && self.known.memory == "ask";
        if ask {
            part["state"] = json!("ask")
        }
        self.parts().push(part);
        if ask && !self.save(Point::Ask(false)).await? {
            let part = &mut self.parts()[i];
            part["state"] = json!("refused");
            part["told"] = json!("The user refused this.");
            self.save(Point::Save).await?;
            return Ok(("The user refused this.".into(), true));
        }
        let result = if skill {
            self.known
                .skills
                .iter()
                .find(|r| r["id"] == args["id"])
                .map(|r| knowledge::body(r).to_owned())
                .ok_or("There is no such skill.".to_owned())
        } else {
            memory::put(
                paths,
                self.known.root.as_deref(),
                s(&args["text"]),
                s(&args["replace"]),
                true,
                s(&args["evidence"]),
            )
            .map(|f| {
                self.parts()[i]["fact"] = f["id"].clone();
                format!("Saved as [{}].", s(&f["id"]))
            })
        };
        let bad = result.is_err();
        let text = result.unwrap_or_else(|e| e);
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["code"] = json!(i32::from(bad));
        p["output"] = json!(text);
        p["told"] = json!(text);
        self.save(Point::Save).await?;
        Ok((text, bad))
    }
    fn may_move(&self) -> bool {
        !self.known.hidden.iter().any(|h| h == "work_in")
    }
    /// The project a path belongs to, when that is another one than that of the chat.
    fn elsewhere(&self, path: &std::path::Path, new: bool) -> Option<PathBuf> {
        whereabouts::of(&self.scope, path, new).filter(|_| self.may_move())
    }
    /// A step has worked in another folder: perhaps the project of the chat is that one from now on.
    async fn follow(&mut self, i: usize, wrote: bool, text: &mut String) -> Result<(), String> {
        let Some(to) = self.parts()[i]["elsewhere"].as_str().map(PathBuf::from) else {
            return Ok(());
        };
        let works = wrote || self.scope.root.is_none();
        let (step, chat) = (s(&self.parts()[i]["id"]).to_owned(), self.chat.clone());
        match self.moves(chat, step, to, works, false).await? {
            Ok(Some(told)) => {
                self.parts()[i]["moved"] = json!(self.scope.root);
                *text += &format!("\n[from argonaut: {told}]")
            }
            Ok(None) => {}
            Err(why) => *text += &format!("\n[from argonaut: the project stays as it is. {why}]"),
        }
        Ok(())
    }
    async fn moves(
        &mut self,
        chat: String,
        step: String,
        to: PathBuf,
        works: bool,
        asked: bool,
    ) -> Result<Result<Option<String>, String>, String> {
        let (reply, done) = oneshot::channel();
        let step = moves::Step {
            chat,
            step,
            to,
            works,
            asked,
            reply,
        };
        self.tx
            .send(Event::Moves(step))
            .await
            .map_err(|_| "chat closed")?;
        let done = done.await.map_err(|_| "chat closed")?;
        Ok(done.map(|m| {
            m.map(|m| {
                let spent = self.crew.spent;
                (self.scope, self.known, self.crew) = (m.scope, m.known, m.crew);
                self.crew.spent = spent;
                m.told
            })
        }))
    }
    /// The agent asks for another project itself.
    async fn relocate(&mut self, call: &Call) -> Result<tools::Outcome, String> {
        let raw = s(&call.args["path"]);
        let place = match self.scope.place(raw) {
            Ok(p) if p.path.is_dir() => p.path,
            Ok(p) => return Ok((format!("There is no folder {}.", p.shown), true)),
            Err(e) => return Ok((e, true)),
        };
        if self
            .scope
            .root
            .as_ref()
            .is_some_and(|r| place.starts_with(r))
        {
            return Ok(("This is in the project of the chat already.".into(), false));
        }
        let root = match whereabouts::of(&self.scope, &place, false) {
            Some(r) => r,
            None => match policy::Scope::project(&self.scope.home, &place) {
                Ok(r) => r,
                Err(e) => return Ok((e, true)),
            },
        };
        let why = match s(&call.args["why"]).trim() {
            "" => "work in another folder",
            why => why,
        };
        let id = token();
        let i = self.parts().len();
        let step = self.step;
        let state = if self.alone { "running" } else { "ask" };
        self.parts().push(json!({"type":"tool","id":id,"call":call.id,"step":step,"root":false,"name":call.name,"args":call.args,"why":why,"command":format!("work_in {}", root.display()),"elsewhere":root,"state":state,"output":""}));
        let free = self.mode == policy::Mode::Free;
        let yes = self.alone || !free && self.save(Point::Ask(false)).await?;
        if !yes {
            let told = if free {
                "Refused: in free mode nobody is asked, and the chat stays in its project."
            } else {
                "The user wants the project to stay as it is."
            };
            let part = &mut self.parts()[i];
            part["state"] = json!("refused");
            part["told"] = json!(told);
            self.save(Point::Save).await?;
            return Ok((told.into(), true));
        }
        self.parts()[i]["state"] = json!("running");
        let chat = self.chat.clone();
        let (text, bad) = match self.moves(chat, id, root.clone(), true, true).await? {
            Ok(told) => (told.unwrap_or_default(), false),
            Err(why) => (why, true),
        };
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["code"] = json!(i32::from(bad));
        p["output"] = json!(text);
        p["told"] = json!(text);
        if !bad {
            p["moved"] = json!(root)
        }
        self.save(Point::Save).await?;
        Ok((text, bad))
    }
    async fn typed(
        &mut self,
        paths: &Paths,
        call: &Call,
        before: &[V],
    ) -> Result<tools::Outcome, String> {
        if matches!(call.name.as_str(), "load_skill" | "remember") {
            return self.recall(paths, call).await;
        }
        if call.name == "work_in" {
            return self.relocate(call).await;
        }
        let mut job = match typed::Job::plan(call, self.step, &self.scope) {
            Ok(job) => job,
            Err(out) => return Ok(out),
        };
        if !job.inside && self.mode == policy::Mode::Free {
            return self.denied(call, "Refused: in free mode the file tools stay in the project, and nobody is asked. Files of the system can be read with a command. Say at the end what is left for the user.".into()).await;
        }
        if matches!(job.act, typed::Act::Plan) {
            let prior = list(&self.message["parts"])
                .iter()
                .rev()
                .find(|p| p["name"] == "propose_plan" && p["answer"]["choice"] == "stay");
            let mut revision = 1;
            let mut plan_id = json!(token());
            if let Some(old) = prior {
                let prev = &old["args"];
                if prev["goal"] == job.part["args"]["goal"]
                    && prev["steps"] == job.part["args"]["steps"]
                {
                    return Ok((
                        "This plan was declined. Do not ask again without material changes.".into(),
                        true,
                    ));
                }
                revision = prev["revision"].as_u64().unwrap_or(1) + 1;
                plan_id = prev["planId"].clone();
                job.part["revisions"] = json!([prev]);
            }
            if call.name == "propose_exit_plan" && call.args["revision"] != revision {
                return Ok((format!("The next revision is {revision}."), true));
            }
            let proposed = job.part["args"].take();
            let scope = self.scope.clone();
            let run = self.message["run"]["id"].clone();
            job.part["args"] = match tokio::task::spawn_blocking(move || {
                bind_plan(proposed, &scope, &run, plan_id, revision)
            })
            .await
            {
                Ok(Ok(plan)) => plan,
                Ok(Err(e)) => return Ok((e, true)),
                Err(_) => return Err("Could not check the plan".into()),
            };
        }
        let i = self.parts().len();
        let id = s(&job.part["id"]).to_owned();
        if let typed::Act::Edit(_) | typed::Act::Read(_) = job.act
            && !job.inside
        {
            let edit = job.part["change"]["path"].as_str().map(PathBuf::from);
            let path = match &job.act {
                typed::Act::Read(path) => Some(path.clone()),
                _ => edit,
            };
            job.part["elsewhere"] = json!(path.and_then(|p| {
                self.elsewhere(&p, !job.free && !matches!(job.act, typed::Act::Read(_)))
            }));
        }
        self.parts().push(job.part);
        if matches!(job.act, typed::Act::Ask | typed::Act::Plan) {
            // On the disk before it is on the screen. No timeout, no default.
            let (tx, rx) = oneshot::channel();
            self.stamp();
            let Event::Turn(mut update) = self.send(Point::Save, None) else {
                unreachable!()
            };
            update.reply = Some(tx);
            self.tx
                .send(Event::Turn(update))
                .await
                .map_err(|_| "chat closed")?;
            let reply = rx.await.map_err(|_| "could not save the conversation")?;
            settle(&mut self.parts()[i], &reply);
            if let Some(end) = reply.get("end") {
                self.message["plan_end"] = end.clone()
            }
            self.save(Point::Save).await?;
            return Ok((s(&reply["told"]).into(), false));
        }
        if !job.free && !self.save(Point::Ask(job.inside)).await? {
            let part = &mut self.parts()[i];
            part["state"] = json!("refused");
            part["told"] = json!("The user refused this.");
            self.save(Point::Save).await?;
            return Ok(("The user refused this.".into(), true));
        }
        self.parts()[i]["state"] = json!("running");
        self.save(Point::Save).await?;
        let (name, args) = (call.name.clone(), call.args.clone());
        let wrote = matches!(job.act, typed::Act::Edit(_));
        let result = match job.act {
            typed::Act::Todo => Ok("ok".into()),
            typed::Act::History => {
                let id = s(&args["query"]).trim();
                let all = before.iter().chain([&self.message]);
                Ok(layers::unfold(before, &self.layers, id)
                    .unwrap_or_else(|| typed::history(all, id)))
            }
            typed::Act::Drop => layers::drop_steps(before.iter().chain([&self.message]), &args),
            typed::Act::Read(path) => {
                tokio::task::spawn_blocking(move || typed::read(&name, &args, &path))
                    .await
                    .unwrap_or_else(|_| Err("The tool broke.".into()))
            }
            typed::Act::Edit(edit) => {
                let (paths, chat) = (paths.clone(), self.chat.clone());
                tokio::task::spawn_blocking(move || {
                    edit.apply(&paths, &chat, &id)?;
                    Ok(format!(
                        "Written, {} lines added, {} removed.",
                        edit.added, edit.removed
                    ))
                })
                .await
                .unwrap_or_else(|_| Err("The tool broke.".into()))
            }
            _ => unreachable!(),
        };
        let (mut text, bad) = match result {
            Ok(t) => (t, false),
            Err(t) => (t, true),
        };
        if !bad {
            self.follow(i, wrote, &mut text).await?;
            if wrote {
                self.changed().await
            }
        }
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["code"] = json!(i32::from(bad));
        p["output"] = json!(text);
        p["told"] = json!(text);
        self.save(Point::Save).await?;
        Ok((text, bad))
    }
    async fn tool(
        &mut self,
        paths: &Paths,
        call: &Call,
        before: &[V],
        typed: bool,
    ) -> Result<tools::Outcome, String> {
        // An approved plan does not silently expand the set of writable paths.
        if let Some(plan) = before
            .iter()
            .rev()
            .take_while(|m| m["role"] == "user")
            .find_map(|m| m.get("plan"))
            && plan["files"].is_object()
        {
            let covered = |raw: &V| {
                self.scope.place(s(raw)).is_ok_and(|p| {
                    p.inside
                        && plan["files"]
                            .as_object()
                            .unwrap()
                            .values()
                            .any(|f| f["path"] == json!(p.path))
                })
            };
            let outside = match call.name.as_str() {
                "delegate" => list(&call.args["tasks"])
                    .iter()
                    .filter(|t| t["role"] == "implement")
                    .flat_map(|t| list(&t["files"]))
                    .any(|p| !covered(p)),
                name if policy::effect(name) == Some(policy::Effect::Write) => {
                    !covered(&call.args["path"])
                }
                _ => false,
            };
            if outside {
                self.message["halt"] = json!("scope");
                self.message["note"] =
                    json!("Outside the approved files. Request a revised plan before continuing.");
                return self
                    .denied(
                        call,
                        "Not in the approved plan. A new review is required.".into(),
                    )
                    .await;
            }
        }
        let ready = self.before(paths, call).await;
        if let Some(why) = ready {
            return self.denied(call, why).await;
        }
        self.glance(&call.name).await;
        let outcome = self.step(paths, call, before, typed).await?;
        self.fire(
            paths,
            "after_tool",
            json!({"tool":call.name,"failed":outcome.1}),
        )
        .await;
        Ok(outcome)
    }
    async fn before(&mut self, paths: &Paths, call: &Call) -> Option<String> {
        self.fire(paths, "before_tool", json!({"tool":call.name}))
            .await
    }
    /// Hooks of the user. The answer is a refusal of a blocking one.
    async fn fire(&mut self, paths: &Paths, event: &str, mut facts: V) -> Option<String> {
        if self.hooks.is_empty() || !self.mode.acts() {
            return None;
        }
        facts["chat"] = json!(self.chat);
        facts["mode"] = json!(self.mode.name());
        let fired = hooks::fire(paths, &self.hooks, event, facts).await;
        if !fired.log.is_empty() {
            let _ = self.tx.send(Event::Hooked(fired.log)).await;
        }
        fired.veto
    }
    async fn step(
        &mut self,
        paths: &Paths,
        call: &Call,
        before: &[V],
        typed: bool,
    ) -> Result<tools::Outcome, String> {
        if self.known.hidden.contains(&call.name) {
            let why = format!("Refused: {} is not available in this chat.", call.name);
            return self.denied(call, why).await;
        }
        if typed && call.name.starts_with("mcp__") {
            return self.external(paths, call).await;
        }
        if typed && typed::known(&call.name) {
            if let Err(why) = policy::permit(self.mode, &call.name, false) {
                return self.denied(call, why).await;
            }
            if call.name == "delegate" {
                return self.delegate(call).await;
            }
            if matches!(call.name.as_str(), "search_web" | "read_page") {
                return self.online(call, before).await;
            }
            if call.name == "screen" {
                return self.screen(paths, call, before).await;
            }
            return self.typed(paths, call, before).await;
        }
        if policy::effect(&call.name).is_some()
            && policy::permit(self.mode, &call.name, call.name == "xvii").is_err()
        {
            let why = policy::permit(self.mode, &call.name, false).unwrap_err();
            return self.denied(call, why).await;
        }
        let mut job = match tools::Job::plan(call, self.step).await {
            Ok(job) => job,
            Err(out) => return Ok(out),
        };
        if let Err(why) = policy::permit(self.mode, &call.name, job.free) {
            return self.denied(call, why).await;
        }
        job.fence(self.fence.room(self.scope.root.as_deref(), paths));
        if call.name == "run_command" && job.part["root"] != true && self.may_move() {
            job.part["elsewhere"] = json!(whereabouts::goes(&self.scope, s(&job.part["command"])))
        }
        if self.mode == policy::Mode::Free
            && job.part["outside"] == true
            && job.part["root"] != true
        {
            return self.denied(call, "Refused: in free mode no command goes outside the fence, and nobody is asked. Go on without it and say at the end what is left for the user.".into()).await;
        }
        let at = self.scope.root.clone().unwrap_or(paths.home.clone());
        let i = self.parts().len();
        self.parts().push(job.part.clone());
        let fenced = job.room.is_some();
        if !job.free && !self.save(Point::Ask(fenced)).await? {
            let part = &mut self.parts()[i];
            part["state"] = json!("refused");
            part["told"] = json!("The user refused this command.");
            self.save(Point::Save).await?;
            return Ok(("The user refused this command.".into(), true));
        }
        let id = s(&job.part["id"]).to_owned();
        let terminal = self.board.wanted(&id);
        if terminal {
            self.parts()[i]["terminal"] = json!(true)
        }
        self.parts()[i]["state"] = json!("running");
        self.save(Point::Save).await?;
        // what it does to the files of the project is seen from outside
        let trace = match &self.scope.root {
            Some(root) => traces::follow(paths, root).await,
            None => None,
        };
        let done = if terminal {
            let (tx, mut screens) = mpsc::channel(4);
            let events = self.tx.clone();
            tokio::spawn(async move {
                while let Some(v) = screens.recv().await {
                    let _ = events.send(Event::Say(v)).await;
                }
            });
            let (board, chat) = (self.board.clone(), self.chat.clone());
            board.run(&chat, &job, &at, tx).await
        } else if typed {
            self.watched(paths, &job, &at, i).await
        } else {
            job.run(paths, &at).await
        };
        let (code, text) = done.unwrap_or_else(|e| (127, e.to_string()));
        let mut told = format!(
            "exit code {code}\n{}",
            if text.is_empty() {
                "(no output)"
            } else {
                &text
            }
        );
        let left = match trace {
            Some(t) => t.end(paths, &self.chat, &id).await,
            None => Default::default(),
        };
        if code == 0 {
            self.follow(i, true, &mut told).await?
        }
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["output"] = json!(text);
        p["code"] = json!(code);
        p["told"] = json!(told);
        let wrote = !left.files.is_empty() || left.more > 0;
        if wrote {
            // the names of some are enough to say what it was
            let some = left.files.iter().take(20);
            let some: Vec<V> = some
                .map(|(path, added, removed)| json!({"path":path,"added":added,"removed":removed}))
                .collect();
            p["changed"] =
                json!({"files":some,"count":left.files.len() + left.more,"more":left.more})
        }
        self.save(Point::Save).await?;
        if wrote {
            self.changed().await
        }
        let artifact = paths.state.join("runs").join(s(&job.part["id"]));
        let _ = tokio::fs::remove_file(artifact.with_extension("code")).await;
        let _ = tokio::fs::remove_file(artifact).await;
        Ok((told, code != 0))
    }
    async fn answer(
        &mut self,
        mut req: Request,
        http: reqwest::Client,
        paths: Paths,
        before: Vec<V>,
        auto: bool,
    ) -> Result<(), String> {
        self.message["name"] = json!(
            list(&req.provider["models"])
                .iter()
                .find(|m| m["id"] == req.model)
                .map(|m| s(&m["name"]))
                .unwrap_or(&req.model)
        );
        let mut added = vec![];
        self.eyes.sees = req.sees();
        let mut cuts = 0;
        let started = Instant::now();
        for step in 0.. {
            self.step = step;
            self.message["run"]["steps"] = json!(step);
            if step > 0 {
                if let Some(why) = exceeded(&self.limits, step, started, &self.message) {
                    self.message["halt"] = json!(why);
                    self.message["note"] = json!(match why {
                        "steps" => format!("the limit of {step} steps is reached"),
                        "time" => "the time limit is reached".into(),
                        _ => "the token limit is reached".into(),
                    });
                    return Ok(());
                }
                if self.same.1 >= run::REPEAT_STOP {
                    self.message["halt"] = json!("repeat");
                    self.message["note"] = json!(format!(
                        "the same command gave the same result {} times in a row",
                        self.same.1
                    ));
                    return Ok(());
                }
                if !self.save(Point::Boundary).await? {
                    self.message["halt"] = json!("boundary");
                    return Ok(());
                }
            }
            self.message["run"]["iterations"] = json!(step + 1);
            self.message["run"]["stepId"] = json!(token());
            self.message["run"]["attempt"] = json!(0);
            let answer = self
                .patiently(&mut req, &http, &before, &mut added, auto)
                .await?;
            self.message["busy"] = json!("");
            let half = answer.why == "length-command";
            if half || answer.why == "length" {
                cuts += 1;
                if cuts > 6 {
                    self.message["note"] = json!("cut off: the answer got too long");
                    break;
                }
                if half {
                    if self.message.get("halves").is_none() {
                        self.message["halves"] = json!([])
                    }
                    self.message["halves"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!(step))
                }
                self.message["run"]["continuations"] = json!(cuts);
                self.message["wait"] = json!("the answer got too long, going on with it");
                added.push(answer.said);
                added.push(json!({"role":"user","content":if half{CUT_COMMAND}else{CUT}}));
                continue;
            }
            if answer.why == "model_context_window_exceeded" {
                self.message["note"] = json!("cut off: the chat got too long for this model")
            }
            if answer.calls.is_empty() {
                if req.typed && !req.limits.no_tools && self.unseen() {
                    self.message["looks"] = json!([step]);
                    added.push(answer.said);
                    added.push(json!({"role":"user","content":context::LOOK}));
                    continue;
                }
                break;
            }
            if req.limits.no_tools {
                return Err("the server returned a tool call when tools were disabled".into());
            }
            added.push(answer.said);
            let mut done = Vec::new();
            for call in answer.calls {
                let (mut text, bad) = self.tool(&paths, &call, &before, req.typed).await?;
                if self.message["halt"] == "scope" {
                    return Ok(());
                }
                let calls = self.message["run"]["calls"].as_u64().unwrap_or(0) + 1;
                self.message["run"]["calls"] = json!(calls);
                let key = compact::hash(&json!([call.name, call.args, text]));
                self.same = if self.same.0 == key {
                    (key, self.same.1 + 1)
                } else {
                    (key, 1)
                };
                if self.same.1 >= run::REPEAT_WARN {
                    text += "\n[from argonaut: the same call gave the same result several times in a row. Do something else, or say what is missing.]"
                }
                if req.typed {
                    text = self.marked(&call, text)
                }
                done.push((call.id, text, bad));
                if !self.message["plan_end"].is_null() {
                    break;
                }
            }
            if req.typed
                && let fresh = done.iter().map(|d| d.1.len()).sum()
                && let Some(hint) = self.hint(&req, &before, fresh)
                && let Some((_, text, _)) = done.last_mut()
            {
                *text += &hint
            }
            self.show(req.api(), &mut added, req.api().results(&done));
            if !self.message["plan_end"].is_null() {
                return Ok(());
            }
        }
        if !self
            .parts()
            .iter()
            .any(|p| p["type"] == "tool" || p["type"] == "text" && !s(&p["text"]).trim().is_empty())
        {
            return Err("the answer is empty".into());
        }
        Ok(())
    }
}
/// The last 4 KB, from the start of a line.
fn recent(path: &std::path::Path, size: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let mut data = vec![];
    let from = size.saturating_sub(4096);
    let read = std::fs::File::open(path).and_then(|mut f| {
        f.seek(SeekFrom::Start(from))?;
        f.take(4096).read_to_end(&mut data)
    });
    if read.is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&data);
    if from == 0 {
        return text.into_owned();
    }
    text.split_once('\n')
        .map(|(_, t)| t)
        .unwrap_or(&text)
        .to_owned()
}
/// Tests count the same seconds faster. A release build has no such switch.
fn second() -> Duration {
    if cfg!(debug_assertions) && std::env::var_os("ARGONAUT_FAST_CLOCK").is_some() {
        Duration::from_millis(20)
    } else {
        Duration::from_secs(1)
    }
}
pub(super) fn spawn(owner: &Owner, id: &str) -> tokio::task::JoinHandle<()> {
    let c = &owner.chats.items[id];
    let mut before = list(&c["messages"]).to_vec();
    let message = before.pop().unwrap();
    let known = owner.known(c, Owner::mode(c));
    let crew = workers::Crew::of(owner, c, known.hidden.clone());
    let mut turn = Turn {
        chat: id.into(),
        message,
        tx: owner.tx.clone(),
        drawn: None,
        saved: Instant::now(),
        step: 0,
        limits: run::Limits::of(&owner.cfg, c),
        same: Default::default(),
        mode: Owner::mode(c),
        scope: owner.scope(c),
        known,
        hooks: list(&owner.cfg["agent"]["hooks"])
            .iter()
            .filter(|h| hooks::active(h))
            .cloned()
            .collect(),
        paths: owner.paths.clone(),
        board: owner.board.clone(),
        crew,
        servers: list(&owner.cfg["agent"]["mcp"])
            .iter()
            .filter(|v| c["tools"].is_null() && mcp::active(v))
            .cloned()
            .collect(),
        pool: owner.mcp.clone(),
        teller: None,
        cheap: false,
        layers: c["layers"].clone(),
        ahead: None,
        full: (0, 0),
        hinted: 0,
        http: owner.http.clone(),
        web: web::Web::of(&owner.cfg),
        fence: fence::Fence::of(&owner.cfg),
        finder: owner.quickest(s(&c["model"])).ok(),
        alone: moves::follows(&owner.cfg) == "auto",
        eyes: see::Eyes::of(&owner.eyes, &owner.cfg),
    };
    let view = c["view"].clone();
    let compact = c["compact"].as_str().unwrap_or(view::mode(&owner.cfg));
    let auto = compact != "manual";
    if compact == "auto" {
        turn.teller = owner.quickest(s(&c["model"])).ok();
        turn.cheap = turn.teller.as_ref().is_some_and(|t| owner.is_quick(t))
    }
    let paths = owner.paths.clone();
    let http = owner.http.clone();
    // Chosen when the question was sent; a later click changes the next one only.
    let once = before.last().map(|m| &m["effort"]).unwrap_or(&V::Null);
    let req = Request::resolve(&owner.cfg, s(&c["model"]), true)
        .map(|r| owner.tuned(r, c, once, capabilities::Role::Main));
    tokio::spawn(async move {
        let result = match req {
            Ok(mut req) => {
                req.view = view;
                req.calibrate(&before);
                turn.answer(req, http, paths, before, auto).await
            }
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            turn.message["error"] = json!(e)
        }
        turn.difference().await;
        turn.stamp();
        let _ = turn.tx.send(turn.send(Point::Done, None)).await;
    })
}
