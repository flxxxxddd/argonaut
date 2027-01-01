//! Where the sound goes: to the speakers that the system has chosen, or into a file.
use std::{path::Path, process::ExitCode, sync::Arc, thread, time::Duration};

use argonaut_voice::{Sound, wire::Told};
use cpal::{
    ErrorKind, FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::{Shared, lock, tell};

pub fn open(s: &Arc<Shared>) -> Result<Stream, String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("there is nothing to hear it with")?;
    let config = device
        .default_output_config()
        .map_err(|e| format!("the speakers do not work: {e}"))?;
    lock(&s.deck).rate = config.sample_rate();
    match config.sample_format() {
        SampleFormat::F32 => play::<f32>(&device, config, s),
        SampleFormat::I16 => play::<i16>(&device, config, s),
        SampleFormat::I32 => play::<i32>(&device, config, s),
        SampleFormat::U8 => play::<u8>(&device, config, s),
        SampleFormat::I8 => play::<i8>(&device, config, s),
        SampleFormat::U16 => play::<u16>(&device, config, s),
        SampleFormat::F64 => play::<f64>(&device, config, s),
        other => {
            return Err(format!(
                "the speakers want {other}, which is not known here"
            ));
        }
    }
    .map_err(|e| format!("the speakers do not work: {e}"))
}
fn play<T: SizedSample + FromSample<f32> + 'static>(
    device: &cpal::Device,
    config: SupportedStreamConfig,
    s: &Arc<Shared>,
) -> Result<Stream, cpal::Error> {
    let many = usize::from(config.channels()).max(1);
    let (deck, trouble) = (s.clone(), s.clone());
    let stream = device.build_output_stream(
        config.into(),
        move |out: &mut [T], _: &_| {
            let mut deck = lock(&deck.deck);
            for at in out.chunks_exact_mut(many) {
                at.fill(T::from_sample(deck.take()))
            }
        },
        move |e| {
            // a hole in the sound, or another device that took over: it goes on
            let small = matches!(
                e.kind(),
                ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
            );
            if !small {
                lock(&trouble.deck).failed("the speakers are gone".into())
            }
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}
/// All of it as fast as it is made, and no one hears it.
pub fn to_file(s: &Shared, to: &Path) -> ExitCode {
    let mut sound = Sound {
        samples: vec![],
        rate: lock(&s.deck).rate,
    };
    loop {
        let (news, over) = {
            let mut deck = lock(&s.deck);
            while deck.sounds() {
                let n = deck.take();
                sound.samples.push(n)
            }
            (deck.news(), deck.over())
        };
        let failed = news.iter().any(|t| matches!(t, Told::Failed(_)));
        if !news.iter().all(tell) || failed {
            return ExitCode::FAILURE;
        }
        if over {
            break;
        }
        thread::sleep(Duration::from_millis(5))
    }
    match sound.write(to) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("argonaut-speak: {e}");
            ExitCode::FAILURE
        }
    }
}
