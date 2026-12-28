//! Puts NetCLI together from features.
//!
//! A `Feature` is everything that one area of the router adds, in one place.
//! No layer below knows which features there are: `Registry` hands each of
//! them the part that it works with.
use crate::apply::{Advice, Check, File, Need, Parts, Rewrite, Service};
use crate::cli::command::{Command, CommandRegistry};
use crate::commands;
use crate::config::schema::{merged, Schema};
use crate::uci::{Import, Package, Present};

/// What one area of the router adds. Fields that it does not need come from
/// `Feature::NONE`.
pub struct Feature {
    /// For operational mode.
    pub commands: &'static [Command],
    /// Nodes of the configuration tree, from the root. Containers that other
    /// features have, too, such as `service`, become one.
    pub tree: &'static [Schema],
    /// The UCI files that the nodes are translated to.
    pub packages: &'static [Package],
    /// Other files that they are translated to.
    pub files: &'static [File],
    /// The services that read these files, or those of others.
    pub services: &'static [Service],
    /// What has to be installed for some of the nodes.
    pub needs: &'static [Need],
    pub rewrite: Rewrite,
    pub check: Check,
    pub advice: Advice,
    /// Reads the settings that OpenWrt has into the tree.
    pub import: fn(&Present, &mut Import),
}

impl Feature {
    pub const NONE: Feature = Feature {
        commands: &[],
        tree: &[],
        packages: &[],
        files: &[],
        services: &[],
        needs: &[],
        rewrite: |_| Ok(()),
        check: |_, _, _| Ok(()),
        advice: |_| Vec::new(),
        import: |_, _| {},
    };
}

/// All features of a build, sorted by who works with what.
pub struct Registry {
    pub commands: CommandRegistry,
    pub parts: Parts,
}

impl Registry {
    /// Files are written and services reloaded in the order of the features.
    pub fn new(features: &[&Feature]) -> Registry {
        let trees: Vec<_> = features.iter().map(|f| f.tree).collect();
        let tree = merged(&trees);
        let own = features.iter().flat_map(|f| f.commands);
        let operational = commands::OPERATIONAL.iter().chain(own);
        Registry {
            commands: CommandRegistry::new(operational, commands::CONFIGURATION, tree),
            parts: Parts {
                tree,
                packages: features.iter().flat_map(|f| f.packages).collect(),
                files: features.iter().flat_map(|f| f.files).collect(),
                services: features.iter().flat_map(|f| f.services).collect(),
                needs: features.iter().flat_map(|f| f.needs).collect(),
                rewrite: features.iter().map(|f| f.rewrite).collect(),
                check: features.iter().map(|f| f.check).collect(),
                advice: features.iter().map(|f| f.advice).collect(),
                import: features.iter().map(|f| f.import).collect(),
            },
        }
    }
}
