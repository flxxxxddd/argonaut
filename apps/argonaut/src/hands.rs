//! What a piece of a chat needs to do something: whose chat it is, and where it stands.
use std::time::Instant;

use argonaut_client::{
    Shared, Talk, TalkId,
    protocol::{Command, Text},
};
use gpui::{App, ClickEvent, Entity, PathPromptOptions, WeakEntity, Window};

use crate::{column::Column, host::Host, page::Page};

#[derive(Clone)]
pub struct Hands {
    pub host: Entity<Host>,
    pub id: TalkId,
    pub page: WeakEntity<Page>,
    pub column: WeakEntity<Column>,
}
impl Hands {
    pub fn act<R>(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut Talk, &mut Shared, Instant) -> R,
    ) -> Option<R> {
        self.host.update(cx, |h, cx| h.with_talk(self.id, cx, f))
    }
    /// The same as what a click does.
    pub fn does(
        &self,
        f: impl Fn(&mut Talk, &mut Shared, Instant) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let me = self.clone();
        move |_, _, cx| {
            me.act(cx, |t, d, now| f(t, d, now));
        }
    }
    pub fn tell(&self, c: Command, cx: &mut App) {
        self.host.update(cx, |h, cx| h.tell(c, cx))
    }
    /// Something about this chat, by the name it has at that moment.
    pub fn say(&self, cx: &mut App, f: impl FnOnce(Text) -> Command) {
        let chat = self.talk(cx).map(|t| t.current.clone()).unwrap_or_default();
        self.tell(f(chat), cx)
    }
    /// The same as what a click does.
    pub fn says(
        &self,
        f: impl Fn(Text) -> Command + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let me = self.clone();
        move |_, _, cx| me.say(cx, &f)
    }
    /// Something with the page, when what happens now is over.
    pub fn later(
        &self,
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Page, &mut Window, &mut gpui::Context<Page>) + 'static,
    ) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| f(p, w, cx)).ok();
        })
    }
    pub fn page(
        &self,
        f: impl Fn(&mut Page, &mut Window, &mut gpui::Context<Page>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let page = self.page.clone();
        move |_, w, cx| {
            page.update(cx, |p, cx| f(p, w, cx)).ok();
        }
    }
    pub fn column(
        &self,
        f: impl Fn(&mut Column, &mut Window, &mut gpui::Context<Column>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let column = self.column.clone();
        move |_, w, cx| {
            column.update(cx, |c, cx| f(c, w, cx)).ok();
        }
    }
    /// The folder that the agent works in, from the dialog of the system.
    pub fn choose_project(&self, cx: &mut App) {
        let Some(chat) = self.talk(cx).map(|t| t.current.clone()) else {
            return;
        };
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        let me = self.clone();
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            let path = paths.first().and_then(|p| p.to_str()).map(str::to_owned);
            if let Some(path) = path {
                cx.update(|cx| me.tell(Command::Project { chat, path }, cx))
            }
        })
        .detach()
    }
    pub fn talk<'a>(&self, cx: &'a App) -> Option<&'a Talk> {
        self.host.read(cx).desk.talk(self.id)
    }
}
