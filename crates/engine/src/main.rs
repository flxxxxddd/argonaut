use argonaut_engine::{config, list, s, storage::Paths};
use std::io;
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 1 || !matches!(args[0].as_str(), "serve" | "daemon" | "models" | "wall") {
        eprintln!("usage: argonaut-engine serve | daemon | models");
        std::process::exit(1)
    }
    let paths = Paths::discover()?;
    if args[0] == "wall" {
        return argonaut_engine::wall::run(paths);
    }
    if args[0] == "models" {
        let cfg = config::load(&paths)?;
        let mut lines = Vec::new();
        for p in list(&cfg["providers"]) {
            for m in list(&p["models"]) {
                lines.push(format!("{}: {}", s(&p["name"]), s(&m["id"])))
            }
        }
        println!("{}", lines.join("\n"));
        return Ok(());
    }
    if args[0] == "daemon" {
        return argonaut_engine::runtime::serve(paths, true);
    }
    // A detached agent has the chats already: only pass lines on.
    if let Some(done) = argonaut_engine::daemon::bridge() {
        return done;
    }
    argonaut_engine::runtime::serve(paths, false)
}
