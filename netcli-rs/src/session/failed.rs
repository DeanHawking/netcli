//! Lines that changed nothing because they were refused.
use std::time::{Duration, Instant};

/// Who waits this long before the next line has read the answer.
const SEEN: Duration = Duration::from_secs(1);

/// The refused changes since the last commit. Among pasted lines they are
/// easily missed, and half of a firewall is worse than none.
#[derive(Default)]
pub(super) struct FailedLines {
    lines: Vec<String>,
    /// When the last line was answered, if it failed.
    since: Option<Instant>,
}

impl FailedLines {
    /// Another line comes. Somebody at the terminal may have read the answer
    /// to the one before.
    pub(super) fn next_line(&mut self, interactive: bool) {
        let since = self.since.take();
        if interactive && since.is_some_and(|t| t.elapsed() > SEEN) {
            self.lines.pop();
        }
    }

    pub(super) fn add(&mut self, line: &str) {
        self.lines.push(line.into());
        self.since = Some(Instant::now());
    }

    pub(super) fn clear(&mut self) {
        *self = FailedLines::default();
    }

    /// Why `commit` has to wait. Somebody at the terminal is only told once.
    pub(super) fn objection(&mut self, interactive: bool) -> Option<String> {
        if self.lines.is_empty() {
            return None;
        }
        let lines = self.lines.join("\n  ");
        let again = match interactive {
            true => ", or repeat 'commit' to apply the rest",
            false => "",
        };
        if interactive {
            self.clear();
        }
        Some(format!(
            "These lines failed:\n  {lines}\nNothing was changed. Correct them{again}."
        ))
    }
}
