//! What the fields on the right hold, and how that differs from what is saved.

use gpui_base::input::{InlineToken, InputContent};

use crate::cli::Prompt;

/// What you changed, and only that: saving a new title must not bring back text
/// that has been changed elsewhere since.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub title: Option<String>,
    pub text: Option<String>,
    pub tags: Option<String>,
}

impl Draft {
    /// Drops what is already saved. `None` means nothing is left.
    pub fn unsaved(self, saved: Option<&Prompt>) -> Option<Self> {
        let saved = saved.map(Content::from).unwrap_or_default();
        let draft = Self {
            title: self.title.filter(|new| new.trim() != saved.title),
            text: self.text.filter(|new| *new != saved.text),
            tags: self
                .tags
                .filter(|new| tag_names(new) != tag_names(&saved.tags)),
        };
        (draft != Self::default()).then_some(draft)
    }
}

/// What the fields on the right show.
#[derive(Default)]
pub struct Content {
    pub title: String,
    pub text: String,
    /// Like "git review ", with a space at the end for going on with another.
    pub tags: String,
}

impl From<&Prompt> for Content {
    fn from(prompt: &Prompt) -> Self {
        Self {
            title: prompt.title.clone().unwrap_or_default(),
            text: prompt.body.clone(),
            tags: prompt.tags.iter().map(|tag| format!("{tag} ")).collect(),
        }
    }
}

/// Reads tags the way the `cuecard` command does, so that writing the same ones
/// differently isn't a change.
pub fn tag_names(tags: &str) -> Vec<String> {
    let mut names = Vec::new();
    for name in tags.split(separates_tags) {
        let name = name.trim_start_matches('#').to_lowercase();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn separates_tags(letter: char) -> bool {
    letter.is_whitespace() || letter == ','
}

/// Shows each tag as one piece, except the one the caret is in. That is still being
/// typed.
pub fn tag_content(tags: &str, caret: Option<usize>) -> InputContent {
    let mut content = InputContent::new(tags.to_owned());
    let mut start = 0;
    for word in tags.split_inclusive(separates_tags) {
        let tag = word.trim_end_matches(separates_tags);
        let end = start + tag.len();
        let typing = caret.is_some_and(|caret| start < caret && caret <= end);
        if let Some(name) = tag_names(tag).pop().filter(|_| !typing) {
            let token = InlineToken::new(name.clone(), tag.to_owned()).with_label(name);
            // Text the field can't show as one piece stays as it is.
            let with_token = content.clone().with_token(start..end, token);
            content = with_token.unwrap_or(content);
        }
        start += word.len();
    }
    content
}
