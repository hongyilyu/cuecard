# Cuecard

Cuecard is a local prompt library for macOS and Linux. The goal is to open a
small window, find a saved prompt, and copy it in a few keystrokes. You can
also adapt a prompt for one use without changing the original.

**Project status** — Initial Rust workspace. Both binaries currently print
their name and version. See the [product roadmap](docs/roadmap.md) for the
planned MVP and what comes next.

## Build and run

Use a stable Rust toolchain with edition 2024 support.

```sh
cargo build --workspace --locked
cargo run --bin cuecard
cargo run --bin cuecard-gui
```

## How it will work

- Open Cuecard with a global shortcut. The left pane lists prompts by copy
  count, most used first. Fuzzy search matches both the optional title and
  the prompt text. Untitled prompts use their first line as a label.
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
