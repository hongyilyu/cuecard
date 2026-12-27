//! Runs the `cuecard` command, which owns the library and the clipboard.

use std::{
    env,
    io::{self, Write},
    path::PathBuf,
    process::{Command, Stdio},
};

use serde::{Deserialize, de::DeserializeOwned};

const PROGRAM: &str = "cuecard";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Prompt {
    pub id: i64,
    pub title: Option<String>,
    /// What to call the prompt in the list: its title, or else its first non-blank line.
    pub label: String,
    pub body: String,
    pub copy_count: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the `{PROGRAM}` command isn't installed next to this app or on your PATH")]
    Missing,
    #[error("the `{PROGRAM}` command didn't run: {0}")]
    Run(#[from] io::Error),
    /// The command's own account of what went wrong.
    #[error("{0}")]
    Failed(String),
    #[error("the `{PROGRAM}` command gave an answer this app doesn't understand")]
    Unexpected,
}

/// What the window needs from the prompt library. Every call blocks.
pub trait Library: Send + Sync + 'static {
    /// Prompts matching `query`, best first. An empty query lists them all.
    fn list(&self, query: &str) -> Result<Vec<Prompt>, Error>;
    fn add(&self, title: &str, body: &str) -> Result<Prompt, Error>;
    fn edit(&self, id: i64, title: &str, body: &str) -> Result<Prompt, Error>;
    fn delete(&self, id: i64) -> Result<Prompt, Error>;
    /// Puts `text` on the clipboard and counts the copy, leaving the saved text alone.
    fn copy(&self, id: i64, text: &str) -> Result<Prompt, Error>;
}

pub struct Cli {
    program: PathBuf,
}

impl Cli {
    /// Prefers the command installed beside this app: one started from the Dock or
    /// a desktop shortcut doesn't get the PATH your terminal has.
    pub fn locate() -> Self {
        let beside = env::current_exe()
            .ok()
            .map(|app| app.with_file_name(PROGRAM))
            .filter(|program| program.is_file());
        Self {
            program: beside.unwrap_or_else(|| PROGRAM.into()),
        }
    }

    fn run<T: DeserializeOwned>(&self, args: &[&str], stdin: &str) -> Result<T, Error> {
        let mut child = Command::new(&self.program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => Error::Missing,
                _ => Error::Run(error),
            })?;
        // A command that fails before reading its input closes the pipe, and then
        // says why on standard error.
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin.as_bytes());
        }
        let output = child.wait_with_output()?;
        if output.status.success() {
            return serde_json::from_slice(&output.stdout).map_err(|_| Error::Unexpected);
        }
        let failure: Failure =
            serde_json::from_slice(&output.stderr).map_err(|_| Error::Unexpected)?;
        Err(Error::Failed(failure.error.message))
    }
}

impl Library for Cli {
    fn list(&self, query: &str) -> Result<Vec<Prompt>, Error> {
        self.run(&["list", "--query", query], "")
    }

    fn add(&self, title: &str, body: &str) -> Result<Prompt, Error> {
        self.run(&["add", "--title", title], body)
    }

    fn edit(&self, id: i64, title: &str, body: &str) -> Result<Prompt, Error> {
        self.run(
            &["edit", &id.to_string(), "--title", title, "--stdin"],
            body,
        )
    }

    fn delete(&self, id: i64) -> Result<Prompt, Error> {
        self.run(&["delete", &id.to_string()], "")
    }

    fn copy(&self, id: i64, text: &str) -> Result<Prompt, Error> {
        self.run(&["copy", &id.to_string(), "--stdin"], text)
    }
}

#[derive(Deserialize)]
struct Failure {
    error: FailureDetail,
}

#[derive(Deserialize)]
struct FailureDetail {
    message: String,
}
