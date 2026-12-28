//! `commit-confirm`: a commit that is undone unless it is confirmed in time.
use super::{since_1970, Change, System, R};
use crate::config::tree::Node;
use crate::config::{file, text};
use crate::system::disk::{at, fresh_dir, read_if_there, remove_dir};
use std::fs;
use std::path::Path;
use std::time::Duration;

impl System<'_> {
    pub(super) fn refuse_while_pending(&self, what: &str) -> R<()> {
        if self.paths().pending().exists() {
            return Err(format!(
                "Cannot {what}: the last commit-confirm is not confirmed yet; run 'confirm' first"
            ));
        }
        Ok(())
    }

    /// Stores how to undo the commit and starts the timer that does it.
    pub(super) fn arm(
        &self,
        old: &Node,
        changes: &[Change],
        minutes: u32,
        archived: &Path,
    ) -> R<()> {
        let token = format!("{}-{}", std::process::id(), since_1970().as_nanos());
        // complete before it gets its final name
        let new = self.paths().run.join("pending.new");
        fresh_dir(&new)?;
        let write = |name: &str, data: &[u8]| {
            let path = new.join(name);
            at(&path, fs::write(&path, data))
        };
        write("token", token.as_bytes())?;
        write("archived", archived.to_string_lossy().as_bytes())?;
        write("running", text::to_text(self.schemas(), old).as_bytes())?;
        for c in changes {
            write(&format!("file-{}", c.name), &c.old)?;
        }
        let pending = self.paths().pending();
        at(&pending, fs::rename(&new, &pending))?;
        // after an update the file of the running program is gone
        let program = std::env::current_exe().ok().filter(|p| p.exists());
        let program = program.unwrap_or_else(|| "/usr/bin/netcli".into());
        let seconds = (u64::from(minutes) * 60).to_string();
        let argv = [
            &*program.to_string_lossy(),
            "--rollback-timer",
            &token,
            &seconds,
        ];
        if self.env.runner.spawn_detached(&argv) {
            Ok(())
        } else {
            Err("The rollback timer could not be started; nothing was changed".into())
        }
    }

    /// Keeps the commit that waits for it.
    pub fn confirm(&self) -> R<()> {
        let _lock = self.lock()?;
        let pending = self.paths().pending();
        if !pending.exists() {
            return Err("There is no commit to confirm".into());
        }
        at(&pending, remove_dir(&pending))
    }

    /// Whether the commit of this timer still waits.
    fn pending_is(&self, token: &str) -> bool {
        fs::read_to_string(self.paths().pending().join("token")).is_ok_and(|t| t == token)
    }

    /// The detached timer of a commit-confirm. Polls, so that it ends soon
    /// after `confirm`.
    pub fn run_timer(&self, token: &str, seconds: u64, tick: Duration) {
        for _ in 0..seconds {
            std::thread::sleep(tick);
            if !self.pending_is(token) {
                return;
            }
        }
        // a commit holding the lock ends eventually; giving up would leave
        // the change in place
        let _lock = loop {
            match self.lock() {
                Ok(lock) => break lock,
                Err(e) => self.log(&format!("automatic rollback is waiting: {e}")),
            }
        };
        if !self.pending_is(token) {
            return;
        }
        self.log("commit was not confirmed in time, rolling back");
        if let Err(e) = self.undo_pending() {
            self.log(&format!("automatic rollback failed: {e}"));
        }
    }

    /// Restores the files byte for byte, so that sections taken over by the
    /// commit are as they were.
    fn undo_pending(&self) -> R<()> {
        let pending = self.paths().pending();
        let mut changes = Vec::new();
        for name in self.file_names() {
            let backup = pending.join(format!("file-{name}"));
            if backup.exists() {
                changes.push(Change {
                    name,
                    old: read_if_there(&self.place(name))?,
                    new: at(&backup, fs::read(&backup))?,
                });
            }
        }
        self.install(&changes)?;
        let (backup, running) = (pending.join("running"), self.paths().running());
        let data = at(&backup, fs::read(&backup))?;
        at(&running, file::replace(&running, &data, 0o600))?;
        if let Ok(archived) = fs::read_to_string(pending.join("archived")) {
            let _ = fs::remove_file(archived);
        }
        at(&pending, remove_dir(&pending))?;
        self.drop_unchanged();
        self.reload(&changes)
    }
}
