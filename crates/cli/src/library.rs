//! The prompt library, stored in one SQLite file.

use std::{
    cmp::Reverse,
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{self, Path},
    time::Duration,
};

use nucleo_matcher::Matcher;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior, named_params};
use serde::Serialize;

use crate::{clipboard::ClipboardError, error::Error, search::Query};

/// "CueC" in ASCII. Marks a SQLite file as ours, so that no other app's is touched.
const APPLICATION_ID: i64 = 0x4375_6543;
const SCHEMA_VERSION: i64 = 1;
const COLUMNS: &str = "id, title, body, copy_count";

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Prompt {
    pub id: i64,
    pub title: Option<String>,
    /// What to call the prompt in a list: its title, or else its first non-blank line.
    pub label: String,
    pub body: String,
    pub copy_count: i64,
}

impl Prompt {
    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        let title: Option<String> = row.get("title")?;
        let body: String = row.get("body")?;
        let label = title
            .as_deref()
            .or_else(|| body.lines().map(str::trim).find(|line| !line.is_empty()))
            .unwrap_or_default()
            .to_owned();
        Ok(Self {
            id: row.get("id")?,
            title,
            label,
            body,
            copy_count: row.get("copy_count")?,
        })
    }
}

/// Writes go through `query_one`. `query_row` stops at the returned row and drops
/// the error when the commit then fails, so a lost save would look like a success.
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
                transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            transaction.commit()?;
        }
        let pragma = |name| connection.pragma_query_value(None, name, |row| row.get(0));
        match (pragma("application_id")?, pragma("user_version")?) {
            (APPLICATION_ID, SCHEMA_VERSION) => Ok(Self { connection }),
            (APPLICATION_ID, _) => Err(Error::NewerLibrary),
            _ => Err(Error::NotALibrary),
        }
    }

    /// Prompts matching `query`, most relevant first. Equally relevant ones, and
    /// so the whole library when `query` is empty, go by copy count, then newest.
    pub fn list(&self, query: &str) -> Result<Vec<Prompt>, Error> {
        let query = Query::parse(query);
        let mut matcher = Matcher::default();
        let mut statement = self.connection.prepare(&format!(
            "SELECT {COLUMNS} FROM prompts ORDER BY copy_count DESC, id DESC"
        ))?;
        let mut matches = Vec::new();
        for prompt in statement.query_map([], Prompt::from_row)? {
            let prompt = prompt?;
            if let Some(relevance) =
                query.relevance(&mut matcher, prompt.title.as_deref(), &prompt.body)
            {
                matches.push((relevance, prompt));
            }
        }
        // A stable sort, so ties keep the order they were read in.
        matches.sort_by_key(|(relevance, _)| Reverse(*relevance));
        Ok(matches.into_iter().map(|(_, prompt)| prompt).collect())
    }

    pub fn show(&self, id: i64) -> Result<Prompt, Error> {
        self.connection
            .query_row(
                &format!("SELECT {COLUMNS} FROM prompts WHERE id = :id"),
                named_params! { ":id": id },
                Prompt::from_row,
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    pub fn add(&self, title: Option<&str>, body: &str) -> Result<Prompt, Error> {
        reject_blank(body)?;
        Ok(self.connection.query_one(
            &format!(
                "INSERT INTO prompts (title, body) VALUES (:title, :body) RETURNING {COLUMNS}"
            ),
            named_params! { ":title": title.and_then(clean_title), ":body": body },
            Prompt::from_row,
        )?)
    }

    /// `None` keeps the saved title or text. A blank title removes it.
    pub fn edit(&self, id: i64, title: Option<&str>, body: Option<&str>) -> Result<Prompt, Error> {
        if let Some(body) = body {
            reject_blank(body)?;
        }
        self.connection
            .query_one(
                &format!(
                    "UPDATE prompts
                     SET title = iif(:sets_title, :title, title), body = coalesce(:body, body)
                     WHERE id = :id
                     RETURNING {COLUMNS}"
                ),
                named_params! {
                    ":id": id,
                    ":sets_title": title.is_some(),
                    ":title": title.and_then(clean_title),
                    ":body": body,
                },
                Prompt::from_row,
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    /// Removes the prompt and returns it as it was.
    pub fn delete(&self, id: i64) -> Result<Prompt, Error> {
        self.connection
            .query_one(
                &format!("DELETE FROM prompts WHERE id = :id RETURNING {COLUMNS}"),
                named_params! { ":id": id },
                Prompt::from_row,
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    /// Hands `draft`, or else the saved text, to `set_clipboard` and counts the
    /// copy. The saved text never changes.
    pub fn copy(
        &mut self,
        id: i64,
        draft: Option<&str>,
        set_clipboard: impl FnOnce(&str) -> Result<(), ClipboardError>,
    ) -> Result<Prompt, Error> {
        if let Some(draft) = draft {
            reject_blank(draft)?;
        }
        // Count first, commit last: a library that can't be written leaves the
        // clipboard alone, and a failed copy rolls the count back. An exclusive
        // lock keeps readers from blocking the commit.
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        let prompt = transaction
            .query_one(
                &format!(
                    "UPDATE prompts SET copy_count = copy_count + 1 WHERE id = :id
                     RETURNING {COLUMNS}"
                ),
                named_params! { ":id": id },
                Prompt::from_row,
            )
            .optional()?
            .ok_or(Error::NotFound(id))?;
        set_clipboard(draft.unwrap_or(&prompt.body))?;
        transaction.commit()?;
        Ok(prompt)
    }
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

fn reject_blank(text: &str) -> Result<(), Error> {
    if text.trim().is_empty() {
        return Err(Error::EmptyText);
    }
    Ok(())
}

fn clean_title(title: &str) -> Option<&str> {
    Some(title.trim()).filter(|title| !title.is_empty())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn library() -> Library {
        Library::prepare(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn copied(library: &mut Library, id: i64, draft: Option<&str>) -> String {
        let mut clipboard = String::new();
        library
            .copy(id, draft, |text| {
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
            let id = library.add(None, body).unwrap().id;
            assert_eq!(library.show(id).unwrap().body, body);
        }

        #[test]
        fn trims_the_title() {
            let prompt = library().add(Some("  Review\n"), "text").unwrap();
            assert_eq!(prompt.title.as_deref(), Some("Review"));
        }

        #[test]
        fn treats_a_blank_title_as_none() {
            assert_eq!(library().add(Some("  "), "text").unwrap().title, None);
        }

        #[test]
        fn rejects_blank_text() {
            let error = library().add(Some("Title"), " \n\t").unwrap_err();
            assert_eq!(error.code(), "empty_text");
        }
    }

    mod label {
        use super::*;

        #[test]
        fn is_the_title_when_there_is_one() {
            let prompt = library().add(Some("Review"), "first\nsecond").unwrap();
            assert_eq!(prompt.label, "Review");
        }

        #[test]
        fn is_the_first_line_with_text_when_untitled() {
            let prompt = library().add(None, "\n  first  \nsecond").unwrap();
            assert_eq!(prompt.label, "first");
        }
    }

    mod edit {
        use super::*;

        #[test]
        fn changes_only_the_given_fields() {
            let library = library();
            let id = library.add(Some("Old"), "old text").unwrap().id;

            library.edit(id, Some("New"), None).unwrap();
            let prompt = library.edit(id, None, Some("new text")).unwrap();

            assert_eq!(prompt.title.as_deref(), Some("New"));
            assert_eq!(prompt.body, "new text");
        }

        #[test]
        fn removes_the_title_when_given_an_empty_one() {
            let library = library();
            let id = library.add(Some("Old"), "text").unwrap().id;
            assert_eq!(library.edit(id, Some(""), None).unwrap().title, None);
        }

        #[test]
        fn leaves_the_copy_count_alone() {
            let mut library = library();
            let id = library.add(None, "text").unwrap().id;
            copied(&mut library, id, None);
            assert_eq!(
                library.edit(id, None, Some("new text")).unwrap().copy_count,
                1
            );
        }

        #[test]
        fn rejects_blank_text() {
            let library = library();
            let id = library.add(None, "text").unwrap().id;
            assert_eq!(
                library.edit(id, None, Some("\n")).unwrap_err().code(),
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
            let prompt = library.add(Some("Title"), "text").unwrap();
            assert_eq!(library.delete(prompt.id).unwrap(), prompt);
            assert_eq!(library.list("").unwrap(), []);
        }

        #[test]
        fn never_frees_the_id_for_reuse() {
            let library = library();
            let first = library.add(None, "first").unwrap().id;
            library.delete(first).unwrap();
            assert_ne!(library.add(None, "second").unwrap().id, first);
        }
    }

    mod list {
        use super::*;

        #[test]
        fn puts_the_most_copied_first_and_breaks_ties_by_newest() {
            let mut library = library();
            let [first, second, third] =
                ["one", "two", "three"].map(|body| library.add(None, body).unwrap().id);
            copied(&mut library, first, None);
            assert_eq!(ids(&library.list("").unwrap()), [first, third, second]);
        }

        #[test]
        fn puts_the_most_relevant_first_when_searching() {
            let mut library = library();
            let close = library.add(Some("Commit message"), "text").unwrap().id;
            let loose = library.add(None, "come to my next visit").unwrap().id;
            library.add(None, "unrelated").unwrap();
            copied(&mut library, loose, None);
            assert_eq!(ids(&library.list("commit").unwrap()), [close, loose]);
        }

        #[test]
        fn puts_the_most_copied_first_among_equally_relevant() {
            let mut library = library();
            let first = library.add(None, "review one").unwrap().id;
            let second = library.add(None, "review two").unwrap().id;
            copied(&mut library, first, None);
            assert_eq!(ids(&library.list("review").unwrap()), [first, second]);
        }
    }

    mod copy {
        use super::*;

        #[test]
        fn copies_the_saved_text_and_counts_it() {
            let mut library = library();
            let id = library.add(None, "saved").unwrap().id;
            assert_eq!(copied(&mut library, id, None), "saved");
            assert_eq!(library.show(id).unwrap().copy_count, 1);
        }

        #[test]
        fn copies_a_draft_without_saving_it() {
            let mut library = library();
            let id = library.add(None, "saved").unwrap().id;
            assert_eq!(copied(&mut library, id, Some("draft")), "draft");
            let prompt = library.show(id).unwrap();
            assert_eq!((prompt.body.as_str(), prompt.copy_count), ("saved", 1));
        }

        #[test]
        fn does_not_count_a_failed_copy() {
            let mut library = library();
            let id = library.add(None, "saved").unwrap().id;
            let error = library
                .copy(id, None, |_| {
                    Err(arboard::Error::ClipboardNotSupported.into())
                })
                .unwrap_err();
            assert_eq!(error.code(), "clipboard");
            assert_eq!(library.show(id).unwrap().copy_count, 0);
        }

        #[test]
        fn leaves_the_clipboard_alone_when_the_prompt_is_gone() {
            let error = library()
                .copy(7, Some("draft"), |_| panic!("the clipboard was set"))
                .unwrap_err();
            assert_eq!(error.code(), "not_found");
        }

        #[test]
        fn rejects_a_blank_draft() {
            let mut library = library();
            let id = library.add(None, "saved").unwrap().id;
            let error = library
                .copy(id, Some(""), |_| panic!("the clipboard was set"))
                .unwrap_err();
            assert_eq!(error.code(), "empty_text");
        }
    }

    #[test]
    fn a_missing_prompt_is_reported_by_every_command() {
        let library = library();
        for result in [
            library.show(7),
            library.edit(7, None, None),
            library.delete(7),
        ] {
            assert_eq!(result.unwrap_err().code(), "not_found");
        }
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
        let mut library = Library::open(&path).unwrap();
        let id = library.add(None, "text").unwrap().id;
        // A reader lets another connection start a write but not commit it.
        let reader = Connection::open(&path).unwrap();
        reader
            .execute_batch("BEGIN; SELECT * FROM prompts;")
            .unwrap();
        library.connection.busy_timeout(Duration::ZERO).unwrap();

        for result in [
            library.add(None, "more"),
            library.edit(id, None, None),
            library.delete(id),
            library.copy(id, None, |_| panic!("the clipboard was set")),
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
            &format!("{prompts} PRAGMA user_version = {SCHEMA_VERSION};"),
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
        Library::open(&path).unwrap().add(None, "text").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
        assert_eq!(Library::open(&path).unwrap().list("").unwrap().len(), 1);
    }
}
