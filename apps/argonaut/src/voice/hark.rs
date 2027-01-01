//! When somebody begins to speak, and when they have ended: only from how loud it is, against what is always there in a
//! room.
use std::time::{Duration, Instant};

/// Who thinks for a moment has not ended.
const PAUSE: Duration = Duration::from_millis(1400);
/// Then nobody is there any more.
const ALONE: Duration = Duration::from_secs(75);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hears {
    Nothing,
    Speech,
    /// what was said is said
    End,
    Nobody,
}
pub struct Hark {
    /// how loud it is when nobody speaks
    floor: f32,
    /// a door is loud once, a word for longer
    score: u32,
    since: Instant,
    /// when it was loud the last time, once somebody has spoken
    last: Option<Instant>,
}
impl Hark {
    pub fn new(now: Instant) -> Self {
        Self {
            floor: 0.01,
            score: 0,
            since: now,
            last: None,
        }
    }
    /// `level` is the loudest since the last time, about sixteen times in a second.
    pub fn hear(&mut self, level: f32, now: Instant) -> Hears {
        let loud = level > (self.floor * 3.5).max(0.018);
        // down at once, up slowly: a word must not become what is always there
        let part = if level < self.floor { 0.3 } else { 0.01 };
        self.floor = (self.floor + (level - self.floor) * part).clamp(0.002, 0.08);
        self.score = match loud {
            true => (self.score + 1).min(6),
            false => self.score.saturating_sub(1),
        };
        match self.last {
            None if self.score >= 3 => {
                self.last = Some(now);
                Hears::Speech
            }
            None if now.duration_since(self.since) > ALONE => Hears::Nobody,
            None => Hears::Nothing,
            Some(_) if loud => {
                self.last = Some(now);
                Hears::Speech
            }
            Some(t) if now.duration_since(t) > PAUSE => Hears::End,
            Some(_) => Hears::Speech,
        }
    }
}
/// What whisper writes when it was only a noise: it knows that from the ends of films.
pub fn made_up(text: &str) -> bool {
    const ALL: [&str; 12] = [
        "продолжение следует",
        "субтитры",
        "спасибо за просмотр",
        "подписывайтесь на канал",
        "редактор субтитров",
        "до новых встреч",
        "thank you",
        "thanks for watching",
        "thank you for watching",
        "subtitles by",
        "you",
        "bye",
    ];
    let bare: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .collect();
    let bare = bare.trim();
    bare.is_empty()
        || ALL.iter().any(|a| {
            bare == *a
                || a.contains(' ') && bare.starts_with(a)
                || *a == "субтитры" && bare.starts_with(a)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    const TICK: Duration = Duration::from_millis(60);
    /// So many ticks at each of these levels, and what was heard at the end of them.
    fn hears(h: &mut Hark, now: &mut Instant, parts: &[(u32, f32)]) -> Hears {
        let mut out = Hears::Nothing;
        for (n, level) in parts {
            for i in 0..*n {
                *now += TICK;
                // no voice is even
                let level = level * if i % 3 == 0 { 0.6 } else { 1. };
                out = h.hear(level, *now);
                if out == Hears::End {
                    return out;
                }
            }
        }
        out
    }
    #[test]
    fn a_sentence_ends_with_a_pause() {
        let mut now = Instant::now();
        let mut h = Hark::new(now);
        assert_eq!(hears(&mut h, &mut now, &[(20, 0.006)]), Hears::Nothing);
        assert_eq!(hears(&mut h, &mut now, &[(20, 0.2)]), Hears::Speech);
        // a moment to think
        assert_eq!(
            hears(&mut h, &mut now, &[(15, 0.006), (20, 0.15)]),
            Hears::Speech
        );
        assert_eq!(hears(&mut h, &mut now, &[(30, 0.006)]), Hears::End);
    }
    #[test]
    fn a_knock_is_no_word() {
        let mut now = Instant::now();
        let mut h = Hark::new(now);
        assert_eq!(
            hears(&mut h, &mut now, &[(10, 0.005), (2, 0.8), (10, 0.005)]),
            Hears::Nothing
        );
    }
    #[test]
    fn a_loud_room_is_known_after_a_while() {
        let mut now = Instant::now();
        let mut h = Hark::new(now);
        // a fan
        hears(&mut h, &mut now, &[(5, 0.03)]);
        h = Hark {
            floor: h.floor,
            ..Hark::new(now)
        };
        hears(&mut h, &mut now, &[(30, 0.03)]);
        let mut h = Hark {
            floor: 0.03,
            ..Hark::new(now)
        };
        assert_eq!(hears(&mut h, &mut now, &[(40, 0.05)]), Hears::Nothing);
        assert_eq!(hears(&mut h, &mut now, &[(10, 0.3)]), Hears::Speech);
        assert_eq!(hears(&mut h, &mut now, &[(40, 0.05)]), Hears::End);
    }
    #[test]
    fn nobody_is_there_any_more() {
        let mut now = Instant::now();
        let mut h = Hark::new(now);
        assert_eq!(hears(&mut h, &mut now, &[(1300, 0.004)]), Hears::Nobody);
    }
    #[test]
    fn words_that_nobody_has_said_are_known() {
        for t in [
            "Продолжение следует...",
            "Субтитры сделал DimaTorzok",
            " you",
            "Thank you.",
            "...",
        ] {
            assert!(made_up(t), "{t}")
        }
        for t in [
            "Спасибо, теперь запусти тесты",
            "You are right",
            "Продолжай",
        ] {
            assert!(!made_up(t), "{t}")
        }
    }
}
