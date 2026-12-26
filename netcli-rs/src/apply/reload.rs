//! Puts changed files into effect: tells the services of OpenWrt.
use super::{Change, Service, System, R};

impl System<'_> {
    /// Tells the services that read the changed files.
    pub(super) fn reload(&self, changes: &[Change]) -> R<()> {
        self.tell(changes, |_| true)
    }

    /// At boot: the other services start after the hook.
    pub(super) fn reload_early(&self, changes: &[Change]) -> R<()> {
        self.tell(changes, |s| s.early)
    }

    fn tell(&self, changes: &[Change], concerned: impl Fn(&Service) -> bool) -> R<()> {
        // goes on after an error: this also brings the old files back
        let mut errors = self.apply_files(changes);
        let mut failed = Vec::new();
        let services = self.parts.services.iter();
        for service in services.filter(|s| concerned(s) && s.reads_any(changes)) {
            let script = self.paths().init_script(service.name);
            if !script.exists() {
                continue; // not installed in this image
            }
            let verb = match changes.iter().any(service.restart_for) {
                true => "restart",
                false => "reload",
            };
            let argv = [&*script.to_string_lossy(), verb];
            if !self.env.runner.run_shielded(&argv, "").success {
                failed.push(service.name);
            }
            (service.reloaded)(self.env, &self.running().unwrap_or_default());
        }
        if !failed.is_empty() {
            errors.push(format!("reload failed for: {}", failed.join(", ")));
        }
        match errors.is_empty() {
            true => Ok(()),
            false => Err(errors.join("\n")),
        }
    }

    /// For files that no service reads. Returns what went wrong.
    fn apply_files(&self, changes: &[Change]) -> Vec<String> {
        let mut errors = Vec::new();
        for change in changes {
            let file = self.parts.files.iter().find(|f| f.name == change.name);
            errors.extend(file.and_then(|f| (f.apply)(self.env, change).err()));
        }
        errors
    }
}
