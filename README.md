# Cuecard

Cuecard is a local prompt library for macOS and Linux. The goal is to open a
small window, find a saved prompt, and copy it in a few keystrokes.

**Project status** — The `cuecard` command, the desktop app and the Raycast
extension work. See the [product roadmap](docs/roadmap.md) for what comes next.

## Build and run

Use the latest stable Rust toolchain.

```sh
cargo build --workspace --locked
cargo run --bin cuecard -- --help
cargo run --bin cuecard-gui
```

On Linux the desktop app needs a few system libraries.

```sh
# Debian and Ubuntu
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1
# Fedora
sudo dnf install gcc pkgconf-pkg-config fontconfig-devel wayland-devel \
  libxkbcommon-devel libxcb-devel libxkbcommon-x11-devel vulkan-loader
```

## Desktop app

### macOS

Run `scripts/bundle-macos.sh` and move `target/Cuecard.app` to your Applications
folder. Open it from the Dock, Spotlight or a launcher such as Raycast. It stays
in the Dock when you close the window, so the next time is quicker.

### Linux

Run `scripts/install-linux.sh`. It installs both programs and adds Cuecard to your
app menu. Then add a keyboard shortcut that runs `cuecard-gui` in your desktop's
settings. If it can't find the command, use the full path,
`~/.cargo/bin/cuecard-gui`.

- **GNOME** — Settings, Keyboard, View and Customize Shortcuts, Custom Shortcuts
- **KDE Plasma** — System Settings, Keyboard, Shortcuts, Add New, Command
- **Sway** — `bindsym --no-repeat Ctrl+Alt+p exec cuecard-gui` and
  `for_window [app_id="cuecard"] floating enable`

Desktops without a clipboard manager, such as plain Sway, drop text you copied
with Ctrl+C when the window closes. **Copy** always keeps it.

### Keys

| Keys | What they do |
| --- | --- |
| Type | Search |
| ↑ ↓ | Move through the list |
| ↵ in the search or a value | Copy and dismiss |
| ⌘↵ | Copy and dismiss, from anywhere |
| ⌘1 to ⌘9 | Go to the prompt with that number in the list. ↵ then copies it |
| ⇥ | Go from the search to the title, then the values you type, then the text |
| ⌘E | Edit the prompt, from where the caret is |
| ⌘T | Edit the tags of the prompt. ↵ there saves |
| ⌘F | Go back to the search |
| ⌃⇥ | List only the prompts with the next tag. ⇧⌃⇥ goes back |
| ⌘S | Save without copying |
| ⌘N | Write a new prompt |
| ⇧⌘⌫, then ↵ | Delete |
| Esc | Cancel your changes or stop editing, or else dismiss |
| ⌘W | Dismiss |

On Linux, use Ctrl for ⌘. If your keyboard needs Shift to type a digit, hold it for
⌘1 to ⌘9 too.

Copying a prompt you changed saves it first. To copy the changed text without
saving it, select it all and copy it as in any other app.

On Linux, the shortcut that opens Cuecard also brings the window forward when it
is behind another one, and dismisses it when it is in front with nothing unsaved.

### Choices

A prompt can leave parts open, such as where to look or which ticket to fix. You pick
those in a section above the text, and the text shows what you picked. **Copy** copies
it like that. The prompt itself doesn't change, so the next copy starts from the
defaults again.

- **Pick** — Click a choice, or **Other…** to type something for this copy only. If a
  value has no choices and is still empty, **Copy** takes you to its field first.
- **Make one** — Click **Edit**, select words in the text and click **New value**. The
  words become its first choice. Give it a name and add more choices.
- **Change them** — Click **Edit**. A new name changes in the text too. Removing
  a value leaves the words you see. **Insert at cursor** puts a value in the text,
  also a second time. You can also type its name in the text, as `{{name}}`.
- **Change what you start with** — Click **Edit**, point at a choice and click the pin at
  its top left.
- **Fold the section away** — Click **Choices**. The line then lists what is picked.

In the text, a value is one piece. Click it to see where to change it, or click
**Edit** and type to replace it with your own words. Changing a name or removing a
value starts the undo history of the text over.

## Raycast extension

On macOS you can find and copy prompts from [Raycast](https://www.raycast.com)
without opening the app. Install the desktop app or the `cuecard` command first,
and Node.js 22.22.2 or later. Then add the extension to Raycast:

```sh
cd raycast
npm ci
npm run dev
```

Press Ctrl+C once **Search Prompts** shows up in Raycast. The extension stays.
Run these again when the `raycast` folder has changed, after updating the app or the
command.

Type to search, press ⌘P to list only the prompts with one tag, and press ↵ to
copy. Search, order and copy counts are the same as in the desktop app. To write
or change a prompt, or what there is to pick from, use the app.

When a prompt leaves parts open, ↵ asks for them first. Pick a value from each menu, or
**Other…** to type one. The finished text is below, and ⌘↵ copies it. To skip that,
press ⌘↵ in the list. It copies the defaults, and asks only if a value has none.

## Command line

Install the command with `cargo install --path crates/cli --locked`.

`add` prints the prompt it saved, with its ID. Use that ID in the other commands. Here
the first prompt got 2:

```sh
cuecard add --title "Code review" < review.md   # save a prompt
cuecard add --tags "git review" < commit.md     # with tags to find it by
cuecard list                                    # most copied first
cuecard list --query "rvw diff"                 # most relevant first
cuecard list --tags "git"                       # only what is tagged git
cuecard show 2
cuecard edit 2 --title "Review"                 # a blank title removes it
cuecard edit 2 --tags "review"                  # replace the tags, "" removes them
cuecard edit 2 --stdin < review.md              # replace the text
cuecard copy 2                                  # copy the saved text
cuecard copy 2 --stdin < draft.md               # copy a draft without saving it
cuecard delete 2                                # prints the deleted prompt
```

Commands never ask for input. `list` prints a JSON array and the others print
one prompt:

```json
{"id":2,"title":null,"label":"Find bugs.","body":"Find bugs.\nBe brief.","parts":[{"text":"Find bugs.\nBe brief."}],"tags":["review"],"choices":[],"copy_count":0}
```

Failures print `{"error":{"code":"…","message":"…"}}` to standard error and exit
with status 1, or 2 when the command itself is wrong. The codes are `usage`,
`not_found`, `empty_text`, `mismatch`, `unknown_choice`, `missing_value`,
`invalid_input`, `clipboard`, `library` and `output`.
After `output`, the command has taken effect and only its result is missing.
`cuecard` without a command prints its help and exits with status 2.

Search takes most of fzf's syntax. All words must match: fuzzily in the title and the
tags, and as typed in the text. Use `'word` for an exact match everywhere, `^word` and
`word$` for the start and end, `!word` to exclude, and `a | b` for either. A capital
letter makes its word case-sensitive.

Tags are single words, separated by spaces or commas and saved in lowercase. The
search looks at them too, whatever the case. `list --tags` keeps only prompts with
all of the given tags.

### Choices on the command line

To leave a part of a prompt open, write `{{name}}` in the text and say what there is to
pick from:

```sh
echo "Find bugs in {{Where}} for {{Ticket}}." | cuecard add --choices '[
  {"name": "Where", "options": ["this repo", "the open PR"]},
  {"name": "Ticket"}
]'
```

That prints the new prompt with its ID. If it is 7:

```sh
cuecard copy 7 --set "Ticket=AB-12"                          # …in this repo for AB-12.
cuecard copy 7 --set "Ticket=AB-12" --set "Where=the docs"   # …in the docs for AB-12.
echo "Find bugs." | cuecard edit 7 --stdin --choices '[]'    # new text, no choices
```

The text and the choices have to match. If the text has a `{{name}}` without a choice, or
a choice isn't in the text, `add` saves nothing and the error lists each one. So does an
`edit` that changes either of them, so change both in one command. To save them anyway, as
for a prompt about templates, add `--allow-mismatch`. The desktop app always does, because
you see there what is missing.

To fill in a draft without saving it, give `copy` its choices too, as in
`cuecard copy 7 --stdin --choices '[…]' --set "Ticket=AB-12" < draft.md`. Without
`--choices`, a draft is copied as it is.

In the output, `parts` is the text in pieces. Each is `{"text":"…"}`, or
`{"choice":"Where"}` where the value of that choice goes. With those you can show a
prompt with other values, without looking for the braces yourself.

A copy uses the first option unless you `--set` another value, which doesn't have to be
one of the options. To start with a different option, name it in `"default"`. A choice
without options has no default, so copying a text that names it needs a value.

Names and options are one line each, and a name can't have braces or `=` in it. Braces
around anything that isn't the name of a choice are copied as they are. The list and the
search use the defaults, or the name of a choice that has none.

The desktop app has a [section for picking](#choices), and
[Raycast](#raycast-extension) has a form.

### Save prompts with an agent

A new library has one prompt, **Save a prompt to Cuecard**. Copy it and paste it to a
coding agent on the same computer. It gives the agent the command, and you pick whether to
save the prompt you typed before it or one that sums up the thread.

If your library is older than this prompt, add it from this folder:

```sh
cuecard add --allow-mismatch --title "Save a prompt to Cuecard" --tags cuecard --choices '[
  {"name": "What", "options": ["the prompt I typed above", "a prompt that sums up this thread"]}
]' < crates/cli/src/starter.md
```

### Where prompts are stored

Prompts are stored in `~/.local/share/cuecard/library.sqlite3` on Linux and
`~/Library/Application Support/cuecard/library.sqlite3` on macOS. Set
`CUECARD_DB` to a file path to use another library.

The first change made by a newer Cuecard can upgrade the library, and older ones
then refuse it. So update the desktop app and the command together.

On Linux, copied text is lost when the program that copied it exits. `cuecard
copy` therefore leaves a small background process holding the text until you copy
something else or log out.

## How it works

- The left pane lists prompts by copy count, most used first. Search
  matches the optional title and the tags fuzzily and the prompt text as typed, and
  puts the most relevant first. Untitled prompts use their first non-blank line as a label.
- Once prompts have tags, a line under the search shows them, most common first.
  Click one to list only its prompts, and again to list them all. A search then
  looks only at those.
- The tags of a prompt are below its text.
- Select a prompt to see its full plain text in the right pane. Click **Edit** to
  change it and its choices. Before that, a click in the text and a stray key change
  nothing.
- A pencil in the list marks what isn't saved. **Cancel** drops those changes, and so
  does closing the window. Editing ends with that, with **Done**, or when you go to
  another prompt.
- Choose **Copy** to put the text on the clipboard and dismiss the window. A small card
  near the bottom of the screen then says for a second what was copied. On X11 it is
  near the bottom of where the window was. GNOME on Wayland lets no app place one, so
  there it is a notification. If you changed the prompt, this is **Save and Copy**. A
  successful copy adds one to the prompt's count. Browsing and editing leave the count
  unchanged.

## Workspace

| Binary | Package | Responsibility |
| --- | --- | --- |
| `cuecard` | [cuecard-cli](crates/cli) | Non-interactive commands, JSON output, SQLite storage, search, ranking, and clipboard access |
| `cuecard-gui` | [cuecard-gui](crates/gui) | GPUI window, keyboard navigation, selection, and in-memory drafts |

The desktop app and the [Raycast extension](raycast) invoke the CLI as a
subprocess. Only the CLI accesses the database. They tell it what you picked, and it
puts that into the prompt it copies. The desktop app takes the function that finds each
`{{name}}` from the CLI's crate, to show your picks while you type.

## Development checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
(cd raycast && npm ci && npm run build)
```

The clipboard test needs a display and replaces what is on its clipboard, so it
only runs when asked for:

```sh
env -u WAYLAND_DISPLAY xvfb-run cargo test --workspace --locked -- --ignored
```
