//! What has changed in the project, all of it on one page: the files on the left, the lines on the right, notes on them
//! for the agent, and the way from there to a commit, to the server and into the main branch.
mod sheet;
mod tree;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use argonaut_client::{
    Shared,
    protocol::{GitAct, Text},
    review::Review,
    words::{one_line, tilde},
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    motion::Ease,
    *,
};
use gpui::{prelude::*, *};

use crate::{host::Host, page::Page, settings::parts::Sure};
use sheet::Sheet;
pub(crate) use sheet::{lang, untabbed};
pub(crate) use tree::sums;

const KINDS: [(&str, &str); 3] = [
    ("work", "not committed"),
    ("branch", "in this branch"),
    ("chat", "in this chat"),
];
/// Somebody else writes files too, so one looks again after this.
const AGAIN: Duration = Duration::from_millis(2500);

pub struct Repo {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    focus: FocusHandle,
    chat: Text,
    project: Text,
    came: Instant,
    /// the file that is looked at, and where in the list it was
    at: Text,
    index: usize,
    /// all of its lines
    whole: bool,
    /// in a narrow window the file lies over the list
    deep: bool,
    files: Roll,
    sheet: Sheet,
    /// the message of a commit, or what a request to merge says
    words: Entity<Area>,
    /// a branch to go to, or to begin
    name: Entity<Area>,
    branches: bool,
    sure: Sure,
    _clock: Task<()>,
    _subs: Vec<Subscription>,
}
impl Focusable for Repo {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Repo {
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let words = cx.new(|cx| Area::new(window, cx).long().size(13.5));
        words.update(cx, |w, _| w.most(150.));
        let name = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .hinted("a branch, or the name of a new one")
        });
        let clock = cx.spawn_in(window, async move |this, cx| {
            loop {
                let next = this.update_in(cx, |r: &mut Self, window, cx| {
                    if window.is_window_active() {
                        r.ask(cx)
                    }
                });
                if next.is_err() {
                    break;
                }
                cx.background_executor().timer(AGAIN).await;
            }
        });
        let front = host.read(cx).desk.front();
        let mut r = Self {
            chat: front.current.clone(),
            project: front.project.clone(),
            _subs: vec![
                cx.observe_in(&host, window, |r, _, _, cx| r.follow(cx)),
                cx.subscribe_in(&words, window, |r, _, e, window, cx| match e {
                    AreaEvent::Changed => r.write(cx),
                    AreaEvent::Submit => r.done(cx),
                    AreaEvent::Escape => window.focus(&r.focus.clone(), cx),
                    _ => cx.notify(),
                }),
                cx.subscribe_in(&name, window, |r, _, e, window, cx| match e {
                    AreaEvent::Submit => r.switch(None, cx),
                    AreaEvent::Escape => {
                        r.branches = false;
                        window.focus(&r.focus.clone(), cx);
                        cx.notify()
                    }
                    _ => cx.notify(),
                }),
            ],
            host,
            page,
            focus,
            came: motion::now(),
            at: "".into(),
            index: 0,
            whole: false,
            deep: false,
            files: Roll::default(),
            sheet: Sheet::default(),
            words,
            name,
            branches: false,
            sure: Sure::default(),
            _clock: clock,
        };
        r.ask(cx);
        r.follow(cx);
        r
    }

    // ── what is known ──
    fn review<'a>(&self, cx: &'a App) -> Option<&'a Arc<Review>> {
        self.host.read(cx).desk.review(&self.project)
    }
    fn against(&self, cx: &App) -> Text {
        self.review(cx).map_or("work".into(), |r| r.against.clone())
    }
    fn with<R>(&self, cx: &mut App, f: impl FnOnce(&mut Shared, &Text, &Text) -> R) -> R {
        let (chat, project) = (self.chat.clone(), self.project.clone());
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| f(d, &chat, &project)))
    }
    fn ask(&self, cx: &mut App) {
        if !self.review(cx).is_some_and(|r| r.asks) {
            self.with(cx, |d, chat, project| d.look_at_changes(chat, project))
        }
    }
    fn step(&self, act: GitAct, cx: &mut App) {
        self.with(cx, |d, chat, project| d.git_step(chat, project, act))
    }
    /// The engine has said something, or a note was written.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.review(cx) else {
            return cx.notify();
        };
        if r.now().is_some() {
            let files = r.files();
            match files.iter().position(|f| f.path == self.at) {
                Some(i) => self.index = i,
                None if files.is_empty() && self.at.is_empty() => {}
                None => {
                    // the next one comes into its place
                    let next = files.get(self.index).or(files.last());
                    let next = next.map(|f| f.path.clone()).unwrap_or_default();
                    self.deep &= !next.is_empty();
                    return self.look_at(next, cx);
                }
            }
        }
        let text = match &*r.against {
            "branch" => r.request.clone(),
            _ => r.message.clone(),
        };
        let lacks = r.lacks(&self.at, self.whole);
        if self.words.read(cx).text() != text {
            self.words.update(cx, |w, cx| w.set(&text, cx))
        }
        self.lay(cx);
        if lacks {
            let (at, whole) = (self.at.clone(), self.whole);
            self.with(cx, |d, chat, project| {
                d.look_at_diff(chat, project, &at, whole)
            })
        }
        cx.notify()
    }
    fn look_at(&mut self, path: Text, cx: &mut Context<Self>) {
        self.leave(cx);
        self.at = path;
        self.sheet.fresh();
        self.follow(cx)
    }
    fn compare(&mut self, with: &str, cx: &mut Context<Self>) {
        self.leave(cx);
        self.sheet.fresh();
        self.files.to_top();
        (self.index, self.deep) = (0, false);
        self.with(cx, |d, chat, project| d.compare(chat, project, with));
        self.follow(cx)
    }
    fn write(&mut self, cx: &mut Context<Self>) {
        let text = self.words.read(cx).text().to_owned();
        self.with(cx, |d, _, project| {
            let r = d.reviewing(project);
            match &*r.against {
                "branch" => r.request = text,
                _ => r.message = text,
            }
        });
        cx.notify()
    }
    fn page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static,
    ) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| f(p, w, cx)).ok();
        })
    }

    // ── steps ──
    /// What is written is taken: a commit, or a request to merge.
    fn done(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.review(cx) else { return };
        let text = self.words.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if &*r.against == "branch" {
            let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
            let (title, body) = (title.trim().to_owned(), body.trim().to_owned());
            return self.step(GitAct::Request { title, body }, cx);
        }
        let files = r.chosen();
        if &*r.against == "work" && !files.is_empty() {
            self.step(
                GitAct::Commit {
                    files,
                    message: text,
                },
                cx,
            )
        }
    }
    /// The quick model finds the words.
    fn find_words(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.review(cx) else { return };
        let request = &*r.against == "branch";
        let files = if request { vec![] } else { r.chosen() };
        self.step(GitAct::Word { files, request }, cx)
    }
    /// To this branch, or to the one that is written there, which is a new one when nobody knows it.
    fn switch(&mut self, to: Option<Text>, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).text().trim().to_owned();
        let name = to.unwrap_or_else(|| typed.into());
        let Some(g) = self.review(cx).and_then(|r| r.git.as_ref()) else {
            return;
        };
        if name.is_empty() || name == g.branch {
            return;
        }
        let new = !g.branches.iter().any(|b| b.name == name);
        self.branches = false;
        self.name.update(cx, |n, cx| n.set("", cx));
        self.step(GitAct::Switch { name, new }, cx)
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) || e.keystroke.modifiers.modified() {
            return;
        }
        let files = self.review(cx).map_or(0, |r| r.files().len());
        let to = match &*e.keystroke.key {
            "up" => self.index.checked_sub(1),
            "down" => Some(self.index + 1).filter(|i| *i < files),
            "space" => {
                let at = self.at.clone();
                self.with(cx, |d, _, project| d.reviewing(project).flip(&at));
                return cx.stop_propagation();
            }
            "enter" if self.narrow(window) => {
                self.deep = files > 0;
                cx.notify();
                return cx.stop_propagation();
            }
            "escape" if self.deep && self.narrow(window) => {
                self.deep = false;
                cx.notify();
                return cx.stop_propagation();
            }
            "w" => {
                self.all_lines(cx);
                return cx.stop_propagation();
            }
            _ => return,
        };
        if let Some(i) = to {
            let path = self.review(cx).map(|r| r.files()[i].path.clone());
            self.look_at(path.unwrap_or_default(), cx);
            self.reveal(i, window)
        }
        cx.stop_propagation()
    }
    fn narrow(&self, window: &Window) -> bool {
        crate::frame::room(window).0 < 900.
    }
}

impl Render for Repo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let room = crate::frame::room(window).0 - 40.;
        let wide = room.min(1680.);
        let slim = self.narrow(window);
        let against = self.against(cx);
        let said = self.review(cx).and_then(|r| r.said.clone());
        let about = match &said {
            Some(s) if s.ok && !s.text.is_empty() => match &*s.act {
                "commit" => format!("committed: {}", one_line(&s.text)),
                "push" => "it is on the server".into(),
                "pull" => "what was new there is here now".into(),
                _ => tilde(&self.project),
            },
            _ => tilde(&self.project),
        };
        let fresh = said.is_some_and(|s| s.ok && matches!(&*s.act, "commit" | "push" | "pull"));
        let me = cx.weak_entity();
        let kinds = seg("against", KINDS, against).on_pick(move |v, _, cx| {
            me.update(cx, |r, cx| r.compare(v, cx)).ok();
        });
        let (beside, below) = match slim {
            true => (
                None,
                Some(row().w(u(wide)).flex_none().mb(u(12.)).child(kinds)),
            ),
            false => (Some(kinds), None),
        };
        let top = if crate::frame::LIGHTS > 0. { 30. } else { 0. };
        let shows = |i: usize, d: Div| {
            let part = motion::after(self.came, i as f32 * 70., 420., Ease::Quint);
            d.relative().top(u(20. * (1. - part))).opacity(part)
        };
        let deep = motion::go(
            motion::key((cx.entity_id(), "deep")),
            (self.deep && slim) as u8 as f32,
            260.,
            Ease::Quint,
        );
        let body = div().flex_1().min_h_0().w(u(wide)).relative();
        let body = if slim {
            body.when(deep < 1., |d| {
                d.child(
                    shows(0, div().size_full())
                        .opacity(1. - deep)
                        .left(u(-40. * deep))
                        .child(self.tree(wide, &l, window, cx)),
                )
            })
            .when(deep > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .left(u(60. * (1. - deep)))
                        .opacity(deep)
                        .child(self.paper(true, &l, window, cx)),
                )
            })
        } else {
            body.flex()
                .gap(u(14.))
                .child(
                    shows(0, div().flex_none().h_full().w(u(TREE)))
                        .child(self.tree(TREE, &l, window, cx)),
                )
                .child(
                    shows(1, div().flex_1().min_w_0().h_full())
                        .child(self.paper(false, &l, window, cx)),
                )
        };
        div()
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .key_context("Repo")
            .on_key_down(cx.listener(Self::key))
            .child(crate::frame::handle())
            .child(
                col()
                    .size_full()
                    .items_center()
                    .px(u(20.))
                    .pt(u(20. + top))
                    .pb(u(18.))
                    .child(
                        row()
                            .w(u(wide))
                            .flex_none()
                            .mb(u(14.))
                            .gap(u(12.))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .pl(u(4.))
                                    .child(
                                        label("what has changed")
                                            .text_size(u(27.))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        swap(
                                            "about",
                                            about,
                                            if fresh { l.accent } else { l.muted },
                                        )
                                        .size(13.)
                                        .weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                            .children(beside)
                            .child(
                                btn("shut")
                                    .square(42.)
                                    .base(l.card)
                                    .icon("x", 20.)
                                    .turns(90.)
                                    .about("back to the chat")
                                    .on_click(cx.listener(|r, _, w, cx| {
                                        r.leave(cx);
                                        r.page(w, cx, |p, w, cx| p.uncover(w, cx))
                                    })),
                            ),
                    )
                    .children(below)
                    .child(body),
            )
    }
}
/// How wide the files are beside the lines.
const TREE: f32 = 344.;
