//! Draws the window with a prepared chat into pictures: `pictures DIR [NAME…]`.
#[cfg(target_os = "linux")]
mod scenes;

fn main() {
    #[cfg(target_os = "linux")]
    linux::main()
}

#[cfg(target_os = "linux")]
mod linux {
    use argonaut::{host::Host, page::Page};
    use argonaut_ui::{look::Files, shots::Shots};
    use gpui::{Entity, prelude::*};
    use serde_json::Value;

    use crate::scenes;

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
        if wants("talk") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(1200).save("talk");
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
