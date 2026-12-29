//! The section above the text, where you pick what goes into its open parts and say
//! what there is to pick from.

mod view;

use std::{collections::HashMap, iter, ops::Range, slice};

use gpui::{
    App, AppContext, ClipboardItem, Context, Entity, EntityId, Focusable, Global, Role,
    ScrollHandle, Subscription, Window,
};
use gpui_base::input::{InputEvent, InputState};

use super::{
    Card, EditText, EditTitle, Launcher, NextValue, PreviousValue, accessibility,
    choices::{Picks, content, fill, places, replace},
};
use crate::cli::Choice;

/// The section is folded away. The next window opens like that too.
struct Folded;

impl Global for Folded {}

#[derive(Default)]
pub struct Section {
    /// What the section shows, like the title and text fields have theirs.
    pub choices: Vec<Choice>,
    /// Fields for words that aren't among the options, by the name of the choice.
    others: HashMap<String, Entry>,
    /// The fields for changing the choices, one row each, while you do that.
    rows: Option<Vec<Row>>,
    /// The caret has been in the text, so that is where a value goes.
    pub caret_placed: bool,
    scroll: ScrollHandle,
}

struct Row {
    name: Entry,
    options: Vec<Entry>,
    /// The field with the option that is the default.
    default: Option<EntityId>,
}

/// A field in the section.
struct Entry {
    input: Entity<InputState>,
    /// What it last held, without the blank space around it.
    words: String,
    _subscription: Subscription,
}

impl Entry {
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }
}

impl Row {
    fn entries(&self) -> impl Iterator<Item = &Entry> {
        iter::once(&self.name).chain(&self.options)
    }

    /// The options and which one is the default. You may be about to write in a blank
    /// field, and one that says the same as another adds nothing.
    fn options(&self) -> (Vec<String>, Option<String>) {
        let mut options: Vec<String> = Vec::new();
        let mut default = None;
        for entry in self.options.iter().filter(|entry| !entry.words.is_empty()) {
            if self.default == Some(entry.input.entity_id()) {
                default = Some(entry.words.clone());
            }
            if !options.contains(&entry.words) {
                options.push(entry.words.clone());
            }
        }
        let default = default.or_else(|| options.first().cloned());
        (options, default)
    }
}

impl Section {
    fn entries(&self) -> Vec<&Entry> {
        match &self.rows {
            Some(rows) => rows.iter().flat_map(Row::entries).collect(),
            None => {
                let others = self.choices.iter();
                others.filter_map(|it| self.others.get(&it.name)).collect()
            }
        }
    }
}

impl Launcher {
    /// What you picked for the selected prompt.
    fn picks_here(&self) -> Picks {
        let picks = self.selected.and_then(|card| self.picks.get(&card));
        picks.cloned().unwrap_or_default()
    }

    /// Which choices the text names.
    fn used(&self, cx: &App) -> Vec<bool> {
        let text = self.text.read(cx).value();
        let places = places(&text, &self.section.choices);
        let choices = self.section.choices.iter();
        choices
            .map(|choice| places.iter().any(|(_, it)| it.name == choice.name))
            .collect()
    }

    pub(super) fn move_picks(&mut self, from: Card, to: Card) {
        if let Some(picks) = self.picks.remove(&from) {
            self.picks.insert(to, picks);
        }
    }

    /// Shows the choices of the selected prompt, ready to pick from.
    pub(super) fn show_choices(
        &mut self,
        choices: Vec<Choice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had_keyboard = self.entry_with_keyboard(window, cx).is_some();
        self.section = Section {
            choices,
            caret_placed: self.text.focus_handle(cx).is_focused(window),
            ..Default::default()
        };
        self.add_others(window, cx);
        self.show_picks(cx);
        if had_keyboard {
            self.search
                .update(cx, |search, cx| search.focus(window, cx));
        }
    }

    /// Adds the fields for words that aren't among the options.
    fn add_others(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picks = self.picks_here();
        for choice in self.section.choices.clone() {
            let pick = picks.get(&choice.name);
            if choice.options.is_empty() || pick.is_some_and(|it| !choice.options.contains(it)) {
                self.add_other(&choice, pick.map_or("", String::as_str), window, cx);
            }
        }
    }

    fn add_other(
        &mut self,
        choice: &Choice,
        words: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = match choice.options.is_empty() {
            true => "Type a value",
            false => "Something else",
        };
        let entry = Self::entry(words, choice.name.clone(), placeholder, window, cx);
        self.section.others.insert(choice.name.clone(), entry);
    }

    fn entry(
        words: &str,
        label: String,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entry {
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .default_value(words.to_owned())
                .placeholder(placeholder);
            input.set_accessibility(accessibility(Role::TextInput, label));
            input
        });
        Entry {
            words: words.to_owned(),
            _subscription: cx.subscribe_in(&input, window, Self::typed),
            input,
        }
    }

    /// Shows the picked words in the text.
    pub(super) fn show_picks(&self, cx: &mut Context<Self>) {
        let picks = self.picks_here();
        self.text.update(cx, |field, cx| {
            let selections = field.selections().into_iter();
            let carets: Vec<_> = selections.flat_map(|(it, _)| [it.start, it.end]).collect();
            let content = content(&field.value(), &self.section.choices, &picks, &carets);
            // Fails only while an input method is composing a word.
            let _ = field.set_tokens(content, cx);
        });
    }

    /// Picks `words` for this copy, or the default if there are none.
    fn fill_in(&mut self, name: &str, words: Option<String>, cx: &mut Context<Self>) {
        let Some(card) = self.selected else {
            return;
        };
        let picks = self.picks.entry(card).or_default();
        match words.filter(|words| !words.is_empty()) {
            Some(words) => picks.insert(name.to_owned(), words),
            None => picks.remove(name),
        };
        self.failure = None;
        self.show_picks(cx);
        cx.notify();
    }

    fn pick_option(
        &mut self,
        name: &str,
        option: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fill_in(name, Some(option.to_owned()), cx);
        self.close_other(name, window, cx);
    }

    fn close_other(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let other = self.section.others.remove(name);
        if other.is_some_and(|other| other.has_keyboard(window, cx)) {
            self.search
                .update(cx, |search, cx| search.focus(window, cx));
        }
    }

    fn write_other(&mut self, choice: &Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.add_other(choice, "", window, cx);
        self.focus_entry(&self.section.others[&choice.name].input, window, cx);
        cx.notify();
    }

    /// Makes `option` the one a prompt starts with.
    fn pin(&mut self, name: &str, option: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut choices = self.section.choices.iter_mut();
        if let Some(choice) = choices.find(|choice| choice.name == name) {
            choice.default = Some(option.to_owned());
        }
        self.fill_in(name, None, cx);
        self.close_other(name, window, cx);
        self.choices_changed(cx);
    }

    fn choices_changed(&mut self, cx: &mut Context<Self>) {
        self.show_picks(cx);
        let choices = self.section.choices.clone();
        self.change(|draft| draft.choices = Some(choices), cx);
    }

    /// Goes to the first field that must be filled in before copying, if there is one.
    pub(super) fn ask_for_missing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let picks = self.picks_here();
        let text = self.text.read(cx).value();
        let missing = places(&text, &self.section.choices)
            .into_iter()
            .find(|(_, choice)| choice.picked(&picks).is_none());
        let Some(name) = missing.map(|(_, choice)| choice.name.clone()) else {
            return false;
        };
        self.stop_changing(window, cx);
        self.unfold(cx);
        self.focus_entry(&self.section.others[&name].input, window, cx);
        self.failure = Some(format!("Fill in “{name}” first"));
        true
    }

    fn folded(cx: &App) -> bool {
        cx.has_global::<Folded>()
    }

    fn fold(&mut self, cx: &mut Context<Self>) {
        cx.set_global(Folded);
        cx.notify();
    }

    fn unfold(&mut self, cx: &mut Context<Self>) {
        if Self::folded(cx) {
            cx.remove_global::<Folded>();
        }
        cx.notify();
    }

    fn focus_entry(&self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// Goes on from the title or a field in the section to what comes after it.
    pub(super) fn next_value(
        &mut self,
        _: &NextValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = self.entry_with_keyboard(window, cx).map_or(0, |at| at + 1);
        match self
            .section
            .entries()
            .get(next)
            .filter(|_| !Self::folded(cx))
        {
            Some(entry) => self.focus_entry(&entry.input, window, cx),
            None => self.edit_text(&EditText, window, cx),
        }
    }

    pub(super) fn previous_value(
        &mut self,
        _: &PreviousValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.entry_with_keyboard(window, cx);
        match at.and_then(|at| self.section.entries().into_iter().nth(at.checked_sub(1)?)) {
            Some(entry) => self.focus_entry(&entry.input, window, cx),
            None => self.edit_title(&EditTitle, window, cx),
        }
    }

    /// You are typing words for this copy.
    pub(super) fn filling_in(&self, window: &Window, cx: &App) -> bool {
        self.section.rows.is_none() && self.entry_with_keyboard(window, cx).is_some()
    }

    fn entry_with_keyboard(&self, window: &Window, cx: &App) -> Option<usize> {
        let mut entries = self.section.entries().into_iter();
        entries.position(|entry| entry.has_keyboard(window, cx))
    }

    /// Turns the choices into fields to change them in.
    fn start_changing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.section.choices.clone().into_iter().map(|choice| {
            let options: Vec<_> = iter::zip(1.., &choice.options)
                .map(|(number, option)| {
                    Self::option_entry(option, number, &choice.name, window, cx)
                })
                .collect();
            let default = options
                .iter()
                .find(|entry| Some(&entry.words) == choice.default.as_ref())
                .map(|entry| entry.input.entity_id());
            Row {
                name: Self::entry(&choice.name, "Name".into(), "Name", window, cx),
                options,
                default,
            }
        });
        self.section.rows = Some(rows.collect());
        self.section.others.clear();
        self.unfold(cx);
    }

    fn option_entry(
        option: &str,
        number: usize,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entry {
        Self::entry(
            option,
            format!("Choice {number} of {name}"),
            "Choice",
            window,
            cx,
        )
    }

    fn stop_changing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.section.rows.is_some() {
            let caret_placed = self.section.caret_placed;
            self.show_choices(self.section.choices.clone(), window, cx);
            self.section.caret_placed = caret_placed;
        }
        cx.notify();
    }

    fn typed(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let words = input.read(cx).value().trim().to_owned();
        let Some(rows) = &mut self.section.rows else {
            let mut others = self.section.others.iter_mut();
            if let InputEvent::Change = event
                && let Some((name, other)) = others.find(|(_, other)| other.input == *input)
            {
                other.words = words.clone();
                let name = name.clone();
                self.fill_in(&name, Some(words), cx);
            }
            return;
        };
        let place = rows.iter_mut().enumerate().find_map(|(at, row)| {
            let option = row.options.iter().position(|it| it.input == *input);
            (option.is_some() || row.name.input == *input).then_some((at, option))
        });
        let Some((at, option)) = place else {
            return;
        };
        match (event, option) {
            (InputEvent::PressEnter { .. }, _) => self.add_option(at, window, cx),
            (InputEvent::Change, None) => self.rename(at, words, window, cx),
            (InputEvent::Change, Some(option)) => {
                let old = std::mem::replace(&mut rows[at].options[option].words, words.clone());
                self.option_changed(at, &old, Some(words), cx);
            }
            _ => {}
        }
    }

    /// Updates the choice from its row. What you picked changes along.
    fn option_changed(
        &mut self,
        at: usize,
        old: &str,
        new: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.section.rows.as_ref().and_then(|rows| rows.get(at)) else {
            return;
        };
        let choice = &mut self.section.choices[at];
        (choice.options, choice.default) = row.options();
        let name = choice.name.clone();
        if self.picks_here().get(&name).is_some_and(|pick| pick == old) {
            self.fill_in(&name, new, cx);
        }
        self.choices_changed(cx);
    }

    /// A name you are still typing, or that is taken, waits until it can be used.
    fn rename(&mut self, at: usize, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let taken = self
            .section
            .choices
            .iter()
            .any(|choice| choice.name == name);
        if name.is_empty() || name.contains(['{', '}', '=']) || taken {
            cx.notify();
            return;
        }
        let old = self.section.choices[at].clone();
        self.section.choices[at].name = name.clone();
        if let Some(words) = self.picks_here().remove(&old.name) {
            self.fill_in(&old.name, None, cx);
            self.fill_in(&name, Some(words), cx);
        }
        let placeholder = self.section.choices[at].placeholder();
        self.replace_in_text(&old, &placeholder, window, cx);
        self.choices_changed(cx);
    }

    /// Puts `words` wherever the text names the choice. Undo in the text starts over
    /// from there: going back would bring a name into it that no choice has.
    fn replace_in_text<'a>(
        &mut self,
        choice: &'a Choice,
        words: &'a str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.text.read(cx).value();
        let places = places(&text, slice::from_ref(choice));
        if places.is_empty() {
            return;
        }
        let replaced = replace(&text, slice::from_ref(choice), |_| words);
        let moved = |at: usize| {
            let before = places.iter().filter(|(place, _)| place.end <= at);
            before.fold(at, |at, (place, _)| at + words.len() - place.len())
        };
        self.text.update(cx, |field, cx| {
            let Range { start, end } = field.selected_range();
            let scroll = field.scroll_offset();
            field.set_value(replaced.clone(), window, cx);
            field.set_selected_range(moved(start)..moved(end), cx);
            field.set_scroll_offset(scroll, cx);
        });
        self.change(|draft| draft.text = Some(replaced), cx);
    }

    /// Removes the choice. The words you see stay in the text.
    fn remove_value(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rows) = &mut self.section.rows else {
            return;
        };
        let row = rows.remove(at);
        let choice = self.section.choices.remove(at);
        let picks = self.picks_here();
        self.replace_in_text(&choice, choice.shown(&picks), window, cx);
        self.fill_in(&choice.name, None, cx);
        self.choices_changed(cx);
        if row.entries().any(|entry| entry.has_keyboard(window, cx)) {
            self.edit_text(&EditText, window, cx);
        }
    }

    fn add_option(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rows) = &mut self.section.rows else {
            return;
        };
        let name = &self.section.choices[at].name;
        let entry = Self::option_entry("", rows[at].options.len() + 1, name, window, cx);
        let input = entry.input.clone();
        rows[at].options.push(entry);
        self.focus_entry(&input, window, cx);
        cx.notify();
    }

    fn remove_option(
        &mut self,
        at: usize,
        option: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rows) = &mut self.section.rows else {
            return;
        };
        let removed = rows[at].options.remove(option);
        self.option_changed(at, &removed.words, None, cx);
        if removed.has_keyboard(window, cx) {
            self.edit_text(&EditText, window, cx);
        }
    }

    /// Makes a choice out of the words selected in the text, or an empty one.
    fn new_value(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_text = self.text.focus_handle(cx).is_focused(window);
        let text = self.text.read(cx);
        let mut place = text.selected_range();
        let selected = text.selected_value();
        let words = if in_text { selected.trim() } else { "" };
        if in_text {
            place.start += selected.len() - selected.trim_start().len();
            place.end = place.start + words.len();
        }
        let has_value = text
            .tokens()
            .iter()
            .any(|it| it.range().start < place.end && place.start < it.range().end);
        if !words.is_empty() && (has_value || words.contains(['\n', '\r'])) {
            self.failure = Some("Select words on one line, without a value in them".into());
            cx.notify();
            return;
        }
        let option = Some(words.to_owned()).filter(|it| !it.is_empty());
        let choice = Choice {
            name: (1..)
                .map(|number| format!("Value {number}"))
                .find(|name| self.section.choices.iter().all(|it| it.name != *name))
                .unwrap_or_default(),
            options: option.iter().cloned().collect(),
            default: option,
        };
        self.section.choices.push(choice.clone());
        self.start_changing(window, cx);
        self.choices_changed(cx);
        if in_text {
            self.put_in_text(&choice, place, window, cx);
        }
        self.section.scroll.scroll_to_bottom();
        let rows = self.section.rows.iter().flatten();
        if let Some(name) = rows.last().map(|row| row.name.input.clone()) {
            self.focus_entry(&name, window, cx);
        }
    }

    fn put_in_text(
        &self,
        choice: &Choice,
        place: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let token = choice.token(&choice.placeholder(), &self.picks_here());
        self.text.update(cx, |text, cx| {
            // Fails only while an input method is composing a word.
            let _ = text.replace_range_with_token(place, token, window, cx);
        });
    }

    /// Puts the choice where the caret is in the text, or was, and otherwise at the end.
    fn insert(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self.section.choices[at].clone();
        let text = self.text.read(cx);
        let place = match self.section.caret_placed {
            true => text.selected_range().end,
            false => text.value().len(),
        };
        self.put_in_text(&choice, place..place, window, cx);
    }

    /// Copies what you see in the text instead of the braces behind it.
    pub(super) fn copy_selection(&self, cx: &mut Context<Self>) {
        let text = self.text.read(cx);
        let value = text.value();
        let mut selected: Vec<_> = text.selections().into_iter().map(|(it, _)| it).collect();
        selected.sort_by_key(|range| range.start);
        if self.section.choices.is_empty() || selected.iter().all(Range::is_empty) {
            return;
        }
        let picks = self.picks_here();
        let copied: Vec<_> = selected
            .into_iter()
            .map(|range| fill(&value[range], &self.section.choices, &picks))
            .collect();
        cx.write_to_clipboard(ClipboardItem::new_string(copied.join("\n")));
        cx.stop_propagation();
    }
}
