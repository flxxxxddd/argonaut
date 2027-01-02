//! A window of a Mac without a frame. gpui gives every one of them a title, also when it is not seen, and macOS then
//! draws a rim and a shadow around the whole of it, with all that is empty around our sheet.
use gpui::{App, Window};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSView, NSWindow, NSWindowStyleMask};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn native(window: &Window) -> Option<(Retained<NSWindow>, Retained<NSView>)> {
    MainThreadMarker::new()?;
    let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
        return None;
    };
    // Safety: gpui gives the view of a window that is there, and this is the thread it belongs to.
    let view = unsafe { Retained::retain(h.ns_view.as_ptr().cast::<NSView>()) }?;
    Some((view.window()?, view))
}
/// To be called when the window is new. It is seen a moment later.
pub fn bare(window: &Window, cx: &App) {
    let Some((w, view)) = native(window) else {
        return;
    };
    w.setHasShadow(false);
    w.setAlphaValue(0.);
    // gpui hears of a new size while this is done, and it listens only when nobody else is at work
    cx.spawn(async move |_| {
        w.setStyleMask(w.styleMask().difference(NSWindowStyleMask::Titled));
        w.setHasShadow(false);
        w.setAlphaValue(1.);
        // the keyboard is taken from a window that changes like that
        w.makeKeyAndOrderFront(None);
        w.makeFirstResponder(Some(&view));
    })
    .detach()
}
