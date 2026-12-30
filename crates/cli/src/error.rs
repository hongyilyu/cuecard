use std::io;

use crate::clipboard::ClipboardError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no prompt has the ID {0}")]
    NotFound(i64),
    #[error("the prompt text is empty")]
    EmptyText,
    #[error("{}. Make the text and --choices match, both in one command. Only if this is on purpose, as in a prompt about templates, add --allow-mismatch", .0.join("; "))]
    Mismatch(Vec<String>),
    #[error("there is no choice named `{0}`, only [{1}]")]
    UnknownChoice(String, String),
    #[error("give a value with --set \"name=value\" for: {}", .0.join(", "))]
    MissingValue(Vec<String>),
    #[error("couldn't read the text from standard input: {0}")]
    Input(#[source] io::Error),
    #[error("couldn't copy to the clipboard: {0}")]
    Clipboard(#[from] ClipboardError),
    #[error("couldn't find a data directory for the library; set CUECARD_DB to a file path")]
    NoDataDirectory,
    #[error("couldn't create the library: {0}")]
    Create(#[source] io::Error),
    #[error("this library was saved by a newer version of Cuecard")]
    NewerLibrary,
    #[error("this file isn't a Cuecard library")]
    NotALibrary,
    #[error("the library failed: {0}")]
    Library(#[from] rusqlite::Error),
    #[error("couldn't write the result: {0}")]
    Output(#[source] io::Error),
}

impl Error {
    /// The stable name callers match on. The message can change, this can't.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "not_found",
            Self::EmptyText => "empty_text",
            Self::Mismatch(_) => "mismatch",
            Self::UnknownChoice(..) => "unknown_choice",
            Self::MissingValue(_) => "missing_value",
            Self::Input(_) => "invalid_input",
            Self::Clipboard(_) => "clipboard",
            Self::NoDataDirectory
            | Self::Create(_)
            | Self::NewerLibrary
            | Self::NotALibrary
            | Self::Library(_) => "library",
            Self::Output(_) => "output",
        }
    }
}
