//! A program on a hidden screen, when this computer has what it needs for it.
#![cfg(target_os = "linux")]
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use argonaut_screens::{
    At, LAPTOP,
    app::{App, missing},
    face::Face,
    keys::Key,
    picture::Picture,
};
use tokio::process::Command;

/// One window, written with nothing but the library that speaks with X: it shows what was done to it as colours.
#[tokio::test(flavor = "multi_thread")]
async fn a_program_is_seen_and_used() {
    if let Some(why) = missing() {
        eprintln!("{why}, so nothing was tested");
        return;
    }
    let face: Arc<Face> = Arc::default();
    let t = Instant::now();
    let c = Command::new(env!("CARGO_BIN_EXE_argonaut-test-window"));
    let app = App::start("test", |_, _| Ok(c), LAPTOP, face.clone())
        .await
        .unwrap();
    eprintln!("open {:?}", t.elapsed());
    let look = app.look(false, "").await.unwrap();
    assert!(
        look.text().contains("window \"A test\" 1280×800 at 0,0"),
        "{}",
        look.text()
    );
    let color = async |app: &App| {
        app.settle().await;
        let p = app.shot(1., None).await.unwrap();
        Picture::read(&p.data)
            .unwrap()
            .to_rgb8()
            .get_pixel(400, 300)
            .0
    };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12);
    let c = color(&app).await;
    assert!(near(c, [255, 255, 255]), "{c:?}");
    app.tap(At { x: 400., y: 300. }, 1, Duration::ZERO)
        .await
        .unwrap();
    let c = color(&app).await;
    assert!(near(c, [200, 40, 40]), "{c:?}");
    app.text("aЯ👋").await.unwrap();
    app.key(&Key::read("ctrl+shift+b").unwrap()).await.unwrap();
    app.scroll(None, 0., 100.).await.unwrap();
    app.settle().await;
    let said: Vec<String> = face
        .rows(0)
        .into_iter()
        .map(|r| format!("{}x{}", r.text, r.times))
        .collect();
    eprintln!("{said:?}");
    for part in [
        "button 1 at 400,300x1",
        "sign 61 heldx1",
        "sign 100042fx1",
        "sign 101f44bx1",
        "sign 42 held shift controlx1",
        "button 5",
    ] {
        assert!(
            said.iter().any(|s| s.contains(part.trim_end_matches("x1"))),
            "{part} in {said:?}"
        )
    }
    app.key(&Key::read("q").unwrap()).await.unwrap();
    for _ in 0..60 {
        if face.state().gone {
            assert_eq!(face.state().error, "test has ended");
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await
    }
    panic!("it has not ended")
}
#[tokio::test(flavor = "multi_thread")]
async fn one_without_a_window_says_why() {
    if missing().is_some() {
        return;
    }
    let mut c = Command::new("/bin/sh");
    c.args(["-c", "echo 'no such library' >&2; exit 4"]);
    let e = App::start("test", |_, _| Ok(c), LAPTOP, Arc::default())
        .await
        .err()
        .unwrap();
    assert!(
        e.contains("has ended with 4") && e.contains("no such library"),
        "{e}"
    );
}
