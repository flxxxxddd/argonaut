//! The large files that hearing and reading aloud need, and how they come.
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use gpui::{AppContext, Context, Task};

/// Where one of them is.
#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    None,
    /// so much of it is here, from 0 to 1
    Comes(f32),
    Here,
    Failed(String),
}
impl Model {
    pub fn of(here: bool) -> Self {
        if here { Self::Here } else { Self::None }
    }
}
pub type Far<'a> = &'a mut dyn FnMut(f32) -> bool;

/// Loads it with `get` beside the window, and shows with `set` how far that is. It ends when nobody holds the task.
pub fn comes<T: 'static>(
    get: fn(Far) -> Result<(), String>,
    set: fn(&mut T, Model),
    cx: &mut Context<T>,
) -> Task<()> {
    let far = Arc::new(AtomicU32::new(0));
    let loads = cx.background_spawn({
        let far = far.clone();
        async move {
            get(&mut |p| {
                far.store(p.to_bits(), Ordering::Relaxed);
                // nobody waits for it any more
                Arc::strong_count(&far) > 1
            })
        }
    });
    cx.spawn(async move |this, cx| {
        let tells = async {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let p = f32::from_bits(far.load(Ordering::Relaxed));
                let still = this.update(cx, |t, cx| {
                    set(t, Model::Comes(p));
                    cx.notify()
                });
                if still.is_err() {
                    break;
                }
            }
        };
        let done = futures_lite::future::or(async { Some(loads.await) }, async {
            tells.await;
            None
        })
        .await;
        this.update(cx, |t, cx| {
            let now = match done {
                Some(Err(why)) => Model::Failed(why),
                _ => Model::Here,
            };
            set(t, now);
            cx.notify()
        })
        .ok();
    })
}
