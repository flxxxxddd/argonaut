//! The program around the window: it opens it, brings it back, and has one engine for all of its life.
use std::path::PathBuf;

use argonaut_platform::dirs::Dirs;
use argonaut_ui::{assets::Assets, look, look::Files, motion};
use gpui::{prelude::*, *};

use crate::{
    frame::LIGHTS_AT,
    host::Host,
    menus,
    page::Page,
    prefs::Kept,
    single::{self, Turn},
};

const SIZE: (f32, f32) = (1180., 820.);
const LEAST: (f32, f32) = (420., 460.);

struct Shown {
    host: Entity<Host>,
    window: Option<WindowHandle<Page>>,
    /// one is on its way
    comes: bool,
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

/// Until the window is closed. `words` stand in the field of a new chat then.
pub fn run(words: String) -> Result<(), String> {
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
        argonaut_ui::begin(files(&dirs), cx);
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
        cx.set_global(Shown {
            host,
            window: None,
            comes: false,
        });
        if cfg!(target_os = "macos") {
            menus::begin(cx)
        }
        show(cx, &words);
        if let Some(later) = later {
            cx.spawn(async move |cx| {
                while let Ok(words) = later.recv().await {
                    cx.update(|cx| show(cx, &words))
                }
            })
            .detach()
        }
    });
    Ok(())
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
                match window {
                    Ok(w) => now.window = Some(w),
                    Err(e) => {
                        eprintln!("argonaut: there is no window: {e:#}");
                        cx.quit()
                    }
                }
            })
        })
        .detach()
    }
    cx.activate(true)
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
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        cx.new(|cx| Page::new(host, window, cx))
    })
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
