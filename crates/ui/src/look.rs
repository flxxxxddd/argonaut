//! The colours and the surfaces. From the strongest to the weakest: what the user has chosen for this window,
//! the palette a desktop shell has made from its wallpaper, and our own for light and dark
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use gpui::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// what the user may choose; nothing said means as the desktop has it
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// "light" or "dark"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// the window is seen through a little
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass: Option<bool>,
    /// 0 for no movement at all, 1 as it is meant, 2 for half as fast
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f32>,
}

/// where all of it is read
#[derive(Clone, Debug, Default)]
pub struct Files {
    pub own: PathBuf,
    /// the palette of a desktop shell, and its settings
    pub palette: PathBuf,
    pub shell: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Look {
    pub choice: Choice,
    pub dark: bool,
    pub glass: bool,
    pub radius: f32,
    pub speed: f32,
    pub zoom: f32,
    pub bg: Hsla,
    pub bg_alt: Hsla,
    pub fg: Hsla,
    pub accent: Hsla,
    pub accent_fg: Hsla,
    pub outline: Hsla,
    pub muted: Hsla,
    pub danger: Hsla,
    pub danger_ink: Hsla,
    /// plan mode: warm in every palette, so it is not taken for the accent
    pub amber: Hsla,
    pub amber_ink: Hsla,
    /// surfaces: the window, a card on it, a control on the card, a field, what hangs above all
    pub panel: Hsla,
    pub card: Hsla,
    pub control: Hsla,
    pub field: Hsla,
    pub float: Hsla,
    pub line: Hsla,
    pub border: Hsla,
    pub ui: SharedString,
    pub mono: SharedString,
}

impl Global for Look {}

struct System {
    files: Files,
    dark: bool,
    ui: SharedString,
    mono: SharedString,
}
impl Global for System {}

const UI: [&str; 5] = [
    "Vela Sans",
    "Inter",
    "SF Pro Text",
    "Noto Sans",
    "DejaVu Sans",
];
const MONO: [&str; 9] = [
    "JetBrainsMono Nerd Font",
    "JetBrains Mono",
    "SF Mono",
    "Menlo",
    "Cascadia Mono",
    "Noto Sans Mono",
    "Ubuntu Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

fn is_dark(a: WindowAppearance) -> bool {
    matches!(a, WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

pub(crate) fn begin(files: Files, cx: &mut App) {
    let have = cx.text_system().all_font_names();
    let first = |list: &[&'static str]| -> SharedString {
        list.iter()
            .find(|n| have.iter().any(|h| h == *n))
            .unwrap_or(&list[0])
            .to_string()
            .into()
    };
    cx.set_global(System {
        files: files.clone(),
        dark: is_dark(cx.window_appearance()),
        ui: first(&UI),
        mono: first(&MONO),
    });
    reload(cx);
    // three small files, looked at once in a second: no watcher, no thread
    cx.spawn(async move |cx| {
        let stamp = |f: &Files| -> [Option<SystemTime>; 3] {
            [&f.own, &f.palette, &f.shell].map(|p| p.metadata().and_then(|m| m.modified()).ok())
        };
        let mut was = stamp(&files);
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let now = stamp(&files);
            if now != was {
                was = now;
                cx.update(reload)
            }
        }
    })
    .detach();
}

/// a window follows the desktop between light and dark
pub fn follow<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> Subscription {
    cx.observe_window_appearance(window, |_, w, cx| {
        let dark = is_dark(w.appearance());
        cx.global_mut::<System>().dark = dark;
        reload(cx)
    })
}

pub fn reload(cx: &mut App) {
    let s = cx.global::<System>();
    let json = |p: &PathBuf| {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or(Value::Null)
    };
    let choice = serde_json::from_value(json(&s.files.own)).unwrap_or_default();
    let mut look = Look::from(
        choice,
        &json(&s.files.palette),
        &json(&s.files.shell),
        s.dark,
    );
    (look.ui, look.mono) = (s.ui.clone(), s.mono.clone());
    cx.set_global(look);
}

/// the choice of the user, kept from now on
pub fn choose(change: impl FnOnce(&mut Choice), cx: &mut App) -> std::io::Result<()> {
    let mut choice = cx.global::<Look>().choice.clone();
    change(&mut choice);
    let path = cx.global::<System>().files.own.clone();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?
    }
    let new = path.with_extension("new");
    std::fs::write(&new, serde_json::to_vec_pretty(&choice).unwrap_or_default())?;
    std::fs::rename(&new, &path)?;
    reload(cx);
    Ok(())
}

pub fn hex(s: &str) -> Option<Hsla> {
    Rgba::try_from(s).ok().map(Hsla::from)
}

/// a layer of `over` on `base`
pub fn tint(base: Hsla, over: Hsla) -> Hsla {
    let (b, o) = (Rgba::from(base), Rgba::from(over));
    if o.a <= 0. {
        return base;
    }
    let k = o.a;
    Rgba {
        r: o.r * k + b.r * (1. - k),
        g: o.g * k + b.g * (1. - k),
        b: o.b * k + b.b * (1. - k),
        a: k + b.a * (1. - k),
    }
    .into()
}

/// from one colour to another
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
    .into()
}

/// brighter by a factor, as far as there is room
pub fn lighter(c: Hsla, k: f32) -> Hsla {
    let c = Rgba::from(c);
    let top = c.r.max(c.g).max(c.b);
    let k = if top > 0. { k.min(1. / top) } else { k };
    Rgba {
        r: c.r * k,
        g: c.g * k,
        b: c.b * k,
        a: c.a,
    }
    .into()
}

pub fn faint(c: Hsla, k: f32) -> Hsla {
    c.alpha(c.a * k.clamp(0., 1.))
}

impl Look {
    pub fn from(choice: Choice, palette: &Value, shell: &Value, system_dark: bool) -> Look {
        let mode = choice.mode.as_deref().or(palette["mode"].as_str());
        let dark = mode.map_or(system_dark, |m| m != "light");
        // the palette for this mode; one that is only for the other does not fit
        let same = palette["mode"]
            .as_str()
            .is_none_or(|m| (m != "light") == dark);
        let both = &palette["both"][if dark { "dark" } else { "light" }];
        let colors = if both.is_object() {
            both
        } else if same {
            &palette["colors"]
        } else {
            &Value::Null
        };
        let c = |name: &str, by_dark: &str, by_light: &str| {
            colors[name]
                .as_str()
                .and_then(hex)
                .or_else(|| hex(if dark { by_dark } else { by_light }))
                .unwrap()
        };
        let glass = choice.glass.or(shell["glass"].as_bool()).unwrap_or(false);
        let borders = shell["borders"].as_bool().unwrap_or(true);
        let opacity = shell["opacity"].as_f64().unwrap_or(1.) as f32;
        let (bg, bg_alt, fg) = (
            c("bg", "#131219", "#f8f7fd"),
            c("bgAlt", "#211f2c", "#eae7f6"),
            c("fg", "#e9e6f5", "#211e33"),
        );
        let own = choice.accent.as_deref().and_then(hex);
        let accent = own.unwrap_or_else(|| c("accent", "#b3aaf9", "#5a4bc2"));
        let accent_fg = match own {
            // readable on whatever was chosen
            Some(a) if a.l > 0.6 => hex("#201215").unwrap(),
            Some(_) => white(),
            None => c("accentFg", "#1c1638", "#ffffff"),
        };
        let muted = c("muted", "#a5a0bd", "#6b6684");
        Look {
            dark,
            glass,
            radius: shell["radius"].as_f64().unwrap_or(28.) as f32,
            speed: choice
                .speed
                .or(shell["speed"].as_f64().map(|s| s as f32))
                .unwrap_or(1.)
                .clamp(0., 3.),
            zoom: choice.zoom.unwrap_or(1.).clamp(0.7, 2.),
            bg,
            bg_alt,
            fg,
            accent,
            accent_fg,
            outline: c("outline", "#6d6791", "#b6b0d2"),
            muted: if glass { lighter(muted, 1.12) } else { muted },
            danger: c("danger", "#ff6d66", "#c4231d"),
            danger_ink: hex(if dark { "#2b0503" } else { "#ffffff" }).unwrap(),
            amber: hex(if dark { "#ffb547" } else { "#a85600" }).unwrap(),
            amber_ink: hex(if dark { "#2a1b00" } else { "#ffffff" }).unwrap(),
            panel: bg.alpha(match (glass, dark) {
                (true, true) => 0.62,
                (true, false) => 0.8,
                _ => opacity,
            }),
            card: if glass { fg.alpha(0.085) } else { bg_alt },
            control: if glass {
                fg.alpha(0.12)
            } else {
                tint(bg_alt, fg.alpha(0.055))
            },
            field: if glass { bg.alpha(0.55) } else { bg },
            float: tint(bg, accent.alpha(0.05)).alpha(if glass { 0.97 } else { 1. }),
            line: fg.alpha(0.07),
            border: if !borders {
                fg.alpha(0.07)
            } else if glass {
                fg.alpha(0.24)
            } else {
                accent.alpha(0.45)
            },
            ui: UI[0].into(),
            mono: MONO[0].into(),
            choice,
        }
    }

    /// a corner of something smaller goes along with the setting: 20 stays 20 at 28
    pub fn round(&self, n: f32) -> f32 {
        n * self.radius / 28.
    }

    /// what a page thins out into. Behind glass nobody knows what is there, so it is a shade and not all of it
    pub fn under(&self, c: Hsla) -> Hsla {
        if c.a < 1. {
            c.alpha(0.86f32.max(c.a))
        } else {
            c
        }
    }
    /// the back of a card that waits above the composer
    pub fn waiting(&self, dye: Hsla) -> Hsla {
        if self.glass {
            tint(self.bg, dye.alpha(0.08)).alpha(0.72)
        } else {
            tint(self.bg, self.bg_alt.alpha(0.7))
        }
    }
    /// the shadow of what hangs above the page
    pub fn shadow(&self) -> Vec<BoxShadow> {
        let k = if self.dark { 0.5 } else { 0.2 };
        vec![BoxShadow {
            color: black().alpha(k),
            offset: point(px(0.), px(14.)),
            blur_radius: px(23.),
            spread_radius: px(0.),
            inset: false,
        }]
    }

    /// more of it shows through at the top
    pub fn back(&self, window: &Window) -> WindowBackgroundAppearance {
        let _ = window;
        if self.glass || self.panel.a < 1. {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::json;

    #[test]
    fn who_says_what_it_looks_like() {
        let no = Value::Null;
        let none = Choice::default;
        // nobody says anything: our own colours, the mode of the desktop, and a window that is not seen through
        let d = Look::from(none(), &no, &no, true);
        let l = Look::from(none(), &no, &no, false);
        assert!(d.dark && !l.dark && !d.glass && d.panel.a == 1. && d.bg.l < 0.2 && l.bg.l > 0.9);
        // a shell: its palette, its mode, its glass
        let look = json!({ "mode": "light", "colors": { "accent": "#0000ff" } });
        let t = Look::from(none(), &look, &json!({ "radius": 14, "glass": true }), true);
        assert!(!t.dark && t.glass && t.round(20.) == 10.);
        assert!((t.accent.h * 360. - 240.).abs() < 1.);
        // the user is stronger than both
        let own = Choice {
            mode: Some("dark".into()),
            glass: Some(false),
            speed: Some(0.),
            ..none()
        };
        let t = Look::from(own, &look, &json!({ "glass": true }), false);
        assert!(t.dark && !t.glass && t.speed == 0. && (t.accent.h * 360. - 247.).abs() < 5.);
    }

    #[test]
    fn colours_lie_on_each_other() {
        let c = tint(hsla(0., 0., 0., 1.), hsla(0., 0., 1., 0.5));
        assert!((c.l - 0.5).abs() < 0.01 && c.a == 1.);
        assert!(lighter(hsla(0., 0., 1., 1.), 1.5).l <= 1.);
        assert!((mix(black(), white(), 0.25).l - 0.25).abs() < 0.01);
    }
}
