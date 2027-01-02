//! Reads aloud what it is told on its standard input, and tells on its standard output what is heard. The lines are in
//! `argonaut_voice::wire`. It ends when nothing more comes and all was read, or at once when it has to be quiet.
//!
//!     argonaut-speak                with the voice that is here
//!     argonaut-speak --here         is there one?
//!     argonaut-speak --get          loads it, and says how far that is: {"got":0.42}
//!     argonaut-speak FOLDER         the folder with the model
//!     argonaut-speak FOLDER FILE    the sound goes into a file instead, for tests
mod card;
mod deck;
mod made;
mod tongue;
mod words;

use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

use argonaut_voice::{
    resampled, voices,
    wire::{Order, Told},
};
use deck::{Deck, Text};
use made::Voice;
use tongue::Tongues;

/// How clean it is, and what a computer does that can not keep up.
const STEPS: usize = 8;
const FEWER: usize = 4;
/// How often it says how loud it is.
const TICK: Duration = Duration::from_millis(50);

struct How {
    voice: String,
    speed: f32,
    tongues: Tongues,
}
/// What all its threads look at.
pub struct Shared {
    deck: Mutex<Deck>,
    how: Mutex<How>,
    /// something new is to be made
    more: Condvar,
}
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn tell(t: &Told) -> bool {
    let mut out = io::stdout().lock();
    let line = serde_json::to_string(t).unwrap_or_default();
    writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
}

/// For a window that is not ours: where the voice lies and what it is made of is known here alone.
fn gets() -> ExitCode {
    let mut last = -1.;
    let end = voices::get(|part| {
        // a line for every hundredth, and nobody reads them when that window is gone
        if part - last < 0.01 && part < 1. {
            return true;
        }
        last = part;
        let mut out = io::stdout().lock();
        writeln!(out, r#"{{"got":{part:.3}}}"#)
            .and_then(|()| out.flush())
            .is_ok()
    });
    match end {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tell(&Told::Failed(e));
            ExitCode::FAILURE
        }
    }
}

fn hears(s: &Shared) {
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(order) = serde_json::from_str::<Order>(&line) else {
            continue;
        };
        match order {
            Order::Say { id, text, rest } => lock(&s.deck).say(Text { id, text, rest }),
            Order::How { voice, speed, lang } => {
                let mut how = lock(&s.how);
                let was = (how.voice.clone(), how.speed, how.tongues.own.clone());
                let new = (
                    voice.unwrap_or(was.0.clone()),
                    speed.unwrap_or(was.1),
                    lang.unwrap_or(was.2.clone()),
                );
                if new != was {
                    (how.voice, how.speed, how.tongues.own) = new;
                    drop(how);
                    lock(&s.deck).anew()
                }
            }
            Order::From(id) => lock(&s.deck).from(id),
            Order::Pause(on) => lock(&s.deck).pause(on),
            Order::Ring(r) => lock(&s.deck).ring(r),
            Order::Hush => lock(&s.deck).hush(),
        }
        s.more.notify_all()
    }
    lock(&s.deck).shut = true;
    s.more.notify_all()
}
/// Makes the sound of one text after the other, a little ahead of what is heard.
fn makes(s: &Shared, dir: &Path) {
    let mut voice = match Voice::load(dir) {
        Ok(v) => v,
        Err(e) => return lock(&s.deck).failed(e),
    };
    let mut steps = STEPS;
    loop {
        let (turn, _, text) = {
            let mut deck = lock(&s.deck);
            loop {
                if let Some(w) = deck.wants() {
                    break w;
                }
                // what is made ahead gets less without a word
                let wait = s.more.wait_timeout(deck, TICK * 2);
                deck = wait.unwrap_or_else(|e| e.into_inner()).0
            }
        };
        let (who, speed, lang) = {
            let mut how = lock(&s.how);
            let lang = how.tongues.of(&text);
            (how.voice.clone(), how.speed, lang)
        };
        let text = lang.map_or(String::new(), |l| words::said(&text, l));
        let begun = Instant::now();
        let waits = || lock(&s.deck).waits(turn);
        let sound = match lang {
            Some(lang) if !text.is_empty() => voice
                .meet(dir, &who)
                .and_then(|()| voice.say(&text, lang, &who, speed, steps, &waits)),
            _ => Ok(Some(vec![])),
        };
        let sound = match sound {
            Ok(Some(s)) => s,
            Ok(None) => continue,
            Err(e) => return lock(&s.deck).failed(e),
        };
        let long = sound.len() as f32 / made::RATE as f32;
        // it has to be faster than one listens
        if long > 0. && begun.elapsed().as_secs_f32() > long * 0.7 {
            steps = FEWER
        }
        let rate = lock(&s.deck).rate;
        let sound = resampled(&sound, made::RATE, rate);
        lock(&s.deck).made(turn, sound)
    }
}
fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let first = args.next();
    match first.as_deref().and_then(Path::to_str) {
        Some("--get") => return gets(),
        Some("--here") => return ExitCode::from(voices::find().is_none() as u8),
        Some(o) if o.starts_with('-') => {
            eprintln!("argonaut-speak: there is no {o}");
            return ExitCode::from(2);
        }
        _ => {}
    }
    let Some(dir) = first.or_else(voices::find) else {
        tell(&Told::Failed("the voice is not here yet".into()));
        return ExitCode::FAILURE;
    };
    let file = args.next();
    let s = Arc::new(Shared {
        deck: Mutex::new(Deck::new(made::RATE)),
        how: Mutex::new(How {
            voice: "F1".into(),
            speed: 1.,
            tongues: Tongues::default(),
        }),
        more: Condvar::new(),
    });
    // as long as it is held, it is heard
    let card = match &file {
        Some(_) => None,
        None => match card::open(&s) {
            Ok(c) => Some(c),
            Err(e) => {
                tell(&Told::Failed(e));
                return ExitCode::FAILURE;
            }
        },
    };
    thread::spawn({
        let s = s.clone();
        move || hears(&s)
    });
    thread::spawn({
        let s = s.clone();
        move || makes(&s, &dir)
    });
    if let Some(file) = file {
        return card::to_file(&s, &file);
    }
    loop {
        thread::sleep(TICK);
        let (news, over) = {
            let mut deck = lock(&s.deck);
            (deck.news(), deck.over())
        };
        let failed = news.iter().any(|t| matches!(t, Told::Failed(_)));
        // nobody listens to what it tells: the window is gone
        if !news.iter().all(tell) || failed {
            return ExitCode::FAILURE;
        }
        if over {
            drop(card);
            return ExitCode::SUCCESS;
        }
    }
}
