//! What a program looks like while it runs, and a hand in it: a page in a browser, a phone, or a program of the
//! desktop. Each of them is looked at, touched and listened to in the same way, by a person and by an agent.
#[cfg(target_os = "linux")]
pub mod app;
pub mod browser;
pub mod face;
pub mod keys;
pub mod look;
pub mod page;
pub mod phone;
pub mod picture;
pub mod screen;
pub mod serve;
mod wire;

use serde::{Deserialize, Serialize};

/// A place in points, from the upper left corner of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct At {
    pub x: f64,
    pub y: f64,
}
pub fn at(x: f64, y: f64) -> At {
    At { x, y }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Area {
    pub fn middle(&self) -> At {
        at(self.x + self.w / 2., self.y + self.h / 2.)
    }
}
/// How large the screen is, and how many dots stand for one point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub w: u32,
    pub h: u32,
    pub dots: f64,
    /// it is held in a hand: fingers instead of a mouse
    pub hand: bool,
}
impl Default for Size {
    fn default() -> Self {
        LAPTOP
    }
}
pub const PHONE: Size = Size {
    w: 390,
    h: 844,
    dots: 3.,
    hand: true,
};
pub const TABLET: Size = Size {
    w: 820,
    h: 1180,
    dots: 2.,
    hand: true,
};
pub const LAPTOP: Size = Size {
    w: 1280,
    h: 800,
    dots: 1.,
    hand: false,
};
impl Size {
    /// `phone`, `tablet`, `laptop`, or its numbers: `1024x768`.
    pub fn read(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "phone" | "mobile" => Some(PHONE),
            "tablet" => Some(TABLET),
            "laptop" | "desktop" | "computer" => Some(LAPTOP),
            other => {
                let (w, h) = other.split_once(['x', '×'])?;
                let (w, h) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
                let fits = (120..=4096).contains(&w) && (120..=4096).contains(&h);
                fits.then_some(Self { w, h, ..LAPTOP })
            }
        }
    }
}

/// What has to be there for a program of the desktop to run on a hidden screen, when it is not.
pub fn no_desktop() -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    return app::missing();
    #[cfg(not(target_os = "linux"))]
    Some("a hidden screen for programs of the desktop is there on Linux only")
}

/// What a finger, a mouse or a wheel does.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "touch", rename_all = "kebab-case")]
pub enum Touch {
    Down {
        x: f64,
        y: f64,
        #[serde(default)]
        count: u32,
        #[serde(default)]
        right: bool,
    },
    Move {
        x: f64,
        y: f64,
    },
    Up {
        x: f64,
        y: f64,
        #[serde(default)]
        count: u32,
        #[serde(default)]
        right: bool,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
}

/// A place that belongs to whoever sits here: this computer, its files, and nothing else. Anything else is someone's.
pub fn own(address: &str) -> bool {
    let Ok(url) = url::Url::parse(address) else {
        return false;
    };
    match url.scheme() {
        "file" | "about" | "data" | "blob" | "chrome-error" => true,
        "http" | "https" | "ws" | "wss" => match url.host() {
            Some(url::Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unspecified(),
            None => false,
        },
        _ => false,
    }
}
/// Whose it is, for a question: the host and its door.
pub fn host(address: &str) -> String {
    let url = url::Url::parse(address).ok();
    let host = url.as_ref().and_then(|u| {
        let door = u.port().map_or(String::new(), |p| format!(":{p}"));
        Some(format!("{}{door}", u.host_str()?))
    });
    host.unwrap_or_else(|| address.chars().take(80).collect())
}
/// What was typed as an address: `:3000`, `localhost:3000/x`, `example.com`, a file, or a whole one.
pub fn address(text: &str, root: Option<&std::path::Path>) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("an address is missing".into());
    }
    if let Some(door) = text.strip_prefix(':') {
        return address(&format!("http://localhost:{door}"), root);
    }
    if text.chars().all(|c| c.is_ascii_digit()) && text.len() > 1 {
        return address(&format!("http://localhost:{text}"), root);
    }
    let file = |p: std::path::PathBuf| {
        let p = p.canonicalize().ok()?;
        url::Url::from_file_path(p).ok().map(|u| u.to_string())
    };
    let named = match text.strip_prefix("file://") {
        Some(p) => Some(std::path::PathBuf::from(p)),
        None if text.starts_with('/') => Some(text.into()),
        None => root.map(|r| r.join(text)).filter(|p| p.is_file()),
    };
    if let Some(p) = named {
        return file(p).ok_or_else(|| format!("there is no file {text}"));
    }
    let whole = match text.split_once("://") {
        Some(_) => text.to_owned(),
        None if text.starts_with("about:") || text.starts_with("data:") => text.to_owned(),
        None => {
            let host = text.split(['/', ':', '?']).next().unwrap_or_default();
            let near = own(&format!("http://{host}"));
            format!("{}://{text}", if near { "http" } else { "https" })
        }
    };
    let url = url::Url::parse(&whole).map_err(|_| format!("this is no address: {text}"))?;
    match url.scheme() {
        "http" | "https" | "about" | "data" => Ok(url.into()),
        other => Err(format!("{other} can not be opened here")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whose_it_is() {
        for a in [
            "http://localhost:3000/a",
            "http://app.localhost/",
            "http://127.0.0.1:1",
            "http://127.8.0.1",
            "http://[::1]:80/",
            "http://0.0.0.0:5173",
            "about:blank",
            "file:///home/me/a.html",
        ] {
            assert!(own(a), "{a}")
        }
        for a in [
            "https://example.com",
            "http://localhost.example.com",
            "http://192.168.1.1/",
            "http://notlocalhost/",
            "ftp://localhost",
            "http://127.0.0.1.nip.io/",
            "no address",
        ] {
            assert!(!own(a), "{a}")
        }
        // a name before the host is not the host
        assert!(!own("http://localhost@example.com/"));
    }
    #[test]
    fn what_was_typed() {
        let a = |t| address(t, None).unwrap();
        assert_eq!(a(":5173"), "http://localhost:5173/");
        assert_eq!(a("3000"), "http://localhost:3000/");
        assert_eq!(a("localhost:3000/x"), "http://localhost:3000/x");
        assert_eq!(a("example.com/a?b"), "https://example.com/a?b");
        assert_eq!(a("http://example.com"), "http://example.com/");
        assert!(address("javascript://alert", None).is_err());
        assert!(address("chrome://settings", None).is_err());
        assert!(address("/no/such/file.html", None).is_err());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "x").unwrap();
        let own = address("index.html", Some(dir.path())).unwrap();
        assert!(
            own.starts_with("file:///") && own.ends_with("/index.html"),
            "{own}"
        );
    }
    #[test]
    fn sizes() {
        assert_eq!(Size::read("Phone"), Some(PHONE));
        assert_eq!(Size::read("1024x768").unwrap().w, 1024);
        assert_eq!(Size::read("1x1"), None);
        assert_eq!(Size::read("large"), None);
    }
}
