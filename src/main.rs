//! `saf3d`: open Saf3D at the gallery. `--new` starts a new scene, `--kept ID`
//! opens a kept scene (used when opening another scene in its own drop).
//! `--demo SCRIPT` (debug builds, or built with `--features demo`) runs
//! steps at start for checks, then closes; see `app::Step`.

use std::time::Duration;

use saf3d::{
    app::{Start, run},
    io::{Store, assets},
};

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
    // Pictures and SVGs live beside the scenes. Old ones no kept scene or
    // user preset names are cleared out in the background.
    let root = Store::default_root();
    assets::init(root.join("assets"));
    std::thread::spawn(move || {
        let n = assets::sweep(&root, Duration::from_secs(7 * 24 * 60 * 60));
        if n > 0 {
            eprintln!("saf3d: removed {n} unused pictures and logos");
        }
    });
    if let Err(e) = run(start, demo) {
        eprintln!("saf3d: {e:#}");
        std::process::exit(1);
    }
}

fn fail(why: &str) -> ! {
    eprintln!("saf3d: {why}\n{USAGE}");
    std::process::exit(2);
}
