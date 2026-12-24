//! Drives the clipboard engine from standard input, for testing without a UI.
//!
//! Usage: engine_console <database file>

use std::{error::Error, io::BufRead, path::Path, sync::mpsc};

use pakarppu::{
    clipboard::{Rules, SizeLimits, x11::X11Backend},
    engine::Engine,
    history::{Filter, Repository, Retention},
};

fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(std::io::stderr)
        .init();
    let path = std::env::args().nth(1).ok_or("missing database path")?;
    let (capture, captures) = mpsc::channel();
    let engine = Engine::start(
        Repository::open(Path::new(&path))?,
        Box::new(X11Backend::spawn(
            capture,
            SizeLimits::default(),
            Rules::default(),
        )?),
        captures,
        Retention::default(),
        |_| {},
    )?;
    let mut rules = Rules::default();
    println!("ready");
    for line in std::io::stdin().lock().lines() {
        match run(&engine, &mut rules, &line?) {
            Ok(()) => println!("ok"),
            Err(error) => println!("error: {error}"),
        }
    }
    Ok(())
}

fn run(engine: &Engine, rules: &mut Rules, line: &str) -> Result<(), Box<dyn Error>> {
    let (command, argument) = line.split_once(' ').unwrap_or((line, ""));
    match command {
        "list" => {
            for entry in engine.list(argument, Filter::All, 50)? {
                let pin = if entry.pinned { "pinned" } else { "-" };
                let start: String = entry.preview.chars().take(40).collect();
                println!("{}|{:?}|{pin}|{start:?}", entry.id, entry.kind);
            }
        }
        "restore" => engine.restore(argument.parse()?, false)?,
        "pin" => engine.set_pinned(&[argument.parse()?], true)?,
        "unpin" => engine.set_pinned(&[argument.parse()?], false)?,
        "delete" => engine.delete(argument.parse()?)?,
        "clear" => println!("removed {}", engine.clear(true)?),
        "pause" | "resume" | "exclude" => {
            match command {
                "exclude" => rules.excluded = argument.split(',').map(str::to_owned).collect(),
                _ => rules.paused = command == "pause",
            }
            engine.set_rules(rules.clone())?;
        }
        _ => return Err("unknown command".into()),
    }
    Ok(())
}
