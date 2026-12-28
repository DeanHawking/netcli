//! What to do with the arguments: console, script, or a call by the system.
use crate::apply::System;
use crate::console::run_repl;
use crate::features::REGISTRY;
use crate::login;
use crate::session::run_batch;
use crate::system::runner::Env;
use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::time::Duration;

const HELP: &str = "\
Usage: netcli [--debug] [--script FILE]
       netcli --autostart | --no-autostart | --version | --help

Without arguments it opens the console, or runs the commands on standard input.

  --script FILE    run the commands in a file
  --debug          show every program that runs
  --autostart      open NetCLI when root logs in
  --no-autostart   open the shell when root logs in
  --version        show the version
  --help           show this
";

/// Exit status for wrong arguments.
const USAGE: u8 = 2;

pub fn run() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // As the login shell of a user: `ssh router command` and `scp` expect an
    // ordinary one. What they pass on need not be text.
    if args.first().is_some_and(|a| a == "-c") {
        let e = Command::new("/bin/sh").args(&args).exec();
        eprintln!("netcli: /bin/sh: {e}");
        return ExitCode::FAILURE;
    }
    let args: Option<Vec<&str>> = args.iter().map(|a| a.to_str()).collect();
    let Some(mut args) = args else {
        return usage();
    };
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
        ["--version"] => answer(concat!("netcli ", env!("CARGO_PKG_VERSION"), "\n")),
        ["--help" | "-h"] => answer(HELP),
        ["--autostart"] => told(
            login::enable(&env.paths),
            "The next login opens NetCLI. To undo this: netcli --no-autostart\n",
        ),
        ["--no-autostart"] => told(
            login::disable(&env.paths),
            "The next login opens the shell\n",
        ),
        // called by the init script
        ["--boot"] => told(system.boot(), ""),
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

/// The exit status, after telling the error or what was done.
fn told(done: Result<(), String>, what: &str) -> ExitCode {
    match done {
        Ok(()) => answer(what),
        Err(e) => {
            eprintln!("netcli: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Unlike `print!` it survives that nobody reads.
fn answer(text: &str) -> ExitCode {
    match io::stdout().write_all(text.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn usage() -> ExitCode {
    eprint!("{HELP}");
    ExitCode::from(USAGE)
}
