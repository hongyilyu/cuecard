//! The Cuecard window: find a prompt on the left, read or change it on the right.

mod draft;
#[cfg(test)]
mod tests;
mod view;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    iter, mem,
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    Action, App, AppContext, Context, Entity, Focusable, KeyBinding, Pixels, Role, ScrollHandle,
    ScrollStrategy, SharedString, Size, Subscription, Task, UniformListScrollHandle, Window,
    actions,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState, TextareaState};

use self::draft::{Content, Draft, tag_content, tag_names};
use crate::{
    cli::{Error, Library, Prompt},
    theme,
};

actions!(
    launcher,
    [
        Cancel,
        Dismiss,
        Copy,
        Save,
        NewPrompt,
        Delete,
        ConfirmDelete,
        SelectPrevious,
        SelectNext,
        PreviousTag,
        NextTag,
        EditSearch,
        EditTitle,
        EditText,
        EditTags,
    ]
);

/// Copies the prompt with this number in the list, counting from 1.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = launcher, no_json)]
struct CopyNumber(usize);

/// How many prompts at the top of the list have a number to copy them with.
const NUMBERED: usize = 9;

/// The key held with Command on macOS and with Control elsewhere.
macro_rules! primary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

/// Call after `gpui_base::init`: of two bindings for the same place, the later wins.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, Some("Launcher")),
        KeyBinding::new(primary!("w"), Dismiss, Some("Launcher")),
        KeyBinding::new(primary!("enter"), Copy, Some("Launcher")),
        KeyBinding::new(primary!("s"), Save, Some("Launcher")),
        KeyBinding::new(primary!("n"), NewPrompt, Some("Launcher")),
        KeyBinding::new(primary!("shift-backspace"), Delete, Some("Launcher")),
        KeyBinding::new(primary!("f"), EditSearch, Some("Launcher")),
        KeyBinding::new(primary!("t"), EditTags, Some("Launcher")),
        KeyBinding::new("ctrl-tab", NextTag, Some("Launcher")),
        KeyBinding::new("ctrl-shift-tab", PreviousTag, Some("Launcher")),
    ]);
    let numbers: [_; NUMBERED] = [
        primary!("1"),
        primary!("2"),
        primary!("3"),
        primary!("4"),
        primary!("5"),
        primary!("6"),
        primary!("7"),
        primary!("8"),
        primary!("9"),
    ];
    cx.bind_keys(
        iter::zip(numbers, 1..)
            .map(|(keys, number)| KeyBinding::new(keys, CopyNumber(number), Some("Launcher"))),
    );
    // Keys the text fields would otherwise use themselves.
    cx.bind_keys([
        KeyBinding::new("enter", Copy, Some("Search > Input")),
        KeyBinding::new("up", SelectPrevious, Some("Search > Input")),
        KeyBinding::new("down", SelectNext, Some("Search > Input")),
        KeyBinding::new("tab", EditTitle, Some("Search > Input")),
        KeyBinding::new("enter", EditText, Some("Title > Input")),
        KeyBinding::new("down", EditText, Some("Title > Input")),
        KeyBinding::new("tab", EditText, Some("Title > Input")),
        KeyBinding::new("shift-tab", EditSearch, Some("Title > Input")),
        KeyBinding::new("enter", Save, Some("Tags > Input")),
        KeyBinding::new("tab", EditSearch, Some("Tags > Input")),
        KeyBinding::new("shift-tab", EditText, Some("Tags > Input")),
        // Last, so that it wins over what Enter does in a field.
        KeyBinding::new("enter", ConfirmDelete, Some("Confirming > Input")),
        #[cfg(target_os = "linux")]
        KeyBinding::new("ctrl-shift-z", gpui_base::input::Redo, Some("Input")),
    ]);
}

/// What a row in the list stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Card {
    /// A prompt being written, not in the library yet.
    New,
    Saved(i64),
}

/// Which prompt to copy.
#[derive(Debug, Clone, Copy)]
enum Which {
    Selected,
    Number(usize),
}

/// What someone outside the window wants from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Show,
    /// Dismiss the window if it is in front with nothing unsaved, or else show it.
    Toggle,
}

pub enum Answer {
    Done,
    /// This window can't come to the front, so open another to take over.
    Replace(Session),
}

/// What a window starts with.
#[derive(Default)]
pub struct Session {
    pub size: Option<Size<Pixels>>,
    query: String,
    filter: Option<String>,
    place: Option<Place>,
    drafts: HashMap<Card, Draft>,
}

/// Where you were in the previous window.
struct Place {
    card: Card,
    /// The field you were typing in and what was selected there. `None` is the search.
    caret: Option<(Field, Range<usize>)>,
}

#[derive(Clone, Copy)]
enum Field {
    Title,
    Text,
    Tags,
}

pub struct Launcher {
    library: Arc<dyn Library>,
    search: Entity<InputState>,
    title: Entity<InputState>,
    text: Entity<TextareaState>,
    tags: Entity<InputState>,
    /// What the latest search found, best first.
    prompts: Vec<Prompt>,
    /// The tag that listed prompts must have.
    filter: Option<String>,
    /// The list has a line of tags above it. That stays while a search finds only
    /// untagged prompts, or the list would jump as you type.
    has_tags: bool,
    /// The card on the right. Nothing is selected when a search finds nothing.
    selected: Option<Card>,
    /// Changes that aren't saved. They last until the window closes.
    drafts: HashMap<Card, Draft>,
    failure: Option<String>,
    /// That was loading the prompts, so it is over once they load.
    load_failed: bool,
    confirming_delete: bool,
    /// The search in progress. Replacing it drops the older search's results.
    searching: Option<Task<()>>,
    /// What it finds shouldn't move the selection.
    stay: bool,
    /// What to copy, asked for before the search it was meant for had finished.
    copy_when_found: Option<Which>,
    /// The save, copy or deletion in progress. There is only ever one.
    working: Option<Task<()>>,
    /// The window was dismissed before that was done.
    dismiss_when_done: bool,
    /// Since when the window isn't in front. The library can change unseen then.
    behind: Option<Instant>,
    font: SharedString,
    list: UniformListScrollHandle,
    filters: ScrollHandle,
    _subscriptions: [Subscription; 6],
}

impl Launcher {
    pub fn new(
        library: Arc<dyn Library>,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search prompts"));
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Write a prompt")
                // Undo goes back to the last pause instead of the very start.
                .undo_group_interval(Duration::from_millis(500))
        });
        let tags = cx.new(|cx| {
            InputState::new(window, cx).placeholder(format!("Add tags {}", view::keys("T")))
        });
        search.update(cx, |search, cx| {
            search.set_accessibility(accessibility(Role::SearchInput, "Search prompts"));
            search.set_value(session.query, window, cx);
            search.focus(window, cx);
        });
        title.update(cx, |title, _| {
            title.set_accessibility(accessibility(Role::TextInput, "Title"));
        });
        text.update(cx, |text, _| {
            text.set_accessibility(accessibility(Role::MultilineTextInput, "Prompt text"));
        });
        tags.update(cx, |tags, _| {
            tags.set_accessibility(accessibility(Role::TextInput, "Tags"));
        });

        let subscriptions = [
            cx.subscribe_in(&search, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.failure = None;
                    this.find(None, window, cx);
                }
            }),
            cx.subscribe(&title, |this, _, event, cx| {
                this.edited(Field::Title, event, cx);
            }),
            cx.subscribe(&text, |this, _, event, cx| {
                this.edited(Field::Text, event, cx);
            }),
            cx.subscribe(&tags, |this, _, event, cx| {
                this.edited(Field::Tags, event, cx);
            }),
            cx.observe_window_appearance(window, |_, window, cx| {
                theme::apply(window.appearance(), cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.behind = Some(Instant::now());
                } else if this.behind.take().is_some() {
                    let place = this.selected.map(|card| Place { card, caret: None });
                    this.find(place, window, cx);
                    this.stay = true;
                }
            }),
        ];
        theme::apply(window.appearance(), cx);
        // For a desktop that draws its own title bar with a close button.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            this.update(cx, |this, _| this.may_close()).unwrap_or(true)
        });

        let mut this = Self {
            library,
            search,
            title,
            text,
            tags,
            prompts: Vec::new(),
            filter: session.filter,
            has_tags: false,
            selected: None,
            drafts: session.drafts,
            failure: None,
            load_failed: false,
            confirming_delete: false,
            searching: None,
            stay: false,
            copy_when_found: None,
            working: None,
            dismiss_when_done: false,
            behind: None,
            font: theme::font(cx),
            list: UniformListScrollHandle::new(),
            filters: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.find(session.place, window, cx);
        this
    }

    pub fn answer(
        &mut self,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        // On X11 a shortcut takes the keyboard from the window while its keys are down.
        let shortcut_took_it = cx.compositor_name() == "X11"
            && self
                .behind
                .is_some_and(|since| since.elapsed() < Duration::from_millis(500));
        let in_front = window.is_window_active() || shortcut_took_it;
        if request == Request::Toggle && in_front {
            // Some desktops repeat a shortcut that is held down, which is no reason
            // to lose text.
            if self.drafts.is_empty() {
                self.dismiss(&Dismiss, window, cx);
            }
            return Answer::Done;
        }
        // Wayland lets a new window take the keyboard, but not an old one.
        if cx.compositor_name() == "Wayland" && !in_front && self.working.is_none() {
            let (title, text) = (self.title.read(cx), self.text.read(cx));
            let tags = self.tags.read(cx);
            let caret = if title.focus_handle(cx).is_focused(window) {
                Some((Field::Title, title.selected_range()))
            } else if text.focus_handle(cx).is_focused(window) {
                Some((Field::Text, text.selected_range()))
            } else if tags.focus_handle(cx).is_focused(window) {
                Some((Field::Tags, tags.selected_range()))
            } else {
                None
            };
            return Answer::Replace(Session {
                size: Some(window.window_bounds().get_bounds().size),
                query: self.search.read(cx).value().to_string(),
                filter: self.filter.take(),
                place: self.selected.map(|card| Place { card, caret }),
                drafts: mem::take(&mut self.drafts),
            });
        }
        window.activate_window();
        cx.activate(true);
        Answer::Done
    }

    /// Looks for the search text and goes to `place`, or else to the best match.
    fn find(&mut self, place: Option<Place>, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value();
        let library = self.library.clone();
        let keep = place.as_ref().map(|place| place.card);
        let search = cx.background_spawn(async move {
            let mut prompts = library.list(&query)?;
            // What you are working on stays, even if the search no longer finds it.
            if let Some(Card::Saved(id)) = keep
                && prompts.iter().all(|prompt| prompt.id != id)
            {
                let all = library.list("")?;
                prompts.splice(..0, all.into_iter().find(|prompt| prompt.id == id));
            }
            Ok(prompts)
        });
        self.copy_when_found = None;
        self.stay = false;
        self.searching = Some(cx.spawn_in(window, async move |this, cx| {
            let found = search.await;
            // Fails only when the window is gone.
            let _ = this.update_in(cx, |this, window, cx| {
                this.found(found, place, window, cx);
            });
        }));
    }

    fn found(
        &mut self,
        found: Result<Vec<Prompt>, Error>,
        place: Option<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.searching = None;
        let copy = self.copy_when_found.take();
        match found {
            Ok(prompts) => {
                self.prompts = prompts;
                self.update_has_tags(cx);
                if mem::take(&mut self.load_failed) {
                    self.failure = None;
                }
                if self.stay && place.is_some() {
                    self.keep_orphaned_draft(cx);
                }
                let place = place
                    .filter(|place| place.card == Card::New || self.prompt(place.card).is_some());
                if self.stay && self.selected_row().is_some() {
                    self.refresh(window, cx);
                } else if let Some(place) = place {
                    self.go_to(place, window, cx);
                } else {
                    self.select(self.best(), window, cx);
                }
                match copy {
                    Some(Which::Selected) => self.copy(&Copy, window, cx),
                    Some(Which::Number(number)) => {
                        self.copy_number(&CopyNumber(number), window, cx);
                    }
                    None => {}
                }
            }
            Err(error) => {
                self.load_failed = true;
                self.fail("Couldn't load your prompts", &error, cx);
            }
        }
    }

    /// Turns the changes on screen into a new prompt when theirs was deleted elsewhere.
    fn keep_orphaned_draft(&mut self, cx: &App) {
        let Some(card @ Card::Saved(_)) = self.selected else {
            return;
        };
        if self.prompt(card).is_some() || self.drafts.contains_key(&Card::New) {
            return;
        }
        if self.drafts.remove(&card).is_some() {
            let draft = Draft {
                title: Some(self.title.read(cx).value().to_string()),
                text: Some(self.text.read(cx).value().to_string()),
                tags: Some(self.tags.read(cx).value().to_string()),
            };
            self.drafts.insert(Card::New, draft);
            self.selected = Some(Card::New);
        }
    }

    fn passes_filter(&self, prompt: &Prompt) -> bool {
        self.filter
            .as_ref()
            .is_none_or(|tag| prompt.tags.contains(tag))
    }

    fn best(&self) -> Option<Card> {
        let mut prompts = self.prompts.iter();
        let best = prompts.find(|prompt| self.passes_filter(prompt))?;
        Some(Card::Saved(best.id))
    }

    /// The prompts in the list, top to bottom. The one you are on stays when you take
    /// away the tag you filter by.
    fn listed(&self) -> impl Iterator<Item = &Prompt> {
        self.prompts.iter().filter(|prompt| {
            self.passes_filter(prompt) || self.selected == Some(Card::Saved(prompt.id))
        })
    }

    /// The tags to filter by: those of the prompts found, most common first.
    fn filters(&self) -> Vec<String> {
        let mut counts = BTreeMap::<&String, usize>::new();
        for tag in self.prompts.iter().flat_map(|prompt| &prompt.tags) {
            *counts.entry(tag).or_default() += 1;
        }
        let mut filters: Vec<_> = counts.into_iter().collect();
        filters.sort_by_key(|(_, count)| Reverse(*count));
        let mut filters: Vec<_> = filters.into_iter().map(|(tag, _)| tag.clone()).collect();
        // You have to see the one that is on to turn it off.
        if let Some(tag) = self.filter.as_ref().filter(|tag| !filters.contains(tag)) {
            filters.insert(0, tag.clone());
        }
        filters
    }

    fn update_has_tags(&mut self, cx: &App) {
        let tagged = self.prompts.iter().any(|prompt| !prompt.tags.is_empty());
        let searching = !self.search.read(cx).value().trim().is_empty();
        self.has_tags = tagged || self.has_tags && searching;
        if !self.has_tags {
            self.filter = None;
        }
    }

    fn set_filter(&mut self, tag: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = tag;
        self.failure = None;
        let stays = match self.selected {
            Some(Card::New) => true,
            Some(card) => self.prompt(card).is_some_and(|it| self.passes_filter(it)),
            None => false,
        };
        let card = if stays { self.selected } else { self.best() };
        self.select(card, window, cx);
        // So that the arrow keys and Enter go on from here.
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    fn next_tag(&mut self, _: &NextTag, window: &mut Window, cx: &mut Context<Self>) {
        self.step_filter(|place, places| (place + 1) % places, window, cx);
    }

    fn previous_tag(&mut self, _: &PreviousTag, window: &mut Window, cx: &mut Context<Self>) {
        self.step_filter(|place, places| (place + places - 1) % places, window, cx);
    }

    fn step_filter(
        &mut self,
        step: impl FnOnce(usize, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Between the last tag and the first there is no filter.
        let mut places = vec![None];
        places.extend(self.filters().into_iter().map(Some));
        let place = places.iter().position(|tag| *tag == self.filter);
        let place = step(place.unwrap_or_default(), places.len());
        self.filters.scroll_to_item(place.saturating_sub(1));
        self.set_filter(places.swap_remove(place), window, cx);
    }

    /// The rows of the list, top to bottom.
    fn cards(&self) -> Vec<Card> {
        let writing = self.selected == Some(Card::New) || self.drafts.contains_key(&Card::New);
        iter::once(Card::New)
            .filter(|_| writing)
            .chain(self.listed().map(|prompt| Card::Saved(prompt.id)))
            .collect()
    }

    fn prompt(&self, card: Card) -> Option<&Prompt> {
        match card {
            Card::New => None,
            Card::Saved(id) => self.prompts.iter().find(|prompt| prompt.id == id),
        }
    }

    /// The card's title, text and tags as you last left them.
    fn content(&self, card: Card) -> Content {
        let saved = self.prompt(card).map(Content::from).unwrap_or_default();
        let draft = self.drafts.get(&card).cloned().unwrap_or_default();
        Content {
            title: draft.title.unwrap_or(saved.title),
            text: draft.text.unwrap_or(saved.text),
            tags: draft.tags.unwrap_or(saved.tags),
        }
    }

    fn select(&mut self, card: Option<Card>, window: &mut Window, cx: &mut Context<Self>) {
        self.confirming_delete = false;
        self.selected = card;
        // Setting a field's value this way isn't an edit: it sends no change and
        // starts a new undo history.
        let content = card.map(|card| self.content(card)).unwrap_or_default();
        self.title
            .update(cx, |field, cx| field.set_value(content.title, window, cx));
        self.text
            .update(cx, |field, cx| field.set_value(content.text, window, cx));
        self.tags.update(cx, |field, cx| {
            field.set_value(tag_content(&content.tags), window, cx);
        });
        if let Some(row) = self.selected_row() {
            self.list.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        if card.is_none() {
            // The fields on the right are gone, and keys go nowhere without a focus.
            self.search
                .update(cx, |search, cx| search.focus(window, cx));
        }
        cx.notify();
    }

    /// Shows what changed in the library, leaving the caret alone where nothing did.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.selected else {
            return;
        };
        let Content { title, text, tags } = self.content(card);
        // A space at the end is dropped on saving, but you may be about to go on.
        if self.title.read(cx).value().trim() != title.trim() {
            self.title
                .update(cx, |field, cx| field.set_value(title, window, cx));
        }
        if self.text.read(cx).value() != text {
            self.text
                .update(cx, |field, cx| field.set_value(text, window, cx));
        }
        if tag_names(&self.tags.read(cx).value()) != tag_names(&tags) {
            self.tags.update(cx, |field, cx| {
                field.set_value(tag_content(&tags), window, cx)
            });
        }
        cx.notify();
    }

    fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Some(place.card), window, cx);
        match place.caret {
            Some((Field::Title, range)) => self.title.update(cx, |title, cx| {
                title.focus(window, cx);
                title.set_selected_range(range, cx);
            }),
            Some((Field::Text, range)) => self.text.update(cx, |text, cx| {
                text.focus(window, cx);
                text.set_selected_range(range, cx);
            }),
            Some((Field::Tags, range)) => self.tags.update(cx, |tags, cx| {
                tags.focus(window, cx);
                tags.set_selected_range(range, cx);
            }),
            None => {}
        }
    }

    /// Selects a card because you asked for it, not because a search found it.
    fn pick(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        self.stay = true;
        self.failure = None;
        self.select(Some(card), window, cx);
    }

    fn selected_row(&self) -> Option<usize> {
        let selected = self.selected?;
        self.cards().iter().position(|card| *card == selected)
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        self.select_row(|row| row.saturating_sub(1), window, cx);
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        self.select_row(|row| row + 1, window, cx);
    }

    fn select_row(
        &mut self,
        step: impl FnOnce(usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.selected_row().map_or(0, step);
        if let Some(card) = self.cards().get(target) {
            self.pick(*card, window, cx);
        }
    }

    fn edited(&mut self, field: Field, event: &InputEvent, cx: &mut Context<Self>) {
        let (InputEvent::Change, Some(card)) = (event, self.selected) else {
            return;
        };
        let mut draft = self.drafts.remove(&card).unwrap_or_default();
        match field {
            Field::Title => draft.title = Some(self.title.read(cx).value().to_string()),
            Field::Text => draft.text = Some(self.text.read(cx).value().to_string()),
            Field::Tags => {
                let tags = self.tags.read(cx).value();
                // Fails only while an input method is composing a word.
                let _ = self
                    .tags
                    .update(cx, |field, cx| field.set_tokens(tag_content(&tags), cx));
                draft.tags = Some(tags.to_string());
            }
        }
        // While a save runs, what is saved is about to change.
        let draft = match self.working {
            Some(_) => Some(draft),
            None => draft.unsaved(self.prompt(card)),
        };
        if let Some(draft) = draft {
            self.drafts.insert(card, draft);
        }
        self.failure = None;
        self.confirming_delete = false;
        cx.notify();
    }

    fn new_prompt(&mut self, _: &NewPrompt, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Card::New, window, cx);
        self.text.update(cx, |text, cx| text.focus(window, cx));
    }

    fn edit_search(&mut self, _: &EditSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| {
            search.focus(window, cx);
            search.select_all(window, cx);
        });
    }

    fn edit_title(&mut self, _: &EditTitle, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            self.title.update(cx, |title, cx| title.focus(window, cx));
        }
    }

    fn edit_text(&mut self, _: &EditText, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| text.focus(window, cx));
    }

    fn edit_tags(&mut self, _: &EditTags, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            self.tags.update(cx, |tags, cx| tags.focus(window, cx));
        }
    }

    /// The selected card, if you are writing or changing it.
    fn editing(&self) -> Option<Card> {
        self.selected
            .filter(|card| *card == Card::New || self.drafts.contains_key(card))
    }

    /// The library takes no blank prompts, and copying one is no use.
    fn has_text(&self, card: Card) -> bool {
        !self.content(card).text.trim().is_empty()
    }

    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save_then(|_, _, _, _| {}, window, cx);
    }

    fn save_then(
        &mut self,
        then: impl FnOnce(&mut Self, Prompt, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.editing().filter(|card| self.has_text(*card)) else {
            return;
        };
        let Draft { title, text, tags } = self.drafts[&card].clone();
        self.work(
            move |library| match card {
                Card::New => library.add(
                    &title.unwrap_or_default(),
                    &tags.unwrap_or_default(),
                    &text.unwrap_or_default(),
                ),
                Card::Saved(id) => {
                    library.edit(id, title.as_deref(), tags.as_deref(), text.as_deref())
                }
            },
            move |this, saved, window, cx| match saved {
                Ok(prompt) => {
                    this.saved(card, prompt.clone(), window, cx);
                    then(this, prompt, window, cx);
                }
                Err(error) => this.fail("Couldn't save", &error, cx),
            },
            window,
            cx,
        );
    }

    fn saved(&mut self, card: Card, prompt: Prompt, window: &mut Window, cx: &mut Context<Self>) {
        let saved = Card::Saved(prompt.id);
        let draft = self.drafts.remove(&card).unwrap_or_default();
        let changed_elsewhere = self.prompt(card).is_some_and(|old| {
            draft.title.is_none() && old.title != prompt.title
                || draft.text.is_none() && old.body != prompt.body
        });
        // Anything typed while saving is still unsaved.
        if let Some(draft) = draft.unsaved(Some(&prompt)) {
            self.drafts.insert(saved, draft);
        }
        if self.selected == Some(card) {
            self.selected = Some(saved);
        }
        match self.prompts.iter_mut().find(|other| other.id == prompt.id) {
            Some(old) => *old = prompt,
            None => {
                // Where the library lists a prompt that was never copied. The search
                // may have moved on, but what you just saved shouldn't vanish.
                let row = self.prompts.partition_point(|other| other.copy_count > 0);
                self.prompts.insert(row, prompt);
            }
        }
        if let Some(row) = self.selected_row() {
            self.list.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        self.update_has_tags(cx);
        if changed_elsewhere {
            self.refresh(window, cx);
        }
        // Shows the tags the way they were saved.
        let tags = self.selected.map(|card| self.content(card).tags);
        if let Some(tags) = tags.filter(|tags| self.tags.read(cx).value() != *tags) {
            self.tags
                .update(cx, |field, cx| field.replace_all(tags, window, cx));
        }
        cx.notify();
    }

    /// Changes are saved first, so what you copy is always in the library too.
    fn copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching.is_some() {
            self.copy_when_found = Some(Which::Selected);
            return;
        }
        if self.editing().is_some() {
            self.save_then(Self::copy_saved, window, cx);
        } else if let Some(prompt) = self.selected.and_then(|card| self.prompt(card)) {
            self.copy_saved(prompt.clone(), window, cx);
        }
    }

    fn copy_saved(&mut self, prompt: Prompt, window: &mut Window, cx: &mut Context<Self>) {
        self.work(
            move |library| library.copy(prompt.id, &prompt.body),
            |this, copied, window, cx| match copied {
                Ok(_) => this.dismiss(&Dismiss, window, cx),
                Err(error) => this.fail("Couldn't copy", &error, cx),
            },
            window,
            cx,
        );
    }

    fn copy_number(
        &mut self,
        CopyNumber(number): &CopyNumber,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.searching.is_some() {
            self.copy_when_found = Some(Which::Number(*number));
            return;
        }
        let prompt = self.listed().nth(number - 1);
        let card = prompt.map(|prompt| Card::Saved(prompt.id));
        if let Some(card) = card.filter(|card| self.has_text(*card)) {
            self.pick(card, window, cx);
            self.copy(&Copy, window, cx);
        }
    }

    /// The number that copies this card.
    fn number(&self, card: Card) -> Option<usize> {
        let mut numbered = self.listed().take(NUMBERED);
        let row = numbered.position(|prompt| Card::Saved(prompt.id) == card)?;
        self.has_text(card).then_some(row + 1)
    }

    /// Only asks. Holding the keys down or clicking twice must not answer too.
    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        self.failure = None;
        self.confirming_delete = self.selected.is_some();
        cx.notify();
    }

    fn confirm_delete(&mut self, _: &ConfirmDelete, window: &mut Window, cx: &mut Context<Self>) {
        let (true, Some(card)) = (self.confirming_delete, self.selected) else {
            return;
        };
        let Card::Saved(id) = card else {
            self.remove(card, window, cx);
            return;
        };
        self.work(
            move |library| library.delete(id),
            move |this, deleted, window, cx| match deleted {
                Ok(_) => this.remove(card, window, cx),
                Err(error) => this.fail("Couldn't delete", &error, cx),
            },
            window,
            cx,
        );
    }

    /// Takes a card off the list and selects the one that moves into its place.
    fn remove(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.cards().iter().position(|other| *other == card);
        let was_selected = self.selected == Some(card);
        self.drafts.remove(&card);
        self.prompts.retain(|prompt| Card::Saved(prompt.id) != card);
        self.update_has_tags(cx);
        if was_selected {
            self.selected = None;
            let cards = self.cards();
            let next = row.and_then(|row| cards.get(row).or(cards.last())).copied();
            self.select(next, window, cx);
        }
        cx.notify();
    }

    /// One step back: out of the question, then out of your changes, then out of the
    /// window.
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirming_delete {
            self.confirming_delete = false;
            cx.notify();
            return;
        }
        // Changes that are just being saved can't be taken back.
        let Some(card) = self.editing().filter(|_| self.working.is_none()) else {
            self.dismiss(&Dismiss, window, cx);
            return;
        };
        self.failure = None;
        self.copy_when_found = None;
        if card == Card::New {
            self.remove(card, window, cx);
        } else {
            self.drafts.remove(&card);
            self.pick(card, window, cx);
        }
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, _: &mut Context<Self>) {
        if self.may_close() {
            window.remove_window();
        }
    }

    /// Closing mid-save could lose the save, and closing on a failed one would lose
    /// the text. So the window goes once the work is done, and only if it went well.
    fn may_close(&mut self) -> bool {
        self.dismiss_when_done = self.working.is_some();
        !self.dismiss_when_done
    }

    /// Runs a library command off the main thread, unless one is already running.
    fn work(
        &mut self,
        command: impl FnOnce(&dyn Library) -> Result<Prompt, Error> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<Prompt, Error>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.working.is_some() {
            return;
        }
        self.failure = None;
        self.confirming_delete = false;
        let library = self.library.clone();
        let command = cx.background_spawn(async move { command(library.as_ref()) });
        self.working = Some(cx.spawn_in(window, async move |this, cx| {
            let result = command.await;
            // Fails only when the window is gone.
            let _ = this.update_in(cx, |this, window, cx| {
                this.working = None;
                let dismiss = mem::take(&mut this.dismiss_when_done) && result.is_ok();
                done(this, result, window, cx);
                // Copying may only just have started, after saving.
                if dismiss {
                    this.dismiss(&Dismiss, window, cx);
                }
            });
        }));
        cx.notify();
    }

    fn fail(&mut self, what: &str, error: &Error, cx: &mut Context<Self>) {
        self.failure = Some(format!("{what}: {error}"));
        cx.notify();
    }
}

/// Without this, screen readers wouldn't know the field is there.
fn accessibility(role: Role, label: &'static str) -> InputAccessibility {
    InputAccessibility::new(Some(role)).with_label(Some(label.into()))
}
