//! Settings that work only with a package that may not be installed.
use super::{Need, System, R};
use crate::config::tree::{at, Node};
use crate::system::runner::needs_package;

impl System<'_> {
    /// Refuses settings whose package is not installed.
    pub(super) fn check_needs(&self, new: &Node) -> R<()> {
        let is_missing =
            |n: &&&Need| at(new, n.node).is_some() && !self.paths().root.join(n.file).exists();
        let Some(need) = self.parts.needs.iter().find(is_missing) else {
            return Ok(());
        };
        let then = if need.reboot { " && reboot" } else { "" };
        let needs = needs_package(need.package);
        Err(format!("[{}] {needs}{then}", need.node))
    }
}
