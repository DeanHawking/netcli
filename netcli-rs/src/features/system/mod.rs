//! The router itself: name, clock, log, NTP, SSH, who may log in, settings of
//! the kernel, restarts.
mod commands;
mod import;
mod login;
mod status;
mod sysctl;
#[cfg(test)]
mod tests;
mod timezones;
mod tree;
mod uci;

use crate::apply::{File, Service};
use crate::registry::Feature;
use crate::uci::Package;

pub const FEATURE: Feature = Feature {
    commands: commands::COMMANDS,
    tree: tree::TREE,
    packages: &[
        Package::new("system", &["server"], uci::system),
        Package::new("dropbear", &[], uci::ssh),
    ],
    files: &[
        File::new(login::SHADOW, "shadow", login::shadow),
        File::new(
            login::KEYS,
            "dropbear/authorized_keys",
            login::authorized_keys,
        ),
        File {
            apply: sysctl::apply,
            ..File::new(sysctl::SYSCTL, "sysctl.conf", sysctl::translate)
        },
    ],
    services: &[
        Service {
            early: true,
            ..Service::new("system", &["system"])
        },
        // also ends when its server cannot be reached, so it is not watched
        Service {
            early: true,
            ..Service::new("log", &["system"])
        },
        Service {
            watched: true,
            ..Service::new("sysntpd", &["system"])
        },
        Service {
            watched: true,
            ..Service::new("dropbear", &["dropbear"])
        },
    ],
    rewrite: login::hash_password,
    check: sysctl::check,
    advice: login::advice,
    import: import::import,
    ..Feature::NONE
};
