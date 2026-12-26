//! Earlier configurations: the commit log and `compare`.
use super::Session;
use crate::cli::command::Mode;
use crate::config::tree::Node;
use crate::config::{commands, text};
use crate::output::Done;
use crate::system::runner::Env;

impl Session {
    /// `show system commit`
    pub(super) fn show_commits(&self, env: &Env) -> Done {
        let mut text = String::new();
        for (n, origin) in self.system(env).history()?.iter().enumerate() {
            let Some(o) = origin else {
                text.push_str(&format!("{n:<3} (made before NetCLI kept a commit log)\n"));
                continue;
            };
            // `date` knows the time zone of the router
            let seconds = format!("@{}", o.time);
            let date = env.runner.run(&["date", "-d", &seconds, "+%F %T"]);
            let date = date.stdout.trim().to_string();
            text.push_str(&format!("{n:<3} {date} by {} via {}\n", o.user, o.via));
            if !o.comment.is_empty() {
                text.push_str(&format!("    {}\n", o.comment));
            }
        }
        Ok(text)
    }

    pub(super) fn show_revision(&self, env: &Env, n: usize) -> Done {
        let tree = self.system(env).revision(n)?;
        Ok(text::to_text(self.registry.parts.tree, &tree))
    }

    /// From revision `older` to `n`.
    pub(super) fn compare_revisions(
        &self,
        env: &Env,
        n: usize,
        older: usize,
        commands: bool,
    ) -> Done {
        let (old, new) = (
            self.system(env).revision(older)?,
            self.system(env).revision(n)?,
        );
        let what = format!("from revision {older} to {n}");
        Ok(self.difference(&old, &new, commands, &what))
    }

    pub(super) fn compare_with_revision(&self, env: &Env, n: usize, commands: bool) -> Done {
        let old = self.system(env).revision(n)?;
        let what = format!("since revision {n}");
        Ok(self.difference(&old, &self.candidate, commands, &what))
    }

    pub(super) fn compare_with_saved(&self, env: &Env) -> Done {
        let old = self.system(env).saved()?;
        let what = "to the saved configuration";
        Ok(self.difference(&old, &self.candidate, false, what))
    }

    pub(super) fn compare(&self, commands: bool) -> String {
        let what = "to the running configuration";
        self.difference(&self.running, &self.candidate, commands, what)
    }

    /// At the edit level, unless it is shown as commands.
    fn difference(&self, old: &Node, new: &Node, commands: bool, what: &str) -> String {
        let schemas = self.registry.parts.tree;
        let text = match (commands, self.mode, &self.level[..]) {
            (true, ..) => commands::diff_commands(schemas, old, new),
            (_, Mode::Configuration, level @ [_, ..]) => {
                text::compare(schemas, &old.only(level), &new.only(level))
            }
            _ => text::compare(schemas, old, new),
        };
        match text.is_empty() {
            true => format!("No changes {what}.\n"),
            false => text,
        }
    }
}
