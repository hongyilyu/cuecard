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
    library.edit_elsewhere(1, None, Some("git"), None).unwrap();
    let (launcher, cx) = open(library.clone(), cx);
    press("primary-e x", cx);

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
    press("tab primary-e space", cx);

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
        library.edit_elsewhere(2, None, tags, text).unwrap();
    });

    assert_eq!(page(&launcher, cx), ("Commit".into(), "New text.".into()));
    assert_eq!(tags(&launcher, cx), "git ");
}

#[gpui::test]
fn saves_only_your_changes(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (_, cx) = open(library.clone(), cx);
    press("tab primary-e !", cx);

    meanwhile(cx, || {
        library
            .edit_elsewhere(1, None, None, Some("New text."))
            .unwrap();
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
    press("primary-e x", cx);

    meanwhile(cx, || {
        library
            .edit_elsewhere(1, None, None, Some("New text."))
            .unwrap();
    });
    press("y", cx);

    assert_eq!(page(&launcher, cx).1, "xyFind bugs.");
}
