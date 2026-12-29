//! What the desktop app takes from the `cuecard` command instead of running it: how to
//! read a text, because the app shows what is in one while you type it.

use std::{mem, ops::Range};

/// Each `{{name}}` in the text, first to last: where it is, and its name.
pub fn placeholders(text: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    let mut start = 0;
    text.match_indices("}}").filter_map(move |(close, _)| {
        let from = mem::replace(&mut start, close + 2);
        // From the nearest braces, so that a stray pair before them doesn't matter.
        let open = from + text[from..close].rfind("{{")?;
        Some((open..close + 2, text[open + 2..close].trim()))
    })
}
