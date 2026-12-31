//! What a saved chat will look like, page by page, before it is a file.
use argonaut_client::{
    protocol::{Command, ExportPreview, Text},
    words::bytes,
};
use argonaut_ui::{
    motion::key,
    sets::{entry, set},
    words::words,
    *,
};
use gpui::{prelude::*, *};

use super::done;
use crate::hands::Hands;

pub struct Export {
    to: Hands,
    format: Text,
    output: bool,
    /// where the pages before this one begin
    back: Vec<u64>,
    _sub: Subscription,
}
impl Export {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        let got = to.talk(cx).and_then(|t| t.export.clone());
        let mut e = Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            to,
            format: got.as_ref().map_or("md".into(), |g| g.format.clone()),
            output: got.as_ref().is_some_and(|g| g.output),
            back: vec![],
        };
        if got.is_none() {
            e.ask(cx)
        }
        e
    }
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.back.clear();
        let (format, output) = (self.format.clone(), self.output);
        self.to.act(cx, |t, d, _| {
            t.export = None;
            d.tell(Command::Export {
                chat: t.current.clone(),
                format,
                output,
                preview: true,
                seal: None,
                offset: None,
            })
        });
        cx.notify()
    }
    fn got(&self, cx: &App) -> Option<std::sync::Arc<ExportPreview>> {
        let got = self.to.talk(cx).and_then(|t| t.export.clone());
        got.filter(|g| !g.seal.is_empty() || !g.error.is_empty())
    }
    /// Another page, or all of it into the file.
    fn send(&self, save: bool, offset: u64, cx: &mut Context<Self>) {
        let Some(g) = self.got(cx) else { return };
        self.to.say(cx, |chat| Command::Export {
            chat,
            format: g.format.clone(),
            output: g.output,
            preview: !save,
            seal: Some(g.seal.clone()),
            offset: Some(offset),
        })
    }
}
impl Render for Export {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let got = self.got(cx);
        let me = cx.weak_entity();
        let pick = {
            let me = me.clone();
            move |v: &'static str, _: &mut Window, cx: &mut App| {
                me.update(cx, |e, cx| {
                    e.format = v.into();
                    e.ask(cx)
                })
                .ok();
            }
        };
        let turn = move |on: bool, _: &mut Window, cx: &mut App| {
            me.update(cx, |e, cx| {
                e.output = on;
                e.ask(cx)
            })
            .ok();
        };
        let text = got.as_ref().map(|g| match &*g.error {
            "" => g.text.to_string(),
            e => e.to_owned(),
        });
        let more = got.as_ref().is_some_and(|g| g.end < g.bytes);
        col()
            .w_full()
            .child(
                set("save this chat")
                    .row(entry("as").seg(
                        [("md", "markdown"), ("json", "json")],
                        self.format.to_string(),
                        pick,
                    ))
                    .row(
                        entry("with what commands printed")
                            .detail("look for keys and names before you share it")
                            .switch(self.output, turn),
                    ),
            )
            .child(
                set(if got.is_none() {
                    "getting it ready"
                } else {
                    "how it will look"
                })
                .index(1)
                .row(
                    div()
                        .id("page-of-it")
                        .w_full()
                        .min_h(u(54.))
                        .max_h(u(420.))
                        .overflow_y_scroll()
                        .p(u(14.))
                        .font_family(l.mono.clone())
                        .text_size(u(12.))
                        .line_height(relative(1.45))
                        .children(text.map(|t| words(t, key(("export", cx.entity_id())), 0))),
                ),
            )
            .child(
                row()
                    .gap(u(6.))
                    .child(
                        btn("save")
                            .selected(true)
                            .icon("download", 15.)
                            .text("save it")
                            .enabled(got.is_some())
                            .on_click(cx.listener(|e, _, window, cx| {
                                e.send(true, 0, cx);
                                done(&e.to, window, cx)
                            })),
                    )
                    .when(!self.back.is_empty(), |d| {
                        d.child(
                            btn("back")
                                .wide(32.)
                                .icon("chevron-left", 15.)
                                .about("back")
                                .on_click(cx.listener(|e, _, _, cx| {
                                    if let Some(at) = e.back.pop() {
                                        e.send(false, at, cx)
                                    }
                                })),
                        )
                    })
                    .when(more, |d| {
                        d.child(btn("next").text("next page").on_click(cx.listener(
                            |e, _, _, cx| {
                                if let Some(g) = e.got(cx) {
                                    e.back.push(g.offset);
                                    e.send(false, g.end, cx)
                                }
                            },
                        )))
                    })
                    .children(got.map(|g| {
                        label(bytes(g.bytes))
                            .pl(u(4.))
                            .text_size(u(12.))
                            .text_color(l.muted)
                    })),
            )
    }
}
