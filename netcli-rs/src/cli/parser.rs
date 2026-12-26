//! Finds the command that a line means.
use super::command::{Command, CommandRegistry, Mode, Token};
use std::collections::BTreeSet;

/// A command with the values that were typed.
#[derive(Debug)]
pub struct Match {
    pub command: &'static Command,
    pub params: Vec<(&'static str, String)>,
    /// The words of `Token::Rest`.
    pub rest: Vec<String>,
}

impl Match {
    /// The value typed for a parameter.
    pub fn param(&self, name: &str) -> Option<&str> {
        let found = self.params.iter().find(|(n, _)| *n == name);
        found.map(|(_, value)| value.as_str())
    }

    pub fn number(&self, name: &str) -> Option<usize> {
        self.param(name)?.parse().ok()
    }
}

#[derive(Debug, PartialEq)]
pub enum MatchError {
    Unknown,
    Incomplete,
    BadParam {
        name: &'static str,
        given: String,
    },
    TrailingInput,
    Ambiguous {
        given: String,
        candidates: Vec<String>,
    },
}

impl std::fmt::Display for MatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            MatchError::Unknown => write!(f, "% Unknown command"),
            MatchError::Incomplete => write!(f, "% Incomplete command"),
            MatchError::TrailingInput => write!(f, "% Too many arguments"),
            MatchError::BadParam { name, given } => {
                write!(f, "% Invalid value for '{name}': {given}")
            }
            MatchError::Ambiguous { given, candidates } => {
                write!(
                    f,
                    "% Ambiguous command '{given}': {}",
                    candidates.join(", ")
                )
            }
        }
    }
}

/// The command that the words are, in full or abbreviated.
pub fn match_line(
    registry: &CommandRegistry,
    mode: Mode,
    words: &[&str],
) -> Result<Match, MatchError> {
    let fitting = fitting(registry, mode, words)?;
    let complete = |c: &&&'static Command| match c.tokens.last() {
        Some(Token::Rest(_)) => c.tokens.len() <= words.len(),
        _ => c.tokens.len() == words.len(),
    };
    let command = *fitting
        .iter()
        .find(complete)
        .ok_or(MatchError::Incomplete)?;
    let mut found = Match {
        command,
        params: Vec::new(),
        rest: Vec::new(),
    };
    for (i, (token, word)) in command.tokens.iter().zip(words).enumerate() {
        match token {
            Token::Literal(_) => {}
            Token::Param { name, .. } => found.params.push((name, word.to_string())),
            Token::Rest(_) => found.rest = words[i..].iter().map(|w| w.to_string()).collect(),
        }
    }
    Ok(found)
}

/// The commands that begin with these words. An abbreviation has to be unique
/// at its place, unless it is a keyword itself, like `commit`.
pub fn fitting(
    registry: &CommandRegistry,
    mode: Mode,
    words: &[&str],
) -> Result<Vec<&'static Command>, MatchError> {
    let mut left = registry.of(mode).to_vec();
    for (i, word) in words.iter().enumerate() {
        let keyword = keyword(&left, i, word)?;
        let fits = |c: &&'static Command| match c.tokens.get(i) {
            Some(Token::Literal(literal)) => Some(*literal) == keyword,
            Some(Token::Param { ty, .. }) => ty.matches(word),
            Some(Token::Rest(_)) => true,
            None => matches!(c.tokens.last(), Some(Token::Rest(_))),
        };
        let fit: Vec<_> = left.iter().copied().filter(fits).collect();
        if fit.is_empty() {
            return Err(misfit(&left, i, word));
        }
        left = fit;
    }
    Ok(left)
}

/// The keyword at place `i` of the commands that `word` stands for.
fn keyword(
    commands: &[&'static Command],
    i: usize,
    word: &str,
) -> Result<Option<&'static str>, MatchError> {
    let literals = commands.iter().filter_map(|c| match c.tokens.get(i) {
        Some(Token::Literal(literal)) => Some(*literal),
        _ => None,
    });
    let possible = literals.filter(|l| !word.is_empty() && l.starts_with(word));
    let possible: BTreeSet<&str> = possible.collect();
    if let Some(exact) = possible.get(word) {
        return Ok(Some(exact));
    }
    if possible.len() > 1 {
        return Err(MatchError::Ambiguous {
            given: word.to_string(),
            candidates: possible.iter().map(|l| l.to_string()).collect(),
        });
    }
    Ok(possible.first().copied())
}

/// Why `word` fits none of the commands, which all fit up to there.
fn misfit(commands: &[&'static Command], i: usize, word: &str) -> MatchError {
    let param = commands.iter().find_map(|c| match c.tokens.get(i) {
        Some(Token::Param { name, .. }) => Some(*name),
        _ => None,
    });
    match param {
        Some(name) => MatchError::BadParam {
            name,
            given: word.to_string(),
        },
        None if commands.iter().any(|c| c.tokens.len() == i) => MatchError::TrailingInput,
        None => MatchError::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::command::{Action, SessionAction};
    use crate::features::REGISTRY;

    fn op(words: &[&str]) -> Result<Match, MatchError> {
        match_line(&REGISTRY.commands, Mode::Operational, words)
    }
    fn conf(words: &[&str]) -> Result<Match, MatchError> {
        match_line(&REGISTRY.commands, Mode::Configuration, words)
    }

    #[track_caller]
    fn does(m: &Match, action: Action) {
        assert_eq!(format!("{:?}", m.command.action), format!("{action:?}"));
    }

    #[test]
    fn matches_literals_params_and_rest() {
        let m = op(&["show", "configuration"]).unwrap();
        let show = SessionAction::ShowConfiguration { commands: false };
        does(&m, Action::Session(show));
        let m = op(&["ping", "example.com"]).unwrap();
        assert_eq!(m.params, vec![("host", "example.com".to_string())]);
        let m = conf(&["set", "system", "host-name", "r1"]).unwrap();
        does(&m, Action::Session(SessionAction::Set));
        assert_eq!(m.rest, ["system", "host-name", "r1"]);
    }

    #[test]
    fn errors_are_specific() {
        assert_eq!(op(&["frobnicate"]).unwrap_err(), MatchError::Unknown);
        assert_eq!(op(&["ping"]).unwrap_err(), MatchError::Incomplete);
        assert_eq!(op(&["show"]).unwrap_err(), MatchError::Incomplete);
        assert_eq!(conf(&["set"]).unwrap_err(), MatchError::Incomplete);
        assert_eq!(
            op(&["show", "log", "x"]).unwrap_err(),
            MatchError::TrailingInput
        );
        assert!(matches!(
            op(&["ping", "-f"]),
            Err(MatchError::BadParam { .. })
        ));
        assert!(matches!(
            conf(&["load", "-f"]),
            Err(MatchError::BadParam { .. })
        ));
    }

    #[test]
    fn abbreviations_expand_unless_ambiguous() {
        // a keyword in full wins, whatever longer ones there are
        for (words, help) in [
            (["sh", "ip", "r"], "Show the IPv4 routing table"),
            (["show", "ipv6", "r"], "Show the IPv6 routing table"),
            (["restart", "dhcp", "s"], "Restart the DHCP server"),
        ] {
            assert_eq!(op(&words).unwrap().command.help, help);
        }
        assert!(matches!(conf(&["s"]), Err(MatchError::Ambiguous { .. })));
        let m = conf(&["exit", "d"]).unwrap();
        does(&m, Action::Session(SessionAction::ExitDiscard));
    }
}
