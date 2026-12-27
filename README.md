# Cuecard

Cuecard is a local prompt library for macOS and Linux. The goal is to open a
small window, find a saved prompt, and copy it in a few keystrokes. You can
also adapt a prompt for one use without changing the original.

**Project status** — The `cuecard` command works. The desktop app still only
prints its name and version. See the [product roadmap](docs/roadmap.md) for the
planned MVP and what comes next.

## Build and run

Use the latest stable Rust toolchain.

```sh
cargo build --workspace --locked
cargo run --bin cuecard -- --help
cargo run --bin cuecard-gui
```

## Command line

Install the command with `cargo install --path crates/cli --locked`.

```sh
cuecard add --title "Code review" < review.md   # save a prompt
cuecard list                                    # most copied first
cuecard list --query "rvw diff"                 # most relevant first
cuecard show 1
cuecard edit 1 --title "Review"                 # a blank title removes it
cuecard edit 1 --stdin < review.md              # replace the text
cuecard copy 1                                  # copy the saved text
cuecard copy 1 --stdin < draft.md               # copy a draft without saving it
cuecard delete 1                                # prints the deleted prompt
```

Commands never ask for input. `list` prints a JSON array and the others print
one prompt:

```json
{"id":1,"title":null,"label":"Find bugs.","body":"Find bugs.\nBe brief.","copy_count":0}
```

Failures print `{"error":{"code":"…","message":"…"}}` to standard error and exit
with status 1, or 2 when the command itself is wrong. The codes are `usage`,
`not_found`, `empty_text`, `invalid_input`, `clipboard`, `library` and `output`.
After `output`, the command has taken effect and only its result is missing.
`cuecard` without a command prints its help and exits with status 2.

Search takes most of fzf's syntax. Words match fuzzily and all of them must
match. Use `'word` for an exact match, `^word` and `word$` for the start and
end, `!word` to exclude, and `a | b` for either. A capital letter makes its word
case-sensitive.

Prompts are stored in `~/.local/share/cuecard/library.sqlite3` on Linux and
`~/Library/Application Support/cuecard/library.sqlite3` on macOS. Set
`CUECARD_DB` to a file path to use another library.

On Linux, copied text is lost when the program that copied it exits. `cuecard
copy` therefore leaves a small background process holding the text until you copy
something else or log out.

## How it will work

- Open Cuecard with a global shortcut. The left pane lists prompts by copy
  count, most used first. Fuzzy search matches both the optional title and
  the prompt text, and puts the most relevant first. Untitled prompts use
  their first non-blank line as a label.
- Select a prompt to see its full plain text in the right pane. Edit it
  directly and choose **Save** to update the library. Closing the window
  discards unsaved edits.
- Choose **Copy** to put the current text on the clipboard and dismiss the
  window. A successful copy increments the original prompt's count, even
  when copying a draft. Browsing and editing leave the count unchanged.

## Workspace

| Binary | Package | Responsibility |
| --- | --- | --- |
| `cuecard` | [cuecard-cli](crates/cli) | Non-interactive commands, JSON output, SQLite storage, search, ranking, and clipboard access |
| `cuecard-gui` | [cuecard-gui](crates/gui) | GPUI window, keyboard navigation, selection, and in-memory drafts |

The desktop app will invoke the CLI as a subprocess. Only the CLI will
access the database. This gives other launchers the same interface as the
desktop app.

## Development checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
```

The clipboard test needs a display and replaces what is on its clipboard, so it
only runs when asked for:

```sh
env -u WAYLAND_DISPLAY xvfb-run cargo test --workspace --locked -- --ignored
```
