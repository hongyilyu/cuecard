//! Runs the built binary the way the desktop app does.

use std::{
    fs,
    io::Write,
    process::{Command, Output, Stdio},
};

use serde_json::{Value, json};
use tempfile::TempDir;

struct Cuecard {
    directory: TempDir,
}

impl Cuecard {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cuecard"));
        command
            .args(args)
            .env("CUECARD_DB", self.directory.path().join("library.sqlite3"))
            // Keeps these tests off the clipboard of whoever runs them.
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY");
        command
    }

    fn output(&self, args: &[&str], stdin: &[u8]) -> Output {
        run(&mut self.command(args), stdin)
    }

    fn json(&self, args: &[&str], stdin: &str) -> Value {
        let output = self.output(args, stdin.as_bytes());
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// The exit status and error code of a command that must fail.
    fn failure(&self, args: &[&str], stdin: &[u8]) -> (i32, String) {
        let output = self.output(args, stdin);
        assert!(output.stdout.is_empty(), "{output:?}");
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert!(!error["error"]["message"].as_str().unwrap().is_empty());
        let code = error["error"]["code"].as_str().unwrap().to_owned();
        (output.status.code().unwrap(), code)
    }
}

fn run(command: &mut Command, stdin: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that fails before reading its input closes the pipe.
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

#[test]
fn add_prints_the_saved_prompt() {
    let prompt = Cuecard::new().json(
        &["add", "--title", "Review", "--tags", "Git, bugs"],
        "Find bugs.\nBe brief.\n",
    );
    assert_eq!(
        prompt,
        json!({
            "id": 1,
            "title": "Review",
            "label": "Review",
            "body": "Find bugs.\nBe brief.\n",
            "parts": [{"text": "Find bugs.\nBe brief.\n"}],
            "tags": ["git", "bugs"],
            "choices": [],
            "copy_count": 0,
        })
    );
}

#[test]
fn prompts_persist_between_runs() {
    let cuecard = Cuecard::new();
    let added = cuecard.json(&["add"], "text");
    assert_eq!(cuecard.json(&["show", "1"], ""), added);
    assert_eq!(cuecard.json(&["list"], ""), json!([added]));
}

#[test]
fn list_filters_by_query() {
    let cuecard = Cuecard::new();
    cuecard.json(&["add"], "write a commit message");
    let review = cuecard.json(&["add"], "review this diff");
    assert_eq!(
        cuecard.json(&["list", "--query", "rvw diff"], ""),
        json!([review])
    );
}

#[test]
fn list_filters_by_tag() {
    let cuecard = Cuecard::new();
    cuecard.json(&["add", "--tags", "github"], "review this git diff");
    cuecard.json(&["add"], "review this diff");
    let tagged = cuecard.json(&["edit", "2", "--tags", "git"], "");
    assert_eq!(
        cuecard.json(&["list", "--tags", "git", "--query", "review"], ""),
        json!([tagged])
    );
}

#[test]
fn values_can_start_with_a_dash() {
    let cuecard = Cuecard::new();
    let prompt = cuecard.json(&["add", "--title", "--verbose mode"], "text");
    assert_eq!(prompt["title"], "--verbose mode");
    assert_eq!(
        cuecard.json(&["list", "--query", "--verbose"], ""),
        json!([prompt])
    );
}

#[test]
fn edit_replaces_the_text_and_title() {
    let cuecard = Cuecard::new();
    cuecard.json(&["add", "--title", "Old"], "old");
    let prompt = cuecard.json(&["edit", "1", "--title", "New", "--stdin"], "new");
    assert_eq!(
        (&prompt["title"], &prompt["body"]),
        (&json!("New"), &json!("new"))
    );
}

#[test]
fn edit_needs_something_to_change() {
    let cuecard = Cuecard::new();
    cuecard.json(&["add"], "text");
    assert_eq!(cuecard.failure(&["edit", "1"], b""), (2, "usage".into()));
}

#[test]
fn choices_are_saved_and_replaced() {
    let cuecard = Cuecard::new();
    let choices = json!([{"name": "Where", "options": ["here", "there"], "default": "there"}]);
    let prompt = cuecard.json(&["add", "--choices", &choices.to_string()], "Fix {{Where}}");
    assert_eq!(
        (&prompt["label"], &prompt["choices"]),
        (&json!("Fix there"), &choices)
    );
    let prompt = cuecard.json(&["edit", "1", "--choices", r#"[{"name": "Where"}]"#], "");
    assert_eq!(
        prompt["choices"],
        json!([{"name": "Where", "options": [], "default": null}])
    );
}

#[test]
fn copy_needs_a_value_for_a_choice_without_options() {
    let cuecard = Cuecard::new();
    let ticket = r#"[{"name": "Ticket"}]"#;
    cuecard.json(&["add", "--choices", ticket], "Fix {{Ticket}}");
    assert_eq!(
        cuecard.failure(&["copy", "1"], b""),
        (1, "missing_value".into())
    );
    assert_eq!(
        cuecard.failure(&["copy", "1", "--set", "Other=1"], b""),
        (1, "unknown_choice".into())
    );
}

#[test]
fn delete_removes_the_prompt() {
    let cuecard = Cuecard::new();
    let added = cuecard.json(&["add"], "text");
    assert_eq!(cuecard.json(&["delete", "1"], ""), added);
    assert_eq!(cuecard.json(&["list"], ""), json!([]));
}

#[test]
fn failures_are_json_with_a_code() {
    let cuecard = Cuecard::new();
    for (args, stdin, expected) in [
        (&["show", "9"][..], &b""[..], (1, "not_found")),
        (&["add"], b"  \n", (1, "empty_text")),
        (&["copy", "9", "--stdin"], b"  \n", (1, "empty_text")),
        (&["add"], b"\xff", (1, "invalid_input")),
        (&["show", "nine"], b"", (2, "usage")),
        (&["add", "--choices", "Where"], b"text", (2, "usage")),
        (&["copy", "1", "--set", "Where"], b"", (2, "usage")),
        (&["copy", "1", "--set", "Where= "], b"", (2, "usage")),
        (&["copy", "1", "--choices", "[]"], b"", (2, "usage")),
        (
            &["copy", "9", "--set", "--format=json"],
            b"",
            (1, "not_found"),
        ),
        (&["nonsense"], b"", (2, "usage")),
    ] {
        let (status, code) = cuecard.failure(args, stdin);
        assert_eq!((status, code.as_str()), expected, "{args:?}");
    }
}

#[test]
fn a_file_that_is_not_a_library_is_reported_and_kept() {
    let cuecard = Cuecard::new();
    let path = cuecard.directory.path().join("library.sqlite3");
    fs::write(&path, "someone's notes, not a database").unwrap();
    assert_eq!(cuecard.failure(&["list"], b""), (1, "library".into()));
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "someone's notes, not a database"
    );
}

#[test]
fn help_and_version_are_plain_text() {
    let cuecard = Cuecard::new();
    for (flag, start) in [("--help", "Manage"), ("--version", "cuecard")] {
        let output = cuecard.output(&[flag], b"");
        assert!(output.status.success());
        assert!(output.stdout.starts_with(start.as_bytes()));
    }
}

#[test]
fn no_command_prints_readable_help() {
    let output = Cuecard::new().output(&[], b"");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.starts_with(b"Manage"));
}

#[test]
fn simultaneous_first_runs_all_succeed() {
    let cuecard = Cuecard::new();
    let mut children: Vec<_> = (0..8)
        .map(|_| {
            cuecard
                .command(&["add"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    // Each one waits for its text, so they reach the library together.
    for child in &mut children {
        child.stdin.take().unwrap().write_all(b"text").unwrap();
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(cuecard.json(&["list"], "").as_array().unwrap().len(), 8);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        thread,
        time::{Duration, Instant},
    };

    use arboard::Clipboard;

    use super::*;

    #[test]
    fn a_copy_without_a_display_fails_and_is_not_counted() {
        let cuecard = Cuecard::new();
        cuecard.json(&["add"], "text");
        assert_eq!(
            cuecard.failure(&["copy", "1"], b""),
            (1, "clipboard".into())
        );
        assert_eq!(cuecard.json(&["show", "1"], "")["copy_count"], 0);
    }

    #[test]
    fn a_new_library_is_private_to_the_user() {
        let cuecard = Cuecard::new();
        let path = cuecard.directory.path();
        symlink("linked.sqlite3", path.join("link")).unwrap();
        for (database, file) in [
            ("plain", "plain"),
            ("new/directory", "new/directory"),
            ("link", "linked.sqlite3"),
            ("file:name", "file:name"),
        ] {
            let mut add = cuecard.command(&["add"]);
            add.current_dir(path).env("CUECARD_DB", database);
            assert!(run(&mut add, b"text").status.success(), "{database}");
            let library = fs::metadata(path.join(file)).unwrap();
            assert_eq!(library.permissions().mode() & 0o777, 0o600, "{database}");
            assert_ne!(library.len(), 0, "{database} was saved somewhere else");
        }
    }

    #[test]
    fn an_empty_cuecard_db_means_the_default_library() {
        let cuecard = Cuecard::new();
        let mut add = cuecard.command(&["add"]);
        add.env("CUECARD_DB", "")
            .env("XDG_DATA_HOME", cuecard.directory.path());
        assert!(run(&mut add, b"text").status.success());
        assert!(
            cuecard
                .directory
                .path()
                .join("cuecard/library.sqlite3")
                .is_file()
        );
    }

    /// The README says how to run this one.
    #[test]
    #[ignore = "needs a display and takes over its clipboard"]
    fn copied_text_outlives_the_command() {
        let earlier_holders = holders();
        let cuecard = Cuecard::new();
        cuecard.json(&["add"], "saved");
        let copy = |args: &[&str], stdin: &[u8]| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_cuecard"));
            command.args(args).env(
                "CUECARD_DB",
                cuecard.directory.path().join("library.sqlite3"),
            );
            // Reading to the end also proves the holder let go of the output.
            let output = run(&mut command, stdin);
            assert!(output.status.success(), "{output:?}");
        };
        let mut clipboard = Clipboard::new().unwrap();

        copy(&["copy", "1"], b"");
        // Past the holder's 3-second limit for the display to answer.
        thread::sleep(Duration::from_millis(3500));
        assert_eq!(clipboard.get_text().unwrap(), "saved");

        let choices = r#"[{"name": "Where", "options": ["here"]}]"#;
        cuecard.json(&["add", "--choices", choices], "Look {{Where}}");
        copy(&["copy", "2"], b"");
        assert_eq!(clipboard.get_text().unwrap(), "Look here");
        copy(
            &[
                "copy",
                "2",
                "--stdin",
                "--choices",
                choices,
                "--set",
                "Where=there",
            ],
            b"Go {{Where}}",
        );
        assert_eq!(clipboard.get_text().unwrap(), "Go there");
        copy(&["copy", "2", "--set", "Where=over there"], b"");
        assert_eq!(clipboard.get_text().unwrap(), "Look over there");

        let draft = "日本語 draft\n".repeat(100_000);
        copy(&["copy", "1", "--stdin"], draft.as_bytes());
        assert_eq!(clipboard.get_text().unwrap(), draft);
        let prompt = cuecard.json(&["show", "1"], "");
        assert_eq!(
            (&prompt["body"], &prompt["copy_count"]),
            (&json!("saved"), &json!(2))
        );

        clipboard.set_text("something else").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while holders() > earlier_holders {
            assert!(Instant::now() < deadline, "a holder stayed behind");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn holders() -> usize {
        fs::read_dir("/proc")
            .unwrap()
            .filter_map(|entry| fs::read(entry.ok()?.path().join("cmdline")).ok())
            .filter(|cmdline| {
                cmdline.starts_with(env!("CARGO_BIN_EXE_cuecard").as_bytes())
                    && cmdline.ends_with(b"\0hold-clipboard\0")
            })
            .count()
    }
}
