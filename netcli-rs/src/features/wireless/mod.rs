//! WiFi: the networks that the router offers or joins, and its radios.
//!
//! What a WiFi network has in common with other interfaces, such as its
//! address, belongs to `interfaces`. netifd reads both files, so no service has
//! to be told here.
mod advice;
mod check;
mod commands;
mod import;
mod show;
#[cfg(test)]
mod tests;
mod tree;
mod uci;

use crate::apply::Need;
use crate::registry::Feature;
use crate::uci::Package;

pub const FEATURE: Feature = Feature {
    commands: commands::COMMANDS,
    tree: tree::TREE,
    packages: &[Package {
        warnings: uci::warnings,
        ..Package::new("wireless", &[], uci::translate)
    }],
    needs: &[Need {
        node: "interfaces wireless",
        file: "usr/sbin/hostapd",
        package: "wpad-basic-mbedtls",
        reboot: true,
    }],
    check: check::check,
    advice: advice::advice,
    import: import::import,
    ..Feature::NONE
};
