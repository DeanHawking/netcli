//! What a build of NetCLI can do. Each directory is one area of the router and
//! describes itself with a `FEATURE`; `FEATURES` lists them.
//!
//! Only `interfaces` may be used by the others, because all of them are about
//! interfaces. The rest do not know each other. Nothing outside knows any of
//! them. One that not every router needs is a feature of Cargo, too.
mod dhcp;
mod firewall;
mod interfaces;
#[cfg(feature = "kvm")]
mod kvm;
#[cfg(test)]
mod sample;
mod system;
#[cfg(test)]
mod tests;
mod tools;
mod wireless;

use crate::registry::{Feature, Registry};
use std::sync::LazyLock;

/// In the order in which their files are written and services reloaded: the
/// network comes first, those that look at its interfaces last.
const FEATURES: &[Feature] = &[
    interfaces::FEATURE,
    wireless::FEATURE,
    firewall::FEATURE,
    system::FEATURE,
    dhcp::FEATURE,
    tools::FEATURE,
    #[cfg(feature = "kvm")]
    kvm::FEATURE,
];

pub static REGISTRY: LazyLock<Registry> =
    LazyLock::new(|| Registry::new(&Vec::from_iter(FEATURES)));
