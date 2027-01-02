//! Whatever it is, it is looked at and touched in one way. What only one of them can do says so when another is asked.
use std::{sync::Arc, time::Duration};

#[cfg(target_os = "linux")]
use crate::app::App;
use crate::{
    Area, At, Size, Touch,
    face::Face,
    keys::Key,
    look::Look,
    page::{Page, Picked},
    phone::Phone,
    picture::Picture,
};

pub enum Screen {
    Page(Page),
    Phone(Phone),
    #[cfg(target_os = "linux")]
    App(App),
}
macro_rules! each {
    ($me:expr, $page:ident => $a:expr, $phone:ident => $b:expr, $app:ident => $c:expr) => {
        match $me {
            Screen::Page($page) => $a,
            Screen::Phone($phone) => $b,
            #[cfg(target_os = "linux")]
            Screen::App($app) => $c,
        }
    };
}
type Done = Result<(), String>;
fn never<T>(what: &str) -> Result<T, String> {
    Err(what.into())
}
const PAGE: &str = "only a page in the browser can do that";

impl Screen {
    /// `page`, `phone` or `app`.
    pub fn kind(&self) -> &'static str {
        each!(self, _p => "page", _p => "phone", _a => "app")
    }
    pub fn page(&self) -> Result<&Page, String> {
        match self {
            Self::Page(p) => Ok(p),
            _ => never(PAGE),
        }
    }
    pub fn phone(&self) -> Result<&Phone, String> {
        match self {
            Self::Phone(p) => Ok(p),
            _ => never("only a phone can do that"),
        }
    }
    pub fn face(&self) -> &Arc<Face> {
        each!(self, p => p.face(), p => p.face(), a => a.face())
    }
    pub async fn look(&self, all: bool, from: &str) -> Result<Look, String> {
        each!(self, p => p.look(all, from).await, p => p.look(all, from).await, a => a.look(all, from).await)
    }
    /// What a name of the last look stands for.
    pub fn called(&self, id: &str) -> String {
        each!(self, p => p.called(id), p => p.called(id), _a => String::new())
    }
    /// What has changed since the last look.
    pub async fn news(&self) -> Result<String, String> {
        each!(self, p => p.news().await, p => p.news().await, a => Ok(a.look(false, "").await?.text()))
    }
    pub async fn shot(
        &self,
        dots: f64,
        whole: bool,
        part: Option<Area>,
    ) -> Result<Picture, String> {
        each!(self, p => p.shot(dots, whole, part).await, p => p.shot(dots, part).await, a => a.shot(dots, part).await)
    }
    /// Pictures come while someone looks, at most so large.
    pub async fn watch(&self, most: Option<(u32, u32)>) {
        each!(self, p => p.watch(most).await, p => p.watch(most.is_some()), a => a.watch(most.is_some()))
    }
    pub async fn settle(&self) {
        each!(self, p => p.settle().await, p => p.settle().await, a => a.settle().await)
    }
    pub fn touch(&self, t: Touch) {
        each!(self, p => p.touch(t), p => p.touch(t), a => a.touch(t))
    }
    /// Where a thing is, and what lies over it.
    pub async fn spot(&self, id: &str) -> Result<(Area, String), String> {
        each!(self, p => p.spot(id).await, p => Ok((p.spot(id).await?, String::new())), a => {
            let look = a.look(false, "").await?;
            let found = look.mark(id).map(|m| (m.area, String::new()));
            found.ok_or_else(|| "this program has no names for what it shows. Touch it by x and y".into())
        })
    }
    pub async fn tap(&self, at: At, count: u32, hold: Duration) -> Done {
        each!(self, p => { p.tap(at, count, hold).await; Ok(()) }, p => p.tap(at, count, hold).await, a => a.tap(at, count, hold).await)
    }
    pub async fn drag(&self, from: At, to: At, hold: Duration) -> Done {
        each!(self, p => p.pull(from, to, hold).await, p => p.drag(from, to, hold).await, a => a.drag(from, to, hold).await)
    }
    pub async fn hover(&self, at: At) -> Done {
        each!(self, p => { p.touch(Touch::Move { x: at.x, y: at.y }); Ok(()) }, _p => never("a phone has no pointer"),
            a => { a.touch(Touch::Move { x: at.x, y: at.y }); Ok(()) })
    }
    pub async fn key(&self, key: &Key) -> Done {
        each!(self, p => p.key(key).await, p => p.key(key).await, a => a.key(key).await)
    }
    pub async fn text(&self, text: &str) -> Done {
        each!(self, p => p.text(text).await, p => p.text(text).await, a => a.text(text).await)
    }
    pub async fn focus(&self, id: &str, clear: bool) -> Done {
        each!(self, p => p.focus(id, clear).await, p => p.focus(id, clear).await, _a => never("this program has no names for its fields. Touch the field by x and y first"))
    }
    /// How far it is now and how far it goes, when that is known.
    pub async fn scroll(&self, id: &str, dx: f64, dy: f64) -> Result<Option<(f64, f64)>, String> {
        each!(self, p => p.scroll(id, dx, dy).await.map(Some), p => {
            let at = match id.is_empty() {
                true => None,
                false => Some(p.spot(id).await?.middle()),
            };
            p.scroll(at, dx, dy).await.map(|_| None)
        }, a => a.scroll(None, dx, dy).await.map(|_| None))
    }
    pub async fn waits(&self, what: &str, gone: bool, most: Duration) -> Result<bool, String> {
        each!(self, p => p.waits(what, gone, most).await, p => p.waits(what, gone, most).await, _a => never("this program tells nothing in words, so its words can not be waited for"))
    }
    /// Another address, or another program of a phone.
    pub async fn go(&self, to: &str) -> Done {
        each!(self, p => p.go(to).await, p => p.go(to).await, _a => never("a program of the desktop has no address"))
    }
    pub async fn dark(&self, on: bool) -> Done {
        each!(self, p => p.dark(on).await, p => p.dark(on).await, _a => never("a program of the desktop chooses its colours by itself"))
    }
    pub async fn size(&self, size: Size) -> Done {
        each!(self, p => p.size(size).await, _p => never("a phone has the size it has. Open another one"), _a => never("its screen has the size that it was started with"))
    }
    pub async fn under(&self, at: At) -> Option<(Area, String)> {
        each!(self, p => p.under(at).await, p => p.under(at).await, _a => None)
    }
    pub async fn pick(&self, at: At) -> Result<Picked, String> {
        each!(self, p => p.pick(at).await, p => p.pick(at).await, _a => {
            // a piece of the picture around the place
            let area = Area { x: (at.x - 110.).max(0.), y: (at.y - 50.).max(0.), w: 220., h: 100. };
            Ok(Picked { name: "place".into(), area, ..Default::default() })
        })
    }
    pub async fn close(&self, off: bool) {
        each!(self, p => p.close().await, p => p.close(off).await, a => a.close().await)
    }
}
