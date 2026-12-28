//! Sections of UCI files, and the `uci batch` commands that change them.
use super::Package;
use std::collections::BTreeMap;

/// A section of a UCI file.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub id: String,
    pub kind: String,
    pub options: BTreeMap<String, Vec<String>>,
}

impl Section {
    pub fn values(&self, option: &str) -> &[String] {
        self.options.get(option).map_or(&[], Vec::as_slice)
    }

    /// Whether it belongs to NetCLI.
    pub fn marked(&self) -> bool {
        self.is("netcli", "1")
    }

    /// How to call it in a message. `uci` numbers sections without a name.
    pub fn label(&self, package: &str) -> String {
        let number = self.id.strip_prefix("cfg").unwrap_or_default();
        let is_numbered = number.len() == 6 && number.bytes().all(|b| b.is_ascii_hexdigit());
        if !is_numbered {
            return format!("{package}.{}", self.id);
        }
        let known = ["name", "description", "target", "src", "interface", "mac"];
        let known = known.iter().find_map(|o| self.values(o).first());
        let known = known.map_or(String::new(), |name| format!(" '{name}'"));
        format!("{package} {}{known}", self.kind)
    }

    /// Whether the option has just this value.
    pub fn is(&self, option: &str, value: &str) -> bool {
        matches!(self.values(option), [one] if one == value)
    }
}

/// Parses `uci -X show <package>`.
pub fn parse(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let mut key = key.splitn(3, '.').skip(1);
        match (key.next(), key.next()) {
            (Some(id), None) => sections.push(Section {
                id: id.into(),
                kind: value.into(),
                options: BTreeMap::new(),
            }),
            (Some(id), Some(option)) => {
                if let Some(s) = sections.iter_mut().find(|s| s.id == id) {
                    s.options.insert(option.into(), unquote(value));
                }
            }
            _ => {}
        }
    }
    sections
}

/// The words of `'one' 'two'`. A quote inside a word is written `'\\''`.
pub fn unquote(values: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = values.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            ' ' if !quoted => words.extend(word.take()),
            '\\' if !quoted => word.get_or_insert_default().extend(chars.next()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// A value for `uci batch`.
pub fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Edits of one package. Only real differences become commands, so an empty
/// list means that the services need no reload.
pub struct Edits<'a> {
    package: &'a Package,
    pub sections: &'a [Section],
    pub commands: Vec<String>,
}

impl<'a> Edits<'a> {
    pub fn new(package: &'a Package, sections: &'a [Section]) -> Edits<'a> {
        Edits {
            package,
            sections,
            commands: Vec::new(),
        }
    }

    /// Sets an option that has no values yet.
    fn add(&mut self, section: &str, option: &str, values: &[impl AsRef<str>]) {
        let is_list = values.len() > 1 || self.package.lists.contains(&option);
        let verb = if is_list { "add_list" } else { "set" };
        let name = self.package.name;
        for v in values {
            let value = quote(v.as_ref());
            self.commands
                .push(format!("{verb} {name}.{section}.{option}={value}"));
        }
    }

    /// Gives an option these values; none removes it.
    pub fn option(&mut self, section: &str, option: &str, values: &[&str]) {
        let old = self.sections.iter().find(|s| s.id == section);
        let old = old.map_or(&[][..], |s| s.values(option));
        if old == values {
            return;
        }
        // DHCP for IPv4 and IPv6 share a section and may both set an option,
        // but `uci` cannot delete it twice
        let delete = format!("delete {}.{section}.{option}", self.package.name);
        if !old.is_empty() && !self.commands.contains(&delete) {
            self.commands.push(delete);
        }
        self.add(section, option, values);
    }

    /// Adds a section.
    pub fn create(&mut self, section: &str, kind: &str) {
        self.commands
            .push(format!("set {}.{section}='{kind}'", self.package.name));
    }

    /// Removes a section.
    pub fn delete(&mut self, section: &str) {
        self.commands
            .push(format!("delete {}.{section}", self.package.name));
    }

    /// Replaces the sections that `owned` selects by `wanted`. If one differs,
    /// all are written again, to keep their order.
    pub fn replace_all(&mut self, owned: impl Fn(&Section) -> bool, wanted: &[Section]) {
        let current: Vec<&Section> = self.sections.iter().filter(|s| owned(s)).collect();
        if current.iter().copied().eq(wanted) {
            return;
        }
        for s in current {
            self.delete(&s.id);
        }
        for s in wanted {
            self.create(&s.id, &s.kind);
            for (option, values) in &s.options {
                self.add(&s.id, option, values);
            }
        }
    }
}

/// A new section that belongs to NetCLI. Options without values are left out.
pub fn owned(id: String, kind: &str, options: &[(&str, &[&str])]) -> Section {
    let mark: (&str, &[&str]) = ("netcli", &["1"]);
    Section {
        id,
        kind: kind.into(),
        options: options
            .iter()
            .chain([&mark])
            .filter(|(_, values)| !values.is_empty())
            .map(|(name, values)| {
                let values = values.iter().map(|v| v.to_string()).collect();
                (name.to_string(), values)
            })
            .collect(),
    }
}
