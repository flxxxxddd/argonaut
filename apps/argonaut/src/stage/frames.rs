//! The pictures of the screens beside the chats. There are many of them, so they do not go through the desk: who shows
//! one hears of it, and nobody else.
use std::{collections::HashMap, sync::Arc};

use argonaut_client::protocol::{SceneAct, SceneFrame, SceneUnder, Text};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};
use image::ImageFormat;

use crate::host::Host;

#[derive(Default)]
pub struct Frames {
    last: HashMap<Text, Arc<RenderImage>>,
    /// what lies under the hand that points
    pub under: Option<SceneUnder>,
}
/// Red and blue are the other way round for the window.
fn made(f: &SceneFrame) -> Option<RenderImage> {
    let data = STANDARD.decode(f.data.as_bytes()).ok()?;
    let kind = match &*f.kind {
        "image/png" => ImageFormat::Png,
        _ => ImageFormat::Jpeg,
    };
    let all = image::load_from_memory_with_format(&data, kind).ok()?;
    let mut all = all.into_rgba8();
    for dot in all.as_chunks_mut::<4>().0 {
        dot.swap(0, 2)
    }
    Some(RenderImage::new(vec![image::Frame::new(all)]))
}
impl Frames {
    pub fn of(&self, id: &str) -> Option<Arc<RenderImage>> {
        self.last.get(id).cloned()
    }
    fn put(&mut self, id: Text, now: RenderImage, cx: &mut Context<Self>) {
        if let Some(was) = self.last.insert(id, Arc::new(now)) {
            // it would stay where the pictures of the window are kept
            cx.drop_image(was, None)
        }
        cx.notify()
    }
    pub fn lies(&mut self, under: SceneUnder, cx: &mut Context<Self>) {
        self.under = Some(under);
        cx.notify()
    }
    /// The rest is not open any more.
    pub fn only(&mut self, there: impl Fn(&str) -> bool, cx: &mut Context<Self>) {
        for (_, was) in self.last.extract_if(|id, _| !there(id)) {
            cx.drop_image(was, None)
        }
    }
}
impl Host {
    /// A picture has come. It is unpacked beside the window, and then the next one may come.
    pub(crate) fn pictured(&mut self, f: Box<SceneFrame>, cx: &mut Context<Self>) {
        let (id, frames) = (f.id.clone(), self.frames.clone());
        let work = cx.background_spawn(async move { made(&f) });
        cx.spawn(async move |host, cx| {
            if let Some(now) = work.await {
                frames.update(cx, |all, cx| all.put(id.clone(), now, cx))
            }
            host.update(cx, |h, _| h.scene(SceneAct::Seen { id })).ok();
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn a_picture_is_turned_into_dots_for_the_window() {
        let mut data = vec![];
        let red = image::RgbImage::from_pixel(2, 1, image::Rgb([255, 0, 0]));
        let mut to = std::io::Cursor::new(&mut data);
        red.write_to(&mut to, ImageFormat::Png).unwrap();
        let f = SceneFrame {
            kind: "image/png".into(),
            data: STANDARD.encode(data).into(),
            ..Default::default()
        };
        let it = made(&f).unwrap();
        assert_eq!(it.as_bytes(0).unwrap(), [0, 0, 255, 255, 0, 0, 255, 255]);
        assert!(
            made(&SceneFrame {
                data: "no".into(),
                ..f
            })
            .is_none()
        );
    }
}
