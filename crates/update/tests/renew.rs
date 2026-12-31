//! From one version to the next, with a server and programs that are only scripts.
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    thread,
};

use argonaut_update::{New, Place, Why};

/// Hands out one file, as often as it is asked.
fn serve(body: Vec<u8>) -> String {
    let at = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a", at.local_addr().unwrap());
    thread::spawn(move || {
        for to in at.incoming() {
            let mut to = to.unwrap();
            for line in BufReader::new(to.try_clone().unwrap()).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            to.write_all(head.as_bytes()).unwrap();
            let _ = to.write_all(&body);
        }
    });
    url
}
fn program(at: &Path, version: &str) {
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(at, format!("#!/bin/sh\necho argonaut {version}\n")).unwrap();
    fs::set_permissions(at, fs::Permissions::from_mode(0o755)).unwrap();
}
/// An archive with the program at `inside`, and what the feed says of it.
fn pack(tmp: &Path, inside: &str, says: &str, version: &str) -> New {
    let root = tmp.join(format!("pack-{says}-{version}"));
    program(&root.join(inside), says);
    let to = tmp.join("a.tar.gz");
    let packed = Command::new("tar")
        .args(["-czf", to.to_str().unwrap(), "-C", root.to_str().unwrap()])
        .arg(inside.split('/').next().unwrap())
        .status();
    assert!(packed.unwrap().success());
    let body = fs::read(&to).unwrap();
    New {
        version: version.into(),
        page: "p".into(),
        archive: serde_json::from_value(serde_json::json!({
            "bytes": body.len(),
            "sha256": argonaut_fetch::hash(&to).unwrap(),
            "url": serve(body),
        }))
        .unwrap(),
    }
}
fn says(place: &Place) -> String {
    let program = place.programs().join("argonaut");
    let out = Command::new(program).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().into()
}
fn names(at: &Path) -> Vec<String> {
    let mut all: Vec<_> = fs::read_dir(at)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    all.sort();
    all
}
fn versions(tmp: &Path) -> (PathBuf, Place) {
    let root = tmp.join("argonaut");
    program(&root.join("versions/0.1.0/argonaut"), "0.1.0");
    symlink("versions/0.1.0", root.join("current")).unwrap();
    // started over a link, as from ~/.local/bin
    let link = tmp.join("argonaut-link");
    symlink(root.join("current/argonaut"), &link).unwrap();
    let place = Place::of(&link).unwrap();
    (fs::canonicalize(root).unwrap(), place)
}

#[test]
fn a_folder_with_versions_goes_on_to_the_next() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, place) = versions(tmp.path());
    assert_eq!(place, Place::Versions(root.clone()));
    let mut was = 0.;
    let ready = place
        .bring(&pack(tmp.path(), "argonaut", "0.2.0", "0.2.0"), |p| {
            assert!(p >= was);
            was = p;
            true
        })
        .unwrap();
    assert!(was == 1. && says(&place) == "argonaut 0.1.0");
    ready.put().unwrap();
    assert_eq!(place.start(), root.join("current/argonaut"));
    assert_eq!(says(&place), "argonaut 0.2.0");
    assert_eq!(names(&root), ["current", "versions"]);
    // the one before stays, those before it do not
    assert_eq!(names(&root.join("versions")), ["0.1.0", "0.2.0"]);
    let next = pack(tmp.path(), "argonaut", "0.3.0", "0.3.0");
    place.bring(&next, |_| true).unwrap().put().unwrap();
    assert_eq!(names(&root.join("versions")), ["0.2.0", "0.3.0"]);
}
#[test]
fn a_bundle_is_changed_as_a_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let bundle = tmp.path().join("Applications/Argonaut.app");
    program(&bundle.join("Contents/MacOS/argonaut"), "0.1.0");
    fs::write(bundle.join("Contents/old"), "").unwrap();
    let place = Place::of(&bundle.join("Contents/MacOS/argonaut")).unwrap();
    let inside = "Argonaut.app/Contents/MacOS/argonaut";
    let ready = place.bring(&pack(tmp.path(), inside, "0.2.0", "0.2.0"), |_| true);
    ready.unwrap().put().unwrap();
    assert_eq!(says(&place), "argonaut 0.2.0");
    assert_eq!(place.start(), fs::canonicalize(&bundle).unwrap());
    assert_eq!(names(&bundle.join("Contents")), ["MacOS"]);
    assert_eq!(names(&tmp.path().join("Applications")), ["Argonaut.app"]);
}
#[test]
fn one_that_does_not_start_never_gets_there() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, place) = versions(tmp.path());
    let other = pack(tmp.path(), "argonaut", "0.1.9", "0.2.0");
    let why = place.bring(&other, |_| true).unwrap_err();
    assert!(why.contains("does not start"), "{why}");
    let mut changed = pack(tmp.path(), "argonaut", "0.2.0", "0.2.0");
    changed.archive.sha256 = "0".repeat(64);
    assert!(place.bring(&changed, |_| true).is_err());
    assert!(names(&root.join("new")).is_empty());
    assert_eq!(says(&place), "argonaut 0.1.0");
}
#[test]
fn what_others_have_put_there_is_theirs() {
    let tmp = tempfile::tempdir().unwrap();
    let usr = tmp.path().join("usr/bin/argonaut");
    program(&usr, "0.1.0");
    assert_eq!(Place::of(&usr), Err(Why::Others));
    let moved = tmp
        .path()
        .join("AppTranslocation/x/d/Argonaut.app/Contents/MacOS/argonaut");
    program(&moved, "0.1.0");
    assert_eq!(Place::of(&moved), Err(Why::Unmoved));
    let (root, _) = versions(tmp.path());
    fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).unwrap();
    // root may write everywhere
    if fs::write(root.join("x"), "").is_err() {
        let program = root.join("versions/0.1.0/argonaut");
        assert_eq!(Place::of(&program), Err(Why::Closed));
    }
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
}
