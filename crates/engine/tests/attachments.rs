mod common;
use argonaut_engine::{attachments::*, context::*, s, storage::Paths};
use common::Hub;
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt};
#[tokio::test]
async fn files_and_history() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths {
        home: t.path().into(),
        state: t.path().join("state"),
        config: t.path().join("cfg"),
    };
    let txt = t.path().join("a.txt");
    let pic = t.path().join("image.png");
    let pdf = t.path().join("b.pdf");
    let bin = t.path().join("bin");
    fs::write(&txt, [0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2]).unwrap();
    fs::write(&pic, b"\x89PNG123").unwrap();
    fs::write(&pdf, b"%PDF-1").unwrap();
    fs::write(&bin, [0, 1, 2, 0]).unwrap();
    let c = json!({"text":" hi ","files":[txt,pic,pdf,bin],"with":["window"],"window":{"app":"test","title":"demo"}});
    let m = prepare(&paths, "aa", &c).await.unwrap();
    let files = &m["files"];
    assert_eq!(files[3]["kind"], "other");
    assert_eq!(fs::read_to_string(s(&files[0]["path"])).unwrap(), "Привет");
    assert_eq!(
        fs::metadata(s(&files[1]["path"]))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let reply = json!({"role":"assistant","halves":[0],"parts":[{"type":"thinking","text":"omit"},{"type":"text","text":"one"},{"type":"tool","step":1,"call":"echo1","command":"echo hi","why":"test","state":"done","code":0,"told":"excerpt","output":"raw"}]});
    for api in [Api::Anthropic, Api::OpenAI] {
        let h = api
            .history(&[m.clone(), reply.clone()], false)
            .await
            .unwrap();
        assert_eq!(h[2]["content"], CUT_COMMAND);
        assert_eq!(
            h[0]["content"][1]["type"],
            if api == Api::Anthropic {
                "image"
            } else {
                "image_url"
            }
        );
        assert_eq!(
            h[0]["content"][2]["type"],
            if api == Api::Anthropic {
                "document"
            } else {
                "file"
            }
        );
        assert_eq!(h[0]["content"][4]["text"], "Focused window: test: demo");
        let encoded = serde_json::to_string(&h).unwrap();
        assert!(!encoded.contains("omit") && !encoded.contains("raw"));
        assert!(encoded.contains("excerpt"))
    }
    fs::remove_file(s(&files[0]["path"])).unwrap();
    assert_eq!(
        Api::Anthropic.content(&m, false).await.unwrap()[0]["text"],
        "File a.txt: it is gone"
    );
    assert!(
        prepare(
            &paths,
            "bb",
            &json!({"files":[txt,t.path().join("missing")]})
        )
        .await
        .is_err()
    );
    assert_eq!(
        fs::read_dir(paths.state.join("files/bb")).unwrap().count(),
        0
    );
    assert!(txt.exists())
}
#[tokio::test]
async fn what_the_window_has_read_is_not_looked_for_again() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths {
        home: t.path().into(),
        state: t.path().join("state"),
        config: t.path().join("cfg"),
    };
    for (clip, told) in [
        (
            " from the window\n".to_owned(),
            "from the window".to_owned(),
        ),
        ("".into(), "(no text)".into()),
        ("я".repeat(30_000), "я".repeat(20_000)),
    ] {
        let c = json!({"text":"hi","with":["clipboard"],"clip":clip});
        let m = prepare(&paths, "aa", &c).await.unwrap();
        let told = json!([{"name":"clipboard","text":format!("Clipboard:\n{told}")}]);
        assert_eq!(m["context"], told)
    }
}
#[cfg(target_os = "linux")]
#[test]
fn clipboard() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    let paste = bin.join("wl-paste");
    fs::write(
        &paste,
        "#!/bin/sh\nif [ \"$1\" = -l ];then echo text/uri-list;else echo file://$HOME/a%20b;fi\n",
    )
    .unwrap();
    fs::set_permissions(&paste, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.join("a b"), "ok").unwrap();
    let mut hub = Hub::start(root);
    hub.send(json!({"do":"paste"}));
    assert_eq!(hub.wait("pasted"), json!([root.join("a b")]));
    fs::write(&paste, "#!/bin/sh\necho 'image/png text/plain'\n").unwrap();
    hub.send(json!({"do":"paste"}));
    assert!(hub.wait("pasted").is_null())
}
#[test]
fn forget_only_temporary() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let made = root.join("state/argonaut/made");
    fs::create_dir_all(&made).unwrap();
    let own = root.join("own.png");
    let temp = made.join("test.png");
    fs::write(&own, "example").unwrap();
    fs::write(&temp, "temporary").unwrap();
    let mut h = Hub::start(root);
    for file in [&own, &temp] {
        h.send(json!({"do":"forget","path":file}))
    }
    h.send(json!({"do":"open","chat":""}));
    h.wait("dialog");
    assert!(own.exists());
    assert!(!temp.exists())
}
/// A white picture, as plain as they come.
fn bmp(wide: u32, high: u32) -> Vec<u8> {
    let size = (wide * 3).next_multiple_of(4) * high;
    let mut all = b"BM".to_vec();
    for n in [
        54 + size,
        0,
        54,
        40,
        wide,
        high,
        1 | 24 << 16,
        0,
        size,
        0,
        0,
        0,
        0,
    ] {
        all.extend(n.to_le_bytes())
    }
    all.resize(all.len() + size as usize, 255);
    all
}
/// Width and height as the first frame of a jpeg has them.
fn size(jpeg: &[u8]) -> (u16, u16) {
    let mut at = 2;
    loop {
        let two = |n: usize| u16::from_be_bytes([jpeg[at + n], jpeg[at + n + 1]]);
        if matches!(jpeg[at + 1], 0xc0..=0xc2) {
            return (two(7), two(5));
        }
        at += 2 + two(2) as usize
    }
}
#[tokio::test]
async fn real_image_and_pdf_helpers() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths {
        home: t.path().into(),
        state: t.path().join("state"),
        config: t.path().join("config"),
    };
    let file = t.path().join("fixture.bmp");
    // A large one becomes smaller, and a small one stays as it is.
    for (from, to) in [((3000, 300), (2400, 240)), ((300, 30), (300, 30))] {
        fs::write(&file, bmp(from.0, from.1)).unwrap();
        let img = attach(&paths, "ab", &file).await.unwrap();
        assert_eq!(img["mime"], "image/jpeg");
        let at = s(&img["path"]);
        assert_eq!(size(&fs::read(at).unwrap()), to);
        let mode = fs::metadata(at).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let file = t.path().join("fixture.pdf");
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = String::from("0000000000 65535 f \n");
    let content = "BT /F1 14 Tf 50 50 Td (Argonaut) Tj ET";
    let stream = format!(
        "<< /Length {} >>\nstream\n{content}\nendstream",
        content.len()
    );
    for (i,obj) in ["<< /Type /Catalog /Pages 2 0 R >>","<< /Type /Pages /Kids [3 0 R] /Count 1 >>","<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>","<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",&stream].iter().enumerate(){offsets+=&format!("{:010} 00000 n \n",pdf.len());pdf+=&format!("{} 0 obj\n{obj}\nendobj\n",i+1)}
    pdf += &format!(
        "xref\n0 6\n{offsets}trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n{}\n%%EOF\n",
        pdf.len()
    );
    fs::write(&file, pdf).unwrap();
    let doc = attach(&paths, "ab", &file).await.unwrap();
    let part = Api::OpenAI
        .content(&json!({"files":[doc]}), true)
        .await
        .unwrap();
    assert!(s(&part).contains("Argonaut"));
    fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(22_000_001)
        .unwrap();
    assert!(
        attach(&paths, "ab", &file)
            .await
            .unwrap_err()
            .contains("22 at most")
    );
}
