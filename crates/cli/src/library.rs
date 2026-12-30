//! The prompt library, stored in one SQLite file.

use std::{
    cmp::Reverse,
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{self, Path},
    time::Duration,
};

use nucleo_matcher::Matcher;
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Row, ToSql, Transaction, TransactionBehavior,
    named_params, types::FromSql,
};
use serde::Serialize;

use crate::{
    choices::{Choices, Part, Pick},
    clipboard::ClipboardError,
    error::Error,
    search::Query,
};

/// "CueC" in ASCII. Marks a SQLite file as ours, so that no other app's is touched.
const APPLICATION_ID: i64 = 0x4375_6543;
/// What makes each version of a library into the next, starting from version 1. The
/// first change to an older library upgrades it, so that looking at one needs no
/// permission to write. An older `cuecard` that was already waiting for the lock writes
/// after this. It doesn't know the new column, so that needs a default.
const UPGRADES: [&str; 2] = [
    "ALTER TABLE prompts ADD COLUMN tags TEXT NOT NULL DEFAULT '';",
    "ALTER TABLE prompts ADD COLUMN choices TEXT NOT NULL DEFAULT '[]';",
];
const SCHEMA_VERSION: i64 = 1 + UPGRADES.len() as i64;

/// The prompt that every new library starts with. It asks an agent to save a prompt. The
/// README has a command that adds the same one to an older library.
const STARTER: &str = include_str!("starter.md");
const STARTER_CHOICES: &str = r#"[{"name": "What", "options": ["the prompt I typed above", "a prompt that sums up this thread"]}]"#;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Prompt {
    pub id: i64,
    pub title: Option<String>,
    /// What to call the prompt in a list: its title, or else its first non-blank line.
    pub label: String,
    pub body: String,
    /// The body in pieces, for showing it with other values than the defaults.
    pub parts: Vec<Part>,
    /// Each one is a lowercase word.
    pub tags: Vec<String>,
    pub choices: Choices,
    pub copy_count: i64,
}

/// What a copy puts on the clipboard.
#[derive(Debug)]
pub enum Text<'a> {
    /// The saved text, with these values in place of the defaults.
    Saved(&'a [Pick]),
    /// This text, with values for these choices in it.
    Draft(&'a str, Choices, &'a [Pick]),
}

impl Prompt {
    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        let title: Option<String> = row.get("title")?;
        let body: String = row.get("body")?;
        let choices: Choices = newer_column(row, "choices")?;
        let parts = choices.parts(&body);
        let text = choices.preview(&parts);
        let label = title
            .as_deref()
            .or_else(|| text.lines().map(str::trim).find(|line| !line.is_empty()))
            .unwrap_or_default()
            .to_owned();
        Ok(Self {
            id: row.get("id")?,
            title,
            label,
            body,
            parts,
            tags: newer_column::<String>(row, "tags")?
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            choices,
            copy_count: row.get("copy_count")?,
        })
    }
}

/// A column that a library from an older version doesn't have yet.
fn newer_column<T: FromSql + Default>(row: &Row, name: &str) -> rusqlite::Result<T> {
    match row.get(name) {
        Err(rusqlite::Error::InvalidColumnName(_)) => Ok(T::default()),
        value => value,
    }
}

pub struct Library {
    connection: Connection,
}

impl Library {
    /// Opens the library at `path`, creating it on first use.
    pub fn open(path: &Path) -> Result<Self, Error> {
        // SQLite reads names like `file:x` and `:memory:` in its own way, but an
        // absolute path is always a file.
        let path = path::absolute(path).map_err(Error::Create)?;
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory).map_err(Error::Create)?;
        }
        // Prompts can be private, so a new library is only for its owner.
        if !path.exists() {
            OpenOptions::new()
                .append(true)
                .create(true)
                .mode(0o600)
                .open(&path)
                .map_err(Error::Create)?;
        }
        Self::prepare(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?)
    }

    fn prepare(mut connection: Connection) -> Result<Self, Error> {
        connection.busy_timeout(Duration::from_secs(5))?;
        if is_new(&connection)? {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Another first run may have created the library while this one waited.
            if is_new(&transaction)? {
                // AUTOINCREMENT never reuses an ID, so one held by an open window
                // can't come to mean a different prompt.
                transaction.execute_batch(
                    "CREATE TABLE prompts (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        title TEXT,
                        body TEXT NOT NULL,
                        copy_count INTEGER NOT NULL DEFAULT 0
                    ) STRICT;",
                )?;
                transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
                transaction.pragma_update(None, "user_version", 1)?;
                upgrade(&transaction)?;
                transaction.execute(
                    "INSERT INTO prompts (title, tags, choices, body)
                     VALUES ('Save a prompt to Cuecard', 'cuecard', ?1, ?2)",
                    [STARTER_CHOICES, STARTER],
                )?;
            }
            transaction.commit()?;
        }
        version(&connection)?;
        Ok(Self { connection })
    }

    /// Makes one change with the library locked, which is the only time its version
    /// can't change. A dropped transaction undoes everything, the upgrade too.
    fn write(
        &self,
        behavior: TransactionBehavior,
        change: impl FnOnce(&Connection) -> Result<Prompt, Error>,
    ) -> Result<Prompt, Error> {
        let transaction = Transaction::new_unchecked(&self.connection, behavior)?;
        upgrade(&transaction)?;
        let prompt = change(&transaction)?;
        transaction.commit()?;
        Ok(prompt)
    }

    /// Prompts with all of the `tags` that match `query`, most relevant first. Equally
    /// relevant ones, and so the whole library when `query` is empty, go by copy
    /// count, then newest.
    pub fn list(&self, query: &str, tags: &str) -> Result<Vec<Prompt>, Error> {
        let query = Query::parse(query);
        let tags = tag_names(tags);
        let mut matcher = Matcher::default();
        let mut statement = self
            .connection
            .prepare("SELECT * FROM prompts ORDER BY copy_count DESC, id DESC")?;
        let mut matches = Vec::new();
        for prompt in statement.query_map([], Prompt::from_row)? {
            let prompt = prompt?;
            if !tags.iter().all(|tag| prompt.tags.contains(tag)) {
                continue;
            }
            if let Some(relevance) = query.relevance(
                &mut matcher,
                prompt.title.as_deref(),
                &prompt.tags,
                &prompt.choices.preview(&prompt.parts),
            ) {
                matches.push((relevance, prompt));
            }
        }
        // A stable sort, so ties keep the order they were read in.
        matches.sort_by_key(|(relevance, _)| Reverse(*relevance));
        Ok(matches.into_iter().map(|(_, prompt)| prompt).collect())
    }

    pub fn show(&self, id: i64) -> Result<Prompt, Error> {
        one(
            &self.connection,
            id,
            "SELECT * FROM prompts WHERE id = :id",
            named_params! { ":id": id },
        )
    }

    /// The text and the choices have to match, unless `allow_mismatch`.
    pub fn add(
        &self,
        title: Option<&str>,
        tags: &str,
        choices: Option<&Choices>,
        body: &str,
        allow_mismatch: bool,
    ) -> Result<Prompt, Error> {
        reject_blank(body)?;
        self.write(TransactionBehavior::Immediate, |connection| {
            let prompt = connection.query_one(
                "INSERT INTO prompts (title, tags, choices, body)
                 VALUES (:title, :tags, coalesce(:choices, '[]'), :body)
                 RETURNING *",
                named_params! {
                    ":title": title.and_then(clean_title),
                    ":tags": tag_names(tags).join(" "),
                    ":choices": choices,
                    ":body": body,
                },
                Prompt::from_row,
            )?;
            if !allow_mismatch {
                prompt.choices.check(&prompt.body)?;
            }
            Ok(prompt)
        })
    }

    /// `None` keeps what is saved. A blank title, blank tags or no choices remove the
    /// saved ones. A new text or new choices have to match the rest, as in `add`.
    pub fn edit(
        &self,
        id: i64,
        title: Option<&str>,
        tags: Option<&str>,
        choices: Option<&Choices>,
        body: Option<&str>,
        allow_mismatch: bool,
    ) -> Result<Prompt, Error> {
        if let Some(body) = body {
            reject_blank(body)?;
        }
        self.write(TransactionBehavior::Immediate, |connection| {
            let prompt = one(
                connection,
                id,
                "UPDATE prompts
                 SET title = iif(:sets_title, :title, title),
                     tags = coalesce(:tags, tags),
                     choices = coalesce(:choices, choices),
                     body = coalesce(:body, body)
                 WHERE id = :id
                 RETURNING *",
                named_params! {
                    ":id": id,
                    ":sets_title": title.is_some(),
                    ":title": title.and_then(clean_title),
                    ":tags": tags.map(|tags| tag_names(tags).join(" ")),
                    ":choices": choices,
                    ":body": body,
                },
            )?;
            if !allow_mismatch && (choices.is_some() || body.is_some()) {
                prompt.choices.check(&prompt.body)?;
            }
            Ok(prompt)
        })
    }

    /// Removes the prompt and returns it as it was.
    pub fn delete(&self, id: i64) -> Result<Prompt, Error> {
        self.write(TransactionBehavior::Immediate, |connection| {
            one(
                connection,
                id,
                "DELETE FROM prompts WHERE id = :id RETURNING *",
                named_params! { ":id": id },
            )
        })
    }

    /// Hands the text to `set_clipboard` and counts the copy. What is saved never
    /// changes.
    pub fn copy(
        &self,
        id: i64,
        text: Text,
        set_clipboard: impl FnOnce(&str) -> Result<(), ClipboardError>,
    ) -> Result<Prompt, Error> {
        if let Text::Draft(draft, ..) = &text {
            reject_blank(draft)?;
        }
        // Count first, commit last: a library that can't be written leaves the
        // clipboard alone, and a failed copy rolls the count back. An exclusive
        // lock keeps readers from blocking the commit.
        self.write(TransactionBehavior::Exclusive, |connection| {
            let prompt = one(
                connection,
                id,
                "UPDATE prompts SET copy_count = copy_count + 1 WHERE id = :id RETURNING *",
                named_params! { ":id": id },
            )?;
            let text = match text {
                Text::Saved(picks) => prompt.choices.fill(&prompt.body, picks)?,
                Text::Draft(draft, choices, picks) => choices.fill(draft, picks)?,
            };
            set_clipboard(&text)?;
            Ok(prompt)
        })
    }
}

/// The prompt that `sql` finds or changes, which is the one with this ID.
fn one(
    connection: &Connection,
    id: i64,
    sql: &str,
    params: &[(&str, &dyn ToSql)],
) -> Result<Prompt, Error> {
    connection
        .query_one(sql, params, Prompt::from_row)
        .optional()?
        .ok_or(Error::NotFound(id))
}

/// Whether nothing has been stored in the file yet.
fn is_new(connection: &Connection) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT application_id = 0 AND user_version = 0
             AND NOT EXISTS (SELECT * FROM sqlite_schema)
         FROM pragma_application_id, pragma_user_version",
        [],
        |row| row.get(0),
    )
}

/// The version of a library this `cuecard` can use.
fn version(connection: &Connection) -> Result<i64, Error> {
    let pragma = |name| connection.pragma_query_value(None, name, |row| row.get(0));
    match (pragma("application_id")?, pragma("user_version")?) {
        (APPLICATION_ID, version @ 1..=SCHEMA_VERSION) => Ok(version),
        (APPLICATION_ID, _) => Err(Error::NewerLibrary),
        _ => Err(Error::NotALibrary),
    }
}

/// Brings a library up to this version, inside a transaction that locks it.
fn upgrade(connection: &Connection) -> Result<(), Error> {
    let version = version(connection)?;
    if version < SCHEMA_VERSION {
        for upgrade in &UPGRADES[version as usize - 1..] {
            connection.execute_batch(upgrade)?;
        }
        connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    Ok(())
}

fn reject_blank(text: &str) -> Result<(), Error> {
    if text.trim().is_empty() {
        return Err(Error::EmptyText);
    }
    Ok(())
}

fn clean_title(title: &str) -> Option<&str> {
    Some(title.trim()).filter(|title| !title.is_empty())
}

/// Reads tags as someone writes them: "Git, review" is `git` and `review`.
fn tag_names(tags: &str) -> Vec<String> {
    let mut names = Vec::new();
    for name in tags.split(|letter: char| letter.is_whitespace() || letter == ',') {
        // Other apps write tags as #git.
        let name = name.trim_start_matches('#').to_lowercase();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const SAVED: Text = Text::Saved(&[]);

    fn draft(text: &str) -> Text<'_> {
        Text::Draft(text, Choices::default(), &[])
    }

    /// Without the prompt that a new library starts with.
    fn library() -> Library {
        let library = Library::prepare(Connection::open_in_memory().unwrap()).unwrap();
        library.delete(1).unwrap();
        library
    }

    fn copied(library: &Library, id: i64, text: Text) -> String {
        let mut clipboard = String::new();
        library
            .copy(id, text, |text| {
                clipboard = text.to_owned();
                Ok(())
            })
            .unwrap();
        clipboard
    }

    fn ids(prompts: &[Prompt]) -> Vec<i64> {
        prompts.iter().map(|prompt| prompt.id).collect()
    }

    mod add {
        use super::*;

        #[test]
        fn keeps_the_text_exactly_as_given() {
            let library = library();
            let body = "  first\r\n\n\tsecond — 日本語 \0 \n";
            let id = library.add(None, "", None, body, false).unwrap().id;
            assert_eq!(library.show(id).unwrap().body, body);
        }

        #[test]
        fn trims_the_title() {
            let prompt = library()
                .add(Some("  Review\n"), "", None, "text", false)
                .unwrap();
            assert_eq!(prompt.title.as_deref(), Some("Review"));
        }

        #[test]
        fn treats_a_blank_title_as_none() {
            assert_eq!(
                library()
                    .add(Some("  "), "", None, "text", false)
                    .unwrap()
                    .title,
                None
            );
        }

        #[test]
        fn rejects_blank_text() {
            let error = library()
                .add(Some("Title"), "", None, " \n\t", false)
                .unwrap_err();
            assert_eq!(error.code(), "empty_text");
        }
    }

    mod tags {
        use super::*;

        #[test]
        fn are_lowercase_words_without_the_hash_or_repeats() {
            let prompt = library()
                .add(None, " #Git, review\tgit ##ÉTÉ # ,c#", None, "text", false)
                .unwrap();
            assert_eq!(prompt.tags, ["git", "review", "été", "c#"]);
        }
    }

    /// A choice named Where that starts as "this repo".
    fn where_choice() -> Choices {
        r#"[{"name": "Where", "options": ["this repo", "the open PR"]}]"#
            .parse()
            .unwrap()
    }

    mod label {
        use super::*;

        #[test]
        fn is_the_title_when_there_is_one() {
            let prompt = library()
                .add(Some("Review"), "", None, "first\nsecond", false)
                .unwrap();
            assert_eq!(prompt.label, "Review");
        }

        #[test]
        fn is_the_first_line_with_text_when_untitled() {
            let prompt = library()
                .add(None, "", None, "\n  first  \nsecond", false)
                .unwrap();
            assert_eq!(prompt.label, "first");
        }

        #[test]
        fn shows_the_default_of_a_choice() {
            let prompt = library()
                .add(
                    None,
                    "",
                    Some(&where_choice()),
                    "Fix {{Where}}\nsecond",
                    false,
                )
                .unwrap();
            assert_eq!(prompt.label, "Fix this repo");
        }
    }

    mod edit {
        use super::*;

        #[test]
        fn changes_only_the_given_fields() {
            let library = library();
            let id = library
                .add(Some("Old"), "old", None, "old text", false)
                .unwrap()
                .id;

            library
                .edit(id, Some("New"), None, None, None, false)
                .unwrap();
            library
                .edit(id, None, Some("new"), None, None, false)
                .unwrap();
            let prompt = library
                .edit(id, None, None, None, Some("new text"), false)
                .unwrap();

            assert_eq!(prompt.title.as_deref(), Some("New"));
            assert_eq!(prompt.tags, ["new"]);
            assert_eq!(prompt.body, "new text");
        }

        #[test]
        fn removes_the_title_when_given_an_empty_one() {
            let library = library();
            let id = library
                .add(Some("Old"), "", None, "text", false)
                .unwrap()
                .id;
            assert_eq!(
                library
                    .edit(id, Some(""), None, None, None, false)
                    .unwrap()
                    .title,
                None
            );
        }

        #[test]
        fn removes_the_tags_when_given_blank_ones() {
            let library = library();
            let id = library.add(None, "git", None, "text", false).unwrap().id;
            let prompt = library
                .edit(id, None, Some(" "), None, None, false)
                .unwrap();
            assert_eq!(prompt.tags, [""; 0]);
        }

        #[test]
        fn replaces_the_choices_or_keeps_them() {
            let library = library();
            let id = library.add(None, "", None, "text", false).unwrap().id;
            let (some, none) = (where_choice(), Choices::default());
            for (new, saved) in [(Some(&some), &some), (None, &some), (Some(&none), &none)] {
                let prompt = library.edit(id, None, None, new, None, true).unwrap();
                assert_eq!(&prompt.choices, saved);
            }
        }

        #[test]
        fn leaves_the_copy_count_alone() {
            let library = library();
            let id = library.add(None, "", None, "text", false).unwrap().id;
            copied(&library, id, SAVED);
            assert_eq!(
                library
                    .edit(id, None, None, None, Some("new text"), false)
                    .unwrap()
                    .copy_count,
                1
            );
        }

        #[test]
        fn rejects_blank_text() {
            let library = library();
            let id = library.add(None, "", None, "text", false).unwrap().id;
            assert_eq!(
                library
                    .edit(id, None, None, None, Some("\n"), false)
                    .unwrap_err()
                    .code(),
                "empty_text"
            );
            assert_eq!(library.show(id).unwrap().body, "text");
        }
    }

    mod delete {
        use super::*;

        #[test]
        fn returns_the_prompt_and_removes_it() {
            let library = library();
            let prompt = library.add(Some("Title"), "", None, "text", false).unwrap();
            assert_eq!(library.delete(prompt.id).unwrap(), prompt);
            assert_eq!(library.list("", "").unwrap(), []);
        }

        #[test]
        fn never_frees_the_id_for_reuse() {
            let library = library();
            let first = library.add(None, "", None, "first", false).unwrap().id;
            library.delete(first).unwrap();
            assert_ne!(
                library.add(None, "", None, "second", false).unwrap().id,
                first
            );
        }
    }

    mod list {
        use super::*;

        #[test]
        fn puts_the_most_copied_first_and_breaks_ties_by_newest() {
            let library = library();
            let [first, second, third] = ["one", "two", "three"]
                .map(|body| library.add(None, "", None, body, false).unwrap().id);
            copied(&library, first, SAVED);
            assert_eq!(ids(&library.list("", "").unwrap()), [first, third, second]);
        }

        #[test]
        fn keeps_only_prompts_with_all_the_given_tags() {
            let library = library();
            let both = library
                .add(None, "git review", None, "diff", false)
                .unwrap()
                .id;
            let git = library.add(None, "git", None, "diff", false).unwrap().id;
            library
                .add(None, "github", None, "git review diff", false)
                .unwrap();
            assert_eq!(ids(&library.list("", "Git").unwrap()), [git, both]);
            assert_eq!(ids(&library.list("", "git, review").unwrap()), [both]);
            assert_eq!(library.list("zzz", "git").unwrap(), []);
        }

        #[test]
        fn finds_the_default_of_a_choice() {
            let library = library();
            library
                .add(
                    None,
                    "",
                    Some(&where_choice()),
                    "Look at {{Where}} now",
                    false,
                )
                .unwrap();
            let found = |query| library.list(query, "").unwrap().len();
            assert_eq!(found(r"'at\ this\ repo\ now"), 1);
            assert_eq!(found("'{{"), 0);
        }

        #[test]
        fn puts_the_most_relevant_first_when_searching() {
            let library = library();
            let close = library
                .add(Some("Commit message"), "", None, "text", false)
                .unwrap()
                .id;
            let loose = library
                .add(Some("Come to my next visit"), "", None, "text", false)
                .unwrap()
                .id;
            library.add(None, "", None, "unrelated", false).unwrap();
            copied(&library, loose, SAVED);
            assert_eq!(ids(&library.list("commit", "").unwrap()), [close, loose]);
        }

        #[test]
        fn puts_the_most_copied_first_among_equally_relevant() {
            let library = library();
            let first = library.add(None, "", None, "review one", false).unwrap().id;
            let second = library.add(None, "", None, "review two", false).unwrap().id;
            copied(&library, first, SAVED);
            assert_eq!(ids(&library.list("review", "").unwrap()), [first, second]);
        }
    }

    mod copy {
        use super::*;

        #[test]
        fn copies_the_saved_text_and_counts_it() {
            let library = library();
            let id = library.add(None, "", None, "saved", false).unwrap().id;
            assert_eq!(copied(&library, id, SAVED), "saved");
            assert_eq!(library.show(id).unwrap().copy_count, 1);
        }

        #[test]
        fn copies_a_draft_without_saving_it() {
            let library = library();
            let id = library.add(None, "", None, "saved", false).unwrap().id;
            assert_eq!(copied(&library, id, draft("draft")), "draft");
            let prompt = library.show(id).unwrap();
            assert_eq!((prompt.body.as_str(), prompt.copy_count), ("saved", 1));
        }

        #[test]
        fn fills_in_the_saved_text_and_a_draft() {
            let library = library();
            let id = library
                .add(None, "", Some(&where_choice()), "Fix {{Where}}", false)
                .unwrap()
                .id;
            let docs = ["Where=the docs".parse().unwrap()];
            assert_eq!(copied(&library, id, SAVED), "Fix this repo");
            assert_eq!(copied(&library, id, Text::Saved(&docs)), "Fix the docs");
            let filled = Text::Draft("Read {{Where}}", where_choice(), &docs);
            assert_eq!(copied(&library, id, filled), "Read the docs");
            assert_eq!(copied(&library, id, draft("{{Where}}")), "{{Where}}");
            assert_eq!(library.show(id).unwrap().body, "Fix {{Where}}");
        }

        #[test]
        fn needs_a_value_before_it_sets_the_clipboard() {
            let library = library();
            let ticket = r#"[{"name": "Ticket"}]"#.parse().unwrap();
            let id = library
                .add(None, "", Some(&ticket), "Fix {{Ticket}}", false)
                .unwrap()
                .id;
            let error = library
                .copy(id, SAVED, |_| panic!("the clipboard was set"))
                .unwrap_err();
            assert_eq!(error.code(), "missing_value");
            assert_eq!(library.show(id).unwrap().copy_count, 0);
        }

        #[test]
        fn does_not_count_a_failed_copy() {
            let library = library();
            let id = library.add(None, "", None, "saved", false).unwrap().id;
            let error = library
                .copy(id, SAVED, |_| {
                    Err(arboard::Error::ClipboardNotSupported.into())
                })
                .unwrap_err();
            assert_eq!(error.code(), "clipboard");
            assert_eq!(library.show(id).unwrap().copy_count, 0);
        }

        #[test]
        fn leaves_the_clipboard_alone_when_the_prompt_is_gone() {
            let error = library()
                .copy(7, draft("draft"), |_| panic!("the clipboard was set"))
                .unwrap_err();
            assert_eq!(error.code(), "not_found");
        }

        #[test]
        fn rejects_a_blank_draft() {
            let library = library();
            let id = library.add(None, "", None, "saved", false).unwrap().id;
            let error = library
                .copy(id, draft(""), |_| panic!("the clipboard was set"))
                .unwrap_err();
            assert_eq!(error.code(), "empty_text");
        }
    }

    #[test]
    fn a_missing_prompt_is_reported_by_every_command() {
        let library = library();
        for result in [
            library.show(7),
            library.edit(7, None, None, None, None, false),
            library.delete(7),
        ] {
            assert_eq!(result.unwrap_err().code(), "not_found");
        }
    }

    /// A library as version 1 left it, with one prompt that has the ID 3.
    fn older_library(path: &Path) -> Connection {
        let connection = Connection::open(path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE prompts (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    title TEXT,
                    body TEXT NOT NULL,
                    copy_count INTEGER NOT NULL DEFAULT 0
                ) STRICT;
                INSERT INTO prompts VALUES (3, 'Review', 'Find bugs.', 5);
                PRAGMA application_id = 0x43756543;
                PRAGMA user_version = 1;",
            )
            .unwrap();
        connection
    }

    #[test]
    fn an_older_library_is_upgraded_by_the_first_change() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let older = older_library(&path);
        let before = fs::read(&path).unwrap();

        let library = Library::open(&path).unwrap();
        let prompt = library.show(3).unwrap();
        assert_eq!(library.list("", "").unwrap(), [prompt]);
        library
            .copy(3, SAVED, |_| {
                Err(arboard::Error::ClipboardNotSupported.into())
            })
            .unwrap_err();
        assert_eq!(fs::read(&path).unwrap(), before);

        let prompt = library
            .edit(3, None, Some("git"), None, None, false)
            .unwrap();
        assert_eq!((&*prompt.label, &*prompt.body), ("Review", "Find bugs."));
        assert_eq!((prompt.copy_count, &*prompt.tags), (5, &["git".into()][..]));
        assert_eq!(prompt.choices, Choices::default());

        // What a version 1 `cuecard` still writes if it was waiting meanwhile.
        older
            .execute_batch(
                "UPDATE prompts SET title = 'Late', body = 'late' WHERE id = 3;
                 INSERT INTO prompts (title, body) VALUES (NULL, 'later');",
            )
            .unwrap();
        assert_eq!(library.show(3).unwrap().tags, ["git"]);
        let added = library.show(4).unwrap();
        assert_eq!((added.tags, added.choices), (vec![], Choices::default()));
    }

    #[test]
    fn an_upgrade_keeps_the_tags() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        older_library(&path)
            .execute_batch(
                "ALTER TABLE prompts ADD COLUMN tags TEXT NOT NULL DEFAULT '';
                 UPDATE prompts SET tags = 'git';
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        let library = Library::open(&path).unwrap();
        assert_eq!(library.show(3).unwrap().tags, ["git"]);
        let prompt = library
            .edit(3, None, None, Some(&where_choice()), None, true)
            .unwrap();
        assert_eq!((&*prompt.tags, prompt.copy_count), (&["git".into()][..], 5));
        assert_eq!(prompt.choices, where_choice());
    }

    #[test]
    fn a_change_that_waited_for_a_newer_version_is_not_made() {
        let library = library();
        let id = library.add(None, "", None, "text", false).unwrap().id;
        let newer = SCHEMA_VERSION + 1;
        library
            .connection
            .pragma_update(None, "user_version", newer)
            .unwrap();
        for result in [
            library.add(None, "", None, "more", false),
            library.edit(id, None, None, None, Some("new text"), false),
            library.delete(id),
            library.copy(id, SAVED, |_| panic!("the clipboard was set")),
        ] {
            assert!(matches!(result, Err(Error::NewerLibrary)));
        }
        assert_eq!(library.list("", "").unwrap()[0].body, "text");
    }

    #[test]
    fn a_library_from_a_newer_version_is_left_alone() {
        let library = library();
        library
            .connection
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        assert!(matches!(
            Library::prepare(library.connection),
            Err(Error::NewerLibrary)
        ));
    }

    #[test]
    fn a_change_that_cannot_be_stored_is_an_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library::open(&path).unwrap();
        let id = library.add(None, "", None, "text", false).unwrap().id;
        // A reader lets another connection start a write but not commit it.
        let reader = Connection::open(&path).unwrap();
        reader
            .execute_batch("BEGIN; SELECT * FROM prompts;")
            .unwrap();
        library.connection.busy_timeout(Duration::ZERO).unwrap();

        for result in [
            library.add(None, "", None, "more", false),
            library.edit(id, None, None, None, None, false),
            library.delete(id),
            library.copy(id, SAVED, |_| panic!("the clipboard was set")),
        ] {
            assert_eq!(result.unwrap_err().code(), "library");
        }
    }

    #[test]
    fn another_apps_file_is_left_alone() {
        let prompts =
            "CREATE TABLE prompts (id INTEGER, title TEXT, body TEXT, copy_count INTEGER);
                       INSERT INTO prompts VALUES (1, 'theirs', 'theirs', 0);";
        for contents in [
            "CREATE TABLE notes (body TEXT);",
            "PRAGMA application_id = 7;",
            prompts,
            &format!("{prompts} PRAGMA user_version = 1;"),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("other.sqlite3");
            let other = Connection::open(&path).unwrap();
            other.execute_batch(contents).unwrap();
            let before = fs::read(&path).unwrap();

            let result = Library::open(&path);
            assert!(matches!(result, Err(Error::NotALibrary)), "{contents}");
            assert_eq!(fs::read(&path).unwrap(), before, "{contents}");
        }
    }

    #[test]
    fn a_read_only_library_can_still_be_read() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        older_library(&path);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
        assert_eq!(Library::open(&path).unwrap().list("", "").unwrap().len(), 1);
    }
}
