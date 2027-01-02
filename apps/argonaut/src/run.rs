//! The program around the windows: it opens them, brings them back, and has one engine for all of its life.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use argonaut_client::Said;
use argonaut_platform::{anywhere, dirs::Dirs};
use argonaut_ui::{assets::Assets, look, look::Files, motion};
use gpui::{prelude::*, *};

use crate::{
    frame::LIGHTS_AT,
    host::Host,
    menus,
    page::Page,
    prefs::Kept,
    single::{self, Turn},
    small::{AROUND, Small, WIDE},
    stage::Free,
};

const SIZE: (f32, f32) = (1180., 820.);
const LEAST: (f32, f32) = (420., 460.);

/// What another start says when it wants the small window. Nobody begins a question like that.
const QUICK: &str = "\u{1}quick";
/// What was asked in the small window stands there for so long when it comes again.
const KEEPS: Duration = Duration::from_secs(120);
/// So long the program waits for the next question when the small window was the only one.
const WAITS: Duration = Duration::from_secs(600);

/// Something with the large window when it is there.
type Then = Box<dyn FnOnce(&mut Page, &mut Window, &mut Context<Page>)>;
struct Shown {
    host: Entity<Host>,
    window: Option<WindowHandle<Page>>,
    /// one is on its way
    comes: bool,
    then: Vec<Then>,
    small: Option<WindowHandle<Small>>,
    small_comes: bool,
    /// the screens in a window of their own
    free: Option<WindowHandle<Free>>,
    /// when the small one went
    left: Option<Instant>,
    /// the key that is heard in every program, and how it is written
    key: Option<anywhere::Key>,
    chord: String,
    waits: Option<Task<()>>,
}
impl Global for Shown {}

/// Where it reads how it looks. Beside a desktop shell that keeps its colours in these files it has the same ones.
fn files(dirs: &Dirs) -> Files {
    let state = dirs.state.parent().map(PathBuf::from).unwrap_or_default();
    Files {
        own: dirs.config.join("look.json"),
        palette: state.join("rice/look.json"),
        shell: state.join("quickshell-shell.json"),
    }
}

/// Until the window is closed. `words` stand in the field of a new chat then. `quick`: the small window comes, or goes.
pub fn run(words: String, quickly: bool) -> Result<(), String> {
    let words = if quickly { QUICK.into() } else { words };
    let dirs = Dirs::discover().map_err(|e| format!("there is no home folder: {e}"))?;
    let place = dirs.run.clone().unwrap_or(dirs.state.join("run"));
    let later = match single::take(&place, &words) {
        Ok(Turn::Told) => return Ok(()),
        Ok(Turn::First(later)) => Some(later),
        // it works without, only a second start opens a second window
        Err(e) => {
            eprintln!("argonaut: later starts are not heard: {e}");
            None
        }
    };
    let app = gpui_platform::application().with_assets(Assets);
    motion::start();
    // a click in the dock of a Mac, when the window was closed
    app.on_reopen(|cx| show(cx, ""));
    app.run(move |cx| {
        // we know better than the system when it is over: the small window comes and goes
        cx.set_quit_mode(QuitMode::Explicit);
        argonaut_ui::begin(files(&dirs), cx);
        menus::begin(cx);
        let kept = Kept::read(dirs.state.join("window.json"));
        let host = Host::start(kept, argonaut_client::engine(), cx);
        cx.on_app_quit({
            let host = host.clone();
            move |cx| {
                host.update(cx, |h, cx| {
                    h.save();
                    if let Err(e) = h.renew.update(cx, |r, _| r.put()) {
                        eprintln!("argonaut: the new version is not put in its place: {e}")
                    }
                });
                async {}
            }
        })
        .detach();
        cx.on_window_closed(closed).detach();
        cx.subscribe(&host, |_, said, cx| {
            // the large window hears this by itself
            if cx.global::<Shown>().window.is_some() {
                return;
            }
            match said {
                Said::Summon => show(cx, ""),
                Said::Visit(url) => cx.open_url(url),
                Said::Copied(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()))
                }
                _ => {}
            }
        })
        .detach();
        cx.observe(&host, |_, cx| listen(cx)).detach();
        cx.set_global(Shown {
            host,
            window: None,
            comes: false,
            then: vec![],
            small: None,
            small_comes: false,
            free: None,
            left: None,
            key: None,
            chord: String::new(),
            waits: None,
        });
        listen(cx);
        asked(cx, &words);
        if let Some(later) = later {
            cx.spawn(async move |cx| {
                while let Ok(words) = later.recv().await {
                    cx.update(|cx| asked(cx, &words))
                }
            })
            .detach()
        }
    });
    Ok(())
}
/// What a start wants.
fn asked(cx: &mut App, words: &str) {
    match words {
        QUICK => quick(cx),
        words => show(cx, words),
    }
}
/// The key that is heard in every program is the one that was chosen.
fn listen(cx: &mut App) {
    if !anywhere::HEARS {
        return;
    }
    let now = cx.global::<Shown>();
    let host = now.host.clone();
    let chord = host.read(cx).keys.of("small").first().copied();
    let chord = chord.unwrap_or_default().to_owned();
    if cx.global::<Shown>().chord == chord {
        return;
    }
    // the last one is given back before
    let now = cx.global_mut::<Shown>();
    now.key = None;
    now.chord = chord.clone();
    let mut why = String::new();
    if !chord.is_empty() {
        let (tell, hear) = async_channel::unbounded();
        let heard = move || {
            tell.try_send(()).ok();
        };
        match anywhere::Key::new(&chord, heard) {
            Ok(key) => {
                now.key = Some(key);
                // it ends with the key
                cx.spawn(async move |cx| {
                    while hear.recv().await.is_ok() {
                        cx.update(quick)
                    }
                })
                .detach()
            }
            Err(e) => why = e,
        }
    }
    host.update(cx, |h, cx| {
        h.deaf = why;
        cx.notify()
    })
}
/// A window has gone. The program ends with the large one where that is usual. After the small one it waits for the next
/// question: one that works is not ended, and the next one is there at once.
fn closed(cx: &mut App, id: WindowId) {
    let now = cx.global_mut::<Shown>();
    let large = now.window.is_some_and(|w| w.window_id() == id);
    if large {
        now.window = None;
    } else if now.small.is_some_and(|w| w.window_id() == id) {
        now.small = None;
    } else if now.free.is_some_and(|w| w.window_id() == id) {
        now.free = None;
        let host = now.host.clone();
        host.update(cx, |h, cx| {
            h.with_desk(cx, |d| {
                // it was closed, and not put back beside the chat
                if d.stage.free {
                    let whose = d.stage.whose.clone();
                    d.stage.lower(&whose)
                }
            })
        })
    }
    let now = cx.global::<Shown>();
    let more = now.comes || now.small_comes;
    if large {
        let host = now.host.clone();
        host.update(cx, |h, cx| h.with_desk(cx, |d| d.watch(false)));
    }
    if cfg!(target_os = "macos") || more || !cx.windows().is_empty() {
        return;
    }
    if large {
        return cx.quit();
    }
    let waits = cx.spawn(async move |cx| {
        let mut since = Instant::now();
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            let ends = cx.update(|cx| {
                let now = cx.global::<Shown>();
                let works = now.host.read(cx).desk.chats.iter().any(|c| c.busy);
                if works || !cx.windows().is_empty() {
                    since = Instant::now()
                }
                since.elapsed() > WAITS
            });
            if ends {
                return cx.update(|cx| cx.quit());
            }
        }
    });
    cx.global_mut::<Shown>().waits = Some(waits)
}
/// The window comes to the front, or there is a new one.
fn show(cx: &mut App, words: &str) {
    let now = cx.global::<Shown>();
    let (host, window, comes) = (now.host.clone(), now.window, now.comes);
    if !words.trim().is_empty() {
        host.update(cx, |h, cx| {
            h.with_desk(cx, |d| {
                d.fresh();
                let front = d.front;
                d.with(front, |t, _, now| t.write(words.trim(), now))
            })
        });
    }
    let there = window.is_some_and(|w| w.update(cx, |_, w, _| w.activate_window()).is_ok());
    if !there && !comes {
        cx.global_mut::<Shown>().comes = true;
        let window = open(host, cx);
        cx.spawn(async move |cx| {
            let window = window.await;
            cx.update(|cx| {
                let now = cx.global_mut::<Shown>();
                now.comes = false;
                now.waits = None;
                match window {
                    Ok(w) => {
                        now.window = Some(w);
                        then(cx)
                    }
                    Err(e) => {
                        eprintln!("argonaut: there is no window: {e:#}");
                        cx.quit()
                    }
                }
            })
        })
        .detach()
    }
    then(cx);
    cx.activate(true)
}
/// What was waiting for the large window.
fn then(cx: &mut App) {
    let now = cx.global_mut::<Shown>();
    let Some(window) = now.window else { return };
    for f in std::mem::take(&mut now.then) {
        window
            .update(cx, |p, w, cx| {
                // it may be about a chat that has come just now
                p.follow(w, cx);
                f(p, w, cx)
            })
            .ok();
    }
}

// ── the screens of a chat in a window of their own ──
pub fn set_free(host: Entity<Host>, page: WeakEntity<Page>, cx: &mut App) {
    if !cx.has_global::<Shown>() {
        return;
    }
    if let Some(w) = cx.global::<Shown>().free
        && w.update(cx, |_, w, _| w.activate_window()).is_ok()
    {
        return;
    }
    host.update(cx, |h, cx| h.with_desk(cx, |d| d.stage.free = true));
    let size = size(px(1060.), px(820.));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        titlebar: Some(TitlebarOptions {
            title: Some("Argonaut".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(LIGHTS_AT.0), px(LIGHTS_AT.1))),
        }),
        app_owns_titlebar_drag: true,
        window_background: behind(look(cx).glass),
        app_id: Some("cloud.cyka.argonaut.screens".into()),
        window_min_size: Some(gpui::size(px(LEAST.0), px(LEAST.1))),
        window_decorations: Some(edge()),
        ..paced()
    };
    let (h, p) = (host.clone(), page);
    let window = cx.open_window(options, move |window, cx| {
        cx.new(|cx| Free::new(h, p, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = window.await;
        cx.update(|cx| match window {
            Ok(w) => cx.global_mut::<Shown>().free = Some(w),
            Err(e) => {
                eprintln!("argonaut: there is no window for the screens: {e:#}");
                host.update(cx, |h, cx| h.with_desk(cx, |d| d.stage.free = false))
            }
        })
    })
    .detach()
}
/// Something with the page of the large window, from another one.
pub fn there(cx: &mut App, f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static) {
    if !cx.has_global::<Shown>() {
        return;
    }
    cx.defer(move |cx| {
        cx.global_mut::<Shown>().then.push(Box::new(f));
        show(cx, "")
    })
}

// ── the small window ──
/// It comes, or goes when it is there.
pub fn quick(cx: &mut App) {
    if !cx.has_global::<Shown>() {
        return;
    }
    let now = cx.global::<Shown>();
    if now.small_comes {
        return;
    }
    let goes = now.small.is_some_and(|w| {
        let leaves = |s: &mut Small, w: &mut Window, cx: &mut Context<Small>| {
            let open = s.is_open();
            s.leave(w, cx);
            open
        };
        w.update(cx, leaves).unwrap_or(false)
    });
    if goes {
        return;
    }
    let now = cx.global_mut::<Shown>();
    now.small_comes = true;
    now.waits = None;
    let (host, left) = (now.host.clone(), now.left);
    let long = left.is_none_or(|at| at.elapsed() > KEEPS);
    let id = host.update(cx, |h, cx| {
        h.with_desk(cx, |d| {
            // an answer that nobody has seen yet is not put away
            let unseen = d.small().is_some_and(|t| d.done.contains(&t.current));
            d.small_opens(long && !unseen)
        })
    });
    cx.spawn(async move |cx| {
        let mut window = Err(anyhow::anyhow!("nobody shows it"));
        for (over, options) in cx.update(|cx| ways(cx)) {
            let host = host.clone();
            let task = cx.update(|cx| {
                cx.open_window(options, move |window, cx| {
                    #[cfg(target_os = "macos")]
                    crate::bare::bare(window, cx);
                    cx.new(|cx| Small::new(host, id, over, window, cx))
                })
            });
            window = task.await;
            if window.is_ok() {
                break;
            }
        }
        cx.update(|cx| {
            let now = cx.global_mut::<Shown>();
            now.small_comes = false;
            match window {
                Ok(w) => now.small = Some(w),
                Err(e) => {
                    eprintln!("argonaut: there is no small window: {e:#}");
                    host.update(cx, |h, cx| h.with_desk(cx, |d| d.small_goes()));
                    if cx.windows().is_empty() {
                        show(cx, "")
                    }
                }
            }
        })
    })
    .detach()
}
/// The small window has begun to go.
pub fn left(cx: &mut App) {
    if cx.has_global::<Shown>() {
        cx.global_mut::<Shown>().left = Some(Instant::now())
    }
}
/// The chat of the small window goes over into the large one, and this is done there.
pub fn over(cx: &mut App, f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static) {
    if !cx.has_global::<Shown>() {
        return;
    }
    // whoever asks for it is in the small window, and is done first
    cx.defer(move |cx| {
        let now = cx.global_mut::<Shown>();
        now.then.push(Box::new(f));
        let (host, small) = (now.host.clone(), now.small);
        host.update(cx, |h, cx| h.with_desk(cx, |d| d.small_over()));
        if let Some(w) = small {
            w.update(cx, |s, w, cx| s.leave(w, cx)).ok();
        }
        show(cx, "")
    })
}
/// How the small window can be shown, the best way first. `true`: it lies over all of the screen, so a click beside it is
/// heard too.
fn ways(cx: &App) -> Vec<(bool, WindowOptions)> {
    let zoom = look(cx).zoom;
    let screen = anywhere::screen().and_then(|id| {
        let is = |d: &std::rc::Rc<dyn PlatformDisplay>| u64::from(d.id()) == id;
        cx.displays().into_iter().find(is)
    });
    let screen = screen.or_else(|| cx.primary_display());
    let all = screen
        .as_ref()
        .map_or(size(px(1280.), px(800.)), |s| s.bounds().size);
    let wide = ((WIDE + 2. * AROUND) * zoom).min(f32::from(all.width));
    let high = (760. * zoom).min(f32::from(all.height) * 0.78);
    let top = (f32::from(all.height) * 0.19 - AROUND * zoom).max(0.);
    let at = point(px((f32::from(all.width) - wide) / 2.), px(top));
    let plain = |kind: WindowKind| WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            at,
            size(px(wide), px(high)),
        ))),
        titlebar: None,
        kind,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: screen.as_ref().map(|s| s.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("cloud.cyka.argonaut.quick".into()),
        window_decorations: Some(WindowDecorations::Client),
        ..paced()
    };
    #[cfg(target_os = "linux")]
    {
        use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty());
        if !wayland {
            // of these a desktop with tiles leaves the place to us
            let kind = match cx.active_window() {
                Some(_) => WindowKind::Floating,
                None => WindowKind::Dialog,
            };
            return vec![(false, plain(kind))];
        }
        let layer = WindowKind::LayerShell(LayerShellOptions {
            namespace: "argonaut-quick".into(),
            layer: Layer::Overlay,
            anchor: Anchor::all(),
            // under the bars too, so the middle is that of the screen
            exclusive_zone: Some(px(-1.)),
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            ..Default::default()
        });
        let over = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::default())),
            // the desktop knows which screen one looks at
            display_id: None,
            ..plain(layer)
        };
        vec![(true, over), (false, plain(WindowKind::Normal))]
    }
    #[cfg(not(target_os = "linux"))]
    vec![(false, plain(WindowKind::PopUp))]
}
fn open(host: Entity<Host>, cx: &mut App) -> Task<anyhow::Result<WindowHandle<Page>>> {
    let (wide, high) = host.read(cx).prefs().size.unwrap_or(SIZE);
    let size = size(px(wide.max(LEAST.0)), px(high.max(LEAST.1)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        titlebar: Some(TitlebarOptions {
            title: Some("Argonaut".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(LIGHTS_AT.0), px(LIGHTS_AT.1))),
        }),
        app_owns_titlebar_drag: true,
        window_background: behind(look(cx).glass),
        app_id: Some("cloud.cyka.argonaut".into()),
        window_min_size: Some(gpui::size(px(LEAST.0), px(LEAST.1))),
        window_decorations: Some(edge()),
        ..paced()
    };
    cx.open_window(options, |window, cx| {
        cx.new(|cx| Page::new(host, window, cx))
    })
}
/// How many frames there are is decided by what moves, see `pulse`. gpui would take every other one from a window one only
/// looks at, and on Linux not evenly: who watches an agent work has the keyboard in another program.
fn paced() -> WindowOptions {
    let linux = cfg!(target_os = "linux");
    WindowOptions {
        inactive_frame_interval: (!linux).then_some(Duration::from_micros(16_667)),
        low_power_frame_interval: (!linux).then_some(Duration::from_micros(33_333)),
        ..Default::default()
    }
}
/// A desktop that draws the edge itself is let do so. `ARGONAUT_FRAME=own` is for one that says so and does not.
fn edge() -> WindowDecorations {
    match std::env::var("ARGONAUT_FRAME").as_deref() {
        Ok("own") => WindowDecorations::Client,
        _ => WindowDecorations::Server,
    }
}
/// What one sees through the window.
pub fn behind(glass: bool) -> WindowBackgroundAppearance {
    match glass {
        true => WindowBackgroundAppearance::Blurred,
        false if cfg!(target_os = "macos") => WindowBackgroundAppearance::Opaque,
        // where we draw the corners, there is something behind them
        false => WindowBackgroundAppearance::Transparent,
    }
}
