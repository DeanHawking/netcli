//! The way back: what OpenWrt is set to, as a tree. Used once, before NetCLI
//! has a configuration of its own.
//!
//! Nothing is guessed. What a feature does not understand is not in the tree
//! but in a list for the user.
use super::Section;
use crate::config::schema::{walk, Schema, Walk};
use crate::config::tree::Node;
use std::cell::RefCell;

/// The sections of all UCI files that NetCLI works with.
pub struct Present(pub Vec<(&'static str, Vec<Section>)>);

impl Present {
    pub fn sections(&self, package: &str) -> &[Section] {
        let found = self.0.iter().find(|(name, _)| *name == package);
        found.map_or(&[], |(_, sections)| sections)
    }
}

/// What came of it.
pub struct Import {
    schemas: &'static [Schema],
    pub tree: Node,
    pub notes: Notes,
}

impl Import {
    pub fn new(schemas: &'static [Schema]) -> Import {
        Import {
            schemas,
            tree: Node::default(),
            notes: Notes::default(),
        }
    }

    pub fn schemas(&self) -> &'static [Schema] {
        self.schemas
    }

    /// Adds all settings, or none if one of them is not possible.
    pub fn set(&mut self, settings: &Settings) -> Result<(), String> {
        for place in self.places(settings)? {
            self.tree.set(&place);
        }
        Ok(())
    }

    /// Whether the settings are possible.
    pub fn fits(&self, settings: &Settings) -> Result<(), String> {
        self.places(settings).map(|_| ())
    }

    fn places(&self, settings: &Settings) -> Result<Vec<Walk>, String> {
        let mut found = Vec::new();
        for words in &settings.0 {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let place = walk(self.schemas, &words, false).map_err(|e| e.to_string())?;
            if !place.settable {
                return Err(format!("[{}] needs a value", words.join(" ")));
            }
            found.push(place);
        }
        Ok(found)
    }
}

/// What is not in the tree, for the user.
#[derive(Default)]
pub struct Notes {
    /// A commit of the tree ends it.
    pub lost: Vec<String>,
    /// It goes on working as before.
    pub kept: Vec<String>,
}

impl Notes {
    pub fn lose(&mut self, package: &str, section: &Section, why: &str) {
        self.lost.push(note(package, section, why));
    }

    pub fn keep(&mut self, package: &str, section: &Section, why: &str) {
        self.kept.push(note(package, section, why));
    }

    /// Notes the options that nobody has read.
    pub fn keep_rest(&mut self, package: &str, options: &Options) {
        let rest = options.rest();
        if !rest.is_empty() {
            self.keep(package, options.section, &rest.join(", "));
        }
    }

    pub fn append(&mut self, mut other: Notes) {
        self.lost.append(&mut other.lost);
        self.kept.append(&mut other.kept);
    }
}

fn note(package: &str, section: &Section, why: &str) -> String {
    let label = section.label(package);
    match why {
        "" => label,
        why => format!("{label}: {why}"),
    }
}

/// Settings as `set` takes them.
#[derive(Clone, Default)]
pub struct Settings(Vec<Vec<String>>);

impl Settings {
    /// Something without a value: a flag, or an entry of its own.
    pub fn flag(&mut self, path: &str) {
        self.0.push(path.split(' ').map(String::from).collect());
    }

    pub fn add(&mut self, path: &str, value: &str) {
        let words = path.split(' ').chain([value]);
        self.0.push(words.map(String::from).collect());
    }

    pub fn append(&mut self, mut other: Settings) {
        self.0.append(&mut other.0);
    }
}

/// Reads a section and remembers which of its options were looked at.
pub struct Options<'a> {
    pub section: &'a Section,
    read: RefCell<Vec<&'static str>>,
}

impl<'a> Options<'a> {
    pub fn of(section: &'a Section) -> Options<'a> {
        Options {
            section,
            read: RefCell::new(vec!["netcli"]),
        }
    }

    /// These do not matter.
    pub fn skip(&self, names: &[&'static str]) {
        self.read.borrow_mut().extend(names);
    }

    /// The values; some options have several in one text.
    pub fn all(&self, name: &'static str) -> Vec<&'a str> {
        self.skip(&[name]);
        let values = self.section.values(name).iter();
        values.flat_map(|v| v.split_whitespace()).collect()
    }

    /// The value as it stands there. Of a list only the first is read, so the
    /// option still counts as not read.
    pub fn one(&self, name: &'static str) -> Option<&'a str> {
        let values = self.section.values(name);
        if values.len() < 2 {
            self.skip(&[name]);
        }
        values.first().map(String::as_str)
    }

    /// Whether it is switched on; `default` if it says nothing.
    pub fn is_on(&self, name: &'static str, default: bool) -> bool {
        match self.one(name) {
            Some("1" | "on" | "true" | "yes" | "enabled") => true,
            Some("0" | "off" | "false" | "no" | "disabled") => false,
            _ => default,
        }
    }

    /// Options that nobody has asked for.
    pub fn rest(&self) -> Vec<&'a str> {
        let read = self.read.borrow();
        let names = self.section.options.keys().map(String::as_str);
        names.filter(|n| !read.contains(n)).collect()
    }

    /// Refuses a section that says more than was read.
    pub fn all_read(&self) -> Result<(), String> {
        match self.rest()[..] {
            [] => Ok(()),
            ref rest => Err(format!("NetCLI has no '{}'", rest.join("', '"))),
        }
    }
}
