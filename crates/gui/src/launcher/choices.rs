//! Filling in the parts that a text leaves open.

use std::{collections::HashMap, ops::Range};

use gpui_base::input::{InlineToken, InputContent};

use crate::cli::Choice;

/// The words you picked for this copy, by the name of the choice.
pub type Picks = HashMap<String, String>;

impl Choice {
    pub fn picked<'a>(&'a self, picks: &'a Picks) -> Option<&'a str> {
        let words = picks.get(&self.name).or(self.default.as_ref());
        words.map(String::as_str)
    }

    /// What the text shows in its place.
    pub fn shown<'a>(&'a self, picks: &'a Picks) -> &'a str {
        self.picked(picks).unwrap_or(&self.name)
    }

    /// What stands for it in the saved text.
    pub fn placeholder(&self) -> String {
        format!("{{{{{}}}}}", self.name)
    }

    pub fn token(&self, placeholder: &str, picks: &Picks) -> InlineToken {
        InlineToken::new(self.name.clone(), placeholder.to_owned())
            .with_label(self.shown(picks).to_owned())
    }
}

/// Where the text names a choice, first to last. Reads the braces the way the `cuecard`
/// command does.
pub fn places<'a>(text: &str, choices: &'a [Choice]) -> Vec<(Range<usize>, &'a Choice)> {
    let mut places = Vec::new();
    let mut start = 0;
    while let Some(length) = text[start..].find("}}") {
        let end = start + length;
        if let Some(open) = text[start..end].rfind("{{") {
            let open = start + open;
            let name = text[open + 2..end].trim();
            let choice = choices.iter().find(|choice| choice.name == name);
            places.extend(choice.map(|choice| (open..end + 2, choice)));
        }
        start = end + 2;
    }
    places
}

/// The first choice that the text names and that has no words yet.
pub fn missing<'a>(text: &str, choices: &'a [Choice], picks: &Picks) -> Option<&'a Choice> {
    let mut places = places(text, choices).into_iter();
    let (_, choice) = places.find(|(_, choice)| choice.picked(picks).is_none())?;
    Some(choice)
}

/// Puts the picked words into the text.
pub fn fill(text: &str, choices: &[Choice], picks: &Picks) -> String {
    let places = places(text, choices).into_iter();
    put(
        text,
        places.map(|(place, choice)| (place, choice.shown(picks))),
    )
    .0
}

/// Puts words in these places of the text, and says where they are then.
pub fn put<'a>(
    text: &str,
    words: impl IntoIterator<Item = (Range<usize>, &'a str)>,
) -> (String, Vec<Range<usize>>) {
    let (mut result, mut places, mut start) = (String::new(), Vec::new(), 0);
    for (place, words) in words {
        result.push_str(&text[start..place.start]);
        places.push(result.len()..result.len() + words.len());
        result.push_str(words);
        start = place.end;
    }
    result.push_str(&text[start..]);
    (result, places)
}

/// Shows the picked words in the text, each as one piece, except where one of `carets`
/// is between the braces.
pub fn content(text: &str, choices: &[Choice], picks: &Picks, carets: &[usize]) -> InputContent {
    let mut content = InputContent::new(text.to_owned());
    for (place, choice) in places(text, choices) {
        if carets.iter().any(|at| place.start < *at && *at < place.end) {
            continue;
        }
        let token = choice.token(&text[place.clone()], picks);
        // Text the field can't show as one piece stays as it is.
        let with_token = content.clone().with_token(place, token);
        content = with_token.unwrap_or(content);
    }
    content
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_only_what_names_a_choice() {
        let choice = |name: &str, default: Option<&str>| Choice {
            name: name.into(),
            options: default.map(Into::into).into_iter().collect(),
            default: default.map(Into::into),
        };
        let choices = [choice("Where", Some("{{Ticket}}")), choice("Ticket", None)];
        let picks = Picks::from([("Ticket".into(), "AB-12".into())]);
        for (text, expected) in [
            ("in {{Where}}, for {{ Ticket }}", "in {{Ticket}}, for AB-12"),
            ("{{{Ticket}}} {{Tickets}} {{}}", "{AB-12} {{Tickets}} {{}}"),
            ("{{ a {{Ticket}} }}", "{{ a AB-12 }}"),
            ("{{Ticket}", "{{Ticket}"),
        ] {
            assert_eq!(fill(text, &choices, &picks), expected);
        }
        assert_eq!(fill("{{Ticket}}", &choices, &Picks::new()), "Ticket");
    }
}
