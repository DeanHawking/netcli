//! The files as they were before NetCLI changed them. A restart brings them
//! back as long as no configuration is saved.
use super::{Change, System, R};
use crate::config::file;
use crate::system::disk::{at, private_dir, read_if_there, remove_dir};
use std::fs;

impl System<'_> {
    /// Before a commit. A file that an earlier one has changed is kept already.
    pub(super) fn keep_original(&self, changes: &[Change]) -> R<()> {
        if self.paths().boot_file().exists() {
            return Ok(());
        }
        let dir = self.paths().original();
        private_dir(&dir)?;
        for c in changes {
            let path = dir.join(c.name);
            if !path.exists() {
                at(&path, file::replace(&path, &c.old, 0o600))?;
            }
        }
        Ok(())
    }

    /// After a commit is undone. A file that is as it was needs no copy, which
    /// would undo later changes of others.
    pub(super) fn drop_unchanged(&self) {
        for c in self.to_original().unwrap_or_default() {
            if c.old == c.new {
                let _ = fs::remove_file(self.paths().original().join(c.name));
            }
        }
    }

    /// With a saved configuration they are not needed any more.
    pub(super) fn drop_original(&self) -> R<()> {
        let dir = self.paths().original();
        at(&dir, remove_dir(&dir))
    }

    /// At boot without a saved configuration.
    pub(super) fn restore_original(&self) -> R<()> {
        let changes = self.to_original()?;
        if changes.is_empty() {
            return Ok(());
        }
        self.install(&changes)?;
        self.drop_original()?;
        self.log("the last commit was not saved: OpenWrt has its own settings again");
        self.reload_early(&changes)
    }

    fn to_original(&self) -> R<Vec<Change>> {
        let mut changes = Vec::new();
        for name in self.file_names() {
            let path = self.paths().original().join(name);
            if path.exists() {
                changes.push(Change {
                    name,
                    old: read_if_there(&self.place(name))?,
                    new: at(&path, fs::read(&path))?,
                });
            }
        }
        Ok(changes)
    }
}
