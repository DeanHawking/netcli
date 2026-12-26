//! What to do with the arguments: console, script, or a call by the system.
use crate::apply::System;
use crate::console::run_repl;
use crate::features::REGISTRY;
use crate::session::run_batch;
use crate::system::runner::Env;
use std::io::{self, BufRead, IsTerminal};
use std::process::ExitCode;
use std::time::Duration;

/// Exit status for wrong arguments.
const USAGE: u8 = 2;

pub fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut new_env: fn() -> Env = Env::default;
    if args.first() == Some(&"--debug") {
        args.remove(0);
        new_env = Env::traced;
    }
    let env = new_env();
    let system = System {
        env: &env,
        parts: &REGISTRY.parts,
    };
    match args[..] {
        [] if io::stdin().is_terminal() => {
            run_repl(&REGISTRY, new_env);
            ExitCode::SUCCESS
        }
        [] => batch(io::stdin().lock(), &env),
        ["--script", path] => match std::fs::File::open(path) {
            Ok(file) => batch(io::BufReader::new(file), &env),
            Err(e) => {
                eprintln!("netcli: cannot open script file {path}: {e}");
                ExitCode::from(USAGE)
            }
        },
        ["--version"] => {
            println!("netcli {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        // called by the init script
        ["--boot"] => match system.boot() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("netcli: {e}");
                ExitCode::FAILURE
            }
        },
        // started by commit-confirm
        ["--rollback-timer", token, seconds] => match seconds.parse() {
            Ok(seconds) => {
                system.run_timer(token, seconds, Duration::from_secs(1));
                ExitCode::SUCCESS
            }
            Err(_) => usage(),
        },
        _ => usage(),
    }
}

fn batch(input: impl BufRead, env: &Env) -> ExitCode {
    match run_batch(&REGISTRY, input, env, &mut io::stdout()) {
        true => ExitCode::SUCCESS,
        false => ExitCode::FAILURE,
    }
}

fn usage() -> ExitCode {
    eprintln!("Usage: netcli [--debug] [--script FILE]");
    ExitCode::from(USAGE)
}
