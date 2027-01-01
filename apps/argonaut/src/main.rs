//! `argonaut [WORDS…]`: opens the window, with the words in a new chat. `argonaut --quick`: the small one over
//! everything, for a key of the desktop.
use std::process::ExitCode;

const HELP: &str = "argonaut [WORDS...]   opens the window, the words stand in a new chat
argonaut --quick      the small window over everything comes, or goes. Give it a key in your desktop
argonaut --version
argonaut --help";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => println!("argonaut {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!("{HELP}"),
        Some(a) if a.starts_with("--") && a != "--quick" => {
            eprintln!("{a} is not known here\n\n{HELP}");
            return ExitCode::from(2);
        }
        first => {
            let quick = first == Some("--quick");
            let words = if quick { String::new() } else { args.join(" ") };
            if let Err(e) = argonaut::run::run(words, quick) {
                eprintln!("argonaut: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
