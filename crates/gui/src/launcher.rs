//! The Cuecard window: find a prompt on the left, read or change it on the right.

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
    App, AppContext, Context, Entity, Focusable, KeyBinding, ScrollStrategy, SharedString,
    Subscription, Task, UniformListScrollHandle, Window, actions,
};
use gpui_base::input::{InputEvent, InputState, TextareaState};

use crate::{
    cli::{Error, Library, Prompt},
    theme,
};

actions!(
    launcher,
    [
        Dismiss,
        Copy,
        Save,
        NewPrompt,
        Delete,
        SelectPrevious,
        SelectNext,
        EditSearch,
        EditTitle,
        EditText,
    ]
);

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
    // The text fields have their own idea of some of these keys, so they need to
    // be told as well.
    for context in ["Launcher", "Launcher > Input"] {
        cx.bind_keys([
            KeyBinding::new("escape", Dismiss, Some(context)),
            KeyBinding::new(primary!("w"), Dismiss, Some(context)),
            KeyBinding::new(primary!("enter"), Copy, Some(context)),
            KeyBinding::new(primary!("s"), Save, Some(context)),
            KeyBinding::new(primary!("n"), NewPrompt, Some(context)),
            KeyBinding::new(primary!("shift-backspace"), Delete, Some(context)),
            KeyBinding::new(primary!("f"), EditSearch, Some(context)),
        ]);
    }
    cx.bind_keys([
        KeyBinding::new("enter", Copy, Some("Search > Input")),
        KeyBinding::new("up", SelectPrevious, Some("Search > Input")),
        KeyBinding::new("down", SelectNext, Some("Search > Input")),
        KeyBinding::new("tab", EditTitle, Some("Search > Input")),
        KeyBinding::new("enter", EditText, Some("Title > Input")),
        KeyBinding::new("down", EditText, Some("Title > Input")),
        KeyBinding::new("tab", EditText, Some("Title > Input")),
        KeyBinding::new("shift-tab", EditSearch, Some("Title > Input")),
    ]);
}

/// What a row in the list stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Card {
    /// A prompt being written, not in the library yet.
    New,
    Saved(i64),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Draft {
    title: String,
    text: String,
}

impl Draft {
    fn of(prompt: &Prompt) -> Self {
        Self {
            title: prompt.title.clone().unwrap_or_default(),
            text: prompt.body.clone(),
        }
    }

    /// Whether saving this would leave `prompt` as it is.
    fn matches(&self, prompt: &Prompt) -> bool {
        self.title.trim() == prompt.title.as_deref().unwrap_or_default() && self.text == prompt.body
    }

    fn is_blank(&self) -> bool {
        self.title.trim().is_empty() && self.text.trim().is_empty()
    }
}

/// What someone outside the window wants from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Show,
    /// Dismiss the window if it is in use, or else show it.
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
    pub notice: Option<String>,
    query: String,
    place: Option<Place>,
    drafts: HashMap<Card, Draft>,
}

/// Where you were in the previous window.
struct Place {
    card: Card,
    /// The selection in the text, if that is where you were typing.
    caret: Option<Range<usize>>,
}

/// Whether the window has the keyboard, leaving out the last moment. On X11 a
/// desktop's shortcut takes the keyboard from the window in use, or seems to give
/// it to the one under the mouse, right before it runs its command.
#[derive(Default)]
struct Focus {
    active: bool,
    before: bool,
    changed: Option<Instant>,
}

impl Focus {
    const SETTLING: Duration = Duration::from_millis(300);

    fn is_active(&self, now: Instant) -> bool {
        match self.changed {
            Some(changed) if now - changed < Self::SETTLING => self.before,
            _ => self.active,
        }
    }

    fn set(&mut self, active: bool, now: Instant) {
        self.before = self.is_active(now);
        self.active = active;
        self.changed = Some(now);
    }
}

pub struct Launcher {
    library: Arc<dyn Library>,
    search: Entity<InputState>,
    title: Entity<InputState>,
    text: Entity<TextareaState>,
    /// What the latest search found, best first.
    prompts: Vec<Prompt>,
    /// The card on the right. Nothing is selected when a search finds nothing.
    selected: Option<Card>,
    /// Changes that aren't saved. They last until the window closes.
    drafts: HashMap<Card, Draft>,
    failure: Option<String>,
    confirming_delete: bool,
    /// The search in progress. Replacing it drops the older search's results.
    searching: Option<Task<()>>,
    /// Enter was pressed before the search it was meant for had finished.
    copy_when_found: bool,
    /// The save, copy or deletion in progress. There is only ever one.
    working: Option<Task<()>>,
    /// The window was dismissed before that was done.
    dismiss_when_done: bool,
    focus: Focus,
    font: SharedString,
    list: UniformListScrollHandle,
    _subscriptions: [Subscription; 5],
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
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("Write a prompt"));
        search.update(cx, |search, cx| {
            search.set_value(session.query, window, cx);
            search.focus(window, cx);
        });

        let subscriptions = [
            cx.subscribe_in(&search, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.find(None, window, cx);
                }
            }),
            cx.subscribe(&title, |this, _, event, cx| this.edited(event, cx)),
            cx.subscribe(&text, |this, _, event, cx| this.edited(event, cx)),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                let now = cx.background_executor().now();
                this.focus.set(window.is_window_active(), now);
            }),
        ];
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
            prompts: Vec::new(),
            selected: None,
            drafts: session.drafts,
            failure: None,
            confirming_delete: false,
            searching: None,
            copy_when_found: false,
            working: None,
            dismiss_when_done: false,
            focus: Focus {
                active: window.is_window_active(),
                ..Default::default()
            },
            font: theme::font(cx),
            list: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.find(session.place, window, cx);
        this.failure = session.notice;
        this
    }

    pub fn answer(
        &mut self,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let in_use = self.focus.is_active(cx.background_executor().now());
        if request == Request::Toggle && in_use {
            if self.may_close() {
                window.remove_window();
            }
            return Answer::Done;
        }
        // Wayland lets a new window take the keyboard, but not an old one.
        if cx.compositor_name() == "Wayland" && !in_use && self.working.is_none() {
            let text = self.text.read(cx);
            let caret = text
                .focus_handle(cx)
                .is_focused(window)
                .then(|| text.selected_range());
            return Answer::Replace(Session {
                notice: None,
                query: self.search.read(cx).value().to_string(),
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
        let search = cx.background_spawn(async move { library.list(&query) });
        self.copy_when_found = false;
        self.failure = None;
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
                let place = place.filter(|place| self.cards().contains(&place.card));
                if let Some(Place { card, caret }) = place {
                    self.select(Some(card), window, cx);
                    if let Some(caret) = caret {
                        self.text.update(cx, |text, cx| {
                            text.focus(window, cx);
                            text.set_selected_range(caret, cx);
                        });
                    }
                } else {
                    let best = self.prompts.first().map(|prompt| Card::Saved(prompt.id));
                    self.select(best, window, cx);
                }
                if copy {
                    self.copy(&Copy, window, cx);
                }
            }
            Err(error) => self.fail("Couldn't load your prompts", &error, cx),
        }
    }

    /// The rows of the list, top to bottom.
    fn cards(&self) -> Vec<Card> {
        let writing = self.selected == Some(Card::New) || self.drafts.contains_key(&Card::New);
        iter::once(Card::New)
            .filter(|_| writing)
            .chain(self.prompts.iter().map(|prompt| Card::Saved(prompt.id)))
            .collect()
    }

    fn prompt(&self, card: Card) -> Option<&Prompt> {
        match card {
            Card::New => None,
            Card::Saved(id) => self.prompts.iter().find(|prompt| prompt.id == id),
        }
    }

    /// The card's text as you last left it.
    fn draft(&self, card: Card) -> Draft {
        self.drafts
            .get(&card)
            .cloned()
            .or_else(|| self.prompt(card).map(Draft::of))
            .unwrap_or_default()
    }

    fn select(&mut self, card: Option<Card>, window: &mut Window, cx: &mut Context<Self>) {
        self.confirming_delete = false;
        self.selected = card;
        // Setting a field's value this way isn't an edit: it sends no change and
        // starts a new undo history.
        let Draft { title, text } = card.map(|card| self.draft(card)).unwrap_or_default();
        self.title
            .update(cx, |field, cx| field.set_value(title, window, cx));
        self.text
            .update(cx, |field, cx| field.set_value(text, window, cx));
        if let Some(row) = self.selected_row() {
            self.list.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        cx.notify();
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
            self.select(Some(*card), window, cx);
        }
    }

    fn edited(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        let (InputEvent::Change, Some(card)) = (event, self.selected) else {
            return;
        };
        let draft = Draft {
            title: self.title.read(cx).value().to_string(),
            text: self.text.read(cx).value().to_string(),
        };
        let unchanged = match self.prompt(card) {
            Some(prompt) => draft.matches(prompt),
            None => draft.is_blank(),
        };
        if unchanged {
            self.drafts.remove(&card);
        } else {
            self.drafts.insert(card, draft);
        }
        self.failure = None;
        self.confirming_delete = false;
        cx.notify();
    }

    fn new_prompt(&mut self, _: &NewPrompt, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Some(Card::New), window, cx);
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

    /// The selected card, if it has changes that can be saved.
    fn savable(&self) -> Option<(Card, &Draft)> {
        let card = self.selected?;
        let draft = self.drafts.get(&card)?;
        (!draft.text.trim().is_empty()).then_some((card, draft))
    }

    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        let Some((card, draft)) = self.savable() else {
            return;
        };
        let draft = draft.clone();
        self.work(
            move |library| match card {
                Card::New => library.add(&draft.title, &draft.text),
                Card::Saved(id) => library.edit(id, &draft.title, &draft.text),
            },
            move |this, saved, _, cx| match saved {
                Ok(prompt) => this.saved(card, prompt, cx),
                Err(error) => this.fail("Couldn't save", &error, cx),
            },
            window,
            cx,
        );
    }

    fn saved(&mut self, card: Card, prompt: Prompt, cx: &mut Context<Self>) {
        let saved = Card::Saved(prompt.id);
        // Anything typed while saving is still unsaved.
        if let Some(draft) = self.drafts.remove(&card)
            && !draft.matches(&prompt)
        {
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
        cx.notify();
    }

    /// The selected prompt and the text to copy, changed or not.
    fn copyable(&self) -> Option<(i64, String)> {
        let card @ Card::Saved(id) = self.selected? else {
            return None;
        };
        let text = self.draft(card).text;
        (!text.trim().is_empty()).then_some((id, text))
    }

    fn copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching.is_some() {
            self.copy_when_found = true;
            return;
        }
        let Some((id, text)) = self.copyable() else {
            return;
        };
        self.work(
            move |library| library.copy(id, &text),
            |this, copied, window, cx| match copied {
                Ok(_) => this.dismiss(&Dismiss, window, cx),
                Err(error) => this.fail("Couldn't copy", &error, cx),
            },
            window,
            cx,
        );
    }

    /// Asks first. Pressing the same keys again answers yes.
    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.selected else {
            return;
        };
        let Card::Saved(id) = card else {
            self.remove(card, window, cx);
            return;
        };
        if !self.confirming_delete {
            self.failure = None;
            self.confirming_delete = true;
            cx.notify();
            return;
        }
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
        if was_selected {
            self.selected = None;
            let cards = self.cards();
            let next = row.and_then(|row| cards.get(row).or(cards.last())).copied();
            self.select(next, window, cx);
        }
        cx.notify();
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirming_delete {
            self.confirming_delete = false;
            cx.notify();
        } else if self.may_close() {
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
                if dismiss {
                    window.remove_window();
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
