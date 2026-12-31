//! Files from the net: with their progress, continued after a break, and checked. It waits, so it is for a thread of
//! its own.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

use ring::digest;
use ureq::{Agent, http::Response};

/// What is loaded, and how it is known to be that.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<'a> {
    pub url: &'a str,
    pub bytes: u64,
    /// sha256, in small hex letters
    pub hash: &'a str,
}
const STEP: usize = 1 << 16;

fn agent() -> Agent {
    Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("argonaut")
        .build()
        .into()
}
fn get(url: &str, from: u64) -> Result<Response<ureq::Body>, String> {
    let ask = agent().get(url);
    let ask = if from > 0 {
        ask.header("Range", format!("bytes={from}-"))
    } else {
        ask
    };
    ask.call().map_err(|e| e.to_string())
}
/// A short text, not longer than `most` bytes.
pub fn text(url: &str, most: u64) -> Result<String, String> {
    let mut got = get(url, 0)?;
    let body = got.body_mut().with_config().limit(most);
    body.read_to_string().map_err(|e| e.to_string())
}
/// Loads it into `to`. What is there of it already is not loaded again, and nothing stands at `to` before all of it is
/// there and right. `on` hears how far it is, from 0 to 1, and can say that it is enough.
pub fn load(item: &Item, to: &Path, mut on: impl FnMut(f32) -> bool) -> Result<(), String> {
    let part = to.with_extension("part");
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).map_err(says)?
    }
    let mut have = fs::metadata(&part).map_or(0, |m| m.len());
    // of something else, or of an older one
    if have > item.bytes {
        have = 0
    }
    if have < item.bytes {
        let got = get(item.url, have)?;
        // a server that knows no parts begins anew
        let more = got.status() == 206;
        let mut file = if more {
            OpenOptions::new().append(true).open(&part)
        } else {
            have = 0;
            File::create(&part)
        }
        .map_err(says)?;
        let mut from = got.into_body().into_reader();
        let mut buf = vec![0; STEP];
        loop {
            if !on(have as f32 / item.bytes.max(1) as f32) {
                return Err("stopped".into());
            }
            let n = from.read(&mut buf).map_err(says)?;
            if n == 0 {
                break;
            }
            have += n as u64;
            if have > item.bytes {
                fs::remove_file(&part).ok();
                return Err("it is longer than it should be".into());
            }
            file.write_all(&buf[..n]).map_err(says)?
        }
        file.sync_all().map_err(says)?;
        if have < item.bytes {
            return Err("the connection broke, it goes on from there next time".into());
        }
    }
    if hash(&part).map_err(says)? != item.hash {
        fs::remove_file(&part).ok();
        return Err("it is not what it should be, nothing is kept of it".into());
    }
    on(1.);
    fs::rename(&part, to).map_err(says)
}
/// The sha256 of a file.
pub fn hash(at: &Path) -> io::Result<String> {
    let mut file = File::open(at)?;
    let mut all = digest::Context::new(&digest::SHA256);
    let mut buf = vec![0; STEP];
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => all.update(&buf[..n]),
        }
    }
    let hex = all.finish();
    Ok(hex.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}
fn says(e: io::Error) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    use super::*;

    /// Answers as often as it is told, each time not further than it may, and says what was asked for.
    fn server(
        body: Vec<u8>,
        ranges: bool,
        until: Vec<usize>,
    ) -> (String, thread::JoinHandle<Vec<u64>>) {
        let at = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", at.local_addr().unwrap());
        let served = thread::spawn(move || {
            let mut asked = vec![];
            for end in until {
                let (mut to, _) = at.accept().unwrap();
                let mut from = 0;
                for line in BufReader::new(to.try_clone().unwrap()).lines() {
                    let line = line.unwrap().to_lowercase();
                    if let Some(r) = line.strip_prefix("range: bytes=") {
                        from = r.trim_end_matches('-').parse().unwrap()
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                asked.push(from as u64);
                let from = if ranges { from } else { 0 };
                let head = if from > 0 {
                    "206 Partial Content"
                } else {
                    "200 OK"
                };
                write!(
                    to,
                    "HTTP/1.1 {head}\r\nContent-Length: {}\r\n\r\n",
                    body.len() - from
                )
                .unwrap();
                to.write_all(&body[from..end.max(from)]).unwrap()
            }
            asked
        });
        (url, served)
    }
    fn body() -> (Vec<u8>, String) {
        let body: Vec<u8> = (0..200_000u32).map(|n| (n * 7 % 251) as u8).collect();
        let sum = digest::digest(&digest::SHA256, &body);
        let hex = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        (body, hex)
    }

    #[test]
    fn a_broken_load_goes_on() {
        let (body, hash) = body();
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("new/model.bin");
        let (url, served) = server(body.clone(), true, vec![70_000, 200_000]);
        let item = Item {
            url: &url,
            bytes: 200_000,
            hash: &hash,
        };
        assert!(load(&item, &to, |_| true).is_err());
        assert!(!to.exists(), "a half is not shown as a whole");
        let mut seen = vec![];
        load(&item, &to, |p| {
            seen.push(p);
            true
        })
        .unwrap();
        assert_eq!(fs::read(&to).unwrap(), body);
        assert_eq!(served.join().unwrap(), [0, 70_000]);
        assert!(seen[0] > 0.3 && seen.last() == Some(&1.));
        assert!(!to.with_extension("part").exists());
    }
    #[test]
    fn a_server_without_parts_begins_anew() {
        let (body, hash) = body();
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("model.bin");
        fs::write(to.with_extension("part"), &body[..500]).unwrap();
        let (url, served) = server(body.clone(), false, vec![200_000]);
        let item = Item {
            url: &url,
            bytes: 200_000,
            hash: &hash,
        };
        load(&item, &to, |_| true).unwrap();
        assert_eq!(fs::read(&to).unwrap(), body);
        assert_eq!(served.join().unwrap(), [500]);
    }
    #[test]
    fn what_is_wrong_is_not_kept() {
        let (body, _) = body();
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("model.bin");
        let (url, _served) = server(body, true, vec![200_000]);
        let item = Item {
            url: &url,
            bytes: 200_000,
            hash: "00",
        };
        assert!(load(&item, &to, |_| true).unwrap_err().contains("not what"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn it_can_be_stopped() {
        let (body, hash) = body();
        let dir = tempfile::tempdir().unwrap();
        let (url, _served) = server(body, true, vec![200_000]);
        let item = Item {
            url: &url,
            bytes: 200_000,
            hash: &hash,
        };
        let to = dir.path().join("model.bin");
        assert_eq!(load(&item, &to, |_| false), Err("stopped".into()));
    }
}
