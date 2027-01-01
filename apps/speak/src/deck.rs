//! What is heard, and what comes next: the one who makes the sound puts it here, and the card that plays it takes it.
use std::{collections::VecDeque, sync::Arc};

use argonaut_voice::wire::{Ring, Told};

/// More than this is not made ahead, in seconds: a change of the speed or a jump should be heard soon.
const AHEAD: f32 = 14.;
/// So many seconds of what was made are kept, so a step to the next sentence or back is heard at once.
const KEPT: usize = 120;

pub struct Text {
    pub id: u64,
    pub text: String,
    /// quiet after it, in milliseconds
    pub rest: u32,
}
#[derive(Clone)]
struct Piece {
    id: u64,
    sound: Arc<[f32]>,
    /// how much of it is the text itself
    said: usize,
    at: usize,
}
#[derive(Default)]
pub struct Deck {
    /// numbers in a second, as the card wants them
    pub rate: u32,
    /// all that was ever said to it, for the way back
    texts: Vec<Text>,
    next: usize,
    /// another one after a jump: what was being made then is thrown away
    turn: u64,
    /// the text that is being made, and how it is read there
    makes: Option<(usize, u64)>,
    /// another one for another voice or speed
    how: u64,
    ready: VecDeque<Piece>,
    /// what was made, the oldest first
    kept: VecDeque<Piece>,
    /// the end of what was left with a jump
    tail: VecDeque<f32>,
    paused: bool,
    hushed: bool,
    /// nothing will be said any more
    pub shut: bool,
    /// from 0 to 1, so that it never stops with a crack
    gain: f32,
    ring: VecDeque<f32>,
    told: Vec<Told>,
    peak: f32,
    /// it was told that all is read
    quiet: bool,
}
impl Deck {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            quiet: true,
            ..Default::default()
        }
    }
    pub fn say(&mut self, t: Text) {
        self.quiet = false;
        self.texts.push(t)
    }
    /// On from this text. What is heard now ends.
    pub fn from(&mut self, id: u64) {
        let Some(at) = self.texts.iter().position(|t| t.id == id) else {
            return;
        };
        self.fade();
        self.next = at;
        self.ready.clear();
        while let Some(t) = self.texts.get(self.next)
            && let Some(p) = self.kept.iter().find(|p| p.id == t.id)
        {
            self.ready.push_back(p.clone());
            self.next += 1
        }
        // it may be just the one that is made already
        if self.makes != Some((self.next, self.how)) {
            self.turn += 1;
            self.makes = None
        }
        self.gain = 0.;
        self.quiet = false
    }
    /// From now on it is read in another way. What is heard goes on until somebody jumps.
    pub fn anew(&mut self) {
        self.how += 1;
        self.kept.clear()
    }
    /// What is heard goes on for a moment while it gets silent.
    fn fade(&mut self) {
        let Some(p) = self.ready.front().filter(|p| p.at > 0) else {
            return;
        };
        let n = self.rate as usize * 30 / 1000;
        let end = p.sound[p.at..].iter().take(n).enumerate();
        let gain = self.gain;
        self.tail = end
            .map(|(i, v)| v * gain * (1. - i as f32 / n as f32))
            .collect()
    }
    pub fn pause(&mut self, on: bool) {
        self.paused = on
    }
    pub fn hush(&mut self) {
        self.hushed = true;
        self.ring.clear()
    }
    pub fn ring(&mut self, r: Ring) {
        self.ring = chime(r, self.rate).into()
    }
    /// The next text that has to be made, when it is time for it.
    pub fn wants(&mut self) -> Option<(u64, u64, String)> {
        let left: usize = self.ready.iter().map(|p| p.sound.len() - p.at).sum();
        if self.makes.is_some() || self.hushed || left as f32 > AHEAD * self.rate as f32 {
            return None;
        }
        let t = self.texts.get(self.next)?;
        self.makes = Some((self.next, self.how));
        Some((self.turn, t.id, t.text.clone()))
    }
    /// Nobody has jumped away from what is made in this turn.
    pub fn waits(&self, turn: u64) -> bool {
        turn == self.turn
    }
    /// It is made. Without a sound there was nothing to say in it.
    pub fn made(&mut self, turn: u64, mut sound: Vec<f32>) {
        if !self.waits(turn) {
            return;
        }
        let t = &self.texts[self.next];
        self.next += 1;
        let made = self.makes.take();
        if sound.is_empty() {
            return self.told.push(Told::Ends(t.id));
        }
        let said = sound.len();
        sound.resize(said + t.rest as usize * self.rate as usize / 1000, 0.);
        let piece = Piece {
            id: t.id,
            sound: sound.into(),
            said,
            at: 0,
        };
        if made.is_some_and(|(_, how)| how == self.how) {
            self.kept.push_back(piece.clone());
            let mut all: usize = self.kept.iter().map(|p| p.sound.len()).sum();
            while all > KEPT * self.rate as usize
                && let Some(old) = self.kept.pop_front()
            {
                all -= old.sound.len()
            }
        }
        self.ready.push_back(piece)
    }
    pub fn failed(&mut self, what: String) {
        self.told.push(Told::Failed(what))
    }
    /// The next number for the card.
    pub fn take(&mut self) -> f32 {
        // thirty milliseconds from loud to silent
        let step = 1. / (self.rate as f32 * 0.03);
        let on = !self.paused && !self.hushed;
        self.gain = (self.gain + if on { step } else { -step }).clamp(0., 1.);
        let mut out = 0.;
        if self.gain > 0.
            && let Some(p) = self.ready.front_mut()
        {
            if p.at == 0 {
                let ms = (p.said as u64 * 1000 / u64::from(self.rate.max(1))) as u32;
                self.told.push(Told::Begins { id: p.id, ms })
            }
            out = p.sound[p.at] * self.gain;
            p.at += 1;
            if p.at == p.said {
                self.told.push(Told::Ends(p.id))
            }
            if p.at == p.sound.len() {
                self.ready.pop_front();
            }
        }
        out += self.tail.pop_front().unwrap_or_default();
        out += self.ring.pop_front().unwrap_or_default();
        self.peak = self.peak.max(out.abs());
        out.clamp(-1., 1.)
    }
    /// What has happened since this was asked the last time.
    pub fn news(&mut self) -> Vec<Told> {
        let mut out = std::mem::take(&mut self.told);
        let peak = std::mem::take(&mut self.peak);
        if !self.ready.is_empty() && !self.paused || peak > 0. {
            out.push(Told::Loud((peak * 100.).round() / 100.))
        }
        if !self.quiet && self.next == self.texts.len() && self.ready.is_empty() {
            self.quiet = true;
            out.push(Told::Quiet)
        }
        out
    }
    /// There is something to be heard.
    pub fn sounds(&self) -> bool {
        let text = !self.ready.is_empty() && !self.paused;
        (text || !self.ring.is_empty() || self.gain > 0. && self.hushed) && !self.over()
    }
    /// Nothing is heard any more, and nothing will be.
    pub fn over(&self) -> bool {
        self.hushed && self.gain == 0. || self.shut && self.quiet && self.ring.is_empty()
    }
}
/// Two soft notes: up, it listens; down, it waits.
fn chime(r: Ring, rate: u32) -> Vec<f32> {
    let notes = match r {
        Ring::Listens => [587.33, 880.],
        Ring::Waits => [783.99, 587.33],
    };
    let long = (rate as f32 * 0.34) as usize;
    let second = (rate as f32 * 0.11) as usize;
    (0..long)
        .map(|i| {
            let one = |from: usize, hz: f32| {
                let Some(i) = i.checked_sub(from) else {
                    return 0.;
                };
                let t = i as f32 / rate as f32;
                let wave = std::f32::consts::TAU * hz * t;
                // it comes at once and fades like something that was struck
                (t / 0.006).min(1.) * (-t * 16.).exp() * (wave.sin() + 0.25 * (2. * wave).sin())
            };
            let end = (long - i) as f32 / (rate as f32 * 0.03);
            0.13 * (one(0, notes[0]) + one(second, notes[1])) * end.min(1.)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const RATE: u32 = 1000;
    fn deck(n: u64) -> Deck {
        let mut d = Deck::new(RATE);
        for id in 1..=n {
            d.say(Text {
                id,
                text: format!("text {id}"),
                rest: 100,
            })
        }
        d
    }
    fn make(d: &mut Deck, ms: usize) -> u64 {
        let (turn, id, _) = d.wants().unwrap();
        d.made(turn, vec![0.5; ms]);
        id
    }
    fn play(d: &mut Deck, ms: usize) -> f32 {
        (0..ms).map(|_| d.take()).fold(0., f32::max)
    }
    fn news(d: &mut Deck) -> Vec<Told> {
        let all = d.news().into_iter();
        all.filter(|t| !matches!(t, Told::Loud(_))).collect()
    }

    #[test]
    fn texts_are_heard_one_after_the_other() {
        let mut d = deck(2);
        assert_eq!(make(&mut d, 400), 1);
        assert_eq!(make(&mut d, 300), 2);
        assert!(d.wants().is_none());
        assert_eq!(play(&mut d, 200), 0.5);
        assert_eq!(news(&mut d), [Told::Begins { id: 1, ms: 400 }]);
        // it is over before the quiet that follows
        play(&mut d, 200);
        assert_eq!(news(&mut d), [Told::Ends(1)]);
        assert_eq!(play(&mut d, 100), 0.);
        play(&mut d, 400);
        let end = [Told::Begins { id: 2, ms: 300 }, Told::Ends(2), Told::Quiet];
        assert_eq!(news(&mut d), end);
        assert!(!d.over(), "more may come");
        d.shut = true;
        assert!(d.over())
    }
    #[test]
    fn what_was_made_is_heard_at_once_after_a_jump() {
        let mut d = deck(4);
        make(&mut d, 400);
        make(&mut d, 400);
        play(&mut d, 50);
        let (third, id, _) = d.wants().unwrap();
        // back, and the one that is being made is still the next that is missing
        d.from(1);
        assert!(play(&mut d, 100) >= 0.5);
        assert!(d.waits(third));
        d.made(third, vec![0.5; 10]);
        assert_eq!(id, 3);
        d.from(2);
        play(&mut d, 100);
        let begun = Told::Begins { id: 2, ms: 400 };
        assert_eq!(news(&mut d).last(), Some(&begun));
        // the last one was never made, and nobody waits for anything else
        d.from(4);
        assert_eq!(make(&mut d, 10), 4);
        d.from(99);
        play(&mut d, 200);
        assert_eq!(news(&mut d).last(), Some(&Told::Quiet));
        // and back once all of it was read
        d.from(2);
        assert!(play(&mut d, 50) > 0.)
    }
    #[test]
    fn what_nobody_waits_for_is_not_heard() {
        let mut d = deck(3);
        let (first, ..) = d.wants().unwrap();
        d.from(3);
        assert!(!d.waits(first));
        d.made(first, vec![0.9; 50]);
        assert_eq!(make(&mut d, 400), 3);
        assert_eq!(play(&mut d, 100), 0.5)
    }
    #[test]
    fn another_voice_makes_it_anew() {
        let mut d = deck(2);
        make(&mut d, 400);
        let (old, ..) = d.wants().unwrap();
        d.anew();
        d.from(1);
        assert!(!d.waits(old));
        assert_eq!(make(&mut d, 400), 1)
    }
    #[test]
    fn a_jump_makes_no_crack() {
        let mut d = deck(2);
        make(&mut d, 400);
        make(&mut d, 400);
        play(&mut d, 100);
        let mut all = vec![d.take()];
        d.from(2);
        all.extend((0..60).map(|_| d.take()));
        assert!(
            all.windows(2).all(|w| (w[0] - w[1]).abs() < 0.04),
            "{all:?}"
        )
    }
    #[test]
    fn only_the_last_two_minutes_are_kept() {
        let mut d = deck(20);
        for _ in 0..20 {
            make(&mut d, 9_900);
            play(&mut d, 9_990);
        }
        assert_eq!(d.kept.len(), 12);
        d.from(1);
        assert_eq!(make(&mut d, 10), 1)
    }
    #[test]
    fn a_pause_keeps_the_place() {
        let mut d = deck(1);
        make(&mut d, 400);
        play(&mut d, 100);
        d.pause(true);
        play(&mut d, 60);
        assert_eq!(play(&mut d, 1000), 0.);
        assert_eq!(news(&mut d), [Told::Begins { id: 1, ms: 400 }]);
        d.pause(false);
        play(&mut d, 400);
        assert_eq!(news(&mut d), [Told::Ends(1), Told::Quiet])
    }
    #[test]
    fn silence_comes_without_a_crack() {
        let mut d = deck(1);
        make(&mut d, 400);
        play(&mut d, 100);
        d.hush();
        let all: Vec<f32> = (0..40).map(|_| d.take()).collect();
        assert!(all.windows(2).all(|w| (w[0] - w[1]).abs() < 0.03));
        assert!(d.over())
    }
    #[test]
    fn nothing_to_say_is_passed_over() {
        let mut d = deck(2);
        make(&mut d, 0);
        make(&mut d, 0);
        assert_eq!(news(&mut d), [Told::Ends(1), Told::Ends(2), Told::Quiet])
    }
    #[test]
    fn it_does_not_make_everything_ahead() {
        let mut d = deck(3);
        make(&mut d, 15_000);
        assert!(d.wants().is_none());
        play(&mut d, 2000);
        assert!(d.wants().is_some())
    }
    #[test]
    fn a_ring_is_short_and_soft() {
        for r in [Ring::Listens, Ring::Waits] {
            let all = chime(r, 48_000);
            assert!(all.iter().all(|s| s.abs() < 0.35));
            assert!(all[0].abs() < 0.01 && all[all.len() - 1].abs() < 0.01)
        }
        let mut d = Deck::new(48_000);
        d.ring(Ring::Listens);
        assert!(play(&mut d, 2000) > 0.05);
        assert!(!d.over())
    }
}
