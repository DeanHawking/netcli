//! `--debug`: shows every program that NetCLI runs, on standard error.
use super::runner::{RunResult, Runner};
use std::io::Read;
use std::time::Instant;

/// UCI options whose values are not shown.
const SECRETS: [&str; 3] = ["password", "preshared_key", "private_key"];

/// Passes everything on to another runner and tells about it.
pub struct Traced<R>(pub R);

impl<R: Runner> Traced<R> {
    fn trace<T>(&self, argv: &[&str], run: impl FnOnce(&R) -> T, outcome: fn(&T) -> String) -> T {
        eprintln!("debug: {}", argv.join(" "));
        let start = Instant::now();
        let result = run(&self.0);
        let took = start.elapsed().as_millis();
        eprintln!("debug:   {}, {took} ms", outcome(&result));
        result
    }
}

impl<R: Runner> Runner for Traced<R> {
    fn run(&self, argv: &[&str]) -> RunResult {
        self.trace(argv, |r| r.run(argv), collected)
    }

    fn run_shielded(&self, argv: &[&str], stdin: &str) -> RunResult {
        let run = |r: &R| {
            // other programs read keys
            if argv.last() == Some(&"batch") {
                for line in stdin.lines() {
                    eprintln!("debug:   > {}", masked(line));
                }
            }
            r.run_shielded(argv, stdin)
        };
        self.trace(argv, run, collected)
    }

    fn run_visible(&self, argv: &[&str]) -> bool {
        self.trace(argv, |r| r.run_visible(argv), |ok| word(*ok).into())
    }

    fn watch(&self, argv: &[&str]) -> bool {
        self.trace(argv, |r| r.watch(argv), |ok| word(*ok).into())
    }

    fn stream(&self, argv: &[&str], shielded: bool, reader: &mut dyn FnMut(&mut dyn Read)) -> bool {
        let outcome = |ok: &bool| word(*ok).into();
        self.trace(argv, |r| r.stream(argv, shielded, reader), outcome)
    }

    fn page(&self, text: &str) -> bool {
        self.0.page(text)
    }

    fn ask(&self, question: &str) -> Result<String, String> {
        self.0.ask(question)
    }

    fn spawn_detached(&self, argv: &[&str]) -> bool {
        let started = |ok: &bool| if *ok { "started" } else { "not started" }.into();
        self.trace(argv, |r| r.spawn_detached(argv), started)
    }
}

fn word(success: bool) -> &'static str {
    if success {
        "ok"
    } else {
        "failed"
    }
}

/// The outcome with what the program complained about.
fn collected(r: &RunResult) -> String {
    match r.stderr.trim() {
        "" => word(r.success).into(),
        complaint => format!("{}: {complaint}", word(r.success)),
    }
}

/// A line of `uci batch` without passwords and keys.
fn masked(line: &str) -> String {
    match line.split_once('=') {
        Some((path, _)) if SECRETS.iter().any(|s| path.ends_with(&format!(".{s}"))) => {
            format!("{path}=(hidden)")
        }
        _ => line.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_hidden() {
        for option in SECRETS {
            let line = format!("set netcli_network.wg0.{option}='a=b'");
            let shown = format!("set netcli_network.wg0.{option}=(hidden)");
            assert_eq!(masked(&line), shown);
        }
        for line in [
            "set network.wan.proto='dhcp'",
            "delete network.wan.password",
        ] {
            assert_eq!(masked(line), line);
        }
    }
}
