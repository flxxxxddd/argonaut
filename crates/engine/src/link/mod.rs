//! The same chats on several computers. They are sealed here with a key that only these
//! computers have; a server in between keeps the sealed boxes and cannot open them.
pub mod doc;
pub mod worker;
use crate::{storage::Paths, *};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use ring::{
    aead, digest, hkdf, hmac,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    io::{Read, Write},
    path::PathBuf,
};

const CODE: &str = "argonaut-link:";
const SALT: usize = 32;
/// Nothing in a box may grow beyond this when it is unpacked.
const MOST: u64 = 256 << 20;

/// All of them come from one secret, the one in the code that joins a computer.
pub struct Keys {
    /// The name of the space, and what opens it at the server.
    pub space: String,
    pub token: String,
    seal: hkdf::Prk,
    names: hmac::Key,
}
fn hex(v: &[u8]) -> String {
    v.iter().map(|b| format!("{b:02x}")).collect()
}
struct Bytes32;
impl hkdf::KeyType for Bytes32 {
    fn len(&self) -> usize {
        32
    }
}
fn derive(from: &hkdf::Prk, what: &[&[u8]]) -> [u8; 32] {
    let mut out = [0; 32];
    from.expand(what, Bytes32)
        .and_then(|k| k.fill(&mut out))
        .expect("32 bytes are a fit length");
    out
}
impl Keys {
    pub fn of(root: &[u8; 32]) -> Self {
        let from = hkdf::Salt::new(hkdf::HKDF_SHA256, b"argonaut-link-1").extract(root);
        let seal = derive(&from, &[b"seal"]);
        Self {
            space: hex(&derive(&from, &[b"space"])[..16]),
            token: hex(&derive(&from, &[b"token"])),
            seal: hkdf::Prk::new_less_safe(hkdf::HKDF_SHA256, &seal),
            names: hmac::Key::new(hmac::HMAC_SHA256, &derive(&from, &[b"names"])),
        }
    }
    /// What the server is told instead of the token when the space is made.
    pub fn token_hash(&self) -> String {
        hex(digest::digest(&digest::SHA256, self.token.as_bytes()).as_ref())
    }
    /// A name that says nothing: only the kind can be seen, c, f or d.
    pub fn name(&self, kind: char, what: &str) -> String {
        let tag = hmac::sign(&self.names, format!("{kind}/{what}").as_bytes());
        format!("{kind}{}", hex(&tag.as_ref()[..16]))
    }
    fn lock(&self, salt: &[u8], id: &str) -> aead::LessSafeKey {
        // A key of its own for every box and every change of it, so the nonce can stay zero.
        let key = derive(&self.seal, &[b"box", salt, id.as_bytes()]);
        aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &key).expect("32 bytes"),
        )
    }
    fn about(&self, id: &str) -> aead::Aad<Vec<u8>> {
        aead::Aad::from(format!("1/{}/{id}", self.space).into_bytes())
    }
    /// 1, salt, sealed(packed). It only opens under the same name.
    pub fn seal(&self, id: &str, data: &[u8]) -> Result<Vec<u8>, String> {
        let mut salt = [0; SALT];
        SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| "no randomness")?;
        let mut pack = DeflateEncoder::new(Vec::new(), Compression::default());
        let mut text = pack
            .write_all(data)
            .and_then(|_| pack.finish())
            .map_err(|e| e.to_string())?;
        self.lock(&salt, id)
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key([0; 12]),
                self.about(id),
                &mut text,
            )
            .map_err(|_| "could not seal it")?;
        let mut out = vec![1];
        out.extend_from_slice(&salt);
        out.append(&mut text);
        Ok(out)
    }
    pub fn open(&self, id: &str, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let bad = || "a box could not be opened, it is damaged or not ours".to_owned();
        if sealed.first() != Some(&1) {
            return Err(match sealed.first() {
                Some(2..) => "a newer Argonaut has sealed this, update this one".into(),
                _ => bad(),
            });
        }
        let salt = sealed.get(1..=SALT).ok_or_else(bad)?;
        let mut text = sealed[1 + SALT..].to_vec();
        let plain = self
            .lock(salt, id)
            .open_in_place(
                aead::Nonce::assume_unique_for_key([0; 12]),
                self.about(id),
                &mut text,
            )
            .map_err(|_| bad())?;
        let mut out = vec![];
        DeflateDecoder::new(&*plain)
            .take(MOST)
            .read_to_end(&mut out)
            .map_err(|_| bad())?;
        Ok(out)
    }
}
/// `link.json` beside the settings: the server, the secret, and how this computer is called.
#[derive(Clone, PartialEq)]
pub struct Place {
    pub server: String,
    pub root: [u8; 32],
    pub name: String,
    pub device: String,
}
pub fn file(paths: &Paths) -> PathBuf {
    paths.config.with_file_name("link.json")
}
pub fn state(paths: &Paths) -> PathBuf {
    paths.state.join("link.json")
}
fn root(text: &str) -> Option<[u8; 32]> {
    B64.decode(text).ok()?.try_into().ok()
}
/// `https://host`, also from a plain name.
pub fn server(text: &str) -> Result<String, String> {
    let text = text.trim().trim_end_matches('/');
    let whole = if text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{text}")
    };
    let bad = || "This is not an address of a server".to_owned();
    let url = url::Url::parse(&whole).map_err(|_| bad())?;
    if url.host_str().is_none_or(str::is_empty) || !url.username().is_empty() {
        return Err(bad());
    }
    let here = match url.host() {
        Some(url::Host::Domain(d)) => d == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    match url.scheme() {
        "https" => Ok(whole),
        "http" if here => Ok(whole),
        // The boxes are sealed, but the token of the space would be read on the way.
        "http" => Err("Use an address with https".into()),
        _ => Err(bad()),
    }
}
/// How a computer is called when nobody has given it a name.
pub fn hostname() -> String {
    let name = nix::unistd::gethostname()
        .ok()
        .and_then(|n| n.into_string().ok())
        .unwrap_or_default();
    let name = name.split('.').next().unwrap_or_default();
    if name.is_empty() { "computer" } else { name }.into()
}
impl Place {
    pub fn new(server: String, name: &str) -> Result<Self, String> {
        let mut root = [0; 32];
        SystemRandom::new()
            .fill(&mut root)
            .map_err(|_| "no randomness")?;
        Ok(Self {
            server,
            root,
            name: called(name),
            device: token(),
        })
    }
    pub fn load(paths: &Paths) -> Option<Self> {
        let v = storage::read(file(paths)).ok()?;
        Some(Self {
            server: server(s(&v["server"])).ok()?,
            root: root(s(&v["root"]))?,
            name: called(s(&v["name"])),
            device: Some(s(&v["device"]))
                .filter(|d| !d.is_empty())
                .map_or_else(token, str::to_owned),
        })
    }
    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        storage::store(
            &file(paths),
            &json!({"server":self.server,"root":B64.encode(self.root),"name":self.name,"device":self.device}),
        )
    }
    /// For the other computer. Who has it can read all of the chats.
    pub fn code(&self) -> String {
        let mut raw = self.root.to_vec();
        raw.extend_from_slice(&digest::digest(&digest::SHA256, &self.root).as_ref()[..4]);
        let server = self.server.trim_start_matches("https://");
        format!("{CODE}{server}/{}", B64.encode(raw))
    }
    pub fn join(code: &str, name: &str) -> Result<Self, String> {
        let code: String = code.split_whitespace().collect();
        let bad = || "This is not a whole code".to_owned();
        let (to, key) = code
            .strip_prefix(CODE)
            .and_then(|c| c.rsplit_once('/'))
            .ok_or_else(bad)?;
        let raw = B64.decode(key).map_err(|_| bad())?;
        let (key, check) = raw.split_at_checked(32).ok_or_else(bad)?;
        if check != &digest::digest(&digest::SHA256, key).as_ref()[..4] {
            return Err(bad());
        }
        Ok(Self {
            server: server(to)?,
            root: key.try_into().map_err(|_| bad())?,
            name: called(name),
            device: token(),
        })
    }
    /// The server without the scheme, for people.
    pub fn host(&self) -> &str {
        self.server.split("://").last().unwrap_or_default()
    }
}
fn called(name: &str) -> String {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    if name.is_empty() { hostname() } else { name }
}
