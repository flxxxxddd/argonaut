//! A whole phone, when one is named: `ARGONAUT_TEST_PHONE=name cargo test -p argonaut-screens --test phone`. It is used
//! by hand, since a phone takes minutes to start and no machine that tests us has one. What they tell is tested beside
//! the code that reads it.
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use argonaut_screens::{
    face::Face,
    phone::{Kind, Phone, Tools},
};

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_is_read_and_used() {
    let Ok(name) = std::env::var("ARGONAUT_TEST_PHONE") else {
        eprintln!("no phone is named, so nothing was tested");
        return;
    };
    // `ARGONAUT_TEST_TOOLS` is a folder with `axe/axe` in it
    let own = std::env::var_os("ARGONAUT_TEST_TOOLS").unwrap_or_else(|| "/none".into());
    let tools = Tools::find(Path::new(&own));
    eprintln!("{tools:?}");
    let all = tools.devices().await;
    let d = all
        .iter()
        .find(|d| d.id == name || d.name == name)
        .expect("such a phone")
        .clone();
    let face: Arc<Face> = Arc::default();
    let t = Instant::now();
    let p = Phone::open(d.clone(), &tools, face.clone()).await.unwrap();
    eprintln!("open {:?} {:?}", t.elapsed(), face.state());
    let settings = if d.kind == Kind::Android {
        "com.android.settings"
    } else {
        "com.apple.Preferences"
    };
    p.go(settings).await.unwrap();
    p.settle().await;
    let t = Instant::now();
    let look = p.look(false, "").await.unwrap();
    eprintln!("look {:?}\n{}", t.elapsed(), look.text());
    let row = look
        .marks
        .iter()
        .find(|m| m.name.contains("General") || m.name.contains("Display"))
        .expect("a row")
        .clone();
    let t = Instant::now();
    p.tap(p.spot(&row.id).await.unwrap().middle(), 1, Duration::ZERO)
        .await
        .unwrap();
    p.settle().await;
    let news = p.news().await.unwrap();
    eprintln!("tap {:?}\n{news}", t.elapsed());
    assert!(!news.starts_with("nothing"));
    p.scroll(None, 0., 300.).await.unwrap();
    p.settle().await;
    eprintln!("{}", p.news().await.unwrap());
    let shot = p.shot(1., None).await.unwrap();
    if let Some(to) = std::env::var_os("ARGONAUT_TEST_PICTURE") {
        std::fs::write(to, &shot.data).unwrap()
    }
    eprintln!("{}x{} {} bytes", shot.w, shot.h, shot.data.len());
    p.dark(true).await.unwrap();

    // pictures while someone looks, and something moves
    let mut frames = face.frames();
    p.watch(true);
    let (mut n, mut turned, t) = (0, 0, Instant::now());
    let size = face.state().size;
    while t.elapsed() < Duration::from_secs(4) {
        if tokio::time::timeout(Duration::from_millis(100), frames.changed())
            .await
            .is_ok()
        {
            n += 1;
            frames.borrow_and_update();
        }
        if t.elapsed().as_millis() / 400 >= turned {
            turned += 1;
            p.touch(argonaut_screens::Touch::Wheel {
                x: size.w as f64 / 2.,
                y: size.h as f64 / 2.,
                dx: 0.,
                dy: if turned % 2 == 0 { 300. } else { -300. },
            })
        }
    }
    eprintln!("{n} pictures in {:?}", t.elapsed());
    // the agent taps while a person scrolls
    let (a, b) = tokio::join!(
        p.scroll(None, 0., 200.),
        p.tap(argonaut_screens::At { x: 200., y: 30. }, 1, Duration::ZERO)
    );
    a.and(b).unwrap();
    let wrong: Vec<_> = face
        .rows(0)
        .into_iter()
        .filter(|r| r.kind == "warn")
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
    p.watch(false);
    p.button("home").await.unwrap();
    p.dark(false).await.unwrap();
    eprintln!("{:?}", p.apps().await.unwrap());
    let logs = p.logs(settings, 60).await.unwrap();
    eprintln!("{}", logs.lines().take(5).collect::<Vec<_>>().join("\n"));
    p.close(false).await;
}
