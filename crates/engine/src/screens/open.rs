//! Opening a screen: what it takes differs, and what comes of it is always the same.
use super::*;
use argonaut_screens::{page::Page, phone::Phone, serve};
use std::path::Path;
use tokio::process::Command;

/// What is to be seen.
pub enum Way {
    /// an address, ready to be opened
    Page(String, Size),
    /// the server of the project, with its command, or its files when there is none
    Serve(serve::Way, Option<Box<Command>>, Size),
    Phone(Device),
    /// a program of the desktop: its name, and how its command is made
    #[allow(clippy::type_complexity)]
    App(
        String,
        Box<dyn FnOnce(&Path, &[(String, String)]) -> Result<Command, String> + Send>,
        Size,
    ),
}
impl Way {
    fn kind(&self) -> &'static str {
        match self {
            Self::Page(..) | Self::Serve(..) => "page",
            Self::Phone(_) => "phone",
            Self::App(..) => "app",
        }
    }
    fn what(&self) -> String {
        match self {
            Self::Page(at, _) => at.clone(),
            Self::Serve(w, ..) => match w.command.is_empty() {
                true => w.at.join("index.html").display().to_string(),
                false => w.command.clone(),
            },
            Self::Phone(d) => d.id.clone(),
            Self::App(name, ..) => name.clone(),
        }
    }
}

impl Screens {
    /// It is there at once, with what it waits for, and can be used when this has ended. `name` is the one it gets.
    pub async fn open(&self, chat: &str, way: Way, wish: &Wish) -> Result<Arc<Open>, String> {
        let plain = matches!(&way, Way::Serve(w, ..) if w.command.is_empty());
        let o = {
            let mut all = self.0.all.lock().unwrap();
            if all.len() >= MOST {
                return Err(format!("{MOST} screens are open already. Close one first."));
            }
            let (line, mut jobs) = tokio::sync::mpsc::unbounded_channel::<Job>();
            tokio::spawn(async move {
                while let Some(job) = jobs.recv().await {
                    job.await
                }
            });
            let n = 1 + self.0.n.fetch_add(1, Ordering::Relaxed);
            let o = Arc::new(Open {
                // short, since the model writes it
                id: format!("s{n}"),
                chat: Mutex::new(chat.into()),
                kind: way.kind(),
                face: Arc::default(),
                what: way.what(),
                phone: match &way {
                    Way::Phone(d) => json!(d.kind),
                    _ => json!(""),
                },
                screen: OnceLock::new(),
                server: Default::default(),
                plain,
                does: watch::channel(String::new()).0,
                eyes: Default::default(),
                used: Mutex::new(Instant::now()),
                read: AtomicU64::new(0),
                film: Default::default(),
                line,
            });
            all.push(o.clone());
            o
        };
        o.face.set(|s| s.loading = true);
        tokio::spawn(states(Arc::downgrade(&o)));
        match self.begin(&o, way, wish).await {
            Ok(()) => {
                // someone may look already
                o.looks().await;
                Ok(o)
            }
            Err(e) => {
                o.face.set(|s| {
                    (s.loading, s.error) = (false, e.clone());
                    s.wait.clear()
                });
                self.close(&o.id).await;
                Err(e)
            }
        }
    }
    async fn begin(&self, o: &Arc<Open>, way: Way, wish: &Wish) -> Result<(), String> {
        let screen = match way {
            Way::Page(at, size) => {
                let p = self.page(o, wish).await?;
                p.size(size).await?;
                let gone = p.go(&at).await;
                let p = o.screen.get_or_init(|| Screen::Page(p));
                // what does not open yet can be tried again, so the screen stays for it
                if gone.is_err() && p.face().state().error.is_empty() {
                    return gone;
                }
                return Ok(());
            }
            Way::Serve(w, command, size) => {
                o.face.set(|s| s.wait = format!("{} starts", w.name));
                let mut server = match command {
                    Some(c) => Server::run(&w.name, *c, o.face.clone())?,
                    None => Server::files(w.at).await?,
                };
                let ready = server.ready(Duration::from_secs(90)).await;
                // its pages need it, and its last words are in the log
                let at = ready?;
                *o.server.lock().unwrap() = Some(server);
                let p = self.page(o, wish).await?;
                p.size(size).await?;
                p.go(&at).await?;
                Screen::Page(p)
            }
            Way::Phone(d) => Screen::Phone(Phone::open(d, &self.tools(), o.face.clone()).await?),
            #[cfg(target_os = "linux")]
            Way::App(name, make, size) => {
                let app = argonaut_screens::app::App::start(&name, make, size, o.face.clone());
                Screen::App(app.await?)
            }
            #[cfg(not(target_os = "linux"))]
            Way::App(..) => return Err(argonaut_screens::no_desktop().unwrap_or_default().into()),
        };
        o.face.set(|s| {
            s.loading = false;
            s.wait.clear()
        });
        let _ = o.screen.set(screen);
        Ok(())
    }
    /// A page of the browser that the settings want. They share one, and it is started with the first of them.
    async fn page(&self, o: &Arc<Open>, wish: &Wish) -> Result<Page, String> {
        let mut now = self.0.browser.lock().await;
        let want = format!("{} {}", wish.browser, wish.address);
        let fits = now.as_ref().is_some_and(|(w, b)| *w == want && b.up());
        if !fits {
            o.face.set(|s| s.wait = "the browser starts".into());
            if let Some((_, old)) = now.take()
                && old.up()
            {
                // pages of the other one are still open: it goes with the last of them
                drop(old)
            }
            let b = self.browser(wish).await?;
            *now = Some((want, b))
        }
        let b = now.as_ref().expect("it was made").1.clone();
        drop(now);
        let p = b.page(o.face.clone()).await?;
        o.face.set(|s| s.wait.clear());
        Ok(p)
    }
    async fn browser(&self, wish: &Wish) -> Result<Arc<Browser>, String> {
        if wish.browser == "address" {
            return Browser::reach(&wish.address).await;
        }
        let here = browser::all(&self.own());
        let found = match wish.browser.as_str() {
            "" | "auto" => here.first(),
            id => here.iter().find(|b| b.id == id),
        };
        let found = found.ok_or_else(|| match wish.browser.as_str() {
            "" | "auto" => "There is no browser here that can be used: Chromium, Chrome, Helium, Brave, Edge or Vivaldi. \
                Install one, or load Obscura in the settings under Screens."
                .to_owned(),
            id => format!("{id} is not here any more. Choose another browser in the settings under Screens."),
        })?;
        let profile = self.own().join("browser").join(&found.id);
        storage::private(&profile).map_err(|e| e.to_string())?;
        Browser::start(found, &profile).await
    }
}
/// The command that a person would type, ready to run: in a folder of the project, and behind its fence when there is one.
pub fn command(
    line: &str,
    at: &Path,
    room: Option<&fence::Room>,
    env: &[(String, String)],
) -> Result<Command, String> {
    let mut words: Vec<std::ffi::OsString> = vec![];
    if let Some(r) = room {
        words.extend(r.argv(false).map_err(|e| e.to_string())?)
    }
    // inside of the fence nothing of our own environment is left
    words.push("env".into());
    for (k, v) in env {
        words.push(format!("{k}={v}").into())
    }
    for w in [
        "BROWSER=none",
        "FORCE_COLOR=0",
        "NO_COLOR=1",
        "sh",
        "-c",
        "cd \"$1\" && eval \"exec $2\"",
        "sh",
    ] {
        words.push(w.into())
    }
    words.push(at.into());
    words.push(line.into());
    let mut c = Command::new(&words[0]);
    c.args(&words[1..]).current_dir(at);
    tools::clean(&mut c);
    if room.is_some() {
        // SAFETY: it only closes files, as it does for every command.
        unsafe { c.pre_exec(argonaut_platform::fence::shut) };
    }
    Ok(c)
}
