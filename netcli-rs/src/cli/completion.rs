//! What Tab and `?` offer, from the same descriptions that the parser uses.
use super::command::{Command, CommandRegistry, Mode, Rest, Token};
use super::options::{self, Options};
use super::parser::fitting;
use crate::config::interfaces::configured;
use crate::config::param::ParamType;
use crate::config::schema::{walk, Kind, Next, Schema, Walk};
use crate::config::tree::Node;
use crate::system::runner::Env;

/// Something that may come next on the line.
#[derive(Debug, PartialEq, Clone)]
pub struct Entry {
    /// The word itself, or a `<placeholder>`.
    pub label: String,
    pub help: String,
    /// False for placeholders, which Tab cannot insert.
    pub insertable: bool,
}

impl Entry {
    /// A label in angle brackets is a placeholder.
    pub fn new(label: &str, help: &str) -> Entry {
        Entry {
            label: label.into(),
            help: help.into(),
            insertable: !label.starts_with('<'),
        }
    }
}

/// Where the user is in the configuration tree.
pub struct Place<'a> {
    pub mode: Mode,
    pub candidate: &'a Node,
    pub level: &'a [String],
    /// For names of things that exist.
    pub env: &'a Env,
}

/// Given the words before the one being typed, everything that could legally
/// come next.
pub fn next_entries(registry: &CommandRegistry, place: &Place, words: &[&str]) -> Vec<Entry> {
    let mut out = Vec::new();
    let commands = fitting(registry, place.mode, words).unwrap_or_default();
    // a word that only leads to one command is described by it
    let next = |c: &Command| match c.tokens.get(words.len()) {
        Some(Token::Literal(word)) => Some(*word),
        _ => None,
    };
    let is_only = |word| commands.iter().filter(|c| next(c) == Some(word)).count() == 1;
    for cmd in &commands {
        let last = cmd.tokens.len() - 1;
        if let Token::Rest(rest) = cmd.tokens[last] {
            if words.len() >= last {
                for e in rest_entries(registry, place, rest, &words[last..]) {
                    add(&mut out, e);
                }
                continue;
            }
        }
        if words.len() > last {
            continue;
        }
        // `set` is described by its own help although an argument must follow
        let complete = words.len() == last
            || (words.len() + 1 == last && !matches!(cmd.tokens[last], Token::Literal(_)));
        match &cmd.tokens[words.len()] {
            Token::Literal(word) => {
                let help = if complete || is_only(*word) {
                    cmd.help
                } else {
                    "..."
                };
                add(&mut out, Entry::new(word, help));
            }
            Token::Param { ty, .. } => {
                for entry in param_entries(place, *ty) {
                    add(&mut out, entry);
                }
            }
            Token::Rest(_) => {}
        }
    }
    out
}

/// Whether `comment` works there: not on values, and not on all instances of
/// a tag together.
pub fn is_commentable(w: &Walk) -> bool {
    let all = matches!(w.next, Next::Value(s, _) if matches!(s.kind, Kind::Tag(..)));
    !w.path.is_empty() && w.leaf.is_none() && !all
}

/// What a parameter can be, with the interfaces and other things there are.
fn param_entries(place: &Place, ty: ParamType) -> Vec<Entry> {
    let names = existing_interfaces(place, ty);
    let interfaces = names.iter().map(|i| Entry::new(i, "Configured interface"));
    let others = match ty {
        ParamType::Custom(custom) => custom.names.map(|names| names(place.env, place.candidate)),
        _ => None,
    };
    let others = others.into_iter().flatten();
    let others = others.map(|n| Entry::new(&n, "Existing one"));
    value_entries(ty).chain(interfaces).chain(others).collect()
}

/// The interfaces of the configuration that fit the type of a parameter.
fn existing_interfaces(place: &Place, ty: ParamType) -> Vec<String> {
    let is_interface = matches!(
        ty,
        ParamType::EthernetName
            | ParamType::BridgeName
            | ParamType::PppoeName
            | ParamType::WireguardName
            | ParamType::WirelessName
            | ParamType::InterfaceName
    );
    if !is_interface {
        return Vec::new();
    }
    let names = configured(place.candidate).into_keys();
    names.filter(|name| ty.matches(name)).collect()
}

/// One entry per label; a real description replaces "...".
fn add(out: &mut Vec<Entry>, new: Entry) {
    match out.iter_mut().find(|e| e.label == new.label) {
        Some(old) if old.help == "..." => *old = new,
        Some(_) => {}
        None => out.push(new),
    }
}

fn value_entries(ty: ParamType) -> impl Iterator<Item = Entry> {
    let help = ty.help().iter();
    help.map(|(label, help)| Entry::new(label, help))
}

/// What may continue the free part of a command.
fn rest_entries(
    registry: &CommandRegistry,
    place: &Place,
    rest: Rest,
    words: &[&str],
) -> Vec<Entry> {
    match rest {
        Rest::Options(options) => option_entries(place, options, words),
        Rest::Operational => operational_entries(registry, place, words),
        Rest::Copy => copy_entries(registry, place, words),
        _ => path_entries(registry, place, rest, words),
    }
}

/// The next option, or the value of the last one.
fn option_entries(place: &Place, program: Options, words: &[&str]) -> Vec<Entry> {
    match program.next(words) {
        options::Next::Options(left) => {
            let left = left.iter();
            left.map(|c| Entry::new(c.name, c.help)).collect()
        }
        options::Next::Value(ty) => param_entries(place, ty),
    }
}

/// What may follow `run`.
fn operational_entries(registry: &CommandRegistry, place: &Place, words: &[&str]) -> Vec<Entry> {
    let place = Place {
        mode: Mode::Operational,
        ..*place
    };
    let mut entries = next_entries(registry, &place, words);
    if words.is_empty() {
        let refused: Vec<Token> = registry
            .of(Mode::Operational)
            .iter()
            .filter(|c| c.action.is_about_the_session())
            .map(|c| c.tokens[0])
            .collect();
        entries.retain(|e| {
            !refused
                .iter()
                .any(|t| matches!(t, Token::Literal(l) if *l == e.label))
        });
    }
    entries
}

/// `<tag> <name> to <tag> <new name>`
fn copy_entries(registry: &CommandRegistry, place: &Place, words: &[&str]) -> Vec<Entry> {
    match words {
        [] | [_] => path_entries(registry, place, Rest::Copy, words),
        [_, _] => vec![Entry::new("to", "Set destination")],
        [tag, _, to] if "to".starts_with(to) => {
            // it has to be the same as before
            let mut same = path_entries(registry, place, Rest::ExistingPath, &[]);
            same.retain(|e| e.label.starts_with(tag));
            same
        }
        [_, _, _, tag] => path_entries(registry, place, Rest::NewPath, &[tag]),
        _ => Vec::new(),
    }
}

/// What may follow a path of the configuration.
fn path_entries(
    registry: &CommandRegistry,
    place: &Place,
    rest: Rest,
    words: &[&str],
) -> Vec<Entry> {
    let mut out = Vec::new();
    let level = place.level.iter().map(String::as_str);
    // the level is canonical, so only the typed words may need expansion
    let all: Vec<&str> = level.chain(words.iter().copied()).collect();
    let Ok(w) = walk(registry.config_tree, &all, true) else {
        return out;
    };
    let node = place.candidate.at(&w.path);
    let existing = |name: &str| node.is_some_and(|n| n.get(name).is_some());
    let is_tag = |s: &Schema| matches!(s.kind, Kind::Tag(..));
    if matches!(rest, Rest::Comment) && node.is_some() && is_commentable(&w) {
        out.push(Entry::new("<text>", "Comment, quoted; '' removes it"));
    }
    match w.next {
        Next::Children(children) => {
            let fits = |s: &&Schema| match rest {
                Rest::NewPath => true,
                Rest::Copy => existing(s.name) && is_tag(s),
                _ => existing(s.name),
            };
            let children = children.iter().filter(fits);
            out.extend(children.map(|s| Entry::new(s.name, s.help)));
        }
        // values themselves have no comments
        Next::Value(schema, _) if matches!(rest, Rest::Comment) && !is_tag(schema) => {}
        Next::Value(schema, ty) => {
            if matches!(rest, Rest::NewPath) {
                out.extend(param_entries(place, ty));
            }
            for name in node.into_iter().flat_map(Node::names) {
                let entry = Entry {
                    // a value that needs quotes cannot be inserted as is
                    insertable: ParamType::Word.matches(&name.replace('/', "")),
                    ..Entry::new(name, schema.help)
                };
                add(&mut out, entry);
            }
        }
        Next::End => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::REGISTRY;

    fn labels(mode: Mode, level: &[&str], words: &[&str]) -> Vec<String> {
        let mut candidate = Node::default();
        let path = ["interfaces", "ethernet", "eth0", "address", "10.0.0.1/24"];
        candidate.set(&walk(REGISTRY.commands.config_tree, &path, false).unwrap());
        let level: Vec<String> = level.iter().map(|s| s.to_string()).collect();
        let place = Place {
            mode,
            candidate: &candidate,
            level: &level,
            env: &Env::default(),
        };
        next_entries(&REGISTRY.commands, &place, words)
            .into_iter()
            .map(|e| e.label)
            .collect()
    }
    use Mode::{Configuration as C, Operational as O};

    #[test]
    fn operational_words() {
        assert_eq!(
            labels(O, &[], &["show"]),
            [
                "arp",
                "configuration",
                "conntrack",
                "date",
                "dhcp",
                "dhcpv6",
                "firewall",
                "interfaces",
                "ip",
                "ipv6",
                "log",
                "nat",
                "system",
                "version"
            ]
        );
        assert_eq!(
            labels(O, &[], &["show", "interfa", "ethernet"]),
            ["detail", "<ethN>", "eth0"]
        );
        let traffic = ["monitor", "traffic", "interface", "eth0", "save"];
        assert_eq!(labels(O, &[], &traffic), ["<file>"]);
        assert_eq!(
            labels(O, &[], &["ping"]),
            ["<x.x.x.x>", "<h:h:h:h:h:h:h:h>", "<name>"]
        );
        assert!(labels(O, &[], &["show", "log"]).is_empty());
    }

    #[test]
    fn set_offers_the_schema_and_delete_only_what_exists() {
        assert_eq!(
            labels(C, &[], &["set"]),
            [
                "firewall",
                "interfaces",
                "nat",
                "protocols",
                "service",
                "system"
            ]
        );
        assert_eq!(labels(C, &[], &["delete"]), ["interfaces"]);
        assert_eq!(labels(C, &[], &["show"]), ["interfaces"]);
        assert_eq!(labels(C, &[], &["set", "int", "eth"]), ["<ethN>", "eth0"]);
        assert_eq!(
            labels(C, &[], &["delete", "interfaces", "ethernet"]),
            ["eth0"]
        );
        assert_eq!(
            labels(C, &["interfaces", "ethernet", "eth0"], &["set", "address"]),
            [
                "<x.x.x.x/x>",
                "<h:h:h:h:h:h:h:h/h>",
                "dhcp",
                "dhcpv6",
                "10.0.0.1/24"
            ]
        );
        assert!(labels(C, &[], &["set", "nonsense"]).is_empty());
    }

    #[test]
    fn copy_offers_tags_and_the_same_one_again() {
        let at = |level: &[&str], words: &[&str]| labels(C, level, words);
        assert_eq!(at(&[], &["copy"]), [""; 0]);
        let level = ["interfaces"];
        assert_eq!(at(&level, &["copy"]), ["ethernet"]);
        assert_eq!(at(&level, &["copy", "ethernet"]), ["eth0"]);
        assert_eq!(at(&level, &["copy", "ethernet", "eth0"]), ["to"]);
        let to = ["rename", "eth", "eth0", "to", "ethernet"];
        assert_eq!(at(&level, &to[..4]), ["ethernet"]);
        assert_eq!(at(&level, &to), ["<ethN>", "eth0"]);
    }

    #[test]
    fn comment_offers_a_text_where_it_is_allowed() {
        let at = |words: &[&str]| labels(C, &[], words);
        assert_eq!(at(&["comment"]), ["interfaces"]);
        let path = ["comment", "interfaces", "ethernet", "eth0", "address"];
        assert_eq!(at(&path[..2]), ["<text>", "ethernet"]);
        assert_eq!(at(&path[..3]), ["eth0"]);
        assert_eq!(at(&path), ["<text>"]);
    }

    #[test]
    fn run_offers_operational_commands_except_session_ones() {
        let mut words = labels(C, &[], &["run"]);
        // of the features
        words.retain(|w| !["add", "delete", "rename", "set"].contains(&w.as_str()));
        assert_eq!(
            words,
            [
                "ash",
                "connect",
                "disconnect",
                "generate",
                "monitor",
                "nslookup",
                "ping",
                "poweroff",
                "reboot",
                "release",
                "renew",
                "reset",
                "restart",
                "scp",
                "show",
                "ssh",
                "top",
                "traceroute",
                "wget"
            ]
        );
        let mut words = labels(C, &[], &["run", "show", "system"]);
        words.retain(|w| w != "image");
        assert_eq!(
            words,
            [
                "commit",
                "connections",
                "json",
                "processes",
                "storage",
                "wireless"
            ]
        );
    }

    #[test]
    fn every_top_level_word_is_described() {
        let place = Place {
            mode: C,
            candidate: &Node::default(),
            level: &[],
            env: &Env::default(),
        };
        let entries = next_entries(&REGISTRY.commands, &place, &[]);
        assert!(entries.iter().all(|e| e.help != "..."), "{entries:?}");
    }
}
