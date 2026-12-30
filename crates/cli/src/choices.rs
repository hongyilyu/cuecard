//! What a prompt leaves open: each `{{name}}` in its text gets a value when you copy it.

use std::{collections::HashSet, error, str::FromStr};

use cuecard_cli::placeholders;
use rusqlite::{
    ToSql,
    types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Deserialize, Serialize};

use crate::error::Error;

type Invalid = Box<dyn error::Error + Send + Sync>;

/// The choices of one prompt. Each has a different name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Choices(Vec<Choice>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    name: String,
    /// What to pick from. A copy can use any other value too.
    #[serde(default)]
    options: Vec<String>,
    /// One of the options. `None` when there are none, and then each copy needs a value.
    default: Option<String>,
}

/// A piece of a text: words, or the name of the choice whose value goes there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Text(String),
    Choice(String),
}

/// A value for one copy, written `name=value`.
#[derive(Debug, Clone)]
pub struct Pick {
    name: String,
    value: String,
}

impl Choices {
    fn get(&self, name: &str) -> Option<&Choice> {
        self.0.iter().find(|choice| choice.name == name)
    }

    fn default(&self, name: &str) -> Option<&String> {
        self.get(name)?.default.as_ref()
    }

    /// Refuses a `text` that names what isn't a choice, or doesn't name each choice.
    pub fn check(&self, text: &str) -> Result<(), Error> {
        let (mut names, mut problems) = (Vec::new(), Vec::new());
        for (_, name) in placeholders(text) {
            if names.contains(&name) {
                continue;
            }
            names.push(name);
            if self.get(name).is_none() {
                problems.push(format!(
                    "the text has {{{{{name}}}}}, but no choice is named `{name}`"
                ));
            }
        }
        for Choice { name, .. } in &self.0 {
            if !names.contains(&name.as_str()) {
                problems.push(format!(
                    "there is a choice named `{name}`, but no {{{{{name}}}}} in the text"
                ));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(Error::Mismatch(problems))
        }
    }

    /// `text` in pieces. Braces around anything else stay in the words as they are, since
    /// prompts can be about templates.
    pub fn parts(&self, text: &str) -> Vec<Part> {
        let words = |words: &str| (!words.is_empty()).then(|| Part::Text(words.to_owned()));
        let (mut parts, mut start) = (Vec::new(), 0);
        for (place, name) in placeholders(text) {
            if self.get(name).is_some() {
                parts.extend(words(&text[start..place.start]));
                parts.push(Part::Choice(name.to_owned()));
                start = place.end;
            }
        }
        parts.extend(words(&text[start..]));
        parts
    }

    /// A text as a list shows it: with the defaults, or else the bare names.
    pub fn preview(&self, parts: &[Part]) -> String {
        let shown = parts.iter().map(|part| match part {
            Part::Text(words) => words.as_str(),
            Part::Choice(name) => self.default(name).unwrap_or(name),
        });
        shown.collect()
    }

    /// `text` ready to use: with the `picks`, or else the defaults.
    pub fn fill(&self, text: &str, picks: &[Pick]) -> Result<String, Error> {
        if let Some(pick) = picks.iter().find(|pick| self.get(&pick.name).is_none()) {
            let names: Vec<_> = self.0.iter().map(|choice| &*choice.name).collect();
            return Err(Error::UnknownChoice(pick.name.clone(), names.join(", ")));
        }
        let mut missing = Vec::new();
        let parts = self.parts(text).into_iter();
        let filled = parts.map(|part| match part {
            Part::Text(words) => words,
            Part::Choice(name) => {
                let pick = picks.iter().rfind(|pick| pick.name == name);
                let value = pick.map(|pick| &pick.value).or(self.default(&name));
                if value.is_none() && !missing.contains(&name) {
                    missing.push(name);
                }
                value.cloned().unwrap_or_default()
            }
        });
        let filled = filled.collect();
        if missing.is_empty() {
            Ok(filled)
        } else {
            Err(Error::MissingValue(missing))
        }
    }
}

impl FromStr for Choices {
    type Err = Invalid;

    fn from_str(json: &str) -> Result<Self, Invalid> {
        let mut choices: Vec<Choice> = serde_json::from_str(json)?;
        let mut names = HashSet::new();
        for choice in &mut choices {
            let name = one_line(&choice.name)?;
            if name.contains(['{', '}', '=']) {
                return Err(format!("the name `{name}` can't have braces or `=` in it").into());
            }
            if !names.insert(name.clone()) {
                return Err(format!("two choices are named `{name}`").into());
            }
            let mut options = Vec::new();
            for option in &choice.options {
                let option = one_line(option)?;
                if options.contains(&option) {
                    return Err(format!("`{name}` has the option `{option}` twice").into());
                }
                options.push(option);
            }
            let default = match &choice.default {
                Some(default) => {
                    let default = one_line(default)?;
                    if !options.contains(&default) {
                        return Err(format!("`{name}` has no option `{default}`").into());
                    }
                    Some(default)
                }
                None => options.first().cloned(),
            };
            *choice = Choice {
                name,
                options,
                default,
            };
        }
        Ok(Self(choices))
    }
}

/// Names and options are lines in a form, so they have to look like one.
fn one_line(text: &str) -> Result<String, Invalid> {
    let line = text.trim();
    let breaks = |letter: char| letter.is_control() || "\u{2028}\u{2029}".contains(letter);
    if line.is_empty() || line.contains(breaks) {
        return Err("names and options can't be blank or have tabs or line breaks in them".into());
    }
    Ok(line.to_owned())
}

impl FromStr for Pick {
    type Err = Invalid;

    fn from_str(pick: &str) -> Result<Self, Invalid> {
        match pick.split_once('=') {
            Some((name, value)) if !value.trim().is_empty() => Ok(Self {
                name: name.to_owned(),
                value: value.to_owned(),
            }),
            _ => Err("write it as `name=value`, with a value that isn't blank".into()),
        }
    }
}

impl ToSql for Choices {
    fn to_sql(&self, column: Assign) -> rusqlite::Result<()> {
        let json = serde_json::to_string(self)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        json.to_sql(column)
    }
}

impl FromSql for Choices {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        value.as_str()?.parse().map_err(FromSqlError::Other)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn choices(json: Value) -> Choices {
        json.to_string().parse().unwrap()
    }

    /// Where has the default "this repo", and Ticket has none.
    fn where_and_ticket() -> Choices {
        choices(json!([
            {"name": "Where", "options": ["this repo", "the open PR"]},
            {"name": "Ticket"},
        ]))
    }

    fn fill(text: &str, picks: &[&str]) -> Result<String, Error> {
        let picks: Vec<Pick> = picks.iter().map(|pick| pick.parse().unwrap()).collect();
        where_and_ticket().fill(text, &picks)
    }

    mod parsing {
        use super::*;

        #[test]
        fn starts_with_the_first_option_unless_told_otherwise() {
            let choices = choices(json!([
                {"name": " Where ", "options": ["here ", "there"]},
                {"name": "Times", "options": ["once", "twice"], "default": "twice"},
                {"name": "Ticket", "options": [], "default": null},
            ]));
            assert_eq!(
                serde_json::to_value(choices).unwrap(),
                json!([
                    {"name": "Where", "options": ["here", "there"], "default": "here"},
                    {"name": "Times", "options": ["once", "twice"], "default": "twice"},
                    {"name": "Ticket", "options": [], "default": null},
                ])
            );
        }

        #[test]
        fn rejects_what_could_not_be_picked_or_filled_in() {
            for invalid in [
                json!({"name": "Where"}),
                json!([{"options": ["here"]}]),
                json!([{"name": "Where", "option": ["here"]}]),
                json!([{"name": " "}]),
                json!([{"name": "two\nlines"}]),
                json!([{"name": "two\u{2028}lines"}]),
                json!([{"name": "a}}b"}]),
                json!([{"name": "a=b"}]),
                json!([{"name": "Where"}, {"name": "Where "}]),
                json!([{"name": "Where", "options": [""]}]),
                json!([{"name": "Where", "options": ["two\nlines"]}]),
                json!([{"name": "Where", "options": ["here", "here "]}]),
                json!([{"name": "Where", "options": ["here"], "default": "there"}]),
                json!([{"name": "Where", "default": "there"}]),
            ] {
                assert!(invalid.to_string().parse::<Choices>().is_err(), "{invalid}");
            }
        }
    }

    mod filling {
        use super::*;

        #[test]
        fn uses_the_defaults_and_the_picks() {
            let text = "Look at {{Where}} for {{ Ticket }}. Stay in {{Where}}.";
            assert_eq!(
                fill(text, &["Ticket=AB-1"]).unwrap(),
                "Look at this repo for AB-1. Stay in this repo."
            );
            assert_eq!(
                fill(text, &["Ticket=AB-1", "Where=a=b, or\nelsewhere"]).unwrap(),
                "Look at a=b, or\nelsewhere for AB-1. Stay in a=b, or\nelsewhere."
            );
        }

        #[test]
        fn leaves_other_braces_alone() {
            for (text, filled) in [
                ("{{where}} {{Other}} {{}} {Where}", None),
                ("{{Where", None),
                ("{{{Where}}}", Some("{this repo}")),
                ("{{ {{Where}} }}", Some("{{ this repo }}")),
            ] {
                assert_eq!(fill(text, &[]).unwrap(), filled.unwrap_or(text));
            }
        }

        #[test]
        fn does_not_fill_in_what_a_value_says() {
            let filled = fill("{{Where}}", &["Where={{Ticket}}"]).unwrap();
            assert_eq!(filled, "{{Ticket}}");
        }

        #[test]
        fn needs_a_value_only_for_what_the_text_names() {
            assert_eq!(fill("{{Where}}", &[]).unwrap(), "this repo");
            let error = fill("{{Ticket}} {{Ticket}}", &[]).unwrap_err();
            assert!(matches!(error, Error::MissingValue(names) if names == ["Ticket"]));
        }

        #[test]
        fn rejects_a_pick_for_a_choice_that_is_not_there() {
            let error = fill("{{Where}}", &["where=here"]).unwrap_err();
            assert!(matches!(error, Error::UnknownChoice(name, _) if name == "where"));
        }
    }

    #[test]
    fn a_check_names_everything_that_does_not_match() {
        let problems = |text| match where_and_ticket().check(text) {
            Ok(()) => vec![],
            Err(Error::Mismatch(problems)) => problems,
            Err(error) => panic!("{error}"),
        };
        assert_eq!(problems("{{Where}} {{ Ticket }} {{Where}} {x}"), [""; 0]);
        assert_eq!(
            problems("{{Were}} {{Ticket}} {{Were}} {{ticket}}"),
            [
                "the text has {{Were}}, but no choice is named `Were`",
                "the text has {{ticket}}, but no choice is named `ticket`",
                "there is a choice named `Where`, but no {{Where}} in the text",
            ]
        );
    }

    #[test]
    fn parts_say_where_each_value_goes() {
        let parts = where_and_ticket().parts("{{Other}}: {{Where}}{{ Ticket }}.");
        assert_eq!(
            serde_json::to_value(parts).unwrap(),
            json!([
                {"text": "{{Other}}: "},
                {"choice": "Where"},
                {"choice": "Ticket"},
                {"text": "."},
            ])
        );
    }

    #[test]
    fn a_preview_shows_the_name_of_what_has_no_default() {
        let choices = where_and_ticket();
        let parts = choices.parts("Fix {{Ticket}} in {{Where}}");
        assert_eq!(choices.preview(&parts), "Fix Ticket in this repo");
    }
}
