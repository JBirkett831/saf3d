//! `saf3d`: open Saf3D at the gallery. `--new` starts a new scene, `--kept ID`
//! opens a kept scene (used when opening another scene in its own drop).

use saf3d::app::{Start, run};

const USAGE: &str = "usage: saf3d [--new | --kept ID]";

fn main() {
    let mut start = Start::Gallery;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return;
            }
            Some("--version") => {
                println!("saf3d {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            Some("--new") => start = Start::New,
            Some("--kept") => match args.next().and_then(|a| a.into_string().ok()) {
                Some(id) => start = Start::Kept(id),
                None => fail("--kept needs an id"),
            },
            // Debug builds only: run steps at start (for checks); Task 14.
            Some("--demo") if cfg!(debug_assertions) => {
                let _ = args.next();
            }
            Some(s) => fail(&format!("unknown option {s}")),
            None => fail("unknown option"),
        }
    }
    if let Err(e) = run(start) {
        eprintln!("saf3d: {e:#}");
        std::process::exit(1);
    }
}

fn fail(why: &str) -> ! {
    eprintln!("saf3d: {why}\n{USAGE}");
    std::process::exit(2);
}
