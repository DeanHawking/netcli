//! What a configuration tree may have. The nodes are declared in
//! `tree.rs` of each feature; `walk` finds the way through them.
use super::param::ParamType;

/// A node that the configuration may have.
#[derive(Clone, Copy)]
pub struct Schema {
    pub name: &'static str,
    pub help: &'static str,
    pub kind: Kind,
}

#[derive(Clone, Copy)]
pub enum Kind {
    /// Fixed container, e.g. `system`.
    Node(&'static [Schema]),
    /// Container with user-named instances, e.g. `ethernet eth0`.
    Tag(ParamType, &'static [Schema]),
    /// One value; setting it again replaces the old one.
    Leaf(ParamType),
    /// Any number of values, kept in the order they were entered.
    Multi(ParamType),
    /// Present or absent, e.g. `disable`.
    Flag,
}

/// A container.
pub const fn node(name: &'static str, help: &'static str, children: &'static [Schema]) -> Schema {
    let kind = Kind::Node(children);
    Schema { name, help, kind }
}

/// A container with a name that the user gives, such as `ethernet eth0`.
pub const fn tag(
    name: &'static str,
    help: &'static str,
    ty: ParamType,
    children: &'static [Schema],
) -> Schema {
    let kind = Kind::Tag(ty, children);
    Schema { name, help, kind }
}

/// One value.
pub const fn leaf(name: &'static str, help: &'static str, ty: ParamType) -> Schema {
    let kind = Kind::Leaf(ty);
    Schema { name, help, kind }
}

/// Any number of values.
pub const fn multi(name: &'static str, help: &'static str, ty: ParamType) -> Schema {
    let kind = Kind::Multi(ty);
    Schema { name, help, kind }
}

/// Present or absent.
pub const fn flag(name: &'static str, help: &'static str) -> Schema {
    let kind = Kind::Flag;
    Schema { name, help, kind }
}

/// One tree out of those of several features. Containers of the same name become
/// one, everything else can only be in one of them. The result is as good as a
/// constant: it is made once and never freed.
pub fn merged(trees: &[&'static [Schema]]) -> &'static [Schema] {
    let trees: Vec<_> = trees.iter().copied().filter(|t| !t.is_empty()).collect();
    if let [one] = trees[..] {
        return one;
    }
    let mut all: Vec<Schema> = Vec::new();
    for new in trees.into_iter().flatten() {
        let Some(old) = all.iter_mut().find(|s| s.name == new.name) else {
            all.push(*new);
            continue;
        };
        old.kind = match (old.kind, new.kind) {
            (Kind::Node(a), Kind::Node(b)) => Kind::Node(merged(&[a, b])),
            (Kind::Tag(ty, a), Kind::Tag(_, b)) => Kind::Tag(ty, merged(&[a, b])),
            _ => panic!("two features have the setting '{}'", new.name),
        };
    }
    all.sort_by_key(|s| s.name);
    all.leak()
}

/// What may follow the words walked so far.
#[derive(Clone, Copy)]
pub enum Next {
    Children(&'static [Schema]),
    /// The name of a tag instance or the value of a leaf.
    Value(&'static Schema, ParamType),
    End,
}

/// Where a path leads.
pub struct Walk {
    /// Canonical words: abbreviations are expanded.
    pub path: Vec<String>,
    pub next: Next,
    /// The path names something `set` can create: a tag instance, a leaf value or a flag.
    pub settable: bool,
    /// The last word is the value of a single- or multi-value leaf.
    pub leaf: Option<LeafKind>,
}

/// How many values a leaf holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeafKind {
    Single,
    Multi,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PathError {
    NotValid(String),
    Ambiguous {
        given: String,
        candidates: Vec<String>,
    },
    BadValue {
        given: String,
        name: String,
    },
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            PathError::NotValid(path) => write!(f, "Configuration path: [{path}] is not valid"),
            PathError::Ambiguous { given, candidates } => {
                write!(f, "Ambiguous word '{given}': {}", candidates.join(", "))
            }
            PathError::BadValue { given, name } => write!(f, "Invalid value for '{name}': {given}"),
        }
    }
}

/// Follows `words` from the root. With `expand`, unambiguous abbreviations of
/// keywords are accepted (typed input); without it only exact ones (files).
pub fn walk(root: &'static [Schema], words: &[&str], expand: bool) -> Result<Walk, PathError> {
    let mut w = Walk {
        path: Vec::new(),
        next: Next::Children(root),
        settable: false,
        leaf: None,
    };
    for (i, word) in words.iter().enumerate() {
        match w.next {
            Next::Children(children) => {
                let schema = find(children, word, expand, &words[..=i])?;
                w.path.push(schema.name.to_string());
                w.settable = matches!(schema.kind, Kind::Flag);
                w.next = match schema.kind {
                    Kind::Node(children) => Next::Children(children),
                    Kind::Tag(ty, _) | Kind::Leaf(ty) | Kind::Multi(ty) => Next::Value(schema, ty),
                    Kind::Flag => Next::End,
                };
            }
            Next::Value(schema, ty) => {
                if !ty.matches(word) {
                    return Err(PathError::BadValue {
                        given: word.to_string(),
                        name: schema.name.to_string(),
                    });
                }
                w.path.push(word.to_string());
                w.settable = true;
                w.next = Next::End;
                match schema.kind {
                    Kind::Tag(_, children) => w.next = Next::Children(children),
                    Kind::Multi(_) => w.leaf = Some(LeafKind::Multi),
                    _ => w.leaf = Some(LeafKind::Single),
                }
            }
            Next::End => return Err(PathError::NotValid(words.join(" "))),
        }
    }
    Ok(w)
}

/// The child with this name or, if `expand`, this unique beginning.
fn find(
    children: &'static [Schema],
    word: &str,
    expand: bool,
    so_far: &[&str],
) -> Result<&'static Schema, PathError> {
    if let Some(exact) = children.iter().find(|s| s.name == word) {
        return Ok(exact);
    }
    let found: Vec<&'static Schema> = children
        .iter()
        .filter(|s| expand && !word.is_empty() && s.name.starts_with(word))
        .collect();
    match found[..] {
        [one] => Ok(one),
        [] => Err(PathError::NotValid(so_far.join(" "))),
        _ => Err(PathError::Ambiguous {
            given: word.to_string(),
            candidates: found.iter().map(|s| s.name.to_string()).collect(),
        }),
    }
}
