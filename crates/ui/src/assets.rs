//! the icons and the font that travel with the program
use std::borrow::Cow;

use gpui::{App, AssetSource, SharedString};
use include_dir::{Dir, include_dir};

static ICONS: Dir = include_dir!("$CARGO_MANIFEST_DIR/icons");
static FONTS: Dir = include_dir!("$CARGO_MANIFEST_DIR/fonts");

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS.get_file(path).map(|f| Cow::Borrowed(f.contents())))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS
            .files()
            .map(|f| f.path().to_string_lossy().into_owned().into())
            .collect())
    }
}

pub fn has(icon: &str) -> bool {
    ICONS.get_file(format!("{icon}.svg")).is_some()
}

pub(crate) fn font(name: &str) -> Option<&'static [u8]> {
    FONTS.get_file(name).map(|f| f.contents())
}

pub(crate) fn fonts(cx: &mut App) {
    let all = FONTS
        .files()
        .filter(|f| f.path().extension().is_some_and(|x| x == "ttf"))
        .map(|f| Cow::Borrowed(f.contents()))
        .collect();
    if let Err(e) = cx.text_system().add_fonts(all) {
        eprintln!("the font of the window did not load: {e}")
    }
}
