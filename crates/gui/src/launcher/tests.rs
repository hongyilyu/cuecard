mod tags;

use std::sync::Mutex;

use gpui::{
    EntityInputHandler, Keystroke, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
};

use super::*;

/// Keeps prompts in memory, in the order they were given. Search is a plain
/// "contains", since the ranking belongs to the `cuecard` command.
#[derive(Default)]
struct FakeLibrary {
    prompts: Mutex<Vec<Prompt>>,
    copied: Mutex<Vec<(i64, String)>>,
    broken: Mutex<bool>,
}

impl FakeLibrary {
    fn with(prompts: &[(Option<&str>, &str)]) -> Arc<Self> {
        let library = Self::default();
        for (title, body) in prompts {
            library.add(title.unwrap_or_default(), "", body).unwrap();
        }
        Arc::new(library)
    }

    /// `PROMPTS`, with these tags on them.
    fn tagged(tags: [&str; 3]) -> Arc<Self> {
        let library = Self::with(PROMPTS);
        for (id, tags) in iter::zip(1.., tags) {
            library.edit(id, None, Some(tags), None).unwrap();
        }
        library
    }

    fn check(&self) -> Result<(), Error> {
        match *self.broken.lock().unwrap() {
            true => Err(Error::Failed("the disk is full".into())),
            false => Ok(()),
        }
    }

    fn change<T>(&self, id: i64, change: impl FnOnce(&mut Prompt) -> T) -> Result<Prompt, Error> {
        self.check()?;
        let mut prompts = self.prompts.lock().unwrap();
        let prompt = prompts.iter_mut().find(|prompt| prompt.id == id).unwrap();
        change(prompt);
        Ok(prompt.clone())
    }

    fn bodies(&self) -> Vec<String> {
        let prompts = self.prompts.lock().unwrap();
        prompts.iter().map(|prompt| prompt.body.clone()).collect()
    }

    fn copied(&self) -> Vec<(i64, String)> {
        self.copied.lock().unwrap().clone()
    }
}

fn prompt(id: i64, title: &str, tags: &str, body: &str) -> Prompt {
    let title = Some(title.trim().to_owned()).filter(|title| !title.is_empty());
    Prompt {
        id,
        label: title
            .clone()
            .unwrap_or_else(|| body.lines().next().unwrap().into()),
        title,
        body: body.into(),
        tags: tag_names(tags),
        copy_count: 0,
    }
}

impl Library for FakeLibrary {
    fn list(&self, query: &str) -> Result<Vec<Prompt>, Error> {
        self.check()?;
        let mut prompts = self.prompts.lock().unwrap().clone();
        prompts.retain(|prompt| prompt.label.contains(query) || prompt.body.contains(query));
        Ok(prompts)
    }

    fn add(&self, title: &str, tags: &str, body: &str) -> Result<Prompt, Error> {
        self.check()?;
        let mut prompts = self.prompts.lock().unwrap();
        let added = prompt(prompts.len() as i64 + 1, title, tags, body);
        prompts.push(added.clone());
        Ok(added)
    }

    fn edit(
        &self,
        id: i64,
        title: Option<&str>,
        tags: Option<&str>,
        body: Option<&str>,
    ) -> Result<Prompt, Error> {
        self.change(id, |saved| {
            let old = Content::from(&*saved);
            *saved = prompt(
                id,
                title.unwrap_or(&old.title),
                tags.unwrap_or(&old.tags),
                body.unwrap_or(&old.text),
            );
        })
    }

    fn delete(&self, id: i64) -> Result<Prompt, Error> {
        let deleted = self.change(id, |_| ())?;
        self.prompts
            .lock()
            .unwrap()
            .retain(|prompt| prompt.id != id);
        Ok(deleted)
    }

    fn copy(&self, id: i64, text: &str) -> Result<Prompt, Error> {
        let copied = self.change(id, |prompt| prompt.copy_count += 1)?;
        self.copied.lock().unwrap().push((id, text.into()));
        Ok(copied)
    }
}

const PROMPTS: &[(Option<&str>, &str)] = &[
    (Some("Review"), "Find bugs."),
    (Some("Commit"), "Write a commit message."),
    (None, "Explain this error."),
];

fn open(
    library: Arc<FakeLibrary>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    open_with(Session::default(), library, cx)
}

fn open_with(
    session: Session,
    library: Arc<FakeLibrary>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_base::init(cx);
        bind_keys(cx);
    });
    let (launcher, cx) =
        cx.add_window_view(|window, cx| Launcher::new(library, session, window, cx));
    cx.run_until_parked();
    (launcher, cx)
}

/// What the right side shows, as title and text.
fn page(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> (String, String) {
    launcher.read_with(cx, |launcher, cx| {
        (
            launcher.title.read(cx).value().to_string(),
            launcher.text.read(cx).value().to_string(),
        )
    })
}

/// What the tags field on the right side shows.
fn tags(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| {
        launcher.tags.read(cx).value().to_string()
    })
}

fn labels(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Vec<String> {
    launcher.read_with(cx, |launcher, _| {
        let prompts = launcher.prompts.iter();
        prompts.map(|prompt| prompt.label.clone()).collect()
    })
}

/// The number of each row, top to bottom.
fn numbers(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Vec<Option<usize>> {
    launcher.read_with(cx, |launcher, _| {
        let cards = launcher.cards().into_iter();
        cards.map(|card| launcher.number(card)).collect()
    })
}

fn failure(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| launcher.failure.clone())
}

fn has_drafts(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, _| !launcher.drafts.is_empty())
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    !cx.cx.windows().is_empty()
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    let keys = keys.replace(
        "primary",
        if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        },
    );
    cx.simulate_keystrokes(&keys);
    cx.run_until_parked();
}

/// The library command this starts, if any, doesn't get to finish.
fn press_without_waiting(key: &'static str, cx: &mut VisualTestContext) {
    let key = Keystroke::parse(key).unwrap();
    cx.update(|window, cx| window.dispatch_keystroke(key, cx));
}

mod copy {
    use super::*;

    #[gpui::test]
    fn enter_copies_the_first_prompt_and_closes_the_window(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("enter", cx);

        assert_eq!(library.copied(), [(1, "Find bugs.".into())]);
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn takes_the_result_of_a_search_that_is_still_running(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        for key in ["c", "o", "m", "enter"] {
            press_without_waiting(key, cx);
        }
        cx.run_until_parked();

        assert_eq!(library.copied(), [(2, "Write a commit message.".into())]);
    }

    #[gpui::test]
    fn saves_your_changes_first(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab", cx);
        cx.simulate_input("Quickly: ");
        press("primary-enter", cx);

        assert_eq!(library.copied(), [(1, "Quickly: Find bugs.".into())]);
        assert_eq!(library.bodies()[0], "Quickly: Find bugs.");
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn saves_a_new_prompt_first(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("primary-n", cx);
        cx.simulate_input("Say hello.");
        press("primary-enter", cx);

        assert_eq!(library.bodies()[3], "Say hello.");
        assert_eq!(library.copied(), [(4, "Say hello.".into())]);
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn does_not_happen_when_saving_fails(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("tab tab x", cx);
        *library.broken.lock().unwrap() = true;
        press("primary-enter", cx);

        assert!(is_open(cx));
        assert!(has_drafts(&launcher, cx));
        assert_eq!(library.copied(), []);
    }

    #[gpui::test]
    fn keeps_line_endings_and_blank_space(cx: &mut TestAppContext) {
        let body = "  first\r\n\n\tsecond — 日本語 \n";
        let library = FakeLibrary::with(&[(None, body)]);
        let (_, cx) = open(library.clone(), cx);

        press("enter", cx);

        assert_eq!(library.copied(), [(1, body.into())]);
    }

    #[gpui::test]
    fn leaves_the_window_open_when_it_fails(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        *library.broken.lock().unwrap() = true;
        press("enter", cx);

        assert!(is_open(cx));
        assert_eq!(
            failure(&launcher, cx).as_deref(),
            Some("Couldn't copy: the disk is full")
        );
    }

    #[gpui::test]
    fn does_nothing_when_no_prompt_matches(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        cx.simulate_input("nothing like this");
        press("enter", cx);

        assert_eq!(library.copied(), []);
        assert_eq!(page(&launcher, cx), Default::default());
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn takes_a_prompt_by_its_number_from_anywhere(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab primary-2", cx);

        assert_eq!(library.copied(), [(2, "Write a commit message.".into())]);
        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn numbers_the_first_nine_prompts(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(&[(None, "Say hello."); 10]);
        let (launcher, cx) = open(library.clone(), cx);
        let nine = (1..=9).map(Some);
        assert_eq!(
            numbers(&launcher, cx),
            nine.chain([None]).collect::<Vec<_>>()
        );

        for number in 1..=9 {
            let (_, cx) = open(library.clone(), cx);
            press(&format!("primary-{number}"), cx);
            assert_eq!(library.copied().last().unwrap().0, number);
        }
    }

    #[gpui::test]
    fn numbers_only_what_can_be_copied(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("tab tab primary-a backspace primary-n", cx);
        assert_eq!(numbers(&launcher, cx), [None, None, Some(2), Some(3)]);

        press("primary-1 x", cx);
        assert_eq!(page(&launcher, cx), ("".into(), "x".into()));
        assert_eq!(library.copied(), []);
    }

    #[gpui::test]
    fn takes_a_number_from_a_search_that_is_still_running(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press_without_waiting("r", cx);
        press("primary-2", cx);

        assert_eq!(library.copied(), [(3, "Explain this error.".into())]);
    }
}

mod search {
    use super::*;

    #[gpui::test]
    fn shows_the_best_match(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        cx.simulate_input("rror");
        cx.run_until_parked();

        assert_eq!(labels(&launcher, cx), ["Explain this error."]);
        assert_eq!(page(&launcher, cx).1, "Explain this error.");
    }

    #[gpui::test]
    fn leaves_a_new_prompt_you_started_meanwhile(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press_without_waiting("c", cx);
        cx.update(|window, cx| window.dispatch_action(Box::new(NewPrompt), cx));
        cx.run_until_parked();
        cx.simulate_input("Say hello.");

        assert_eq!(page(&launcher, cx), ("".into(), "Say hello.".into()));
    }

    #[gpui::test]
    fn has_the_keyboard_after_a_click_on_a_prompt(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);
        press("tab tab", cx);

        let second_row = gpui::point(gpui::px(100.), gpui::px(46. + 75.));
        cx.simulate_click(second_row, Default::default());
        assert_eq!(page(&launcher, cx).0, "Commit");
        press("down enter", cx);

        assert_eq!(library.copied(), [(3, "Explain this error.".into())]);
    }

    #[gpui::test]
    fn arrows_move_through_the_list_and_stop_at_its_ends(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press("down", cx);
        assert_eq!(page(&launcher, cx).0, "Commit");
        press("down down down", cx);
        assert_eq!(page(&launcher, cx).1, "Explain this error.");
        press("up up up up", cx);
        assert_eq!(page(&launcher, cx).0, "Review");
    }
}

mod drafts {
    use super::*;

    #[gpui::test]
    fn survive_a_look_at_another_prompt(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press("tab tab", cx);
        cx.simulate_input("Quickly: ");
        press("primary-f down", cx);
        assert_eq!(page(&launcher, cx).1, "Write a commit message.");
        press("up", cx);

        assert_eq!(page(&launcher, cx).1, "Quickly: Find bugs.");
    }

    #[gpui::test]
    fn end_when_the_text_is_as_saved_again(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press("tab tab x", cx);
        assert!(has_drafts(&launcher, cx));
        press("backspace", cx);

        assert!(!has_drafts(&launcher, cx));
    }

    #[gpui::test]
    fn are_discarded_with_the_window(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab x primary-w", cx);

        assert!(!is_open(cx));
        assert_eq!(library.bodies()[0], "Find bugs.");
    }
}

mod replacement_window {
    use super::*;

    #[gpui::test]
    fn picks_up_where_the_old_one_was(cx: &mut TestAppContext) {
        let card = Card::Saved(2);
        let draft = Draft {
            text: Some("Write a short message.".into()),
            ..Default::default()
        };
        let session = Session {
            query: "message".into(),
            place: Some(Place {
                card,
                caret: Some((Field::Text, 8..8)),
            }),
            drafts: HashMap::from([(card, draft)]),
            ..Default::default()
        };
        let (launcher, cx) = open_with(session, FakeLibrary::with(PROMPTS), cx);

        cx.simulate_input("very ");

        assert_eq!(labels(&launcher, cx), ["Commit"]);
        assert_eq!(page(&launcher, cx).1, "Write a very short message.");
    }

    #[gpui::test]
    fn picks_up_a_new_prompt_with_nothing_in_it(cx: &mut TestAppContext) {
        let session = Session {
            place: Some(Place {
                card: Card::New,
                caret: Some((Field::Text, 0..0)),
            }),
            ..Default::default()
        };
        let (launcher, cx) = open_with(session, FakeLibrary::with(PROMPTS), cx);

        cx.simulate_input("Say hello.");

        assert_eq!(page(&launcher, cx).1, "Say hello.");
    }

    #[gpui::test]
    fn picks_up_in_the_title_and_the_tags_too(cx: &mut TestAppContext) {
        for (field, end, expected) in [
            (Field::Title, 6, ("Commits", "git ")),
            (Field::Tags, 3, ("Commit", "gits ")),
        ] {
            let session = Session {
                place: Some(Place {
                    card: Card::Saved(2),
                    caret: Some((field, end..end)),
                }),
                ..Default::default()
            };
            let library = FakeLibrary::tagged(["", "git", ""]);
            let (launcher, cx) = open_with(session, library, cx);

            cx.simulate_input("s");

            let shown = (page(&launcher, cx).0, tags(&launcher, cx));
            assert_eq!((&*shown.0, &*shown.1), expected);
        }
    }
}

mod coming_back {
    use super::*;

    /// Goes to another app, where something changes the library, and comes back.
    fn meanwhile(cx: &mut VisualTestContext, change: impl FnOnce()) {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.deactivate_window();
        change();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn keeps_a_prompt_the_search_no_longer_finds(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);
        cx.simulate_input("ommit");
        press("primary-n", cx);
        cx.simulate_input("Say hello.");
        press("primary-s", cx);

        meanwhile(cx, || {});
        cx.simulate_input(" Politely.");
        press("primary-s", cx);

        assert_eq!(library.bodies()[1], "Write a commit message.");
        assert_eq!(library.bodies()[3], "Say hello. Politely.");
    }

    #[gpui::test]
    fn keeps_changes_to_a_prompt_deleted_elsewhere(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        library.edit(1, None, Some("git"), None).unwrap();
        let (launcher, cx) = open(library.clone(), cx);
        press("tab tab x", cx);

        meanwhile(cx, || {
            library.delete(1).unwrap();
        });
        press("y", cx);

        assert_eq!(
            page(&launcher, cx),
            ("Review".into(), "xyFind bugs.".into())
        );
        assert_eq!(tags(&launcher, cx), "git ");
        launcher.read_with(cx, |launcher, _| {
            assert_eq!(launcher.selected, Some(Card::New));
        });
    }

    #[gpui::test]
    fn keeps_a_space_at_the_end_of_the_title(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);
        press("tab space", cx);

        meanwhile(cx, || {});
        cx.simulate_input("again");

        assert_eq!(page(&launcher, cx).0, "Review again");
    }

    #[gpui::test]
    fn keeps_the_end_of_a_tag_you_are_changing(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);
        press("primary-t backspace", cx);

        meanwhile(cx, || {});
        cx.simulate_input("hub");

        assert_eq!(tags(&launcher, cx), "github");
    }

    #[gpui::test]
    fn clears_a_failure_to_load_once_loading_works(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        *library.broken.lock().unwrap() = true;
        let (launcher, cx) = open(library.clone(), cx);
        assert!(failure(&launcher, cx).is_some());

        meanwhile(cx, || *library.broken.lock().unwrap() = false);

        assert_eq!(failure(&launcher, cx), None);
        assert_eq!(labels(&launcher, cx).len(), 3);
    }

    #[gpui::test]
    fn shows_changes_made_elsewhere(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);
        press("down", cx);

        meanwhile(cx, || {
            let (tags, text) = (Some("git"), Some("New text."));
            library.edit(2, None, tags, text).unwrap();
        });

        assert_eq!(page(&launcher, cx), ("Commit".into(), "New text.".into()));
        assert_eq!(tags(&launcher, cx), "git ");
    }

    #[gpui::test]
    fn saves_only_your_changes(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);
        press("tab !", cx);

        meanwhile(cx, || {
            library.edit(1, None, None, Some("New text.")).unwrap();
        });
        press("primary-s", cx);

        let saved = library.prompts.lock().unwrap()[0].clone();
        assert_eq!(saved.title.as_deref(), Some("Review!"));
        assert_eq!(saved.body, "New text.");
    }

    #[gpui::test]
    fn leaves_your_draft_alone(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);
        press("tab tab x", cx);

        meanwhile(cx, || {
            library.edit(1, None, None, Some("New text.")).unwrap();
        });
        press("y", cx);

        assert_eq!(page(&launcher, cx).1, "xyFind bugs.");
    }
}

mod save {
    use super::*;

    #[gpui::test]
    fn updates_the_prompt_and_its_row(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("tab", cx);
        cx.simulate_input(" again");
        press("primary-s", cx);

        assert_eq!(labels(&launcher, cx)[0], "Review again");
        assert!(!has_drafts(&launcher, cx));
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn adds_a_new_prompt_and_shows_it(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("primary-n", cx);
        cx.simulate_input("Say hello.");
        press("primary-s", cx);

        assert_eq!(library.bodies()[3], "Say hello.");
        assert_eq!(page(&launcher, cx).1, "Say hello.");
        press("primary-enter", cx);
        assert_eq!(library.copied(), [(4, "Say hello.".into())]);
    }

    #[gpui::test]
    fn ignores_blank_text(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab primary-a backspace primary-s primary-enter", cx);

        assert_eq!(library.bodies()[0], "Find bugs.");
        assert_eq!(library.copied(), []);
        assert!(is_open(cx));
    }

    #[gpui::test]
    fn keeps_what_is_typed_meanwhile(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("primary-n", cx);
        cx.simulate_input("Say hello");
        cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
        press_without_waiting("!", cx);
        cx.run_until_parked();

        assert_eq!(library.bodies()[3], "Say hello");
        assert_eq!(page(&launcher, cx).1, "Say hello!");
        assert!(has_drafts(&launcher, cx));
    }

    #[gpui::test]
    fn leaves_a_word_the_input_method_is_composing(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press("primary-n", cx);
        cx.simulate_input("Say ");
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.text.update(cx, |text, cx| {
                text.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            });
        });
        press("primary-s", cx);
        cx.simulate_input("你好");

        assert_eq!(page(&launcher, cx).1, "Say 你好");
    }

    #[gpui::test]
    fn keeps_what_is_undone_meanwhile(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("tab !", cx);
        cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
        press_without_waiting("backspace", cx);
        cx.run_until_parked();

        assert_eq!(page(&launcher, cx).0, "Review");
        assert!(has_drafts(&launcher, cx));
        press("primary-s", cx);
        assert_eq!(labels(&launcher, cx)[0], "Review");
    }

    #[gpui::test]
    fn shows_text_changed_elsewhere_and_leaves_it_alone(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("primary-t", cx);
        cx.simulate_input("git");
        library.edit(1, None, None, Some("New text.")).unwrap();
        press("enter", cx);

        assert_eq!(page(&launcher, cx).1, "New text.");
        assert!(!has_drafts(&launcher, cx));
    }

    #[gpui::test]
    fn keeps_the_draft_when_it_fails(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("tab tab x", cx);
        *library.broken.lock().unwrap() = true;
        press("primary-s", cx);

        assert!(has_drafts(&launcher, cx));
        assert_eq!(
            failure(&launcher, cx).as_deref(),
            Some("Couldn't save: the disk is full")
        );
        press("primary-f down", cx);
        assert_eq!(failure(&launcher, cx), None);
    }
}

mod cancel {
    use super::*;

    #[gpui::test]
    fn drops_your_changes_and_then_closes_the_window(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("down tab tab x escape", cx);
        assert!(is_open(cx));
        assert!(!has_drafts(&launcher, cx));
        assert_eq!(page(&launcher, cx).1, "Write a commit message.");
        press("escape", cx);

        assert!(!is_open(cx));
        assert_eq!(library.bodies()[1], "Write a commit message.");
    }

    #[gpui::test]
    fn leaves_the_changes_to_other_prompts(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press("tab tab x primary-f down tab tab y escape up", cx);

        assert_eq!(page(&launcher, cx).1, "xFind bugs.");
    }

    #[gpui::test]
    fn goes_back_to_the_search(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("down tab tab x escape enter", cx);

        assert_eq!(library.copied(), [(2, "Write a commit message.".into())]);
    }

    #[gpui::test]
    fn drops_a_new_prompt_even_a_blank_one(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("primary-n escape", cx);
        assert_eq!(page(&launcher, cx).0, "Review");
        press("primary-n x escape", cx);
        assert_eq!(page(&launcher, cx).0, "Review");

        assert!(is_open(cx));
        assert_eq!(library.bodies().len(), 3);
    }

    #[gpui::test]
    fn comes_too_late_for_a_save_in_progress(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab x", cx);
        cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
        press("escape", cx);

        assert!(!is_open(cx));
        assert_eq!(library.bodies()[0], "xFind bugs.");
    }

    #[gpui::test]
    fn calls_off_a_copy_that_waits_for_the_prompts_to_load(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("tab tab x", cx);
        launcher.update_in(cx, |launcher, window, cx| {
            let card = Card::Saved(1);
            launcher.find(Some(Place { card, caret: None }), window, cx);
            launcher.stay = true;
            launcher.copy(&Copy, window, cx);
            launcher.cancel(&Cancel, window, cx);
        });

        assert!(is_open(cx));
        assert_eq!(page(&launcher, cx).1, "Find bugs.");
        assert_eq!(library.copied(), []);
    }

    #[gpui::test]
    fn takes_a_double_click_as_one(cx: &mut TestAppContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press("tab tab x primary-n y", cx);
        let size = cx.update(|window, _| window.viewport_size());
        let position = gpui::point(gpui::px(300.), size.height - gpui::px(22.));
        for click_count in [1, 2] {
            cx.simulate_event(MouseDownEvent {
                position,
                click_count,
                ..Default::default()
            });
            cx.simulate_event(MouseUpEvent {
                position,
                click_count,
                ..Default::default()
            });
            assert_eq!(page(&launcher, cx).1, "xFind bugs.");
        }
    }
}

mod close {
    use super::*;

    #[gpui::test]
    fn waits_for_a_save_in_progress(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab x", cx);
        cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
        cx.update(|window, cx| window.dispatch_action(Box::new(Dismiss), cx));

        assert!(!is_open(cx));
        assert_eq!(library.bodies()[0], "xFind bugs.");
    }

    #[gpui::test]
    fn is_called_off_when_that_save_fails(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("tab tab x", cx);
        *library.broken.lock().unwrap() = true;
        cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
        cx.update(|window, cx| window.dispatch_action(Box::new(Dismiss), cx));

        assert!(is_open(cx));
        assert!(has_drafts(&launcher, cx));
        assert!(failure(&launcher, cx).is_some());
    }
}

mod toggle {
    use super::*;

    fn open_in_front(cx: &mut TestAppContext) -> (Entity<Launcher>, &mut VisualTestContext) {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (launcher, cx)
    }

    fn toggle(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.answer(Request::Toggle, window, cx);
        });
    }

    #[gpui::test]
    fn dismisses_a_window_in_front(cx: &mut TestAppContext) {
        let (launcher, cx) = open_in_front(cx);

        toggle(&launcher, cx);

        assert!(!is_open(cx));
    }

    #[gpui::test]
    fn brings_back_a_window_behind_others(cx: &mut TestAppContext) {
        let (launcher, cx) = open_in_front(cx);
        cx.deactivate_window();

        toggle(&launcher, cx);

        assert!(is_open(cx));
        assert!(cx.update(|window, _| window.is_window_active()));
    }

    #[gpui::test]
    fn leaves_unsaved_text_alone(cx: &mut TestAppContext) {
        let (launcher, cx) = open_in_front(cx);

        press("tab tab x", cx);
        toggle(&launcher, cx);

        assert!(is_open(cx));
        assert!(has_drafts(&launcher, cx));
    }
}

mod delete {
    use super::*;

    #[gpui::test]
    fn asks_and_moves_on_to_the_next_prompt(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("primary-shift-backspace", cx);
        assert_eq!(library.bodies().len(), 3);
        press("enter", cx);

        assert_eq!(labels(&launcher, cx), ["Commit", "Explain this error."]);
        assert_eq!(page(&launcher, cx).0, "Commit");
        assert_eq!(library.copied(), []);
    }

    #[gpui::test]
    fn is_not_confirmed_by_holding_the_keys_down(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        for _ in 0..10 {
            press("primary-shift-backspace", cx);
        }

        assert_eq!(library.bodies().len(), 3);
    }

    #[gpui::test]
    fn takes_enter_as_yes_in_the_text_too(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab primary-shift-backspace enter", cx);

        assert_eq!(library.bodies().len(), 2);
    }

    #[gpui::test]
    fn escape_changes_your_mind(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("primary-shift-backspace escape", cx);
        assert!(is_open(cx));
        press("enter", cx);

        assert_eq!(library.bodies().len(), 3);
        assert_eq!(library.copied().len(), 1);
    }

    #[gpui::test]
    fn asks_again_about_another_prompt(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (_, cx) = open(library.clone(), cx);

        press("primary-shift-backspace down enter", cx);

        assert_eq!(library.bodies().len(), 3);
    }

    #[gpui::test]
    fn leaves_the_keyboard_working_when_it_was_the_last_prompt(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(&PROMPTS[..1]);
        let (_, cx) = open(library.clone(), cx);

        press("tab tab primary-shift-backspace enter", cx);
        press("primary-n", cx);
        cx.simulate_input("Say hello.");
        press("primary-s", cx);

        assert_eq!(library.bodies(), ["Say hello."]);
    }

    #[gpui::test]
    fn only_drops_the_draft_of_a_prompt_never_saved(cx: &mut TestAppContext) {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);

        press("primary-n", cx);
        cx.simulate_input("Say hello.");
        press("primary-shift-backspace enter", cx);

        assert_eq!(library.bodies().len(), 3);
        assert_eq!(library.copied(), []);
        assert_eq!(page(&launcher, cx).0, "Review");
    }
}
