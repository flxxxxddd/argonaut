//! every piece of the window in one picture: `cargo run -p argonaut-ui --features shots --example gallery -- DIR`
#[cfg(target_os = "linux")]
fn main() {
    linux::main()
}
#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod linux {
    use argonaut_ui::area::{Area, field};
    use argonaut_ui::prose::{paper, prose};
    use argonaut_ui::shots::Shots;
    use argonaut_ui::*;
    use gpui::prelude::*;
    use gpui::*;

    const TEXT: &str = "## How it goes\nThe build fails because **`Cargo.lock`** is older than the *manifest*. [The book](https://doc.rust-lang.org) says:\n\n> run it once more\n\n1. look at the file\n2. change it, как сказано\n   - only the first line\n   - nothing else\n\n- [x] done\n- [ ] not yet\n\n```rust\nfn main() {\n    let n = 5; // a note\n    println!(\"{n}\");\n}\n```\n\n| name | size | what it is |\n|:--|--:|:-:|\n| engine | 12 MB | the part that talks to the servers and runs the commands |\n| window | 9 MB | **this** |\n\nand that is all";

    struct Gallery {
        on: bool,
        kind: Kind,
        area: Entity<Area>,
        line: Entity<Area>,
    }
    /// a new chat, and the composer while it works
    struct Lights;
    impl Render for Lights {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let l = look(cx);
            motion::begin(2, l.speed);
            let gap = 16. + measure("plan mode", 12., FontWeight::SEMIBOLD, window);
            let card = |n: usize, plan: bool, on: bool, busy: bool| {
                div()
                    .relative()
                    .w(u(700.))
                    .h(u(104.))
                    .rounded(u(24.))
                    .bg(l.card)
                    .child(
                        edge(("edge", n), 24.)
                            .plan(plan, (30., gap + 18.))
                            .focused(on)
                            .busy(busy),
                    )
            };
            div()
                .size_full()
                .relative()
                .bg(l.bg)
                .text_color(l.fg)
                .font_family(l.ui.clone())
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(aurora("light", 1., true, &l)),
                )
                .child(
                    col()
                        .absolute()
                        .inset(u(40.))
                        .gap(u(40.))
                        .items_center()
                        .child(card(0, false, false, false))
                        .child(card(1, false, true, false))
                        .child(card(2, false, true, true))
                        .child(card(3, true, false, true)),
                )
        }
    }
    impl Render for Gallery {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let l = look(cx);
            motion::begin(1, l.speed);
            div()
                .size_full()
                .bg(l.bg)
                .text_color(l.fg)
                .font_family(l.ui.clone())
                .p(u(20.))
                .flex()
                .gap(u(24.))
                .child(
                    col()
                        .w(u(330.))
                        .gap(u(14.))
                        .child(
                            row()
                                .gap(u(6.))
                                .child(btn("a").icon("check", 16.).text("run").selected(true))
                                .child(btn("b").icon("terminal-2", 15.).text("in a terminal"))
                                .child(btn("c").icon("x", 15.).text("no").bare())
                                .child(btn("d").icon("settings", 18.).square(40.).base(l.card)),
                        )
                        .child(
                            row()
                                .gap(u(14.))
                                .child(toggle("t1", self.on))
                                .child(toggle("t2", !self.on))
                                .child(seg(
                                    "s",
                                    [("a", "Auto"), ("b", "light"), ("c", "dark")],
                                    if self.on { "c" } else { "a" },
                                )),
                        )
                        .child(
                            row()
                                .gap(u(14.))
                                .child(ring("r", if self.on { 0.8 } else { 0.3 }, 22.))
                                .child(mark("m", self.kind).size(22.))
                                .children(
                                    [
                                        Kind::Open,
                                        Kind::Wait,
                                        Kind::Run,
                                        Kind::Done,
                                        Kind::Fail,
                                        Kind::Off,
                                    ]
                                    .map(|k| mark(("k", k as usize), k).size(22.)),
                                ),
                        )
                        .child(
                            div()
                                .child(shine("thinking about all of it", true, l.fg, cx))
                                .text_size(u(14.)),
                        )
                        .child(swap(
                            "w",
                            if self.on {
                                "writing"
                            } else {
                                "reading the file"
                            },
                            l.muted,
                        ))
                        .child(
                            tile("tile", Tile::new(l.card, 20.), window, cx, |d, _| {
                                d.p(u(14.)).child(
                                    col()
                                        .child(label("what slows it down").text_size(u(14.)))
                                        .child(
                                            label("processes, memory, heat")
                                                .text_size(u(12.))
                                                .text_color(l.muted),
                                        ),
                                )
                            })
                            .h(u(70.))
                            .w_full(),
                        )
                        .child(
                            div()
                                .p(u(12.))
                                .rounded(u(20.))
                                .bg(l.card)
                                .child(self.area.clone()),
                        )
                        .child(field(&self.line, "search", window, cx))
                        .child(paper("p", "$ ls\nCargo.toml\nsrc\n".repeat(14), "").most(150.))
                        .child(paper(
                            "q",
                            "@@ -1,2 +1,2 @@\n-let a = 1;\n+let a = 2;\n let b = 3;",
                            "diff",
                        )),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(prose("prose", TEXT, self.on)),
                )
        }
    }

    pub fn main() {
        let dir = std::env::args().nth(1).unwrap_or("/tmp".into());
        let state = std::path::PathBuf::from(std::env::var("LOOK").unwrap_or_default());
        let mut s = Shots::new(look::Files {
            own: state.join("own.json"),
            palette: state.join("look.json"),
            shell: state.join("shell.json"),
        });
        let mut made = None;
        let w = s.open(1040., 800., |window, cx| {
            let area =
                cx.new(|cx| Area::new(window, cx).with("посмотри, почему не собирается\nи почини"));
            let line = cx.new(|cx| Area::new(window, cx).line().hinted("find a chat"));
            window.focus(&area.read(cx).focus.clone(), cx);
            made = Some(area.clone());
            cx.new(|_| Gallery {
                on: false,
                kind: Kind::Run,
                area,
                line,
            })
        });
        s.wait(900);
        s.save(format!("{dir}/gallery-1.png"));
        s.cx.update(|cx| {
            w.update(cx, |g, _, cx| {
                g.on = true;
                g.kind = Kind::Done;
                cx.notify()
            })
            .unwrap()
        });
        s.wait(120);
        s.save(format!("{dir}/gallery-2.png"));
        s.wait(700);
        s.press(60., 36.);
        s.wait(90);
        s.save(format!("{dir}/gallery-3.png"));
        s.release(60., 36.);
        s.keys("home shift-end");
        // a part of the answer is selected
        s.press(420., 90.);
        s.event(MouseMoveEvent {
            position: point(px(560.), px(190.)),
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        });
        s.release(560., 190.);
        s.wait(300);
        s.save(format!("{dir}/gallery-4.png"));
        s.open(900., 660., |_, cx| cx.new(|_| Lights));
        s.wait(1700);
        s.save(format!("{dir}/light-1.png"));
        println!("{:?}", s.cx.update(|cx| words::selected(cx)));
        println!(
            "{:?}",
            s.cx.update(|cx| made.unwrap().read(cx).picked().to_string())
        );
    }
}
