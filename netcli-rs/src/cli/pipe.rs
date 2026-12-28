//! Filters behind a command: `show log | match dropbear | count`.
//!
//! They work line by line, so that they also suit `monitor log`.
use super::command::Mode;
use super::completion::Entry;
use regex_lite::Regex;
use std::net::IpAddr;

const FILTERS: [(&str, &str); 8] = [
    ("commands", "As commands that make this configuration"),
    ("count", "Only tell how many lines there are"),
    ("json", "As JSON, for programs"),
    ("match", "Keep the lines with this pattern"),
    ("more", "Stop after every page"),
    ("no-match", "Drop the lines with this pattern"),
    ("no-more", "Everything at once, without stops"),
    ("strip-private", "Hide passwords, keys, names and addresses"),
];

/// The command and its filters. Only a `|` that starts a word separates them:
/// `a|b` can be part of a password.
pub fn split(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut quote, mut before) = (0, None, ' ');
    for (at, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '|' && before.is_whitespace() => {
                parts.push(&line[start..at]);
                start = at + 1;
            }
            None => {}
        }
        before = c;
    }
    parts.push(&line[start..]);
    parts
}

/// What may follow the words of a filter.
pub fn next_entries(mode: Mode, words: &[&str]) -> Vec<Entry> {
    match words {
        [] => {
            let fits =
                |f: &(&str, &str)| mode == Mode::Configuration || Conversion::named(f.0).is_none();
            let filters = FILTERS.iter().filter(|f| fits(f));
            filters.map(|(name, help)| Entry::new(name, help)).collect()
        }
        ["match" | "no-match"] => vec![Entry::new("<pattern>", "Regular expression")],
        _ => Vec::new(),
    }
}

/// Filters that look at the configuration instead of the text.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Conversion {
    Commands,
    Json,
}

impl Conversion {
    fn named(name: &str) -> Option<Conversion> {
        match name {
            "commands" => Some(Conversion::Commands),
            "json" => Some(Conversion::Json),
            _ => None,
        }
    }
}

enum Filter {
    Count(usize),
    /// Lets lines through for which the pattern matches, or does not.
    Match(Regex, bool),
    StripPrivate,
}

/// The filters of one line.
#[derive(Default)]
pub struct Pipe {
    filters: Vec<Filter>,
    /// `Some(true)` with `more`, `Some(false)` with any other filter.
    pub paged: Option<bool>,
    /// Comes before all filters.
    pub conversion: Option<Conversion>,
}

impl Pipe {
    /// `parts`: the words of each filter.
    pub fn new(parts: &[Vec<String>]) -> Result<Pipe, String> {
        let mut pipe = Pipe::default();
        for (i, part) in parts.iter().enumerate() {
            let words: Vec<&str> = part.iter().map(String::as_str).collect();
            pipe.paged = Some(words == ["more"]);
            match words[..] {
                [name @ ("commands" | "json")] => {
                    if i > 0 {
                        return Err(format!("% '{name}' must be the first filter"));
                    }
                    pipe.conversion = Conversion::named(name);
                }
                ["count"] => pipe.filters.push(Filter::Count(0)),
                ["match", pattern] => pipe.filters.push(Filter::Match(regex(pattern)?, true)),
                ["no-match", pattern] => pipe.filters.push(Filter::Match(regex(pattern)?, false)),
                ["more" | "no-more"] => {}
                ["strip-private"] => pipe.filters.push(Filter::StripPrivate),
                ["match" | "no-match"] => return Err("% A pattern must follow".into()),
                ["match" | "no-match", ..] => {
                    return Err("% Put a pattern with spaces in quotes".into())
                }
                [] => return Err("% A filter must follow '|'".into()),
                [name, ..] if FILTERS.iter().any(|(f, _)| *f == name) => {
                    return Err(format!("% '{name}' takes no arguments"))
                }
                [name, ..] => return Err(format!("% Unknown filter '{name}'")),
            }
        }
        Ok(pipe)
    }

    pub fn is_active(&self) -> bool {
        self.paged.is_some()
    }

    /// What is left of a line.
    pub fn line(&mut self, line: &str) -> Option<String> {
        self.from(0, line)
    }

    /// The same, for a line that only the filters from `start` on have to see.
    fn from(&mut self, start: usize, line: &str) -> Option<String> {
        let mut line = line.to_string();
        for filter in &mut self.filters[start..] {
            match filter {
                Filter::Count(n) => {
                    *n += 1;
                    return None;
                }
                Filter::Match(pattern, wanted) if pattern.is_match(&line) != *wanted => {
                    return None;
                }
                Filter::Match(..) => {}
                Filter::StripPrivate => line = without_secrets(&line),
            }
        }
        Some(line)
    }

    /// What comes after the last line: the counters.
    pub fn end(&mut self) -> Option<String> {
        let mut last = None;
        for i in 0..self.filters.len() {
            if let Filter::Count(n) = self.filters[i] {
                last = self.from(i + 1, &n.to_string());
            }
        }
        last
    }

    /// Filters a whole text.
    pub fn text(&mut self, text: &str) -> String {
        let lines: Vec<String> = text.lines().filter_map(|l| self.line(l)).collect();
        let lines = lines.into_iter().chain(self.end());
        lines.map(|l| l + "\n").collect()
    }
}

fn regex(pattern: &str) -> Result<Regex, String> {
    Regex::new(pattern).map_err(|e| format!("% Invalid pattern: {e}"))
}

/// Settings whose value says who or where somebody is, or lets others in.
const PRIVATE: [&str; 20] = [
    "alias",
    "dnssl",
    "domain-name",
    "domain-search",
    "duid",
    "encrypted-password",
    "host-name",
    "host-uniq",
    "key",
    "passphrase",
    "password",
    "plaintext-password",
    "preshared-key",
    "private-key",
    "public-key",
    "public-keys",
    "shared-network-name",
    "ssid",
    "static-mapping",
    "username",
];

/// Hides what should not get into a forum: the values of `PRIVATE`, and the
/// part of an address that tells whose it is.
fn without_secrets(line: &str) -> String {
    let mut hidden = String::with_capacity(line.len());
    let mut secret = false;
    for (word, gap) in quoted_words(line) {
        match secret && word != "{" {
            true => hidden.push_str("***"),
            false => hidden.push_str(&without_addresses(word)),
        }
        hidden.push_str(gap);
        // several gaps in a row are empty words
        if !word.is_empty() {
            secret = !secret && PRIVATE.contains(&word);
        }
    }
    hidden
}

/// Each word with the space behind it. A space in quotes does not end a word.
fn quoted_words(line: &str) -> Vec<(&str, &str)> {
    let mut words = Vec::new();
    let (mut start, mut quote) = (0, None);
    for (at, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ' ' => {
                words.push((&line[start..at], " "));
                start = at + 1;
            }
            None => {}
        }
    }
    words.push((&line[start..], ""));
    words
}

fn without_addresses(word: &str) -> String {
    let in_address = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
    let mut hidden = String::with_capacity(word.len());
    let mut rest = word;
    while let Some(start) = rest.find(in_address) {
        let (before, from) = rest.split_at(start);
        let end = from.find(|c| !in_address(c)).unwrap_or(from.len());
        let (found, after) = from.split_at(end);
        hidden.push_str(before);
        hidden.push_str(&masked(found).unwrap_or_else(|| found.into()));
        rest = after;
    }
    hidden + rest
}

/// An address without its beginning: the network of the provider, or the
/// maker of the device. `None` for anything else.
fn masked(text: &str) -> Option<String> {
    // the longest address with a port; also ends the recursion below
    if text.len() > 64 {
        return None;
    }
    if let Ok(address) = text.parse::<IpAddr>() {
        return match address {
            a if a.is_unspecified() || a.is_loopback() => None,
            IpAddr::V4(a) => {
                let [_, _, net, host] = a.octets();
                Some(format!("*.*.{net}.{host}"))
            }
            IpAddr::V6(a) => {
                let [_, _, _, rest @ ..] = a.segments();
                Some(format!("*:{}", rest.map(|s| format!("{s:x}")).join(":")))
            }
        };
    }
    let is_byte = |s: &&str| s.len() == 2 && s.chars().all(|c| c.is_ascii_hexdigit());
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() == 6 && parts.iter().all(is_byte) {
        return Some(format!("*:{}", parts[5]));
    }
    // a port behind it, or the end of a sentence
    let (address, rest) = text.rsplit_once([':', '.'])?;
    let rest_at = address.len();
    let is_rest = rest.is_empty() || (address.contains('.') && !address.contains(':'));
    let masked = masked(address).filter(|_| is_rest && !text.starts_with(':'))?;
    Some(format!("{masked}{}", &text[rest_at..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::tokenize::tokenize;

    fn filter(filters: &str, text: &str) -> Result<String, String> {
        let parts: Vec<_> = split(filters).into_iter().skip(1).map(tokenize).collect();
        Ok(Pipe::new(&parts)?.text(text))
    }

    #[test]
    fn only_a_bar_that_starts_a_word_separates() {
        assert_eq!(split("show log | match x"), ["show log ", " match x"]);
        assert_eq!(split("show |count"), ["show ", "count"]);
        assert_eq!(split("show | match 'a | b' | count").len(), 3);
        for one in ["set a b|c", "set a 'x | y'", "set a \"it's | \"", ""] {
            assert_eq!(split(one), [one]);
        }
    }

    #[test]
    fn filters_work_one_after_another() {
        let text = "eth0 up\neth1 down\nlo up\n";
        for (filters, expected) in [
            ("| match up", "eth0 up\nlo up\n"),
            ("| match '^eth[0-9] (up|down)$'", "eth0 up\neth1 down\n"),
            ("| no-match eth", "lo up\n"),
            ("| match eth | no-match down", "eth0 up\n"),
            ("| count", "3\n"),
            ("| match eth | count", "2\n"),
            ("| match nothing | count", "0\n"),
            ("| count | count", "1\n"),
            ("| count | match 4", ""),
            ("| no-more", text),
            ("| more", text),
        ] {
            assert_eq!(filter(filters, text).as_deref(), Ok(expected), "{filters}");
        }
        assert_eq!(filter("| count", "").as_deref(), Ok("0\n"));
    }

    #[test]
    fn wrong_filters_are_refused() {
        for (filters, why) in [
            ("|", "must follow"),
            ("| frob", "Unknown filter 'frob'"),
            ("| match", "pattern must follow"),
            ("| match a b", "in quotes"),
            ("| match (", "Invalid pattern"),
            ("| count 3", "takes no arguments"),
            ("| count | commands", "must be the first"),
        ] {
            let e = filter(filters, "").unwrap_err();
            assert!(e.contains(why), "{filters}: {e}");
        }
    }

    #[test]
    fn private_things_are_hidden() {
        for (line, expected) in [
            ("address 203.0.113.5/24", "address *.*.113.5/24"),
            ("from 203.0.113.5:80.", "from *.*.113.5:80."),
            ("to 203.0.113.5.", "to *.*.113.5."),
            ("address 2001:db8:1::5/64", "address *:0:0:0:0:5/64"),
            ("address fe80::1", "address *:0:0:0:0:1"),
            ("[2001:db8:1:2::5]:443", "[*:2:0:0:0:5]:443"),
            ("route 0.0.0.0/0 ::/0", "route 0.0.0.0/0 ::/0"),
            ("start-time 08:00:00", "start-time 08:00:00"),
            ("kernel 6.12.40 dead.beef", "kernel 6.12.40 dead.beef"),
            ("mac 52:54:00:12:34:56", "mac *:56"),
            ("    password \"a b\"", "    password ***"),
            ("set x password 'a b'", "set x password ***"),
            (r#"set x password 'it'"'"'s a b'"#, "set x password ***"),
            ("private-key abc=", "private-key ***"),
            ("static-mapping printer {", "static-mapping *** {"),
            (
                "set public-keys me@pc key AAAA",
                "set public-keys *** key ***",
            ),
            ("password key", "password ***"),
            ("host-name r1", "host-name ***"),
        ] {
            let found = filter("| strip-private", line).unwrap();
            assert_eq!(found.trim_end(), expected);
        }
        let long = ":.".repeat(100_000);
        let found = filter("| strip-private", &long).unwrap();
        assert_eq!(found.trim_end(), long);
    }
}
