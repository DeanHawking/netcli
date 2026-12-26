//! Whether the services work with their new files. The init scripts of OpenWrt
//! report success even if the program ended at once, so look for ourselves.
use super::{Change, System, R};
use crate::system::json::{self, Value};
use std::time::Duration;

const STEP: Duration = Duration::from_millis(200);
/// A service that has run for so many steps goes on.
const STABLE: u32 = 5;
/// After so many steps it will not start any more.
const PATIENCE: u32 = 25;

impl System<'_> {
    /// Watched services that should run but do not. One that is switched off
    /// has no instances.
    pub(super) fn stopped(&self) -> Vec<&'static str> {
        let list = ["ubus", "call", "service", "list"];
        let list = self.env.runner.run_shielded(&list, "");
        let Some(all) = json::parse(&list.stdout) else {
            return Vec::new();
        };
        let is_stopped = |name: &str| {
            let instances = all.get(name).and_then(|s| s.get("instances"));
            let mut instances = instances.and_then(Value::as_obj).into_iter().flatten();
            instances.any(|(_, i)| i.get("running").and_then(Value::as_bool) == Some(false))
        };
        let watched = self.parts.services.iter().filter(|s| s.watched);
        let names = watched.map(|s| s.name);
        names.filter(|name| is_stopped(name)).collect()
    }

    /// Checks what reads the changed files. `before` are the services that did
    /// not run anyway; returns those that still do not.
    pub(super) fn check_health(
        &self,
        changes: &[Change],
        before: &[&'static str],
    ) -> R<Vec<&'static str>> {
        let services = self.parts.services.iter();
        let concerned: Vec<_> = services.filter(|s| s.reads_any(changes)).collect();
        for service in &concerned {
            if self.paths().init_script(service.name).exists() {
                (service.check)(self.env)?;
            }
        }
        let watched = concerned.iter().filter(|s| s.watched).map(|s| s.name);
        let (weak, sound): (Vec<&str>, Vec<&str>) = watched.partition(|n| before.contains(n));
        self.wait_for(&sound)?;
        let stopped = match weak.is_empty() {
            true => Vec::new(),
            false => self.stopped(),
        };
        Ok(stopped.into_iter().filter(|n| weak.contains(n)).collect())
    }

    /// Waits until these services run and go on running.
    fn wait_for(&self, names: &[&str]) -> R<()> {
        if names.is_empty() {
            return Ok(());
        }
        let mut stable = 0;
        let mut stopped = Vec::new();
        for _ in 0..PATIENCE {
            let mut now = self.stopped();
            now.retain(|name| names.contains(name));
            if now.is_empty() {
                stable += 1;
            } else {
                // procd starts it again, so it may run at the next look
                (stable, stopped) = (0, now);
            }
            if stable == STABLE {
                return Ok(());
            }
            self.env.runner.pause(STEP);
        }
        Err(does_not_run(&stopped))
    }

    /// Restarts a service and looks whether it runs then.
    pub fn restart(&self, service: &str) -> R<()> {
        let script = self.paths().init_script(service);
        let argv = [&*script.to_string_lossy(), "restart"];
        let r = self.env.runner.run_shielded(&argv, "");
        if !r.success {
            return Err(r.stderr);
        }
        self.wait_for(&[service])
    }
}

/// Names the services and where to find the reason.
pub(super) fn does_not_run(services: &[&str]) -> String {
    let names = services.join(", ");
    format!(
        "{names} does not run: see 'show log | match {}'",
        services[0]
    )
}
