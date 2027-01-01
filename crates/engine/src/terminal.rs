//! Commands in real terminals: one step of the agent the user has chosen it for, and what the user runs by hand.
//! The screen is kept as cells: control sequences change it and reach nothing else.
use crate::{
    shellmarks::{Marks, Over},
    *,
};
use nix::{
    poll::{PollFd, PollFlags, PollTimeout, poll},
    pty::{Winsize, openpty},
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs::File,
    io::{Read, Seek, Write},
    num::NonZero,
    os::fd::{AsFd, AsRawFd},
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

const HISTORY: usize = 5000;
const HOUR: u64 = 3600;
nix::ioctl_write_ptr_bad!(resize, nix::libc::TIOCSWINSZ, Winsize);

// vt100 calls us when a row leaves the ring, not on every newline. This
// keeps row numbers stable even after the ring fills, without counting CRs,
// partial escape sequences, or redraws on the alternate screen as output.
#[derive(Default)]
struct History {
    first: u64,
    state: vt100::capture::BasicFormattedCaptureState,
    pending: String,
    bytes: usize,
    cut: bool,
    /// what the program calls itself
    title: String,
    /// what it has asked its terminal, and gets with the keys
    answers: Vec<u8>,
    /// what a shell says of its commands
    marks: Marks,
}
const SPOOL_LIMIT: usize = 4 * 1024 * 1024;
impl vt100::Callbacks for History {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        let title = String::from_utf8_lossy(title);
        self.title = title
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect()
    }
    fn unhandled_osc(&mut self, screen: &mut vt100::Screen, params: &[&[u8]]) {
        if !screen.alternate_screen() {
            let (row, _) = screen.cursor_position();
            let row = self.first + screen.scrollback_len() as u64 + u64::from(row);
            self.marks.read(params, row)
        }
    }
    /// Who is there, and where the cursor stands. A shell waits for that before its first line.
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        i: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let n = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        let text = match (i, c, n) {
            (None, 'c', 0) => "\x1b[?62;22c".into(),
            (Some(b'>'), 'c', 0) => "\x1b[>0;0;0c".into(),
            (None, 'n', 5) => "\x1b[0n".into(),
            (None, 'n', 6) => {
                let (r, c) = screen.cursor_position();
                format!("\x1b[{};{}R", r + 1, c + 1)
            }
            _ => return,
        };
        if self.answers.len() < 1000 {
            self.answers.extend(text.bytes())
        }
    }
    fn on_scroll(&mut self, row: vt100::capture::RowContents<'_>, alternate: bool) {
        if alternate {
            return;
        }
        self.first += 1;
        if self.cut {
            return;
        }
        // Only rendered rows, never raw PTY traffic or input. Cut between rows.
        let start = self.pending.len();
        row.write_formatted_basic(&mut self.pending, &mut self.state)
            .unwrap();
        self.bytes += self.pending.len() - start;
        if self.bytes > SPOOL_LIMIT {
            self.pending.truncate(start);
            self.cut = true;
        }
    }
}
type Parser = vt100::Parser<History>;
struct Live {
    chat: String,
    cwd: String,
    started: Instant,
    master: File,
    keys: mpsc::Sender<Vec<u8>>,
    parser: Parser,
    seq: u64,
    /// of a shell of the user: it goes from folder to folder
    walks: Option<u32>,
    shut: Arc<tokio::sync::Notify>,
}
/// What runs in a terminal, and how.
pub struct Start<'a> {
    pub chat: &'a str,
    pub step: &'a str,
    pub words: Vec<OsString>,
    pub at: &'a Path,
    pub fenced: bool,
    /// Started by the user: with all of their environment, and for as long as they like.
    pub own: bool,
    /// Its text is wanted when it is over.
    pub told: bool,
    /// more of its environment
    pub env: Vec<(OsString, OsString)>,
    pub size: (u16, u16),
}
/// The running terminals, shared by the owner loop and the runs.
#[derive(Clone, Default)]
pub struct Board(Arc<Mutex<Inner>>);
#[derive(Default)]
struct Inner {
    wanted: HashSet<String>,
    live: HashMap<String, Live>,
}
fn cells(n: u16) -> NonZero<u16> {
    NonZero::new(n).unwrap_or(NonZero::<u16>::MIN)
}
fn parser(rows: u16, cols: u16) -> Parser {
    Parser::new_with_callbacks(cells(rows), cells(cols), HISTORY, History::default())
}
fn area(screen: &vt100::Screen) -> (u16, u16) {
    let (rows, cols) = screen.size();
    (rows.get(), cols.get())
}
fn colour(c: vt100::Color) -> V {
    let hex = |r: u8, g: u8, b: u8| json!(format!("#{r:02x}{g:02x}{b:02x}"));
    match c {
        vt100::Color::Default => V::Null,
        vt100::Color::Rgb(r, g, b) => hex(r, g, b),
        // The first sixteen belong to the theme of the window.
        vt100::Color::Idx(n @ 0..=15) => json!(n),
        vt100::Color::Idx(n @ 16..=231) => {
            let n = n - 16;
            let step = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            hex(step(n / 36), step(n / 6 % 6), step(n % 6))
        }
        vt100::Color::Idx(n) => {
            let v = 8 + 10 * (n - 232);
            hex(v, v, v)
        }
    }
}
fn lines(screen: &vt100::Screen) -> Vec<V> {
    let (rows, cols) = area(screen);
    let mut out: Vec<V> = (0..rows)
        .map(|r| {
            let mut runs: Vec<V> = vec![];
            for c in 0..cols {
                let Some(cell) = screen.cell(r, c) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let (mut f, mut b) = (colour(cell.fgcolor()), colour(cell.bgcolor()));
                let mut style = u8::from(cell.bold()) + 2 * u8::from(cell.underline());
                if cell.inverse() {
                    std::mem::swap(&mut f, &mut b);
                    style += 4
                }
                let text = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };
                match runs.last_mut() {
                    Some(last) if last["f"] == f && last["b"] == b && last["s"] == style => {
                        if let V::String(t) = &mut last["t"] {
                            t.push_str(text)
                        }
                    }
                    _ => runs.push(json!({"t":text,"f":f,"b":b,"s":style})),
                }
            }
            // Blank ends are not worth a line of data.
            while let Some(last) = runs.last_mut() {
                if !last["b"].is_null() || last["s"] != 0 {
                    break;
                }
                let t = s(&last["t"]).trim_end().to_owned();
                if t.is_empty() {
                    runs.pop();
                } else {
                    last["t"] = json!(t);
                    break;
                }
            }
            json!(runs)
        })
        .collect();
    while out.last().is_some_and(|l| list(l).is_empty()) {
        out.pop();
    }
    out
}
impl Live {
    fn show(&mut self, step: &str, requested: Option<u64>) -> V {
        self.seq += 1;
        if let Some(at) = self.walks.and_then(argonaut_platform::user::folder) {
            self.cwd = at.to_string_lossy().into_owned()
        }
        let (screen, history) = self.parser.screen_and_callbacks_mut();
        let (rows, cols) = area(screen);
        let first = history.first;
        let bottom = first + screen.scrollback_len() as u64;
        let top = requested.unwrap_or(bottom).clamp(first, bottom);
        // A read is one page, not a change to the shared terminal. Other
        // windows and the next output batch always get the live screen.
        screen.set_scrollback((bottom - top) as usize);
        let page = lines(screen);
        screen.set_scrollback(0);
        let (r, c) = screen.cursor_position();
        // Once the screen is full, even blank rows count. Cursor movement,
        // visibility and progress redraws must not change the unread count.
        let end = bottom
            + if bottom > first {
                u64::from(rows)
            } else {
                (page.len() as u64).max(u64::from(r) + 1)
            };
        let cursor = (top == bottom && !screen.hide_cursor()).then_some([r, c]);
        let over = history.marks.over.as_ref().map(
            |o| json!({"n":o.n,"command":export::redact(&o.command),"code":o.code,"bad":o.bad()}),
        );
        json!({"terminal":{
            "chat":self.chat,"step":step,"seq":self.seq,"cols":cols,"rows":rows,
            "cwd":self.cwd,"elapsed":self.started.elapsed().as_secs(),
            "first":first,"bottom":bottom,"end":end,"top":top,"requested":requested,
            "alternate":screen.alternate_screen(),"cursor":cursor,"lines":page,
            "title":history.title,"arrows":screen.application_cursor(),"pastes":screen.bracketed_paste(),
            "over":over
        }})
    }
}
impl Board {
    pub fn want(&self, step: &str) {
        self.0.lock().unwrap().wanted.insert(step.into());
    }
    pub fn wanted(&self, step: &str) -> bool {
        self.0.lock().unwrap().wanted.remove(step)
    }
    /// The last screen again, for a window that was opened later.
    pub fn show(&self, step: &str) -> Option<V> {
        self.viewport(step, None)
    }
    pub fn viewport(&self, step: &str, top: Option<u64>) -> Option<V> {
        self.0
            .lock()
            .unwrap()
            .live
            .get_mut(step)
            .map(|l| l.show(step, top))
    }
    /// The last rows as text, for the model. Keys in it are hidden.
    pub fn text(&self, step: &str, most: u64) -> Option<String> {
        self.0
            .lock()
            .unwrap()
            .live
            .get_mut(step)
            .map(|l| recent(&mut l.parser, most))
    }
    /// The last command of a shell that is over, where it ran, and what it has written. Keys in it are hidden.
    pub fn over(&self, step: &str, most: u64) -> Option<(Over, String, String)> {
        let mut inner = self.0.lock().unwrap();
        let live = inner.live.get_mut(step)?;
        let over = live.parser.callbacks().marks.over.clone()?;
        let (from, to) = over.rows;
        let text = between(&mut live.parser, from.max(to.saturating_sub(most)), to);
        Some((over, live.cwd.clone(), text))
    }
    pub fn there(&self, step: &str) -> bool {
        self.0.lock().unwrap().live.contains_key(step)
    }
    /// How many of them belong to this chat; those of no chat have an empty name.
    pub fn count(&self, chat: &str) -> usize {
        let inner = self.0.lock().unwrap();
        inner.live.values().filter(|l| l.chat == chat).count()
    }
    /// It is told to end, and is not asked twice.
    pub fn shut(&self, step: &str) {
        if let Some(l) = self.0.lock().unwrap().live.get(step) {
            l.shut.notify_one()
        }
    }
    /// What the user still runs in a chat that goes.
    pub fn leave(&self, chat: &str) {
        let inner = self.0.lock().unwrap();
        for l in inner.live.values().filter(|l| l.chat == chat) {
            l.shut.notify_one()
        }
    }
    /// Keys of the user. They go to the command and nowhere else.
    pub fn input(&self, step: &str, data: &str) -> Result<(), String> {
        if data.len() > 64 * 1024 {
            return Err("This is too long for one input".into());
        }
        let inner = self.0.lock().unwrap();
        let live = inner.live.get(step).ok_or("This terminal has ended")?;
        live.keys
            .try_send(data.as_bytes().to_vec())
            .map_err(|_| "Terminal input is not available".into())
    }
    /// A single bounded writer keeps keystrokes in order even when the program stops reading.
    fn writer(master: File) -> mpsc::Sender<Vec<u8>> {
        let (keys, mut rx) = mpsc::channel::<Vec<u8>>(64);
        std::thread::spawn(move || {
            while let Some(data) = rx.blocking_recv() {
                let mut rest = &data[..];
                let end = Instant::now() + Duration::from_secs(5);
                while !rest.is_empty() {
                    if rx.is_closed() || Instant::now() >= end {
                        return;
                    }
                    let mut fds = [PollFd::new(master.as_fd(), PollFlags::POLLOUT)];
                    match poll(&mut fds, PollTimeout::from(200u16)) {
                        Ok(0) | Err(nix::errno::Errno::EINTR) => continue,
                        Ok(_) => {}
                        Err(_) => return,
                    }
                    match (&master).write(&rest[..rest.len().min(256)]) {
                        Ok(n) if n > 0 => rest = &rest[n..],
                        _ => return,
                    }
                }
            }
        });
        keys
    }
    pub fn size(&self, step: &str, cols: u64, rows: u64) -> Option<V> {
        let mut inner = self.0.lock().unwrap();
        let live = inner.live.get_mut(step)?;
        let (cols, rows) = (cols.clamp(20, 400) as u16, rows.clamp(5, 200) as u16);
        let size = Winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // The kernel tells the foreground program itself.
        let _ = unsafe { resize(live.master.as_raw_fd(), &size) };
        live.parser.set_size(cells(rows), cells(cols));
        Some(live.show(step, None))
    }
    /// A step of the agent.
    pub async fn run(
        &self,
        chat: &str,
        job: &tools::Job,
        at: &Path,
        events: mpsc::Sender<V>,
    ) -> std::io::Result<(i32, String)> {
        let mut words = match &job.room {
            Some(room) => room.argv(true)?,
            None => vec![],
        };
        words.extend(["bash".into(), "-c".into(), s(&job.part["command"]).into()]);
        let start = Start {
            chat,
            step: s(&job.part["id"]),
            words,
            at,
            fenced: job.room.is_some(),
            own: false,
            told: true,
            env: vec![],
            size: (90, 24),
        };
        self.start(start, events).await
    }
    /// Until it is over. The text for the model is what the screen has shown, without styles.
    pub async fn start(
        &self,
        how: Start<'_>,
        events: mpsc::Sender<V>,
    ) -> std::io::Result<(i32, String)> {
        let (step, at, fenced, own) = (how.step, how.at, how.fenced, how.own);
        let around = fenced && argonaut_platform::fence::AROUND;
        let size = Winsize {
            ws_row: how.size.1.clamp(5, 200),
            ws_col: how.size.0.clamp(20, 400),
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let pty = openpty(Some(&size), None)?;
        for fd in [&pty.master, &pty.slave] {
            nix::fcntl::fcntl(
                fd,
                nix::fcntl::FcntlArg::F_SETFD(nix::fcntl::FdFlag::FD_CLOEXEC),
            )?;
        }
        let mut cmd = tokio::process::Command::new(&how.words[0]);
        if own {
            cmd.env("COLORTERM", "truecolor")
                .env("TERM_PROGRAM", "argonaut")
                .envs(how.env);
        } else {
            tools::clean(&mut cmd)
        }
        cmd.args(&how.words[1..])
            .env("TERM", "xterm-256color")
            .current_dir(at)
            .stdin(Stdio::from(pty.slave.try_clone()?))
            .stdout(Stdio::from(pty.slave.try_clone()?))
            .stderr(Stdio::from(pty.slave))
            .kill_on_drop(true);
        // Only calls that are safe between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                nix::unistd::setsid()?;
                // Started in the background, the agent may ignore Ctrl+C itself. A terminal must not.
                // A fence around it does ignore it: the key is for the command behind it.
                let how = if around {
                    nix::sys::signal::SigHandler::SigIgn
                } else {
                    nix::sys::signal::SigHandler::SigDfl
                };
                nix::sys::signal::signal(Signal::SIGHUP, nix::sys::signal::SigHandler::SigDfl)?;
                for s in [Signal::SIGINT, Signal::SIGQUIT, Signal::SIGTSTP] {
                    nix::sys::signal::signal(s, how)?;
                }
                if nix::libc::ioctl(0, nix::libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                if fenced {
                    argonaut_platform::fence::shut()?
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        // The parent has to let go of its slave ends, or the end is never seen.
        drop(cmd);
        let guard = Guard {
            board: self.clone(),
            step: step.into(),
            group: child.id(),
        };
        let master = File::from(pty.master);
        let mut reader = master.try_clone()?;
        let shut = Arc::new(tokio::sync::Notify::new());
        let mut parser = parser(size.ws_row, size.ws_col);
        // what nobody will read is not kept
        parser.callbacks_mut().cut = !how.told;
        self.0.lock().unwrap().live.insert(
            step.into(),
            Live {
                chat: how.chat.into(),
                cwd: at.to_string_lossy().into_owned(),
                started: Instant::now(),
                keys: Self::writer(master.try_clone()?),
                master,
                parser,
                seq: 0,
                walks: child.id().filter(|_| own),
                shut: shut.clone(),
            },
        );
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);
        std::thread::spawn(move || {
            let mut buf = [0; 16384];
            loop {
                let mut fds = [PollFd::new(reader.as_fd(), PollFlags::POLLIN)];
                match poll(&mut fds, PollTimeout::from(200u16)) {
                    // Nobody listens any more: do not wait for a program left behind.
                    Ok(0) if tx.is_closed() => break,
                    Ok(0) | Err(nix::errno::Errno::EINTR) => continue,
                    Err(_) => break,
                    Ok(_) => {}
                }
                match reader.read(&mut buf) {
                    Ok(n) if n > 0 && tx.blocking_send(buf[..n].to_vec()).is_ok() => {}
                    _ => break,
                }
            }
        });
        let now = tokio::time::Instant::now();
        let deadline = now + Duration::from_secs(HOUR);
        // Anonymous, private and automatically removed even on cancellation.
        let mut spool = tempfile::spooled_tempfile(64 * 1024);
        let mut code = None;
        // The first letter after a pause is there at once, a flood comes sixteen times a second.
        const PACE: Duration = Duration::from_millis(60);
        let mut due = Some(now);
        let mut shown = now;
        let mut tick = tokio::time::interval(PACE);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut closed = false;
        let mut last = now;
        while !closed || code.is_none() {
            tokio::select! {
                got = rx.recv(), if !closed => match got {
                    Some(data) => {
                        let pending = {
                            let mut inner = self.0.lock().unwrap();
                            let Some(live) = inner.live.get_mut(step) else { break };
                            live.parser.process(&data);
                            let history = live.parser.callbacks_mut();
                            let answers = std::mem::take(&mut history.answers);
                            if !answers.is_empty() {
                                let _ = live.keys.try_send(answers);
                            }
                            std::mem::take(&mut history.pending)
                        };
                        spool.write_all(pending.as_bytes())?;
                        last = tokio::time::Instant::now();
                        due = due.or(Some((shown + PACE).max(last + Duration::from_millis(3))));
                    }
                    None => closed = true,
                },
                status = child.wait(), if code.is_none() => {
                    code = Some(status?.code().unwrap_or(-1));
                    last = tokio::time::Instant::now();
                }
                _ = tokio::time::sleep_until(due.unwrap_or(deadline)), if due.is_some() => {
                    shown = tokio::time::Instant::now();
                    due = None;
                    if let Some(v) = self.show(step)
                        // A slow window gets the next screen, not a queue of old ones.
                        && matches!(events.try_send(v), Err(mpsc::error::TrySendError::Full(_)))
                    {
                        due = Some(shown + PACE)
                    }
                }
                _ = shut.notified() => {
                    // What it has started hears of it from the shell, and from the terminal that goes.
                    if let Some(id) = guard.group {
                        let _ = killpg(Pid::from_raw(id as i32), Signal::SIGHUP);
                        let _ = killpg(Pid::from_raw(id as i32), Signal::SIGCONT);
                    }
                    let end = tokio::time::timeout(Duration::from_millis(700), child.wait()).await;
                    code = Some(end.ok().and_then(Result::ok).and_then(|s| s.code()).unwrap_or(-1));
                    break
                }
                _ = tick.tick() => {
                    // The command is over; something it left behind may keep the terminal open.
                    if code.is_some() && last.elapsed() > Duration::from_millis(300) { break }
                }
                _ = tokio::time::sleep_until(deadline), if !own => {
                    code = Some(124);
                    break
                }
            }
        }
        if let Some(v) = self.show(step) {
            let _ = events.send(v).await;
        }
        let live = self.0.lock().unwrap().live.remove(step);
        drop(guard);
        let mut text = if let Some(mut live) = live.filter(|_| how.told) {
            tokio::task::spawn_blocking(move || {
                spool.rewind()?;
                let mut prefix = String::new();
                spool.read_to_string(&mut prefix)?;
                Ok::<_, std::io::Error>(plain(&mut live.parser, prefix))
            })
            .await??
        } else {
            String::new()
        };
        let code = code.unwrap_or(-1);
        if code == 124 {
            text += "\n[stopped after an hour]"
        }
        Ok((code, text))
    }
}
/// Join soft wraps and redact before taking the excerpt, so an ANSI colour,
/// a row boundary or the excerpt itself cannot split a key in two.
fn plain(parser: &mut Parser, mut capture: String) -> String {
    use vt100::capture::{BasicFormattedCaptureRange, basic_formatted_to_plain};
    let (screen, history) = parser.screen_and_callbacks_mut();
    capture.push_str(&history.pending);
    if history.cut {
        capture.push_str("\n[... terminal log limit reached ...]\n");
    }
    screen
        .write_contents_formatted_basic(
            &mut capture,
            BasicFormattedCaptureRange::Full(&mut history.state),
        )
        .unwrap();
    let raw: String = basic_formatted_to_plain(&capture).collect();
    let text = export::redact(raw.trim());
    let n = text.chars().count();
    if n <= 24_000 {
        return text;
    }
    let head: String = text.chars().take(16_000).collect();
    let tail: String = text.chars().skip(n - 8000).collect();
    format!("{head}\n[... {n} characters in all, the middle is left out ...]\n{tail}")
}
/// Rows by their numbers, without the last one.
fn between(parser: &mut Parser, from: u64, to: u64) -> String {
    let first = parser.callbacks().first;
    let screen = parser.screen_mut();
    let (rows, cols) = area(screen);
    let bottom = first + screen.scrollback_len() as u64;
    let (mut at, mut out) = (from.max(first), String::new());
    while at < to {
        let top = at.min(bottom);
        screen.set_scrollback((bottom - top) as usize);
        let skip = (at - top) as usize;
        let n = usize::from(rows)
            .saturating_sub(skip)
            .min((to - at) as usize);
        if n == 0 {
            break;
        }
        for (i, row) in screen.rows(0, cols).enumerate().skip(skip).take(n) {
            out += &row;
            if !screen.row_wrapped(i as u16) {
                out.push('\n')
            }
        }
        at += n as u64
    }
    screen.set_scrollback(0);
    let lines: Vec<_> = out.trim().lines().map(str::trim_end).collect();
    export::redact(&lines.join("\n"))
}
/// The end of what is there, for a look at it while it goes on. Of a program that has the whole screen, the screen.
fn recent(parser: &mut Parser, most: u64) -> String {
    let screen = parser.screen_mut();
    let (rows, cols) = area(screen);
    let all = screen.scrollback_len();
    let mut out = String::new();
    let mut left = all.min((most as usize).saturating_sub(rows.into()));
    loop {
        screen.set_scrollback(left);
        // the last page is the screen itself, those above it stop where the next one begins
        let page = if left == 0 {
            rows
        } else {
            rows.min(left as u16)
        };
        for (i, row) in screen.rows(0, cols).take(page.into()).enumerate() {
            out += &row;
            if !screen.row_wrapped(i as u16) {
                out.push('\n')
            }
        }
        if left == 0 {
            break;
        }
        left -= usize::from(page);
    }
    screen.set_scrollback(0);
    let lines: Vec<_> = out.trim().lines().map(str::trim_end).collect();
    export::redact(&lines.join("\n"))
}
struct Guard {
    board: Board,
    step: String,
    group: Option<u32>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.board.0.lock().unwrap().live.remove(&self.step);
        // The session leader is the command: what it started goes with it.
        if let Some(id) = self.group {
            let _ = killpg(Pid::from_raw(id as i32), Signal::SIGHUP);
            let _ = killpg(Pid::from_raw(id as i32), Signal::SIGKILL);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_are_absolute_bounded_and_do_not_move_the_live_screen() {
        let board = Board::default();
        let mut p = parser(5, 30);
        for i in 0..HISTORY + 5 {
            p.process(format!("row {i}\r\n").as_bytes());
        }
        board.0.lock().unwrap().live.insert(
            "s".into(),
            Live {
                chat: "c".into(),
                cwd: "/tmp".into(),
                started: Instant::now(),
                master: File::open("/dev/null").unwrap(),
                keys: mpsc::channel(1).0,
                parser: p,
                seq: 0,
                walks: None,
                shut: Default::default(),
            },
        );
        let page = |top| board.viewport("s", top).unwrap()["terminal"].clone();
        let first = page(Some(0));
        assert_eq!(first["first"], 1);
        assert_eq!(first["top"], 1);
        assert!(first["cursor"].is_null());
        assert_eq!(first["lines"][0][0]["t"], "row 1");
        let old = page(Some(20));
        let feed = |data: &[u8]| {
            board
                .0
                .lock()
                .unwrap()
                .live
                .get_mut("s")
                .unwrap()
                .parser
                .process(data)
        };
        feed(b"10%\r90%\x1b[3");
        feed(b"1m!\x1b[0m\x1b[?25l");
        assert_eq!(page(None)["end"], old["end"]);
        feed(b"\x1b[?25h\r\nnext\r\nready");
        let same = page(Some(20));
        assert_eq!(same["lines"], old["lines"]);
        assert_eq!(
            same["end"].as_u64().unwrap() - old["end"].as_u64().unwrap(),
            2
        );
        let live = page(None);
        assert_eq!(live["lines"][4][0]["t"], "ready");
        assert_eq!(live["top"], live["bottom"]);
        assert_eq!(page(Some(u64::MAX))["lines"], live["lines"]);
        assert!(live["seq"].as_u64() > same["seq"].as_u64());
        for height in [10, 5] {
            let resized = board.size("s", 40, height).unwrap();
            assert_eq!(resized["terminal"]["end"], live["end"]);
            assert_eq!(page(Some(20))["lines"][0], old["lines"][0]);
        }
        feed(b"\x1b[?1049halt\r\n\r\n\r\n\r\n\r\n\r\n");
        let alt = page(None);
        assert_eq!(alt["first"], alt["bottom"]);
        feed(b"\x1b[?1049l");
        assert_eq!(page(None)["bottom"], live["bottom"]);
        feed(b"\x1b[3J");
        assert_eq!(page(Some(20))["top"], live["bottom"]);
    }
    #[test]
    fn redaction_survives_styles_and_soft_wraps() {
        let mut p = parser(5, 20);
        p.process(b"token=not-for-\x1b[31mthe-model-or-chat\x1b[0m\r\nok");
        assert_eq!(plain(&mut p, String::new()), "token=(hidden)\nok");
    }
    #[test]
    fn a_screen_is_text_and_nothing_else() {
        let mut p = parser(5, 30);
        for i in 0..20 {
            p.process(format!("row {i}\r\n").as_bytes())
        }
        // Clipboard, title and link sequences, a split letter and a progress bar.
        p.process(
            b"\x1b]52;c;c2VjcmV0\x07\x1b]0;title\x07\x1b]8;;http://x\x07link\x1b]8;;\x07\r\n",
        );
        p.process(&"ж".as_bytes()[..1]);
        p.process(&"ж".as_bytes()[1..]);
        p.process(b"\r\n10%\r90%\x1b[31;1m red\x1b[0m");
        let l = lines(p.screen());
        let last = l.last().unwrap();
        assert_eq!(last[0]["t"], "90%");
        assert_eq!((&last[1]["f"], &last[1]["s"]), (&json!(1), &json!(1)));
        let text = plain(&mut p, String::new());
        assert!(text.starts_with("row 0\nrow 1\n") && text.contains("link\nж\n90% red"));
        for bad in ["c2VjcmV0", "title", "http", "10%", "\x1b"] {
            assert!(!text.contains(bad), "{bad}")
        }
        assert_eq!(text.matches("row 7\n").count(), 1);
    }
}
