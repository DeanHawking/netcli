//! The interactive console: line editing, history, colors, Tab and `?`.
use crate::cli::command::Mode;
use crate::cli::tokenize::in_quotes;
use crate::registry::Registry;
use crate::session::{Flow, Session};
use crate::system::runner::Env;
use crate::system::signal::survive_ctrl_c;
use reedline::{
    default_emacs_keybindings, Color, ColumnarMenu, Completer, EditCommand, EditMode, Emacs,
    InputMode, KeyCode, KeyModifiers, MenuBuilder, Prompt, PromptEditMode, PromptHistorySearch,
    Reedline, ReedlineEvent, ReedlineMenu, ReedlineRawEvent, Signal, Span,
};
use std::borrow::Cow;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Tab completion from the session's grammar and candidate.
struct SessionCompleter(Arc<Mutex<Session>>, fn() -> Env);

impl Completer for SessionCompleter {
    fn complete(&mut self, line: &str, pos: usize) -> reedline::CompletionResult {
        let before = &line[..pos.min(line.len())];
        let (partial, entries) = self.0.lock().unwrap().entries_at(&(self.1)(), before);
        // a partly quoted word is longer in the buffer than its value
        let completions = if !before.ends_with(&partial) {
            Vec::new()
        } else {
            entries
                .into_iter()
                .filter(|e| e.insertable)
                .map(|e| reedline::Suggestion {
                    value: e.label,
                    span: Span::new(before.len() - partial.len(), pos),
                    append_whitespace: true,
                    ..reedline::Suggestion::default()
                })
                .collect()
        };
        reedline::CompletionResult::fresh(completions)
    }
}

/// What was typed or pasted while a command ran. The terminal then turns
/// Enter into a line feed. reedline reads all of that at once, but ends a line
/// there and drops the rest, so it is kept here.
#[derive(Default)]
struct TypedAhead {
    line_ended: bool,
    text: String,
}

impl TypedAhead {
    fn keep(&mut self, event: &ReedlineEvent) {
        match event {
            ReedlineEvent::Submit | ReedlineEvent::Enter => self.text.push('\n'),
            ReedlineEvent::CtrlC => self.text.clear(),
            ReedlineEvent::Edit(edits) => match edits[..] {
                [EditCommand::InsertChar(c)] => self.text.push(c),
                [EditCommand::Backspace] if !self.text.ends_with('\n') => {
                    self.text.pop();
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// The next part, up to the end of a line or a `?`.
    fn next(&mut self) -> String {
        let end = self.text.find(['\n', '?']);
        let end = end.map_or(self.text.len(), |i| i + 1);
        self.text.drain(..end).collect()
    }
}

/// Emacs keys, and `?` for help. The `?` is inserted first: stopping in the
/// middle of pasted text would lose the rest.
struct Keys {
    inner: Emacs,
    /// Makes reedline return.
    interrupt: Arc<AtomicBool>,
    ahead: Arc<Mutex<TypedAhead>>,
}

impl EditMode for Keys {
    fn parse_event(&mut self, event: ReedlineRawEvent) -> ReedlineEvent {
        let event = self.inner.parse_event(event);
        let mut ahead = self.ahead.lock().unwrap();
        if ahead.line_ended {
            ahead.keep(&event);
            return ReedlineEvent::None;
        }
        if event == ReedlineEvent::Submit {
            ahead.line_ended = true;
            self.interrupt.store(true, Ordering::Relaxed);
        }
        if event == ReedlineEvent::Edit(vec![EditCommand::InsertChar('?')]) {
            self.interrupt.store(true, Ordering::Relaxed);
        }
        event
    }

    fn edit_mode(&self) -> PromptEditMode {
        self.inner.edit_mode()
    }
}

/// The prompt as the session words it, in the color of the mode.
struct CliPrompt {
    text: String,
    color: Color,
}

/// Configuration mode stands out, because its commands change the router.
fn color(mode: Mode) -> Color {
    match mode {
        Mode::Operational => Color::LightGreen,
        Mode::Configuration => Color::LightYellow,
    }
}

impl Prompt for CliPrompt {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.text)
    }
    fn get_prompt_color(&self) -> Color {
        self.color
    }
    fn render_prompt_right(&self) -> Cow<'_, str> {
        "".into()
    }
    fn render_prompt_indicator(&self, _: PromptEditMode) -> Cow<'_, str> {
        "".into()
    }
    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        "> ".into()
    }
    fn render_prompt_history_search_indicator(&self, s: PromptHistorySearch) -> Cow<'_, str> {
        format!("(search: {}) ", s.term).into()
    }
}

/// Reads and runs lines from the terminal until the session ends. The line
/// editor needs an `Env` of its own.
pub fn run_repl(registry: &'static Registry, new_env: fn() -> Env) {
    let env = &new_env();
    survive_ctrl_c();
    let session = Arc::new(Mutex::new(Session::interactive(registry)));
    // candidates side by side, on one row if they fit
    let completion_menu = Box::new(
        ColumnarMenu::default()
            .with_name("completion_menu")
            .with_columns(12)
            .with_column_width(None)
            .with_column_padding(2)
            // the completer needs the whole line, not only the word
            .with_input_mode(InputMode::CursorPrefix),
    );
    let mut keybindings = default_emacs_keybindings();
    keybindings.add_binding(
        KeyModifiers::NONE,
        KeyCode::Tab,
        ReedlineEvent::UntilFound(vec![
            ReedlineEvent::Menu("completion_menu".to_string()),
            ReedlineEvent::MenuNext,
        ]),
    );
    // a line feed, see `TypedAhead`
    keybindings.add_binding(
        KeyModifiers::CONTROL,
        KeyCode::Char('j'),
        ReedlineEvent::Submit,
    );
    let interrupt = Arc::new(AtomicBool::new(false));
    let ahead = Arc::new(Mutex::new(TypedAhead::default()));
    let edit_mode = Keys {
        inner: Emacs::new(keybindings),
        interrupt: interrupt.clone(),
        ahead: ahead.clone(),
    };

    let mut line_editor = Reedline::create()
        .with_completer(Box::new(SessionCompleter(session.clone(), new_env)))
        // insert what is certain: the only candidate or the common prefix
        .with_quick_completions(true)
        .with_partial_completions(true)
        .with_menu(ReedlineMenu::EngineCompleter(completion_menu))
        .with_break_signal(interrupt.clone())
        .with_edit_mode(Box::new(edit_mode));

    let mut show_banner = true;
    loop {
        let (prompt, banner) = {
            let mut s = session.lock().unwrap();
            // for the names that Tab offers
            s.sync(env);
            let prompt = CliPrompt {
                text: s.prompt(),
                color: color(s.mode),
            };
            (prompt, s.banner())
        };
        if let (true, Some(banner)) = (show_banner, banner) {
            let _ = writeln!(io::stdout(), "{banner}");
        }
        show_banner = true;
        let typed = ahead.lock().unwrap().next();
        let whole = typed.strip_suffix('\n');
        if !typed.is_empty() {
            let text = whole.unwrap_or(&typed).to_string();
            line_editor.run_edit_commands(&[EditCommand::InsertString(text)]);
            interrupt.store(typed.ends_with('?'), Ordering::Relaxed);
        }
        line_editor = line_editor.with_immediately_accept(whole.is_some());
        let signal = line_editor.read_line(&prompt);
        interrupt.store(false, Ordering::Relaxed);
        ahead.lock().unwrap().line_ended = false;
        let line = match signal {
            Ok(Signal::Success(line)) => line,
            Ok(Signal::ExternalBreak(buffer)) => {
                let before = &buffer[..line_editor.current_insertion_point()];
                match before.strip_suffix('?') {
                    Some(before) if !in_quotes(before) => {
                        line_editor.run_edit_commands(&[EditCommand::Backspace]);
                        let help = session.lock().unwrap().help(env, before);
                        let _ = write!(io::stdout(), "\n{help}");
                    }
                    _ => show_banner = false,
                }
                continue;
            }
            Ok(Signal::CtrlC) => continue,
            // Like `exit`: configuration mode does not drop changes silently.
            Ok(Signal::CtrlD) => "exit".to_string(),
            // Signal is non-exhaustive; ignore future informational signals.
            Ok(_) => continue,
            Err(e) => {
                eprintln!("error: {e}");
                break;
            }
        };
        let mut s = session.lock().unwrap();
        if s.process_line(env, &mut io::stdout(), &line).flow == Flow::Quit {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_ahead_text_is_kept_line_by_line() {
        let mut ahead = TypedAhead::default();
        let key = |c| ReedlineEvent::Edit(vec![EditCommand::InsertChar(c)]);
        for c in "configurx".chars() {
            ahead.keep(&key(c));
        }
        ahead.keep(&ReedlineEvent::Edit(vec![EditCommand::Backspace]));
        ahead.keep(&key('e'));
        ahead.keep(&ReedlineEvent::Submit);
        for c in "set ?sys".chars() {
            ahead.keep(&key(c));
        }
        let parts: Vec<String> = (0..4).map(|_| ahead.next()).collect();
        assert_eq!(parts, ["configure\n", "set ?", "sys", ""]);
        ahead.keep(&key('x'));
        ahead.keep(&ReedlineEvent::CtrlC);
        assert_eq!(ahead.next(), "");
    }
}
