//! Zones, rule sets, NAT and tracked connections.
mod advice;
mod commands;
mod connections;
mod import;
mod reach;
mod show;
#[cfg(test)]
mod tests;
mod tree;
mod uci;

use crate::apply::Service;
use crate::registry::Feature;
use crate::system::runner::Env;
use crate::uci::Package;

pub const FEATURE: Feature = Feature {
    commands: commands::COMMANDS,
    tree: tree::TREE,
    packages: &[Package {
        warnings: uci::warnings,
        ..Package::new("firewall", &[], uci::translate)
    }],
    services: &[Service {
        check,
        ..Service::new("firewall", &["firewall"])
    }],
    advice: advice::advice,
    import: import::import,
    ..Feature::NONE
};

/// Whether the kernel would accept the rules.
fn check(env: &Env) -> Result<(), String> {
    let check = env.runner.run_shielded(&["fw4", "check"], "");
    if check.success {
        return Ok(());
    }
    let why = check.stderr.lines().find(|l| l.contains("Error"));
    let why = why.map_or(String::new(), |l| format!(": {}", l.trim()));
    Err(format!("the firewall does not load{why}"))
}
