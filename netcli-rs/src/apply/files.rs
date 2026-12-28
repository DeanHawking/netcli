//! Works out the new files of the system and puts them in place.
use super::{Change, Outcome, System, R};
use crate::config::file;
use crate::config::tree::Node;
use crate::system::disk::{at, fresh_dir, mode, read_if_there, remove_dir};
use crate::uci::{self, Section};
use std::fs;
use std::path::{Path, PathBuf};

/// The changes that undo `changes`.
pub(super) fn reversed(changes: &[Change]) -> Vec<Change> {
    let swap = |c: &Change| Change {
        name: c.name,
        old: c.new.clone(),
        new: c.old.clone(),
    };
    changes.iter().map(swap).collect()
}

/// Under its own name `uci` would mix in changes that other tools have staged
/// for the package in /tmp/.uci.
fn staged_name(package: &str) -> String {
    format!("netcli_{package}")
}

impl System<'_> {
    /// The names of all files that belong to the configuration.
    pub(super) fn file_names(&self) -> impl Iterator<Item = &'static str> {
        let packages = self.parts.packages.iter().map(|p| p.name);
        packages.chain(self.parts.files.iter().map(|f| f.name))
    }

    /// Where the file of this name is.
    pub fn place(&self, name: &str) -> PathBuf {
        match self.parts.files.iter().find(|f| f.name == name) {
            Some(file) => self.paths().etc.join(file.path),
            None => self.paths().uci(name),
        }
    }

    /// Works out the new files on private copies; the system is not touched.
    /// Also returns what the user should know about the result.
    pub(super) fn prepare(&self, old: &Node, new: &Node) -> R<(Vec<Change>, Vec<String>)> {
        let (mut changes, mut warnings) = self.prepare_packages(new)?;
        let mut files = Vec::new();
        for file in &self.parts.files {
            let name = file.name;
            let before = String::from_utf8(read_if_there(&self.place(name))?)
                .map_err(|_| format!("{name} is not a text file"))?;
            let after = (file.translate)(self.env, &before, new)?;
            if before != after {
                changes.push(Change {
                    name,
                    old: before.into(),
                    new: after.clone().into(),
                });
            }
            files.push((name, after));
        }
        let outcome = Outcome { old, new, files };
        warnings.extend(self.parts.advice.iter().flat_map(|advice| advice(&outcome)));
        Ok((changes, warnings))
    }

    fn prepare_packages(&self, tree: &Node) -> R<(Vec<Change>, Vec<String>)> {
        let stage = self.stage()?;
        let mut changes = Vec::new();
        let mut warnings = Vec::new();
        let mut network = Vec::new();
        for package in &self.parts.packages {
            let name = package.name;
            let (old, sections) = self.staged(&stage, name)?;
            let staged = staged_name(name);
            let copy = stage.join(&staged);
            if name == "network" {
                network = sections.clone();
            }
            warnings.extend((package.warnings)(&sections, &network, tree));
            let commands = package.edits(&sections, &network, tree)?;
            if commands.is_empty() {
                continue;
            }
            let (from, to) = (format!(" {name}."), format!(" {staged}."));
            let commands = commands.iter().map(|c| c.replacen(&from, &to, 1));
            let mut script: Vec<String> = commands.collect();
            script.push(format!("commit {staged}\n"));
            self.uci(&stage, &["batch"], &script.join("\n"))?;
            let new = at(&copy, fs::read(&copy))?;
            changes.push(Change { name, old, new });
        }
        at(&stage, remove_dir(&stage))?;
        Ok((changes, warnings))
    }

    /// An empty directory for private copies.
    pub(super) fn stage(&self) -> R<PathBuf> {
        let stage = self.paths().run.join("stage");
        fresh_dir(&stage)?;
        Ok(stage)
    }

    /// Copies a UCI file into `stage`; its content and its sections.
    pub(super) fn staged(&self, stage: &Path, package: &str) -> R<(Vec<u8>, Vec<Section>)> {
        let old = read_if_there(&self.place(package))?;
        let staged = staged_name(package);
        let copy = stage.join(&staged);
        at(&copy, fs::write(&copy, &old))?;
        let sections = uci::parse(&self.uci(stage, &["show", &staged], "")?);
        Ok((old, sections))
    }

    /// Runs `uci` on the private copies in `stage`.
    fn uci(&self, stage: &Path, args: &[&str], stdin: &str) -> R<String> {
        let (dir, delta) = (stage.display().to_string(), stage.join(".delta"));
        let delta = delta.display().to_string();
        let argv = [&["uci", "-X", "-c", &dir, "-t", &delta], args].concat();
        let r = self.env.runner.run_shielded(&argv, stdin);
        // `uci batch` reports success even if commands failed
        if r.success && r.stderr.trim().is_empty() {
            Ok(r.stdout)
        } else {
            Err(format!(
                "uci {} failed: {}",
                args.join(" "),
                r.stderr.trim()
            ))
        }
    }

    /// Replaces the files, all of them or none.
    pub(super) fn install(&self, changes: &[Change]) -> R<()> {
        for (i, c) in changes.iter().enumerate() {
            let path = self.place(c.name);
            if let Err(e) = file::replace(&path, &c.new, mode(&path)) {
                for done in &changes[..i] {
                    let path = self.place(done.name);
                    let _ = file::replace(&path, &done.old, mode(&path));
                }
                return Err(format!("{}: {e}", path.display()));
            }
        }
        Ok(())
    }
}
