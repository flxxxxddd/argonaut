//! `argonaut [WORDS…]`: opens the window, with the words in a new chat.
use std::process::ExitCode;

const HELP: &str = "argonaut [WORDS...]   opens the window, the words stand in a new chat
argonaut --version
argonaut --help";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => println!("argonaut {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!("{HELP}"),
        Some(a) if a.starts_with("--") => {
            eprintln!("{a} is not known here\n\n{HELP}");
            return ExitCode::from(2);
        }
        _ => {
            if let Err(e) = argonaut::run::run(args.join(" ")) {
                eprintln!("argonaut: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
