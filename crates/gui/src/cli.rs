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
    pub tags: Vec<String>,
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
    fn add(&self, title: &str, tags: &str, body: &str) -> Result<Prompt, Error>;
    /// `None` leaves what is saved as it is.
    fn edit(
        &self,
        id: i64,
        title: Option<&str>,
        tags: Option<&str>,
        body: Option<&str>,
    ) -> Result<Prompt, Error>;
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

    fn add(&self, title: &str, tags: &str, body: &str) -> Result<Prompt, Error> {
        self.run(&["add", "--title", title, "--tags", tags], body)
    }

    fn edit(
        &self,
        id: i64,
        title: Option<&str>,
        tags: Option<&str>,
        body: Option<&str>,
    ) -> Result<Prompt, Error> {
        let id = id.to_string();
        let mut args = vec!["edit", &id];
        if let Some(title) = title {
            args.extend(["--title", title]);
        }
        if let Some(tags) = tags {
            args.extend(["--tags", tags]);
        }
        if body.is_some() {
            args.push("--stdin");
        }
        self.run(&args, body.unwrap_or_default())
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

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    use super::*;

    /// One test, because a script can't start while another thread's child still
    /// has it open for writing.
    #[test]
    fn passes_everything_on_to_the_command() {
        let directory = tempfile::tempdir().unwrap();
        let program = directory.path().join("cuecard");
        // Answers with what it was given: the arguments as title, the input as text.
        fs::write(
            &program,
            r#"#!/bin/sh
if [ "$1" = delete ]; then
    echo '{"error":{"code":"library","message":"the disk is full"}}' >&2
    exit 1
fi
prompt=$(printf '{"id":7,"title":"%s","label":"","body":"%s","tags":[],"copy_count":0}' "$*" "$(cat)")
if [ "$1" = list ]; then echo "[$prompt]"; else echo "$prompt"; fi
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let cli = Cli { program };
        let given = |prompt: Prompt| (prompt.title.unwrap(), prompt.body);

        let found = cli.list("bugs").unwrap().remove(0);
        assert_eq!(given(found), ("list --query bugs".into(), "".into()));
        let added = cli.add("Review", "#git", "Find bugs.").unwrap();
        assert_eq!(
            given(added),
            ("add --title Review --tags #git".into(), "Find bugs.".into())
        );
        let renamed = cli.edit(7, Some("Review"), None, None).unwrap();
        assert_eq!(given(renamed), ("edit 7 --title Review".into(), "".into()));
        let tagged = cli.edit(7, None, Some("#git"), None).unwrap();
        assert_eq!(given(tagged), ("edit 7 --tags #git".into(), "".into()));
        let rewritten = cli.edit(7, None, None, Some("Find bugs.")).unwrap();
        assert_eq!(
            given(rewritten),
            ("edit 7 --stdin".into(), "Find bugs.".into())
        );
        let copied = cli.copy(7, "Find bugs.").unwrap();
        assert_eq!(
            given(copied),
            ("copy 7 --stdin".into(), "Find bugs.".into())
        );
        assert_eq!(cli.delete(7).unwrap_err().to_string(), "the disk is full");
    }

    #[test]
    fn says_when_the_command_is_missing() {
        let cli = Cli {
            program: "/nowhere/cuecard".into(),
        };
        assert!(matches!(cli.list(""), Err(Error::Missing)));
    }
}
