//! A new chat: light, a greeting, and what one would ask most often.
use std::time::Instant;

use argonaut_client::{
    Desk,
    protocol::{Idea, Text},
    words::{one_line, tilde},
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands};

/// For an engine that does not look around: always the same.
fn always() -> Vec<Idea> {
    [
        (
            "what slows it down",
            "processes, memory, heat",
            "cpu",
            "",
            "Look at what loads this computer right now (cpu, memory, temperature) and say briefly what stands out.",
        ),
        (
            "find problems",
            "failed services and errors",
            "heartbeat",
            "",
            "Check failed services and recent errors in the system log. Say briefly what matters and what can be ignored. Do not change anything.",
        ),
        (
            "review updates",
            "what can break",
            "package",
            "updates",
            "Which of these pending updates could break something or need a reboot? Short list.",
        ),
        (
            "translate clipboard",
            "russian or english",
            "language",
            "clipboard",
            "Translate the clipboard text: into Russian if it is not Russian, otherwise into English. Reply with the translation only.",
        ),
        (
            "explain clipboard",
            "text, code or an error",
            "clipboard",
            "clipboard",
            "Explain briefly what the clipboard text is or means.",
        ),
        (
            "read screenshot",
            "text from the image",
            "text-recognition",
            "screenshot",
            "Write out all the text visible in this screenshot.",
        ),
    ]
    .map(|(title, detail, icon, with, text)| Idea {
        id: title.into(),
        title: title.into(),
        detail: detail.into(),
        icon: icon.into(),
        with: (!with.is_empty()).then(|| with.into()).into_iter().collect(),
        text: text.into(),
        ..Default::default()
    })
    .into()
}
/// What could be asked now.
pub fn ideas(desk: &Desk, met: bool) -> Vec<Idea> {
    match &desk.ideas {
        Some(all) => all.to_vec(),
        None if desk.thinks || !met => vec![],
        None => always(),
    }
}
/// So many places there are, also before the first of them is known.
const PLACES: usize = 6;
/// What stands in each place, when something first stood there, and since when it is this.
type Seen = Vec<(Text, Instant, Instant)>;
/// A place comes in once. The engine learns more in the first seconds, and what is another idea then only changes its
/// words where it stands.
fn since(seen: &mut Seen, ideas: &[Idea]) {
    let now = motion::now();
    for (i, idea) in ideas.iter().enumerate() {
        match seen.get_mut(i) {
            Some(was) if was.0 == idea.id => {}
            Some(was) => (was.0, was.2) = (idea.id.clone(), now),
            None => seen.push((idea.id.clone(), now, now)),
        }
    }
    seen.truncate(ideas.len())
}

fn hello(hour: i8) -> &'static str {
    match hour {
        0..=4 => "still awake?",
        5..=11 => "good morning",
        12..=17 => "good afternoon",
        _ => "good evening",
    }
}

const GO_ON: &str = "or go on with";

/// The chats one may want to go on with. A branch begins as its chat does: the newest of them speaks for all.
fn last_ones(chats: impl Iterator<Item = (Text, String)>) -> Vec<(Text, String)> {
    let mut seen = vec![];
    chats
        .filter(|(_, title)| !title.is_empty())
        .filter(|(_, title)| {
            let of = title.trim_end_matches(", branch").to_lowercase();
            let new = !seen.contains(&of);
            seen.push(of);
            new
        })
        .take(3)
        .collect()
}
/// How wide each of them may be in a row of `room` with `gap` before each. Short ones are whole, the long ones share
/// what is left. Two whole names say more than three that are cut, so the third is there when it fits.
fn shares(needs: &[f32], room: f32, gap: f32) -> Vec<f32> {
    let mut order: Vec<usize> = (0..needs.len()).collect();
    order.sort_by(|a, b| needs[*a].total_cmp(&needs[*b]));
    let mut left = room - gap * needs.len() as f32;
    let mut out = vec![0.; needs.len()];
    for (n, i) in order.into_iter().enumerate() {
        out[i] = needs[i].min(left / (needs.len() - n) as f32);
        left -= out[i];
    }
    let cut = |i: usize| out[i] < needs[i] && (needs.len() > 2 || out[i] < 150.);
    if needs.len() > 1 && (0..needs.len()).any(cut) {
        return shares(&needs[..needs.len() - 1], room, gap);
    }
    out
}

/// The folder a new chat works in.
fn place(project: &Text, to: &Hands, l: &Look) -> Div {
    let choose = {
        let to = to.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| to.choose_project(cx)
    };
    if project.is_empty() {
        return div().flex_none().child(
            btn("place")
                .high(30.)
                .pad(20.)
                .font(12.)
                .bare()
                .icon("folder", 15.)
                .text("in a folder")
                .about("the agent works there, and reads its rules")
                .on_click(choose),
        );
    }
    let out = to.does(|t, d, now| t.work_in("", d, now));
    row()
        .flex_none()
        .gap(u(2.))
        .child(
            btn("place")
                .high(30.)
                .pad(20.)
                .font(12.)
                .base(l.accent.alpha(0.16))
                .icon("folder", 15.)
                .text(crate::palette::folder(project).to_owned())
                .verbatim()
                .about(tilde(project))
                .on_click(choose),
        )
        .child(
            btn("nowhere")
                .square(30.)
                .bare()
                .icon("x", 14.)
                .about("without a folder")
                .on_click(out),
        )
}
pub fn start(
    c: &Column,
    wide: f32,
    high: f32,
    begun: f32,
    to: &Hands,
    window: &mut Window,
    cx: &mut Context<Column>,
) -> AnyElement {
    let l = look(cx);
    let host = c.host.read(cx);
    let desk = &host.desk;
    let trouble = desk.talk(c.id).map_or(String::new(), |t| t.trouble(desk));
    let servers = !desk.config.providers.is_empty();
    let recent = last_ones(
        desk.chats
            .iter()
            .map(|c| (c.id.clone(), one_line(&c.title))),
    );
    let met = host.met;
    let thinks = desk.thinks;
    let project = desk
        .talk(c.id)
        .map_or(Text::default(), |t| t.project.clone());
    let open = |i: &Idea| i.chat.is_empty() || desk.at(&i.chat).is_none();
    let mut ideas = ideas(desk, met);
    ideas.retain(open);
    // the head and the composer take their part
    let room = high - 42. - 120.;
    let tall = room > 430.;
    let k = own(&"start".into(), window);
    // it comes up when a new chat is begun, not when a column is drawn anew
    let at = window.use_keyed_state("came", cx, |_, _| motion::now());
    let at = *at.read(cx);
    let dawn = if motion::moves() {
        motion::after(at, 0., 1600., Ease::Out)
    } else {
        0.65
    };
    let light = aurora("light", dawn, window.is_window_active(), &l);
    let page = wide.min(720.);
    let columns = if page > 560. { 3 } else { 2 };
    let sway = if motion::moves() && window.is_window_active() {
        motion::dozes();
        -10. + 24. * motion::breath(5200.)
    } else {
        0.
    };
    let ready = trouble.is_empty();
    let seen = window.use_keyed_state("ideas", cx, |_, _| Seen::new());
    let came = seen.update(cx, |s, _| {
        since(s, &ideas);
        s.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>()
    });
    let first = came.first().map(|c| c.0);
    let whole = if tall { 104. } else { 60. };
    let mut quick = vec![];
    for (i, q) in ideas.iter().take(PLACES).enumerate() {
        let id = SharedString::from(format!("quick-{i}"));
        let hot = motion::is_hot(own(&id.clone().into(), window));
        let glow = motion::dye(
            key((k, "glow", i)),
            if hot && ready { l.accent } else { l.control },
            180.,
        );
        let ink = motion::dye(
            key((k, "ink", i)),
            if hot && ready { l.accent_fg } else { l.fg },
            180.,
        );
        let big = motion::go(
            key((k, "big", i)),
            if hot && ready { 1.12 } else { 1. },
            300.,
            Ease::Back(1.7),
        );
        let idea = q.clone();
        let send = to.does(move |t, d, now| t.take_up(&idea, d, now));
        // a chat is opened without a server too
        let can = ready || !q.chat.is_empty();
        let icon = if assets::has(&q.icon) {
            &*q.icon
        } else {
            "sparkles"
        };
        // another idea in a place that is there already
        let other = match came[i].1 > came[i].0 {
            true => motion::after(came[i].1, 0., 320., Ease::Out),
            false => 1.,
        };
        let one = tile(
            id,
            Tile::new(l.card, l.round(20.)).enabled(can),
            window,
            cx,
            |d, _| {
                let words = col()
                    .relative()
                    .opacity(other)
                    .top(u(7. * (1. - other)))
                    .when(tall, |d| {
                        d.child(
                            div()
                                .size(u(34.))
                                .mb(u(8.))
                                .rounded(u(l.round(12.)))
                                .bg(glow)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_as(icon, 18., ink, big, 0.)),
                        )
                    })
                    .child(said(q.title.to_string()).text_size(u(14.)))
                    .child(
                        said(q.detail.to_string())
                            .text_size(u(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted),
                    );
                d.flex().flex_col().justify_center().px(u(15.)).child(words)
            },
        )
        .w_full()
        .h(u(whole))
        .when(can, |d| d.on_click(send));
        // the first ones come after the greeting
        let after = if Some(came[i].0) == first { i + 3 } else { i };
        quick.push(
            arrive(came[i].0)
                .index(after)
                .from(34.)
                .small(0.95)
                .wrap(one)
                .into_any_element(),
        )
    }
    // the place is kept until they are known, so the greeting does not jump
    while quick.len() < PLACES {
        quick.push(div().w_full().h(u(whole)).into_any_element())
    }
    let mut rows = vec![];
    let mut quick = quick.into_iter();
    loop {
        let line: Vec<_> = quick.by_ref().take(columns).collect();
        if line.is_empty() {
            break;
        }
        rows.push(
            div()
                .flex()
                .gap(u(8.))
                .children(line.into_iter().map(|e| div().flex_1().min_w_0().child(e))),
        )
    }
    let fits = room > 96. + rows.len() as f32 * if tall { 112. } else { 68. };
    let mut chips: Vec<Btn> = recent
        .into_iter()
        .enumerate()
        .map(|(i, (id, title))| {
            btn(("recent", i))
                .high(34.)
                .pad(28.)
                .font(12.)
                .text(title)
                .verbatim()
                .base(l.card)
                .on_click(to.page(move |p, _, cx| p.open(&id, cx)))
        })
        .collect();
    let needs: Vec<f32> = chips.iter().map(|c| c.needs(window)).collect();
    let before = measure(GO_ON, 12., FontWeight::SEMIBOLD, window) + 4.;
    let shares = shares(&needs, page - before, 6.);
    chips.truncate(shares.len());
    let chips: Vec<Btn> = chips
        .into_iter()
        .zip(shares)
        .map(|(c, n)| c.most(n))
        .collect();
    let small = 1. - 0.05 * begun;
    let hello = col()
        .w(u(page))
        .gap(u(10.))
        .items_center()
        .when(tall, |d| {
            d.child(
                arrive(at).small(0.4).from(20.).wrap(
                    div().w_full().flex().justify_center().child(
                        div()
                            .size(u(64.))
                            .rounded(u(l.round(22.)))
                            .bg(l.accent.alpha(0.16))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_as("sparkles", 32., l.accent, 1., sway)),
                    ),
                ),
            )
        })
        .child(
            arrive(at).index(1).from(24.).wrap(
                label(hello(crate::time::hour()))
                    .w_full()
                    .text_center()
                    .text_size(u(30.))
                    .font_weight(FontWeight::BOLD),
            ),
        )
        .child(
            arrive(at).index(2).from(24.).wrap(
                row()
                    .w_full()
                    .justify_center()
                    .pb(u(6.))
                    .gap(u(8.))
                    .child(
                        label("what is on your mind?")
                            .flex_none()
                            .text_size(u(14.))
                            .text_color(l.muted),
                    )
                    .children(thinks.then(|| place(&project, to, &l))),
            ),
        )
        .when(!ready && met, |d| {
            let (head, detail) = if servers {
                ("the server is not ready", trouble.clone())
            } else {
                ("add a server first", trouble.clone())
            };
            d.child(
                tile(
                    "trouble",
                    Tile::new(l.accent.alpha(0.16), l.round(18.)),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .px(u(14.))
                            .gap(u(12.))
                            .child(badge("server", 34., l.accent_fg, l.accent))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(label(head).text_size(u(14.)))
                                    .child(
                                        said(format!("{detail}, open settings"))
                                            .text_size(u(12.))
                                            .text_color(l.muted),
                                    ),
                            )
                            .child(icon("chevron-right", 16., l.muted))
                    },
                )
                .w_full()
                .h(u(58.))
                .on_click(to.page(|p, w, cx| p.settings("models", w, cx))),
            )
        })
        // in a low place the greeting is enough
        .when(fits, |d| d.child(col().w_full().gap(u(8.)).children(rows)))
        // back to what was talked about last
        .when(!chips.is_empty() && room > 500., |d| {
            d.child(
                arrive(at).index(10).from(16.).wrap(
                    row()
                        .w_full()
                        .justify_center()
                        .pt(u(6.))
                        .gap(u(6.))
                        .child(
                            label(GO_ON)
                                .flex_none()
                                .pr(u(4.))
                                .text_size(u(12.))
                                .text_color(l.muted),
                        )
                        .children(chips),
                ),
            )
        })
        .when(room > 460., |d| {
            d.child(
                quiet(
                    "every command waits for your yes, root also for your password. \
                     what you ask and what commands print goes to the server",
                    &l,
                )
                .pt(u(8.))
                .text_center()
                .text_size(u(11.))
                .text_color(l.muted.alpha(0.7)),
            )
        });
    div()
        .absolute()
        .inset_0()
        .top(u(-46. * begun))
        .opacity(1. - begun)
        .child(
            div()
                .absolute()
                .left(u(-18.))
                .right(u(-18.))
                .top(u(-60.))
                .bottom(u(-40.))
                .child(light),
        )
        .child(
            div()
                .id("hello")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .items_center()
                .child(div().flex_1())
                .child(scaled(small, hello))
                .child(div().flex_1()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn it_greets_by_the_hour() {
        assert_eq!(hello(3), "still awake?");
        assert_eq!(hello(5), "good morning");
        assert_eq!(hello(12), "good afternoon");
        assert_eq!(hello(23), "good evening");
    }
    #[test]
    fn what_stays_does_not_come_again() {
        let of = |ids: &[&str]| {
            let one = |id: &&str| Idea {
                id: (*id).into(),
                ..Default::default()
            };
            ids.iter().map(one).collect::<Vec<_>>()
        };
        let mut seen = Seen::new();
        since(&mut seen, &of(&["a", "b", "c"]));
        let was = seen.clone();
        std::thread::sleep(std::time::Duration::from_millis(2));
        since(&mut seen, &of(&["a", "x"]));
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], was[0]);
        // its place is where it was, only what stands in it is new
        assert!(&*seen[1].0 == "x" && seen[1].1 == was[1].1 && seen[1].2 > was[1].2);
    }
    #[test]
    fn short_names_are_whole_and_long_ones_share() {
        assert_eq!(shares(&[100., 120., 90.], 600., 6.), [100., 120., 90.]);
        assert_eq!(shares(&[400., 100., 300.], 612., 6.), [400., 100.]);
        assert_eq!(shares(&[400., 380., 90.], 612., 6.), [300., 300.]);
        assert_eq!(shares(&[190., 400.], 612., 6.), [190., 400.]);
        // one is always there
        assert_eq!(shares(&[300., 300., 300.], 400., 6.), [194., 194.]);
        assert_eq!(shares(&[300., 300., 300.], 120., 6.), [114.]);
        assert!(shares(&[], 100., 6.).is_empty());
    }
    #[test]
    fn a_branch_and_its_chat_are_one() {
        let of = |titles: &[&str]| {
            let all = titles.iter().map(|t| (Text::from(*t), t.to_string()));
            last_ones(all).into_iter().map(|x| x.1).collect::<Vec<_>>()
        };
        assert_eq!(
            of(&[
                "a plan, branch",
                "A plan",
                "",
                "sound",
                "Sound",
                "disk",
                "net"
            ]),
            ["a plan, branch", "sound", "disk"]
        );
    }
}
