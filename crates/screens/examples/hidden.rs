//! Tries a program on the hidden screen: `cargo run -p argonaut-screens --example hidden -- OUT.jpg COMMAND`.
#[cfg(target_os = "linux")]
#[tokio::main]
async fn main() {
    use argonaut_screens::{LAPTOP, app::App, face::Face};
    use std::sync::Arc;
    let mut a = std::env::args().skip(1);
    let (to, line) = (a.next().unwrap(), a.next().unwrap());
    let mut c = tokio::process::Command::new("/bin/sh");
    c.args(["-c", &line]);
    let face: Arc<Face> = Arc::default();
    match App::start("program", |_, _| Ok(c), LAPTOP, face.clone()).await {
        Ok(app) => {
            tokio::time::sleep(std::time::Duration::from_millis(900)).await;
            println!("{}", app.look(false, "").await.unwrap().text());
            std::fs::write(to, app.shot(1., None).await.unwrap().data).unwrap();
            app.close().await
        }
        Err(e) => println!("{e}"),
    }
    for r in face.rows(0).iter().take(8) {
        println!("{} {}", r.kind, r.text)
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {}
