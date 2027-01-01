//! Soft light. There are no shaders of our own here, so what a shader would do is counted for a small picture
//! that is drawn large: light has no edges that could be seen in it
use std::sync::{Arc, LazyLock};

use gpui::prelude::*;
use gpui::*;

use crate::kit::at;
use crate::look::{Look, lighter, mix, tint};
use crate::motion::{self, Ease, key};

type Rgb = [f32; 3];

fn rgb(c: Hsla) -> Rgb {
    let c = Rgba::from(c);
    [c.r, c.g, c.b]
}
fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn hash(x: f32, y: f32) -> f32 {
    // a cheap one that is the same everywhere
    let n = (x as i32 as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as i32 as u32).wrapping_mul(668_265_263));
    let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.
}
fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (f, g) = (x - i, y - j);
    let (f, g) = (f * f * (3. - 2. * f), g * g * (3. - 2. * g));
    let top = hash(i, j) + (hash(i + 1., j) - hash(i, j)) * f;
    let low = hash(i, j + 1.) + (hash(i + 1., j + 1.) - hash(i, j + 1.)) * f;
    top + (low - top) * g
}
fn cloud(mut x: f32, mut y: f32) -> f32 {
    let (mut v, mut a) = (0., 0.5);
    for _ in 0..4 {
        v += a * noise(x, y);
        (x, y, a) = (x * 1.9 + 7.3, y * 1.9 + 7.3, a * 0.5)
    }
    v
}

/// the last picture; it leaves the memory of the graphics card when the next one comes
#[derive(Default)]
struct Held {
    key: u64,
    image: Option<Arc<RenderImage>>,
}
impl Held {
    fn show(
        held: &Entity<Self>,
        k: u64,
        img: image::RgbaImage,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let new = Arc::new(RenderImage::new(vec![image::Frame::new(img)]));
        let old = held.update(cx, |h, _| {
            h.key = k;
            h.image.replace(new.clone())
        });
        if let Some(old) = old {
            window.drop_image(old).ok();
        }
        Some(new)
    }
}
/// blue first: that is how pictures lie in there
fn dot(c: Rgb, a: f32) -> [u8; 4] {
    let byte = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u8;
    [byte(c[2]), byte(c[1]), byte(c[0]), byte(a)]
}
/// what is drawn for `k`, made anew only when that has changed
fn picture(
    held: &Entity<Held>,
    k: u64,
    wide: u32,
    high: u32,
    window: &mut Window,
    cx: &mut App,
    f: impl Fn(f32, f32) -> (Rgb, f32),
) -> Option<Arc<RenderImage>> {
    if held.read(cx).key == k {
        return held.read(cx).image.clone();
    }
    let mut img = image::RgbaImage::new(wide, high);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (c, a) = f(
            (x as f32 + 0.5) / wide as f32,
            (y as f32 + 0.5) / high as f32,
        );
        p.0 = dot(c, a)
    }
    Held::show(held, k, img, window, cx)
}
fn draw(b: Bounds<Pixels>, img: Option<Arc<RenderImage>>, window: &mut Window) {
    if let Some(img) = img {
        window
            .paint_image(b, b, Corners::default(), img, 0, false)
            .ok();
    }
}

/// Slow light behind a new chat: folds of the accent that drift and thin out to the sides. It fills its place, and
/// it drifts while `lives`.
pub fn aurora(id: impl Into<ElementId>, force: f32, lives: bool, l: &Look) -> impl IntoElement {
    let id = id.into();
    // a dark accent would only be a stain on light glass
    let tone = if l.dark { l.accent.l } else { 0.66 };
    let full = l.accent.s.max(0.35);
    let one = if l.dark {
        l.accent
    } else {
        hsla(l.accent.h, 0.85, tone, 1.)
    };
    let (one, two, three) = (
        rgb(one),
        rgb(hsla((l.accent.h + 0.09) % 1., full, tone, 1.)),
        rgb(hsla((l.accent.h + 0.88) % 1., full, tone, 1.)),
    );
    let force = force * if l.dark { 0.9 } else { 0.75 };
    if lives && motion::moves() {
        motion::dozes()
    }
    let t = (motion::clock() * 30.).floor() / 30. + 20.;
    canvas(
        move |b, window, cx| {
            let held = window.use_keyed_state(id, cx, |_, _| Held::default());
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            if w < 1. || h < 1. {
                return None;
            }
            let (wide, high) = ((w / 9.).ceil(), (h / 9.).ceil());
            let k = key((
                t.to_bits(),
                force.to_bits(),
                wide as u32,
                high as u32,
                one.map(f32::to_bits),
            ));
            let shape = w / h;
            picture(&held, k, wide as u32, high as u32, window, cx, |x, y| {
                let (p, q) = ((x - 0.5) * shape, y - 0.5);
                let warp = (
                    cloud(p * 1.3 + t * 0.11, q * 1.3),
                    cloud(p * 1.3 + 4.2, q * 1.3 - t * 0.09),
                );
                let a = cloud(
                    p * 1.7 + warp.0 * 1.6 - t * 0.07,
                    q * 1.7 + warp.1 * 1.6 + t * 0.05,
                );
                let c = cloud(
                    p * 2.1 - warp.0 * 1.3 + t * 0.06,
                    q * 2.1 - warp.1 * 1.3 + 3.1,
                );
                // the folds: thin bright ridges in the soft light
                let ridge = (1. - (2. * a - 1.).abs()).powi(5);
                let col = blend(one, two, step(0.3, 0.7, c));
                let col = blend(col, three, step(0.45, 0.85, warp.0) * 0.7);
                let fall = (-((p * 1.05).powi(2) + (q * 1.7).powi(2)) * 3.2).exp();
                let side = step(0., 0.16, x)
                    * step(0., 0.16, y)
                    * step(0., 0.16, 1. - x)
                    * step(0., 0.16, 1. - y);
                let v = (step(0.2, 0.72, a) * 0.85 + ridge * 0.6) * fall * side * force;
                // never so bright that words on it are lost
                (col, 0.5 * (1. - (-v * 1.7).exp()))
            })
        },
        |b, img, window, _| draw(b, img, window),
    )
    .size_full()
}

/// room around the card for the glow
const PAD: f32 = 26.;

/// where on the outline the nearest point is, 0 to 1, clockwise from the left upper corner
fn along(p: (f32, f32), b: (f32, f32)) -> f32 {
    let (nx, ny) = (p.0 / b.0, p.1 / b.1);
    let all = 4. * (b.0 + b.1);
    if ny.abs() >= nx.abs() {
        if ny < 0. {
            (nx + 1.) * b.0 / all
        } else {
            (2. * b.0 + 2. * b.1 + (1. - nx) * b.0) / all
        }
    } else if nx > 0. {
        (2. * b.0 + (ny + 1.) * b.1) / all
    } else {
        (4. * b.0 + 2. * b.1 + (1. - ny) * b.1) / all
    }
}
/// a long tail behind, a short soft front; both are 1 at the head, so there is no seam
fn comet(at: f32, head: f32) -> f32 {
    let d = (head - at).rem_euclid(1.);
    (-d * 9.).exp() + (-(1. - d) * 64.).exp()
}
/// Two of them, opposite each other. It is asked for thousands of times in a frame, so it is counted once: half a
/// round, after that it is the same again.
fn lights(at: f32, turn: f32) -> f32 {
    const N: usize = 1024;
    static HALF: LazyLock<Vec<f32>> = LazyLock::new(|| {
        let of = |i| {
            let turn = i as f32 / N as f32 / 2.;
            (comet(0., turn) + comet(0., turn + 0.5)).min(1.)
        };
        (0..=N).map(of).collect()
    });
    let x = ((turn - at) * 2.).rem_euclid(1.) * N as f32;
    let i = (x as usize).min(N - 1);
    HALF[i] + (HALF[i + 1] - HALF[i]) * (x - i as f32)
}

/// The glow around a card of one size, without its lights: they run, and this stays.
struct Rim {
    of: [u32; 3],
    size: (u32, u32),
    /// a dot of the picture, how bright the glow is there, and the place on the outline that is nearest
    dots: Vec<(u32, f32, f32)>,
}
impl Rim {
    /// one dot of the picture is so many of the window
    const DOT: f32 = 3.;

    fn new((w, h): (f32, f32), r: f32, of: [u32; 3]) -> Self {
        let (all_w, all_h) = (w + 2. * PAD, h + 2. * PAD);
        let size = (
            (all_w / Self::DOT).ceil() as u32,
            (all_h / Self::DOT).ceil() as u32,
        );
        let half = (w / 2., h / 2.);
        let mut dots = vec![];
        for (y, x) in (0..size.1).flat_map(|y| (0..size.0).map(move |x| (y, x))) {
            let p = (
                ((x as f32 + 0.5) / size.0 as f32 - 0.5) * all_w,
                ((y as f32 + 0.5) / size.1 as f32 - 0.5) * all_h,
            );
            let q = (p.0.abs() - half.0 + r, p.1.abs() - half.1 + r);
            let d = q.0.max(0.).hypot(q.1.max(0.)) + q.0.max(q.1).min(0.) - r;
            let out = (-d.max(0.) / 9.).exp() * 0.42 + (-d.max(0.) / 3.).exp() * 0.25;
            let halo = (d / 14.).exp().min(1.) * 0.16;
            // a dot of the picture is wider than the line that hides the step between them: in a corner it would show teeth
            let halo = halo + (out - halo) * step(-Self::DOT, -0.5, d);
            let halo = halo * (1. - step(PAD * 0.35, PAD, d.max(0.)));
            // less than that is nothing in a byte
            if halo > 0.002 {
                dots.push((y * size.0 + x, halo, along(p, half)))
            }
        }
        Self { of, size, dots }
    }
    fn lit(&self, turn: f32, flow: f32, focus: f32, cold: Rgb, warm: Rgb) -> image::RgbaImage {
        let mut all = vec![0; (self.size.0 * self.size.1 * 4) as usize];
        for &(i, halo, at) in &self.dots {
            let run = if flow > 0. {
                lights(at, turn) * flow
            } else {
                0.
            };
            let still = focus * 0.35;
            let sum = run + still;
            if halo * sum > 0.001 {
                let i = i as usize * 4;
                all[i..i + 4].copy_from_slice(&dot(blend(warm, cold, still / sum), halo * sum))
            }
        }
        image::RgbaImage::from_raw(self.size.0, self.size.1, all).expect("four bytes a dot")
    }
}

/// The outline of the composer. A mode that matters has its own colour: the outline opens after the left corner, and the
/// name of the mode stands in the gap. While an answer is written two lights run along it.
#[derive(IntoElement)]
pub struct Edge {
    id: ElementId,
    radius: f32,
    mark: (bool, Hsla),
    focused: bool,
    busy: bool,
    gap: (f32, f32),
}
pub fn edge(id: impl Into<ElementId>, radius: f32) -> Edge {
    Edge {
        id: id.into(),
        radius,
        mark: (false, transparent_black()),
        focused: false,
        busy: false,
        gap: (0., 0.),
    }
}
/// how far the outline has got: to the colour of the mode, to the focus
#[derive(Clone, Copy)]
pub struct Lit {
    pub mark: f32,
    pub focus: f32,
}
impl Edge {
    /// `gap`: where the name stands on it, and how wide it is
    pub fn mark(mut self, on: bool, dye: Hsla, gap: (f32, f32)) -> Self {
        (self.mark, self.gap) = ((on, dye), gap);
        self
    }
    pub fn focused(mut self, on: bool) -> Self {
        self.focused = on;
        self
    }
    pub fn busy(mut self, on: bool) -> Self {
        self.busy = on;
        self
    }
    pub fn lit(k: u64, mark: bool, focused: bool) -> Lit {
        Lit {
            mark: motion::turn(key((k, "mark")), mark, 320., Ease::Out),
            focus: motion::turn(key((k, "focus")), focused, 240., Ease::Linear),
        }
    }
}
impl RenderOnce for Edge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = crate::look(cx);
        let k = crate::own(&self.id, window);
        let lit = Edge::lit(k, self.mark.0, self.focused);
        let flow = motion::turn(key((k, "flow")), self.busy, 500., Ease::InOut);
        if flow > 0. && motion::moves() {
            motion::steady()
        }
        let turn = motion::round(4200.);
        let still = if self.focused {
            l.accent
        } else {
            tint(l.bg, l.outline.alpha(0.7))
        };
        let ink = motion::dye(key((k, "ink")), still, 240.);
        let ink = mix(ink, self.mark.1, lit.mark);
        let hot = if self.mark.0 {
            self.mark.1
        } else {
            lighter(l.accent, if l.dark { 1.15 } else { 1.5 })
        };
        let gap = (self.gap.0, self.gap.1 * lit.mark);
        let (id, radius) = (self.id, self.radius);
        canvas(
            move |b, window, cx| {
                let rim = window.use_keyed_state((id.clone(), "rim"), cx, |_, _| None::<Rim>);
                let held = window.use_keyed_state(id, cx, |_, _| Held::default());
                let one = f32::from(at(1., window));
                let (w, h) = (
                    f32::from(b.size.width) / one,
                    f32::from(b.size.height) / one,
                );
                let r = radius.min(w / 2.).min(h / 2.);
                if w < 1. || h < 1. || (flow <= 0. && lit.focus <= 0.) {
                    return None;
                }
                let turn = if flow > 0. { turn } else { 0. };
                let k = key((
                    turn.to_bits(),
                    flow.to_bits(),
                    lit.focus.to_bits(),
                    lit.mark.to_bits(),
                    (w as u32, h as u32),
                    rgb(ink).map(f32::to_bits),
                    rgb(hot).map(f32::to_bits),
                ));
                if held.read(cx).key == k {
                    return held.read(cx).image.clone();
                }
                let of = [w, h, r].map(f32::to_bits);
                if rim.read(cx).as_ref().is_none_or(|rim| rim.of != of) {
                    rim.update(cx, |rim, _| *rim = Some(Rim::new((w, h), r, of)))
                }
                let img = rim
                    .read(cx)
                    .as_ref()?
                    .lit(turn, flow, lit.focus, rgb(ink), rgb(hot));
                Held::show(&held, k, img, window, cx)
            },
            move |b, img, window, _| {
                let one = f32::from(at(1., window));
                draw(b.dilate(px(PAD * one)), img, window);
                let half = (
                    f32::from(b.size.width) / one / 2.,
                    f32::from(b.size.height) / one / 2.,
                );
                let r = radius.min(half.0).min(half.1);
                let stroke = 1.1 + 0.5 * lit.mark + 0.2 * lit.focus;
                let k = window.scale_factor();
                // a line is whole pixels wide, so what is over is a second one that is not solid
                let line = |part: Bounds<Pixels>, wide: f32, ink: Hsla, window: &mut Window| {
                    let dots = wide * one * k;
                    let more = dots.fract();
                    let over = (more > 0.01).then(|| (dots.floor() + 1., ink.alpha(ink.a * more)));
                    window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
                        for (n, ink) in over.into_iter().chain([(dots.floor(), ink)]) {
                            window.paint_quad(PaintQuad {
                                bounds: b,
                                corner_radii: Corners::all(px(r * one)),
                                background: transparent_black().into(),
                                border_widths: Edges::all(px(n / k)),
                                border_color: ink,
                                border_style: BorderStyle::Solid,
                            })
                        }
                    })
                };
                if flow <= 0. && gap.1 < 0.5 {
                    return line(b, stroke, ink, window);
                }
                // in pieces, each in the colour of its place. They meet at whole pixels of the screen
                let whole = |v: Pixels| px((f32::from(v) * k).round() / k);
                let mut piece = |x0: f32, y0: f32, x1: f32, y1: f32| {
                    let mid = ((x0 + x1) / 2. - half.0, (y0 + y1) / 2. - half.1);
                    let top = y1 <= half.1 + 0.5 && y0 < 0.5;
                    if top
                        && gap.1 > 0.5
                        && mid.0 + half.0 > gap.0
                        && mid.0 + half.0 < gap.0 + gap.1
                    {
                        return;
                    }
                    // the nearest place on the outline: the strips are as deep as a corner
                    let p = if y0 < 0.5 {
                        (mid.0, -half.1)
                    } else if y1 > 2. * half.1 - 0.5 {
                        (mid.0, half.1)
                    } else {
                        (mid.0.signum() * half.0, mid.1)
                    };
                    let run = lights(along(p, half), turn) * flow;
                    let from = point(
                        whole(b.left() + px(x0 * one)),
                        whole(b.top() + px(y0 * one)),
                    );
                    let to = point(
                        whole(b.left() + px(x1 * one)),
                        whole(b.top() + px(y1 * one)),
                    );
                    line(
                        Bounds::from_corners(from, to),
                        stroke + run * 1.1,
                        mix(ink, hot, run),
                        window,
                    )
                };
                let (w, h) = (half.0 * 2., half.1 * 2.);
                // Fine near the head of a light, where the colour changes fast. In its tail one long piece is enough.
                let calm = |x: f32, y: f32| {
                    lights(along((x - half.0, y - half.1), half), turn) * flow < 0.2
                };
                let side = |long: f32,
                            fine: bool,
                            ends: &dyn Fn(f32) -> (f32, f32),
                            put: &mut dyn FnMut(f32, f32)| {
                    let n = (long / 20.).ceil().max(1.) as usize;
                    for i in 0..n {
                        let (a, b) = (long * i as f32 / n as f32, long * (i + 1) as f32 / n as f32);
                        let whole = !fine
                            && [a, (a + b) / 2., b].iter().all(|x| {
                                let (x, y) = ends(*x);
                                calm(x, y)
                            });
                        let n = if whole { 1 } else { 4 };
                        for i in 0..n {
                            let part = |i: usize| a + (b - a) * i as f32 / n as f32;
                            put(part(i), part(i + 1))
                        }
                    }
                };
                side(w, gap.1 > 0.5, &|x| (x, 0.), &mut |a, b| piece(a, 0., b, r));
                side(w, false, &|x| (x, h), &mut |a, b| piece(a, h - r, b, h));
                let deep = h - 2. * r;
                side(deep, false, &|y| (0., r + y), &mut |a, b| {
                    piece(0., r + a, r, r + b)
                });
                side(deep, false, &|y| (w, r + y), &mut |a, b| {
                    piece(w - r, r + a, w, r + b)
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_outline_goes_round_without_a_jump() {
        let b = (300., 50.);
        assert!(along((-299.9, -50.), b) < 0.001);
        assert!(along((-300., -49.9), b) > 0.999);
        let right = along((300., 0.), b);
        assert!(right > along((0., -50.), b) && right < along((0., 50.), b));
        // the head of a light is as bright from both sides
        assert!((lights(0.3, 0.3) - lights(0.3001, 0.3)).abs() < 0.02);
    }
    #[test]
    fn noise_stays_between_dark_and_bright() {
        for i in 0..500 {
            let v = cloud(i as f32 * 0.37 - 50., i as f32 * 0.21 - 30.);
            assert!((0. ..=1.).contains(&v))
        }
    }
}
