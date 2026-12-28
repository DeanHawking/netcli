//! Makes a configuration tree the running one, and undoes it.
//!
//! - `files.rs`: works out the new files and puts them in place
//! - `parts.rs`: what the features bring: files, services, checks
//! - `needs.rs`: refuses what lacks a package
//! - `reload.rs`: tells the services
//! - `health.rs`: checks that they work
//! - `archive.rs`: earlier configurations and who made them
//! - `confirm.rs`: `commit-confirm`
//! - `import.rs`: a first tree from what OpenWrt is set to
//! - `original.rs`: the files from before the first commit
//!
//! The configuration exists as
//!
//! - `running`, in memory: the tree in effect, shared by all sessions
//! - `config.boot`, saved: applied at boot, before the network starts
//! - `archive`: the running tree and earlier ones
//! - `pending`, in memory: how to undo an unconfirmed commit
//!
//! What is in memory may be lost at a reboot, which applies the saved tree. If
//! there is none, it brings back the files from before the first commit.
mod archive;
mod confirm;
mod files;
mod health;
mod import;
mod needs;
mod original;
mod parts;
mod reload;
#[cfg(test)]
pub(crate) mod tests;

use crate::config::file;
use crate::config::schema::Schema;
use crate::config::tree::Node;
use crate::output::Output;
use crate::system::disk::{at, private_dir, remove_dir, R};
use crate::system::paths::Paths;
use crate::system::runner::Env;
use crate::system::signal::Postponed;
pub use parts::{Advice, Change, Check, File, Need, Outcome, Parts, Rewrite, Service};

use files::reversed;
use health::does_not_run;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LOCK_TRIES: u32 = 100;
const LOCK_STEP: Duration = Duration::from_millis(100);

/// Held while the configuration changes.
struct Lock {
    _file: fs::File,
    /// A change interrupted halfway would leave UCI and the tree different.
    _signals: Postponed,
}

/// The configuration of this router.
pub struct System<'a> {
    pub env: &'a Env,
    pub parts: &'static Parts,
}

impl System<'_> {
    fn schemas(&self) -> &'static [Schema] {
        self.parts.tree
    }

    fn paths(&self) -> &Paths {
        &self.env.paths
    }

    /// Writes to the system log.
    fn log(&self, msg: &str) {
        let argv = ["logger", "-t", "netcli", msg];
        self.env.runner.run_shielded(&argv, "");
    }

    /// One change at a time. The kernel releases the lock with the process.
    fn lock(&self) -> R<Lock> {
        let run = &self.paths().run;
        private_dir(run)?;
        let path = run.join("lock");
        let file = at(&path, fs::File::create(&path))?;
        for _ in 0..LOCK_TRIES {
            match file.try_lock() {
                Ok(()) => {
                    return Ok(Lock {
                        _file: file,
                        _signals: Postponed::new(),
                    })
                }
                Err(fs::TryLockError::WouldBlock) => std::thread::sleep(LOCK_STEP),
                Err(fs::TryLockError::Error(e)) => return Err(format!("{}: {e}", path.display())),
            }
        }
        Err("Another configuration change is in progress".into())
    }

    /// The tree in effect. Before anything was applied since boot that is the
    /// saved one.
    pub fn running(&self) -> R<Node> {
        let running = self.paths().running();
        if running.exists() {
            return file::load(self.schemas(), &running);
        }
        self.saved()
    }

    /// The tree that applies at the next boot.
    pub fn saved(&self) -> R<Node> {
        let boot = self.paths().boot_file();
        if boot.exists() {
            file::load(self.schemas(), &boot)
        } else {
            Ok(Node::default())
        }
    }

    pub fn is_saved(&self) -> bool {
        matches!((self.running(), self.saved()), (Ok(a), Ok(b)) if a == b)
    }

    /// Writes the running tree, not the caller's possibly outdated copy.
    pub fn save(&self, path: &Path) -> R<()> {
        let _lock = self.lock()?;
        self.refuse_while_pending("save")?;
        file::save(self.schemas(), &self.running()?, path)?;
        match path == self.paths().boot_file() {
            true => self.drop_original(),
            false => Ok(()),
        }
    }

    /// The console works before the init hook has run, which would undo a
    /// commit. A system without the hook is given up on after a while.
    fn refuse_while_starting(&self) -> R<()> {
        const LONGEST_START: f64 = 120.0;
        let uptime = fs::read_to_string(self.paths().uptime()).unwrap_or_default();
        let seconds = uptime.split(' ').next().and_then(|s| s.parse().ok());
        if !self.paths().booted().exists() && seconds.is_some_and(|s: f64| s < LONGEST_START) {
            return Err("The router is still starting; commit again in a few seconds".into());
        }
        Ok(())
    }

    /// Applies `new`. `base` is the running tree the caller started from.
    /// `minutes` arms an automatic rollback; `comment` is for the history.
    /// After an error the old configuration is in effect.
    pub fn commit(
        &self,
        base: &Node,
        new: &Node,
        minutes: Option<u32>,
        comment: &str,
    ) -> R<Output> {
        let _lock = self.lock()?;
        self.refuse_while_pending("commit")?;
        self.refuse_while_starting()?;
        let old = self.running()?;
        if old != *base {
            return Err("Another session has changed the running configuration.\n\
                 Note your changes with 'compare', then use 'discard' to continue from the new one."
                .into());
        }
        for check in &self.parts.check {
            check(self.env, &old, new)?;
        }
        self.check_needs(new)?;
        let new = &self.rewritten(new)?;
        let (changes, mut warnings) = self.prepare(&old, new)?;
        if !self.is_archived(&old) {
            self.archive(&old, "other", "")?;
        }
        let stopped = self.stopped();
        let archived = self.archive(new, "cli", comment)?;
        if let Err(e) = self.put_in_place(&old, new, &changes, minutes, &archived) {
            let _ = fs::remove_file(archived);
            let _ = remove_dir(&self.paths().pending());
            self.drop_unchanged();
            return Err(e);
        }
        match self.activate(&changes, &stopped) {
            Ok(still) if still.is_empty() => {}
            Ok(still) => warnings.push(does_not_run(&still)),
            Err(e) => {
                self.log(&format!("commit failed and is undone: {e}"));
                let back = self.take_back(&old, &changes, &archived, &stopped);
                return Err(format!(
                    "{e}\n{back}\nYour changes are kept: correct them, or use 'discard'."
                ));
            }
        }
        let mut out = Output::success(
            warnings
                .iter()
                .map(|w| format!("Warning: {w}\n"))
                .collect::<String>(),
        );
        if let Some(minutes) = minutes {
            out.text.push_str(&format!(
                "Rolling back in {minutes} minute(s) unless you run 'confirm'\n"
            ));
        }
        Ok(out)
    }

    /// Lets the services use the new files, and looks whether they can. Returns
    /// those of `stopped` that still do not run.
    fn activate(&self, changes: &[Change], stopped: &[&'static str]) -> R<Vec<&'static str>> {
        self.reload(changes)?;
        self.check_health(changes, stopped)
    }

    /// Undoes a commit that does not work, and tells how that went.
    fn take_back(
        &self,
        old: &Node,
        changes: &[Change],
        archived: &Path,
        stopped: &[&'static str],
    ) -> String {
        let changes = reversed(changes);
        let restored = self
            .install(&changes)
            .and_then(|()| file::save(self.schemas(), old, &self.paths().running()));
        if let Err(e) = restored {
            self.log(&format!(
                "the last configuration could not be restored: {e}"
            ));
            return format!(
                "The last working configuration could NOT be restored: {e}\n\
                 Restart the router: it starts with the saved configuration."
            );
        }
        let _ = fs::remove_file(archived);
        // the timer of a commit-confirm ends without it
        let _ = remove_dir(&self.paths().pending());
        self.drop_unchanged();
        match self.activate(&changes, stopped) {
            Ok(_) => "The last working configuration is in effect again.".into(),
            Err(e) => format!("The last working configuration was restored, but {e}"),
        }
    }

    /// Replaces the files and the running tree.
    fn put_in_place(
        &self,
        old: &Node,
        new: &Node,
        changes: &[Change],
        minutes: Option<u32>,
        archived: &Path,
    ) -> R<()> {
        self.keep_original(changes)?;
        if let Some(minutes) = minutes {
            // before the first change: whatever goes wrong from here on, even
            // this process dying, is undone
            self.arm(old, changes, minutes, archived)?;
        }
        self.install(changes)?;
        let running = self.paths().running();
        file::save(self.schemas(), new, &running).inspect_err(|_| {
            let _ = self.install(&reversed(changes));
        })
    }

    /// The tree as it is stored and applied.
    fn rewritten(&self, tree: &Node) -> R<Node> {
        let mut tree = tree.clone();
        for rewrite in &self.parts.rewrite {
            rewrite(&mut tree)?;
        }
        Ok(tree)
    }

    /// Init hook: turns the saved tree into UCI files before the network
    /// starts. If that is impossible the UCI files stay as they are.
    pub fn boot(&self) -> R<()> {
        let _lock = self.lock()?;
        let booted = self.paths().booted();
        at(&booted, fs::write(&booted, ""))?;
        let boot = self.paths().boot_file();
        if !boot.exists() {
            let restored = self.restore_original();
            return restored.inspect_err(|e| self.log(e));
        }
        self.drop_original()?;
        let tree = file::load(self.schemas(), &boot).or_else(|e| {
            let prev = file::load(self.schemas(), &file::beside(&boot, ".prev"));
            if prev.is_ok() {
                self.log(&format!("{e}; using the previous saved configuration"));
            }
            prev.map_err(|_| e)
        });
        let applied = tree.and_then(|tree| {
            let saved = tree;
            let tree = self.rewritten(&saved)?;
            let (changes, warnings) = self.prepare(&tree, &tree)?;
            for warning in warnings {
                self.log(&format!("warning: {warning}"));
            }
            self.install(&changes)?;
            file::save(self.schemas(), &tree, &self.paths().running())?;
            // the hash of a password differs at every boot, which is not worth
            // a revision
            if tree == saved && !self.is_archived(&tree) {
                let first = self.revisions().is_empty();
                let via = if first { "init" } else { "boot" };
                if let Err(e) = self.archive(&tree, via, "") {
                    self.log(&e);
                }
            }
            if let Err(e) = self.reload_early(&changes) {
                self.log(&e);
            }
            Ok(())
        });
        applied.inspect_err(|e| self.log(&format!("saved configuration not applied: {e}")))
    }
}

fn since_1970() -> Duration {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap_or_default()
}
