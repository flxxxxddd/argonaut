//! Waves of a voice: three ribbons that lie over each other, and get higher with what is heard.
use gpui::{prelude::*, *};

use crate::{
    look::{Look, mix},
    motion,
};

/// What they do when nothing is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Calm {
    /// they lie nearly still
    Rests,
    /// something goes through them from one side to the other, and back
    Works,
}
/// How high a ribbon is, how long its waves are, how fast it drifts, and where it begins.
const RIBBONS: [(f32, f32, f32, f32); 3] = [
    (0.72, 1.55, -1.1, 2.1),
    (0.86, 2.2, 1.45, 0.4),
    (1., 1.85, 2.0, 0.),
];
const STEPS: usize = 48;

/// `loud` is from 0 to 1, and should come smoothly. They fill the room they get.
pub fn waves(loud: f32, calm: Calm, ink: Hsla, l: &Look) -> impl IntoElement {
    let other = mix(ink, l.amber, 0.55);
    let third = mix(ink, l.fg, 0.35);
    let time = motion::clock();
    motion::steady();
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let high = f32::from(b.size.height) / 2.;
            let wide = f32::from(b.size.width);
            if high < 2. || wide < 8. {
                return;
            }
            let middle = b.origin.y + px(high);
            // where the one that works is on its way
            let there = 0.5 - 0.36 * (time * 1.7).cos();
            for (i, (tall, waves, fast, from)) in RIBBONS.into_iter().enumerate() {
                let at = |x: f32| {
                    // nothing at both ends
                    let end = (std::f32::consts::PI * x).sin().powi(2);
                    let rest = match calm {
                        Calm::Rests => 0.05 + 0.02 * (time * 0.9 + i as f32).sin(),
                        Calm::Works => 0.05 + 0.3 * (-((x - there) * 7.5).powi(2)).exp(),
                    };
                    let most = (rest + loud * 0.92).min(1.) * tall * end * high;
                    let wave = (x * waves * std::f32::consts::TAU + time * fast * 1.9 + from).sin();
                    // a second one in it, so that it is never the same twice
                    let more = (x * waves * 9.1 - time * fast * 1.2).sin() * 0.28;
                    (most, most * (wave + more) / 1.28)
                };
                let mut path = PathBuilder::fill();
                let point_at = |x: f32, y: f32| point(b.origin.x + px(x * wide), middle + px(y));
                path.move_to(point_at(0., 0.));
                for s in 1..=STEPS {
                    let x = s as f32 / STEPS as f32;
                    path.line_to(point_at(x, at(x).1 - 0.7))
                }
                // back below it: a ribbon is thick where it is high
                for s in (0..STEPS).rev() {
                    let x = s as f32 / STEPS as f32;
                    let (most, y) = at(x);
                    path.line_to(point_at(x, 0.7 - y * 0.35 + most * 0.12))
                }
                path.close();
                let Ok(path) = path.build() else { continue };
                let c = [third, other, ink][i];
                let a = [0.2, 0.34, 0.62][i];
                window.paint_path(
                    path,
                    linear_gradient(
                        90.,
                        linear_color_stop(c.alpha(a * 0.55), 0.),
                        linear_color_stop(mix(c, ink, 0.4).alpha(a), 1.),
                    ),
                )
            }
        },
    )
    .size_full()
}
