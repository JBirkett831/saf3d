//! `saf3d`: open Saf3D at the gallery. `--new` starts a new scene, `--kept ID`
//! opens a kept scene (used when opening another scene in its own drop).
//! `--demo SCRIPT` (debug builds, or built with `--features demo`) runs
//! steps at start for checks, then closes; see `app::Step`.

use saf3d::app::{Start, run};

const USAGE: &str = "usage: saf3d [--new | --kept ID]";

fn main() {
    let mut start = Start::Gallery;
    let mut demo = None;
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
            Some("--demo") if cfg!(any(debug_assertions, feature = "demo")) => {
                match args.next().and_then(|a| a.into_string().ok()) {
                    Some(script) => demo = Some(script),
                    None => fail("--demo needs a script"),
                }
            }
            Some(s) => fail(&format!("unknown option {s}")),
            None => fail("unknown option"),
        }
    }
    if let Err(e) = run(start, demo) {
        eprintln!("saf3d: {e:#}");
        std::process::exit(1);
    }
}

fn fail(why: &str) -> ! {
    eprintln!("saf3d: {why}\n{USAGE}");
    std::process::exit(2);
}
