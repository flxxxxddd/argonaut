//! Draws the window with a prepared chat into pictures: `pictures DIR [NAME…]`.
#[cfg(unix)]
mod scenes;

fn main() {
    #[cfg(unix)]
    unix::main()
}

#[cfg(unix)]
mod unix {
    use argonaut::{host::Host, page::Page, renew, small::Small, voice::Stage};
    use argonaut_ui::{
        look::{self, Files, Look},
        motion::Ease,
        shots::Shots,
    };
    use gpui::{Entity, Rgba, linear_color_stop, linear_gradient, prelude::*, rgb};
    use serde_json::Value;

    use crate::scenes;

    const PAGES: [&str; 9] = [
        "models",
        "agent",
        "chats",
        "memory",
        "commands",
        "automation",
        "appearance",
        "window",
        "shortcuts",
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
        fn dark(&mut self) -> &mut Self {
            Self::darken(&mut self.s);
            self
        }
        fn darken(s: &mut Shots) {
            let palette = serde_json::json!({"mode": "dark", "colors": {
                "bg": "#14141b", "bgAlt": "#1d1d27", "fg": "#e6e4f0", "accent": "#a99cf5",
                "accentFg": "#16131f", "outline": "#33323f", "muted": "#9794a8",
            }});
            s.cx.update(|cx| {
                let was = cx.global::<Look>();
                let choice = look::Choice {
                    mode: Some("dark".into()),
                    ..Default::default()
                };
                let mut new = Look::from(choice, &palette, &Value::Null, true);
                (new.ui, new.mono) = (was.ui.clone(), was.mono.clone());
                cx.set_global(new)
            })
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
        /// What a click on a button of the screens does.
        fn spot(&mut self, id: &'static str) -> &mut Self {
            let (page, w) = (self.page.clone(), self.s.window());
            self.s
                .cx
                .update_window(w, |_, w, cx| {
                    let s = page.read(cx).stage.clone().expect("no screens");
                    s.update(cx, |s, cx| s.pretend(id, w, cx))
                })
                .expect("no window");
            self
        }
        /// What is behind the three dots of the chat in front.
        fn more(&mut self) -> &mut Self {
            let (page, w) = (self.page.clone(), self.s.window());
            let front = self.s.cx.update(|cx| self.host.read(cx).desk.front);
            self.s
                .cx
                .update_window(w, |_, w, cx| {
                    page.update(cx, |p, cx| p.more_of(front, w, cx))
                })
                .expect("no window");
            self
        }
        fn types(&mut self, text: &str) -> &mut Self {
            for c in text.chars() {
                self.s.text(c)
            }
            self
        }
        /// The folder that the front chat works in.
        fn project(&mut self) -> String {
            let host = self.host.clone();
            self.s
                .cx
                .update(|cx| host.read(cx).desk.front().project.to_string())
        }
        /// What the window calls the terminal that was opened as this one.
        fn shell(&mut self, i: usize) -> String {
            let host = self.host.clone();
            self.s
                .cx
                .update(|cx| host.read(cx).desk.shells[i].id.to_string())
        }
        /// The list of the chats comes or goes.
        fn list(&mut self) -> &mut Self {
            let (page, w) = (self.page.clone(), self.s.window());
            self.s
                .cx
                .update_window(w, |_, w, cx| page.update(cx, |p, cx| p.toggle_list(w, cx)))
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
        /// Nobody speaks any more.
        fn quiet(&mut self) -> &mut Self {
            let page = self.page.clone();
            self.s.cx.update(|cx| {
                let ear = page.read(cx).ear.clone();
                ear.update(cx, |e, cx| e.cancel(cx))
            });
            self
        }
        fn reads(&mut self, at: usize, part: f32, paused: bool) -> &mut Self {
            let page = self.page.clone();
            self.s.cx.update(|cx| {
                let c = page.read(cx).front_column(cx).expect("a chat");
                c.update(cx, |c, cx| c.pretend_read(at, part, paused, cx))
            });
            self
        }
        fn talks(&mut self, said: &str) -> &mut Self {
            let (page, w) = (self.page.clone(), self.s.window());
            self.s
                .cx
                .update_window(w, |_, w, cx| {
                    let c = page.read(cx).front_column(cx).expect("a chat");
                    c.update(cx, |c, cx| c.pretend_call(said, w, cx))
                })
                .expect("no window");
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

    /// The small window, and what may lie behind it.
    struct Over(Entity<Small>, bool);
    impl Render for Over {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let (one, two) = if self.1 {
                (0x2b2440, 0x0f1a2c)
            } else {
                (0xf3d9c6, 0x9fb9dd)
            };
            let (one, two) = (rgb(one), rgb(two));
            let sky = linear_gradient(155., linear_color_stop(one, 0.), linear_color_stop(two, 1.));
            gpui::div().size_full().bg(sky).child(self.0.clone())
        }
    }
    struct Quick {
        s: Shots,
        host: Entity<Host>,
        dir: String,
        dark: bool,
    }
    impl Quick {
        fn new(dir: &str, wide: f32, high: f32, dark: bool, over: bool) -> Self {
            let mut set = Set::new(dir, 400., 300.);
            set.feed(scenes::begin());
            let (mut s, host) = (set.s, set.host);
            let id = s
                .cx
                .update(|cx| host.update(cx, |h, cx| h.with_desk(cx, |d| d.small_opens(false))));
            s.open(wide, high, |window, cx| {
                let small = cx.new(|cx| Small::new(host.clone(), id, over, window, cx));
                cx.new(|_| Over(small, dark))
            });
            if dark {
                Set::darken(&mut s)
            }
            Self {
                s,
                host,
                dir: dir.into(),
                dark,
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
        fn types(&mut self, text: &str) -> &mut Self {
            for c in text.chars() {
                self.s.text(c)
            }
            self
        }
        fn save(&mut self, name: &str) -> &mut Self {
            let dark = if self.dark { "-dark" } else { "" };
            self.s.save(format!("{}/{name}{dark}.png", self.dir));
            self
        }
    }

    /// Pictures one after the other, 30 a second, into a file that moves. A second file says for each of them where the
    /// camera looks, where the pointer is and what colour the light has; `scripts/film.py` puts all of it together.
    struct Film {
        set: Set,
        out: std::process::Child,
        track: std::fs::File,
        /// how many there are
        n: u64,
        began: u64,
        /// the middle of what is seen and how wide it is; the same for the pointer: where, and how much of it is there
        eye: Flight<3>,
        hand: Flight<3>,
        press: bool,
        paint: (usize, usize, u64, u64),
        /// the terminals go on by themselves
        tick: Option<usize>,
    }
    #[derive(Clone, Copy)]
    struct Flight<const N: usize> {
        from: [f32; N],
        to: [f32; N],
        at: u64,
        long: u64,
        ease: Ease,
    }
    impl<const N: usize> Flight<N> {
        fn at(to: [f32; N]) -> Self {
            Flight {
                from: to,
                to,
                at: 0,
                long: 0,
                ease: Ease::Linear,
            }
        }
        fn now(&self, n: u64) -> [f32; N] {
            if n >= self.at + self.long {
                return self.to;
            }
            let k = self.ease.at((n - self.at) as f32 / self.long as f32);
            std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * k)
        }
        fn go(&mut self, n: u64, to: [f32; N], ms: u64, ease: Ease) {
            *self = Flight {
                from: self.now(n),
                to,
                at: n,
                long: ms * 3 / 100,
                ease,
            }
        }
    }
    /// bg, bgAlt, fg, accent, accentFg, outline, muted
    const PAINTS: [[&str; 7]; 3] = [
        [
            "#131219", "#211f2c", "#e9e6f5", "#b3aaf9", "#1c1638", "#6d6791", "#a5a0bd",
        ],
        [
            "#0e1516", "#1a2728", "#e0f2ef", "#62e0cd", "#04302a", "#4b7d78", "#94b3af",
        ],
        [
            "#1a1112", "#2c1f21", "#f8e8e6", "#ff9a86", "#3d120a", "#92645d", "#c6a5a1",
        ],
    ];
    impl Film {
        fn new(set: Set, name: &str) -> Self {
            let out = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
                .args(["-s", "2560x1600", "-r", "30", "-i", "-"])
                .args(["-c:v", "libx264rgb", "-qp", "0", "-preset", "ultrafast"])
                .arg(format!("{}/{name}.mkv", set.dir))
                .stdin(std::process::Stdio::piped())
                .spawn()
                .expect("ffmpeg");
            let track = format!("{}/{name}.txt", set.dir);
            Film {
                set,
                out,
                track: std::fs::File::create(track).expect("no track"),
                n: 0,
                began: argonaut::time::now(),
                eye: Flight::at([640., 400., 1400.]),
                hand: Flight::at([640., 900., 0.]),
                press: false,
                paint: (0, 0, 0, 0),
                tick: None,
            }
        }
        /// The moment of the film in milliseconds since 1970.
        fn now(&self) -> u64 {
            self.began + self.n * 100 / 3
        }
        /// The camera goes there: the middle of the picture, and how much of the window is as wide as it.
        fn look(&mut self, x: f32, y: f32, wide: f32, ms: u64, ease: Ease) -> &mut Self {
            self.eye.go(self.n, [x, y, wide], ms, ease);
            self
        }
        fn point(&mut self, x: f32, y: f32, seen: f32, ms: u64) -> &mut Self {
            self.hand.go(self.n, [x, y, seen], ms, Ease::InOut);
            self
        }
        fn click(&mut self, (x, y): (f32, f32)) -> &mut Self {
            self.set.s.press(x, y);
            self.press = true;
            self.roll(100).set.s.release(x, y);
            self.press = false;
            self
        }
        fn dye(&mut self, to: usize, ms: u64) -> &mut Self {
            self.paint = (self.paint.1, to, self.n, ms * 3 / 100);
            self
        }
        fn colours(&mut self) -> String {
            let (from, to, at, long) = self.paint;
            let k = match long {
                0 => 1.,
                _ => Ease::InOut.at((self.n - at) as f32 / long as f32),
            };
            let of = |i: usize| {
                let [a, b] = [from, to].map(|p| look::hex(PAINTS[p][i]).expect("a colour"));
                let c = Rgba::from(look::mix(a, b, k));
                let byte = |v: f32| (v * 255.).round() as u8;
                format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
            };
            let names = [
                "bg", "bgAlt", "fg", "accent", "accentFg", "outline", "muted",
            ];
            let all: serde_json::Map<_, _> = names
                .iter()
                .enumerate()
                .map(|(i, n)| (n.to_string(), of(i).into()))
                .collect();
            let accent = of(3);
            let palette = serde_json::json!({"mode": "dark", "colors": all});
            self.set.s.cx.update(|cx| {
                let was = cx.global::<Look>();
                let choice = look::Choice {
                    mode: Some("dark".into()),
                    ..Default::default()
                };
                let mut new = Look::from(choice, &palette, &Value::Null, true);
                (new.ui, new.mono) = (was.ui.clone(), was.mono.clone());
                cx.set_global(new)
            });
            accent
        }
        fn roll(&mut self, ms: u64) -> &mut Self {
            for _ in 0..ms * 3 / 100 {
                argonaut::time::hold(self.now());
                let accent = self.colours();
                if let Some(t) = &mut self.tick {
                    *t += 1;
                    let t = *t;
                    self.set.feed(scenes::busy(t));
                }
                // three of them are a tenth of a second
                self.set.s.wait(33 + (self.n % 3 == 2) as u64);
                let img = self.set.s.picture();
                let to = self.out.stdin.as_mut().expect("open");
                std::io::Write::write_all(to, img.as_raw()).expect("ffmpeg has ended");
                let ([x, y, wide], [hx, hy, seen]) = (self.eye.now(self.n), self.hand.now(self.n));
                let line = format!(
                    "{x} {y} {wide} {hx} {hy} {seen} {} {accent}\n",
                    self.press as u8
                );
                std::io::Write::write_all(&mut self.track, line.as_bytes()).expect("no track");
                self.n += 1
            }
            self
        }
        fn feed(&mut self, line: Value) -> &mut Self {
            self.set.feed([line]);
            self
        }
        fn end(mut self) {
            drop(self.out.stdin.take());
            assert!(self.out.wait().expect("ffmpeg").success());
        }
    }
    /// The film of the README. Its end is its begin: three chats that work, and the camera close to the last of them.
    fn film(dir: &str) {
        /// how long all of it is: the lights on the composer go round in 4.2 seconds, so they end where they began
        const LONG: u64 = 16_800;
        /// what the terminals show in the first picture
        const TICK: usize = 600;
        let close = [1068., 590., 560.];
        let mut s = Set::new(dir, 1280., 800.);
        // in the morning, whenever it is drawn
        let day = 86_400_000;
        let began = argonaut::time::now() / day * day + 7 * day / 24;
        argonaut::time::hold(began);
        s.feed(scenes::begin())
            .feed([scenes::crew(&["a", "b", "c"])]);
        s.feed([scenes::mate("a", began - 9000)]).list();
        for id in ["b", "c"] {
            s.beside(id).feed([scenes::mate(id, began - 9000)]);
        }
        s.feed(scenes::busy(TICK)).wait(1500);
        let mut f = Film::new(s, "film");
        (f.began, f.tick, f.eye) = (began, Some(TICK), Flight::at(close));

        // near, and then all of it
        f.roll(200)
            .look(640., 400., 1400., 1200, Ease::InOut)
            .roll(900);
        f.dye(1, 450)
            .roll(650)
            .dye(2, 450)
            .roll(650)
            .dye(0, 450)
            .roll(500);

        // a question
        f.set.command("close").command("close").command("new");
        f.tick = None;
        f.look(640., 520., 940., 800, Ease::InOut).roll(900);
        for c in scenes::ASKED.chars() {
            f.set.s.text(c);
            f.roll(34);
        }
        f.roll(170).set.s.keys("enter");
        let asked = f.now();
        f.feed(scenes::crew(&["a"]))
            .roll(130)
            .look(640., 540., 800., 700, Ease::InOut);
        for (step, ms) in [(1, 700), (2, 400), (3, 270), (4, 270), (5, 270)] {
            f.feed(scenes::story(step, 0, asked)).roll(ms);
        }
        // what it has changed
        let row = (470., 601.);
        f.point(560., 690., 0., 0)
            .point(row.0, row.1, 1., 430)
            .roll(470);
        f.click(row).roll(1000);
        // it asks, and may
        let run = (338., 587.);
        f.feed(scenes::story(6, 0, asked)).roll(170);
        f.point(run.0, run.1, 1., 430).roll(600);
        f.click(run)
            .point(run.0 + 60., run.1 + 90., 0., 400)
            .roll(70);
        f.feed(scenes::story(7, 0, asked));
        for i in 0..36 {
            f.feed(scenes::tested(i)).roll(34);
        }
        f.feed(scenes::story(8, 0, asked)).roll(270);
        for said in (0..scenes::answer_length()).step_by(11).skip(1) {
            f.feed(scenes::story(8, said, asked)).roll(34);
        }
        f.feed(scenes::story(9, scenes::answer_length(), asked))
            .roll(500);

        // two more beside it, and near again
        let left = LONG * 3 / 100 - f.n;
        let was = f.began + LONG - 9000;
        f.look(640., 400., 1400., 900, Ease::InOut).roll(300);
        f.tick = Some(TICK - left as usize);
        f.set.beside("b");
        f.feed(scenes::crew(&["b"]))
            .feed(scenes::mate("b", was))
            .roll(450);
        f.set.beside("c");
        f.feed(scenes::crew(&["b", "c"]))
            .feed(scenes::mate("c", was))
            .roll(700);
        let [x, y, wide] = close;
        let left = (LONG * 3 / 100 - f.n) * 100 / 3;
        let near = 1300.min(left);
        f.roll(left - near)
            .look(x, y, wide, near, Ease::InOut)
            .roll(near);
        println!("{} pictures", f.n);
        f.end();
    }

    /// What an engine says while a command runs in each of three chats, for a window that is tried by hand: the
    /// begin of it, and then a line every 20 ms.
    fn lines(dir: &str) {
        let chats = ["a", "b", "c"];
        let mut start = scenes::begin();
        start.push(scenes::all_busy(&chats));
        start.extend(chats.iter().flat_map(|c| scenes::shells(c, 1, 10)));
        let goes = (0..3000).map(|i| scenes::screen(chats[i % 3], 0, i));
        for (name, all) in [("start", start), ("goes", goes.collect())] {
            let text: String = all.iter().map(|l| format!("{l}\n")).collect();
            std::fs::write(format!("{dir}/{name}.jsonl"), text).expect("not written")
        }
    }
    /// How long a frame takes to be thought out, for windows that are busy in different ways. What the graphics card
    /// does with it is not in it.
    fn pace(dir: &str) {
        let say = |name: &str, s: &mut Set, each: &mut dyn FnMut(&mut Set, usize)| {
            s.wait(1500);
            let mut took = vec![];
            for i in 0..240 {
                each(s, i);
                took.push(s.s.frame().as_secs_f64() * 1000.)
            }
            took.sort_by(f64::total_cmp);
            let all: f64 = took.iter().sum::<f64>() / took.len() as f64;
            println!(
                "{name:<28} mean {all:>6.2} ms   half {:>6.2}   worst of 20 {:>6.2}   most {:>6.2}",
                took[120], took[228], took[239]
            )
        };
        let set = || {
            let mut s = Set::new(dir, 1440., 900.);
            s.feed(scenes::begin());
            s
        };
        let still = &mut |_: &mut Set, _| {};
        let mut s = set();
        say("a new chat", &mut s, still);
        s.feed([scenes::finished()]);
        say("a chat that is done", &mut s, still);
        let mut s = set();
        s.feed(scenes::writes(scenes::SUMS));
        say("formulas, while it writes", &mut s, still);
        let mut s = set();
        say("diagrams, while they come", &mut s, &mut |s, i| {
            if i == 0 {
                s.feed(scenes::writes(&format!("{}\n\n", scenes::KINDS)));
            }
        });
        s.wait(3000);
        say("diagrams that are there", &mut s, &mut |s, i| {
            s.s.scroll(900., 400., if i % 40 < 20 { 9. } else { -9. })
        });
        let mut s = set();
        s.feed([scenes::says("how does it work?", scenes::FLOW)]);
        s.wait(1200).s.click(900., 640.);
        s.wait(3000).s.keys("+");
        say("a large one that is moved", &mut s, &mut |s, i| {
            s.s.point(700. + i as f32, 500.)
        });
        for (n, before, name) in [
            (1, 0, "one terminal"),
            (3, 0, "three terminals"),
            (3, 60, "three, below a long talk"),
        ] {
            let mut s = set();
            s.feed([scenes::all_busy(&["a"])]);
            s.feed(scenes::shells("a", n, before));
            say(name, &mut s, still);
            let name = format!("{name}, that write");
            say(&name, &mut s, &mut |s, i| {
                s.feed((0..n).map(|t| scenes::screen("a", t, i)));
            });
        }
        let mut s = set();
        s.feed([scenes::all_busy(&["a", "b", "c"])]);
        s.feed(scenes::shells("a", 1, 10));
        s.beside("b").feed(scenes::shells("b", 1, 10));
        s.beside("c").feed(scenes::shells("c", 1, 10));
        say("three chats, one each", &mut s, &mut |s, i| {
            s.feed(["a", "b", "c"].map(|c| scenes::screen(c, 0, i)));
        });
        s.save("pace");
    }

    pub fn main() {
        let mut args = std::env::args().skip(1);
        let dir = args.next().unwrap_or("/tmp".into());
        let want: Vec<String> = args.collect();
        let wants = |n: &str| want.is_empty() || want.iter().any(|w| w == n);
        if wants("start") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).wait(1200).save("start");
            s.feed([scenes::ideas(true)]).wait(150).save("start-turns");
            s.wait(700).save("start-later");
            s.s.keys("h e l l o");
            s.wait(500).save("start-written");
        }
        // time begins anew with each of them, and what moves would remember the last one
        for (name, dark) in [("small", false), ("small-dark", true)] {
            if wants(name) {
                let mut s = Quick::new(&dir, 1280., 800., dark, true);
                s.wait(70).save("small-comes").wait(700).save("small");
                s.s.keys("down down");
                s.wait(300).save("small-down");
                s.types("how late is it in Tokyo?")
                    .wait(500)
                    .save("small-written");
                s.s.keys("enter");
                s.wait(300).save("small-sent");
                s.feed(scenes::quick(false)).wait(700).save("small-writes");
                s.feed(scenes::quick(true)).wait(900).save("small-answer");
                s.s.keys("ctrl-shift-m");
                s.wait(700).save("small-models");
                s.s.keys("escape");
                s.wait(400).save("small-back");
                s.types("/")
                    .feed([scenes::recipes("")])
                    .wait(500)
                    .save("small-kept");
                s.s.keys("backspace");
                s.feed([scenes::quick_asks()]).wait(900).save("small-asks");
                s.s.keys("escape escape");
                s.wait(60).save("small-goes");
            }
        }
        if wants("small-alone") {
            let mut s = Quick::new(&dir, 792., 620., false, false);
            s.wait(700).save("small-alone");
            let long = scenes::finished()["dialog"]["messages"].clone();
            s.types("look").s.keys("enter");
            s.feed([serde_json::json!({"dialog": {"id": "q1", "model": "alias:smart", "mode": "agent", "messages": long}})]);
            s.wait(1200).save("small-long");
        }
        if wants("palette") {
            let mut s = Set::new(&dir, 1280., 900.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.s.keys("ctrl-p");
            s.wait(110).save("palette-comes").wait(700).save("palette");
            s.types("model").wait(600).save("palette-finds");
            s.s.keys("down down");
            s.wait(300).save("palette-down");
            s.s.keys("escape");
            s.wait(500).s.keys("ctrl-p");
            s.types("argon").wait(600).save("palette-folder");
            s.s.keys("enter");
            s.wait(1400).save("palette-in");
        }
        if wants("tiles") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin())
                .feed([scenes::finished()])
                .feed(scenes::many(false));
            s.wait(900).s.keys("ctrl-o");
            s.feed(scenes::many(false));
            s.wait(150).save("tiles-come").wait(900).save("tiles");
            s.feed(scenes::many(true));
            s.wait(170).save("tiles-move").wait(700);
            s.s.keys("home right");
            s.wait(300).save("tiles-chosen").s.keys("enter");
            s.wait(140).save("tiles-go");
        }
        if wants("files") {
            let mut s = Set::new(&dir, 1180., 720.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.types("why does @").wait(60);
            s.feed([scenes::paths("")]).wait(110).save("files-come");
            s.wait(500).save("files-first");
            s.types("comp").wait(60);
            s.feed([scenes::paths("comp")]);
            s.s.keys("down");
            s.wait(500).save("files");
            s.s.keys("enter");
            s.types("open twice? see @\"my notes.md\" too").wait(500);
            s.save("files-named");
            s.feed([scenes::with_files()]).wait(900).save("files-sent");
        }
        if wants("kept") {
            let mut s = Set::new(&dir, 1180., 760.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            let project = s.project();
            s.feed([scenes::recipes(&project)]);
            s.types("/").wait(60).feed([scenes::recipes(&project)]);
            s.wait(600).save("kept-first");
            s.types("re").wait(500).save("kept-menu");
            s.s.keys("enter");
            s.wait(60).feed([scenes::paths("")]);
            s.wait(600).save("kept-file");
            s.s.keys("down enter");
            s.wait(400).save("kept-blank");
            s.types("races").s.keys("tab");
            s.wait(300).save("kept-filled");
            s.s.keys("escape");
            s.settings("commands").wait(60);
            s.feed([scenes::recipes(&project)]).wait(1200);
            s.save("kept-page");
            s.s.click(670., 151.);
            s.wait(900).save("kept-form");
            s.s.click(670., 151.);
            s.wait(900).s.click(1115., 345.);
            s.wait(900).save("kept-take");
            s.settings("shortcuts").wait(1200);
            s.s.scroll(600., 500., -2000.);
            s.wait(900).save("kept-keys");
        }
        for dark in [false, true] {
            let name = if dark { "steps-dark" } else { "steps" };
            if !wants(name) {
                continue;
            }
            let mut s = Set::new(&dir, 1280., 820.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            if dark {
                s.dark().wait(300);
            }
            s.s.keys("ctrl-shift-h");
            s.wait(200).feed(scenes::reel(false));
            s.wait(260).save(&format!("{name}-comes")).wait(1500);
            s.save(&format!("{name}-command")).wait(3400);
            s.save(&format!("{name}-writes")).wait(1900);
            s.save(&format!("{name}-more")).wait(3200);
            s.save(&format!("{name}-new"));
            s.s.keys("space");
            s.s.keys("right");
            s.s.keys("right");
            s.wait(900).s.point(900., 716.);
            s.wait(400).save(&format!("{name}-tip"));
            s.s.point(600., 30.);
            s.s.click(1160., 778.);
            s.wait(300).feed([scenes::returns(false)]);
            s.wait(900).save(&format!("{name}-back"));
        }
        if wants("steps-small") {
            let mut s = Set::new(&dir, 720., 760.);
            s.feed(scenes::begin())
                .feed([scenes::finished()])
                .wait(1200);
            s.save("steps-answer");
            s.command("film").wait(200).feed(scenes::reel(true));
            s.wait(5200).save("steps-small");
            s.s.keys("space");
            s.s.keys("end");
            s.wait(900).save("steps-end");
            s.s.click(600., 716.);
            s.wait(900).save("steps-asks");
        }
        if wants("git") {
            let mut s = Set::new(&dir, 1280., 820.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            let p = s.project();
            s.s.keys("ctrl-g");
            s.wait(60).feed([scenes::repo(&p, "work", true, 1)]);
            s.wait(180).save("git-comes").wait(900);
            for _ in 0..4 {
                s.s.keys("down");
                s.wait(60);
            }
            s.feed([scenes::diff(&p, false)]).wait(900).save("git");
            s.s.press(700., 300.);
            s.s.drag(700., 325.);
            s.s.drag(700., 345.);
            s.wait(200).save("git-drag");
            s.s.release(700., 345.);
            s.wait(300)
                .types("take the handle out of the lock first, this can wait forever");
            s.wait(500).save("git-writes");
            s.s.keys("enter");
            s.wait(200).s.click(700., 520.);
            s.wait(300).types("why so much?");
            s.s.keys("enter");
            s.wait(900).save("git-notes");
            s.feed([scenes::git_said(&p, "word", true, "fix: every thread is waited for\n\nThe last frame was lost when the listener went first.")]);
            s.wait(900).save("git-words");
            s.feed([scenes::git_said(
                &p,
                "commit",
                false,
                "src/listener.rs:54: this line is too long\nerror: 1 file would be reformatted",
            )]);
            s.wait(900).save("git-no");
        }
        if wants("git-dark") {
            let mut s = Set::new(&dir, 1280., 820.);
            s.dark().feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900);
            let p = s.project();
            s.s.keys("ctrl-g");
            s.wait(60).feed([scenes::repo(&p, "work", true, 0)]);
            s.wait(900);
            for _ in 0..4 {
                s.s.keys("down");
                s.wait(60);
            }
            s.feed([scenes::diff(&p, false)]).wait(900);
            s.s.point(700., 300.);
            s.wait(200).save("git-dark");
            s.s.click(200., 130.);
            s.wait(700).save("git-branches");
            s.types("fix-").wait(300).save("git-branch-new");
            s.s.keys("escape w");
            s.feed([scenes::diff(&p, true)]).wait(700).save("git-whole");
            s.feed([scenes::repo(&p, "work", false, 2)]);
            s.wait(1400).save("git-clean");
        }
        if wants("git-slim") {
            let mut s = Set::new(&dir, 560., 820.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            let p = s.project();
            s.s.keys("ctrl-g");
            s.wait(60).feed([scenes::repo(&p, "work", true, 1)]);
            s.wait(900).save("git-slim");
            for _ in 0..4 {
                s.s.keys("down");
                s.wait(60);
            }
            s.s.keys("enter");
            s.feed([scenes::diff(&p, false)])
                .wait(900)
                .save("git-slim-deep");
        }
        if wants("several") {
            let mut s = Set::new(&dir, 1180., 800.);
            s.feed(scenes::begin()).wait(700);
            s.command("several").wait(900).save("several-menu");
            s.s.click(900., 363.);
            s.wait(160).save("several-tick");
            s.types("qwen").wait(300).s.keys("enter");
            s.wait(500).save("several-three");
            s.s.keys("escape");
            s.wait(700);
            s.types("the list jumps when a row is opened, find out why and fix it");
            s.wait(900).save("several-ask");
            s.s.keys("enter");
            s.wait(500).save("several-off");
        }
        if wants("race-slim") {
            let mut s = Set::new(&dir, 1060., 760.);
            s.feed(scenes::begin()).wait(700);
            s.command("model").wait(900).save("several-foot");
            s.s.keys("escape");
            s.feed(scenes::race([true; 3])).wait(300);
            for id in ["x0", "x1", "x2"] {
                s.beside(id).feed(scenes::race([true; 3])).wait(300);
            }
            s.wait(900).save("race-slim");
            s.s.keys("ctrl-w");
            s.wait(600).save("race-slim-two");
            let mut s = Set::new(&dir, 560., 760.);
            s.feed(scenes::begin()).wait(700);
            for id in ["x0", "x1"] {
                s.beside(id).feed(scenes::race([true; 3])).wait(300);
            }
            s.wait(900).save("race-phone");
        }
        if wants("race") {
            for dark in [false, true] {
                let n = |name: &str| format!("race-{name}{}", if dark { "-dark" } else { "" });
                let mut s = Set::new(&dir, 1500., 820.);
                if dark {
                    s.dark();
                }
                s.feed(scenes::begin()).wait(700);
                s.command("several").wait(500);
                for name in ["sonnet", "qwen"] {
                    s.types(name).wait(200).s.keys("enter");
                    s.wait(200);
                }
                s.s.keys("escape");
                s.wait(300);
                s.types("fix it");
                s.s.keys("enter");
                s.wait(300);
                s.feed([serde_json::json!({"race": {"id": "r1", "of": "", "chats": ["x0", "x1", "x2"]}})]);
                s.feed(scenes::race([false; 3]))
                    .wait(200)
                    .save(&n("begins"));
                s.wait(900).save(&n("works"));
                s.feed(scenes::race([false, true, false]));
                s.wait(900).save(&n("first"));
                s.feed(scenes::race([true; 3])).wait(1200).save(&n("done"));
                s.feed([serde_json::json!({"race": {"id": "r1", "chat": "x1", "conflicts": ["src/rows.rs"]}})]);
                s.wait(600).save(&n("clash"));
                // the cross of the first one
                s.s.click(459., 769.);
                s.wait(500).save(&n("leave"));
                s.feed([serde_json::json!({"race": {"id": "r1", "took": "x1", "gone": ["x0", "x2"], "files": ["src/rows.rs"]}})]);
                s.feed([scenes::taken()]).wait(160).save(&n("taking"));
                s.wait(900).save(&n("taken"));
            }
        }
        if wants("import") {
            let mut s = Set::new(&dir, 1180., 820.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.types("/imp").wait(300).s.keys("enter");
            s.wait(500).save("import-looks");
            s.feed([scenes::foreign()]).wait(170).save("import-come");
            s.wait(900).save("import");
            s.s.keys("down down down");
            s.wait(300).save("import-keys");
            s.s.click(125., 170.);
            s.wait(60).s.click(125., 475.);
            s.wait(500).save("import-chosen");
            s.s.keys("escape");
            s.types("harbor").wait(500).save("import-words");
        }
        if wants("import-dark") {
            let mut s = Set::new(&dir, 1180., 820.);
            s.dark().feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900).types("/imp").wait(300).s.keys("enter");
            s.wait(60).feed([scenes::foreign()]).wait(900);
            s.s.click(125., 170.);
            s.wait(500);
            s.s.click(700., 770.);
            s.wait(300);
            s.feed([scenes::brought("claude:0", "", 2)]);
            s.wait(600).save("import-dark");
            s.feed([scenes::brought(
                "codex:6",
                "The file could not be read: it is gone",
                1,
            )]);
            s.feed([scenes::brought("claude:7", "", 0)]);
            s.wait(700).save("import-done");
            s.wait(3600).save("import-later");
        }
        if wants("import-slim") {
            let mut s = Set::new(&dir, 560., 820.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.types("/imp").wait(300).s.keys("enter");
            s.wait(60).feed([serde_json::json!({"bring":{"rows":[]}})]);
            s.wait(900).save("import-none");
            s.feed([scenes::foreign()]).wait(900).save("import-slim");
            let mut s = Set::new(&dir, 1180., 820.);
            s.feed(scenes::begin())
                .feed([serde_json::json!({"chats":[]})]);
            s.wait(900)
                .save("import-first")
                .settings("chats")
                .wait(1200);
            s.save("import-settings");
        }
        if wants("usage") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed(scenes::many(false)).wait(900);
            s.s.keys("ctrl-u");
            s.wait(60).feed([scenes::spending(400)]);
            s.wait(260).save("usage-come").wait(1700).save("usage");
            s.s.point(700., 420.);
            s.wait(500).save("usage-over");
            for name in ["usage-1", "usage-2", "usage-3"] {
                s.s.scroll(640., 600., -560.);
                s.wait(900).save(name);
            }
        }
        if wants("usage-dark") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.dark().feed(scenes::begin()).feed(scenes::many(false));
            s.wait(900).s.keys("ctrl-u");
            s.wait(60).feed([scenes::spending(400)]);
            s.wait(2000).s.point(900., 660.);
            s.wait(500).save("usage-dark");
            s.s.scroll(640., 600., -700.);
            s.wait(900).s.point(500., 260.);
            s.wait(500).save("usage-dark-1");
        }
        if wants("usage-month") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.dark().feed(scenes::begin()).feed(scenes::many(false));
            s.wait(900).s.keys("ctrl-u");
            s.wait(60).feed([scenes::spending(400)]);
            s.wait(1500).s.click(724., 49.);
            s.wait(300).s.click(998., 49.);
            s.feed([scenes::spending(30)]).wait(120);
            s.s.scroll(640., 600., -700.);
            s.wait(1200).s.click(1188., 423.);
            s.s.point(300., 250.);
            s.wait(900).save("usage-month");
        }
        if wants("usage-first") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed(scenes::many(false));
            s.wait(900).s.keys("ctrl-u");
            s.wait(60).feed([scenes::first_day()]);
            s.wait(2000).save("usage-first");
            s.s.scroll(640., 600., -700.);
            s.wait(900).save("usage-first-1");
        }
        if wants("usage-slim") {
            let mut s = Set::new(&dir, 560., 860.);
            s.feed(scenes::begin()).feed(scenes::many(false)).wait(900);
            s.s.keys("ctrl-u");
            s.wait(60).feed([scenes::spending(400)]);
            s.wait(2000).save("usage-slim");
            s.s.scroll(280., 600., -700.);
            s.wait(900).save("usage-slim-1");
        }
        if wants("seek") {
            let mut s = Set::new(&dir, 1180., 720.);
            s.feed(scenes::begin())
                .feed([scenes::unprinted()])
                .wait(900);
            s.s.keys("ctrl-f");
            s.wait(120).save("seek-comes");
            s.types("zstd").wait(500);
            s.feed([serde_json::json!({"sought": {"chat": "a", "q": "zstd", "steps": [{"step": "s3", "n": 1}]}})]);
            s.wait(700).save("seek");
            for _ in 0..4 {
                s.s.keys("shift-enter");
                s.wait(700);
            }
            s.save("seek-up").s.keys("shift-enter shift-enter");
            s.wait(700).save("seek-far");
            s.feed([scenes::whole()]).wait(900).save("seek-printed");
            for _ in 0..3 {
                s.s.keys("shift-enter");
                s.wait(700);
            }
            s.save("seek-step").s.keys("escape");
            s.wait(500).save("seek-shut");
            let mut s = Set::new(&dir, 1180., 720.);
            s.feed(scenes::begin()).feed([scenes::printed()]).wait(900);
            s.s.keys("ctrl-f");
            s.types("part-4").wait(1600).save("seek-deep");
            s.s.keys("enter enter enter enter enter");
            s.wait(1600).save("seek-deeper");
            s.types("0").wait(600).save("seek-nothing");
        }
        if wants("screen") {
            let mut s = Set::new(&dir, 1440., 900.);
            s.feed(scenes::begin()).feed([scenes::shop(true)]).wait(900);
            s.feed([scenes::open(
                true,
                vec![scenes::scene("s1", "page", serde_json::json!({}))],
            )]);
            s.wait(150).save("screen-comes").wait(600);
            s.feed([scenes::frame("s1", "page"), scenes::log("s1")]);
            s.wait(900).save("screen");
            let does = serde_json::json!({"does": "tap button Add"});
            s.feed([serde_json::json!({"screen": scenes::scene("s1", "page", does)})]);
            s.wait(900).save("screen-does");
            s.feed([
                serde_json::json!({"screen": scenes::scene("s1", "page", serde_json::json!({}))}),
            ]);
            s.wait(500).spot("more").wait(700).save("screen-menu");
            s.spot("more").wait(400);
            s.spot("log-console").wait(700).save("screen-log");
            s.spot("log-console").wait(500);
            let phone = scenes::scene(
                "s2",
                "phone",
                serde_json::json!({"title": "iPhone 17 Pro", "place": "cloud.leaf.shop", "what": "a", "phone": "x86sim"}),
            );
            s.feed([
                serde_json::json!({"screen": phone}),
                scenes::frame("s2", "phone"),
            ]);
            s.wait(900).save("screen-phone");
            s.spot("one-more").wait(200).feed([scenes::phones()]);
            s.wait(900).save("screen-start");
        }
        if wants("screen-dark") {
            let mut s = Set::new(&dir, 1440., 900.);
            s.dark()
                .feed(scenes::begin())
                .feed([scenes::shop(true)])
                .wait(900);
            let of = |more| scenes::scene("s1", "page", more);
            s.feed([scenes::open(
                true,
                vec![of(serde_json::json!({"dark": true}))],
            )]);
            s.feed([scenes::frame("s1", "dark"), scenes::log("s1")]);
            s.wait(900).spot("point").wait(200);
            s.s.point(1000., 300.);
            let under = serde_json::json!({"screen-under": {"id": "s1", "n": 1, "name": "button Shop the spring harvest",
                "area": {"x": 48, "y": 347, "w": 232, "h": 50}}});
            s.wait(200).feed([under]);
            s.wait(500).save("screen-dark-point");
            let [page, dark, phone] = scenes::laid(&dir);
            let cell = |name: &str, path: &str, w, h| serde_json::json!({"id": "s1", "name": name, "path": path, "w": w, "h": h});
            s.feed([serde_json::json!({"screen-film": {"id": "s1", "steps": 4, "words": "1. click Add", "seconds": 8.2, "video": "/tmp/a.mp4"}}),
                serde_json::json!({"screen-shot": {"id": "s1", "path": page, "w": 1280, "h": 800, "name": ""}})]);
            s.wait(900).save("screen-dark-film");
            s.feed([serde_json::json!({"screen-cells": {"id": "s1", "cells": [cell("phone", &phone, 390, 844),
                cell("computer", &page, 1280, 800), cell("computer, dark", &dark, 1280, 800)]}})]);
            s.wait(900).save("screen-dark-cells");
        }
        for (name, dark) in [("screen-talk", false), ("screen-talk-dark", true)] {
            if !wants(name) {
                continue;
            }
            let mut s = Set::new(&dir, 940., 1180.);
            if dark {
                s.dark();
            }
            let pictures = scenes::laid(&dir);
            s.feed(scenes::begin())
                .feed([scenes::looked(&pictures)])
                .wait(1600)
                .save(name);
            s.feed([scenes::open(true, vec![])]);
            for name in ["button Shop the spring harvest", "image a cup of tea"] {
                let p = serde_json::json!({"picked": {"id": "s1", "chat": "shop", "name": name, "text": "", "path": pictures[0],
                    "area": {"x": 0, "y": 0, "w": 10, "h": 10}}});
                s.feed([p]);
            }
            s.feed([scenes::strange()]);
            s.wait(1200).save(&format!("{name}-asks"));
        }
        if wants("screen-slim") {
            let mut s = Set::new(&dir, 900., 760.);
            s.feed(scenes::begin()).feed([scenes::shop(true)]).wait(900);
            s.feed([scenes::open(
                true,
                vec![scenes::scene("s1", "page", serde_json::json!({}))],
            )]);
            s.feed([scenes::frame("s1", "page"), scenes::log("s1")]);
            s.wait(900).save("screen-slim");
            let mut s = Set::new(&dir, 1280., 900.);
            s.feed(scenes::begin())
                .feed([scenes::shop(false)])
                .wait(900);
            s.command("screen").feed([scenes::open(false, vec![])]);
            s.wait(1200).save("screen-nothing");
        }
        if want.iter().any(|w| w == "pace") {
            pace(&dir)
        }
        if want.iter().any(|w| w == "lines") {
            lines(&dir)
        }
        if want.iter().any(|w| w == "film") {
            film(&dir)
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
        for (name, wide, dark) in [
            ("sums", 1100., false),
            ("sums-dark", 1100., true),
            ("sums-slim", 520., false),
        ] {
            if wants(name) {
                let mut s = Set::new(&dir, wide, 1120.);
                if dark {
                    s.dark();
                }
                s.feed(scenes::begin())
                    .feed([scenes::says("remind me of the formulas", scenes::SUMS)]);
                s.wait(1800).save(name);
            }
        }
        if wants("sums-live") {
            let mut s = Set::new(&dir, 900., 760.);
            s.feed(scenes::begin());
            let all = scenes::SUMS;
            // in the middle of the integral, right after it, and in the middle of the last one
            for (n, mark) in ["e^{-\\frac{(x", "1$$", "\\partial \\vec{B"]
                .iter()
                .enumerate()
            {
                let end = all.find(mark).expect("it is there") + mark.len();
                s.feed(scenes::writes(&all[..end]))
                    .wait(if n == 1 { 60 } else { 700 });
                s.save(&format!("sums-live-{n}"));
            }
        }
        for (name, wide, high, dark, text) in [
            ("drawn-flow", 1100., 620., false, scenes::FLOW),
            ("drawn-flow-dark", 1100., 620., true, scenes::FLOW),
            ("drawn-flow-slim", 480., 620., true, scenes::FLOW),
            ("drawn-sequence", 1100., 860., false, scenes::SEQUENCE),
            ("drawn-sequence-dark", 1100., 860., true, scenes::SEQUENCE),
            ("drawn-kinds", 1100., 1500., false, scenes::KINDS),
            ("drawn-kinds-dark", 1100., 1500., true, scenes::KINDS),
            ("drawn-plans", 1100., 1300., false, scenes::PLANS),
            ("drawn-plans-dark", 1100., 1300., true, scenes::PLANS),
            ("drawn-wrong", 900., 480., true, scenes::BROKEN),
        ] {
            if wants(name) {
                let mut s = Set::new(&dir, wide, high);
                if dark {
                    s.dark();
                }
                s.feed(scenes::begin())
                    .feed([scenes::says("how does it work?", text)]);
                s.wait(3200).save(name);
            }
        }
        for (dark, name) in [(false, "drawn-large"), (true, "drawn-large-dark")] {
            if wants(name) {
                let mut s = Set::new(&dir, 1100., 720.);
                if dark {
                    s.dark();
                }
                s.feed(scenes::begin())
                    .feed([scenes::says("how does it work?", scenes::FLOW)]);
                s.wait(1200);
                // a box under the pointer, and what it is tied to
                s.s.point(695., 460.);
                s.wait(500).save(&format!("{name}-hover"));
                s.s.click(695., 460.);
                s.wait(700).save(&format!("{name}-comes"));
                s.wait(2600).save(name);
                s.s.keys("+");
                s.s.keys("+");
                s.wait(500);
                s.s.press(700., 380.);
                s.s.drag(560., 440.);
                s.wait(500).save(&format!("{name}-near"));
                s.s.release(560., 440.);
                s.s.keys("escape");
                s.wait(900).save(&format!("{name}-left"));
            }
        }
        if wants("drawn-found") {
            let mut s = Set::new(&dir, 1100., 720.);
            s.dark().feed(scenes::begin());
            s.feed([scenes::says("how does it work?", scenes::FLOW)]);
            s.wait(1200).s.keys("ctrl-f");
            s.types("model").wait(900).save("drawn-found");
            s.s.keys("escape");
            s.wait(400).s.point(980., 388.);
            s.wait(300).s.click(980., 388.);
            s.wait(110)
                .save("drawn-raw-comes")
                .wait(700)
                .save("drawn-raw");
        }
        if wants("drawn-live") {
            let mut s = Set::new(&dir, 1000., 620.);
            s.dark().feed(scenes::begin());
            let all = scenes::FLOW;
            let end = all.find("E -.->").expect("it is there");
            s.feed(scenes::writes(&all[..end]))
                .wait(700)
                .save("drawn-live-0");
            let end = all.find("```\n\nThe").expect("it is there") + 3;
            s.feed(scenes::writes(&all[..end]));
            for n in 1..9 {
                s.wait(200).save(&format!("drawn-live-{n}"));
            }
            s.wait(2000).save("drawn-live-9");
        }
        if wants("talk") {
            let mut s = Set::new(&dir, 1280., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(1200).save("talk");
        }
        if wants("names") {
            for (name, wide) in [("names", 1280.), ("names-small", 720.)] {
                let mut s = Set::new(&dir, wide, 800.);
                s.feed(scenes::begin()).feed([scenes::named()]);
                s.wait(1800).save(name);
            }
        }
        if wants("printed") {
            let mut s = Set::new(&dir, 1000., 900.);
            s.feed(scenes::begin()).feed([scenes::printed()]).wait(1200);
            s.s.click(640., 662.);
            s.wait(900).save("printed");
        }
        if wants("beside") {
            let mut s = Set::new(&dir, 1480., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900).beside("b").feed(scenes::runs());
            s.wait(150).save("beside-comes").wait(1400).save("beside");
        }
        if wants("grid") {
            let mut s = Set::new(&dir, 1480., 900.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900).beside("b").feed(scenes::runs()).wait(600);
            s.list().wait(600).save("grid-two");
            // the left one is taken by its name, and goes under the other
            s.s.press(200., 30.);
            s.s.drag(240., 70.);
            s.wait(60).save("grid-taken");
            s.s.drag(1100., 780.);
            s.wait(130).save("grid-over").wait(500).save("grid-there");
            s.s.release(1100., 780.);
            s.wait(700).save("grid-rows");
            s.command("beside").wait(900).save("grid-three");
            s.s.point(740., 300.);
            s.wait(300).save("grid-seam");
            s.s.press(740., 300.);
            s.s.drag(1000., 300.);
            s.wait(60).save("grid-pulled");
            s.s.release(1000., 300.);
            s.command("zoom").wait(150).save("grid-zooms");
            s.wait(600).save("grid-zoomed");
        }
        if wants("grid-more") {
            let mut s = Set::new(&dir, 1480., 900.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900).save("grid-list");
            s.s.press(80., 163.);
            s.s.drag(120., 183.);
            s.s.drag(1380., 500.);
            s.wait(600).save("grid-from-list");
            s.s.drag(900., 860.);
            s.wait(600).save("grid-from-list-low");
            s.s.release(900., 860.);
            s.wait(700).save("grid-from-list-in");
            s.command("beside").wait(600).command("below").wait(900);
            s.save("grid-four");
            s.s.keys("alt-left");
            s.wait(400).s.keys("alt-shift-down");
            s.wait(500).save("grid-keys");
            let mut s = Set::new(&dir, 1280., 480.);
            s.feed(scenes::begin()).feed([scenes::finished()]);
            s.wait(900).command("below").wait(900).save("grid-low");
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
        if wants("more") {
            let mut s = Set::new(&dir, 1180., 800.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.more().wait(110).save("more-comes").wait(800).save("more");
            s.s.keys("down down");
            s.wait(200).save("more-keys");
            s.s.keys("escape");
            s.feed([scenes::elsewhere(false)])
                .wait(900)
                .save("elsewhere");
            s.feed([scenes::elsewhere(true)])
                .wait(900)
                .save("elsewhere-asked");
            s.dark().wait(300).save("elsewhere-dark");
        }
        if wants("sharp") {
            let mut s = Set::new(&dir, 1180., 1180.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.feed(scenes::set()).settings("agent").wait(1200);
            s.save("sharp");
            s.feed([scenes::skips()]).wait(600).save("sharp-on");
            s.s.keys("escape");
            s.wait(900).save("sharp-chat");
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
        if wants("pieces") {
            let mut s = Set::new(&dir, 1000., 980.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.command("context");
            for (step, name) in ["told", "folded", "older", "oldest"].iter().enumerate() {
                for seq in 1..12 {
                    s.feed([scenes::pieces(seq, step)]);
                }
                s.wait(120).save(&format!("pieces-{name}-comes"));
                s.wait(1400).save(&format!("pieces-{name}"));
            }
        }
        if wants("free") {
            let mut s = Set::new(&dir, 1000., 760.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.command("mode").wait(1500).save("free-list");
            s.s.keys("down");
            s.wait(130).save("free-comes").wait(900).save("free-on");
            s.s.keys("enter");
            s.wait(600).save("free-type");
            s.command("plan").wait(160).save("free-to-plan");
            s.wait(700).command("plan").wait(700).command("free");
            s.wait(160).save("free-goes").wait(700).save("free-gone");
            s.feed(scenes::writes("It goes on by itself"));
            s.command("free").wait(300);
            s.wait(900).save("free-runs");
        }
        if wants("shell") {
            let mut s = Set::new(&dir, 1100., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.types("!").wait(140).save("shell-comes");
            s.types("cargo test -p engine").wait(700).save("shell-type");
            s.s.keys("enter");
            s.feed(scenes::by_hand(true)).wait(900).save("shell-runs");
            s.feed(scenes::by_hand(false)).wait(900).save("shell-done");
            s.s.keys("up");
            s.wait(600).save("shell-again");
            s.s.keys("escape ctrl-`");
            s.wait(150).save("panel-comes").wait(700);
            let id = s.shell(0);
            s.feed([scenes::prompt(&id)]).wait(600).save("panel");
            s.s.press(330., 601.);
            s.s.drag(450., 636.);
            s.wait(200).save("panel-picks");
            s.s.release(450., 636.);
            s.s.click(1015., 536.);
            s.wait(700).save("panel-given");
            s.feed([scenes::drawn(&id)]).wait(500).save("panel-drawn");
            s.s.keys("ctrl-shift-enter");
            s.wait(900).save("panel-whole");
            s.s.keys("ctrl-shift-enter alt-right ctrl-`");
            s.wait(900).save("panel-left");
            s.s.keys("ctrl-` alt-shift-right");
            s.wait(900).save("panel-right");
            s.command("terminal").wait(900);
            let id = s.shell(1);
            s.feed([scenes::prompt(&id)]).wait(600).save("panel-two");
            s.s.keys("ctrl-shift-w");
            s.wait(900).save("panel-one");
        }
        if wants("fix") {
            let mut s = Set::new(&dir, 1100., 860.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.feed([scenes::broken()]).wait(900);
            s.s.keys("ctrl-`");
            s.wait(900);
            let id = s.shell(0);
            s.feed([scenes::prompt(&id)]).wait(600);
            s.feed([scenes::fails(&id)]).wait(120).save("fix-comes");
            s.wait(800).save("fix");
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
        for (name, dark, wide) in [
            ("aloud", false, 1100.),
            ("aloud-dark", true, 1100.),
            ("aloud-slim", false, 400.),
        ] {
            if !wants(name) {
                continue;
            }
            let mut s = Set::new(&dir, wide, 760.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            if dark {
                s.dark().wait(300);
            }
            s.reads(0, 0.45, false).wait(200);
            s.save(&format!("{name}-comes")).wait(900);
            s.save(name).reads(2, 0.7, false).wait(900);
            s.save(&format!("{name}-far")).reads(2, 0.7, true).wait(500);
            s.save(&format!("{name}-held"));
        }
        if wants("aloud-long") {
            let mut s = Set::new(&dir, 900., 640.);
            let one = "It reads this part, and there is a lot of it. The next sentence says a little more, so that \
                       all of them together do not fit into the window.\n\n";
            s.feed(scenes::begin())
                .feed([scenes::says("tell me", &one.repeat(14))]);
            s.wait(900).reads(0, 0.5, false).wait(700);
            s.save("aloud-long").reads(19, 0.5, false).wait(120);
            s.save("aloud-long-goes").wait(600);
            s.save("aloud-long-there").s.scroll(500., 300., -900.);
            // who reads somewhere else is not called back
            s.wait(300).save("aloud-long-away");
            s.reads(27, 0.5, false).wait(900).save("aloud-long-end");
        }
        for (name, dark, wide) in [
            ("call", false, 1100.),
            ("call-dark", true, 1100.),
            ("call-slim", false, 400.),
        ] {
            if !wants(name) {
                continue;
            }
            let mut s = Set::new(&dir, wide, 760.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            if dark {
                s.dark().wait(300);
            }
            let mut wave = vec![];
            s.speaks(Stage::Listens, &wave).talks("");
            for i in 0..26 {
                let n = i as f32;
                wave.push(((n * 0.7).sin() * (n * 0.23).cos()).abs() * 0.9);
                s.speaks(Stage::Listens, &wave).wait(60);
                if i == 2 {
                    s.save(&format!("{name}-comes"));
                }
            }
            s.save(name).speaks(Stage::Writes, &wave).wait(900);
            s.save(&format!("{name}-writes"));
            s.reads(1, 0.4, false)
                .quiet()
                .talks("run the tests once more");
            s.wait(900).save(&format!("{name}-speaks"));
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
        if wants("shortcuts") {
            let mut s = Set::new(&dir, 1280., 1000.);
            s.feed(scenes::begin()).feed([scenes::finished()]).wait(900);
            s.settings("shortcuts").wait(1500).save("keys");
            s.s.click(672., 205.);
            s.wait(500).save("keys-takes");
            s.s.keys("ctrl-n");
            s.wait(500).save("keys-asks");
            s.s.keys("ctrl-n");
            s.wait(100).save("keys-comes").wait(600).save("keys-taken");
            s.s.keys("escape");
            s.command("help").wait(1500).save("keys-help");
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
        if wants("settings-screens") {
            for (name, all, wide) in [
                ("settings-screens", true, 1280.),
                ("settings-screens-little", false, 760.),
            ] {
                let mut s = Set::new(&dir, wide, 860.);
                s.feed(scenes::begin()).feed([scenes::open(all, vec![])]);
                s.wait(300).settings("screens").wait(1200).save(name);
            }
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
