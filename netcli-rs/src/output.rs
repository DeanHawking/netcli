//! What commands answer.

/// The text to show, or why the command failed.
pub type Done = Result<String, String>;

/// Text to show the user, and whether the command succeeded.
pub struct Output {
    pub text: String,
    pub ok: bool,
}

impl Output {
    pub fn success(text: impl Into<String>) -> Output {
        let text = text.into();
        Output { text, ok: true }
    }

    pub fn failure(text: impl Into<String>) -> Output {
        let text = text.into();
        Output { text, ok: false }
    }
}

impl From<Done> for Output {
    fn from(done: Done) -> Output {
        match done {
            Ok(text) => Output::success(text),
            Err(text) => Output::failure(text),
        }
    }
}
