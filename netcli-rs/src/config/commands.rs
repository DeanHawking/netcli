//! A tree, or the way from one to another, as `set` and `delete` commands.
use super::schema::{Kind, Schema};
use super::tree::Node;

/// The commands that recreate the tree. Values are quoted so that this CLI's
/// own tokenizer reads them back unchanged.
pub fn to_commands(schemas: &[Schema], tree: &Node) -> String {
    diff_commands(schemas, &Node::default(), tree)
}

/// The commands that turn `old` into `new`.
pub fn diff_commands(schemas: &[Schema], old: &Node, new: &Node) -> String {
    let mut found = Commands::default();
    found.compare(schemas, old, new, "");
    // a value must be gone before others come in its place
    found.delete + &found.set
}

/// Commands to go from one tree to another.
#[derive(Default)]
struct Commands {
    delete: String,
    set: String,
}

impl Commands {
    fn compare(&mut self, schemas: &[Schema], old: &Node, new: &Node, prefix: &str) {
        let single = |v: &str| format!("'{}'", v.replace('\'', "'\"'\"'"));
        let empty = Node::default();
        for s in schemas {
            let here = format!("{prefix} {}", s.name);
            let (o, n) = match (old.get(s.name), new.get(s.name)) {
                (Some(_), None) => {
                    self.delete.push_str(&format!("delete{here}\n"));
                    continue;
                }
                (_, None) => continue,
                (o, Some(n)) => (o.unwrap_or(&empty), n),
            };
            match s.kind {
                Kind::Node(children) => self.compare(children, o, n, &here),
                Kind::Tag(_, children) => {
                    for name in o.names().filter(|name| n.get(name).is_none()) {
                        self.delete.push_str(&format!("delete{here} {name}\n"));
                    }
                    for name in n.names() {
                        let here = format!("{here} {name}");
                        let (was, is) = (o.get(name), n.get(name).unwrap_or(&empty));
                        if was.is_none() && is.is_empty() {
                            self.set.push_str(&format!("set{here}\n"));
                        }
                        let was = was.unwrap_or(&empty);
                        self.compare(children, was, is, &here);
                        self.comment(was, is, &here);
                    }
                }
                Kind::Leaf(_) | Kind::Multi(_) => {
                    // the order counts, and new values go to the end
                    let kept = o.names().filter(|v| n.get(v).is_some());
                    let in_place = kept.eq(n.names().take_while(|v| o.get(v).is_some()));
                    let replaced = matches!(s.kind, Kind::Leaf(_));
                    for v in o.names() {
                        if !replaced && (!in_place || n.get(v).is_none()) {
                            let v = single(v);
                            self.delete.push_str(&format!("delete{here} {v}\n"));
                        }
                    }
                    for v in n.names() {
                        if !in_place || o.get(v).is_none() {
                            self.set.push_str(&format!("set{here} {}\n", single(v)));
                        }
                    }
                }
                Kind::Flag if old.get(s.name).is_none() => {
                    self.set.push_str(&format!("set{here}\n"));
                }
                Kind::Flag => {}
            }
            if !matches!(s.kind, Kind::Tag(..)) {
                self.comment(o, n, &here);
            }
        }
    }

    fn comment(&mut self, old: &Node, new: &Node, here: &str) {
        if old.comment() != new.comment() {
            let text = new.comment().unwrap_or("").replace('\'', "'\"'\"'");
            self.set.push_str(&format!("comment{here} '{text}'\n"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::text::tests::{tree, ETH0, HOST};
    use super::*;
    use crate::cli::tokenize::tokenize;
    use crate::config::schema::walk;
    use crate::features::REGISTRY;

    /// Every step of the way is a command, and they lead to the other tree.
    #[test]
    fn commands_turn_one_tree_into_another() {
        let dns = |servers: &[&'static str]| {
            let paths: Vec<Vec<&str>> = servers
                .iter()
                .map(|s| vec!["system", "name-server", s])
                .collect();
            tree(&paths.iter().map(Vec::as_slice).collect::<Vec<_>>())
        };
        let mut rich = Node::default();
        for line in include_str!("../apply/tests/rich.txt").lines() {
            let words = tokenize(line);
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            if let ["set", path @ ..] = &words[..] {
                rich.set(&walk(REGISTRY.parts.tree, path, false).unwrap());
            }
        }
        assert!(!rich.is_empty());
        let trees = [
            Node::default(),
            tree(&[ETH0, HOST]),
            tree(&[&["interfaces", "ethernet", "eth0"]]),
            tree(&[&["interfaces", "ethernet", "eth0", "description", "it's"]]),
            dns(&["1.1.1.1", "8.8.8.8"]),
            dns(&["8.8.8.8", "1.1.1.1"]),
            dns(&["1.1.1.1", "9.9.9.9"]),
            rich,
        ];
        for old in &trees {
            for new in &trees {
                let commands = diff_commands(REGISTRY.parts.tree, old, new);
                let mut t = old.clone();
                for line in commands.lines() {
                    let words = tokenize(line);
                    let words: Vec<&str> = words.iter().map(String::as_str).collect();
                    let w = walk(REGISTRY.parts.tree, &words[1..], false).unwrap();
                    let changed = match words[0] {
                        "set" => t.set(&w),
                        _ => t.delete(REGISTRY.parts.tree, &w.path),
                    };
                    assert!(changed, "{line} in\n{commands}");
                }
                assert_eq!(&t, new, "{commands}");
            }
        }
        assert_eq!(
            diff_commands(REGISTRY.parts.tree, &trees[1], &trees[3]),
            "delete interfaces ethernet eth0 address\ndelete system\n\
             set interfaces ethernet eth0 description 'it'\"'\"'s'\n"
        );
    }
}
