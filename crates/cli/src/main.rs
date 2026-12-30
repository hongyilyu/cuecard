//! The `cuecard` command: the prompt library's storage, search and clipboard.

mod choices;
mod clipboard;
mod error;
mod library;
mod search;

use std::{
    env,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use clap::{Args, Parser, Subcommand, error::ErrorKind};
use serde::Serialize;
use serde_json::json;

use crate::{
    choices::{Choices, Pick},
    error::Error,
    library::{Library, Text},
};

/// Manage and copy the prompts in your Cuecard library.
///
/// Results are JSON on standard output. Failures are JSON on standard error.
/// Set CUECARD_DB to a file path to use a different library.
#[derive(Parser)]
#[command(name = "cuecard", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List prompts, most copied first, or most relevant first with a query
    List {
        /// Keep only prompts matching this fzf search
        ///
        /// Words match fuzzily in the title, the tags or the text, and all of them
        /// must match. Use 'word for an exact match, ^word and word$ for the start
        /// and end, !word to exclude, and a | b for either.
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        query: String,
        /// Keep only prompts with all of these tags, like "git review"
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        tags: String,
    },
    /// Show one prompt
    Show {
        /// The prompt's ID, as shown by `list`
        id: i64,
    },
    /// Save a new prompt, reading its text from standard input
    Add {
        /// What lists call the prompt, instead of its first non-blank line
        #[arg(long, allow_hyphen_values = true)]
        title: Option<String>,
        /// Tags to find the prompt by, separated by spaces or commas
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        tags: String,
        /// What to pick for each {{name}} in the text, as a JSON array
        ///
        /// Like [{"name": "Where", "options": ["this repo", "the open PR"]}]. A copy
        /// uses the first option, or the one in "default", unless told otherwise.
        /// Leave out the options for something that is different each time. Within single
        /// quotes in a shell, write an apostrophe as \u0027.
        #[arg(long, value_name = "JSON")]
        choices: Option<Choices>,
        /// Save it even if the text has a {{name}} without a choice, or a choice isn't in
        /// the text
        ///
        /// Otherwise that is an error, because it is usually a typo. Prompts about
        /// templates need this.
        #[arg(long)]
        allow_mismatch: bool,
    },
    /// Change a saved prompt's title, tags, choices or text
    Edit {
        /// The prompt's ID, as shown by `list`
        id: i64,
        #[command(flatten)]
        changes: EditArgs,
        /// Save the text and the choices even if they don't match, as for `add`
        #[arg(long)]
        allow_mismatch: bool,
    },
    /// Delete a prompt and print what it was
    Delete {
        /// The prompt's ID, as shown by `list`
        id: i64,
    },
    /// Copy a prompt to the clipboard and count the copy
    Copy {
        /// The prompt's ID, as shown by `list`
        id: i64,
        /// Use this value for {{name}}, instead of the default. Can be repeated
        #[arg(long, value_name = "NAME=VALUE", allow_hyphen_values = true)]
        set: Vec<Pick>,
        /// Copy the text on standard input instead, without saving it
        #[arg(long)]
        stdin: bool,
        /// The choices for each {{name}} in that text, written as for `add`
        ///
        /// Without it, that text is copied as it is.
        #[arg(long, value_name = "JSON", requires = "stdin")]
        choices: Option<Choices>,
    },
    /// Serve the clipboard until something else is copied
    #[cfg(target_os = "linux")]
    #[command(name = clipboard::HOLD_COMMAND, hide = true)]
    HoldClipboard,
}

#[derive(Args)]
#[group(required = true, multiple = true)]
struct EditArgs {
    /// The new title. A blank one removes it
    #[arg(long, allow_hyphen_values = true)]
    title: Option<String>,
    /// The new tags, in place of the old ones. A blank value removes them
    #[arg(long, allow_hyphen_values = true)]
    tags: Option<String>,
    /// The new choices, in place of the old ones, written as for `add`. [] removes them
    #[arg(long, value_name = "JSON")]
    choices: Option<Choices>,
    /// Replace the text with standard input
    #[arg(long)]
    stdin: bool,
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        // Asking for help or the version, or giving no command, gets plain text.
        Err(error)
            if !error.use_stderr()
                || error.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand =>
        {
            error.exit()
        }
        Err(error) => {
            report("usage", error.to_string().trim_end());
            return ExitCode::from(2);
        }
    };
    match run(cli.command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            report(error.code(), &error.to_string());
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<(), Error> {
    match command {
        Command::List { query, tags } => print(&open_library()?.list(&query, &tags)?),
        Command::Show { id } => print(&open_library()?.show(id)?),
        Command::Add {
            title,
            tags,
            choices,
            allow_mismatch,
        } => {
            let body = read_stdin()?;
            if !allow_mismatch {
                choices
                    .as_ref()
                    .unwrap_or(&Choices::default())
                    .check(&body)?;
            }
            print(&open_library()?.add(title.as_deref(), &tags, choices.as_ref(), &body)?)
        }
        Command::Edit {
            id,
            changes,
            allow_mismatch,
        } => {
            let body = changes.stdin.then(read_stdin).transpose()?;
            let library = open_library()?;
            // Skipped for a new title or new tags, so that a prompt saved anyway can get them.
            if !allow_mismatch && (body.is_some() || changes.choices.is_some()) {
                let saved = library.show(id)?;
                let choices = changes.choices.as_ref().unwrap_or(&saved.choices);
                choices.check(body.as_deref().unwrap_or(&saved.body))?;
            }
            print(&library.edit(
                id,
                changes.title.as_deref(),
                changes.tags.as_deref(),
                changes.choices.as_ref(),
                body.as_deref(),
            )?)
        }
        Command::Delete { id } => print(&open_library()?.delete(id)?),
        Command::Copy {
            id,
            set,
            stdin,
            choices,
        } => {
            let draft = stdin.then(read_stdin).transpose()?;
            let text = match &draft {
                Some(draft) => Text::Draft(draft, choices.unwrap_or_default(), &set),
                None => Text::Saved(&set),
            };
            print(&open_library()?.copy(id, text, clipboard::set_text)?)
        }
        #[cfg(target_os = "linux")]
        Command::HoldClipboard => Ok(clipboard::hold()?),
    }
}

fn open_library() -> Result<Library, Error> {
    let path = match env::var_os("CUECARD_DB").filter(|path| !path.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => dirs::data_dir()
            .ok_or(Error::NoDataDirectory)?
            .join("cuecard/library.sqlite3"),
    };
    Library::open(&path)
}

/// The text of a prompt, which is never blank.
fn read_stdin() -> Result<String, Error> {
    let text = io::read_to_string(io::stdin()).map_err(Error::Input)?;
    if text.trim().is_empty() {
        return Err(Error::EmptyText);
    }
    Ok(text)
}

fn print(value: &impl Serialize) -> Result<(), Error> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, value).map_err(|error| Error::Output(error.into()))?;
    writeln!(stdout).map_err(Error::Output)
}

fn report(code: &str, message: &str) {
    let error = json!({ "error": { "code": code, "message": message } });
    // Nothing is left to tell if standard error is gone too.
    let _ = writeln!(io::stderr(), "{error}");
}
