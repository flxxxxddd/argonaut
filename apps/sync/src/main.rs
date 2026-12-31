use argonaut_sync::{Config, Limits, Server, Store, app};
use std::{env, path::PathBuf, process::ExitCode, time::Duration};
use tokio::signal::unix::{SignalKind, signal};

fn number(name: &str, or: i64) -> Result<i64, String> {
    match env::var(name) {
        Ok(v) if !v.is_empty() => v
            .parse()
            .ok()
            .filter(|n| *n > 0)
            .ok_or(format!("{name} is not a number above zero")),
        _ => Ok(or),
    }
}
fn data() -> Result<PathBuf, String> {
    let dir = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "data".into()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir.join("sync.db"))
}
async fn run() -> Result<(), String> {
    match env::args().nth(1).as_deref() {
        None => {}
        // A backup was put back: whoever is ahead of it has to say everything again.
        Some("restored") => {
            let store = Store::open(&data()?, Limits::default()).map_err(|e| e.to_string())?;
            let n = store.renew().map_err(|e| e.to_string())?;
            println!("{n} spaces will be looked at from the start");
            return Ok(());
        }
        Some(_) => return Err("usage: argonaut-sync [restored]".into()),
    }
    let invite = env::var("ARGONAUT_SYNC_INVITE")
        .ok()
        .filter(|v| !v.is_empty());
    if invite.is_none() && env::var("ARGONAUT_SYNC_OPEN").as_deref() != Ok("1") {
        return Err("set ARGONAUT_SYNC_INVITE to a secret, or ARGONAUT_SYNC_OPEN=1 to let everybody make a space".into());
    }
    let own = Limits::default();
    let limits = Limits {
        one: number("ARGONAUT_SYNC_BOX_MB", own.one as i64 >> 20)? as usize * (1 << 20),
        space: number("ARGONAUT_SYNC_SPACE_MB", own.space >> 20)? * (1 << 20),
        boxes: number("ARGONAUT_SYNC_BOXES", own.boxes)?,
    };
    let store = Store::open(&data()?, limits).map_err(|e| e.to_string())?;
    let server = Server::new(
        store,
        Config {
            invite,
            wait: Duration::from_secs(50),
        },
    );
    let at = format!("0.0.0.0:{}", number("PORT", 8080)?);
    let listener = tokio::net::TcpListener::bind(&at)
        .await
        .map_err(|e| format!("{at}: {e}"))?;
    eprintln!("argonaut-sync {} at {at}", env!("CARGO_PKG_VERSION"));
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    // Who waits for changes would hold the end up for the whole wait, and asks again anyway.
    tokio::select! {
        r = axum::serve(listener, app(server)) => r.map_err(|e| e.to_string()),
        _ = term.recv() => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}
#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("argonaut-sync: {e}");
            ExitCode::FAILURE
        }
    }
}
