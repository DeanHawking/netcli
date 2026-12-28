//! One CLI session: takes a line, runs it, and shows the result. It does not
//! know the terminal, so scripts and tests use it, too.
//!
//! - `run.rs`: which method belongs to which command
//! - `configuration.rs`: the candidate configuration, `commit`, `save`
//! - `failed.rs`: lines that `commit` must not pass over
//! - `history.rs`: the commit log and `compare`
//! - `system.rs`: restarts of a service
//!
//! Every session has its own candidate, which is gone when the session ends.
mod configuration;
mod failed;
mod history;
mod run;
mod system;

use crate::apply::System;
use crate::cli::command::{Action, Mode, SessionAction, Token};
use crate::cli::completion::{next_entries, Entry, Place};
use crate::cli::parser::{match_line, Match};
use crate::cli::pipe::{self, Conversion, Pipe};
use crate::cli::tokenize::{help_request, in_quotes, tokenize};
use crate::config::tree::Node;
use crate::config::{commands, json, text};
use crate::output::{Done, Output};
use crate::registry::Registry;
use crate::system::runner::Env;
use failed::FailedLines;
use std::io::{BufRead, Write};

#[derive(Debug, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Quit,
}

/// What came of a line.
#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    pub flow: Flow,
    /// Whether the line was understood and its command succeeded.
    pub ok: bool,
}

pub struct Session {
    registry: &'static Registry,
    /// `user@host`
    who: String,
    pub mode: Mode,
    /// The configuration in effect when the candidate was started.
    running: Node,
    /// The configuration being edited.
    candidate: Node,
    /// The path set by `edit`.
    level: Vec<String>,
    /// Somebody is at the terminal: long output stops after every page, and
    /// `ping` runs until Ctrl-C.
    interactive: bool,
    /// The user has left the CLI.
    ended: bool,
    failed: FailedLines,
}

/// The host name that the kernel has now.
fn host() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default()
}

/// `user@host` for the prompt.
fn who() -> String {
    let user = std::env::var("USER").unwrap_or_else(|_| "root".into());
    let host = host();
    let host = host.trim();
    format!("{user}@{}", if host.is_empty() { "netcli" } else { host })
}

impl Session {
    pub fn new(registry: &'static Registry) -> Session {
        Session {
            registry,
            who: who(),
            mode: Mode::Operational,
            running: Node::default(),
            candidate: Node::default(),
            level: Vec::new(),
            interactive: false,
            ended: false,
            failed: FailedLines::default(),
        }
    }

    /// A session with somebody at the terminal.
    pub fn interactive(registry: &'static Registry) -> Session {
        Session {
            interactive: true,
            ..Session::new(registry)
        }
    }

    pub fn prompt(&self) -> String {
        match self.mode {
            Mode::Operational => format!("{}:~$ ", self.who),
            Mode::Configuration => format!("{}# ", self.who),
        }
    }

    /// The `[edit ...]` line shown above the configuration prompt.
    pub fn banner(&self) -> Option<String> {
        (self.mode == Mode::Configuration).then(|| text::edit_banner(&self.level.join(" ")))
    }

    /// What could come after `words`, for Tab and `?`.
    fn next_entries(&self, env: &Env, words: &[&str]) -> Vec<Entry> {
        let place = Place {
            mode: self.mode,
            candidate: &self.candidate,
            level: &self.level,
            env,
        };
        next_entries(&self.registry.commands, &place, words)
    }

    /// The word being typed at the end of `before`, and what it could become.
    pub fn entries_at(&self, env: &Env, before: &str) -> (String, Vec<Entry>) {
        let parts = pipe::split(before);
        let tokens = tokenize(parts[parts.len() - 1]);
        let mut words: Vec<&str> = tokens.iter().map(String::as_str).collect();
        let partial = if before.is_empty() || before.ends_with(char::is_whitespace) {
            ""
        } else {
            words.pop().unwrap_or("")
        };
        let mut entries = match parts.len() {
            1 => self.next_entries(env, &words),
            _ => pipe::next_entries(self.mode, &words),
        };
        entries.retain(|e| !e.insertable || e.label.starts_with(partial));
        (partial.to_string(), entries)
    }

    /// `?` help for the text before it: the word being typed filters the list.
    pub fn help(&self, env: &Env, before: &str) -> String {
        let (_, entries) = self.entries_at(env, before);
        if entries.is_empty() {
            return "% No completions available\n".to_string();
        }
        entries
            .iter()
            .map(|e| format!("  {:<20} {}\n", e.label, e.help))
            .collect()
    }

    /// Runs a line and writes the result to `out`. If that fails, for example
    /// into a closed pipe, the session goes on.
    pub fn process_line(&mut self, env: &Env, out: &mut dyn Write, line: &str) -> Step {
        let line = line.trim();
        self.failed.next_line(self.interactive);
        let configuring = self.mode == Mode::Configuration;
        let result = self.answer(env, out, line);
        if configuring && !result.ok && self.is_lost_change(line, &result.text) {
            self.failed.add(line);
        }
        let _ = write!(out, "{}", result.text);
        if !result.text.is_empty() && !result.text.ends_with('\n') {
            let _ = writeln!(out);
        }
        let flow = if self.ended {
            Flow::Quit
        } else {
            Flow::Continue
        };
        Step {
            flow,
            ok: result.ok,
        }
    }

    /// Whether the candidate now lacks something, because this line failed.
    fn is_lost_change(&self, line: &str, answer: &str) -> bool {
        use SessionAction::*;
        let words = tokenize(line);
        let Ok(found) = self.find(&words) else {
            // `configure` once more, or `show version` without `run`
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            return match_line(&self.registry.commands, Mode::Operational, &words).is_err();
        };
        match found.command.action {
            // it is as wanted anyway
            Action::Session(Set) => !answer.ends_with("is already set"),
            Action::Session(Delete) => !answer.starts_with("Not set"),
            Action::Session(Copy | Rename | Comment | Edit | Load | Import | Merge | Rollback) => {
                true
            }
            _ => false,
        }
    }

    fn answer(&mut self, env: &Env, out: &mut dyn Write, line: &str) -> Output {
        if line.is_empty() {
            return Output::success("");
        }
        if let Some(before) = help_request(line) {
            return Output::success(self.help(env, before));
        }
        // `it's` would otherwise silently become `its`
        if in_quotes(line) {
            return Output::failure(
                "% Missing closing quote; to enter a quote, put it inside the other kind",
            );
        }
        self.run_line(env, out, line)
    }

    /// Runs a command and its filters. Only a program that the user watches
    /// writes to `out`; everything else is returned.
    fn run_line(&mut self, env: &Env, out: &mut dyn Write, line: &str) -> Output {
        let mut parts = pipe::split(line).into_iter().map(tokenize);
        let command = parts.next().unwrap_or_default();
        let mut pipe = match Pipe::new(&parts.collect::<Vec<_>>()) {
            Ok(pipe) => pipe,
            Err(e) => return Output::failure(e),
        };
        let found = match self.find(&command) {
            Ok(found) => found,
            Err(e) => return Output::failure(e),
        };
        if self.mode == Mode::Configuration {
            self.sync(env);
        }
        if let Some(to) = pipe.conversion {
            let converted = self.convert(&found, to);
            return self.present(env, &found, &mut pipe, converted.into());
        }
        if let (true, Action::Watch(program)) = (pipe.is_active(), found.command.action) {
            if let Ok(argv) = program(&found, self.interactive) {
                return watch_filtered(env, out, &argv, &mut pipe);
            }
        }
        let result = self.run(env, &found);
        self.present(env, &found, &mut pipe, result)
    }

    /// Filters what a command answered, and shows it in pages if it is long.
    fn present(&self, env: &Env, command: &Match, pipe: &mut Pipe, mut result: Output) -> Output {
        if result.ok && pipe.is_active() {
            result.text = pipe.text(&result.text);
        }
        let first = command.command.tokens[0];
        let shows = matches!(first, Token::Literal("show" | "compare"));
        if self.interactive && pipe.paged.unwrap_or(shows) && env.runner.page(&result.text) {
            result.text.clear();
        }
        result
    }

    /// The command that the words mean; for `run`, the one it runs.
    fn find(&self, words: &[String]) -> Result<Match, String> {
        let find = |mode, words: &[String]| {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            match_line(&self.registry.commands, mode, &words).map_err(|e| e.to_string())
        };
        let found = find(self.mode, words)?;
        if !found.command.action.is(SessionAction::Run) {
            return Ok(found);
        }
        let inner = find(Mode::Operational, &found.rest)?;
        if inner.command.action.is_about_the_session() {
            return Err("This command cannot be run from configuration mode".into());
        }
        Ok(inner)
    }

    /// `show | commands` and `show | json`.
    fn convert(&self, command: &Match, to: Conversion) -> Done {
        if !command.command.action.is(SessionAction::Show) {
            return Err("% This filter only works behind 'show' in configuration mode".into());
        }
        if self.candidate != self.running {
            return Err("You have uncommitted changes, please commit them \
                 before using this filter"
                .into());
        }
        let words: Vec<&str> = command.rest.iter().map(String::as_str).collect();
        let part = self.candidate.only(&self.walk(&words)?.path);
        let schemas = self.registry.parts.tree;
        Ok(match to {
            Conversion::Commands => commands::to_commands(schemas, &part),
            Conversion::Json => json::to_json(schemas, &part),
        })
    }

    fn system<'a>(&self, env: &'a Env) -> System<'a> {
        System {
            env,
            parts: &self.registry.parts,
        }
    }

    /// Follows commits of other sessions and automatic rollbacks, as long as
    /// there are no changes here that `commit` would have to check.
    pub fn sync(&mut self, env: &Env) {
        if self.candidate == self.running {
            if let Ok(tree) = self.system(env).running() {
                self.running = tree.clone();
                self.candidate = tree;
            }
        }
    }

    /// The running configuration, or an empty one if it cannot be read: these
    /// commands should also help then.
    fn known(&self, env: &Env) -> Node {
        self.system(env).running().unwrap_or_default()
    }
}

/// Passes on the output of a program line by line, while it works.
fn watch_filtered(env: &Env, out: &mut dyn Write, argv: &[String], pipe: &mut Pipe) -> Output {
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let ok = env.runner.watch_lines(&argv, &mut |line| {
        if let Some(line) = pipe.line(line) {
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    });
    let text = pipe.end().unwrap_or_default();
    Output { text, ok }
}

/// Runs the commands of a script and writes them with their results, like a
/// transcript. Returns whether all of them succeeded.
pub fn run_batch<R: BufRead>(
    registry: &'static Registry,
    reader: R,
    env: &Env,
    out: &mut dyn Write,
) -> bool {
    let mut session = Session::new(registry);
    let mut all_ok = true;
    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                let _ = writeln!(out, "% Cannot read the input: {e}");
                return false;
            }
        };
        let _ = writeln!(out, "{}{line}", session.prompt());
        let _ = out.flush();
        let step = session.process_line(env, out, &line);
        all_ok &= step.ok;
        if step.flow == Flow::Quit {
            break;
        }
    }
    all_ok
}

#[cfg(test)]
mod tests;
