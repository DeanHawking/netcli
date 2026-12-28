//! What the features of a build bring for `commit`.
use super::R;
use crate::config::schema::Schema;
use crate::config::tree::Node;
use crate::system::runner::Env;
use crate::uci::{Import, Package, Present};

/// The parts of all features.
pub struct Parts {
    /// The configuration tree.
    pub tree: &'static [Schema],
    pub packages: Vec<&'static Package>,
    pub files: Vec<&'static File>,
    /// In the order of reloading.
    pub services: Vec<&'static Service>,
    pub needs: Vec<&'static Need>,
    pub rewrite: Vec<Rewrite>,
    pub check: Vec<Check>,
    pub advice: Vec<Advice>,
    pub import: Vec<fn(&Present, &mut Import)>,
}

/// Replaces what must not be kept as it was typed, such as a password.
pub type Rewrite = fn(&mut Node) -> R<()>;

/// Refuses what the hardware or OpenWrt cannot do. Gets the tree in effect and
/// the new one. Not asked at boot: there the rest of the tree matters more.
pub type Check = fn(&Env, old: &Node, new: &Node) -> R<()>;

/// Tells about settings that are valid but have no effect.
pub type Advice = fn(&Outcome) -> Vec<String>;

/// What a commit makes of the system.
pub struct Outcome<'a> {
    /// The tree in effect; at boot the same as `new`.
    pub old: &'a Node,
    pub new: &'a Node,
    pub(super) files: Vec<(&'static str, String)>,
}

impl Outcome<'_> {
    /// The new content of a `File`.
    pub fn file(&self, name: &str) -> &str {
        let file = self.files.iter().find(|(n, _)| *n == name);
        file.map_or("", |(_, text)| text)
    }
}

/// A file outside of UCI that belongs to the configuration.
pub struct File {
    pub name: &'static str,
    /// Below `/etc`.
    pub path: &'static str,
    /// Its content for a tree, made from the old one. An error refuses the
    /// commit.
    pub translate: Translate,
    /// Puts a change into effect, if no service does. An error undoes the
    /// commit.
    pub apply: fn(&Env, &Change) -> R<()>,
}

type Translate = fn(&Env, old: &str, tree: &Node) -> R<String>;

impl File {
    pub const fn new(name: &'static str, path: &'static str, translate: Translate) -> File {
        File {
            name,
            path,
            translate,
            apply: |_, _| Ok(()),
        }
    }
}

/// A file about to be replaced, by the name of its `Package` or `File`.
pub struct Change {
    pub name: &'static str,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

/// An init script and the UCI files it reads. What a service does not need
/// comes from `Service::new`.
pub struct Service {
    pub name: &'static str,
    pub reads: &'static [&'static str],
    /// Its program ends if it cannot use its configuration.
    pub watched: bool,
    /// Starts before the boot hook, so it has to be told what that changed.
    pub early: bool,
    /// Whether it has to be restarted, because reloading is not enough.
    pub restart_for: fn(&Change) -> bool,
    /// Whether it accepts its files, if there is a way to ask.
    pub check: fn(&Env) -> R<()>,
    /// What is left to do after a reload. Gets the running tree.
    pub reloaded: fn(&Env, &Node),
}

impl Service {
    pub const fn new(name: &'static str, reads: &'static [&'static str]) -> Service {
        Service {
            name,
            reads,
            watched: false,
            early: false,
            restart_for: |_| false,
            check: |_| Ok(()),
            reloaded: |_, _| {},
        }
    }

    /// Whether it reads one of the changed files.
    pub fn reads_any(&self, changes: &[Change]) -> bool {
        changes.iter().any(|c| self.reads.contains(&c.name))
    }
}

/// A file that a part of the configuration needs, and the package that has it.
pub struct Need {
    /// The words of the node, separated by spaces.
    pub node: &'static str,
    /// Without the first `/`.
    pub file: &'static str,
    pub package: &'static str,
    /// It is only found when the router starts.
    pub reboot: bool,
}
