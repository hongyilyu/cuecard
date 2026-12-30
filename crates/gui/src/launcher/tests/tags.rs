use super::*;

/// The tags above the list, with the chosen one in brackets.
fn filters(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, _| {
        let filters = launcher.filters().into_iter();
        let shown = filters.map(|tag| match launcher.filter.as_ref() == Some(&tag) {
            true => format!("[{tag}]"),
            false => tag,
        });
        assert_eq!(launcher.has_tags, shown.len() > 0);
        shown.collect::<Vec<_>>().join(" ")
    })
}

fn rows(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Vec<String> {
    launcher.read_with(cx, |launcher, _| {
        let prompts = launcher.listed();
        prompts.map(|prompt| prompt.label.clone()).collect()
    })
}

/// What the tags field shows as one piece each.
fn pieces(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Vec<String> {
    launcher.read_with(cx, |launcher, cx| {
        let tokens = launcher.tags.read(cx).tokens().iter();
        tokens.map(|it| it.token().label().to_string()).collect()
    })
}

#[gpui::test]
fn are_added_to_the_ones_there_and_saved_with_enter(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["git review", "", ""]);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t", cx);
    cx.simulate_input("Bugs, git");
    assert!(has_drafts(&launcher, cx));
    press("enter", cx);

    let saved = library.prompts.lock().unwrap()[0].clone();
    assert_eq!(saved.tags, ["git", "review", "bugs"]);
    assert!(!has_drafts(&launcher, cx));
    assert_eq!(tags(&launcher, cx), "git review bugs ");
}

#[gpui::test]
fn turn_into_one_piece_once_finished(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);
    assert_eq!(pieces(&launcher, cx), ["git"]);

    press("primary-t", cx);
    cx.simulate_input("Code");
    assert_eq!(pieces(&launcher, cx), ["git"]);
    cx.simulate_input(",");
    assert_eq!(pieces(&launcher, cx), ["git", "code"]);
    press("down backspace backspace", cx);

    assert_eq!(pieces(&launcher, cx), ["git"]);
    assert_eq!(tags(&launcher, cx), "git Cod");
}

#[gpui::test]
fn are_shown_as_they_are_saved(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["git review", "", ""]);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t left left backspace", cx);
    assert_eq!(tags(&launcher, cx), "gitreview ");
    assert_eq!(pieces(&launcher, cx), [""; 0]);
    press("enter", cx);
    assert_eq!(library.prompts.lock().unwrap()[0].tags, ["gitreview"]);
    assert_eq!(pieces(&launcher, cx), ["gitreview"]);

    press("backspace", cx);
    assert_eq!(pieces(&launcher, cx), [""; 0]);
    press("enter", cx);
    assert_eq!(pieces(&launcher, cx), ["gitreview"]);
}

#[gpui::test]
fn turn_into_one_piece_when_you_leave_them(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();

    press("primary-t", cx);
    cx.simulate_input("cod");
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(pieces(&launcher, cx), [""; 0], "that was only another app");
    press("e left left tab", cx);

    assert_eq!(pieces(&launcher, cx), ["code"]);
}

#[gpui::test]
fn stay_one_piece_next_to_what_is_selected(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git code", "", ""]), cx);

    // This selects the space at the end again.
    press("primary-t shift-left backspace primary-z", cx);

    assert_eq!(tags(&launcher, cx), "git code ");
    assert_eq!(pieces(&launcher, cx), ["git", "code"]);
}

#[gpui::test]
fn do_not_join_when_you_come_back_for_another(cx: &mut TestAppContext) {
    for away in ["tab", "primary-f down up", "primary-n escape down up"] {
        let library = FakeLibrary::with(PROMPTS);
        let (launcher, cx) = open(library.clone(), cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();

        press("primary-t", cx);
        cx.simulate_input("code");
        press(away, cx);
        press("primary-t", cx);
        cx.simulate_input("git");
        press("enter", cx);

        assert_eq!(tags(&launcher, cx), "code git ", "{away}");
        assert_eq!(library.prompts.lock().unwrap()[0].tags, ["code", "git"]);
    }
}

#[gpui::test]
fn added_elsewhere_are_not_yours_to_undo(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("tab primary-e !", cx);
    library.edit_elsewhere(1, None, Some("git"), None).unwrap();
    press("primary-s primary-t", cx);
    assert_eq!(tags(&launcher, cx), "git ");
    press("primary-z", cx);

    assert_eq!(tags(&launcher, cx), "git ");
    assert!(!has_drafts(&launcher, cx));
}

#[gpui::test]
fn can_be_added_right_after_writing_a_new_prompt(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);
    assert_eq!(filters(&launcher, cx), "");

    press("primary-n", cx);
    cx.simulate_input("Say hello.");
    press("primary-t", cx);
    cx.simulate_input("greeting");
    press("enter", cx);

    let saved = library.prompts.lock().unwrap()[3].clone();
    assert_eq!(saved.body, "Say hello.");
    assert_eq!(saved.tags, ["greeting"]);
    assert_eq!(filters(&launcher, cx), "greeting");
}

#[gpui::test]
fn written_differently_are_not_a_change(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git review", "", ""]), cx);

    press("primary-t primary-a", cx);
    cx.simulate_input("Git, #review");
    assert!(!has_drafts(&launcher, cx));
    cx.simulate_input("er");
    assert!(has_drafts(&launcher, cx));
}

#[gpui::test]
fn are_dropped_with_your_other_changes(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);

    press("primary-t x escape", cx);

    assert!(is_open(cx));
    assert_eq!(tags(&launcher, cx), "git ");
}

#[gpui::test]
fn can_be_restored_after_saving(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);

    press("primary-t x enter", cx);
    assert_eq!(tags(&launcher, cx), "git x ");
    press("primary-z primary-z", cx);

    assert_eq!(tags(&launcher, cx), "git ");
}

#[gpui::test]
fn filter_the_list_until_clicked_again(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["code", "git", "git"]);
    let (launcher, cx) = open(library.clone(), cx);
    let first_tag = gpui::point(gpui::px(20.), gpui::px(46. + 11.));

    cx.simulate_click(first_tag, Default::default());
    assert_eq!(filters(&launcher, cx), "[git] code");
    assert_eq!(rows(&launcher, cx), ["Commit", "Explain this error."]);
    assert_eq!(numbers(&launcher, cx), [Some(1), Some(2)]);
    cx.simulate_click(first_tag, Default::default());
    assert_eq!(filters(&launcher, cx), "git code");
    assert_eq!(rows(&launcher, cx).len(), 3);

    cx.simulate_click(first_tag, Default::default());
    press("down enter", cx);
    assert_eq!(library.copied(), [(3, "Explain this error.".into())]);
}

#[gpui::test]
fn take_a_quick_second_click_as_one_too(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);

    click(gpui::point(gpui::px(20.), gpui::px(46. + 11.)), 1, cx);
    assert_eq!(filters(&launcher, cx), "[git]");
    click(gpui::point(gpui::px(20.), gpui::px(46. + 11.)), 2, cx);

    assert_eq!(filters(&launcher, cx), "git");
}

#[gpui::test]
fn never_make_a_double_click_copy_another_prompt(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["git", "git", "git"]);
    let (_, cx) = open(library.clone(), cx);
    press("ctrl-tab primary-t primary-a backspace enter", cx);

    // The first prompt leaves the list, and the third moves under the mouse.
    let second_row = gpui::point(gpui::px(100.), gpui::px(76. + 75.));
    click(second_row, 1, cx);
    click(second_row, 2, cx);
    assert_eq!(library.copied(), []);

    let first_row = gpui::point(gpui::px(100.), gpui::px(76. + 25.));
    click(first_row, 1, cx);
    click(first_row, 2, cx);
    assert_eq!(library.copied(), [(2, "Write a commit message.".into())]);
}

#[gpui::test]
fn leave_your_place_alone_when_chosen(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);

    press("primary-e x ctrl-tab tab tab primary-z", cx);

    assert_eq!(filters(&launcher, cx), "[git]");
    assert_eq!(page(&launcher, cx).1, "Find bugs.");
}

#[gpui::test]
fn change_nothing_about_the_keys_when_there_are_none(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

    press("primary-e ctrl-tab x", cx);

    assert_eq!(page(&launcher, cx).1, "xFind bugs.");
}

#[gpui::test]
fn change_nothing_about_the_keys_when_a_search_finds_none(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);
    cx.simulate_input("error");
    cx.run_until_parked();

    press("primary-e ctrl-tab x", cx);

    assert_eq!(page(&launcher, cx).1, "xExplain this error.");
}

#[gpui::test]
fn take_back_the_question_about_deleting(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["git", "", ""]);
    let (_, cx) = open(library.clone(), cx);

    press("primary-shift-backspace ctrl-tab enter", cx);

    assert_eq!(library.bodies().len(), 3);
    assert_eq!(library.copied(), [(1, "Find bugs.".into())]);
}

#[gpui::test]
fn never_turn_on_another_with_a_double_click(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "code", ""]), cx);
    let first_tag = gpui::point(gpui::px(20.), gpui::px(46. + 11.));
    press("ctrl-tab ctrl-tab primary-t primary-a backspace enter", cx);
    assert_eq!(filters(&launcher, cx), "[git] code");

    click(first_tag, 1, cx);
    click(first_tag, 2, cx);

    assert_eq!(filters(&launcher, cx), "code");
}

#[gpui::test]
fn come_into_view_with_the_prompt_you_are_on(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(&[(None, "Say hello."); 60]);
    let names = ["first-long-tag", "second-long-tag", "third-long-tag", "z"];
    for (id, name) in iter::zip(57.., names) {
        library.edit_elsewhere(id, None, Some(name), None).unwrap();
    }
    let (launcher, cx) = open(library, cx);
    let offsets = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        launcher.read_with(cx, |launcher, _| {
            let list = launcher.list.0.borrow().base_handle.offset().y;
            (list, launcher.filter_row.offset().x)
        })
    };

    press("ctrl-shift-tab", cx);
    let (list, tags) = offsets(cx);
    assert_eq!(list, gpui::px(0.));
    assert!(tags < gpui::px(0.), "the tag is out of view");
    press("ctrl-tab", cx);
    assert!(offsets(cx).0 < gpui::px(0.), "the prompt is out of view");

    press("ctrl-shift-tab", cx);
    launcher.read_with(cx, |launcher, _| {
        launcher.filter_row.set_offset(Default::default());
    });
    cx.simulate_input("hello");
    cx.run_until_parked();
    assert!(offsets(cx).1 < gpui::px(0.), "the tag is out of view");
}

#[gpui::test]
fn keep_the_prompt_in_view_when_the_last_one_goes(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(&[(None, "Say hello."); 60]);
    library.edit_elsewhere(60, None, Some("git"), None).unwrap();
    let (launcher, cx) = open(library, cx);

    press("ctrl-tab primary-t primary-a backspace enter", cx);

    launcher.read_with(cx, |launcher, _| {
        assert_eq!(launcher.selected, Some(Card::Saved(60)));
        let offset = launcher.list.0.borrow().base_handle.offset().y;
        assert!(offset < gpui::px(0.), "the prompt is out of view");
    });
}

#[gpui::test]
fn narrow_a_search_and_stay_while_you_type(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["git", "git", ""]);
    let (launcher, cx) = open(library.clone(), cx);

    press("ctrl-tab", cx);
    cx.simulate_input("this");
    cx.run_until_parked();
    assert_eq!(filters(&launcher, cx), "[git]");
    assert_eq!(rows(&launcher, cx), [""; 0]);
    press("primary-a", cx);
    cx.simulate_input("message");
    cx.run_until_parked();

    assert_eq!(rows(&launcher, cx), ["Commit"]);
    press("enter", cx);
    assert_eq!(library.copied(), [(2, "Write a commit message.".into())]);
}

#[gpui::test]
fn can_be_gone_through_with_the_keyboard(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "git code", ""]), cx);

    for expected in ["[git] code", "git [code]", "git code", "[git] code"] {
        press("ctrl-tab", cx);
        assert_eq!(filters(&launcher, cx), expected);
    }
    for expected in ["git code", "git [code]"] {
        press("ctrl-shift-tab", cx);
        assert_eq!(filters(&launcher, cx), expected);
    }
    assert_eq!(page(&launcher, cx).0, "Commit");
}

#[gpui::test]
fn leave_the_prompt_you_are_on_in_the_list(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "git", ""]), cx);

    press("ctrl-tab primary-t primary-a backspace enter", cx);
    assert_eq!(rows(&launcher, cx), ["Review", "Commit"]);
    press("tab down", cx);

    assert_eq!(rows(&launcher, cx), ["Commit"]);
}

#[gpui::test]
fn are_no_longer_offered_once_unused(cx: &mut TestAppContext) {
    let library = FakeLibrary::tagged(["git", "code", ""]);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-t primary-a backspace enter", cx);
    assert_eq!(filters(&launcher, cx), "code");
    press("ctrl-tab primary-shift-backspace enter", cx);

    assert_eq!(filters(&launcher, cx), "");
    assert_eq!(rows(&launcher, cx), ["Review", "Explain this error."]);
    assert_eq!(library.bodies().len(), 2);
}
