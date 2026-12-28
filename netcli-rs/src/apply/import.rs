//! A first tree, made of what OpenWrt is set to.
use super::{System, R};
use crate::config::tree::Node;
use crate::system::disk::{at, remove_dir};
use crate::uci::{Import, Notes, Present};

/// A tree to look at before it is committed.
pub struct Imported {
    pub tree: Node,
    pub notes: Notes,
    /// Why it cannot be committed as it is.
    pub refused: Option<String>,
}

impl System<'_> {
    /// Reads the UCI files. Changes nothing.
    pub fn import(&self) -> R<Imported> {
        let _lock = self.lock()?;
        let stage = self.stage()?;
        let mut present = Vec::new();
        for package in &self.parts.packages {
            present.push((package.name, self.staged(&stage, package.name)?.1));
        }
        at(&stage, remove_dir(&stage))?;
        let present = Present(present);
        let mut import = Import::new(self.parts.tree);
        for feature in &self.parts.import {
            feature(&present, &mut import);
        }
        let Import { tree, notes, .. } = import;
        let refused = self.try_out(&tree).err();
        Ok(Imported {
            tree,
            notes,
            refused,
        })
    }

    /// Whether the tree could be committed as the first one.
    fn try_out(&self, tree: &Node) -> R<()> {
        let nothing = Node::default();
        for check in &self.parts.check {
            check(self.env, &nothing, tree)?;
        }
        self.check_needs(tree)?;
        self.prepare(&nothing, tree)?;
        Ok(())
    }
}
