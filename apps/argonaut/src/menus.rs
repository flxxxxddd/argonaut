//! The menu at the top of a Mac. Every line of it is a key that is pressed, so a key and its line are never two things.
use gpui::*;

/// Presses a key in the window in front.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = argonaut, no_json)]
struct Press {
    keys: &'static str,
}
actions!(argonaut, [Quit, Hide, HideOthers, ShowAll, Minimize, Zoom]);

fn press(name: &'static str, keys: &'static str) -> MenuItem {
    MenuItem::action(name, Press { keys })
}
fn line() -> MenuItem {
    MenuItem::separator()
}
/// `keys` of the lines that are only shown there: the window hears the keys themselves.
const SHOWN: [&str; 14] = [
    "cmd-,",
    "cmd-n",
    "cmd-shift-n",
    "cmd-w",
    "cmd-z",
    "cmd-shift-z",
    "cmd-x",
    "cmd-c",
    "cmd-v",
    "cmd-a",
    "cmd-b",
    "cmd-f",
    "ctrl-tab",
    "alt-v",
];

pub fn begin(cx: &mut App) {
    let here = |cx: &mut App, f: fn(&mut Window)| {
        if let Some(w) = cx.active_window() {
            w.update(cx, |_, w, _| f(w)).ok();
        }
    };
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(move |_: &Minimize, cx| here(cx, |w| w.minimize_window()));
    cx.on_action(move |_: &Zoom, cx| here(cx, |w| w.zoom_window()));
    cx.on_action(|p: &Press, cx| {
        let keys = p.keys;
        // the window is busy with the menu until this is over
        cx.defer(move |cx| {
            let key = Keystroke::parse(keys).ok();
            if let Some((w, k)) = cx.active_window().zip(key) {
                w.update(cx, |_, w, cx| w.dispatch_keystroke(k, cx)).ok();
            }
        })
    });
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    // a place that is nowhere: the menu writes the key beside its line, and nobody takes it from the window
    cx.bind_keys(SHOWN.map(|k| KeyBinding::new(k, Press { keys: k }, Some("Menu"))));
    cx.set_menus([
        Menu::new("Argonaut").items([
            press("Settings…", "cmd-,"),
            line(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            line(),
            MenuItem::action("Hide Argonaut", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            line(),
            MenuItem::action("Quit Argonaut", Quit),
        ]),
        Menu::new("Chat").items([
            press("New Chat", "cmd-n"),
            press("One More Beside It", "cmd-shift-n"),
            press("Next Chat That Is Open", "ctrl-tab"),
            press("Close", "cmd-w"),
            line(),
            press("Speak", "alt-v"),
        ]),
        Menu::new("Edit").items([
            press("Undo", "cmd-z"),
            press("Redo", "cmd-shift-z"),
            line(),
            press("Cut", "cmd-x"),
            press("Copy", "cmd-c"),
            press("Paste", "cmd-v"),
            press("Select All", "cmd-a"),
        ]),
        Menu::new("View").items([
            press("List of Chats", "cmd-b"),
            press("Find a Chat", "cmd-f"),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
    ]);
}
