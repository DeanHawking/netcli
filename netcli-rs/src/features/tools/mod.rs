//! Programs of OpenWrt that the user works with directly: the shell, `ssh`,
//! `scp`, `ping`, ... Has no settings.
mod commands;
#[cfg(test)]
mod tests;

use crate::registry::Feature;

pub const FEATURE: Feature = Feature {
    commands: commands::COMMANDS,
    ..Feature::NONE
};
