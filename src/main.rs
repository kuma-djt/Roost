//! `roost --registry <file> [--settings <file>] [--maps <folder>] [--port <n>] <recording>...`
//!
//! Plays recordings made by `pidgin-adapt` at the speed they were heard, and serves the view to a
//! browser on this machine. Exit codes: 2 on usage or I/O errors.

use std::fs;
use std::process::ExitCode;

use pidgin_core::Registry;
use roost::read;
use roost::serve::{Roost, listen};

const USAGE: &str = "usage: roost --registry <file> [--settings <file>] [--maps <folder>] [--port <n>] <recording>...";

fn run() -> Result<(), String> {
    let (mut registry, mut settings, mut maps) = (None, "roost.json".to_string(), "maps".to_string());
    let (mut port, mut recordings) = (7878, Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--registry" => registry = Some(value()?),
            "--settings" => settings = value()?,
            "--maps" => maps = value()?,
            "--port" => port = value()?.parse().map_err(|_| format!("--port needs a number\n{USAGE}"))?,
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}\n{USAGE}")),
            _ => recordings.push(arg),
        }
    }
    let registry = registry.ok_or(USAGE)?;
    if recordings.is_empty() {
        return Err(USAGE.into());
    }
    let open = |path: &str| fs::read(path).map_err(|e| format!("cannot read {path}: {e}"));
    let marks = Registry::from_json(&open(&registry)?)
        .map_err(|r| format!("{registry} is not a marking registry: {} {}", r[0].path, r[0].detail))?;
    let mut events = Vec::new();
    for path in &recordings {
        events.extend(read::recording(&String::from_utf8_lossy(&open(path)?), &marks));
    }
    let roost = Roost::new(events, settings.clone().into())
        .map_err(|e| format!("cannot read {settings}: {e}"))?
        .maps_in(maps.into());
    let listener = listen(port).map_err(|e| format!("cannot use port {port}: {e}. Try --port with another number."))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    println!("Open http://127.0.0.1:{port} in a browser on this machine. Ctrl-C stops Roost.");
    roost.serve(&listener).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("roost: {why}");
            ExitCode::from(2)
        }
    }
}
