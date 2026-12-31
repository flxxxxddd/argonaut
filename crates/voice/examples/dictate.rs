//! Listens for a while and writes down what was said: `dictate SECONDS [LANGUAGE [NAMES]]`.
use std::{thread, time::Duration};

use argonaut_voice::{Mic, Stop, hear};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |i: usize| args.get(i).map_or("", String::as_str);
    let long: u64 = word(0).parse().unwrap_or(5);
    let mic = Mic::open().expect("no microphone");
    for _ in 0..long * 10 {
        thread::sleep(Duration::from_millis(100));
        eprint!("{}", if mic.level() > 0.05 { "#" } else { "." })
    }
    let sound = mic.finish();
    eprintln!("\n{} samples at {}", sound.samples.len(), sound.rate);
    match hear(&sound, word(1), word(2), &Stop::default()) {
        Ok(text) => println!("{text}"),
        Err(e) => eprintln!("{e}"),
    }
}
