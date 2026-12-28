//! Runs a command: each action has one line here.
use super::Session;
use crate::cli::command::{Action, Call, SessionAction};
use crate::cli::parser::Match;
use crate::output::Output;
use crate::system::runner::Env;

const DEFAULT_CONFIRM_MINUTES: u32 = 10;

impl Session {
    pub(super) fn run(&mut self, env: &Env, m: &Match) -> Output {
        use SessionAction::*;
        let action = match m.command.action {
            Action::Session(action) => action,
            Action::Run(handler) => {
                let call = Call {
                    env,
                    command: m,
                    running: &|| self.known(env),
                    unsaved: &|| self.unsaved(env),
                };
                return handler(&call).into();
            }
            Action::Watch(program) => {
                return match program(m, self.interactive) {
                    Ok(argv) => watch(env, &argv),
                    Err(e) => Output::failure(e),
                };
            }
        };
        let words: Vec<&str> = m.rest.iter().map(String::as_str).collect();
        let file = m.param("file");
        let comment = m.param("comment").unwrap_or_default();
        let revision = m.number("n").unwrap_or(0);
        let older = m.number("m");
        let done = match action {
            // these succeed although there is something to tell
            Configure => return self.configure(env),
            Commit => return self.commit(env, None, comment),
            CommitConfirm => {
                let minutes = m.param("minutes").and_then(|n| n.parse().ok());
                let minutes = minutes.unwrap_or(DEFAULT_CONFIRM_MINUTES);
                return self.commit(env, Some(minutes), comment);
            }

            Quit => {
                self.ended = true;
                Ok(String::new())
            }
            // `find` has put the inner command in its place
            Run => Err("% Command is not available".into()),
            Exit => self.exit(env),
            ExitDiscard => Ok(self.leave(env)),

            Set => self.set(&words),
            Delete => self.delete(&words),
            Copy => self.copy(&words, "copy"),
            Rename => self.copy(&words, "rename"),
            Comment => self.comment(&words),
            Show => self.show(&words),
            Discard => self.discard(env),
            Load => self.load(file, env),
            Import => self.import(env),
            Merge => self.merge(file, env),
            Rollback => self.rollback(env, revision),
            Edit => self.edit(&words),
            Up => self.up(),
            Top => self.top(),

            Confirm => self.confirm_commit(env),
            Save => self.save(file, env),
            ShowConfiguration { commands } => self.show_running(env, commands),

            Compare { commands } => match (m.number("n"), older) {
                (None, _) => Ok(self.compare(commands)),
                (Some(n), None) => self.compare_with_revision(env, n, commands),
                (Some(n), Some(older)) => self.compare_revisions(env, n, older, commands),
            },
            CompareSaved => self.compare_with_saved(env),
            ShowCommits => self.show_commits(env),
            ShowCommitDiff => self.compare_revisions(env, revision, revision + 1, false),
            ShowCommitFile => self.show_revision(env, revision),
            ShowCommitCompare { commands } => {
                self.compare_revisions(env, revision, older.unwrap_or(0), commands)
            }

            Restart(node, script) => self.restart(env, node, script),
        };
        done.into()
    }
}

/// Runs a program that writes to the terminal itself.
fn watch(env: &Env, argv: &[String]) -> Output {
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    Output {
        text: String::new(),
        ok: env.runner.watch(&argv),
    }
}
