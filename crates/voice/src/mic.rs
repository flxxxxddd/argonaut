//! The microphone. It has a thread of its own, because a stream may not leave the one that it was made on.
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use cpal::{
    ErrorKind, FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::Sound;

#[derive(Default)]
struct Heard {
    samples: Mutex<Vec<f32>>,
    /// the loudest since it was asked last, as bits
    peak: AtomicU32,
    broken: AtomicBool,
}
/// It listens for as long as there is one.
pub struct Mic {
    heard: Arc<Heard>,
    rate: u32,
    /// the thread ends with it
    stop: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Mic {
    /// The one that the system has chosen. This takes a moment, so do not wait for it where a window is drawn.
    pub fn open() -> Result<Self, String> {
        let heard = Arc::new(Heard::default());
        let (stop, stopped) = mpsc::channel::<()>();
        let (says, hears) = mpsc::channel();
        let thread = thread::spawn({
            let heard = heard.clone();
            move || match open(heard) {
                Ok((stream, rate)) => {
                    if says.send(Ok(rate)).is_ok() {
                        // nothing is ever sent, the other end goes
                        let _ = stopped.recv();
                    }
                    drop(stream)
                }
                Err(e) => {
                    let _ = says.send(Err(e));
                }
            }
        });
        let rate = hears
            .recv()
            .unwrap_or_else(|_| Err("the microphone could not be read".into()))?;
        Ok(Self {
            heard,
            rate,
            stop: Some(stop),
            thread: Some(thread),
        })
    }
    /// How loud it was since this was asked the last time, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.heard.peak.swap(0, Ordering::Relaxed)).min(1.)
    }
    /// It was pulled out.
    pub fn broken(&self) -> bool {
        self.heard.broken.load(Ordering::Relaxed)
    }
    /// Nobody has spoken yet: of what was heard only the last moment is kept, a word may have begun in it.
    pub fn forget(&self, but: Duration) {
        let most = (self.rate as f32 * but.as_secs_f32()) as usize;
        let mut all = self.heard.samples.lock().unwrap_or_else(|e| e.into_inner());
        let more = all.len().saturating_sub(most);
        all.drain(..more);
    }
    /// All that was heard.
    pub fn finish(mut self) -> Sound {
        self.shut();
        let mut all = self.heard.samples.lock().unwrap_or_else(|e| e.into_inner());
        Sound {
            samples: std::mem::take(&mut all),
            rate: self.rate,
        }
    }
    fn shut(&mut self) {
        self.stop = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
impl Drop for Mic {
    fn drop(&mut self) {
        self.shut()
    }
}
fn open(heard: Arc<Heard>) -> Result<(Stream, u32), String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("there is no microphone")?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("the microphone could not be read: {e}"))?;
    let rate = config.sample_rate();
    let stream = match config.sample_format() {
        SampleFormat::F32 => listen::<f32>(&device, config, heard),
        SampleFormat::I16 => listen::<i16>(&device, config, heard),
        SampleFormat::I32 => listen::<i32>(&device, config, heard),
        SampleFormat::U8 => listen::<u8>(&device, config, heard),
        SampleFormat::I8 => listen::<i8>(&device, config, heard),
        SampleFormat::U16 => listen::<u16>(&device, config, heard),
        SampleFormat::F64 => listen::<f64>(&device, config, heard),
        other => {
            return Err(format!(
                "the microphone speaks {other}, which is not known here"
            ));
        }
    }
    .map_err(|e| format!("the microphone could not be read: {e}"))?;
    Ok((stream, rate))
}
fn listen<T: SizedSample + 'static>(
    device: &cpal::Device,
    config: SupportedStreamConfig,
    heard: Arc<Heard>,
) -> Result<Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let many = usize::from(config.channels()).max(1);
    let trouble = heard.clone();
    let stream = device.build_input_stream(
        config.into(),
        move |data: &[T], _: &_| {
            let mut all = heard.samples.lock().unwrap_or_else(|e| e.into_inner());
            let mut peak = f32::from_bits(heard.peak.load(Ordering::Relaxed));
            for at in data.chunks_exact(many) {
                let one = at.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / many as f32;
                peak = peak.max(one.abs());
                all.push(one)
            }
            heard.peak.store(peak.to_bits(), Ordering::Relaxed)
        },
        move |e| {
            // a hole in the sound, or another device that took over: it goes on
            let small = matches!(
                e.kind(),
                ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
            );
            if !small {
                trouble.broken.store(true, Ordering::Relaxed)
            }
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}
