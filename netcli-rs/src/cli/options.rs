//! Options of programs behind a command such as `ping`: in any order, with words
//! instead of letters. Which ones a program has is declared with the command.
use crate::config::param::ParamType;

/// The options that a program takes.
#[derive(Clone, Copy, Debug)]
pub struct Options(pub &'static [Choice]);

/// An option, and the arguments it stands for.
#[derive(Debug)]
pub struct Choice {
    pub name: &'static str,
    pub help: &'static str,
    arguments: &'static [&'static str],
    value: Option<ParamType>,
}

pub const fn flag(
    name: &'static str,
    arguments: &'static [&'static str],
    help: &'static str,
) -> Choice {
    Choice {
        name,
        help,
        arguments,
        value: None,
    }
}

pub const fn value(
    name: &'static str,
    arguments: &'static [&'static str],
    ty: ParamType,
    help: &'static str,
) -> Choice {
    Choice {
        name,
        help,
        arguments,
        value: Some(ty),
    }
}

/// Comes behind all options, so that its value is not taken for one.
pub const LAST: &str = "--";

impl Options {
    /// The option with this name or unique beginning.
    fn find(self, word: &str) -> Result<&'static Choice, String> {
        let fits = |c: &&Choice| !word.is_empty() && c.name.starts_with(word);
        let found: Vec<&Choice> = self.0.iter().filter(fits).collect();
        match found[..] {
            [one] => Ok(one),
            [] => Err(format!("% Unknown option '{word}'")),
            _ => {
                let names: Vec<&str> = found.iter().map(|c| c.name).collect();
                Err(format!("% Ambiguous option '{word}': {}", names.join(", ")))
            }
        }
    }

    /// The arguments that the words stand for.
    pub fn arguments(self, words: &[String]) -> Result<Vec<String>, String> {
        let (mut found, mut last) = (Vec::new(), Vec::new());
        let mut used: Vec<&Choice> = Vec::new();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            let choice = self.find(word)?;
            let name = choice.name;
            if let Some(other) = used.iter().find(|u| u.arguments == choice.arguments) {
                return Err(match other.name == name {
                    true => format!("% '{name}' is given twice"),
                    false => format!("% '{name}' and '{}' cannot be used together", other.name),
                });
            }
            used.push(choice);
            let to = match choice.arguments == [LAST] {
                true => &mut last,
                false => &mut found,
            };
            to.extend(choice.arguments.iter().map(|a| a.to_string()));
            if let Some(ty) = choice.value {
                let value = words.next();
                let value = value.ok_or(format!("% A value must follow '{name}'"))?;
                if !ty.matches(value) {
                    return Err(format!("% Invalid value for '{name}': {value}"));
                }
                to.push(value.clone());
            }
        }
        found.append(&mut last);
        Ok(found)
    }

    /// What may follow these words.
    pub fn next(self, words: &[&str]) -> Next {
        let mut left: Vec<&Choice> = self.0.iter().collect();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            let Ok(choice) = self.find(word) else {
                return Next::Options(Vec::new());
            };
            left.retain(|c| c.arguments != choice.arguments);
            if let (Some(ty), None) = (choice.value, choice.value.and_then(|_| words.next())) {
                return Next::Value(ty);
            }
        }
        Next::Options(left)
    }
}

/// What may come next.
pub enum Next {
    Options(Vec<&'static Choice>),
    Value(ParamType),
}

#[cfg(test)]
mod tests {
    use super::*;

    const NUMBER: ParamType = ParamType::Number(1, 99, &[("<1-99>", "Number")]);

    const PROGRAM: Options = Options(&[
        value("count", &["-c"], NUMBER, ""),
        value("filter", &[LAST], ParamType::Filter, ""),
        value("interface", &["-I"], ParamType::InterfaceName, ""),
        value("interval", &["-i"], NUMBER, ""),
        flag("numeric", &["-nn"], ""),
        value("save", &["-w"], ParamType::Path, ""),
        value("source-address", &["-I"], ParamType::Ip, ""),
    ]);

    fn arguments(line: &[&str]) -> Result<String, String> {
        let words: Vec<String> = line.iter().map(|s| s.to_string()).collect();
        Ok(PROGRAM.arguments(&words)?.join(" "))
    }

    #[test]
    fn options_in_any_order() {
        for (line, expected) in [
            (
                &["filter", "port 53", "num", "save", "/tmp/a.pcap"][..],
                "-nn -w /tmp/a.pcap -- port 53",
            ),
            (&["interface", "eth0", "cou", "5"], "-I eth0 -c 5"),
        ] {
            assert_eq!(arguments(line).unwrap(), expected);
        }
        for (wrong, why) in [
            (&["frob"][..], "Unknown"),
            (&["filter"], "must follow"),
            (&["save", "-x"], "Invalid"),
            (&[""], "Unknown"),
            (&["inter", "eth0"], "interface, interval"),
            (&["count", "0"], "Invalid"),
            (&["count", "1", "count", "2"], "twice"),
            (&["interface", "eth0", "source", "10.0.0.1"], "together"),
        ] {
            let e = arguments(wrong).unwrap_err();
            assert!(e.contains(why), "{wrong:?} {e}");
        }
    }

    #[test]
    fn help_leaves_out_what_was_used() {
        let names = |words: &[&str]| match PROGRAM.next(words) {
            Next::Options(left) => left.iter().map(|c| c.name).collect(),
            Next::Value(_) => vec!["value"],
        };
        assert_eq!(names(&[]).len(), 7);
        assert_eq!(names(&["filter"]), ["value"]);
        assert_eq!(
            names(&["filter", "x", "numeric", "interface", "eth0"]),
            ["count", "interval", "save"]
        );
        assert!(names(&["frob"]).is_empty());
    }
}
