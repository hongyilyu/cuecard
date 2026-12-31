//! The Cuecard window: find a prompt on the left, read or change it on the right.

mod choices;
mod draft;
mod filter;
mod section;
#[cfg(test)]
mod tests;
mod view;

use std::{
    collections::HashMap,
    iter, mem,
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    Action, App, AppContext, Context, Entity, EntityInputHandler, Focusable, KeyBinding, Pixels,
    Role, ScrollHandle, ScrollStrategy, SharedString, Size, Subscription, Task,
    UniformListScrollHandle, Window, actions,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState, TextareaState};

use self::{
    choices::missing,
    draft::{Content, separates_tags, tag_content, tag_names},
    section::Section,
};
use crate::{
    cli::{Draft, Error, Library, Picks, Prompt},
    notice::{self, Notice},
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
        Edit,
        EditSearch,
        EditTitle,
        EditText,
        EditTags,
        PreviousValue,
        NextValue,
    ]
);

/// Goes to the prompt with this number in the list, counting from 1.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = launcher, no_json)]
struct GoToNumber(usize);

/// How many prompts at the top of the list have a number to go to them with.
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
        KeyBinding::new(primary!("e"), Edit, Some("Launcher")),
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
            .map(|(keys, number)| KeyBinding::new(keys, GoToNumber(number), Some("Launcher"))),
    );
    // Keys the text fields would otherwise use themselves.
    cx.bind_keys([
        KeyBinding::new("enter", Copy, Some("Search > Input")),
        KeyBinding::new("up", SelectPrevious, Some("Search > Input")),
        KeyBinding::new("down", SelectNext, Some("Search > Input")),
        KeyBinding::new("tab", EditTitle, Some("Search > Input")),
        KeyBinding::new("enter", EditText, Some("Title > Input")),
        KeyBinding::new("down", EditText, Some("Title > Input")),
        KeyBinding::new("tab", NextValue, Some("Title > Input")),
        KeyBinding::new("shift-tab", EditSearch, Some("Title > Input")),
        KeyBinding::new("enter", Save, Some("Tags > Input")),
        KeyBinding::new("tab", EditSearch, Some("Tags > Input")),
        KeyBinding::new("shift-tab", EditText, Some("Tags > Input")),
        KeyBinding::new("enter", Copy, Some("Picking > Input")),
        KeyBinding::new("tab", NextValue, Some("Choices > Input")),
        KeyBinding::new("shift-tab", PreviousValue, Some("Choices > Input")),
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
    Replace(Box<Session>),
}

/// What a window starts with.
#[derive(Default)]
pub struct Session {
    pub size: Option<Size<Pixels>>,
    query: String,
    filter: Option<String>,
    place: Option<Place>,
    drafts: HashMap<Card, Draft>,
    picks: HashMap<Card, Picks>,
}

/// Where you were in the previous window.
struct Place {
    card: Card,
    /// The field you were in and what was selected there. `None` is the search.
    caret: Option<(Field, Range<usize>)>,
    editing: bool,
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
    section: Section,
    /// What the latest search found, best first.
    prompts: Vec<Prompt>,
    /// The tag that listed prompts must have.
    filter: Option<String>,
    /// The list has a line of tags above it. That stays while a search finds only
    /// untagged prompts, or the list would jump as you type.
    has_tags: bool,
    /// The card on the right. Nothing is selected when a search finds nothing.
    selected: Option<Card>,
    /// You asked to change that card. Until then its fields only show what is in them, so
    /// that a stray key does nothing. Always on while the card has a draft.
    editing: bool,
    /// Changes that aren't saved. They last until the window closes.
    drafts: HashMap<Card, Draft>,
    /// The words you picked for copying. They last as long, but aren't changes.
    picks: HashMap<Card, Picks>,
    failure: Option<String>,
    /// That was loading the prompts, so it is over once they load.
    load_failed: bool,
    confirming_delete: bool,
    /// The search in progress. Replacing it drops the older search's results.
    searching: Option<Task<()>>,
    /// What it finds shouldn't move the selection.
    stay: bool,
    /// You asked to copy before the search it was meant for had finished.
    copy_when_found: bool,
    /// The save, copy or deletion in progress. There is only ever one.
    working: Option<Task<()>>,
    /// What that is saving.
    saving: Option<(Card, Draft)>,
    /// The window was dismissed before that was done.
    dismiss_when_done: bool,
    /// Since when the window isn't in front. The library can change unseen then.
    behind: Option<Instant>,
    font: SharedString,
    list: UniformListScrollHandle,
    filter_row: ScrollHandle,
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
                match event {
                    InputEvent::Focus => {
                        this.section.caret_placed = true;
                        cx.notify();
                    }
                    // You may have written a name between braces that were there.
                    InputEvent::Blur => this.show_picks(cx),
                    _ => this.edited(Field::Text, event, cx),
                }
            }),
            cx.subscribe_in(&tags, window, |this, tags, event, window, cx| {
                this.edited(Field::Tags, event, cx);
                // The field also loses the keyboard to another app, but keeps the focus.
                if matches!(event, InputEvent::Blur) && !tags.focus_handle(cx).is_focused(window) {
                    this.finish_tags(window, cx);
                }
            }),
            cx.observe_window_appearance(window, |_, window, cx| {
                theme::apply(window.appearance(), cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.behind = Some(Instant::now());
                } else if this.behind.take().is_some() {
                    let place = this.selected.map(|card| Place {
                        card,
                        caret: None,
                        editing: this.editing,
                    });
                    this.find(place, window, cx);
                    this.stay = true;
                }
            }),
        ];
        theme::apply(window.appearance(), cx);
        // For the red button on macOS, and for desktops that draw their own title bar.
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
            section: Section::default(),
            prompts: Vec::new(),
            has_tags: session.filter.is_some(),
            filter: session.filter,
            selected: None,
            editing: false,
            drafts: session.drafts,
            picks: session.picks,
            failure: None,
            load_failed: false,
            confirming_delete: false,
            searching: None,
            stay: false,
            copy_when_found: false,
            working: None,
            saving: None,
            dismiss_when_done: false,
            behind: None,
            font: theme::font(cx),
            list: UniformListScrollHandle::new(),
            filter_row: ScrollHandle::new(),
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
            return Answer::Replace(Box::new(Session {
                size: Some(window.window_bounds().get_bounds().size),
                query: self.search.read(cx).value().to_string(),
                filter: self.filter.take(),
                place: self.selected.map(|card| Place {
                    card,
                    caret,
                    editing: self.editing,
                }),
                drafts: mem::take(&mut self.drafts),
                picks: mem::take(&mut self.picks),
            }));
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
        self.copy_when_found = false;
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
        let copy = mem::take(&mut self.copy_when_found);
        match found {
            Ok(prompts) => {
                self.prompts = prompts;
                self.update_filters(cx);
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
                if copy {
                    self.copy(&Copy, window, cx);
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
                choices: Some(self.section.choices.clone()),
            };
            self.drafts.insert(Card::New, draft);
            self.move_picks(card, Card::New);
            self.selected = Some(Card::New);
        }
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

    /// What the card holds, as you last left it.
    fn content(&self, card: Card) -> Content {
        let saved = self.prompt(card).map(Content::from).unwrap_or_default();
        let draft = self.drafts.get(&card).cloned().unwrap_or_default();
        let mut tags = draft.tags.unwrap_or(saved.tags);
        // Another tag shouldn't join the last one.
        if !tags.is_empty() && !tags.ends_with(separates_tags) {
            tags.push(' ');
        }
        Content {
            title: draft.title.unwrap_or(saved.title),
            text: draft.text.unwrap_or(saved.text),
            tags,
            choices: draft.choices.unwrap_or(saved.choices),
        }
    }

    fn select(&mut self, card: Option<Card>, window: &mut Window, cx: &mut Context<Self>) {
        self.confirming_delete = false;
        self.selected = card;
        self.allow_typing(self.unsaved().is_some(), cx);
        // Setting a field's value this way isn't an edit: it sends no change and
        // starts a new undo history.
        let content = card.map(|card| self.content(card)).unwrap_or_default();
        self.title
            .update(cx, |field, cx| field.set_value(content.title, window, cx));
        self.text
            .update(cx, |field, cx| field.set_value(content.text, window, cx));
        self.show_choices(content.choices, window, cx);
        self.tags.update(cx, |field, cx| {
            field.set_value(tag_content(&content.tags, None), window, cx);
        });
        self.scroll_to_selected();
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
        let Content {
            title,
            text,
            tags,
            choices,
        } = self.content(card);
        // A space at the end is dropped on saving, but you may be about to go on.
        if self.title.read(cx).value().trim() != title.trim() {
            self.title
                .update(cx, |field, cx| field.set_value(title, window, cx));
        }
        if self.text.read(cx).value() != text {
            self.text
                .update(cx, |field, cx| field.set_value(text, window, cx));
            self.show_picks(cx);
        }
        if self.section.choices != choices {
            self.show_choices(choices, window, cx);
        }
        if tag_names(&self.tags.read(cx).value()) != tag_names(&tags) {
            self.tags.update(cx, |field, cx| {
                field.set_value(tag_content(&tags, None), window, cx)
            });
        }
        cx.notify();
    }

    fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Some(place.card), window, cx);
        self.set_editing(self.editing || place.editing, window, cx);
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
                // The caret can't go into a tag that is one piece.
                let _ = tags.set_tokens(tag_content(&tags.value(), Some(range.clone())), cx);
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

    /// Selects a card and lets the arrow keys and Enter go on from there.
    fn go_to_card(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
        if self.selected != Some(card) {
            self.pick(card, window, cx);
        }
    }

    fn go_to_number(
        &mut self,
        GoToNumber(number): &GoToNumber,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prompt = self.listed().nth(number - 1);
        if let Some(card) = prompt.map(|prompt| Card::Saved(prompt.id)) {
            self.go_to_card(card, window, cx);
        }
    }

    /// The number that goes to this card.
    fn number(&self, card: Card) -> Option<usize> {
        let mut numbered = self.listed().take(NUMBERED);
        let row = numbered.position(|prompt| Card::Saved(prompt.id) == card)?;
        Some(row + 1)
    }

    fn scroll_to_selected(&self) {
        if let Some(row) = self.selected_row() {
            self.list.scroll_to_item(row, ScrollStrategy::Nearest);
        }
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
        let InputEvent::Change = event else {
            return;
        };
        match field {
            Field::Title => {
                let title = self.title.read(cx).value().to_string();
                self.change(|draft| draft.title = Some(title), cx);
            }
            Field::Text => {
                self.show_picks(cx);
                let text = self.text.read(cx).value().to_string();
                self.change(|draft| draft.text = Some(text), cx);
            }
            Field::Tags => {
                let tags = self.tags.update(cx, |field, cx| {
                    let (tags, selection) = (field.value(), field.selected_range());
                    // Fails only while an input method is composing a word.
                    let _ = field.set_tokens(tag_content(&tags, Some(selection)), cx);
                    tags.to_string()
                });
                self.change(|draft| draft.tags = Some(tags), cx);
            }
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        let Some(card) = self.selected else {
            return;
        };
        let mut draft = self.drafts.remove(&card).unwrap_or_default();
        change(&mut draft);
        let saving = self.saving.clone().filter(|(saving, _)| *saving == card);
        let saving = saving.map(|(_, sent)| sent).unwrap_or_default();
        if let Some(draft) = draft.unsaved(self.prompt(card), &saving) {
            self.drafts.insert(card, draft);
        }
        self.failure = None;
        self.confirming_delete = false;
        cx.notify();
    }

    /// Starts or ends changing the prompt, in the fields and in the section with its choices.
    fn set_editing(&mut self, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing != editing {
            self.allow_typing(editing, cx);
            self.show_choices_again(window, cx);
        }
    }

    /// Call `show_choices` after this.
    fn allow_typing(&mut self, editing: bool, cx: &mut Context<Self>) {
        self.editing = editing;
        for field in [&self.title, &self.tags] {
            field.update(cx, |field, cx| field.set_readonly(!editing, cx));
        }
        self.text
            .update(cx, |text, cx| text.set_readonly(!editing, cx));
        cx.notify();
    }

    /// Lets you type where the caret is on the right, or else in the text.
    fn edit(&mut self, _: &Edit, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_none() {
            return;
        }
        self.confirming_delete = false;
        self.set_editing(true, window, cx);
        if !self.in_page(window, cx) {
            self.edit_text(&EditText, window, cx);
        }
    }

    /// The title, the text or the tags have the keyboard.
    fn in_page(&self, window: &Window, cx: &App) -> bool {
        let fields = [
            self.title.focus_handle(cx),
            self.text.focus_handle(cx),
            self.tags.focus_handle(cx),
        ];
        fields.iter().any(|field| field.is_focused(window))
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
            self.set_editing(true, window, cx);
            self.tags.update(cx, |tags, cx| tags.focus(window, cx));
        }
    }

    /// The selected card, if it isn't in the library as you see it.
    fn unsaved(&self) -> Option<Card> {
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

    /// Writes the tags the way they are saved, each as one piece, ready for another.
    fn finish_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tags.update(cx, |field, cx| {
            let names = tag_names(&field.value());
            let tags: String = names.iter().map(|tag| format!("{tag} ")).collect();
            let composing = field.marked_text_range(window, cx).is_some();
            if !composing && field.content() != tag_content(&tags, None) {
                field.replace_all(tags, window, cx);
            }
        });
    }

    fn save_then(
        &mut self,
        then: impl FnOnce(&mut Self, Prompt, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Not when it is done, as you may be typing the next tag by then.
        self.finish_tags(window, cx);
        let card = self.unsaved().filter(|card| self.has_text(*card));
        let Some(card) = card.filter(|_| self.working.is_none()) else {
            return;
        };
        let sent = self.drafts[&card].clone();
        let draft = sent.clone();
        self.saving = Some((card, sent.clone()));
        self.work(
            move |library| match card {
                Card::New => library.add(&draft),
                Card::Saved(id) => library.edit(id, &draft),
            },
            move |this, saved, window, cx| match saved {
                Ok(prompt) => {
                    this.saved(card, sent, prompt.clone(), window, cx);
                    then(this, prompt, window, cx);
                }
                Err(error) => {
                    this.settle(card, card);
                    this.fail("Couldn't save", &error, cx);
                }
            },
            window,
            cx,
        );
    }

    fn saved(
        &mut self,
        card: Card,
        sent: Draft,
        prompt: Prompt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved = Card::Saved(prompt.id);
        let changed_elsewhere = self.prompt(card).is_some_and(|old| {
            sent.title.is_none() && old.title != prompt.title
                || sent.text.is_none() && old.body != prompt.body
                || sent.tags.is_none() && old.tags != prompt.tags
                || sent.choices.is_none() && old.choices != prompt.choices
        });
        if self.selected == Some(card) {
            self.selected = Some(saved);
        }
        self.move_picks(card, saved);
        match self.prompts.iter_mut().find(|other| other.id == prompt.id) {
            Some(old) => *old = prompt,
            None => {
                // Where the library lists a prompt that was never copied. The search
                // may have moved on, but what you just saved shouldn't vanish.
                let row = self.prompts.partition_point(|other| other.copy_count > 0);
                self.prompts.insert(row, prompt);
            }
        }
        self.settle(card, saved);
        self.update_filters(cx);
        self.scroll_to_selected();
        if changed_elsewhere {
            self.refresh(window, cx);
        }
        cx.notify();
    }

    /// Ends saving `card`, which is now `saved`. What you typed or undid meanwhile is
    /// still unsaved.
    fn settle(&mut self, card: Card, saved: Card) {
        self.saving = None;
        if saved != Card::New && self.prompt(saved).is_none() {
            // The search no longer finds it, so there is nothing to compare with.
            return;
        }
        let draft = self.drafts.remove(&card).unwrap_or_default();
        if let Some(draft) = draft.unsaved(self.prompt(saved), &Draft::default()) {
            self.drafts.insert(saved, draft);
        }
    }

    /// Changes are saved first, so what you copy is always in the library too.
    fn copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching.is_some() {
            self.copy_when_found = true;
            return;
        }
        if self.unsaved().is_some() {
            self.save_then(Self::copy_saved, window, cx);
        } else if let Some(prompt) = self.selected.and_then(|card| self.prompt(card)) {
            self.copy_saved(prompt.clone(), window, cx);
        }
    }

    fn copy_saved(&mut self, prompt: Prompt, window: &mut Window, cx: &mut Context<Self>) {
        let card = Card::Saved(prompt.id);
        let picks = self.picks.get(&card).cloned().unwrap_or_default();
        if let Some(choice) = missing(&prompt.body, &prompt.choices, &picks) {
            self.ask_for(&choice.name, window, cx);
            return;
        }
        self.work(
            move |library| library.copy(&prompt, &picks),
            |this, copied, window, cx| match copied {
                Ok(prompt) => {
                    let notice = Notice {
                        what: "Copied".into(),
                        // The command takes a title of several lines.
                        name: prompt.label.replace('\n', " ").into(),
                    };
                    let shown = notice::show(notice, window, cx);
                    // Still at work, so that nothing else starts and the window stays until
                    // the notice is there.
                    this.working = Some(cx.spawn_in(window, async move |_, cx| {
                        shown.await;
                        // Fails only when the window is gone.
                        let _ = cx.update(|window, _| window.remove_window());
                    }));
                }
                Err(error) => this.fail("Couldn't copy", &error, cx),
            },
            window,
            cx,
        );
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
        self.picks.remove(&card);
        self.prompts.retain(|prompt| Card::Saved(prompt.id) != card);
        self.update_filters(cx);
        if was_selected {
            self.selected = None;
            let cards = self.cards();
            let next = row.and_then(|row| cards.get(row).or(cards.last())).copied();
            self.select(next, window, cx);
        }
        cx.notify();
    }

    /// One step back: out of the question, then out of editing and what you changed, then
    /// out of the window.
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirming_delete {
            self.confirming_delete = false;
            cx.notify();
            return;
        }
        // Changes that are just being saved can't be taken back.
        let editing = self.editing && self.working.is_none();
        let Some(card) = self.selected.filter(|_| editing) else {
            self.dismiss(&Dismiss, window, cx);
            return;
        };
        self.failure = None;
        self.copy_when_found = false;
        if card == Card::New {
            self.remove(card, window, cx);
        } else {
            let draft = self.drafts.remove(&card);
            // What you picked may have come with the changes.
            if draft.is_some_and(|draft| draft.choices.is_some()) {
                self.picks.remove(&card);
            }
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
fn accessibility(role: Role, label: impl Into<SharedString>) -> InputAccessibility {
    InputAccessibility::new(Some(role)).with_label(Some(label.into()))
}
