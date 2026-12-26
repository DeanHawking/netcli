//! Configuration values. Every word of a path is a node; leaf values are
//! childless nodes below their leaf.
use super::schema::{walk, Kind, LeafKind, Next, Schema, Walk};
use std::cmp::Ordering;

/// A word of the configuration and what follows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    children: Vec<(String, Node)>,
    /// What `comment` says about it.
    comment: Option<String>,
}

impl Node {
    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.children.iter().map(|(name, _)| name.as_str())
    }

    pub fn get(&self, name: &str) -> Option<&Node> {
        self.children
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, c)| c)
    }

    pub fn at(&self, path: &[String]) -> Option<&Node> {
        path.iter().try_fold(self, |node, name| node.get(name))
    }

    fn at_mut(&mut self, path: &[String]) -> Option<&mut Node> {
        path.iter().try_fold(self, |node, name| {
            let child = node.children.iter_mut().find(|(n, _)| n == name);
            child.map(|(_, c)| c)
        })
    }

    pub fn children(&self) -> &[(String, Node)] {
        &self.children
    }

    pub fn comment(&self) -> Option<&str> {
        self.comment.as_deref()
    }

    /// Comments an existing node; an empty text removes the comment. False if
    /// there is no such node.
    pub fn set_comment(&mut self, path: &[String], text: &str) -> bool {
        let node = self.at_mut(path);
        let comment = (!text.is_empty()).then(|| text.to_string());
        node.map(|n| n.comment = comment).is_some()
    }

    /// The same tree with nothing beside `path`.
    pub fn only(&self, path: &[String]) -> Node {
        let Some((first, rest)) = path.split_first() else {
            return self.clone();
        };
        let children = self.get(first).map(|c| (first.clone(), c.only(rest)));
        Node {
            children: children.into_iter().collect(),
            comment: None,
        }
    }

    /// Copies or, if not `keep`, renames a child of the node at `path`.
    pub fn copy(&mut self, path: &[String], from: &str, to: &str, keep: bool) {
        let Some(parent) = self.at_mut(path) else {
            return;
        };
        let Some(at) = parent.children.iter().position(|(n, _)| n == from) else {
            return;
        };
        let node = match keep {
            true => parent.children[at].1.clone(),
            false => parent.children.remove(at).1,
        };
        *parent.sorted_child(to) = node;
    }

    /// Adds everything in `other`; its values replace those of leaves that
    /// can only have one.
    pub fn merge(&mut self, schemas: &[Schema], other: &Node) {
        for s in schemas {
            let Some(theirs) = other.get(s.name) else {
                continue;
            };
            let ours = self.sorted_child(s.name);
            match s.kind {
                Kind::Node(children) => ours.merge(children, theirs),
                Kind::Tag(_, children) => {
                    for (name, node) in &theirs.children {
                        let instance = ours.sorted_child(name);
                        instance.merge(children, node);
                        instance.take_comment(node);
                    }
                }
                Kind::Leaf(_) => ours.children.clone_from(&theirs.children),
                Kind::Multi(_) => {
                    let new = theirs.children.iter();
                    let new: Vec<_> = new.filter(|(v, _)| ours.get(v).is_none()).collect();
                    ours.children.extend(new.into_iter().cloned());
                }
                Kind::Flag => {}
            }
            ours.take_comment(theirs);
        }
    }

    fn take_comment(&mut self, other: &Node) {
        if other.comment.is_some() {
            self.comment.clone_from(&other.comment);
        }
    }

    /// The child of this name, which is added if there is none. Containers are
    /// kept sorted, so that equal configurations compare equal.
    fn sorted_child(&mut self, name: &str) -> &mut Node {
        let at = match self.children.iter().position(|(n, _)| n == name) {
            Some(at) => at,
            None => {
                let before = |(n, _): &(String, Node)| natural(n, name) == Ordering::Less;
                let at = self.children.partition_point(before);
                self.children.insert(at, (name.into(), Node::default()));
                at
            }
        };
        &mut self.children[at].1
    }

    /// Creates the path of a settable `Walk`. False if it already exists.
    pub fn set(&mut self, w: &Walk) -> bool {
        if self.at(&w.path).is_some() {
            return false;
        }
        let mut node = self;
        for (i, name) in w.path.iter().enumerate() {
            let is_leaf_value = w.leaf.is_some() && i + 1 == w.path.len();
            if is_leaf_value && w.leaf == Some(LeafKind::Single) {
                node.children.clear();
            }
            if is_leaf_value {
                // values keep the order they were entered in
                node.children.push((name.clone(), Node::default()));
                break;
            }
            node = node.sorted_child(name);
        }
        true
    }

    /// Removes the path and the containers it leaves empty; an empty tag
    /// instance stays, because it is configuration in its own right.
    pub fn delete(&mut self, root: &'static [Schema], path: &[String]) -> bool {
        if path.is_empty() || self.at(path).is_none() {
            return false;
        }
        let mut len = path.len();
        loop {
            let (name, parent) = path[..len].split_last().expect("len > 0");
            let mut node = &mut *self;
            for p in parent {
                let at = node.children.iter().position(|(n, _)| n == p);
                node = &mut node.children[at.expect("the path exists")].1;
            }
            node.children.retain(|(n, _)| n != name);
            let words: Vec<&str> = parent.iter().map(String::as_str).collect();
            let tag_instance = matches!(walk(root, &words, false),
                Ok(w) if w.settable && matches!(w.next, Next::Children(_)));
            if parent.is_empty() || !node.is_empty() || tag_instance {
                return true;
            }
            len -= 1;
        }
    }
}

/// `eth2` before `eth10`.
pub fn natural(a: &str, b: &str) -> Ordering {
    fn key(s: &str) -> (&str, u64) {
        let head = s.trim_end_matches(|c: char| c.is_ascii_digit());
        (head, s[head.len()..].parse().unwrap_or(0))
    }
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

/// The node at `path`, words separated by spaces.
pub fn at<'a>(node: &'a Node, path: &str) -> Option<&'a Node> {
    path.split(' ').try_fold(node, |n, word| n.get(word))
}

/// Values of the leaf, or instances of the tag, at `path`.
pub fn values<'a>(node: &'a Node, path: &str) -> Vec<&'a str> {
    at(node, path).map_or(Vec::new(), |n| n.names().collect())
}

/// The value of the leaf at `path`.
pub fn value<'a>(node: &'a Node, path: &str) -> Option<&'a str> {
    at(node, path)?.names().next()
}

/// Instances of the tag at `path`.
pub fn instances<'a>(node: &'a Node, path: &str) -> Vec<(&'a str, &'a Node)> {
    let tag = at(node, path);
    tag.into_iter()
        .flat_map(|t| t.names().filter_map(move |name| Some((name, t.get(name)?))))
        .collect()
}
