//! Runs the `cuecard` command, which owns the library and the clipboard.

use std::{
    collections::HashMap,
    env,
    io::{self, Write},
    path::PathBuf,
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

const PROGRAM: &str = "cuecard";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Prompt {
    pub id: i64,
    pub title: Option<String>,
    /// What to call the prompt in the list: its title, or else its first non-blank line.
    pub label: String,
    pub body: String,
    pub tags: Vec<String>,
    pub choices: Vec<Choice>,
    pub copy_count: i64,
}

/// A part that a prompt leaves open. Its text says where, as `{{name}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub name: String,
    pub options: Vec<String>,
    /// One of the options. Only a choice without options has none.
    pub default: Option<String>,
}

/// The words you picked for this copy, by the name of the choice.
pub type Picks = HashMap<String, String>;

/// What you changed, and only that: saving a new title must not bring back text
/// that has been changed elsewhere since.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub title: Option<String>,
    pub text: Option<String>,
    pub tags: Option<String>,
    pub choices: Option<Vec<Choice>>,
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
    fn add(&self, draft: &Draft) -> Result<Prompt, Error>;
    /// Leaves what isn't in the draft as it is.
    fn edit(&self, id: i64, draft: &Draft) -> Result<Prompt, Error>;
    fn delete(&self, id: i64) -> Result<Prompt, Error>;
    /// Puts the text of the prompt on the clipboard, with the picks in it, and counts the
    /// copy. The text is the one given here, whatever is saved by now.
    fn copy(&self, prompt: &Prompt, picks: &Picks) -> Result<Prompt, Error>;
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

    fn save(&self, command: &[&str], draft: &Draft) -> Result<Prompt, Error> {
        let choices = draft.choices.as_ref().map(|it| json!(it).to_string());
        let mut args = command.to_vec();
        // You see what doesn't match while you edit, and can save it before it does.
        args.push("--allow-mismatch");
        if let Some(title) = &draft.title {
            args.extend(["--title", title]);
        }
        if let Some(tags) = &draft.tags {
            args.extend(["--tags", tags]);
        }
        if let Some(choices) = &choices {
            args.extend(["--choices", choices]);
        }
        self.run(&args, draft.text.as_deref().unwrap_or_default())
    }
}

impl Library for Cli {
    fn list(&self, query: &str) -> Result<Vec<Prompt>, Error> {
        self.run(&["list", "--query", query], "")
    }

    fn add(&self, draft: &Draft) -> Result<Prompt, Error> {
        self.save(&["add"], draft)
    }

    fn edit(&self, id: i64, draft: &Draft) -> Result<Prompt, Error> {
        let id = id.to_string();
        let mut command = vec!["edit", &id];
        if draft.text.is_some() {
            command.push("--stdin");
        }
        self.save(&command, draft)
    }

    fn delete(&self, id: i64) -> Result<Prompt, Error> {
        self.run(&["delete", &id.to_string()], "")
    }

    fn copy(&self, prompt: &Prompt, picks: &Picks) -> Result<Prompt, Error> {
        let id = prompt.id.to_string();
        let choices = json!(prompt.choices).to_string();
        let mut args = vec!["copy", &id, "--stdin", "--choices", &choices];
        // The command rejects a pick for a choice that is gone, and one can be left over.
        let known = prompt.choices.iter();
        let picks: Vec<_> = known
            .filter_map(|it| Some(format!("{}={}", it.name, picks.get(&it.name)?)))
            .collect();
        for pick in &picks {
            args.extend(["--set", pick]);
        }
        self.run(&args, &prompt.body)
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
        // Answers with what it was given: each argument as a tag, the input as text.
        fs::write(
            &program,
            r#"#!/bin/sh
if [ "$1" = delete ]; then
    echo '{"error":{"code":"library","message":"the disk is full"}}' >&2
    exit 1
fi
if [ "$1" = list ]; then list=1; fi
for arg; do args="$args,\"$(printf %s "$arg" | sed 's/"/\\"/g')\""; done
prompt=$(printf '{"id":7,"title":null,"label":"","body":"%s","tags":[%s],"choices":[],"copy_count":0}' "$(cat)" "${args#,}")
if [ "$list" ]; then echo "[$prompt]"; else echo "$prompt"; fi
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let cli = Cli { program };
        let given = |prompt: Prompt| (prompt.tags.join(" "), prompt.body);
        let draft = Draft::default;

        let found = cli.list("bugs").unwrap().remove(0);
        assert_eq!(given(found), ("list --query bugs".into(), "".into()));
        let new = Draft {
            title: Some("Review".into()),
            text: Some("Find bugs.".into()),
            tags: Some("#git".into()),
            ..draft()
        };
        assert_eq!(
            given(cli.add(&new).unwrap()),
            (
                "add --allow-mismatch --title Review --tags #git".into(),
                "Find bugs.".into()
            )
        );
        let choices = Some(vec![Choice {
            name: "Where".into(),
            options: vec!["this repo".into()],
            default: Some("this repo".into()),
        }]);
        let json = r#"[{"name":"Where","options":["this repo"],"default":"this repo"}]"#;
        for (changes, args, text) in [
            (
                Draft {
                    title: Some("Review".into()),
                    ..draft()
                },
                "edit 7 --allow-mismatch --title Review",
                "",
            ),
            (
                Draft {
                    tags: Some("#git".into()),
                    ..draft()
                },
                "edit 7 --allow-mismatch --tags #git",
                "",
            ),
            (
                Draft {
                    text: Some("Find bugs.".into()),
                    ..draft()
                },
                "edit 7 --stdin --allow-mismatch",
                "Find bugs.",
            ),
            (
                Draft {
                    choices: choices.clone(),
                    ..draft()
                },
                &format!("edit 7 --allow-mismatch --choices {json}"),
                "",
            ),
        ] {
            let edited = cli.edit(7, &changes).unwrap();
            assert_eq!(given(edited), (args.into(), text.into()));
        }
        let prompt = Prompt {
            id: 7,
            title: None,
            label: "".into(),
            body: "Find bugs.".into(),
            tags: Vec::new(),
            choices: choices.clone().unwrap(),
            copy_count: 0,
        };
        let picks = ["Where", "Gone"].map(|name| (name.into(), "the docs".into()));
        let copied = cli.copy(&prompt, &picks.into()).unwrap();
        let args = format!("copy 7 --stdin --choices {json} --set Where=the docs");
        assert_eq!(given(copied), (args, "Find bugs.".into()));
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
