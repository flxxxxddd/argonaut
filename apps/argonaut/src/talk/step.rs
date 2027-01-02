//! A command, an edit or a look at files. It is a card while it asks or runs and a line when it is over; a click
//! opens it again.
use std::sync::Arc;

use argonaut_client::{
    protocol::{Command, Left, MemoryAct, Part, State, Text, fault},
    words::span,
};
use argonaut_ui::{code, marks::Kind, motion::Ease, motion::key, prose::paper, *};
use gpui::{prelude::*, *};

use crate::{
    hands::Hands,
    talk::{eyes, rows::Row},
    terminal::Terminal,
};

/// What kind of work a step is.
pub struct Face {
    pub edit: bool,
    pub outside: bool,
    pub online: bool,
    pub platform: bool,
    pub foreign: bool,
    pub looks: bool,
    pub shell: bool,
    /// it goes on in another folder
    pub moves: bool,
    /// it looks at a page, a phone or a program, or uses it
    pub eyes: bool,
}
impl Face {
    pub fn of(p: &Part) -> Self {
        let name = &*p.name;
        let edit = p.change.is_some();
        // the tools of Claude Code begin with a capital letter, and none of ours does
        let foreign = name.starts_with("mcp__") || name.starts_with(char::is_uppercase);
        let platform = !p.args.is_null() && (name.is_empty() || name == "xvii");
        let eyes = name == "screen";
        Face {
            edit,
            foreign,
            platform,
            // beyond the fence of its project
            outside: (&*p.place == "outside" || eyes && p.outside) && !p.root,
            online: ["search_web", "read_page"].contains(&name),
            looks: !name.is_empty()
                && !edit
                && !foreign
                && !["run_command", "xvii", "remember", "work_in", "screen"].contains(&name),
            moves: name == "work_in",
            eyes,
            shell: !platform && !edit && !p.root && (name.is_empty() || name == "run_command"),
        }
    }
    pub fn icon(&self, p: &Part) -> &'static str {
        match self {
            _ if p.root => "lock",
            f if f.outside => "shield-off",
            f if f.edit => "pencil",
            f if f.platform => "cloud-computing",
            f if f.foreign => "plug-connected",
            f if f.online => "world",
            f if f.moves => "folder",
            f if f.looks => "search",
            f if f.eyes => match &*p.act {
                "look" | "compare" | "matrix" => "eye",
                _ if !p.host.is_empty() => "world",
                "tap" | "type" | "key" | "scroll" | "drag" | "hover" => "hand-click",
                _ => "devices",
            },
            _ => "terminal-2",
        }
    }
}
fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}
/// What stands at the end of its line.
fn side(p: &Part, f: &Face, span: &str) -> String {
    let failed = p.state == State::Done && p.code.is_some_and(|c| c != 0);
    let change = p.change.as_ref();
    match p.state {
        State::Ask => match () {
            _ if p.root => "as root",
            _ if !p.host.is_empty() => "it is not of this project",
            _ if p.serves => "in the project only",
            _ if f.eyes && p.outside => "without a fence",
            _ if f.outside && p.outside => "outside the fence",
            _ if f.outside => "without a fence",
            _ if &*p.place == "inside" => "in the project only",
            _ if change.is_some_and(|c| c.outside) => "outside the project",
            _ if &*p.reach == "keys" => "there may be keys in it",
            _ if !p.reach.is_empty() => "outside the project",
            _ => match &p.page {
                Some(page) if page.near => "in your own network",
                Some(_) => "nobody has named this address",
                None => "",
            },
        }
        .into(),
        State::Done if failed => {
            let code = p.code.unwrap_or_default();
            if span.is_empty() {
                format!("failed, {code}")
            } else {
                format!("failed, {code} · {span}")
            }
        }
        State::Done if !p.moved.is_empty() => {
            let name = p.moved.rsplit('/').next().unwrap_or_default();
            format!("works in {name} now")
        }
        State::Done if !p.links.is_empty() => plural(p.links.len(), "page"),
        State::Done if change.is_some() => {
            let c = change.unwrap();
            format!("+{} −{}", c.added, c.removed)
        }
        State::Done | State::Running => {
            // what it has done to files is told like an edit
            let left = p.changed.as_ref().filter(|c| c.count > 0);
            let left = left.map(|c| plural(c.count as usize, "file"));
            let all = left.into_iter().chain([span.to_owned()]);
            all.filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        }
        State::Refused => "refused".into(),
        State::Stopped => "stopped".into(),
        State::Question => String::new(),
    }
}

pub struct StepView {
    pub opened: bool,
    /// all of its output, when only a part of it was sent
    pub whole: Option<Arc<Part>>,
    pub terminal: Option<Entity<Terminal>>,
    /// nothing came after it, and nothing runs
    pub rests: bool,
}

pub fn step<F: Fn(&ClickEvent, &mut Window, &mut App) + 'static>(
    r: &Row,
    v: StepView,
    to: &Hands,
    flip: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<F> {
    let l = look(cx);
    let p = r.part.clone().unwrap_or_default();
    let f = Face::of(&p);
    let (asks, runs, over) = (
        p.state == State::Ask,
        p.state == State::Running,
        p.state == State::Done,
    );
    let failed = over && p.code.is_some_and(|c| c != 0);
    let k = own(&ElementId::from(("step", r.index)), window);
    let took = if runs {
        let n = p
            .began
            .map_or(0., |b| crate::time::now().saturating_sub(b) as f64 / 1000.);
        if n >= 1. { span(n) } else { String::new() }
    } else {
        p.took
            .filter(|t| *t >= 1.)
            .map_or(String::new(), |t| span(t.round()))
    };
    // it asks: a light around it that breathes
    let ring = motion::turn(key((k, "glow")), asks, 200., Ease::Linear);
    let breath = if asks && motion::moves() {
        motion::dozes();
        1. - 0.75 * motion::breath(2200.)
    } else {
        1.
    };
    let ink = if p.root { l.danger } else { l.accent };
    let sign = if asks {
        icon(f.icon(&p), 18., ink).into_any_element()
    } else {
        let (kind, ink) = match () {
            _ if runs => (Kind::Run, l.accent),
            _ if failed => (Kind::Fail, l.danger),
            _ if over => (Kind::Done, look::mix(l.muted, l.accent, 0.5)),
            _ => (Kind::Off, look::mix(l.muted, l.accent, 0.5)),
        };
        mark(("sign", r.index), kind).ink(ink).into_any_element()
    };
    let mine = r.mine();
    let text = match () {
        _ if mine => argonaut_client::words::one_line(&p.command),
        _ if !p.why.is_empty() => p.why.to_string(),
        _ if f.edit => "edit a file".into(),
        _ => "run a command".into(),
    };
    let detail = match (&p.change, &p.page) {
        _ if mine => "you ran it".into(),
        (Some(c), _) => c.shown.to_string(),
        (_, Some(page)) if !page.title.is_empty() => page.title.to_string(),
        _ => p.command.to_string(),
    };
    let open = v.opened || asks || runs && (p.terminal || !p.output.is_empty());
    let to = to.clone();
    let end = side(&p, &f, &took);
    let fix = mine && failed && v.rests && fault::failed(&p.command, p.code.unwrap_or(0));
    let fix = fix.then(|| {
        btn("fix")
            .high(34.)
            .icon("wand", 16.)
            .text("fix it")
            .base(l.accent.alpha(0.15))
            .about("the agent has seen what it printed, and looks for the reason")
            .on_click(to.does(|t, d, now| {
                t.send("This has failed. Find out why, and fix it.", None, d, now);
            }))
    });
    div()
        .w_full()
        .relative()
        .when(ring > 0., |d| {
            d.child(
                div()
                    .absolute()
                    .inset(u(-3.))
                    .rounded(u(l.round(19.)))
                    .border(u(3.))
                    .border_color(ink.alpha(0.3 * ring * breath)),
            )
        })
        .child(
            work(SharedString::from(format!("step-{}", p.id)), sign, text)
                .detail(detail, !f.edit && !f.online && !f.eyes && !mine)
                .side(end, failed)
                .shines(runs)
                .can(!asks)
                .open(open)
                .threaded(r.threaded)
                .on_flip(flip)
                .body(move |window, cx| body(&p, &f, mine, v, &to, window, cx)),
        )
        .children(fix.map(|b| row().w_full().justify_end().pt(u(6.)).child(b)))
}

/// One that the user has typed is read in its line already.
fn known(p: &Part, mine: bool) -> bool {
    mine && p.command.lines().count() < 2 && p.command.chars().count() < 70
}
/// What its line says, and the texts under it in their order. Nothing for what it has printed while that is not here.
pub fn texts(p: &Part, whole: Option<&Arc<Part>>, mine: bool) -> (Vec<Text>, Vec<Text>) {
    let (asks, over) = (p.state == State::Ask, p.state == State::Done);
    let known = known(p, mine);
    let mut head = vec![];
    if known {
        head.push(p.command.clone())
    }
    if !mine {
        head.push(p.why.clone())
    }
    head.extend(p.change.iter().map(|c| c.shown.clone()));
    head.extend(p.page.iter().map(|page| page.title.clone()));
    let mut body = vec![];
    if !p.command.is_empty() && p.change.is_none() && !known {
        body.push(p.command.clone())
    }
    if asks && !p.diff.is_empty() {
        body.push(p.diff.clone())
    }
    if over && (!p.lazy || whole.is_some()) {
        let w: &Part = whole.map_or(p, |w| w);
        body.push(if w.diff.is_empty() {
            w.output.clone()
        } else {
            w.diff.clone()
        })
    }
    (head, body)
}
fn body(
    p: &Arc<Part>,
    f: &Face,
    mine: bool,
    v: StepView,
    to: &Hands,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let l = look(cx);
    let (asks, runs, over) = (
        p.state == State::Ask,
        p.state == State::Running,
        p.state == State::Done,
    );
    let whole = v.whole.as_ref().unwrap_or(p);
    let printed: SharedString = if whole.diff.is_empty() {
        whole.output.to_string()
    } else {
        whole.diff.to_string()
    }
    .into();
    let waits = p.lazy && v.whole.is_none();
    let nothing = printed.trim().is_empty();
    let grows = {
        let column = to.column.clone();
        move |_: &mut Window, cx: &mut App| {
            column.update(cx, |c, _| c.hold()).ok();
        }
    };
    let known = known(p, mine);
    col()
        .w_full()
        .gap(u(8.))
        // The command itself. While it asks it is shown as it is, to the last space.
        .when(!p.command.is_empty() && !f.edit && !known, |d| {
            let lang = match () {
                _ if f.eyes && p.serves => "bash",
                _ if asks || f.online || f.moves || f.eyes => "",
                _ if f.platform || f.looks || f.foreign => "json",
                _ => "bash",
            };
            d.child(
                paper("command", p.command.to_string(), lang)
                    .most(260.)
                    .ink(l.fg, 13.)
                    .on_grow(grows.clone()),
            )
        })
        .when_some(p.change.as_ref(), |d, c| {
            let about: Vec<_> = [(c.new, "a new file"), (c.outside, "outside the project")]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, t)| *t)
                .collect();
            let name = if c.shown.is_empty() {
                &c.path
            } else {
                &c.shown
            };
            d.child(
                row()
                    .h(u(22.))
                    .gap(u(9.))
                    .child(
                        said(name.to_string())
                            .font_family(l.mono.clone())
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(count(format!("+{}", c.added), l.accent))
                    .child(count(format!("−{}", c.removed), l.danger))
                    .when(!about.is_empty(), |d| {
                        d.child(count(about.join(", "), l.muted))
                    }),
            )
        })
        .when(asks && !p.host.is_empty(), |d| {
            d.child(quiet(
                "the agent sees what is there, and can click and type like you. it is asked once in this chat",
                &l,
            ))
        })
        .when(asks && f.outside, |d| {
            d.child(quiet(
                if p.outside {
                    "it can reach all of your files and services this time".into()
                } else {
                    format!("there is no fence here: {}", p.unfenced)
                },
                &l,
            ))
        })
        // an edit before it is written
        .when(asks && !p.diff.is_empty(), |d| {
            d.child(
                paper("before", p.diff.to_string(), "diff")
                    .most(300.)
                    .on_grow(grows.clone()),
            )
        })
        .when(asks, |d| d.child(yes_or_no(p, f, to, cx)))
        .when_some(v.terminal.filter(|_| runs && p.terminal), |d, t| d.child(t))
        // the end of what it prints while it runs
        .when(runs && !p.terminal && !p.output.is_empty(), |d| {
            d.child(tail(&p.output, &l, window))
        })
        .when(over, |d| {
            let mut from: Vec<(String, String)> = p
                .links
                .iter()
                .map(|x| (x.url.to_string(), x.title.to_string()))
                .collect();
            if let Some(page) = p.page.as_ref().filter(|_| from.is_empty()) {
                from.push((page.url.to_string(), page.title.to_string()))
            }
            from.retain(|x| x.0.starts_with("http://") || x.0.starts_with("https://"));
            from.truncate(12);
            d.when(!from.is_empty(), |d| d.child(sources(from)))
                .when(!p.shots.is_empty(), |d| d.child(eyes::shots(&p.shots, &l)))
                .when(!p.video.is_empty(), |d| d.child(eyes::video(&p.video)))
                .children(p.changed.as_ref().map(|c| left(c, &l)))
                .when(waits, |d| {
                    d.child(
                        line()
                            .text_size(u(12.))
                            .child(shine("reading", true, l.muted, cx)),
                    )
                })
                .when(!waits && nothing && p.shots.is_empty(), |d| {
                    d.child(
                        label("it printed nothing")
                            .text_size(u(12.))
                            .text_color(l.muted),
                    )
                })
                .when(!nothing, |d| {
                    let lang = if f.edit {
                        "diff"
                    } else {
                        code::detect(&printed)
                    };
                    d.child(paper("printed", printed.clone(), lang).on_grow(grows))
                })
                .when(!p.fact.is_empty(), |d| {
                    let (to, fact) = (to.clone(), p.fact.clone());
                    d.child(
                        btn("forget")
                            .icon("trash", 14.)
                            .text("forget it")
                            .bare()
                            .on_click(move |_, _, cx| {
                                let fact = fact.clone();
                                to.act(cx, |t, d, now| {
                                    d.tell(Command::Memory {
                                        chat: t.current.clone(),
                                        act: MemoryAct::Change {
                                            scope: "project".into(),
                                            id: Some(fact),
                                            pinned: None,
                                            off: None,
                                            drop: Some(true),
                                            mode: None,
                                        },
                                    });
                                    t.hint("forgotten", now)
                                });
                            }),
                    )
                })
        })
}
/// The files that a command has changed.
fn left(c: &Left, l: &Look) -> Div {
    const MANY: usize = 6;
    let rows = c.files.iter().take(MANY).map(|f| {
        row()
            .h(u(22.))
            .gap(u(9.))
            .child(
                said(f.path.to_string())
                    .font_family(l.mono.clone())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(u(12.)),
            )
            .when(f.added > 0, |d| {
                d.child(count(format!("+{}", f.added), l.accent))
            })
            .when(f.removed > 0, |d| {
                d.child(count(format!("−{}", f.removed), l.danger))
            })
    });
    let rest = c.count.saturating_sub(c.files.len().min(MANY) as u64);
    col().w_full().children(rows).when(rest > 0, |d| {
        d.child(count(format!("and {rest} more"), l.muted).h(u(22.)))
    })
}
pub fn count(text: impl Into<SharedString>, ink: Hsla) -> Div {
    label(text).flex_none().text_size(u(12.)).text_color(ink)
}

fn yes_or_no(p: &Arc<Part>, f: &Face, to: &Hands, cx: &App) -> impl IntoElement + use<> {
    let typed = to.host.read(cx).desk.typed;
    let allow = |yes: bool, terminal: bool| {
        let id = p.id.clone();
        to.does(move |t, d, _| t.allow(&id, yes, terminal, d))
    };
    let yes = match () {
        _ if p.root => "run as root",
        _ if f.edit => "write it",
        _ if f.online => "open it",
        _ if f.moves => "work there",
        _ if !p.host.is_empty() => "let it in there",
        _ if p.serves => "start it",
        _ if f.outside => "run it outside",
        _ if !p.reach.is_empty() => "read it",
        _ => "run",
    };
    div()
        .flex()
        .flex_wrap()
        .gap(u(6.))
        .child(
            btn("yes")
                .high(36.)
                .icon(if p.root { "lock" } else { "check" }, 16.)
                .text(yes)
                .selected(true)
                .on_click(allow(true, false)),
        )
        .when(typed && f.shell, |d| {
            d.child(
                btn("terminal")
                    .high(36.)
                    .icon("terminal-2", 15.)
                    .text("in a terminal")
                    .on_click(allow(true, true)),
            )
        })
        .when(typed && !p.elsewhere.is_empty() && !f.moves, |d| {
            let id = p.id.clone();
            let name = p.elsewhere.rsplit('/').next().unwrap_or_default();
            d.child(
                btn("move")
                    .high(36.)
                    .icon("folder", 15.)
                    .text(format!("yes, and work in {name}"))
                    .verbatim()
                    .about(format!(
                        "the chat works in {} from now on",
                        argonaut_client::words::tilde(&p.elsewhere)
                    ))
                    .on_click(to.does(move |t, d, _| t.move_there(&id, d))),
            )
        })
        .when(p.plain, |d| {
            d.child(
                btn("trust")
                    .high(36.)
                    .icon("shield-check", 15.)
                    .text("trust this chat")
                    .about("run it, and ask no more in this chat until you log out")
                    .on_click(to.does(|t, d, _| t.trust(true, d))),
            )
        })
        .child(
            btn("no")
                .high(36.)
                .icon("x", 15.)
                .text("no")
                .bare()
                .on_click(allow(false, false)),
        )
}

fn tail(output: &str, l: &Look, window: &mut Window) -> impl IntoElement + use<> {
    let lines: Vec<_> = output.trim_end().lines().collect();
    let last = lines[lines.len().saturating_sub(10)..].join("\n");
    let shown = last.lines().count().clamp(1, 9) as f32;
    let k = own(&"tail".into(), window);
    let high = motion::go(k, (shown * 17.4 + 20.).min(176.), 180., Ease::Out);
    div()
        .w_full()
        .h(u(high))
        .flex()
        .flex_col()
        .justify_end()
        .overflow_hidden()
        .rounded(u(l.round(12.)))
        .bg(l.control)
        .px(u(12.))
        .py(u(10.))
        .font_family(l.mono.clone())
        .font_weight(FontWeight::NORMAL)
        .text_size(u(12.))
        .line_height(relative(1.45))
        .text_color(l.muted)
        .child(div().flex_none().child(last))
}

fn sources(from: Vec<(String, String)>) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .gap(u(6.))
        .children(from.into_iter().enumerate().map(|(i, (url, title))| {
            let host: String = url
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_start_matches("www.")
                .split('/')
                .next()
                .unwrap_or_default()
                .chars()
                .take(34)
                .collect();
            let about = format!("open {}", if title.is_empty() { &url } else { &title });
            btn(("source", i))
                .high(28.)
                .font(12.)
                .icon("world", 13.)
                .text(host)
                .about(about)
                .on_click(move |_, w, cx| prose::open(&url, w, cx))
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    fn part(json: &str) -> Part {
        serde_json::from_str(json).unwrap()
    }
    #[test]
    fn a_step_says_what_it_is() {
        let p = part(r#"{"type":"tool","name":"run_command","state":"done","code":2,"took":3.2}"#);
        let f = Face::of(&p);
        assert!(f.shell && f.icon(&p) == "terminal-2");
        assert_eq!(side(&p, &f, "3s"), "failed, 2 · 3s");
        let p = part(
            r#"{"type":"tool","state":"done","code":0,"changed":{"files":[{"path":"a"}],"count":2}}"#,
        );
        assert_eq!(side(&p, &Face::of(&p), "3s"), "2 files · 3s");
        assert_eq!(side(&p, &Face::of(&p), ""), "2 files");
        let p = part(r#"{"type":"tool","state":"ask","root":true,"place":"outside"}"#);
        let f = Face::of(&p);
        assert!(!f.shell && f.icon(&p) == "lock");
        assert_eq!(side(&p, &f, ""), "as root");
        let p = part(
            r#"{"type":"tool","name":"edit","state":"done","change":{"path":"/a","added":3,"removed":1}}"#,
        );
        assert_eq!(side(&p, &Face::of(&p), "9s"), "+3 −1");
        let p = part(
            r#"{"type":"tool","name":"search_web","state":"done","links":[{"url":"https://a"}]}"#,
        );
        let f = Face::of(&p);
        assert!(f.online && f.icon(&p) == "world");
        assert_eq!(side(&p, &f, ""), "1 page");
        let p = part(
            r#"{"type":"tool","name":"screen","state":"ask","act":"open","host":"example.com"}"#,
        );
        let f = Face::of(&p);
        assert!(f.eyes && !f.looks && !f.shell && f.icon(&p) == "world");
        assert_eq!(side(&p, &f, ""), "it is not of this project");
        let p = part(r#"{"type":"tool","name":"screen","state":"ask","act":"open","serves":true}"#);
        assert_eq!(side(&p, &Face::of(&p), ""), "in the project only");
    }
}
