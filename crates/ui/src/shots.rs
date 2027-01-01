//! A window that is drawn into pictures, without a screen and at a time that is made by hand
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui::*;

use crate::look::Files;
use crate::{assets, motion};

pub struct Shots {
    pub cx: HeadlessAppContext,
    window: Option<AnyWindowHandle>,
    now: Duration,
}

impl Shots {
    /// `files`: where the look is read, nothing for our own colours
    pub fn new(files: Files) -> Shots {
        #[cfg(not(target_os = "macos"))]
        let text = gpui_renderer_wgpu::CosmicTextSystem::new("DejaVu Sans");
        #[cfg(target_os = "macos")]
        let text = gpui_platform_apple::AppleTextSystem::new();
        let mut cx =
            HeadlessAppContext::with_platform(Arc::new(text), Arc::new(assets::Assets), || {
                gpui_platform::current_headless_renderer()
            });
        cx.allow_parking();
        motion::hold(Duration::ZERO);
        cx.update(|cx| crate::begin(files, cx));
        Shots {
            cx,
            window: None,
            now: Duration::ZERO,
        }
    }
    pub fn open<V: Render + 'static>(
        &mut self,
        wide: f32,
        high: f32,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> WindowHandle<V> {
        let w = self
            .cx
            .open_window(size(px(wide), px(high)), build)
            .expect("no window");
        self.window = Some(w.into());
        w
    }
    pub fn window(&self) -> AnyWindowHandle {
        self.window.expect("no window")
    }
    /// time goes on in frames
    pub fn wait(&mut self, ms: u64) {
        let end = self.now + Duration::from_millis(ms);
        while self.now < end {
            let step = (end - self.now).min(Duration::from_millis(16));
            self.now += step;
            motion::hold(self.now);
            self.cx.advance_clock(step);
            self.cx.run_until_parked();
            self.draw();
        }
    }
    /// The next frame, and how long it has taken. A clock that rings draws the window as well, so it goes on after
    /// that and is not counted.
    pub fn frame(&mut self) -> Duration {
        let step = Duration::from_millis(16);
        self.now += step;
        motion::hold(self.now);
        let at = std::time::Instant::now();
        self.draw();
        let took = at.elapsed();
        self.cx.advance_clock(step);
        self.cx.run_until_parked();
        took
    }
    pub fn draw(&mut self) {
        let w = self.window.expect("no window");
        self.cx
            .update_window(w, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            })
            .expect("not drawn");
    }
    pub fn save(&mut self, path: impl AsRef<Path>) {
        self.picture().save(path).expect("not saved");
    }
    pub fn picture(&mut self) -> image::RgbaImage {
        self.draw();
        let w = self.window.expect("no window");
        self.cx.capture_screenshot(w).expect("no picture")
    }
    /// types a letter, whatever key it is on
    pub fn text(&mut self, c: char) {
        let key = if c == ' ' {
            "space".into()
        } else {
            c.to_string()
        };
        let k = Keystroke {
            key,
            key_char: Some(c.into()),
            ..Default::default()
        };
        let w = self.window.expect("no window");
        self.cx
            .update_window(w, |_, w, cx| {
                w.dispatch_keystroke(k, cx);
            })
            .expect("no window");
        self.cx.run_until_parked();
        self.draw()
    }
    pub fn event(&mut self, e: impl InputEvent) {
        let w = self.window.expect("no window");
        self.cx
            .update_window(w, |_, w, cx| {
                w.dispatch_event(e.to_platform_input(), cx);
            })
            .expect("no window");
        self.cx.run_until_parked();
        self.draw();
    }
    pub fn point(&mut self, x: f32, y: f32) {
        self.event(MouseMoveEvent {
            position: point(px(x), px(y)),
            ..Default::default()
        })
    }
    /// Turns the wheel over a place, down with a negative `by`.
    pub fn scroll(&mut self, x: f32, y: f32, by: f32) {
        self.event(ScrollEvent {
            position: point(px(x), px(y)),
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            ..Default::default()
        })
    }
    pub fn press(&mut self, x: f32, y: f32) {
        self.point(x, y);
        self.event(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            click_count: 1,
            ..Default::default()
        })
    }
    /// the pointer moves with the button held down
    pub fn drag(&mut self, x: f32, y: f32) {
        self.event(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        })
    }
    pub fn release(&mut self, x: f32, y: f32) {
        self.event(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            click_count: 1,
            ..Default::default()
        })
    }
    pub fn click(&mut self, x: f32, y: f32) {
        self.press(x, y);
        self.release(x, y)
    }
    pub fn keys(&mut self, keys: &'static str) {
        let w = self.window.expect("no window");
        for k in keys.split(' ') {
            let k = Keystroke::parse(k).unwrap_or_else(|_| panic!("no such key"));
            self.cx
                .update_window(w, |_, w, cx| {
                    w.dispatch_keystroke(k, cx);
                })
                .expect("no window");
            self.cx.run_until_parked();
        }
        self.draw()
    }
}
