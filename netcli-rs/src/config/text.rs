//! Textual forms of the tree: the `config.boot` format, `show` with change
//! markers, and `compare`.
use super::schema::{walk, Kind, LeafKind, Schema};
use super::tree::{natural, Node};

/// The role of a line in the block structure.
#[derive(PartialEq, Eq)]
enum Shape {
    Open,
    Comment,
    Close,
    Leaf,
}

/// A line of the configuration as text.
struct Line {
    /// ' ' unchanged, '+' added, '-' removed, '>' value replaced
    mark: char,
    level: usize,
    shape: Shape,
    text: String,
    /// The replaced value of a '>' line.
    old: Option<String>,
}

/// Quotes a value if it has special characters.
fn quote(value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-:/@+,".contains(c));
    if plain {
        value.to_string()
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Lines for both trees merged, with their differences marked.
fn diff(schemas: &[Schema], old: &Node, new: &Node, level: usize, out: &mut Vec<Line>) {
    for s in schemas {
        let (o, n) = (old.get(s.name), new.get(s.name));
        if o.is_none() && n.is_none() {
            continue;
        }
        let empty = Node::default();
        let (on, nn) = (o.unwrap_or(&empty), n.unwrap_or(&empty));
        comment(on, nn, level, out);
        let mut leaf = |mark, value: &str, old: Option<&str>| {
            let text = |v: &str| format!("{} {}", s.name, quote(v));
            out.push(Line {
                mark,
                level,
                shape: Shape::Leaf,
                text: text(value),
                old: old.map(text),
            })
        };
        match s.kind {
            Kind::Node(children) => block(s.name.into(), children, o, n, level, out),
            Kind::Tag(_, children) => {
                let mut names: Vec<&str> = on.names().chain(nn.names()).collect();
                names.sort_by(|a, b| natural(a, b));
                names.dedup();
                for name in names {
                    let title = format!("{} {}", s.name, quote(name));
                    let (o, n) = (on.get(name), nn.get(name));
                    comment(o.unwrap_or(&empty), n.unwrap_or(&empty), level, out);
                    block(title, children, o, n, level, out);
                }
            }
            Kind::Leaf(_) => match (on.names().next(), nn.names().next()) {
                (Some(a), Some(b)) if a != b => leaf('>', b, Some(a)),
                (_, Some(b)) => leaf(mark(o, n), b, None),
                (Some(a), None) => leaf('-', a, None),
                (None, None) => {}
            },
            Kind::Multi(_) => {
                // values that only changed places count as replaced
                let kept_old = on.names().filter(|v| nn.get(v).is_some());
                let kept_new = nn.names().filter(|v| on.get(v).is_some());
                let moved = !kept_old.eq(kept_new);
                for v in on.names().filter(|v| moved || nn.get(v).is_none()) {
                    leaf('-', v, None);
                }
                for v in nn.names() {
                    let kept = !moved && on.get(v).is_some();
                    leaf(if kept { ' ' } else { '+' }, v, None);
                }
            }
            Kind::Flag => out.push(Line {
                mark: mark(o, n),
                level,
                shape: Shape::Leaf,
                text: s.name.into(),
                old: None,
            }),
        }
    }
}

/// The comment of a node, on a line before it.
fn comment(old: &Node, new: &Node, level: usize, out: &mut Vec<Line>) {
    let text = |c: &str| format!("/* {c} */");
    let (mark, comment, old) = match (old.comment(), new.comment()) {
        (Some(a), Some(b)) if a != b => ('>', b, Some(text(a))),
        (Some(_), Some(b)) => (' ', b, None),
        (None, Some(b)) => ('+', b, None),
        (Some(a), None) => ('-', a, None),
        (None, None) => return,
    };
    out.push(Line {
        mark,
        level,
        shape: Shape::Comment,
        text: text(comment),
        old,
    });
}

/// The mark of a block.
fn mark(old: Option<&Node>, new: Option<&Node>) -> char {
    match (old, new) {
        (None, _) => '+',
        (_, None) => '-',
        _ => ' ',
    }
}

/// A container with everything inside it.
fn block(
    title: String,
    children: &[Schema],
    old: Option<&Node>,
    new: Option<&Node>,
    level: usize,
    out: &mut Vec<Line>,
) {
    let mark = mark(old, new);
    let line = |shape, text| Line {
        mark,
        level,
        shape,
        text,
        old: None,
    };
    let empty = Node::default();
    out.push(line(Shape::Open, title));
    diff(
        children,
        old.unwrap_or(&empty),
        new.unwrap_or(&empty),
        level + 1,
        out,
    );
    out.push(line(Shape::Close, "}".into()));
}

/// Appends an indented line.
fn put(out: &mut String, prefix: &str, level: usize, shape: &Shape, text: &str) {
    let open = if *shape == Shape::Open { " {" } else { "" };
    out.push_str(&format!("{prefix}{}{text}{open}\n", "    ".repeat(level)));
}

/// The `config.boot` form.
pub fn to_text(schemas: &[Schema], tree: &Node) -> String {
    let (mut lines, mut out) = (Vec::new(), String::new());
    diff(schemas, tree, tree, 0, &mut lines);
    for l in &lines {
        put(&mut out, "", l.level, &l.shape, &l.text);
    }
    out
}

/// `show` in configuration mode: the new tree, changes marked in column one.
pub fn show(schemas: &[Schema], old: &Node, new: &Node) -> String {
    let (mut lines, mut out) = (Vec::new(), String::new());
    diff(schemas, old, new, 0, &mut lines);
    for l in &lines {
        put(&mut out, &l.mark.to_string(), l.level, &l.shape, &l.text);
    }
    out
}

/// Only the changes, grouped by the container they are in.
pub fn compare(schemas: &[Schema], old: &Node, new: &Node) -> String {
    let (mut lines, mut out) = (Vec::new(), String::new());
    diff(schemas, old, new, 0, &mut lines);
    let mut stack: Vec<&str> = Vec::new();
    let mut announced = None;
    // a changed comment needs the node that it belongs to
    let mut described = false;
    for l in &lines {
        if std::mem::take(&mut described) && l.mark == ' ' {
            let inside = if l.shape == Shape::Open {
                " { ... }"
            } else {
                ""
            };
            let text = format!("{}{inside}", l.text);
            put(&mut out, "  ", l.level - stack.len(), &Shape::Leaf, &text);
        }
        match (l.mark, &l.shape) {
            (' ', Shape::Open) => stack.push(&l.text),
            (' ', Shape::Close) => {
                stack.pop();
            }
            (' ', Shape::Leaf | Shape::Comment) => {}
            _ => {
                let place = stack.join(" ");
                if announced.as_ref() != Some(&place) {
                    out.push_str(&format!("{}\n", edit_banner(&place)));
                    announced = Some(place);
                }
                described = l.shape == Shape::Comment;
                let level = l.level - stack.len();
                if let Some(old) = &l.old {
                    put(&mut out, "- ", level, &l.shape, old);
                    put(&mut out, "+ ", level, &l.shape, &l.text);
                } else {
                    put(&mut out, &format!("{} ", l.mark), level, &l.shape, &l.text);
                }
            }
        }
    }
    out
}

pub fn edit_banner(place: &str) -> String {
    if place.is_empty() {
        "[edit]".to_string()
    } else {
        format!("[edit {place}]")
    }
}

/// Reads the `config.boot` form. Everything is checked against the schema;
/// errors name the line.
pub fn from_text(schemas: &'static [Schema], text: &str) -> Result<Node, String> {
    let mut tree = Node::default();
    let mut stack: Vec<Vec<String>> = Vec::new();
    // the comment being read, and those read with the nodes they belong to
    let mut open_comment: Option<String> = None;
    let mut comment: Option<String> = None;
    let mut comments: Vec<(Vec<String>, String)> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let err = |msg: String| format!("line {}: {msg}", i + 1);
        let line = raw.trim();
        // comments stand on lines of their own, before their node
        let start = line.strip_prefix("/*");
        if open_comment.is_some() || start.is_some() {
            let text = start.unwrap_or(line);
            let last = text.strip_suffix("*/");
            let mut so_far = open_comment.take().unwrap_or_default();
            so_far = format!("{so_far} {}", last.unwrap_or(text).trim());
            match last {
                Some(_) => {
                    let all = format!("{} {}", comment.unwrap_or_default(), so_far.trim());
                    comment = Some(all.trim().to_string());
                }
                None => open_comment = Some(so_far),
            }
            continue;
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if line == "}" {
            comment = None;
            stack.pop().ok_or_else(|| err("unexpected '}'".into()))?;
            continue;
        }
        let (body, open) = match line.strip_suffix('{') {
            Some(body) if body.ends_with(' ') => (body, true),
            _ => (line, false),
        };
        let words = split(body).map_err(err)?;
        let path: Vec<&str> = stack
            .iter()
            .flatten()
            .chain(&words)
            .map(String::as_str)
            .collect();
        let w = walk(schemas, &path, false).map_err(|e| err(e.to_string()))?;
        if open == matches!(w.next, super::schema::Next::Children(_)) && (open || w.settable) {
            if w.leaf == Some(LeafKind::Single) && tree.at(&w.path[..w.path.len() - 1]).is_some() {
                return Err(err(format!("[{}] is set twice", path.join(" "))));
            }
            if w.settable {
                tree.set(&w);
            }
            if let Some(text) = comment.take() {
                let value = usize::from(w.leaf.is_some());
                comments.push((w.path[..w.path.len() - value].to_vec(), text));
            }
        } else {
            return Err(err(format!(
                "[{}] is incomplete or misplaced",
                path.join(" ")
            )));
        }
        if open {
            stack.push(words);
        }
    }
    if open_comment.is_some() || !stack.is_empty() {
        return Err("unexpected end of file".into());
    }
    for (path, text) in comments {
        tree.set_comment(&path, &text);
    }
    Ok(tree)
}

/// Words of one line; `"..."` with `\"` and `\\` escapes is one word.
fn split(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut word = String::new();
        if c == '"' {
            chars.next();
            loop {
                match chars.next() {
                    Some('"') => break,
                    Some('\\') => word.extend(chars.next()),
                    Some(c) => word.push(c),
                    None => return Err("unterminated quote".into()),
                }
            }
            if chars.peek().is_some_and(|c| !c.is_whitespace()) {
                return Err("text directly after a quoted value".into());
            }
        } else {
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                word.push(c);
            }
        }
        words.push(word);
    }
    Ok(words)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::commands::{diff_commands, to_commands};
    use super::*;
    use crate::features::REGISTRY;

    pub fn tree(paths: &[&[&str]]) -> Node {
        let mut t = Node::default();
        for p in paths {
            let w = walk(REGISTRY.parts.tree, p, false).unwrap();
            assert!(w.settable, "{p:?}");
            t.set(&w);
        }
        t
    }

    pub const ETH0: &[&str] = &["interfaces", "ethernet", "eth0", "address", "10.0.0.1/24"];
    pub const HOST: &[&str] = &["system", "host-name", "r1"];

    #[test]
    fn text_form_and_insertion_order_independence() {
        let a = tree(&[&["interfaces", "ethernet", "eth10"], ETH0, HOST]);
        let b = tree(&[HOST, ETH0, &["interfaces", "ethernet", "eth10"]]);
        assert_eq!(a, b);
        assert_eq!(
            to_text(REGISTRY.parts.tree, &a),
            "interfaces {\n    ethernet eth0 {\n        address 10.0.0.1/24\n    }\n    \
             ethernet eth10 {\n    }\n}\nsystem {\n    host-name r1\n}\n"
        );
    }

    #[test]
    fn nasty_values_survive_the_file_and_the_set_commands() {
        for v in [
            "it's \"q\"",
            "a\\",
            "\\\"",
            "{",
            "x {",
            "}",
            "/* no */",
            "//x",
            "Ü  y",
            "?",
        ] {
            let t = tree(&[&["interfaces", "ethernet", "eth0", "description", v]]);
            assert_eq!(
                from_text(REGISTRY.parts.tree, &to_text(REGISTRY.parts.tree, &t)).as_ref(),
                Ok(&t),
                "{v}"
            );
            let mut again = Node::default();
            for line in to_commands(REGISTRY.parts.tree, &t).lines() {
                let words = crate::cli::tokenize::tokenize(line);
                let words: Vec<&str> = words[1..].iter().map(String::as_str).collect();
                again.set(&walk(REGISTRY.parts.tree, &words, false).unwrap());
            }
            assert_eq!(again, t, "{v}");
        }
    }

    #[test]
    fn multi_values_keep_their_order() {
        let ns = |v| ["system", "name-server", v];
        let (a, b) = (ns("9.9.9.9"), ns("1.1.1.1"));
        let t = tree(&[&a, &b]);
        assert_eq!(
            from_text(REGISTRY.parts.tree, &to_text(REGISTRY.parts.tree, &t)).as_ref(),
            Ok(&t)
        );
        let swapped = tree(&[&b, &a]);
        assert!(
            !compare(REGISTRY.parts.tree, &t, &swapped).is_empty(),
            "order is a change"
        );
    }

    #[test]
    fn comments_belong_to_the_next_node() {
        let text =
            "/* a\n b */\n\n// Release version\nsystem {\n    /* c */\n    host-name \"r1\"\n}\n";
        let read = from_text(REGISTRY.parts.tree, text).unwrap();
        let mut expected = tree(&[HOST]);
        let path = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert!(expected.set_comment(&path(&["system"]), "a b"));
        assert!(expected.set_comment(&path(&["system", "host-name"]), "c"));
        assert_eq!(read, expected);
        let written = "/* a b */\nsystem {\n    /* c */\n    host-name r1\n}\n";
        assert_eq!(to_text(REGISTRY.parts.tree, &read), written);
        assert_eq!(
            to_commands(REGISTRY.parts.tree, &read),
            "set system host-name 'r1'\ncomment system host-name 'c'\ncomment system 'a b'\n"
        );
        // a comment is a change of its own
        assert_eq!(
            compare(REGISTRY.parts.tree, &tree(&[HOST]), &read),
            "[edit]\n+ /* a b */\n  system { ... }\n[edit system]\n+ /* c */\n  host-name r1\n"
        );
        assert_eq!(
            diff_commands(REGISTRY.parts.tree, &read, &tree(&[HOST])),
            "comment system host-name ''\ncomment system ''\n"
        );
    }

    #[test]
    fn several_comments_become_one_and_lost_ones_are_dropped() {
        let text = "/* a */\n/* b */\nsystem {\n    host-name r1\n    /* nothing below */\n}\n";
        let read = from_text(REGISTRY.parts.tree, text).unwrap();
        assert_eq!(
            to_text(REGISTRY.parts.tree, &read),
            "/* a b */\nsystem {\n    host-name r1\n}\n"
        );
    }

    #[test]
    fn broken_files_are_refused_with_a_line_number() {
        for (text, line) in [
            ("#!/bin/sh\n", "line 1"),
            ("system {\n    host-name -x\n}\n", "line 2"),
            ("system {\n    host-name a\n    host-name b\n}\n", "line 3"),
            ("system {\n    host-name\n}\n", "line 2"),
            ("system {\n    host-name \"a\n}\n", "line 2"),
            ("sys {\n}\n", "line 1"),
            ("system\n", "line 1"),
            ("interfaces {\n    ethernet {\n", "line 2"),
            ("}\n", "line 1"),
            ("system {\n", "end of file"),
            ("/* x\n", "end of file"),
        ] {
            let e = from_text(REGISTRY.parts.tree, text).unwrap_err();
            assert!(e.contains(line), "{text:?}: {e}");
        }
    }

    #[test]
    fn show_and_compare_mark_changes() {
        let old = tree(&[HOST, ETH0]);
        let new = tree(&[
            &["system", "host-name", "r2"],
            &["interfaces", "ethernet", "eth0", "disable"],
            &["interfaces", "ethernet", "eth1", "mtu", "1400"],
        ]);
        assert_eq!(
            show(REGISTRY.parts.tree, &old, &new),
            " interfaces {\n     ethernet eth0 {\n-        address 10.0.0.1/24\n+        disable\n     }\n\
             +    ethernet eth1 {\n+        mtu 1400\n+    }\n }\n system {\n>    host-name r2\n }\n"
        );
        assert_eq!(
            compare(REGISTRY.parts.tree, &old, &new),
            "[edit interfaces ethernet eth0]\n- address 10.0.0.1/24\n+ disable\n[edit interfaces]\n\
             + ethernet eth1 {\n+     mtu 1400\n+ }\n[edit system]\n- host-name r1\n+ host-name r2\n"
        );
        assert_eq!(compare(REGISTRY.parts.tree, &old, &old), "");
    }

    #[test]
    fn delete_prunes_containers_but_keeps_tag_instances() {
        let path = |p: &[&str]| walk(REGISTRY.parts.tree, p, false).unwrap().path;
        let mut t = tree(&[ETH0, HOST]);
        assert!(t.delete(REGISTRY.parts.tree, &path(ETH0)));
        assert_eq!(t, tree(&[&ETH0[..3], HOST]));
        assert!(!t.delete(REGISTRY.parts.tree, &path(ETH0)));
        assert!(t.delete(REGISTRY.parts.tree, &path(&ETH0[..3])));
        assert_eq!(t, tree(&[HOST]));
        assert!(t.delete(REGISTRY.parts.tree, &path(&["system", "host-name"])));
        assert!(t.is_empty());
    }
}
