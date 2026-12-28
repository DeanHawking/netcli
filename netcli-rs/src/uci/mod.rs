//! What features need to work with the files of UCI: sections in, `uci batch`
//! lines out. Knows no file and no setting.
//!
//! `option netcli '1'` marks the sections that belong to NetCLI. Without it
//! nobody could tell a setting deleted from the tree from one that somebody
//! else made.
mod import;
mod sections;

pub use import::{Import, Notes, Options, Present, Settings};
pub use sections::{owned, parse, Edits, Section};

use crate::config::tree::Node;

/// A UCI file, which UCI calls a package, and how it follows from the tree.
pub struct Package {
    pub name: &'static str,
    /// Options that have to be lists even with one value, or services ignore
    /// them.
    pub lists: &'static [&'static str],
    /// Makes the sections match the tree. `network` are the sections of that
    /// package, which others refer to. An error refuses the commit.
    pub translate: fn(&mut Edits, network: &[Section], tree: &Node) -> Result<(), String>,
    /// Things worth telling after a commit that succeeds.
    pub warnings: fn(&[Section], network: &[Section], &Node) -> Vec<String>,
}

impl Package {
    pub const fn new(
        name: &'static str,
        lists: &'static [&'static str],
        translate: fn(&mut Edits, &[Section], &Node) -> Result<(), String>,
    ) -> Package {
        Package {
            name,
            lists,
            translate,
            warnings: |_, _, _| Vec::new(),
        }
    }

    /// The commands for `uci batch` that make `sections` match the tree.
    pub fn edits(
        &self,
        sections: &[Section],
        network: &[Section],
        tree: &Node,
    ) -> Result<Vec<String>, String> {
        let mut edits = Edits::new(self, sections);
        (self.translate)(&mut edits, network, tree)?;
        Ok(edits.commands)
    }
}

/// `1`, or no value.
pub fn on(yes: bool) -> &'static [&'static str] {
    if yes {
        &["1"]
    } else {
        &[]
    }
}
