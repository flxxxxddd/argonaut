//! A program of the desktop on a screen that nobody sees: an X server without a monitor, and in it just enough of a
//! window manager for the program to feel at home. Linux only. What it shows is read from its picture, since most
//! programs tell nothing in words.
use std::{
    io::Read,
    os::unix::net::UnixStream,
    path::Path,
    process::{Command as Plain, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use argonaut_platform::which;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, RgbImage};
use tokio::process::Command;
use x11rb::{
    CURRENT_TIME, NONE,
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            self, AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _,
            EventMask, ImageFormat, InputFocus, PropMode, Window, WindowClass,
        },
        xtest::ConnectionExt as _,
    },
    rust_connection::{DefaultStream, RustConnection},
    wrapper::ConnectionExt as _,
};

use crate::{
    Area, At, Size, Touch,
    face::{Face, Row},
    keys::Key,
    look::{Look, Mark},
    picture::Picture,
    serve::colorless,
};

/// What has to be there for it, and how it is called where it can be had.
pub fn missing() -> Option<&'static str> {
    which("Xvfb").is_none().then_some(
        "Xvfb is not here. It is in the package xorg-server-xvfb of Arch, xvfb of Debian and Ubuntu, and \
         xorg-x11-server-Xvfb of Fedora",
    )
}

pub struct App {
    pub name: String,
    me: Arc<Inner>,
}
struct Inner {
    face: Arc<Face>,
    x: RustConnection,
    root: Window,
    size: (u16, u16),
    atoms: Atoms,
    /// the windows, the one in front last
    windows: Mutex<Vec<Win>>,
    keys: Mutex<Codes>,
    eyes: AtomicBool,
    over: AtomicBool,
    server: Mutex<Option<std::process::Child>>,
    group: Mutex<Option<i32>>,
}
#[derive(Clone, Debug)]
struct Win {
    id: Window,
    /// it stands before another one, like a question
    small: bool,
}
x11rb::atom_manager! {
    Atoms: AtomsCookie {
        WM_PROTOCOLS, WM_DELETE_WINDOW, WM_TAKE_FOCUS, WM_STATE, UTF8_STRING,
        _NET_SUPPORTED, _NET_SUPPORTING_WM_CHECK, _NET_WM_NAME, _NET_ACTIVE_WINDOW, _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN, _NET_WM_STATE_MAXIMIZED_VERT, _NET_WM_STATE_MAXIMIZED_HORZ, _NET_WORKAREA,
        _NET_WM_WINDOW_TYPE, _NET_WM_WINDOW_TYPE_DIALOG,
    }
}
fn bad(e: impl std::fmt::Display) -> String {
    format!("the hidden screen does not answer: {e}")
}

impl App {
    /// `make` gives the command, ready to run but for what becomes of its output. It is told the folder that holds the
    /// word of the screen, and what the program has to find in its environment.
    pub async fn start(
        name: &str,
        make: impl FnOnce(&Path, &[(String, String)]) -> Result<Command, String>,
        size: Size,
        face: Arc<Face>,
    ) -> Result<Self, String> {
        if let Some(why) = missing() {
            return Err(why.into());
        }
        face.set(|s| {
            s.title = name.into();
            s.size = Size { dots: 1., ..size };
            s.loading = true;
            s.wait = format!("{name} starts")
        });
        let (w, h) = (size.w as u16, size.h as u16);
        let begun = tokio::task::spawn_blocking(move || screen(w, h)).await;
        let Screen {
            server,
            door,
            word,
            x,
            dir,
        } = begun.map_err(|e| e.to_string())??;
        let root = x.setup().roots[0].root;
        let atoms = Atoms::new(&x).map_err(bad)?.reply().map_err(bad)?;
        let keys = Codes::read(&x)?;
        let me = Arc::new(Inner {
            face: face.clone(),
            x,
            root,
            size: (w, h),
            atoms,
            windows: Default::default(),
            keys: Mutex::new(keys),
            eyes: AtomicBool::new(false),
            over: AtomicBool::new(false),
            server: Mutex::new(Some(server)),
            group: Default::default(),
        });
        me.manage()?;
        let inner = me.clone();
        thread::Builder::new()
            .name("hidden-screen".into())
            .spawn(move || inner.hears())
            .map_err(|e| e.to_string())?;
        let inner = Arc::downgrade(&me);
        thread::Builder::new()
            .name("hidden-pictures".into())
            .spawn(move || looks(inner))
            .map_err(|e| e.to_string())?;

        let mut env: Vec<(String, String)> = [
            ("DISPLAY", format!(":{door}").as_str()),
            ("XAUTHORITY", &word.display().to_string()),
            ("XDG_SESSION_TYPE", "x11"),
            ("GDK_BACKEND", "x11"),
            ("QT_QPA_PLATFORM", "xcb"),
            ("SDL_VIDEODRIVER", "x11"),
            ("ELECTRON_OZONE_PLATFORM_HINT", "x11"),
            ("WINIT_UNIX_BACKEND", "x11"),
            // one that runs already on the real screen would take it over, and it would open there
            ("DBUS_SESSION_BUS_ADDRESS", "disabled:"),
            // nobody hears it
            ("PULSE_SERVER", "unix:/dev/null"),
            ("PIPEWIRE_REMOTE", "none"),
            ("SDL_AUDIODRIVER", "dummy"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .to_vec();
        env.extend(drawn_here().map(|(k, v)| (k.to_owned(), v)));
        let mut command = make(&dir.0, &env).inspect_err(|_| me.end())?;
        let started = command
            .envs(env)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn();
        let mut child = started.map_err(|e| {
            me.end();
            format!("{name} does not start: {e}")
        })?;
        *me.group.lock().unwrap() = child.id().map(|p| p as i32);
        let out = child.stdout.take().expect("a pipe");
        let err = child.stderr.take().expect("a pipe");
        tokio::spawn(says(out, "log", face.clone()));
        tokio::spawn(says(err, "warn", face.clone()));
        let inner = me.clone();
        let called = name.to_owned();
        tokio::spawn(async move {
            let code = child.wait().await.ok();
            let how = match code.and_then(|s| s.code()) {
                Some(0) => format!("{called} has ended"),
                Some(c) => format!("{called} has ended with {c}"),
                None => format!("{called} was stopped"),
            };
            inner
                .face
                .set(|s| (s.gone, s.loading, s.error) = (true, false, how));
            inner.end();
            drop(dir)
        });
        let app = Self {
            name: name.into(),
            me,
        };
        app.opens().await?;
        Ok(app)
    }
    /// Until it has a window.
    async fn opens(&self) -> Result<(), String> {
        let end = Instant::now() + Duration::from_secs(40);
        while self.me.windows.lock().unwrap().is_empty() {
            let s = self.me.face.state();
            if s.gone {
                let said: Vec<String> = self.me.face.rows(0).into_iter().map(|r| r.text).collect();
                let from = said.len().saturating_sub(25);
                return Err(format!(
                    "{} before it had a window.\n{}",
                    s.error,
                    said[from..].join("\n")
                ));
            }
            if Instant::now() > end {
                return Err(format!(
                    "{} runs, and has opened no window in 40 seconds",
                    self.name
                ));
            }
            tokio::time::sleep(Duration::from_millis(60)).await
        }
        self.me.face.set(|s| {
            s.loading = false;
            s.wait.clear()
        });
        self.settle().await;
        Ok(())
    }
    pub fn face(&self) -> &Arc<Face> {
        &self.me.face
    }
    pub async fn look(&self, _all: bool, _from: &str) -> Result<Look, String> {
        let me = self.me.clone();
        let told = tokio::task::spawn_blocking(move || me.told()).await;
        let look = told.map_err(|e| e.to_string())??;
        self.me.face.set(|s| s.title = look.title.clone());
        Ok(look)
    }
    pub async fn shot(&self, dots: f64, part: Option<Area>) -> Result<Picture, String> {
        let me = self.me.clone();
        let seen = tokio::task::spawn_blocking(move || {
            let p = me.see()?.1;
            me.show(&p);
            p.cut(dots, part)
        });
        seen.await.map_err(|e| e.to_string())?
    }
    pub fn watch(&self, on: bool) {
        self.me.eyes.store(on, Ordering::Relaxed)
    }
    pub async fn settle(&self) {
        let me = self.me.clone();
        let wait = tokio::task::spawn_blocking(move || {
            let end = Instant::now() + Duration::from_secs(4);
            thread::sleep(Duration::from_millis(80));
            let mut was = me.raw().map(|r| print(&r)).ok();
            let mut same = 0;
            while Instant::now() < end && same < 2 && !me.over.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(70));
                let now = me.raw().map(|r| print(&r)).ok();
                same = if now == was { same + 1 } else { 0 };
                was = now
            }
        });
        wait.await.ok();
    }

    // ── a hand in it ──
    pub fn touch(&self, t: Touch) {
        self.me.touch(t).ok();
    }
    pub async fn tap(&self, at: At, count: u32, hold: Duration) -> Result<(), String> {
        let (x, y, right) = (at.x, at.y, false);
        self.me.touch(Touch::Move { x, y })?;
        for count in 1..=count.max(1) {
            self.me.touch(Touch::Down { x, y, count, right })?;
            tokio::time::sleep(hold.max(Duration::from_millis(30))).await;
            self.me.touch(Touch::Up { x, y, count, right })?;
            tokio::time::sleep(Duration::from_millis(30)).await
        }
        Ok(())
    }
    pub async fn drag(&self, a: At, b: At, hold: Duration) -> Result<(), String> {
        let (count, right) = (1, false);
        self.me.touch(Touch::Move { x: a.x, y: a.y })?;
        self.me.touch(Touch::Down {
            x: a.x,
            y: a.y,
            count,
            right,
        })?;
        tokio::time::sleep(hold.max(Duration::from_millis(40))).await;
        for i in 1..=16 {
            let p = i as f64 / 16.;
            let (x, y) = (a.x + (b.x - a.x) * p, a.y + (b.y - a.y) * p);
            self.me.touch(Touch::Move { x, y })?;
            tokio::time::sleep(Duration::from_millis(12)).await
        }
        self.me.touch(Touch::Up {
            x: b.x,
            y: b.y,
            count,
            right,
        })
    }
    pub async fn key(&self, key: &Key) -> Result<(), String> {
        self.me.key(key)
    }
    pub async fn text(&self, text: &str) -> Result<(), String> {
        for c in text.chars() {
            let sign = match c {
                '\n' => 0xff0d,
                '\t' => 0xff09,
                c => sign_of(c),
            };
            self.me.types(sign, &[])?;
            tokio::time::sleep(Duration::from_millis(4)).await
        }
        Ok(())
    }
    pub async fn scroll(&self, at: Option<At>, dx: f64, dy: f64) -> Result<(), String> {
        let middle = At {
            x: self.me.size.0 as f64 / 2.,
            y: self.me.size.1 as f64 / 2.,
        };
        let At { x, y } = at.unwrap_or(middle);
        self.me.touch(Touch::Wheel { x, y, dx, dy })
    }
    pub async fn close(&self) {
        self.me.face.set(|s| s.gone = true);
        self.me.end()
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.me.end()
    }
}

impl Inner {
    /// All windows are given to us, and the programs are told that someone looks after them.
    fn manage(&self) -> Result<(), String> {
        let (x, a) = (&self.x, &self.atoms);
        let ask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let want = ChangeWindowAttributesAux::new().event_mask(ask);
        x.change_window_attributes(self.root, &want)
            .map_err(bad)?
            .check()
            .map_err(bad)?;
        let id = x.generate_id().map_err(bad)?;
        let none = xproto::CreateWindowAux::new().override_redirect(1);
        x.create_window(
            0,
            id,
            self.root,
            -10,
            -10,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &none,
        )
        .map_err(bad)?;
        for w in [self.root, id] {
            x.change_property32(
                PropMode::REPLACE,
                w,
                a._NET_SUPPORTING_WM_CHECK,
                AtomEnum::WINDOW,
                &[id],
            )
            .map_err(bad)?;
        }
        x.change_property8(
            PropMode::REPLACE,
            id,
            a._NET_WM_NAME,
            a.UTF8_STRING,
            b"argonaut",
        )
        .map_err(bad)?;
        let known = [
            a._NET_SUPPORTING_WM_CHECK,
            a._NET_WM_NAME,
            a._NET_ACTIVE_WINDOW,
            a._NET_WM_STATE,
            a._NET_WM_STATE_FULLSCREEN,
            a._NET_WM_STATE_MAXIMIZED_VERT,
            a._NET_WM_STATE_MAXIMIZED_HORZ,
            a._NET_WM_WINDOW_TYPE,
            a._NET_WORKAREA,
        ];
        x.change_property32(
            PropMode::REPLACE,
            self.root,
            a._NET_SUPPORTED,
            AtomEnum::ATOM,
            &known,
        )
        .map_err(bad)?;
        let area = [0, 0, self.size.0 as u32, self.size.1 as u32];
        x.change_property32(
            PropMode::REPLACE,
            self.root,
            a._NET_WORKAREA,
            AtomEnum::CARDINAL,
            &area,
        )
        .map_err(bad)?;
        // the ground that no window covers
        let gray = ChangeWindowAttributesAux::new().background_pixel(0x2b2b2b);
        x.change_window_attributes(self.root, &gray).map_err(bad)?;
        x.clear_area(false, self.root, 0, 0, 0, 0).map_err(bad)?;
        x.flush().map_err(bad)
    }
    fn hears(self: Arc<Self>) {
        while let Ok(e) = self.x.wait_for_event() {
            self.event(e).ok();
            self.x.flush().ok();
        }
        if !self.over.load(Ordering::Relaxed) {
            self.face.say(Row {
                kind: "error",
                text: "the hidden screen has ended. A program that draws with Vulkan needs a driver that does \
                    without the graphics card here: the package vulkan-swrast, or mesa-vulkan-drivers"
                    .into(),
                ..Default::default()
            })
        }
        self.end()
    }
    fn event(&self, e: Event) -> Result<(), String> {
        match e {
            Event::MapRequest(e) => {
                let small = self.small(e.window);
                let (w, h) = self.size;
                let now = self
                    .x
                    .get_geometry(e.window)
                    .map_err(bad)?
                    .reply()
                    .map_err(bad)?;
                let to = match small {
                    false => ConfigureWindowAux::new()
                        .x(0)
                        .y(0)
                        .width(w as u32)
                        .height(h as u32),
                    true => ConfigureWindowAux::new()
                        .x((w as i32 - now.width as i32) / 2)
                        .y((h as i32 - now.height as i32) / 2),
                };
                self.x
                    .configure_window(e.window, &to.border_width(0))
                    .map_err(bad)?;
                let max = [
                    self.atoms._NET_WM_STATE_MAXIMIZED_VERT,
                    self.atoms._NET_WM_STATE_MAXIMIZED_HORZ,
                ];
                if !small {
                    let (name, kind) = (self.atoms._NET_WM_STATE, AtomEnum::ATOM);
                    self.x
                        .change_property32(PropMode::REPLACE, e.window, name, kind, &max)
                        .map_err(bad)?;
                }
                let state = self.atoms.WM_STATE;
                self.x
                    .change_property32(PropMode::REPLACE, e.window, state, state, &[1, 0])
                    .map_err(bad)?;
                self.x.map_window(e.window).map_err(bad)?;
                let mut all = self.windows.lock().unwrap();
                all.retain(|w| w.id != e.window);
                all.push(Win {
                    id: e.window,
                    small,
                });
                drop(all);
                self.front()?
            }
            Event::ConfigureRequest(e) => {
                let known = self
                    .windows
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|w| w.id == e.window)
                    .cloned();
                let aux = match known {
                    // it is as large as the screen, whatever it asks for
                    Some(w) if !w.small => ConfigureWindowAux::new()
                        .x(0)
                        .y(0)
                        .width(self.size.0 as u32)
                        .height(self.size.1 as u32),
                    _ => ConfigureWindowAux::from_configure_request(&e),
                };
                self.x.configure_window(e.window, &aux).map_err(bad)?;
            }
            Event::UnmapNotify(xproto::UnmapNotifyEvent { window, .. })
            | Event::DestroyNotify(xproto::DestroyNotifyEvent { window, .. }) => {
                let mut all = self.windows.lock().unwrap();
                let was = all.len();
                all.retain(|w| w.id != window);
                let less = all.len() < was;
                drop(all);
                if less {
                    self.front()?
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// A question, or a window that has the size it wants.
    fn small(&self, w: Window) -> bool {
        let prop = |name: u32, kind: u32| {
            let asked = self.x.get_property(false, w, name, kind, 0, 32).ok()?;
            Some(asked.reply().ok()?.value32()?.collect::<Vec<u32>>())
        };
        let over = prop(AtomEnum::WM_TRANSIENT_FOR.into(), AtomEnum::WINDOW.into());
        if over.is_some_and(|o| o.first().is_some_and(|o| *o != NONE && *o != self.root)) {
            return true;
        }
        let kind = prop(self.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM.into());
        if kind.is_some_and(|k| k.first() == Some(&self.atoms._NET_WM_WINDOW_TYPE_DIALOG)) {
            return true;
        }
        // flags, four old numbers, the smallest and the largest size
        let hints = prop(
            AtomEnum::WM_NORMAL_HINTS.into(),
            AtomEnum::WM_SIZE_HINTS.into(),
        );
        hints.is_some_and(|h| h.len() >= 9 && h[0] & 0x30 == 0x30 && h[5..7] == h[7..9] && h[5] > 0)
    }
    /// The last one has the keyboard.
    fn front(&self) -> Result<(), String> {
        let Some(w) = self.windows.lock().unwrap().last().cloned() else {
            return Ok(());
        };
        let top = ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE);
        self.x.configure_window(w.id, &top).map_err(bad)?;
        self.x
            .set_input_focus(InputFocus::POINTER_ROOT, w.id, CURRENT_TIME)
            .map_err(bad)?;
        let asked =
            self.x
                .get_property(false, w.id, self.atoms.WM_PROTOCOLS, AtomEnum::ATOM, 0, 32);
        let knows = asked.map_err(bad)?.reply().map_err(bad)?;
        if knows
            .value32()
            .is_some_and(|mut v| v.any(|a| a == self.atoms.WM_TAKE_FOCUS))
        {
            let data = [self.atoms.WM_TAKE_FOCUS, CURRENT_TIME, 0, 0, 0];
            let e = xproto::ClientMessageEvent::new(32, w.id, self.atoms.WM_PROTOCOLS, data);
            self.x
                .send_event(false, w.id, EventMask::NO_EVENT, e)
                .map_err(bad)?;
        }
        let (name, kind) = (self.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW);
        self.x
            .change_property32(PropMode::REPLACE, self.root, name, kind, &[w.id])
            .map_err(bad)?;
        self.x.flush().map_err(bad)
    }
    fn told(&self) -> Result<Look, String> {
        let mut look = Look {
            more: "this program tells nothing in words: look at the picture, and touch places by x and y".into(),
            ..Default::default()
        };
        for (i, w) in self.windows.lock().unwrap().clone().iter().enumerate() {
            let read = |name: u32, kind: u32| {
                let asked = self.x.get_property(false, w.id, name, kind, 0, 256).ok()?;
                let value = asked.reply().ok()?.value;
                (!value.is_empty()).then(|| String::from_utf8_lossy(&value).into_owned())
            };
            let name = read(self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING)
                .or_else(|| read(AtomEnum::WM_NAME.into(), AtomEnum::ANY.into()))
                .unwrap_or_default();
            let Ok(Ok(g)) = self.x.get_geometry(w.id).map(|g| g.reply()) else {
                continue;
            };
            let area = Area {
                x: g.x as f64,
                y: g.y as f64,
                w: g.width as f64,
                h: g.height as f64,
            };
            look.lines.push(format!(
                "window {name:?} {}×{} at {},{}",
                area.w, area.h, area.x, area.y
            ));
            look.title = name.clone();
            look.marks.push(Mark {
                id: format!("w{}", i + 1),
                role: "window".into(),
                name,
                area,
            })
        }
        Ok(look)
    }
    fn raw(&self) -> Result<Vec<u8>, String> {
        let (w, h) = self.size;
        let asked = self
            .x
            .get_image(ImageFormat::Z_PIXMAP, self.root, 0, 0, w, h, !0)
            .map_err(bad)?;
        Ok(asked.reply().map_err(bad)?.data)
    }
    fn see(&self) -> Result<(u64, Picture), String> {
        let raw = self.raw()?;
        let n = print(&raw);
        Ok((n, self.drawn(&raw)?))
    }
    fn drawn(&self, raw: &[u8]) -> Result<Picture, String> {
        let (w, h) = (self.size.0 as u32, self.size.1 as u32);
        let mut out = Vec::with_capacity((w * h * 3) as usize);
        // blue comes first, and the fourth is for nobody
        for p in raw.as_chunks::<4>().0 {
            out.extend([p[2], p[1], p[0]])
        }
        let image = RgbImage::from_raw(w, h, out).ok_or("the screen has sent half a picture")?;
        Picture::of(&DynamicImage::ImageRgb8(image), w as f64, h as f64)
    }
    fn show(&self, p: &Picture) {
        self.face.show(p.kind, STANDARD.encode(&p.data), true)
    }
    fn touch(&self, t: Touch) -> Result<(), String> {
        let fake = |kind: u8, detail: u8, x: f64, y: f64| {
            let (x, y) = (x.round() as i16, y.round() as i16);
            self.x
                .xtest_fake_input(kind, detail, 0, self.root, x, y, 0)
                .map_err(bad)
                .map(drop)
        };
        match t {
            Touch::Move { x, y } => fake(xproto::MOTION_NOTIFY_EVENT, 0, x, y)?,
            Touch::Down { x, y, right, .. } => {
                fake(xproto::MOTION_NOTIFY_EVENT, 0, x, y)?;
                fake(
                    xproto::BUTTON_PRESS_EVENT,
                    if right { 3 } else { 1 },
                    0.,
                    0.,
                )?
            }
            Touch::Up { x, y, right, .. } => {
                fake(xproto::MOTION_NOTIFY_EVENT, 0, x, y)?;
                fake(
                    xproto::BUTTON_RELEASE_EVENT,
                    if right { 3 } else { 1 },
                    0.,
                    0.,
                )?
            }
            Touch::Wheel { x, y, dx, dy } => {
                fake(xproto::MOTION_NOTIFY_EVENT, 0, x, y)?;
                for (far, more, less) in [(dy, 5, 4), (dx, 7, 6)] {
                    let button = if far > 0. { more } else { less };
                    // one click of a wheel is about so many points
                    for _ in 0..(far.abs() / 50.).ceil().min(40.) as u32 {
                        fake(xproto::BUTTON_PRESS_EVENT, button, 0., 0.)?;
                        fake(xproto::BUTTON_RELEASE_EVENT, button, 0., 0.)?
                    }
                }
            }
        }
        self.x.flush().map_err(bad)
    }
    fn key(&self, key: &Key) -> Result<(), String> {
        let sign = match key.name.as_str() {
            "enter" => 0xff0d,
            "escape" => 0xff1b,
            "tab" => 0xff09,
            "space" => 0x20,
            "backspace" => 0xff08,
            "delete" => 0xffff,
            "insert" => 0xff63,
            "home" => 0xff50,
            "left" => 0xff51,
            "up" => 0xff52,
            "right" => 0xff53,
            "down" => 0xff54,
            "pageup" => 0xff55,
            "pagedown" => 0xff56,
            "end" => 0xff57,
            n => match (
                n.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()),
                n.chars().next(),
            ) {
                (Some(f), _) => 0xffbd + f,
                (None, Some(c)) => sign_of(c),
                _ => return Err("there is no such key".into()),
            },
        };
        let mut held = vec![];
        for (is, sign) in [
            (key.control, 0xffe3),
            (key.alt, 0xffe9),
            (key.shift, 0xffe1),
            (key.logo, 0xffeb),
        ] {
            if is {
                held.push(sign)
            }
        }
        self.types(sign, &held)
    }
    fn types(&self, sign: u32, held: &[u32]) -> Result<(), String> {
        let mut keys = self.keys.lock().unwrap();
        let (code, shift) = keys.find(&self.x, sign)?;
        let mut down = vec![];
        for h in held {
            down.push(keys.find(&self.x, *h)?.0)
        }
        if shift && !held.contains(&0xffe1) {
            down.push(keys.find(&self.x, 0xffe1)?.0)
        }
        let fake = |kind, code| {
            let asked = self.x.xtest_fake_input(kind, code, 0, self.root, 0, 0, 0);
            asked.map_err(bad).map(drop)
        };
        for c in &down {
            fake(xproto::KEY_PRESS_EVENT, *c)?
        }
        fake(xproto::KEY_PRESS_EVENT, code)?;
        fake(xproto::KEY_RELEASE_EVENT, code)?;
        for c in down.iter().rev() {
            fake(xproto::KEY_RELEASE_EVENT, *c)?
        }
        // after this the board may be changed again
        self.x.sync().map_err(bad)
    }
    /// The program goes, and its screen after it.
    fn end(&self) {
        if self.over.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Some(g) = self.group.lock().unwrap().take() {
            argonaut_platform::limit::end(g)
        }
        if let Some(mut s) = self.server.lock().unwrap().take() {
            s.kill().ok();
            s.wait().ok();
        }
    }
}
/// A graphics card draws for a screen that it is connected with. Here the processor does it, when it has what it needs.
fn drawn_here() -> Option<(&'static str, String)> {
    let files = std::fs::read_dir("/usr/share/vulkan/icd.d").ok()?;
    let mut all = files.flatten().map(|f| f.path());
    let soft = all.find(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("lvp_icd"))
    })?;
    Some(("VK_DRIVER_FILES", soft.display().to_string()))
}
fn sign_of(c: char) -> u32 {
    match c as u32 {
        n @ (0x20..=0x7e | 0xa0..=0xff) => n,
        n => 0x0100_0000 | n,
    }
}
fn print(raw: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new();
    h.write(raw);
    h.finish()
}
/// Which key writes which sign. A sign that no key has gets one that nobody uses.
struct Codes {
    first: u8,
    each: usize,
    signs: Vec<u32>,
    /// the free ones, and the next of them that is taken
    free: Vec<u8>,
    next: usize,
}
impl Codes {
    fn read(x: &RustConnection) -> Result<Self, String> {
        let (first, last) = (x.setup().min_keycode, x.setup().max_keycode);
        let asked = x
            .get_keyboard_mapping(first, last - first + 1)
            .map_err(bad)?;
        let said = asked.reply().map_err(bad)?;
        let each = said.keysyms_per_keycode as usize;
        let empty = |c: &[u32]| c.iter().all(|s| *s == 0);
        let all = said.keysyms.chunks(each).enumerate();
        let free = all
            .filter(|(_, c)| empty(c))
            .map(|(i, _)| first + i as u8)
            .collect();
        Ok(Self {
            first,
            each,
            signs: said.keysyms,
            free,
            next: 0,
        })
    }
    fn find(&mut self, x: &RustConnection, sign: u32) -> Result<(u8, bool), String> {
        for level in [0, 1] {
            let mut keys = self.signs.chunks(self.each);
            if let Some(i) = keys.position(|k| k.get(level) == Some(&sign)) {
                return Ok((self.first + i as u8, level == 1));
            }
        }
        // more than a few, so that a program has read one before it means something else
        let n = self.free.len().min(24);
        let code = *self
            .free
            .get(self.next % n.max(1))
            .ok_or("the board has no free key")?;
        self.next += 1;
        let at = (code - self.first) as usize * self.each;
        self.signs[at..at + self.each].fill(sign);
        let new = self.signs[at..at + self.each].to_vec();
        x.change_keyboard_mapping(1, code, self.each as u8, &new)
            .map_err(bad)?;
        x.sync().map_err(bad)?;
        thread::sleep(Duration::from_millis(12));
        Ok((code, false))
    }
}

/// Pictures come while someone looks, and only when something is other than before.
fn looks(me: std::sync::Weak<Inner>) {
    let mut was = 0;
    loop {
        thread::sleep(Duration::from_millis(28));
        let Some(me) = me.upgrade() else { return };
        if me.over.load(Ordering::Relaxed) {
            return;
        }
        if !me.eyes.load(Ordering::Relaxed) {
            was = 0;
            continue;
        }
        let Ok(raw) = me.raw() else { return };
        let now = print(&raw);
        if now != was {
            was = now;
            if let Ok(p) = me.drawn(&raw) {
                me.show(&p)
            }
        }
    }
}
async fn says(from: impl tokio::io::AsyncRead + Unpin, kind: &'static str, face: Arc<Face>) {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut from = BufReader::new(from);
    let mut line = vec![];
    while from.read_until(b'\n', &mut line).await.is_ok_and(|n| n > 0) {
        let text = colorless(&String::from_utf8_lossy(&line));
        line.clear();
        if !text.trim().is_empty() {
            face.say(Row {
                kind,
                text,
                ..Default::default()
            })
        }
    }
}

struct Screen {
    server: std::process::Child,
    door: u32,
    word: std::path::PathBuf,
    x: RustConnection,
    dir: crate::phone::Dir,
}
/// An X server without a monitor, which lets in only who knows its word.
fn screen(w: u16, h: u16) -> Result<Screen, String> {
    let dir = crate::phone::tempdir()?;
    let mut secret = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut secret))
        .map_err(|e| e.to_string())?;
    const KIND: &[u8] = b"MIT-MAGIC-COOKIE-1";
    // for any computer, and any door
    let mut line = vec![0xff, 0xff, 0, 0, 0, 0];
    for part in [KIND, &secret] {
        line.extend((part.len() as u16).to_be_bytes());
        line.extend(part)
    }
    let word = dir.0.join("word");
    std::fs::write(&word, line).map_err(|e| e.to_string())?;
    let program = which("Xvfb").ok_or("Xvfb is not here")?;
    let mut server = Plain::new(program)
        .args([
            "-displayfd",
            "1",
            "-nolisten",
            "tcp",
            "-noreset",
            "-terminate",
            "-dpi",
            "96",
            "-screen",
            "0",
        ])
        .arg(format!("{w}x{h}x24"))
        .arg("-auth")
        .arg(&word)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Xvfb does not start: {e}"))?;
    // it says its number when it is ready, and nothing when it has failed
    let mut said = String::new();
    let mut out = server.stdout.take().expect("a pipe");
    let mut b = [0u8; 1];
    while out.read(&mut b).is_ok_and(|n| n == 1) && b[0] != b'\n' {
        said.push(b[0] as char)
    }
    let Ok(door) = said.trim().parse::<u32>() else {
        server.kill().ok();
        server.wait().ok();
        return Err("Xvfb does not start".into());
    };
    let reached = (|| {
        let s = UnixStream::connect(format!("/tmp/.X11-unix/X{door}")).map_err(bad)?;
        let (s, _) = DefaultStream::from_unix_stream(s).map_err(bad)?;
        RustConnection::connect_to_stream_with_auth_info(s, 0, KIND.to_vec(), secret.to_vec())
            .map_err(bad)
    })();
    match reached {
        Ok(x) => Ok(Screen {
            server,
            door,
            word,
            x,
            dir,
        }),
        Err(e) => {
            server.kill().ok();
            server.wait().ok();
            Err(e)
        }
    }
}
