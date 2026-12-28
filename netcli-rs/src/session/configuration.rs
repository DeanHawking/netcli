//! Commands of the configuration mode: the candidate, and what becomes of it.
use super::Session;
use crate::cli::command::Mode;
use crate::cli::completion::is_commentable;
use crate::config::schema::{walk, Kind, Next, Walk};
use crate::config::tree::Node;
use crate::config::{commands, file, text};
use crate::output::{Done, Output};
use crate::system::runner::Env;
use std::path::PathBuf;

const EMPTY: &str = "The configuration is empty: OpenWrt works as it was set up.\n\
                     'import configuration' makes a configuration of its settings.";

impl Session {
    /// Enters configuration mode with a fresh candidate.
    pub(super) fn configure(&mut self, env: &Env) -> Output {
        let loaded = self.system(env).running();
        self.mode = Mode::Configuration;
        self.level.clear();
        let (tree, text) = match loaded {
            Ok(tree) => (tree, String::new()),
            Err(e) => (
                Node::default(),
                format!(
                    "Warning: the configuration could not be read: {e}\n\
                     Repair or remove the file; until then 'commit' and 'save' are refused."
                ),
            ),
        };
        let ok = text.is_empty();
        let text = match ok && self.interactive && tree.is_empty() {
            true => EMPTY.into(),
            false => text,
        };
        self.running = tree.clone();
        self.candidate = tree;
        self.failed.clear();
        Output { ok, text }
    }

    pub(super) fn discard(&mut self, env: &Env) -> Done {
        self.failed.clear();
        let changed = self.candidate != self.running;
        self.candidate = self.running.clone();
        self.sync(env);
        Ok(if changed {
            "The changes are dropped\n"
        } else {
            "There were no changes\n"
        }
        .into())
    }

    /// Goes to the top level or, from there, leaves configuration mode.
    pub(super) fn exit(&mut self, env: &Env) -> Done {
        if !self.level.is_empty() {
            self.level.clear();
        } else if self.candidate != self.running {
            return Err("There are changes that are not committed.\n\
                 Use 'commit' to apply them or 'exit discard' to drop them."
                .into());
        } else {
            return Ok(self.leave(env));
        }
        Ok(String::new())
    }

    /// Drops the candidate and leaves configuration mode.
    pub(super) fn leave(&mut self, env: &Env) -> String {
        self.mode = Mode::Operational;
        self.level.clear();
        self.candidate = self.running.clone();
        if self.system(env).is_saved() {
            String::new()
        } else {
            "Warning: not saved yet; without 'save' a reboot brings back the old configuration.\n"
                .into()
        }
    }

    /// Resolves words typed at the current edit level.
    pub(super) fn walk(&self, words: &[&str]) -> Result<Walk, String> {
        let level = self.level.iter().map(String::as_str);
        let all: Vec<&str> = level.chain(words.iter().copied()).collect();
        walk(self.registry.parts.tree, &all, true).map_err(|e| e.to_string())
    }

    pub(super) fn set(&mut self, words: &[&str]) -> Done {
        let w = self
            .walk(words)
            .map_err(|e| format!("{e}\nNothing was set"))?;
        let path = w.path.join(" ");
        if !w.settable {
            return Err(match w.next {
                Next::Value(s, _) => format!("'{}' requires a value\nNothing was set", s.name),
                _ => format!("[{path}] needs something after it\nNothing was set"),
            });
        }
        if !self.candidate.set(&w) {
            return Err(format!("[{path}] is already set"));
        }
        Ok(String::new())
    }

    pub(super) fn delete(&mut self, words: &[&str]) -> Done {
        let w = self
            .walk(words)
            .map_err(|e| format!("{e}\nNothing was deleted"))?;
        if !self.candidate.delete(self.registry.parts.tree, &w.path) {
            return Err("Not set, so there is nothing to delete".into());
        }
        Ok(String::new())
    }

    /// The candidate below a path, with its changes marked.
    pub(super) fn show(&self, words: &[&str]) -> Done {
        let w = self.walk(words)?;
        let empty = Node::default();
        let (old, new) = (self.running.at(&w.path), self.candidate.at(&w.path));
        let nothing = "Nothing is set here\n";
        let (mut old, mut new) = (old.unwrap_or(&empty), new.unwrap_or(&empty));
        let mut one = None;
        let schemas = match w.next {
            Next::Children(children) => children,
            // a leaf or all instances of a tag: show them from their parent
            Next::Value(schema, _) => {
                let parent = &w.path[..w.path.len() - 1];
                old = self.running.at(parent).unwrap_or(&empty);
                new = self.candidate.at(parent).unwrap_or(&empty);
                one.insert(std::slice::from_ref(schema))
            }
            Next::End => return Err(format!("[{}] has nothing below it", w.path.join(" "))),
        };
        let text = text::show(schemas, old, new);
        Ok(if text.is_empty() {
            nothing.into()
        } else {
            text
        })
    }

    /// `copy` or `rename`: `rule 10 to rule 20`, below the edit level.
    pub(super) fn copy(&mut self, words: &[&str], verb: &str) -> Done {
        let &[tag, from, to, new_tag, new] = words else {
            return Err(format!(
                "'{verb}' needs two names, for example: {verb} rule 10 to rule 20"
            ));
        };
        if !to.starts_with('t') || !"to".starts_with(to) {
            return Err(format!("'to' must stand between the names, not '{to}'"));
        }
        let (parent, new_parent) = (self.walk(&[tag])?, self.walk(&[new_tag])?);
        let name = |w: &Walk| w.path.last().cloned().unwrap_or_default();
        let (tag, new_tag) = (name(&parent), name(&new_parent));
        if tag != new_tag {
            return Err(format!(
                "'{tag}' and '{new_tag}' are different things: {verb} needs the same word twice"
            ));
        }
        if !matches!(parent.next, Next::Value(s, _) if matches!(s.kind, Kind::Tag(..))) {
            return Err(format!("'{tag}' has no entries to {verb}"));
        }
        let (old, new) = (self.walk(&[&tag, from])?, self.walk(&[&tag, new])?);
        if self.candidate.at(&old.path).is_none() {
            let from = name(&old);
            return Err(format!("There is no '{tag} {from}'"));
        }
        if self.candidate.at(&new.path).is_some() {
            let new = name(&new);
            return Err(format!("There is a '{tag} {new}' already"));
        }
        let (from, to) = (name(&old), name(&new));
        self.candidate
            .copy(&parent.path, &from, &to, verb == "copy");
        Ok(String::new())
    }

    /// `comment <path> "text"`; an empty text removes the comment.
    pub(super) fn comment(&mut self, words: &[&str]) -> Done {
        let Some((text, path)) = words.split_last() else {
            return Err("% Incomplete command".into());
        };
        let w = self.walk(path)?;
        if self.candidate.at(&w.path).is_none() {
            return Err("Only something that is set can have a comment".into());
        }
        if w.leaf.is_some() {
            return Err("A single value has no comment; put it on the part around it".into());
        }
        if !is_commentable(&w) {
            return Err("There can be no comment at this place".into());
        }
        if text.contains('*') {
            return Err("A comment cannot contain '*'".into());
        }
        if text.contains(char::is_control) {
            return Err("A comment is one line of text".into());
        }
        self.candidate.set_comment(&w.path, text.trim());
        Ok(String::new())
    }

    pub(super) fn edit(&mut self, words: &[&str]) -> Done {
        let w = self.walk(words)?;
        if !matches!(w.next, Next::Children(_)) {
            return Err(format!(
                "'edit' needs a part that contains settings, not [{}]",
                w.path.join(" ")
            ));
        }
        self.level = w.path;
        Ok(String::new())
    }

    pub(super) fn up(&mut self) -> Done {
        if self.level.pop().is_none() {
            return Err("This is the top".into());
        }
        // `ethernet eth0` is one level made of two words
        while !matches!(self.walk(&[]), Ok(w) if matches!(w.next, Next::Children(_))) {
            self.level.pop();
        }
        Ok(String::new())
    }

    pub(super) fn top(&mut self) -> Done {
        self.level.clear();
        Ok(String::new())
    }

    /// Replaces the candidate by a file, by default the saved configuration.
    pub(super) fn load(&mut self, name: Option<&str>, env: &Env) -> Done {
        self.nothing_uncommitted("load")?;
        let path = name.map_or(env.paths.boot_file(), PathBuf::from);
        self.candidate = file::load(self.registry.parts.tree, &path)?;
        self.failed.clear();
        self.level.clear();
        Ok(format!(
            "Loaded '{}' into the candidate configuration; use 'compare' to review it\n",
            path.display()
        ))
    }

    /// Adds a file to the candidate.
    pub(super) fn merge(&mut self, name: Option<&str>, env: &Env) -> Done {
        self.nothing_uncommitted("merge")?;
        let path = name.map_or(env.paths.boot_file(), PathBuf::from);
        let schemas = self.registry.parts.tree;
        self.candidate.merge(schemas, &file::load(schemas, &path)?);
        self.level.clear();
        Ok(match self.candidate == self.running {
            true => "Nothing to commit: there are no changes\n",
            false => "The file is added to the candidate; 'compare' shows what changes, 'commit' applies it\n",
        }
        .into())
    }

    /// Takes over what OpenWrt is set to, before the first commit.
    pub(super) fn import(&mut self, env: &Env) -> Done {
        self.nothing_uncommitted("import")?;
        let system = self.system(env);
        if !system.running()?.is_empty() {
            return Err("There is a configuration already; 'import' is only for the start".into());
        }
        let found = system.import()?;
        if found.tree.is_empty() {
            return Err("There is nothing to import".into());
        }
        self.candidate = found.tree;
        self.failed.clear();
        self.level.clear();
        let mut text = String::from(
            "The settings of OpenWrt are in the candidate configuration; \
             nothing has changed on the router yet.\n",
        );
        for (title, notes) in [
            ("Not imported, ends with 'commit':", &found.notes.lost),
            (
                "Not imported, stays as it is in OpenWrt:",
                &found.notes.kept,
            ),
        ] {
            if !notes.is_empty() {
                text.push_str(&format!("\n{title}\n  {}\n", notes.join("\n  ")));
            }
        }
        text.push_str(match &found.refused {
            Some(_) => "\n'commit' would refuse this until you correct it:\n  ",
            None => {
                "\nReview it with 'show'. Then 'commit-confirm' and 'confirm' put it into effect, "
            }
        });
        text.push_str(found.refused.as_deref().unwrap_or("'discard' drops it."));
        text.push('\n');
        Ok(text)
    }

    fn nothing_uncommitted(&self, verb: &str) -> Result<(), String> {
        if self.candidate == self.running {
            return Ok(());
        }
        Err(format!(
            "'{verb}' needs a candidate without changes.\n\
             Use 'commit' or 'discard' first."
        ))
    }

    /// Loads the configuration from before the last `n` commits.
    pub(super) fn rollback(&mut self, env: &Env, n: usize) -> Done {
        self.candidate = self.system(env).revision(n)?;
        self.failed.clear();
        self.level.clear();
        Ok(format!(
            "Loaded the configuration from {n} commit(s) back; \
             review it with 'compare', apply it with 'commit'\n"
        ))
    }

    /// Applies the candidate; `minutes` until it is undone unless confirmed.
    pub(super) fn commit(&mut self, env: &Env, minutes: Option<u32>, comment: &str) -> Output {
        if let Some(objection) = self.failed.objection(self.interactive) {
            return Output::failure(format!("{objection}\nNothing was committed"));
        }
        if self.candidate == self.running {
            return Output::success("Nothing to commit: there are no changes");
        }
        let host = super::host();
        match self
            .system(env)
            .commit(&self.running, &self.candidate, minutes, comment)
        {
            Ok(mut out) => {
                // like the shell, which reads it once
                if self.interactive && super::host() != host {
                    out.text.push_str(
                        "Warning: the prompt shows the new host name after the next login\n",
                    );
                }
                // not the candidate: a password has become a hash
                let running = self.system(env).running();
                self.running = running.unwrap_or_else(|_| self.candidate.clone());
                self.candidate = self.running.clone();
                out
            }
            Err(e) => Output::failure(format!("{e}\nNothing was committed")),
        }
    }

    /// Writes the running configuration, by default for the next boot.
    pub(super) fn save(&self, name: Option<&str>, env: &Env) -> Done {
        let path = name.map_or(env.paths.boot_file(), PathBuf::from);
        self.system(env).save(&path)?;
        let mut text = String::new();
        if self.candidate != self.running {
            text.push_str("Warning: changes that are not committed are not in it.\n");
        }
        text.push_str(&format!(
            "Saved the configuration to '{}'\n",
            path.display()
        ));
        Ok(text)
    }

    pub(super) fn confirm_commit(&self, env: &Env) -> Done {
        self.system(env).confirm()?;
        Ok("The commit is confirmed\n".into())
    }

    /// `show configuration` in operational mode.
    pub(super) fn show_running(&self, env: &Env, commands: bool) -> Done {
        let (schemas, tree) = (self.registry.parts.tree, self.system(env).running()?);
        Ok(match commands {
            true => commands::to_commands(schemas, &tree),
            false => text::to_text(schemas, &tree),
        })
    }
}
