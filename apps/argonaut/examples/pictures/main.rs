//! Draws the window with a prepared chat into pictures: `pictures DIR [NAME…]`.
#[cfg(target_os = "linux")]
mod scenes;

fn main() {
    #[cfg(target_os = "linux")]
    linux::main()
}

#[cfg(target_os = "linux")]
mod linux {
    use argonaut::{host::Host, page::Page, renew, voice::Stage};
    use argonaut_ui::{look::Files, shots::Shots};
    use gpui::{Entity, prelude::*};
    use serde_json::Value;

    use crate::scenes;

    const PAGES: [&str; 7] = [
        "models",
        "agent",
        "chats",
        "memory",
        "automation",
        "appearance",
        "window",
    ];
    struct Set {
        s: Shots,
        host: Entity<Host>,
        page: Entity<Page>,
        dir: String,
    }
    impl Set {
        fn new(dir: &str, wide: f32, high: f32) -> Self {
            let state = std::path::PathBuf::from(std::env::var("LOOK").unwrap_or_default());
            let mut s = Shots::new(Files {
                own: state.join("own.json"),
                palette: state.join("look.json"),
                shell: state.join("shell.json"),
            });
            let host = s.cx.update(Host::alone);
            let mut page = None;
            s.open(wide, high, |window, cx| {
                let p = cx.new(|cx| Page::new(host.clone(), window, cx));
                page = Some(p.clone());
                p
            });
            Set {
                s,
                host,
                page: page.expect("built"),
                dir: dir.into(),
            }
        }
        fn feed(&mut self, lines: impl IntoIterator<Item = Value>) -> &mut Self {
            for l in lines {
                self.s
                    .cx
                    .update(|cx| self.host.update(cx, |h, cx| h.feed(&l.to_string(), cx)))
            }
            self
        }
        fn wait(&mut self, ms: u64) -> &mut Self {
            self.s.wait(ms);
            self
        }
        fn command(&mut self, name: &'static str) -> &mut Self {
            let (page, w) = (self.page.clone(), self.s.window());
            self.s
                .cx
                .update_window(w, |_, w, cx| {
                    page.update(cx, |p, cx| p.command(name, "", w, cx))
                })
                .expect("no window");
            self
        }
        fn beside(&mut self, chat: &'static str) -> &mut Self {
            let (page, w) = (self.page.clone(), self.s.window());
            self.s
                .cx
                .update_window(w, |_, w, cx| page.update(cx, |p, cx| p.more(chat, w, cx)))
                .expect("no window");
            self
        }
        fn settings(&mut self, name: &'static str) -> &mut Self {
            let (page, w) = (self.page.clone(), self.s.window());
            self.s
                .cx
                .update_window(w, |_, w, cx| {
                    page.update(cx, |p, cx| p.settings(name, w, cx))
                })
                .expect("no window");
            self
        }
        fn speaks(&mut self, stage: Stage, wave: &[f32]) -> &mut Self {
            let (page, wave) = (self.page.clone(), wave.to_vec());
            self.s.cx.update(|cx| {
                let who = self.host.read(cx).desk.front;
                let ear = page.read(cx).ear.clone();
                ear.update(cx, |e, cx| e.pretend(who, stage, wave, cx))
            });
            self
        }
        fn renews(&mut self, stage: renew::Stage, fresh: bool) -> &mut Self {
            self.s.cx.update(|cx| {
                let renew = self.host.read(cx).renew.clone();
                renew.update(cx, |r, cx| r.pretend(stage, fresh, cx))
            });
            self
        }
        fn save(&mut self, name: &str) -> &mut Self {
            self.s.save(format!("{}/{name}.png", self.dir));
            self
        }
    }

    pub fn main() {
        let mut args = std::env::args().skip(1);
        let dir = args.next().unwrap_or("/tmp".into());
        let want: Vec<String> = args.collect();
        let wants = |n: &str| want.is_empty() || want.iter().any(|w| w == n);
        if wants("start") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).wait(1200).save("start");
            s.s.keys("h e l l o");
            s.wait(500).save("start-written");
        }
        if wants("renew") {
            use renew::Stage::*;
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900).renews(Ready("0.2.0".into()), false);
            s.wait(140).save("renew-comes").wait(700).save("renew");
            s.renews(Quiet, true).wait(500).save("renew-new");
            s.renews(Comes("0.2.0".into(), 0.4), false);
            s.wait(300).settings("window").wait(900).save("renew-set");
            s.renews(Ready("0.2.0".into()), false).wait(300);
            s.save("renew-set-ready");
        }
        if wants("talk") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(1200).save("talk");
        }
        if wants("beside") {
            let mut s = Set::new(&dir, 1480., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900).beside("b").feed(scenes::runs());
            s.wait(150).save("beside-comes").wait(1400).save("beside");
        }
        if wants("asks") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed(scenes::asks());
            s.wait(1200).save("asks");
        }
        if wants("writes") {
            let mut s = Set::new(&dir, 900., 760.);
            s.feed(scenes::begin())
                .feed(scenes::writes("Планировщик держит"));
            s.wait(700).save("writes-1");
            s.feed(scenes::writes(
                "Планировщик держит список дел и просыпается к ближайшему. Каждое дело знает, когда оно было в последний раз.",
            ));
            s.wait(120).save("writes-2");
        }
        if wants("question") {
            let mut s = Set::new(&dir, 1000., 860.);
            s.feed(scenes::begin()).wait(400).feed([scenes::question()]);
            s.wait(160).save("question-comes").wait(1200);
            s.s.keys("down space");
            s.wait(110).save("question-picked").wait(600);
            s.s.keys("enter");
            s.wait(120)
                .save("question-turns")
                .wait(900)
                .save("question-2");
            s.s.keys("1 2 enter");
            s.wait(700);
            s.s.keys("enter");
            s.wait(900).save("question-review");
        }
        if wants("plan") {
            let mut s = Set::new(&dir, 1000., 900.);
            s.feed(scenes::begin())
                .feed([scenes::plan()])
                .wait(1500)
                .save("plan");
        }
        if wants("run") {
            let mut s = Set::new(&dir, 1000., 760.);
            s.feed(scenes::begin())
                .feed(scenes::runs())
                .wait(1500)
                .save("run");
        }
        if wants("panes") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            for name in ["mode", "effort", "context", "model"] {
                s.command(name);
                for seq in 1..12 {
                    s.feed(scenes::weighed(seq));
                }
                s.wait(1500).save(&format!("pane-{name}"));
            }
        }
        if wants("voice") {
            let mut s = Set::new(&dir, 1000., 760.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            let mut wave = vec![];
            for i in 0..70 {
                let n = i as f32;
                wave.push(((n * 0.7).sin() * (n * 0.23).cos()).abs() * 0.9);
                s.speaks(Stage::Listens, &wave).wait(60);
                if i == 2 {
                    s.save("voice-comes");
                }
            }
            s.save("voice-listens");
            s.speaks(Stage::Writes, &wave)
                .wait(700)
                .save("voice-writes");
        }
        if wants("settings") {
            let mut s = Set::new(&dir, 1280., 1100.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            for name in PAGES {
                s.settings(name).wait(60).feed(scenes::set());
                s.feed(scenes::known());
                if name == "agent" {
                    s.wait(110).save("set-turns");
                }
                s.wait(1500).save(&format!("set-{name}"));
            }
            s.settings("chats").feed([scenes::linked()]);
            s.wait(1300).save("set-linked");
            s.s.keys("escape");
            s.wait(90).save("set-goes").wait(900).save("set-gone");
        }
        if wants("settings-open") {
            let mut s = Set::new(&dir, 1280., 1100.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.settings("models").wait(1300);
            s.s.click(684., 152.);
            s.wait(120)
                .save("form-comes")
                .wait(1300)
                .save("form-server");
            s.s.click(720., 259.);
            s.wait(900);
            s.settings("automation").feed(scenes::set()).wait(1300);
            s.s.click(400., 152.);
            s.s.click(1000., 207.);
            s.wait(1300).save("form-look");
            s.s.click(400., 152.);
            s.wait(900).s.click(722., 262.);
            s.wait(900).s.click(400., 507.);
            s.wait(1300).save("form-job");
            s.settings("agent").feed(scenes::set()).wait(1300);
            s.s.click(1228., 829.);
            s.wait(900).s.click(1217., 937.);
            s.wait(1300).save("form-crew");
            s.settings("chats").feed(scenes::set()).wait(1300);
            s.s.click(1085., 152.);
            s.feed([serde_json::json!({"linking": {"busy": true, "error": "the server says no: this invite was used"}})]);
            s.wait(1300).save("form-link");
        }
        if wants("settings-small") {
            let mut s = Set::new(&dir, 640., 760.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.settings("agent").feed(scenes::set());
            s.wait(1500).save("small-agent");
            s.s.keys("s a n d b o x");
            s.wait(900).save("small-found");
            s.s.keys("enter");
            s.wait(500).save("small-aimed");
        }
        if wants("open") {
            let mut s = Set::new(&dir, 1280., 1000.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.command("limits").wait(60).feed(scenes::known());
            s.wait(1500).s.click(1075., 690.);
            s.wait(130).save("open-way").wait(900).save("open-ways");
            s.command("diff").feed(scenes::known()).wait(1500);
            s.s.click(1233., 247.);
            s.feed(scenes::known()).wait(900);
            s.s.click(1100., 380.);
            s.s.click(1000., 247.);
            s.wait(600).save("open-diff");
            s.command("skills").wait(1200);
            s.s.click(1000., 270.);
            s.wait(900).save("open-skill");
            s.command("memory").wait(1200);
            s.s.click(1100., 310.);
            s.wait(900).save("open-fact");
        }
        if wants("side") {
            let mut s = Set::new(&dir, 1280., 1000.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            for name in [
                "limits",
                "diff",
                "timeline",
                "instructions",
                "skills",
                "memory",
                "verify",
                "doctor",
                "handoff",
                "export",
                "help",
            ] {
                s.command(name).wait(60).feed(scenes::known());
                if name == "diff" {
                    s.wait(120).save("side-turns");
                }
                s.wait(1500).save(&format!("side-{name}"));
            }
        }
    }
}
