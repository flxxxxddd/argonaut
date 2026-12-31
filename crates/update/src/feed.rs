//! What the newest version is.
use std::collections::HashMap;

use argonaut_fetch as fetch;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;

pub const FEED: &str =
    "https://github.com/flxxxxddd/argonaut/releases/latest/download/argonaut.json";
/// The open half of the key that signs the feed.
pub const KEY: [u8; 32] = *include_bytes!("key.pub");

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Feed {
    version: String,
    /// where one reads what is new
    page: String,
    /// by [`target`]
    files: HashMap<String, Archive>,
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Archive {
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}
/// A version that is newer than this one, and made for this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub version: String,
    pub page: String,
    pub archive: Archive,
}

/// `linux-x86_64`, `macos-aarch64`
fn target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}
/// Three numbers. Versions with a word at the end are for trying out and never offered.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut all = version.split('.').map(|n| {
        n.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| n.parse().ok())?
    });
    let out = [all.next()??, all.next()??, all.next()??];
    all.next().is_none().then_some(out)
}
/// Whether `a` comes after `b`. One that says no version of its own is older than all others.
pub fn newer(a: &str, b: &str) -> bool {
    match (numbers(a), numbers(b)) {
        (Some(a), Some(b)) => a > b,
        (a, None) => a.is_some(),
        _ => false,
    }
}
/// Asks for the feed, and says what is newer than `now`. The sign of it stands beside it, as 128 hex letters.
pub fn look(feed: &str, key: &[u8], now: &str) -> Result<Option<New>, String> {
    let text = fetch::text(feed, 1 << 16)?;
    let sign = fetch::text(&format!("{feed}.sig"), 256)?;
    read(&text, &sign, key, now)
}
fn read(text: &str, sign: &str, key: &[u8], now: &str) -> Result<Option<New>, String> {
    const FALSE: &str = "the list of versions is not signed by argonaut, it is left alone";
    let sign = bytes(sign.trim()).ok_or(FALSE)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(text.as_bytes(), &sign)
        .map_err(|_| FALSE)?;
    let mut feed: Feed =
        serde_json::from_str(text).map_err(|e| format!("the list of versions: {e}"))?;
    if !newer(&feed.version, now) {
        return Ok(None);
    }
    // not made for this one: nothing to say about it
    Ok(feed.files.remove(&target()).map(|archive| New {
        version: feed.version,
        page: feed.page,
        archive,
    }))
}
fn bytes(hex: &str) -> Option<Vec<u8>> {
    let hex = hex.as_bytes();
    let digit = |b: u8| (b as char).to_digit(16);
    hex.len().is_multiple_of(2).then_some(())?;
    hex.chunks(2)
        .map(|p| Some((digit(p[0])? * 16 + digit(p[1])?) as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };

    use super::*;

    fn pair() -> Ed25519KeyPair {
        let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap()
    }
    fn hex(sign: &[u8]) -> String {
        sign.iter().map(|b| format!("{b:02x}")).collect()
    }
    fn text(version: &str, target: &str) -> String {
        format!(
            r#"{{"version":"{version}","page":"p","later":1,"files":{{"{target}":{{"url":"u","bytes":3,"sha256":"s"}}}}}}"#
        )
    }
    #[test]
    fn numbers_are_no_words() {
        assert!(newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.0"));
        assert!(!newer("0.1.0", "0.1.0") && !newer("0.1.0", "0.2.0"));
        assert!(!newer("0.2.0-rc.1", "0.1.0") && !newer("", "") && !newer("1.0", "0.1.0"));
        assert!(!newer("0.+3.0", "0.1.0") && newer("0.1.0", ""));
    }
    #[test]
    fn only_what_is_signed_is_believed() {
        let (ours, other) = (pair(), pair());
        let key = ours.public_key().as_ref();
        let news = text("0.2.0", &target());
        let sign = hex(ours.sign(news.as_bytes()).as_ref());
        let new = read(&news, &format!("{sign}\n"), key, "0.1.0").unwrap();
        assert_eq!(new.unwrap().archive.bytes, 3);

        let false_one = hex(other.sign(news.as_bytes()).as_ref());
        for bad in [false_one.as_str(), "", "zz", "abc", &sign[2..]] {
            assert!(read(&news, bad, key, "0.1.0").is_err(), "{bad}");
        }
        let changed = text("0.3.0", &target());
        assert!(read(&changed, &sign, key, "0.1.0").is_err());
    }
    #[test]
    fn it_offers_nothing_old_and_nothing_for_others() {
        let ours = pair();
        let ask = |news: String, now: &str| {
            let sign = hex(ours.sign(news.as_bytes()).as_ref());
            read(&news, &sign, ours.public_key().as_ref(), now).unwrap()
        };
        assert_eq!(ask(text("0.2.0", &target()), "0.2.0"), None);
        assert_eq!(ask(text("0.1.0", &target()), "0.2.0"), None);
        assert_eq!(ask(text("0.3.0", "toaster-z80"), "0.2.0"), None);
    }
}
