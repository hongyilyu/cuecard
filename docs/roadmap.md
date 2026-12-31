# Cuecard product roadmap

Cuecard is a local prompt library for macOS and Linux. The goal is to find a
prompt in a few keystrokes, adapt it for the task at hand, and copy it.

## MVP

### Prompt library

- Manually create, view, edit, and delete prompts stored locally in SQLite.
- Each prompt has a required plain-text body that supports multiple lines
  and an optional title. When the title is empty, the first non-blank
  line of the prompt serves as its label.
- A prompt can have tags. Each is one lowercase word.
- A prompt can leave parts open, each with a name and a list of choices. One of the
  choices is the default.
- A new library starts with one prompt. It asks an agent to save a prompt with the
  `cuecard` command.

### Search and ranking

- Search works like fzf. It matches titles and tags fuzzily. In the prompt text a word
  has to be there as typed, because a long text has the letters of almost any word.
- You can list only the prompts with a tag, and search among those.
- The library shows the most frequently copied prompts first. Search results
  show the most relevant first, and copy count breaks ties.
- Each successful copy adds one to the prompt's count. Browsing, editing,
  saving, and failed copies leave the count unchanged.

### Desktop window

- Opening the app shows a compact GPUI window. The app sets up no keyboard
  shortcut of its own. On Linux the desktop's shortcut settings can run it.
- The window goes behind when you click another app, and drafts wait there.
  Opening the app again brings it back.
- The left pane contains the search field, the tags to filter by and the prompt
  list. The right pane shows the selected prompt in a plain-text editor without
  Markdown rendering, with its tags below.
- The right pane takes changes only after you choose **Edit**, also to the choices, so
  that a stray key does nothing.
- Use the keyboard to search, move through results, edit the selection,
  copy a prompt, or dismiss the window. The first nine prompts each show a
  number key that goes to them. Copying is always a step of its own.

- Above the text you pick what goes into the parts a prompt leaves open, and change
  what there is to pick from. The text shows what you picked.

### Drafts and clipboard

Edits stay in memory until you save or cancel them. What you pick is not an edit. It
goes into the copy, not into the saved prompt. To use changed text once
without saving it, select it all and copy it as in any other app.

| Action | Result |
| --- | --- |
| **Edit** | Let you change the title, the text and the tags. |
| **Copy** | Copy the prompt to the clipboard. On success, count the copy, dismiss the window and say what was copied. |
| **Save and Copy** | Takes the place of **Copy** while there are changes. Save them, then copy. |
| **Save** | Save the changes and stay. It has a keyboard shortcut, not a button. |
| **Cancel** | Discard the changes to this prompt, stop editing and stay. |
| **Done** | Takes the place of **Cancel** while there are no changes. Stop editing and stay. |
| **Dismiss** | Discard all unsaved drafts. Reopening the window shows the saved prompts. |

### CLI and architecture

The Rust workspace has two binary crates. The CLI owns the application
logic, so the MVP needs no separate core crate.

- **`cuecard-cli`** provides the non-interactive `cuecard` command and
  returns structured JSON. It handles prompt management, SQLite access,
  search, ranking, and clipboard operations. For a draft, it accepts the
  text through standard input and uses the saved prompt's ID to count the
  copy without storing the draft. It also puts the picked values into a prompt
  it copies, so the other programs only say what was picked. It refuses to save a
  text and choices that don't match, unless told to.
- **`cuecard-gui`** manages the GPUI window, keyboard navigation, selection,
  and in-memory drafts. It invokes the CLI as a subprocess for all library
  and clipboard operations. To show the picks in a text while you type, it uses
  the CLI's own function for finding them.

## Raycast extension

On macOS, Raycast can search the library, filter by tag and copy a prompt. When a
prompt leaves parts open, a form asks what goes into them. It runs the CLI like the
desktop app does, so the order and the copy counts are the same. It does not write,
edit or delete prompts.

## Post-MVP

### Agent integration

Agents can save prompts with the `cuecard` command when you paste them the prompt
that a new library starts with. To let them find and use prompts without being
asked, Cuecard could add a skill file or a `cuecard mcp` subcommand that starts
a temporary Model Context Protocol (MCP) server on demand.

Users could also ask an agent to review their conversation history,
identify frequently repeated prompts missing from the library, and
suggest additions.

### Other planned features

- **Pinning** — Keep selected prompts within reach regardless of copy count.
- **Sync** — Synchronize prompt libraries across devices.

## Future considerations

Passive prompt capture and automatic prompt history remain open questions.
First evaluate whether agent-assisted discovery meets the same need.

## Non-goals

Automatic pasting into other applications is out of scope. Cuecard copies
text to the clipboard. You decide where and when to paste it.
