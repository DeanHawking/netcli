//! Splits a line into words.

/// Splits a line into words. Quotes keep spaces in a word, and `""` is an
/// empty one. A quote may still be open, as while typing.
pub fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes: Option<char> = None;
    // True while a word is in progress, even if it is still empty (it had quotes).
    let mut started = false;

    for c in input.chars() {
        match in_quotes {
            Some(q) => {
                if c == q {
                    in_quotes = None;
                } else {
                    current.push(c);
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    in_quotes = Some(c);
                    started = true;
                } else if c.is_whitespace() {
                    if started {
                        tokens.push(std::mem::take(&mut current));
                        started = false;
                    }
                } else {
                    current.push(c);
                    started = true;
                }
            }
        }
    }
    if started {
        tokens.push(current);
    }
    tokens
}

/// True if a quote is still open at the end of `input`.
pub fn in_quotes(input: &str) -> bool {
    let mut open = None;
    for c in input.chars() {
        match open {
            Some(q) if c == q => open = None,
            None if c == '"' || c == '\'' => open = Some(c),
            _ => {}
        }
    }
    open.is_some()
}

/// The text before a `?` that asks for help: a word of its own at the end.
/// `pass?` and `"?"` are ordinary words.
pub fn help_request(line: &str) -> Option<&str> {
    let line = line.trim_end();
    let before = line.strip_suffix('?')?;
    if before.is_empty() || before.ends_with(char::is_whitespace) {
        Some(before)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_whitespace() {
        assert_eq!(tokenize("show  interfaces\t"), vec!["show", "interfaces"]);
    }

    #[test]
    fn empty_and_blank_lines_have_no_words() {
        assert!(tokenize("").is_empty());
        assert!(tokenize("   \t ").is_empty());
    }

    #[test]
    fn quotes_group_words_and_are_removed() {
        assert_eq!(
            tokenize(r#"set wireless.r.ssid "My  Net""#),
            vec!["set", "wireless.r.ssid", "My  Net"]
        );
        assert_eq!(tokenize("set a.b 'x y'"), vec!["set", "a.b", "x y"]);
    }

    #[test]
    fn the_other_quote_kind_is_literal_inside_quotes() {
        assert_eq!(tokenize(r#"set a.b "it's""#), vec!["set", "a.b", "it's"]);
    }

    #[test]
    fn empty_quoted_string_is_an_empty_word() {
        assert_eq!(tokenize(r#"set a.b.c "" "#), vec!["set", "a.b.c", ""]);
        assert_eq!(tokenize("set a.b.c ''"), vec!["set", "a.b.c", ""]);
    }

    #[test]
    fn quotes_may_be_glued_to_text() {
        assert_eq!(tokenize(r#"a"b c"d"#), vec!["ab cd"]);
    }

    #[test]
    fn unterminated_quote_keeps_the_rest_of_the_line() {
        assert_eq!(
            tokenize(r#"set a.b "half typed"#),
            vec!["set", "a.b", "half typed"]
        );
        assert_eq!(tokenize(r#"set a.b ""#), vec!["set", "a.b", ""]);
    }

    #[test]
    fn question_mark_alone_is_help() {
        assert_eq!(help_request("?"), Some(""));
        assert_eq!(help_request("show ?"), Some("show "));
        assert_eq!(help_request("show ?  "), Some("show "));
    }

    #[test]
    fn question_mark_glued_to_a_word_is_not_help() {
        assert_eq!(help_request("set wireless.x.key pass?"), None);
        assert_eq!(help_request("sh?"), None);
    }

    #[test]
    fn open_quotes_are_detected() {
        assert!(in_quotes("set a \"it's"));
        assert!(!in_quotes("set a \"it's\" "));
    }

    #[test]
    fn no_question_mark_no_help() {
        assert_eq!(help_request("show interfaces"), None);
        assert_eq!(help_request(""), None);
    }

    #[test]
    fn a_quoted_question_mark_is_a_value() {
        assert_eq!(help_request(r#"set a.b "?""#), None);
    }
}
