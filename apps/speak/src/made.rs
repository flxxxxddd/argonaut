//! Words become sound. Four small networks do it: how long it takes, what the letters are like, the sound drawn out of
//! noise step by step, and the waves of it.
use std::{collections::HashMap, fs, path::Path};

use rten::{Model, RunOptions, ValueOrView};
use rten_tensor::{Tensor, prelude::*};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

/// How often in a second there is a number of the sound.
pub const RATE: u32 = 44_100;
/// So many of them come out of one piece of what is drawn.
const PIECE: usize = 512 * 6;
/// How many numbers describe a piece.
const DEEP: usize = 24 * 6;
/// The voice gets worse with much at once.
const MOST: usize = 260;
/// It speaks a little slowly by itself.
const PACE: f32 = 1.05;

struct Who {
    /// how they speak, and how fast
    sound: Tensor<f32>,
    pace: Tensor<f32>,
}
pub struct Voice {
    long: Model,
    letters: Model,
    draws: Model,
    waves: Model,
    /// the number of each letter
    index: Vec<i32>,
    who: HashMap<String, Who>,
}
fn model(dir: &Path, name: &str) -> Result<Model, String> {
    Model::load_file(dir.join(name)).map_err(|e| format!("{name} could not be read: {e}"))
}
fn json(at: &Path) -> Result<Value, String> {
    let all = fs::read(at).map_err(|e| format!("{}: {e}", at.display()))?;
    serde_json::from_slice(&all).map_err(|e| format!("{}: {e}", at.display()))
}
fn numbers(v: &Value, out: &mut Vec<f32>) {
    match v {
        Value::Array(a) => a.iter().for_each(|v| numbers(v, out)),
        v => out.push(v.as_f64().unwrap_or_default() as f32),
    }
}
fn table(v: &Value) -> Option<Tensor<f32>> {
    let shape: Vec<usize> = v["dims"]
        .as_array()?
        .iter()
        .filter_map(|d| Some(d.as_u64()? as usize))
        .collect();
    let mut all = vec![];
    numbers(&v["data"], &mut all);
    (shape.iter().product::<usize>() == all.len()).then(|| Tensor::from_data(&shape[..], all))
}
/// Numbers that look like chance, and are the same for the same text: then it sounds the same again.
struct Noise(u64);
impl Noise {
    fn of(text: &str) -> Self {
        let n = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |n, b| {
            (n ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
        Self(n | 1)
    }
    fn even(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }
    /// Most of them are near zero.
    fn next(&mut self) -> f32 {
        let (a, b) = (self.even().max(1e-12), self.even());
        ((-2. * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()) as f32
    }
}

impl Voice {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let index = json(&dir.join("unicode_indexer.json"))?;
        let index = index.as_array().ok_or("the letters could not be read")?;
        Ok(Self {
            long: model(dir, "duration_predictor.onnx")?,
            letters: model(dir, "text_encoder.onnx")?,
            draws: model(dir, "vector_estimator.onnx")?,
            waves: model(dir, "vocoder.onnx")?,
            index: index
                .iter()
                .map(|n| n.as_i64().unwrap_or(-1) as i32)
                .collect(),
            who: HashMap::new(),
        })
    }
    /// The file of a voice is read when somebody wants it.
    pub fn meet(&mut self, dir: &Path, who: &str) -> Result<(), String> {
        if self.who.contains_key(who) {
            return Ok(());
        }
        if !who.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(format!("there is no voice {who}"));
        }
        let v = json(&dir.join(format!("{who}.json")))?;
        let it = table(&v["style_ttl"]).zip(table(&v["style_dp"]));
        let (sound, pace) = it.ok_or(format!("the voice {who} could not be read"))?;
        self.who.insert(who.into(), Who { sound, pace });
        Ok(())
    }
    /// What the voice knows of a text. Letters that it does not know are left out.
    fn spelled(&self, text: &str, lang: &str) -> Vec<i32> {
        let text: String = text.nfkd().collect();
        format!("<{lang}>{text}</{lang}>")
            .chars()
            .filter_map(|c| self.index.get(c as usize).copied().filter(|n| *n >= 0))
            .collect()
    }
    /// The sound of a text. `steps`: with more of them it is cleaner and takes longer.
    pub fn say(
        &self,
        text: &str,
        lang: &str,
        who: &str,
        speed: f32,
        steps: usize,
        waits: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<f32>>, String> {
        let mut all = vec![];
        for part in parts(text, MOST) {
            match self.part(&part, lang, who, speed, steps, waits)? {
                Some(sound) => all.extend(sound),
                None => return Ok(None),
            }
        }
        Ok(Some(all))
    }
    fn part(
        &self,
        text: &str,
        lang: &str,
        who: &str,
        speed: f32,
        steps: usize,
        waits: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<f32>>, String> {
        let who = self.who.get(who).ok_or("nobody speaks")?;
        let spelled = self.spelled(text, lang);
        let n = spelled.len();
        let text_ids = Tensor::from_data(&[1, n], spelled);
        let text_mask = Tensor::from_data(&[1, 1, n], vec![1_f32; n]);
        let long = run(
            &self.long,
            vec![
                ("text_ids", (&text_ids).into()),
                ("style_dp", (&who.pace).into()),
                ("text_mask", (&text_mask).into()),
            ],
            "duration",
        )?;
        let seconds = long.iter().next().copied().unwrap_or_default();
        let seconds = seconds / (speed.clamp(0.5, 2.5) * PACE);
        if !(0.02..120.).contains(&seconds) {
            return Err(format!("it would take {seconds} seconds"));
        }
        let text_emb = run(
            &self.letters,
            vec![
                ("text_ids", (&text_ids).into()),
                ("style_ttl", (&who.sound).into()),
                ("text_mask", (&text_mask).into()),
            ],
            "text_emb",
        )?;
        let many = (seconds * RATE as f32) as usize;
        let pieces = many.div_ceil(PIECE);
        let mut noise = Noise::of(text);
        let first = (0..DEEP * pieces).map(|_| noise.next()).collect::<Vec<_>>();
        let mut drawn = Tensor::from_data(&[1, DEEP, pieces], first);
        let mask = Tensor::from_data(&[1, 1, pieces], vec![1_f32; pieces]);
        let all = Tensor::from_data(&[1], vec![steps as f32]);
        for step in 0..steps {
            if !waits() {
                return Ok(None);
            }
            let step = Tensor::from_data(&[1], vec![step as f32]);
            drawn = run(
                &self.draws,
                vec![
                    ("noisy_latent", (&drawn).into()),
                    ("text_emb", (&text_emb).into()),
                    ("style_ttl", (&who.sound).into()),
                    ("latent_mask", (&mask).into()),
                    ("text_mask", (&text_mask).into()),
                    ("current_step", (&step).into()),
                    ("total_step", (&all).into()),
                ],
                "denoised_latent",
            )?
        }
        let sound = run(&self.waves, vec![("latent", (&drawn).into())], "wav_tts")?;
        let mut sound: Vec<f32> = sound.iter().copied().take(many).collect();
        trim(&mut sound);
        soften(&mut sound);
        Ok(Some(sound))
    }
}
fn run(model: &Model, with: Vec<(&str, ValueOrView)>, want: &str) -> Result<Tensor<f32>, String> {
    let wrong = |e: &dyn std::fmt::Display| format!("the voice does not work: {e}");
    let with = with
        .into_iter()
        .map(|(name, v)| Ok((model.node_id(name)?, v)))
        .collect::<Result<Vec<_>, rten::RunError>>()
        .map_err(|e| wrong(&e))?;
    let want = model.node_id(want).map_err(|e| wrong(&e))?;
    let mut out = model
        .run(with, &[want], Some(RunOptions::default()))
        .map_err(|e| wrong(&e))?;
    out.remove(0).try_into().map_err(|e| wrong(&e))
}
/// No crack where it begins and ends.
fn soften(sound: &mut [f32]) {
    let n = (RATE as usize / 200).min(sound.len() / 2);
    let len = sound.len();
    for i in 0..n {
        let k = i as f32 / n as f32;
        sound[i] *= k;
        sound[len - 1 - i] *= k
    }
}
/// The model is quiet for a while before and after what it says. How long it rests is not its to decide.
fn trim(sound: &mut Vec<f32>) {
    let (before, after) = (RATE as usize * 30 / 1000, RATE as usize * 90 / 1000);
    let peak = sound.iter().fold(0_f32, |p, s| p.max(s.abs()));
    let heard = |s: &f32| s.abs() > peak * 0.02;
    let Some(last) = sound.iter().rposition(heard) else {
        return;
    };
    sound.truncate(last + 1 + after);
    let first = sound.iter().position(heard).unwrap_or_default();
    sound.drain(..first.saturating_sub(before));
}
/// A long text in pieces, cut where one would take a breath.
fn parts(text: &str, most: usize) -> Vec<String> {
    let mut out = vec![];
    let mut now = String::new();
    let mut long = 0;
    for word in text.split_inclusive(' ') {
        let n = word.chars().count();
        // after half of it a comma is good enough, at the end anything
        let breath = now
            .trim_end()
            .ends_with([',', ';', ':', '.', '!', '?', '、', '。']);
        if long > 0 && (long + n > most || long > most / 2 && breath) {
            out.push(std::mem::take(&mut now).trim().to_owned());
            long = 0
        }
        // without any space in it
        if n > most {
            let all: Vec<char> = word.chars().collect();
            out.extend(all.chunks(most).map(|c| c.iter().collect::<String>()));
            continue;
        }
        now += word;
        long += n
    }
    if !now.trim().is_empty() {
        out.push(now.trim().to_owned())
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_quiet_around_it_is_short() {
        let n = RATE as usize / 2;
        let mut all = [vec![0.001; n], vec![0.5; n], vec![-0.001; n]].concat();
        trim(&mut all);
        assert_eq!(all.len(), n + RATE as usize * 120 / 1000);
        let mut all = vec![0.; 100];
        trim(&mut all);
        assert_eq!(all.len(), 100)
    }
    #[test]
    fn a_long_text_is_cut_where_one_breathes() {
        assert_eq!(parts("Short one.", 40), ["Short one."]);
        let all = parts(
            "one two three four five, six seven eight nine ten eleven",
            40,
        );
        assert_eq!(
            all,
            [
                "one two three four five,",
                "six seven eight nine ten eleven"
            ]
        );
        let all = parts(&"word ".repeat(30), 40);
        assert!(all.iter().all(|p| p.chars().count() <= 40), "{all:?}");
        assert_eq!(all.join(" "), "word ".repeat(30).trim());
        assert_eq!(parts(&"字".repeat(90), 40).len(), 3);
        assert!(parts(" ", 40).is_empty());
    }
    #[test]
    fn the_same_text_has_the_same_noise() {
        let some = |t: &str| {
            let mut n = Noise::of(t);
            (0..2000).map(|_| n.next()).collect::<Vec<_>>()
        };
        assert_eq!(some("a"), some("a"));
        assert_ne!(some("a"), some("b"));
        let all = some("so");
        let mean = all.iter().sum::<f32>() / 2000.;
        let wide = (all.iter().map(|x| x * x).sum::<f32>() / 2000.).sqrt();
        assert!(mean.abs() < 0.1 && (wide - 1.).abs() < 0.1, "{mean} {wide}");
    }
    #[test]
    fn it_begins_and_ends_softly() {
        let mut s = vec![1.; 4410];
        soften(&mut s);
        assert_eq!((s[0], s[4409], s[2000]), (0., 0., 1.));
        soften(&mut []);
    }
}
