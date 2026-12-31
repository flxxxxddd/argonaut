//! The logic of a window against the real engine, all the way to the server of a model and back.
mod common;
use argonaut_client::{Desk, News, Wire, protocol::Role};
use common::server::*;
use std::{
    path::Path,
    time::{Duration, Instant},
};

struct Window {
    desk: Desk,
    wire: Wire,
    heard: async_channel::Receiver<News>,
}
impl Window {
    /// The engine gets a home of its own through a small script: a window passes on what it has.
    fn open(root: &Path) -> Self {
        let start = root.join("engine");
        let of = |d: &str| root.join(d).display().to_string();
        std::fs::write(
            &start,
            format!(
                "#!/bin/sh\nexec /usr/bin/env -i ARGONAUT_CONTEXT=1 NO_PROXY='*' HOME='{}' PATH='{}' XDG_CONFIG_HOME='{}' XDG_STATE_HOME='{}' XDG_RUNTIME_DIR='{}' '{}' \"$@\"\n",
                root.display(), of("bin"), of("cfg"), of("state"), of("run"), env!("CARGO_BIN_EXE_argonaut-engine"),
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&start, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (wire, heard) = Wire::start(start, || None);
        Self {
            desk: Desk::new("w:"),
            wire,
            heard,
        }
    }
    /// Lives until something is so.
    fn until(&mut self, what: &str, done: impl Fn(&Desk) -> bool) {
        let end = Instant::now() + Duration::from_secs(8);
        while !done(&self.desk) {
            assert!(Instant::now() < end, "not in time: {what}");
            match self.heard.try_recv() {
                Ok(News::Up) => self.desk.up(),
                Ok(News::Line(l)) => {
                    assert!(l.faults.is_empty(), "{:?}", l.faults);
                    self.desk.take(l)
                }
                Ok(News::Down(why)) => panic!("{why}"),
                Err(_) => std::thread::sleep(Duration::from_millis(2)),
            }
            self.desk.tick(Instant::now());
            for line in self.desk.lines() {
                self.wire.say(line)
            }
        }
    }
}
#[test]
fn a_question_goes_there_and_an_answer_comes_back() {
    let server = Server::new("anthropic");
    let mut w = Window::open(server.root.path());
    w.until("a hello", |d| d.typed && d.chats.len() == 2);
    w.desk.open("aa");
    w.until("the chat", |d| &*d.front().current == "aa");
    let before = w.desk.front().messages.len();
    server.json(answer("so it is"));
    let front = w.desk.front;
    assert!(
        w.desk
            .with(front, |t, d, now| t.send("is it so?", None, d, now))
            .unwrap()
    );
    w.until("an answer", |d| {
        d.front()
            .messages
            .last()
            .is_some_and(|m| m.said() == "so it is")
            && !d.working()
    });
    assert_eq!(w.desk.front().messages.len(), before + 2);
    assert_eq!(w.desk.front().messages[before].role, Role::User);
    // it is weighed when it is looked at
    w.desk.watch(true);
    w.until("a weight", |d| d.front().inspection.is_some());
    assert!(
        w.desk
            .front()
            .inspection
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap()
            .estimate
            .is_some()
    );
}
