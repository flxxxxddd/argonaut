//! With a real browser, when there is one. Without one these say so and pass.
use std::{path::Path, sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};

use argonaut_screens::{
    LAPTOP, PHONE, Touch,
    browser::{self, Browser},
    keys::Key,
    page::Page,
    picture::Picture,
    serve::Server,
};

struct Stand {
    page: Page,
    browser: Arc<Browser>,
    at: String,
    _server: Server,
    _dir: tempfile::TempDir,
}
async fn stand() -> Option<Stand> {
    // `ARGONAUT_TEST_OBSCURA` is a folder with Obscura in it, and `ARGONAUT_TEST_BROWSER` is the name of another
    let own = std::env::var_os("ARGONAUT_TEST_OBSCURA");
    let here = browser::all(Path::new(own.as_deref().unwrap_or("/none".as_ref())));
    let found = here
        .into_iter()
        .filter(|b| (b.id == "obscura") == own.is_some())
        .find(|b| std::env::var("ARGONAUT_TEST_BROWSER").map_or(true, |id| b.id == id));
    let Some(found) = found else {
        eprintln!("there is no browser here, so nothing was tested");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    let site = dir.path().join("site");
    std::fs::create_dir(&site).unwrap();
    std::fs::write(site.join("index.html"), include_str!("site.html")).unwrap();
    std::fs::write(
        site.join("other.html"),
        "<title>Other</title><h1>The other one</h1>",
    )
    .unwrap();
    let mut server = Server::files(site).await.unwrap();
    let at = server.ready(Duration::from_secs(1)).await.unwrap();
    let browser = Browser::start(&found, &dir.path().join("profile"))
        .await
        .unwrap();
    let page = browser.page(Arc::default()).await.unwrap();
    page.go(&at).await.unwrap();
    Some(Stand {
        page,
        browser,
        at,
        _server: server,
        _dir: dir,
    })
}
async fn id(p: &Page, name: &str) -> String {
    let look = p.look(true, "").await.unwrap();
    let found = look.marks.iter().find(|m| m.name.contains(name));
    found
        .unwrap_or_else(|| panic!("no {name} in\n{}", look.text()))
        .id
        .clone()
}
async fn tap(p: &Page, name: &str) -> String {
    let id = id(p, name).await;
    let (area, _) = p.spot(&id).await.unwrap();
    p.tap(area.middle(), 1, Duration::ZERO).await;
    p.settle().await;
    p.news().await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_read_and_used() {
    let Some(s) = stand().await else { return };
    let p = &s.page;
    let look = p.look(false, "").await.unwrap();
    let text = look.text();
    eprintln!("{text}");
    for part in [
        "A small shop",
        "heading",
        "link",
        "Your name",
        "checkbox",
        "disabled",
        "Only on wide",
    ] {
        assert!(text.contains(part), "{part} is missing in\n{text}")
    }
    assert!(!text.contains("Sure?"), "what is hidden is not told");
    assert_eq!(
        text.matches("Your name").count(),
        1,
        "a field and its words are one"
    );
    // the small browser measures no words, and has some more gaps
    let full = s.browser.id != "obscura";
    if full {
        let news = tap(p, "Quickly").await;
        assert!(news.contains("checkbox \"Quickly\" [checked]"), "{news}");
    }

    // words of any language, a choice, a tick, and then the button
    let field = id(p, "Your name").await;
    p.focus(&field, true).await.unwrap();
    p.text("Ада 👋").await.unwrap();
    let list = id(p, "Size").await;
    assert!(p.choose(&list, "large").await.unwrap());
    tap(p, "as a gift").await;
    let news = tap(p, "Order").await;
    assert!(news.contains("hello Ада 👋, large, as a gift"), "{news}");
    assert!(news.starts_with("what has changed"), "{news}");

    // the same with keys
    p.focus(&field, true).await.unwrap();
    for k in ["A", "d", "a", "Enter"] {
        p.key(&Key::read(k).unwrap()).await.unwrap()
    }
    p.settle().await;
    let news = p.news().await.unwrap();
    assert!(news.contains("hello Ada, large"), "{news}");

    // something lies over it, and something is off
    let order = id(p, "Order").await;
    let news = tap(p, "Ask").await;
    assert!(news.contains("Sure?"), "{news}");
    let (_, over) = p.spot(&order).await.unwrap();
    assert!(!over.is_empty());
    tap(p, "Yes").await;
    let (_, over) = p.spot(&order).await.unwrap();
    assert_eq!(over, "");
    let off = id(p, "Not now").await;
    assert!(p.spot(&off).await.is_err());

    // below what is seen, and in a shadow
    tap(p, "In a shadow").await;
    let (y, most) = p.scroll("", 0., -5000.).await.unwrap();
    assert_eq!(y, 0.);
    assert!(most > 500.);
    assert!(p.look(false, "").await.unwrap().text().contains("inside"));

    // it waits
    let later = id(p, "Later").await;
    let (area, _) = p.spot(&later).await.unwrap();
    p.tap(area.middle(), 1, Duration::ZERO).await;
    assert!(
        p.waits("it is done", false, Duration::from_secs(5))
            .await
            .unwrap()
    );
    assert!(
        !p.waits("never there", false, Duration::from_millis(200))
            .await
            .unwrap()
    );
    assert!(
        p.waits("never there", true, Duration::from_millis(200))
            .await
            .unwrap()
    );

    // to another page and back
    tap(p, "Other page").await;
    let st = p.face().state();
    assert_eq!(
        (st.title.as_str(), st.back, st.forward),
        ("Other", true, false)
    );
    assert!(st.place.ends_with("/other.html"));
    p.step(-1).await.unwrap();
    let st = p.face().state();
    assert_eq!(
        (st.title.as_str(), st.back, st.forward),
        ("A small shop", false, true)
    );
    assert!(p.step(-5).await.is_err());
    let e = p.go("http://localhost:1/").await.unwrap_err();
    assert!(e.contains("nobody listens") || e.contains("unsafe"), "{e}");
    p.go(&s.at).await.unwrap();
    assert_eq!(p.face().state().error, "");
    s.browser.close().await;
    assert!(!s.browser.up());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_heard() {
    let Some(s) = stand().await else { return };
    let p = &s.page;
    let rows = p.face().rows(0);
    assert!(
        rows.iter().any(|r| r.kind == "log" && r.text == "ready 3"),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r.kind == "net" && r.status == Some(200) && r.from == s.at)
    );
    let last = p.face().last();
    tap(p, "Break").await;
    tap(p, "Load").await;
    let rows = p.face().rows(last);
    let find = |k: &str| {
        rows.iter()
            .find(|r| r.kind == k)
            .unwrap_or_else(|| panic!("{k} in {rows:?}"))
    };
    let said = if s.browser.id == "obscura" {
        "soon Object"
    } else {
        "soon {a: 1}"
    };
    assert_eq!(find("warn").text, said);
    if s.browser.id != "obscura" {
        assert!(find("warn").from.starts_with(&s.at), "{:?}", find("warn"))
    }
    assert!(
        find("error")
            .text
            .contains("Cannot read properties of null")
    );
    let net = find("net");
    eprintln!("{rows:?}");
    assert_eq!((net.status, net.bad()), (Some(404), true));
    assert!(net.from.ends_with("/none.json"));
    // and what code in it gives
    assert_eq!(p.eval("1 + 1 + 'x'").await.unwrap(), "2x");
    assert_eq!(p.eval("document.title").await.unwrap(), "A small shop");
    assert_eq!(
        p.eval("await Promise.resolve([1])").await.unwrap(),
        "[\n  1\n]"
    );
    assert!(
        p.eval("nope()")
            .await
            .unwrap_err()
            .contains("nope is not defined")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_seen() {
    let Some(s) = stand().await else { return };
    let p = &s.page;
    let shot = p.shot(1., false, None).await.unwrap();
    let light = Picture::read(&shot.data).unwrap().to_rgb8();
    assert_eq!((light.width(), light.height()), (LAPTOP.w, LAPTOP.h));
    p.dark(true).await.unwrap();
    let dark = Picture::read(&p.shot(1., false, None).await.unwrap().data)
        .unwrap()
        .to_rgb8();
    assert!(light.get_pixel(5, 5)[0] > 240 && dark.get_pixel(5, 5)[0] < 40);
    let whole = p.shot(1., true, None).await.unwrap();
    assert!(whole.h > 1400.);

    p.size(PHONE).await.unwrap();
    let look = p.look(false, "").await.unwrap();
    assert!(!look.text().contains("Only on wide"), "{}", look.text());
    let small = Picture::read(&p.shot(1., false, None).await.unwrap().data)
        .unwrap()
        .to_rgb8();
    assert_eq!((small.width(), small.height()), (PHONE.w, PHONE.h));
    let part = id(p, "Order").await;
    let area = look.mark(&part).unwrap().area;
    let part = p.shot(3., false, Some(area)).await.unwrap();
    let part = Picture::read(&part.data).unwrap().to_rgb8();
    assert!(
        (part.width() as f64 - area.w * 3.).abs() < 4.,
        "{} {area:?}",
        part.width()
    );

    // pointed at
    let at = area.middle();
    let (under, name) = p.under(at).await.unwrap();
    assert!(name.contains("button"), "{name}");
    assert!((under.w - area.w).abs() < 2.);
    let picked = p.pick(at).await.unwrap();
    assert_eq!(picked.text, "Order");
    assert!(
        picked.html.starts_with("<button") && picked.path.contains("button"),
        "{picked:?}"
    );
    assert!(!picked.styles.is_empty());

    // it moves, and then it rests
    p.size(LAPTOP).await.unwrap();
    let mut frames = p.face().frames();
    p.watch(Some((1280, 800))).await;
    let mut seen = (0, 0);
    // it is rolled until enough was seen of it, and a slow machine needs its time for that
    let end = tokio::time::Instant::now() + Duration::from_secs(20);
    while (seen.0 <= 5 || seen.1 == 0)
        && tokio::time::timeout_at(end, frames.changed()).await.is_ok()
    {
        let f = frames.borrow_and_update().clone().unwrap();
        if f.sharp {
            seen.1 += 1
        } else {
            seen.0 += 1
        }
        if seen.0 <= 5 {
            p.touch(Touch::Wheel {
                x: 300.,
                y: 300.,
                dx: 0.,
                dy: 30.,
            })
        }
    }
    eprintln!("{seen:?} pictures");
    assert!(seen.0 > 5 && seen.1 >= 1, "{seen:?}");
    p.watch(None).await;
}

/// A browser draws in another size while it takes a picture, and two at once left it in the size of the other one.
#[tokio::test(flavor = "multi_thread")]
async fn pictures_taken_at_once_are_all_right() {
    let Some(s) = stand().await else { return };
    if s.browser.id == "obscura" {
        return;
    }
    let p = &s.page;
    p.size(LAPTOP).await.unwrap();
    let first = p.shot(1., false, None).await.unwrap();
    let right = |p: Picture| p.against(&first.data).unwrap().part < 0.01;
    let mut frames = p.face().frames();
    p.watch(Some((1280, 800))).await;
    let seen = tokio::spawn(async move {
        let mut all = vec![];
        // none is shown while the others are taken, and the last one of a page that rests is the sharp one
        let mut most = Duration::from_secs(30);
        while let Ok(Ok(())) = tokio::time::timeout(most, frames.changed()).await {
            all.push(frames.borrow_and_update().clone().unwrap());
            most = Duration::from_secs(2)
        }
        all
    });
    for i in 0..10 {
        p.touch(Touch::Move {
            x: 300. + i as f64,
            y: 300.,
        });
        let later = |ms, dots| async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            p.shot(dots, false, None).await.unwrap()
        };
        // the last one about when a page that rests gets its sharp picture
        let (a, b, c) = tokio::join!(later(0, 1.), later(i % 5 * 7, 2.), later(140 + i * 5, 1.));
        assert!(
            right(a) && right(b) && right(c),
            "the pictures of round {i}"
        );
    }
    let seen = seen.await.unwrap();
    assert!(!seen.is_empty());
    for (i, f) in seen.iter().enumerate() {
        let data = STANDARD.decode(&*f.data).unwrap();
        let (kind, w, h) = ("image/jpeg", 1280., 800.);
        assert!(right(Picture { kind, data, w, h }), "picture {i}");
    }
}
