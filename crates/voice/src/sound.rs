//! What was heard, and how whisper wants it: one channel, 16000 times a second.
use std::{
    f32::consts::PI,
    fs::OpenOptions,
    io::{self, BufWriter, Write},
    path::Path,
};

pub const RATE: u32 = 16_000;
/// Quieter than this there is nobody: out of silence whisper makes up words.
const QUIET: f32 = 0.008;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// one channel, from -1 to 1
    pub samples: Vec<f32>,
    pub rate: u32,
}
impl Sound {
    pub fn silent(&self) -> bool {
        self.samples.iter().all(|s| s.abs() < QUIET)
    }
    /// Not even a hum: it is switched off, or this program may not listen.
    pub fn dead(&self) -> bool {
        self.samples.iter().all(|s| *s == 0.)
    }
    /// A file that nobody else may read.
    pub fn write(&self, to: &Path) -> io::Result<()> {
        let samples = resampled(&self.samples, self.rate, RATE);
        let mut open = OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        let mut out = BufWriter::new(open.open(to)?);
        let bytes = samples.len() as u32 * 2;
        out.write_all(b"RIFF")?;
        out.write_all(&(36 + bytes).to_le_bytes())?;
        out.write_all(b"WAVEfmt ")?;
        out.write_all(&16u32.to_le_bytes())?;
        // plain numbers, one channel
        out.write_all(&1u16.to_le_bytes())?;
        out.write_all(&1u16.to_le_bytes())?;
        out.write_all(&RATE.to_le_bytes())?;
        out.write_all(&(RATE * 2).to_le_bytes())?;
        out.write_all(&2u16.to_le_bytes())?;
        out.write_all(&16u16.to_le_bytes())?;
        out.write_all(b"data")?;
        out.write_all(&bytes.to_le_bytes())?;
        for s in samples {
            let n = (s.clamp(-1., 1.) * f32::from(i16::MAX)) as i16;
            out.write_all(&n.to_le_bytes())?
        }
        out.flush()
    }
}
fn common(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { common(b, a % b) }
}
/// How many waves of the filter are looked at on each side.
const WAVES: f32 = 12.;

/// The same sound at another rate. What is too high for it is taken out before, it would come back as a hiss.
pub fn resampled(from: &[f32], rate: u32, to: u32) -> Vec<f32> {
    if rate == to || rate == 0 || to == 0 || from.is_empty() {
        return from.to_vec();
    }
    let part = common(rate, to);
    // the places between two numbers come again after so many steps
    let (up, down) = ((to / part) as usize, (rate / part) as usize);
    let cut = (to as f32 / rate as f32).min(1.) * 0.94;
    let half = (WAVES / cut).ceil() as isize;
    let tables: Vec<Vec<f32>> = (0..up)
        .map(|n| {
            let between = (n * down % up) as f32 / up as f32;
            let table: Vec<f32> = (-half + 1..=half)
                .map(|k| {
                    let x = k as f32 - between;
                    let wave = if x.abs() < 1e-6 {
                        1.
                    } else {
                        (PI * x * cut).sin() / (PI * x * cut)
                    };
                    wave * (0.5 + 0.5 * (PI * x / (half as f32 + 1.)).cos())
                })
                .collect();
            let sum: f32 = table.iter().sum();
            table.into_iter().map(|w| w / sum).collect()
        })
        .collect();
    (0..from.len() * up / down)
        .map(|n| {
            let first = (n * down / up) as isize - half + 1;
            tables[n % up]
                .iter()
                .enumerate()
                .filter_map(|(i, w)| Some(from.get(usize::try_from(first + i as isize).ok()?)? * w))
                .sum()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32) -> Vec<f32> {
        (0..rate)
            .map(|n| (2. * PI * hz * n as f32 / rate as f32).sin() * 0.5)
            .collect()
    }
    fn loud(s: &[f32]) -> f32 {
        // not the ends, they have less around them
        let s = &s[200..s.len() - 200];
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn speech_stays_and_what_is_higher_goes() {
        for rate in [48_000, 44_100, 96_000, 8_000] {
            let low = resampled(&tone(1000., rate), rate, RATE);
            assert_eq!(low.len(), RATE as usize);
            let same = tone(1000., RATE);
            let off = low[200..15_800]
                .iter()
                .zip(&same[200..15_800])
                .map(|(a, b)| (a - b).abs())
                .fold(0., f32::max);
            assert!(off < 0.01, "{rate}: off by {off}");
        }
        let high = resampled(&tone(11_000., 48_000), 48_000, RATE);
        assert!(loud(&high) < 0.002, "{}", loud(&high));
    }
    #[test]
    fn a_file_is_what_whisper_reads() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("a.wav");
        let s = Sound {
            samples: tone(300., RATE),
            rate: RATE,
        };
        s.write(&at).unwrap();
        let all = std::fs::read(&at).unwrap();
        assert_eq!(&all[..4], b"RIFF");
        let n = |at: usize| u32::from_le_bytes(all[at..at + 4].try_into().unwrap());
        assert_eq!((n(4), n(24), n(40)), (32_036, 16_000, 32_000));
        assert_eq!(all.len(), 44 + 32_000);
        let one = i16::from_le_bytes([all[44 + 34], all[44 + 35]]);
        assert!((f32::from(one) / 32768. - s.samples[17]).abs() < 0.001);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&at).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "others can read it");
        }
        assert!(s.write(&at).is_err(), "it writes over nothing");
    }
    #[test]
    fn silence_is_known() {
        let hum = |n: f32| Sound {
            samples: vec![0., n, -n],
            rate: RATE,
        };
        assert!(hum(0.004).silent() && !hum(0.02).silent());
        assert!(hum(0.).dead() && !hum(0.0001).dead());
    }
}
