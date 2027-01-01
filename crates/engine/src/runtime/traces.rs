//! What a command has changed in the project. Nobody says it, so the files are looked at before it and after it: in an
//! index of our own beside the chats, which is Git's, and knows by size and time which files it has to read at all.
//! What Git ignores is not looked at, nor are files with keys and large ones.
use super::{
    twin::{FILES, has_git, names},
    worktree::git_for,
};
use crate::{edits::Edit, storage::Paths, *};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::sync::Mutex as Turns;

/// A command does not wait longer than that for being looked after.
const WAIT: Duration = Duration::from_secs(5);
/// The first look reads every file. Behind the command it has more time.
const FIRST: Duration = Duration::from_secs(120);
/// A command that changes more files than that has done something else than to edit them.
const MANY: usize = 200;
/// An index is thrown away when it takes more than that, or was not needed for so long.
const ROOM: u64 = 500_000_000;
const OLD: Duration = Duration::from_secs(14 * 86_400);

/// One project. Two commands at once share it.
#[derive(Default)]
struct Place {
    /// it is too large to be looked at all the time
    heavy: bool,
    /// the commands that run: a number, and how everything was before
    open: Vec<(u64, String)>,
    last: u64,
}
type Places = HashMap<PathBuf, Arc<Turns<Place>>>;
static PLACES: LazyLock<Mutex<Places>> = LazyLock::new(Mutex::default);

/// A command that is looked after.
pub(super) struct Trace {
    index: PathBuf,
    root: PathBuf,
    place: Arc<Turns<Place>>,
    id: u64,
    since: u64,
}
/// What one has done to the files.
#[derive(Default, Debug)]
pub(super) struct Traces {
    /// each with how many lines came and went
    pub files: Vec<(String, usize, usize)>,
    /// so many more are others now, and there is no copy of how they were
    pub more: usize,
}

/// Where the indexes are.
fn home(paths: &Paths) -> PathBuf {
    paths.state.with_file_name("argonaut-traces")
}
type Said<T> = Result<T, String>;
fn broken(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// How the files are now, as the name of a tree.
fn look(index: &Path, root: &Path, time: Duration) -> Said<String> {
    let ours = ask(index, root, time);
    if !index.join("HEAD").exists() {
        begin_index(index, root)?
    }
    let all = names(root);
    if all.len() > FILES {
        return Err("too many files".into());
    }
    let known: BTreeSet<PathBuf> = ours(&["ls-files", "-z"], None)?
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| PathBuf::from(std::ffi::OsStr::from_bytes(n)))
        .collect();
    let me = nix::unistd::geteuid().as_raw();
    let fits = |at: &Path, m: &fs::Metadata| {
        use std::os::unix::fs::MetadataExt;
        m.is_file()
            && m.len() <= edits::MAX
            && (m.uid() == me && m.mode() & 0o400 != 0 || fs::File::open(at).is_ok())
    };
    // one that is gone is named as well, and leaves the index with that
    let (mut look, mut leave) = (vec![], vec![]);
    let add = |to: &mut Vec<u8>, n: &Path| {
        to.extend(n.as_os_str().as_bytes());
        to.push(0)
    };
    let all: BTreeSet<PathBuf> = all.into_iter().collect();
    for n in all.union(&known) {
        let at = root.join(n);
        match at.symlink_metadata() {
            Ok(m) if all.contains(n) && fits(&at, &m) && !policy::sensitive(n) => add(&mut look, n),
            Ok(_) if known.contains(n) => add(&mut leave, n),
            Err(_) if known.contains(n) => add(&mut look, n),
            _ => {}
        }
    }
    let update = ["update-index", "--add", "--remove", "--replace", "-z"];
    if !leave.is_empty() {
        ours(
            &["update-index", "--force-remove", "-z", "--stdin"],
            Some(&leave),
        )?;
    }
    ours(&[&update[..], &["--stdin"]].concat(), Some(&look))?;
    let tree = ours(&["write-tree"], None)?;
    Ok(String::from_utf8(tree).map_err(broken)?.trim().into())
}
fn ask<'a>(
    index: &'a Path,
    root: &'a Path,
    time: Duration,
) -> impl Fn(&[&str], Option<&[u8]>) -> Said<Vec<u8>> + 'a {
    move |args, input| {
        let dir = format!("--git-dir={}", index.to_str().ok_or("no name for Git")?);
        let tree = format!("--work-tree={}", root.to_str().ok_or("no name for Git")?);
        let all = [&[dir.as_str(), tree.as_str()], args].concat();
        git_for(time, root, &all, input)
    }
}
/// An empty one. What the repository of the project has already is not stored a second time.
fn begin_index(index: &Path, root: &Path) -> Said<()> {
    let _ = fs::remove_dir_all(index);
    storage::private(index).map_err(broken)?;
    let at = index.to_str().ok_or("no name for Git")?;
    let said = |args: &[&str]| -> Option<String> {
        let out = git_for(WAIT, root, args, None).ok()?;
        Some(String::from_utf8(out).ok()?.trim_end_matches('\n').into())
    };
    let form = has_git(root)
        .then(|| said(&["rev-parse", "--show-object-format"]))
        .flatten();
    let objects = form
        .is_some()
        .then(|| said(&["rev-parse", "--git-path", "objects"]))
        .flatten();
    let form = format!("--object-format={}", form.as_deref().unwrap_or("sha1"));
    git_for(
        WAIT,
        index,
        &["init", "-q", "--bare", "--template=", &form, at],
        None,
    )?;
    let info = |to: &str, text: String| {
        let to = index.join(to);
        fs::create_dir_all(to.parent().unwrap())?;
        fs::write(to, text)
    };
    // a file is taken as it lies there, with its ends of lines and without the programs of the user
    info(
        "info/attributes",
        "* -text -eol -filter -ident -working-tree-encoding\n".into(),
    )
    .map_err(broken)?;
    if let Some(o) = objects.map(|o| root.join(o))
        && let Some(o) = o.to_str().filter(|o| !o.contains('\n'))
    {
        info("objects/info/alternates", format!("{o}\n")).map_err(broken)?
    }
    info("root", root.display().to_string()).map_err(broken)
}
/// A file that is not as it was.
struct Change {
    name: PathBuf,
    old: Option<String>,
    new: Option<String>,
    mode: u32,
}
fn changed(index: &Path, root: &Path, from: &str, to: &str) -> Said<Vec<Change>> {
    let args = [
        "diff-tree",
        "-r",
        "-z",
        "--raw",
        "--no-renames",
        "--no-abbrev",
        from,
        to,
    ];
    let said = ask(index, root, WAIT)(&args, None)?;
    let mut all = said.split(|b| *b == 0);
    let mut out = vec![];
    // `:100644 100755 OLD NEW M`, and then the name
    while let (Some(head), Some(name)) = (all.next(), all.next()) {
        let head = String::from_utf8_lossy(head);
        let words: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
        let [was, is, old, new, _] = words[..] else {
            return Err("unknown words of Git".into());
        };
        let plain = |mode: &str| mode.starts_with("100");
        if !(plain(was) || plain(is)) {
            continue;
        }
        let blob = |mode: &str, id: &str| plain(mode).then(|| id.to_owned());
        let mode = if plain(is) { is } else { was };
        out.push(Change {
            name: std::ffi::OsStr::from_bytes(name).into(),
            old: blob(was, old),
            new: blob(is, new),
            mode: u32::from_str_radix(&mode[3..], 8).map_err(broken)?,
        })
    }
    Ok(out)
}
/// What is in these, in their order.
fn contents(index: &Path, root: &Path, ids: &[&str]) -> Said<Vec<Vec<u8>>> {
    let said = ask(index, root, WAIT)(
        &["cat-file", "--batch"],
        Some(format!("{}\n", ids.join("\n")).as_bytes()),
    )?;
    let (mut out, mut rest) = (vec![], &said[..]);
    for _ in ids {
        let end = rest.iter().position(|b| *b == b'\n').ok_or("cut off")?;
        let head = String::from_utf8_lossy(&rest[..end]);
        let size = head.rsplit(' ').next().and_then(|n| n.parse().ok());
        let size: usize = size.ok_or("it is not there")?;
        let data = rest.get(end + 1..end + 1 + size).ok_or("cut off")?;
        out.push(data.to_vec());
        rest = rest.get(end + size + 2..).unwrap_or_default()
    }
    Ok(out)
}

/// The command is about to run there.
pub(super) async fn follow(paths: &Paths, root: &Path) -> Option<Trace> {
    // the same folder by another name is the same one, and its files are called as the chat calls them
    let real = root.canonicalize().ok()?;
    let index = home(paths).join(&compact::hex(real.as_os_str().as_bytes())[..24]);
    let root = root.to_owned();
    let (place, first) = {
        let mut all = PLACES.lock().unwrap_or_else(|e| e.into_inner());
        // by the folder of the index: it is another one for other chats
        let first = all.is_empty();
        (all.entry(index.clone()).or_default().clone(), first)
    };
    if first {
        let paths = paths.clone();
        tokio::task::spawn_blocking(move || tidy(&paths));
    }
    let mut now = tokio::time::timeout(WAIT, place.clone().lock_owned())
        .await
        .ok()?;
    if now.heavy {
        return None;
    }
    let (at, of) = (index.clone(), root.clone());
    let seen = tokio::task::spawn_blocking(move || look(&at, &of, WAIT)).await;
    let Ok(Ok(tree)) = seen else {
        // the next one will find it done, or it is never tried again
        let (at, of) = (index, root);
        tokio::task::spawn_blocking(move || {
            let _ = fs::remove_file(at.join("index.lock"));
            now.heavy = look(&at, &of, FIRST).is_err()
        });
        return None;
    };
    now.last += 1;
    let id = now.last;
    now.open.push((id, tree));
    drop(now);
    Some(Trace {
        index,
        root,
        place,
        id,
        since: millis(),
    })
}
impl Trace {
    /// It has ended. What is another one now counts as done by it, and there is a copy of how it was.
    pub async fn end(self, paths: &Paths, chat: &str, step: &str) -> Traces {
        let Ok(mut now) = tokio::time::timeout(WAIT, self.place.clone().lock_owned()).await else {
            return Traces::default();
        };
        let (paths, chat, step) = (paths.clone(), chat.to_owned(), step.to_owned());
        tokio::task::spawn_blocking(move || {
            let Some(i) = now.open.iter().position(|o| o.0 == self.id) else {
                return Traces::default();
            };
            let (_, before) = now.open.swap_remove(i);
            let Ok(after) = look(&self.index, &self.root, WAIT) else {
                let _ = fs::remove_file(self.index.join("index.lock"));
                return Traces::default();
            };
            // what two at once have done counts for the one that ends first, and only once
            for o in &mut now.open {
                o.1 = after.clone()
            }
            if before == after {
                return Traces::default();
            }
            self.keep(&paths, &chat, &step, &before, &after)
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }
    fn keep(
        &self,
        paths: &Paths,
        chat: &str,
        step: &str,
        before: &str,
        after: &str,
    ) -> Said<Traces> {
        let mut all = changed(&self.index, &self.root, before, after)?;
        // it has become large, or is ignored now
        all.retain(|c| c.new.is_some() || self.root.join(&c.name).symlink_metadata().is_err());
        if all.len() > MANY {
            return Ok(Traces {
                more: all.len(),
                ..Default::default()
            });
        }
        let ids: Vec<&str> = all
            .iter()
            .flat_map(|c| [&c.old, &c.new])
            .flatten()
            .map(String::as_str)
            .collect();
        if ids.is_empty() {
            return Ok(Traces::default());
        }
        let mut data = contents(&self.index, &self.root, &ids)?.into_iter();
        let mut out = Traces::default();
        for c in all {
            let old = c.old.is_some().then(|| data.next()).flatten();
            let new = c.new.is_some().then(|| data.next()).flatten();
            let at = self.root.join(&c.name);
            // another chat has written it meanwhile, and knows that itself
            let hash = compact::hex(new.as_deref().unwrap_or_default());
            if old == new || edits::wrote(&at, &hash, self.since) {
                continue;
            }
            let text = |d: &Option<Vec<u8>>| d.as_ref().is_none_or(|d| !d.contains(&0));
            if !text(&old) || !text(&new) {
                out.more += 1;
                continue;
            }
            let edit = Edit::turns(&at, old, new, Some(c.mode)).part_of(step);
            let name = c.name.display().to_string();
            match edit.keep(paths, chat, &token()) {
                Ok(()) => out.files.push((name, edit.added, edit.removed)),
                Err(_) => out.more += 1,
            }
        }
        Ok(out)
    }
}
/// What nobody needs any more goes: the indexes of folders that are gone, and old and large ones.
fn tidy(paths: &Paths) {
    fn size(at: &Path) -> u64 {
        fs::read_dir(at)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => size(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    }
    for e in fs::read_dir(home(paths)).into_iter().flatten().flatten() {
        let at = e.path();
        let used = at.join("index").metadata().and_then(|m| m.modified());
        let old = used.is_ok_and(|t| t.elapsed().is_ok_and(|t| t > OLD));
        let root = fs::read_to_string(at.join("root")).unwrap_or_default();
        if old || root.is_empty() || !Path::new(&root).is_dir() || size(&at) > ROOM {
            // not under the hands of a command that runs there
            let place = {
                let all = PLACES.lock().unwrap_or_else(|e| e.into_inner());
                all.get(&at).cloned()
            };
            let free = place.as_ref().map(|p| p.try_lock());
            if free.is_none_or(|p| p.is_ok_and(|p| p.open.is_empty())) {
                let _ = fs::remove_dir_all(&at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::worktree::git;
    use std::os::unix::fs::PermissionsExt;

    struct Stand {
        _dir: tempfile::TempDir,
        paths: Paths,
        root: PathBuf,
    }
    impl Stand {
        fn new(with_git: bool) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let top = dir.path().canonicalize().unwrap();
            let paths = Paths {
                home: top.clone(),
                config: top.join("cfg/config.json"),
                state: top.join("state/argonaut"),
            };
            let root = top.join("work");
            fs::create_dir_all(root.join("src")).unwrap();
            fs::create_dir_all(&paths.state).unwrap();
            storage::store(&paths.config, &json!({})).unwrap();
            let s = Self {
                _dir: dir,
                paths,
                root,
            };
            s.write("a.txt", "one\ntwo\n");
            s.write("src/b.txt", "b\n");
            s.write(".gitignore", "target\n");
            if with_git {
                for args in [
                    &["init", "-q"][..],
                    &["add", "."],
                    &[
                        "-c",
                        "user.name=t",
                        "-c",
                        "user.email=t@t",
                        "commit",
                        "-qm",
                        "x",
                    ],
                ] {
                    git(&s.root, args, None).unwrap();
                }
            }
            s
        }
        fn write(&self, name: &str, text: impl AsRef<[u8]>) {
            let at = self.root.join(name);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, text).unwrap()
        }
        async fn follow(&self) -> Trace {
            follow(&self.paths, &self.root).await.expect("it is small")
        }
        fn kept(&self, chat: &str) -> Vec<V> {
            edits::changes(&self.paths, chat)
        }
    }
    fn names_of(t: &Traces) -> Vec<&str> {
        t.files.iter().map(|f| &*f.0).collect()
    }

    #[tokio::test]
    async fn a_command_leaves_what_it_did_and_it_can_be_taken_back() {
        for with_git in [true, false] {
            let s = Stand::new(with_git);
            // not committed, and not by the command
            s.write("a.txt", "one\nmine\n");
            let t = s.follow().await;
            s.write("a.txt", "one\nmine\nmore\n");
            s.write("new/c.txt", "c\n");
            s.write("target/out", "built");
            s.write(".env", "KEY=1");
            s.write("picture", b"\x89PNG\0\0");
            s.write("huge", vec![b'x'; edits::MAX as usize + 1]);
            fs::remove_file(s.root.join("src/b.txt")).unwrap();
            fs::set_permissions(s.root.join(".gitignore"), fs::Permissions::from_mode(0o755))
                .unwrap();
            let got = t.end(&s.paths, "aa", "bb").await;
            assert_eq!(names_of(&got), ["a.txt", "new/c.txt", "src/b.txt"]);
            assert_eq!(got.files[0], ("a.txt".into(), 1, 0));
            assert_eq!(got.more, 1, "a picture has no lines");

            let rows = s.kept("aa");
            assert!(
                rows.iter()
                    .all(|r| r["by"] == "bb" && r["now"] == "applied"),
                "{rows:?}"
            );
            let all: Vec<V> = rows.iter().map(|r| r["step"].clone()).collect();
            let back = edits::undo(&s.paths, "aa", &all, false);
            assert!(back.iter().all(|r| r["result"] == "undone"), "{back:?}");
            let read = |n: &str| fs::read_to_string(s.root.join(n)).unwrap();
            assert_eq!(read("a.txt"), "one\nmine\n");
            assert_eq!(read("src/b.txt"), "b\n");
            assert!(!s.root.join("new/c.txt").exists());
        }
    }
    #[tokio::test]
    async fn nothing_is_told_of_what_others_did() {
        let s = Stand::new(true);
        let t = s.follow().await;
        assert!(t.end(&s.paths, "aa", "b1").await.files.is_empty());

        // between two commands
        s.write("a.txt", "mine\n");
        let (one, two) = (s.follow().await, s.follow().await);
        s.write("src/b.txt", "done by one of them\n");
        // and another chat writes as well, while they run
        let at = s.root.join("c.txt");
        Edit::turns(&at, None, Some(b"theirs\n".into()), None)
            .apply(&s.paths, "dd", "d1")
            .unwrap();
        assert_eq!(
            names_of(&two.end(&s.paths, "aa", "b2").await),
            ["src/b.txt"]
        );
        let got = one.end(&s.paths, "cc", "b3").await;
        assert!(got.files.is_empty(), "once is enough: {got:?}");
        assert_eq!((s.kept("aa").len(), s.kept("cc").len()), (1, 0));
    }
    #[tokio::test]
    async fn a_file_is_kept_as_it_lies_there() {
        let s = Stand::new(true);
        s.write(".gitattributes", "* text=auto eol=lf filter=none\n");
        s.write("a.txt", "one\r\ntwo\r\n");
        let t = s.follow().await;
        s.write("a.txt", "one\r\nthree\r\n");
        t.end(&s.paths, "aa", "bb").await;
        let r = &s.kept("aa")[0];
        let copy = edits::folder(&s.paths, "aa").join(format!("{}.before", s_of(&r["step"])));
        assert_eq!(fs::read(copy).unwrap(), b"one\r\ntwo\r\n");
    }
    fn s_of(v: &V) -> &str {
        v.as_str().unwrap()
    }
    #[tokio::test]
    async fn a_whole_new_state_is_only_counted() {
        let s = Stand::new(true);
        let t = s.follow().await;
        for i in 0..=MANY {
            s.write(&format!("many/{i}"), "x\n")
        }
        let got = t.end(&s.paths, "aa", "bb").await;
        assert_eq!((got.files.len(), got.more), (0, MANY + 1));
        assert!(s.kept("aa").is_empty());
    }
}
