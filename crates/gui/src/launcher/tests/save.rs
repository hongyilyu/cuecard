use super::*;

#[gpui::test]
fn updates_the_prompt_and_its_row(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("tab primary-e", cx);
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

    press("primary-e primary-a backspace primary-s primary-enter", cx);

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

    press("primary-s primary-t", cx);
    cx.simulate_input("git ");
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.tags.update(cx, |tags, cx| {
            tags.replace_and_mark_text_in_range(None, "ni", None, window, cx);
        });
    });
    press("primary-s", cx);
    assert_eq!(tags(&launcher, cx), "git ni");
}

#[gpui::test]
fn keeps_what_is_undone_meanwhile(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("tab primary-e !", cx);
    cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
    press_without_waiting("backspace", cx);
    cx.run_until_parked();

    assert_eq!(page(&launcher, cx).0, "Review");
    assert!(has_drafts(&launcher, cx));
    press("primary-s", cx);
    assert_eq!(labels(&launcher, cx)[0], "Review");
}

#[gpui::test]
fn keeps_what_is_undone_before_you_move_on(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t", cx);
    cx.simulate_input("x");
    cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
    // The first only takes the tag apart.
    press_without_waiting("backspace", cx);
    press_without_waiting("backspace", cx);
    press_without_waiting("tab", cx);
    press_without_waiting("down", cx);
    cx.run_until_parked();
    assert_eq!(library.prompts.lock().unwrap()[0].tags, ["x"]);
    press("up", cx);

    assert_eq!(tags(&launcher, cx), "");
    assert!(has_drafts(&launcher, cx));
}

#[gpui::test]
fn keeps_what_is_undone_when_it_fails_out_of_sight(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["old", "", ""]);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t primary-a", cx);
    cx.simulate_input("new");
    *library.broken.lock().unwrap() = true;
    cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
    press_without_waiting("primary-a", cx);
    press_without_waiting("backspace", cx);
    // As if a search had ended first and didn't find it.
    launcher.update(cx, |launcher, _| launcher.prompts.remove(0));
    cx.run_until_parked();
    *library.broken.lock().unwrap() = false;
    press("primary-f x backspace", cx);

    assert_eq!(page(&launcher, cx).0, "Review");
    assert_eq!(tags(&launcher, cx), "");
    press("primary-s", cx);
    assert_eq!(library.prompts.lock().unwrap()[0].tags, [""; 0]);
}

#[gpui::test]
fn leaves_a_tag_you_are_typing_in_another_prompt(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("tab primary-e !", cx);
    cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
    for key in ["shift-tab", "down", "primary-t", "r", "e"] {
        press_without_waiting(key, cx);
    }
    cx.run_until_parked();
    press("v", cx);

    assert_eq!(library.prompts.lock().unwrap()[0].label, "Review!");
    assert_eq!(tags(&launcher, cx), "rev");
}

#[gpui::test]
fn forgets_another_change_undone_meanwhile(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t", cx);
    cx.simulate_input("git");
    press("primary-f tab", cx);
    library
        .edit_elsewhere(1, Some("New title"), None, None)
        .unwrap();
    cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
    press_without_waiting("!", cx);
    press_without_waiting("backspace", cx);
    cx.run_until_parked();

    assert!(!has_drafts(&launcher, cx));
    assert_eq!(page(&launcher, cx).0, "New title");
}

#[gpui::test]
fn leaves_no_draft_when_it_fails_and_the_change_was_undone(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("tab primary-e !", cx);
    *library.broken.lock().unwrap() = true;
    cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
    press_without_waiting("backspace", cx);
    cx.run_until_parked();

    assert!(failure(&launcher, cx).is_some());
    assert!(!has_drafts(&launcher, cx));
}

#[gpui::test]
fn starts_another_tag_when_you_type_on(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["code", "", ""]);
    let (_, cx) = open(library.clone(), cx);

    press("primary-t", cx);
    cx.simulate_input("git");
    for key in ["enter", "c", "o", "d", "e"] {
        press_without_waiting(key, cx);
    }
    // The tag typed so far is the same as another one.
    cx.run_until_parked();
    press("x enter", cx);

    let tags = library.prompts.lock().unwrap()[0].tags.clone();
    assert_eq!(tags, ["code", "git", "codex"]);
}

#[gpui::test]
fn starts_another_tag_from_inside_one_too(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t", cx);
    cx.simulate_input("cd");
    press("left", cx);
    cx.update(|window, cx| window.dispatch_action(Box::new(Save), cx));
    press_without_waiting("o", cx);
    cx.run_until_parked();
    press("o", cx);

    assert_eq!(library.prompts.lock().unwrap()[0].tags, ["cd"]);
    assert_eq!(tags(&launcher, cx), "cd oo");
}

#[gpui::test]
fn still_says_why_it_failed_when_you_leave_the_tags(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    press("primary-t", cx);
    cx.simulate_input("git");
    *library.broken.lock().unwrap() = true;
    press("enter", cx);
    press("tab", cx);

    assert!(failure(&launcher, cx).is_some());
}

#[gpui::test]
fn shows_text_changed_elsewhere_and_leaves_it_alone(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t", cx);
    cx.simulate_input("git");
    library
        .edit_elsewhere(1, None, None, Some("New text."))
        .unwrap();
    press("enter", cx);

    assert_eq!(page(&launcher, cx).1, "New text.");
    assert!(!has_drafts(&launcher, cx));
}

#[gpui::test]
fn keeps_the_draft_when_it_fails(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-e x", cx);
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
