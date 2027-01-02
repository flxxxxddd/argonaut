//! What was done to a screen, step by step, to do it again; and a video of it.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{collections::BTreeMap, io::Write, process::Stdio};

/// One thing that was done.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Done {
    /// the name is looked for first: a page may have moved since
    Tap {
        name: String,
        at: At,
        count: u32,
        hold: f64,
    },
    Touch(Touch),
    Key(String),
    Text(String),
    Focus {
        name: String,
        clear: bool,
    },
    Choose {
        name: String,
        text: String,
    },
    Drag {
        from: At,
        to: At,
        hold: f64,
    },
    Scroll {
        name: String,
        dx: f64,
        dy: f64,
    },
    Go(String),
}
/// So many steps are kept.
const STEPS: usize = 2000;

pub struct Film {
    began: Instant,
    steps: Vec<(u64, Done)>,
    names: BTreeMap<usize, String>,
    from: String,
    video: Option<(
        PathBuf,
        tokio::task::JoinHandle<Option<PathBuf>>,
        Arc<Notify>,
    )>,
}
impl Film {
    pub fn note(&mut self, d: Done) {
        // letters that follow each other are one word
        let at = self.began.elapsed().as_millis() as u64;
        if let (Some((_, Done::Text(was))), Done::Text(new)) = (self.steps.last_mut(), &d) {
            was.push_str(new);
            return;
        }
        if self.steps.len() < STEPS {
            self.steps.push((at, d))
        }
    }
    /// Which film it is, and the step that it has now.
    pub(super) fn last(&self) -> (Instant, usize) {
        (self.began, self.steps.len().saturating_sub(1))
    }
    pub(super) fn name(&mut self, began: Instant, nth: usize, name: String) {
        if began == self.began && !name.is_empty() {
            self.names.insert(nth, name);
        }
    }
}
/// A film that is over: how to do it again, and the video when there is one.
#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct Shown {
    pub from: String,
    pub steps: Vec<(u64, Done)>,
    /// what was touched, by the number of the step
    #[serde(default)]
    pub names: BTreeMap<usize, String>,
    #[serde(default)]
    pub video: Option<PathBuf>,
    pub seconds: f64,
}

impl Screens {
    /// From now on all that is done is kept.
    pub async fn record(&self, o: &Arc<Open>) -> Result<(), String> {
        o.screen()?;
        if o.film.lock().unwrap().is_some() {
            return Err("It is recorded already".into());
        }
        let to = self.file(&o.chat(), "screen.mp4")?;
        let end = Arc::new(Notify::new());
        let video = argonaut_platform::which("ffmpeg").map(|program| {
            let (o, to, end) = (Arc::downgrade(o), to.clone(), end.clone());
            tokio::spawn(async move { shoots(program, o, to, end).await })
        });
        *o.film.lock().unwrap() = Some(Film {
            began: Instant::now(),
            steps: vec![],
            names: BTreeMap::new(),
            from: o.face.state().place,
            video: video.map(|v| (to, v, end)),
        });
        o.looks().await;
        o.tell();
        Ok(())
    }
    pub async fn stop(&self, o: &Arc<Open>) -> Result<Shown, String> {
        let film = o.film.lock().unwrap().take().ok_or("Nothing is recorded")?;
        let seconds = film.began.elapsed().as_secs_f64();
        let mut shown = Shown {
            from: film.from,
            steps: film.steps,
            names: film.names,
            video: None,
            seconds,
        };
        if let Some((_, task, end)) = film.video {
            end.notify_one();
            let made = tokio::time::timeout(Duration::from_secs(20), task).await;
            shown.video = made.ok().and_then(|m| m.ok()).flatten()
        }
        o.looks().await;
        o.tell();
        let text = serde_json::to_vec(&shown).map_err(|e| e.to_string())?;
        std::fs::write(self.steps(&o.chat()), text).map_err(|e| e.to_string())?;
        Ok(shown)
    }
    pub(super) fn steps(&self, chat: &str) -> PathBuf {
        self.own().join(format!("steps-{chat}.json"))
    }
    pub fn last_film(&self, chat: &str) -> Option<Shown> {
        let raw = std::fs::read(self.steps(chat)).ok()?;
        serde_json::from_slice(&raw).ok()
    }
    /// All of it once more, and where it has stopped when it has.
    pub async fn again(&self, o: &Arc<Open>) -> Result<usize, String> {
        let film = self
            .last_film(&o.chat())
            .ok_or("Nothing was recorded in this chat yet")?;
        let screen = o.screen()?;
        if let Ok(p) = screen.page()
            && !film.from.is_empty()
        {
            p.go(&film.from).await?
        }
        let (n, mut i) = (film.count(), 0);
        for (nth, (_, step)) in film.steps.iter().enumerate() {
            i += film.begins(nth) as usize;
            let told = |e: String| format!("step {i} of {n} ({}): {e}", step.words());
            self.does(o, step).await.map_err(told)?
        }
        screen.settle().await;
        Ok(n)
    }
    async fn does(&self, o: &Arc<Open>, step: &Done) -> Result<(), String> {
        let screen = o.screen()?;
        match step {
            Done::Tap {
                name,
                at,
                count,
                hold,
            } => {
                let to = match find(screen, name).await? {
                    id if id.is_empty() => *at,
                    id => screen.spot(&id).await?.0.middle(),
                };
                let hold = Duration::from_secs_f64(hold.clamp(0., 10.));
                screen.tap(to, *count, hold).await?;
                screen.settle().await
            }
            Done::Touch(t) => {
                screen.touch(*t);
                let pause = if matches!(t, Touch::Up { .. }) {
                    350
                } else {
                    25
                };
                tokio::time::sleep(Duration::from_millis(pause)).await
            }
            Done::Key(k) => {
                screen.key(&Key::read(k)?).await?;
                tokio::time::sleep(Duration::from_millis(60)).await
            }
            Done::Text(t) => screen.text(t).await?,
            Done::Focus { name, clear } => {
                let id = find(screen, name).await?;
                screen.focus(&id, *clear).await?
            }
            Done::Choose { name, text } => {
                let id = find(screen, name).await?;
                screen.page()?.choose(&id, text).await?;
                screen.settle().await
            }
            Done::Drag { from, to, hold } => {
                let hold = Duration::from_secs_f64(hold.clamp(0., 10.));
                screen.drag(*from, *to, hold).await?;
                screen.settle().await
            }
            Done::Scroll { name, dx, dy } => {
                let id = find(screen, name).await?;
                screen.scroll(&id, *dx, *dy).await?;
                tokio::time::sleep(Duration::from_millis(200)).await
            }
            Done::Go(to) => screen.go(to).await?,
        }
        Ok(())
    }
}
/// The name it has now. It may be on its way.
async fn find(screen: &Screen, name: &str) -> Result<String, String> {
    if name.is_empty() {
        return Ok(String::new());
    }
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let look = screen.look(true, "").await?;
        if let Some(m) = look.marks.iter().find(|m| look.called(&m.id) == name) {
            return Ok(m.id.clone());
        }
        if Instant::now() > end {
            return Err("it is not there".into());
        }
        tokio::time::sleep(Duration::from_millis(250)).await
    }
}
impl Done {
    pub fn words(&self) -> String {
        match self {
            Self::Tap { name, at, .. } if name.is_empty() => format!("tap at {},{}", at.x, at.y),
            Self::Tap { name, .. } => format!("tap {name}"),
            Self::Touch(Touch::Down { x, y, .. }) => format!("press at {x:.0},{y:.0}"),
            Self::Touch(Touch::Up { x, y, .. }) => format!("let go at {x:.0},{y:.0}"),
            Self::Touch(Touch::Wheel { dy, .. }) => format!("roll by {dy:.0}"),
            Self::Touch(Touch::Move { .. }) => "move".into(),
            Self::Key(k) => format!("key {k}"),
            Self::Text(t) => format!("type {t:?}"),
            Self::Focus { name, .. } => format!("into {name}"),
            Self::Choose { name, text } => format!("choose {text:?} in {name}"),
            Self::Drag { from, to, .. } => {
                format!(
                    "drag from {:.0},{:.0} to {:.0},{:.0}",
                    from.x, from.y, to.x, to.y
                )
            }
            Self::Scroll { dx, dy, .. } => {
                format!("scroll by {:.0}", if *dy == 0. { *dx } else { *dy })
            }
            Self::Go(to) => format!("go to {to}"),
        }
    }
}
impl Shown {
    /// How many steps a person would count: a finger that goes down and up is one of them, and so is a wheel however far
    /// it turns.
    pub fn count(&self) -> usize {
        (0..self.steps.len()).filter(|i| self.begins(*i)).count()
    }
    fn begins(&self, nth: usize) -> bool {
        let wheel = |i: usize| matches!(self.steps[i].1, Done::Touch(Touch::Wheel { .. }));
        match &self.steps[nth].1 {
            Done::Touch(Touch::Up { .. }) => false,
            _ => !(nth > 0 && wheel(nth) && wheel(nth - 1)),
        }
    }
    /// For whoever reads what was done.
    pub fn words(&self) -> String {
        let mut out: Vec<String> = vec![];
        let mut down: Option<(f64, f64)> = None;
        let mut rolled = 0.;
        for (nth, (at, d)) in self.steps.iter().enumerate() {
            // a press and its end at one place are a tap
            let words = match d {
                Done::Touch(Touch::Down { x, y, .. }) => {
                    down = Some((*x, *y));
                    continue;
                }
                Done::Touch(Touch::Up { x, y, .. }) => match down.take() {
                    Some((a, b)) if (a - x).hypot(b - y) > 7. => {
                        format!("drag from {a:.0},{b:.0} to {x:.0},{y:.0}")
                    }
                    // its name came when the finger went down
                    _ => match nth.checked_sub(1).and_then(|n| self.names.get(&n)) {
                        Some(name) => format!("tap {name}"),
                        None => format!("tap at {x:.0},{y:.0}"),
                    },
                },
                Done::Touch(Touch::Wheel { dy, .. }) => {
                    if self.begins(nth) {
                        rolled = 0.
                    } else {
                        out.pop();
                    }
                    rolled += dy;
                    format!("roll by {rolled:.0}")
                }
                d => d.words(),
            };
            out.push(format!("{:>5.1} s  {words}", *at as f64 / 1000.))
        }
        out.join("\n")
    }
}

/// Every picture that comes goes into the video, at the time when it came.
async fn shoots(program: PathBuf, o: Weak<Open>, to: PathBuf, end: Arc<Notify>) -> Option<PathBuf> {
    let mut frames = o.upgrade()?.face.frames();
    let mut child = std::process::Command::new(program)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "image2pipe",
            "-framerate",
            "25",
            "-c:v",
            "mjpeg",
            "-i",
            "-",
        ])
        // both sides have to be even
        .args([
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "23",
        ])
        .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart"])
        .arg(&to)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdin.take()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Arc<Vec<u8>>>(64);
    let writes = tokio::task::spawn_blocking(move || {
        while let Some(f) = rx.blocking_recv() {
            if pipe.write_all(&f).is_err() {
                break;
            }
        }
        drop(pipe);
        child.wait().is_ok_and(|s| s.success())
    });
    let mut tick = tokio::time::interval(Duration::from_millis(40));
    let mut last: Option<Arc<Vec<u8>>> = None;
    let mut size = None;
    let began = Instant::now();
    loop {
        tokio::select! {
            _ = end.notified() => break,
            _ = tick.tick() => {}
        }
        if began.elapsed() > Duration::from_secs(600) || o.upgrade().is_none() {
            break;
        }
        if frames.has_changed().unwrap_or(false) || last.is_none() {
            let f = frames.borrow_and_update().clone();
            if let Some(raw) = f.and_then(|f| STANDARD.decode(&f.data).ok()) {
                // a video has one size from its beginning to its end
                let now = Picture::size(&raw);
                if size.is_none() || size == now {
                    size = now;
                    last = Some(Arc::new(raw))
                }
            }
        }
        if let Some(f) = &last
            && tx.send(f.clone()).await.is_err()
        {
            break;
        }
    }
    drop(tx);
    let good = writes.await.unwrap_or(false);
    good.then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_in_words() {
        let d = |x, y| {
            Done::Touch(Touch::Down {
                x,
                y,
                count: 1,
                right: false,
            })
        };
        let u = |x, y| {
            Done::Touch(Touch::Up {
                x,
                y,
                count: 1,
                right: false,
            })
        };
        let roll = Touch::Wheel {
            x: 1.,
            y: 1.,
            dx: 0.,
            dy: 30.,
        };
        let mut f = Film {
            began: Instant::now(),
            steps: vec![],
            names: BTreeMap::new(),
            from: String::new(),
            video: None,
        };
        for s in [
            d(1., 2.),
            u(2., 2.),
            d(1., 2.),
            u(90., 2.),
            Done::Text("a".into()),
            Done::Text("b".into()),
            Done::Key("enter".into()),
            Done::Touch(roll),
            Done::Touch(roll),
            d(5., 5.),
        ] {
            f.note(s)
        }
        let (began, nth) = f.last();
        f.name(began, nth, "button \"Pay\"".into());
        f.note(u(5., 5.));
        let shown = Shown {
            steps: f.steps,
            names: f.names,
            ..Default::default()
        };
        assert_eq!(shown.count(), 6);
        let words: Vec<String> = shown
            .words()
            .lines()
            .map(|l| l.trim().split_once("s  ").unwrap().1.to_owned())
            .collect();
        assert_eq!(
            words,
            [
                "tap at 2,2",
                "drag from 1,2 to 90,2",
                "type \"ab\"",
                "key enter",
                "roll by 60",
                "tap button \"Pay\""
            ]
        );
        let back: Shown = serde_json::from_str(&serde_json::to_string(&shown).unwrap()).unwrap();
        assert_eq!(back.steps, shown.steps);
    }
    #[test]
    fn places() {
        assert_eq!(place("12, 30.5"), Some(At { x: 12., y: 30.5 }));
        assert_eq!(place("@e4"), None);
    }
}
