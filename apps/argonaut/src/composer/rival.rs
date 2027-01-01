//! What stands where one writes while several models answer the same: what this one has done, and the word that it is the
//! one that goes on.
use argonaut_client::{
    names,
    words::{count, span},
};
use argonaut_ui::{light::Edge, look::tint, motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands, talk::step};

/// What is asked there now.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
enum Turn {
    Works,
    Done,
    /// the answer is on its way into the chat and the project
    Taking,
    /// the same places have changed in the project too
    Clash,
    /// it is to go: this one, or all of them
    Leave,
}

impl Column {
    /// A click that is not meant for long: it is as before after a while.
    fn leaves(&mut self, on: bool, cx: &mut Context<Self>) {
        self.foot.leaves = on.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(6))
                    .await;
                this.update(cx, |c, cx| {
                    c.foot.leaves = None;
                    cx.notify()
                })
                .ok();
            })
        });
        cx.notify()
    }
    pub fn rival(
        &mut self,
        to: &Hands,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let desk = &to.host.read(cx).desk;
        let Some(t) = desk.talk(self.id) else {
            return div().into_any_element();
        };
        let Some(race) = &t.race else {
            return div().into_any_element();
        };
        let (busy, ready) = (t.busy(desk), t.may_be_taken(desk));
        let others = desk.chats.iter().filter(|c| *c.race == *race.id).count();
        let failed = t.messages.last().is_some_and(|m| !m.error.is_empty());
        let turn = match () {
            _ if t.taking => Turn::Taking,
            _ if !t.clash.is_empty() => Turn::Clash,
            _ if self.foot.leaves.is_some() => Turn::Leave,
            _ if busy && !ready => Turn::Works,
            _ => Turn::Done,
        };
        let (copy, clash) = (race.copy, t.clash.join(", "));
        let (rank, tally) = (desk.rank(self.id), t.tally());
        let cfg = &desk.config;
        let name = names::label(cfg, &t.model);
        let brand = names::brand(cfg.target(&t.model));
        let waits = t.waiting().is_some() || t.question().is_some();

        let (slim, broad) = (wide < 340., wide > 600.);
        let k = own(&"rival".into(), window);
        let round = l.round(24.);
        // ── who it is ──
        let first = [
            ("the quickest", rank.quickest),
            ("the cheapest", rank.cheapest),
        ];
        let won: Vec<_> = first.iter().filter(|w| w.1).map(|w| w.0).collect();
        let won = won.join(" · ");
        let lit = Edge::lit(k, !won.is_empty(), false);
        // it keeps its words until it is gone
        let word = window.use_keyed_state("won", cx, |_, _| String::new());
        if !won.is_empty() && *word.read(cx) != won {
            word.update(cx, |w, _| *w = won.clone())
        }
        let word = word.read(cx).clone();
        let gap = 16. + measure(&word, 12., FontWeight::SEMIBOLD, window);

        let state = match turn {
            Turn::Clash => format!("changed in the project too: {clash}"),
            Turn::Leave if others > 1 => "leave out this one, or all of them?".into(),
            Turn::Leave => "the question comes back to you".into(),
            Turn::Works if waits => "it waits for you".into(),
            Turn::Works => "writes its answer".into(),
            Turn::Taking if copy => "its changes go into the project".into(),
            Turn::Taking => "the chat goes on with it".into(),
            Turn::Done if failed && !ready => "it has failed".into(),
            Turn::Done if !ready => "it has said nothing".into(),
            Turn::Done => {
                let took = tally.took.map_or(String::new(), |n| span(n.round()));
                let wrote = tally.tokens.filter(|_| !slim);
                let wrote = wrote.map_or(String::new(), |n| format!("{} tokens", count(n)));
                [took, wrote, tally.cost.clone()]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")
            }
        };
        let ink = match turn {
            Turn::Clash => l.danger,
            Turn::Done if !ready => l.danger,
            _ => l.muted,
        };
        let edits = (tally.files > 0 && matches!(turn, Turn::Works | Turn::Done | Turn::Taking))
            .then(|| {
                let open = to.page(|p, w, cx| p.show("diff", w, cx));
                tile(
                    "edits",
                    Tile::new(l.fg.alpha(0.07), l.round(11.)),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .px(u(10.))
                            .gap(u(7.))
                            .child(icon("pencil", 14., l.accent))
                            .when(!slim, |d| {
                                let word = match tally.files {
                                    1 => "1 file".into(),
                                    n => format!("{n} files"),
                                };
                                d.child(label(word).text_size(u(12.)))
                            })
                            .child(step::count(format!("+{}", tally.added), l.accent))
                            .child(step::count(format!("−{}", tally.removed), l.danger))
                    },
                )
                .h(u(30.))
                .flex_none()
                .aria_label("what it has changed")
                .on_click(open)
            });
        let who = row()
            .flex_1()
            .min_w_0()
            .h(u(38.))
            .gap(u(11.))
            .child(badge(brand, 38., l.fg, l.fg.alpha(0.07)).rounded(u(l.round(12.))))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(u(1.))
                    .child(swap("who", name, l.fg).size(14.).weight(FontWeight::BOLD))
                    .child(
                        swap("state", state, ink)
                            .size(12.)
                            .weight(FontWeight::MEDIUM)
                            .shines(turn == Turn::Works && !waits),
                    ),
            )
            .children(edits);

        // ── what can be done ──
        let since = motion::since(key((k, "turn")), turn);
        let shown = since.map_or(1., |t| motion::part(t, 0., 240., Ease::Out));
        let base = l.fg.alpha(0.07);
        let small = |id: &'static str, sign: &'static str, about: &'static str| {
            btn(id).square(40.).icon(sign, 16.).base(base).about(about)
        };
        let away = small("away", "x", "not this one")
            .on_click(cx.listener(|c, _, _, cx| c.leaves(true, cx)));
        // what is meant first has all that the others leave, where there is not much
        let inside = wide - 26.;
        let grows = |b: Btn, rest: f32, of: f32| match broad {
            true => b,
            false => b.wide(((inside - rest) / of).max(60.).floor()),
        };
        let take = |id: &'static str, text: &'static str, files: bool| {
            btn(id)
                .high(40.)
                .pad(30.)
                .selected(true)
                .icon("check", 16.)
                .text(text)
                .on_click(to.column(move |c, _, cx| c.take_it(files, cx)))
        };
        let goes = |id: &'static str, text: &'static str| {
            btn(id).high(40.).base(l.danger.alpha(0.16)).text(text)
        };
        let acts = row().flex_none().gap(u(6.)).opacity(shown);
        let acts = match turn {
            Turn::Works => {
                let take = take("take", "take this one", true).enabled(false);
                acts.child(grows(take, 46., 1.)).child(
                    small("stop", "player-stop", "stop this one")
                        .on_click(to.does(|t, d, _| t.stop(d))),
                )
            }
            Turn::Taking => {
                let take = take("taking", "one moment", true).enabled(false);
                acts.child(grows(take, 0., 1.))
            }
            Turn::Clash => acts
                .child(grows(take("words", "only the answer", false), 92., 1.))
                .child(
                    small("again", "refresh", "try it again with its changes")
                        .on_click(to.column(|c, _, cx| c.take_it(true, cx))),
                )
                .child(away),
            Turn::Leave => {
                let some = others > 1;
                let this = goes("this", if some { "this one" } else { "leave it out" }).on_click(
                    to.column(|c, _, cx| {
                        c.leaves(false, cx);
                        c.act(cx, |t, d, _| t.drop_it(d));
                    }),
                );
                let all = goes("all", "all of them").on_click(to.column(|c, _, cx| {
                    c.leaves(false, cx);
                    c.act(cx, |t, d, _| t.drop_all(d));
                }));
                let (rest, of) = if some { (58., 2.) } else { (52., 1.) };
                acts.child(grows(this, rest, of))
                    .when(some, |d| d.child(grows(all, rest, of)))
                    .child(
                        btn("no")
                            .high(40.)
                            .wide(46.)
                            .bare()
                            .text("no")
                            .on_click(cx.listener(|c, _, _, cx| c.leaves(false, cx))),
                    )
            }
            Turn::Done => {
                let take = take("take", "take this one", true).enabled(ready);
                acts.child(grows(take, 46., 1.)).child(away)
            }
        };
        let back = tint(l.card, l.accent.alpha(0.06 * lit.mark));
        div()
            .id("rival")
            .w_full()
            .relative()
            .child(div().absolute().inset_0().rounded(u(round)).bg(back))
            .child(
                edge("edge", round)
                    .mark(!won.is_empty(), l.accent, (round + 6., gap + 18.))
                    .focused(false)
                    .busy(busy || turn == Turn::Taking),
            )
            .when(lit.mark > 0., |d| {
                d.child(
                    row()
                        .absolute()
                        .left(u(round + 14.))
                        .top(u(-8. + 6. * (1. - lit.mark)))
                        .h(u(16.))
                        .gap(u(5.))
                        .opacity(lit.mark)
                        .child(icon("star-filled", 12., l.accent))
                        .child(label(word).text_size(u(12.)).text_color(l.accent)),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .when(!broad, |d| d.flex_col())
                    .when(broad, |d| d.items_center())
                    .px(u(13.))
                    .pt(u(14.))
                    .pb(u(13.))
                    .gap(u(12.))
                    .child(div().w_full().min_w_0().flex_1().child(who))
                    .child(acts),
            )
            .into_any_element()
    }
    fn take_it(&mut self, files: bool, cx: &mut Context<Self>) {
        self.act(cx, |t, d, _| t.take_it(files, d));
        // what comes stands there to be read
        self.stick();
        cx.notify()
    }
}
