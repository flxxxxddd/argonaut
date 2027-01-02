//! The menu at the top of a Mac. What the page does is called by the same names as in its shortcuts, and the keys beside
//! the lines are the ones that count now.
use std::rc::Rc;

use argonaut_client::keys::{Keys, caps};
use gpui::*;

use crate::page::Page;

/// Presses a key in the window in front.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = argonaut, no_json)]
struct Press {
    keys: &'static str,
}
/// Something of the page. The keys are a part of it: with other ones it is another line of the menu.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = argonaut, no_json)]
struct Do {
    id: &'static str,
    keys: SharedString,
}
actions!(
    argonaut,
    [
        /// Of a Mac, and only closes the small window when that one is in front.
        Quit
    ]
);
actions!(argonaut, [Hide, HideOthers, ShowAll, Minimize, Zoom]);

fn line() -> MenuItem {
    MenuItem::separator()
}
const MAC: bool = cfg!(target_os = "macos");
/// `keys` of the lines that are only shown there: the window hears the keys themselves.
const TEXT: [(&str, &str); 6] = [
    ("Undo", "cmd-z"),
    ("Redo", "cmd-shift-z"),
    ("Cut", "cmd-x"),
    ("Copy", "cmd-c"),
    ("Paste", "cmd-v"),
    ("Select All", "cmd-a"),
];
/// The way the system writes them.
fn native(chord: &str) -> String {
    let all: Vec<_> = caps(chord)
        .into_iter()
        .map(|k| if k == "main" { "cmd" } else { k })
        .collect();
    all.join("-")
}

pub fn begin(cx: &mut App) {
    if !MAC {
        return;
    }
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
    // the window is busy with the menu until this is over
    cx.on_action(|p: &Press, cx| {
        let keys = p.keys;
        cx.defer(move |cx| {
            let key = Keystroke::parse(keys).ok();
            if let Some((w, k)) = cx.active_window().zip(key) {
                w.update(cx, |_, w, cx| w.dispatch_keystroke(k, cx)).ok();
            }
        })
    });
    cx.on_action(|d: &Do, cx| {
        let id = d.id;
        if id == "small" {
            return cx.defer(crate::run::quick);
        }
        cx.defer(move |cx| {
            let page = cx.active_window().and_then(|w| w.downcast::<Page>());
            if let Some(page) = page {
                page.update(cx, |p, w, cx| p.does(id, "", w, cx)).ok();
            }
        })
    });
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.bind_keys(TEXT.map(|(_, k)| KeyBinding::new(k, Press { keys: k }, Some("Menu"))));
}
/// The menu with these keys.
pub fn show(keys: &Keys, cx: &mut App) {
    if !MAC {
        return;
    }
    let nowhere = KeyBindingContextPredicate::parse("Menu").ok().map(Rc::new);
    let mut bound = vec![];
    let mut does = |name: &'static str, id: &'static str| {
        let chord: SharedString = keys
            .of(id)
            .first()
            .map(|k| native(k))
            .unwrap_or_default()
            .into();
        let it = Do {
            id,
            keys: chord.clone(),
        };
        // a place that is nowhere: the menu writes the key beside its line, and nobody takes it from the window
        if let Ok(k) = KeyBinding::load(
            &chord,
            Box::new(it.clone()),
            nowhere.clone(),
            false,
            None,
            cx,
        ) {
            bound.push(k)
        }
        MenuItem::action(name, it)
    };
    let menus = [
        Menu::new("Argonaut").items([
            does("Settings…", "settings"),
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
            does("New Chat", "new"),
            does("One More Beside It", "beside"),
            does("One More Under It", "below"),
            does("Small Window Over Everything", "small"),
            does("Bring Back the Last Closed", "back"),
            does("Close", "close"),
            line(),
            does("Pick a Model", "model"),
            does("Speak", "speak"),
            does("Talk Without Hands", "talk"),
            does("Read the Answer Aloud", "read"),
            does("Stop the Answer", "stop"),
            does("Write the Answer Anew", "retry"),
        ]),
        Menu::new("Edit").items(
            TEXT.map(|(name, keys)| MenuItem::action(name, Press { keys }))
                .into_iter()
                .enumerate()
                .flat_map(|(i, it)| (i == 2).then(line).into_iter().chain([it])),
        ),
        Menu::new("View").items([
            does("List of Chats", "list"),
            does("Find a Chat", "find"),
            does("Panel on the Side", "side"),
            does("Terminal", "terminal"),
            does("Page, Phone or Program", "screen"),
            does("All of the Room", "zoom"),
            line(),
            does("How It Was Made", "film"),
            does("What Has Changed", "git"),
            does("All Chats", "tiles"),
            does("What Was Used", "usage"),
            line(),
            does("Next Chat", "next"),
            does("Chat Before", "before"),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
        Menu::new("Help").items([does("Commands and Keys", "help")]),
    ];
    cx.bind_keys(bound);
    cx.set_menus(menus);
}
