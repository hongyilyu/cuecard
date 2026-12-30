use gpui::{Bounds, ScrollDelta, ScrollEvent, point, px};

use super::*;
use crate::cli::Choice;

const TEXT: &str = "Find bugs in {{Where}} for {{Ticket}}.";

fn choice(name: &str, options: &[&str]) -> Choice {
    Choice {
        name: name.into(),
        options: options.iter().map(|&it| it.into()).collect(),
        default: options.first().map(|&it| it.into()),
    }
}

/// `PROMPTS`, with a first one that leaves the parts in `TEXT` open.
fn library(choices: &[Choice]) -> Arc<FakeLibrary> {
    let library = FakeLibrary::with(PROMPTS);
    let draft = Draft {
        choices: Some(choices.to_vec()),
        ..draft("Review", TEXT)
    };
    library.edit(1, &draft).unwrap();
    library
}

fn where_and_ticket() -> Arc<FakeLibrary> {
    library(&[
        choice("Where", &["this repo", "the open PR"]),
        choice("Ticket", &[]),
    ])
}

fn only_where() -> Arc<FakeLibrary> {
    library(&[choice("Where", &["this repo", "the open PR"])])
}

fn saved(library: &FakeLibrary) -> Prompt {
    library.prompts.lock().unwrap()[0].clone()
}

/// Fails unless only this prompt was copied, once and with these picks.
#[track_caller]
fn assert_copied(library: &FakeLibrary, id: i64, picks: &[(&str, &str)]) {
    let picks = picks
        .iter()
        .map(|&(name, words)| (name.into(), words.into()));
    let copied = library.copied.lock().unwrap();
    assert_eq!(*copied, [(id, TEXT.into(), picks.collect())]);
}

/// The text as you see it.
fn shown(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| {
        let text = launcher.text.read(cx);
        let (value, mut shown, mut start) = (text.value(), String::new(), 0);
        for token in text.tokens() {
            shown += &value[start..token.range().start];
            shown += &format!("[{}]", token.token().label());
            start = token.range().end;
        }
        shown + &value[start..]
    })
}

/// Presses the button with this name.
pub fn click_on(button: &str, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let place = cx.debug_bounds(button.to_owned().leak());
    let place = place.unwrap_or_else(|| panic!("there is no {button}"));
    click(place.center(), 1, cx);
}

fn select(launcher: &Entity<Launcher>, range: Range<usize>, cx: &mut VisualTestContext) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.text.update(cx, |text, cx| {
            text.focus(window, cx);
            text.set_selected_range(range, cx);
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
fn show_and_copy_what_you_picked(cx: &mut TestAppContext) {
    let library = only_where();
    let (launcher, cx) = open(library.clone(), cx);
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [this repo] for {{Ticket}}."
    );

    click_on("the open PR", cx);
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [the open PR] for {{Ticket}}."
    );
    assert!(!has_drafts(&launcher, cx));
    press("enter", cx);

    assert_copied(&library, 1, &[("Where", "the open PR")]);
    assert_eq!(saved(&library).body, TEXT);
}

#[gpui::test]
fn are_asked_for_before_copying_when_nothing_is_picked(cx: &mut TestAppContext) {
    for copy in ["enter", "primary-1 enter", "tab tab primary-enter"] {
        let library = where_and_ticket();
        let (launcher, cx) = open(library.clone(), cx);

        press(copy, cx);
        assert_eq!(library.copied(), [], "{copy}");
        assert_eq!(
            failure(&launcher, cx).as_deref(),
            Some("Fill in “Ticket” first")
        );
        cx.simulate_input("AB-12");
        assert_eq!(failure(&launcher, cx), None);
        press("enter", cx);

        assert_copied(&library, 1, &[("Ticket", "AB-12")]);
        assert!(!is_open(cx));
    }
}

#[gpui::test]
fn that_the_text_does_not_name_need_no_words(cx: &mut TestAppContext) {
    let library = library(&[choice("Branch", &[])]);
    let (_, cx) = open(library.clone(), cx);

    press("enter", cx);

    assert_copied(&library, 1, &[]);
}

#[gpui::test]
fn keep_your_picks_while_the_window_is_open(cx: &mut TestAppContext) {
    let (launcher, cx) = open(only_where(), cx);

    click_on("Other…", cx);
    cx.simulate_input("my notes");
    press("primary-f down up", cx);

    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [my notes] for {{Ticket}}."
    );
    press("tab tab", cx);
    cx.simulate_input("my friend's notes");
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [my friend's notes] for {{Ticket}}."
    );
}

#[gpui::test]
fn save_the_one_you_pin(cx: &mut TestAppContext) {
    let library = only_where();
    let (launcher, cx) = open(library.clone(), cx);

    assert!(cx.debug_bounds("Start with the open PR").is_none());
    press("primary-e", cx);
    click_on("Start with the open PR", cx);
    assert!(has_drafts(&launcher, cx));
    click_on("Start with this repo", cx);
    assert!(!has_drafts(&launcher, cx), "that is as saved again");
    click_on("Start with the open PR", cx);
    press("primary-s", cx);

    let default = saved(&library).choices[0].default.clone();
    assert_eq!(default.as_deref(), Some("the open PR"));
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [the open PR] for {{Ticket}}."
    );
}

#[gpui::test]
fn come_from_the_words_selected_in_the_text(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(&[(None, "Find bugs in this repo.")]);
    let (launcher, cx) = open(library.clone(), cx);

    // With the space before the words.
    select(&launcher, 12..22, cx);
    click_on("Edit", cx);
    click_on("New value", cx);
    assert_eq!(shown(&launcher, cx), "Find bugs in [this repo].");
    cx.simulate_input("Where");
    press("enter", cx);
    cx.simulate_input("the open PR");
    press("primary-s", cx);

    assert_eq!(saved(&library).body, "Find bugs in {{Where}}.");
    assert_eq!(
        saved(&library).choices,
        [choice("Where", &["this repo", "the open PR"])]
    );
    assert!(!has_drafts(&launcher, cx));
}

#[gpui::test]
fn can_not_come_from_several_lines_or_another_choice(cx: &mut TestAppContext) {
    let library = library(&[choice("Where", &["this repo"])]);
    let text = format!("{TEXT}\nSay\twhy.");
    library.edit_elsewhere(1, None, None, Some(&text)).unwrap();
    let (launcher, cx) = open(library, cx);

    press("primary-e", cx);
    for place in [5..15, 30..42, 39..46] {
        select(&launcher, place, cx);
        click_on("New value", cx);
        assert!(failure(&launcher, cx).is_some());
        assert!(!has_drafts(&launcher, cx));
    }
}

#[gpui::test]
fn take_their_place_in_the_text_when_you_ask(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(&[(None, "Find bugs in .")]);
    let (launcher, cx) = open(library.clone(), cx);
    cx.update(|window, _| window.activate_window());

    press("primary-t", cx);
    click_on("New value", cx);
    assert_eq!(shown(&launcher, cx), "Find bugs in .");
    click_on("Insert at end", cx);
    assert_eq!(shown(&launcher, cx), "Find bugs in .[Value 1]");

    select(&launcher, 13..13, cx);
    click_on("Insert at cursor", cx);
    assert_eq!(shown(&launcher, cx), "Find bugs in [Value 1].[Value 1]");
}

#[gpui::test]
fn follow_a_new_name_in_the_text(cx: &mut TestAppContext) {
    let library = where_and_ticket();
    library
        .edit_elsewhere(1, None, None, Some("In {{Where}}, {{ Where }}: {{Ticket}}"))
        .unwrap();
    let (launcher, cx) = open(library.clone(), cx);
    click_on("the open PR", cx);

    select(&launcher, 3..3, cx);
    press("primary-e primary-f tab tab", cx);
    for unusable in ["Ticket", "Where="] {
        press("primary-a", cx);
        cx.simulate_input(unusable);
        assert!(failure(&launcher, cx).is_some(), "{unusable}");
        assert!(!has_drafts(&launcher, cx), "the name is what it was");
    }
    press("primary-a backspace", cx);
    assert!(failure(&launcher, cx).is_some());
    cx.simulate_input("Place");
    assert_eq!(
        shown(&launcher, cx),
        "In [the open PR], [the open PR]: [Ticket]"
    );
    let caret = launcher.read_with(cx, |it, cx| it.text.read(cx).selected_range());
    assert_eq!(caret, 3..3);
    press("primary-s", cx);

    let prompt = saved(&library);
    assert_eq!(prompt.body, "In {{Place}}, {{Place}}: {{Ticket}}");
    assert_eq!(prompt.choices[0].name, "Place");
}

#[gpui::test]
fn leave_blank_and_repeated_options_out(cx: &mut TestAppContext) {
    let library = only_where();
    let (launcher, cx) = open(library.clone(), cx);
    click_on("the open PR", cx);

    press("primary-e", cx);
    click_on("+ Add", cx);
    cx.simulate_input("this repo");
    assert!(!has_drafts(&launcher, cx));
    press("enter shift-tab shift-tab", cx);
    cx.simulate_input("the docs");
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [the docs] for {{Ticket}}."
    );
    press("primary-enter", cx);

    assert_eq!(
        saved(&library).choices,
        [choice("Where", &["this repo", "the docs"])]
    );
}

#[gpui::test]
fn leave_the_words_you_see_when_removed(cx: &mut TestAppContext) {
    let library = where_and_ticket();
    let (launcher, cx) = open(library.clone(), cx);
    click_on("the open PR", cx);

    press("primary-e primary-f tab tab", cx);
    click_on("Remove Where, but leave its words in the text", cx);
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in the open PR for [Ticket]."
    );
    click_on("Remove Ticket, but leave its words in the text", cx);
    select(&launcher, 0..0, cx);
    press("primary-z", cx);
    assert_eq!(shown(&launcher, cx), "Find bugs in the open PR for Ticket.");
    press("primary-s", cx);

    let prompt = saved(&library);
    assert_eq!(prompt.body, "Find bugs in the open PR for Ticket.");
    assert_eq!(prompt.choices, []);
}

#[gpui::test]
fn stay_when_taken_out_of_the_text(cx: &mut TestAppContext) {
    let library = only_where();
    let (launcher, cx) = open(library.clone(), cx);

    select(&launcher, 13..22, cx);
    press("primary-e backspace", cx);
    assert_eq!(shown(&launcher, cx), "Find bugs in  for {{Ticket}}.");
    press("primary-z", cx);
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [this repo] for {{Ticket}}."
    );
    press("primary-x", cx);
    cx.simulate_input("{{Where}");
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in {{Where} for {{Ticket}}."
    );
    cx.simulate_input("}");

    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [this repo] for {{Ticket}}."
    );
    assert!(!has_drafts(&launcher, cx));
}

#[gpui::test]
fn are_dropped_with_your_other_changes(cx: &mut TestAppContext) {
    let library = where_and_ticket();
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-e", cx);
    click_on("Remove Where, but leave its words in the text", cx);
    press("escape", cx);

    assert!(is_open(cx));
    assert!(!has_drafts(&launcher, cx));
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [this repo] for [Ticket]."
    );
    press("down enter", cx);
    assert_eq!(library.copied(), [(2, "Write a commit message.".into())]);
}

#[gpui::test]
fn give_the_text_you_see_to_the_clipboard(cx: &mut TestAppContext) {
    let (_, cx) = open(only_where(), cx);
    click_on("the open PR", cx);

    press("tab tab primary-a primary-c", cx);

    let copied = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
    assert_eq!(
        copied.text().as_deref(),
        Some("Find bugs in the open PR for {{Ticket}}.")
    );
}

#[gpui::test]
fn unfold_when_you_click_one_in_the_text(cx: &mut TestAppContext) {
    let (launcher, cx) = open(only_where(), cx);
    click_on("Choices", cx);
    assert!(cx.debug_bounds("the open PR").is_none());

    let place: Bounds<Pixels> = launcher.read_with(cx, |it, cx| {
        it.text.read(cx).range_to_bounds(&(13..22)).unwrap()
    });
    cx.simulate_click(place.origin + point(px(10.), px(8.)), Default::default());
    cx.run_until_parked();

    assert!(cx.debug_bounds("the open PR").is_some());
    press("primary-e", cx);
    cx.simulate_input("here");
    assert_eq!(shown(&launcher, cx), "Find bugs in here for {{Ticket}}.");
}

#[gpui::test]
fn survive_the_prompt_being_deleted_elsewhere(cx: &mut TestAppContext) {
    let library = only_where();
    let (_, cx) = open(library.clone(), cx);
    click_on("the open PR", cx);
    press("tab primary-e !", cx);

    library.delete(1).unwrap();
    cx.update(|window, _| window.activate_window());
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    press("primary-enter", cx);

    assert_copied(&library, 3, &[("Where", "the open PR")]);
}

#[gpui::test]
fn move_the_keyboard_from_one_field_to_the_next(cx: &mut TestAppContext) {
    let library = library(&[choice("Where", &[]), choice("Ticket", &[])]);
    let (_, cx) = open(library.clone(), cx);

    press("enter", cx);
    cx.simulate_input("here");
    press("tab", cx);
    cx.simulate_input("AB-12");
    press("shift-tab", cx);
    cx.simulate_input("there");
    press("enter", cx);

    assert_copied(&library, 1, &[("Where", "there"), ("Ticket", "AB-12")]);
}

#[gpui::test]
fn leave_other_braces_alone_when_a_new_name_passes_theirs(cx: &mut TestAppContext) {
    let library = only_where();
    let text = "Use {{Where}} and {{ Where }} to render {{P}}.";
    library.edit_elsewhere(1, None, None, Some(text)).unwrap();
    let (launcher, cx) = open(library.clone(), cx);
    select(&launcher, 14..14, cx);

    press("primary-e primary-f tab tab primary-a", cx);
    cx.simulate_input("Place");
    let caret = launcher.read_with(cx, |it, cx| it.text.read(cx).selected_range());
    assert_eq!(caret, 14..14, "after the first one, which is as long");
    press("primary-s", cx);

    let text = "Use {{Place}} and {{Place}} to render {{P}}.";
    assert_eq!(saved(&library).body, text);
}

#[gpui::test]
fn forget_a_pick_that_came_with_dropped_changes(cx: &mut TestAppContext) {
    let library = only_where();
    let (launcher, cx) = open(library.clone(), cx);
    click_on("the open PR", cx);

    press("primary-e primary-f tab tab tab tab primary-a", cx);
    cx.simulate_input("an old project");
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [an old project] for {{Ticket}}."
    );
    press("escape enter", cx);

    assert_copied(&library, 1, &[]);
}

#[gpui::test]
fn keep_your_pick_when_another_starts_with_its_words(cx: &mut TestAppContext) {
    let (launcher, cx) = open(only_where(), cx);
    click_on("the open PR", cx);

    press("primary-e", cx);
    click_on("+ Add", cx);
    cx.simulate_input("the open PR and its tests");

    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in [the open PR] for {{Ticket}}."
    );
}

#[gpui::test]
fn added_elsewhere_are_asked_for_too(cx: &mut TestAppContext) {
    let library = only_where();
    let (launcher, cx) = open(library.clone(), cx);

    press("tab primary-e !", cx);
    library
        .edit(
            1,
            &Draft {
                choices: Some(vec![choice("Where", &["this repo"]), choice("Ticket", &[])]),
                ..Default::default()
            },
        )
        .unwrap();
    press("primary-enter", cx);

    assert_eq!(library.copied(), []);
    assert_eq!(
        failure(&launcher, cx).as_deref(),
        Some("Fill in “Ticket” first")
    );
    cx.simulate_input("AB-12");
    press("enter", cx);
    assert_copied(&library, 1, &[("Ticket", "AB-12")]);
}

#[gpui::test]
fn leave_the_keyboard_working_when_their_field_goes(cx: &mut TestAppContext) {
    for button in ["Choices", "Edit"] {
        let library = where_and_ticket();
        let (_, cx) = open(library.clone(), cx);
        press("enter", cx);
        cx.simulate_input("AB-12");

        click_on(button, cx);
        press("primary-enter", cx);

        assert_eq!(library.copied().len(), 1, "{button}");
    }
}

#[gpui::test]
fn that_the_text_does_not_name_are_skipped_by_tab(cx: &mut TestAppContext) {
    let library = library(&[choice("Branch", &[])]);
    let (launcher, cx) = open(library, cx);

    press("tab tab primary-e", cx);
    cx.simulate_input("Quickly: ");

    assert_eq!(page(&launcher, cx).1, format!("Quickly: {TEXT}"));
}

#[gpui::test]
fn come_into_view_when_asked_for(cx: &mut TestAppContext) {
    let names: Vec<_> = (1..=9).map(|number| format!("Place {number}")).collect();
    let places = names.iter().map(|name| choice(name, &["here"]));
    let library = library(&places.chain([choice("Ticket", &[])]).collect::<Vec<_>>());
    let text = names.iter().map(|name| format!("{{{{{name}}}}} "));
    let text = text.collect::<String>() + "{{Ticket}}";
    library.edit_elsewhere(1, None, None, Some(&text)).unwrap();
    let (_, cx) = open(library, cx);

    press("enter", cx);

    let head = cx.debug_bounds("Choices").unwrap();
    let field = cx.debug_bounds("Ticket").unwrap();
    assert!(
        field.bottom() < head.bottom() + px(210.),
        "it is out of view"
    );
}

#[gpui::test]
fn that_are_gone_do_not_come_back_with_undo(cx: &mut TestAppContext) {
    let (launcher, cx) = open(only_where(), cx);
    select(&launcher, 13..22, cx);
    press("primary-e backspace", cx);

    click_on("Remove Where, but leave its words in the text", cx);
    select(&launcher, 0..0, cx);
    press("primary-z", cx);

    assert_eq!(shown(&launcher, cx), "Find bugs in  for {{Ticket}}.");
}

#[gpui::test]
fn take_a_name_written_between_braces_that_were_there(cx: &mut TestAppContext) {
    let library = only_where();
    library
        .edit_elsewhere(1, None, None, Some("In {{}}."))
        .unwrap();
    let (launcher, cx) = open(library, cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();

    select(&launcher, 5..5, cx);
    press("primary-e", cx);
    cx.simulate_input("Where");
    press("right right right primary-f", cx);

    assert_eq!(shown(&launcher, cx), "In [this repo].");
}

#[gpui::test]
fn leave_room_for_the_text_in_a_small_window(cx: &mut TestAppContext) {
    let choices = [1, 2, 3, 4, 5, 6].map(|number| choice(&format!("Place {number}"), &["here"]));
    let library = library(&choices);
    let text = choices.each_ref().map(Choice::placeholder).join(" ");
    library.edit_elsewhere(1, None, None, Some(&text)).unwrap();
    let (launcher, cx) = open(library, cx);

    cx.simulate_resize(gpui::size(px(640.), px(320.)));
    cx.run_until_parked();

    let text = launcher.read_with(cx, |it, cx| it.text.read(cx).input_bounds());
    assert!(text.size.height > px(40.), "{text:?}");
    assert!(cx.debug_bounds("Copy").unwrap().bottom() < px(320.));
}

#[gpui::test]
fn come_into_view_with_the_keyboard(cx: &mut TestAppContext) {
    let choices = [1, 2, 3, 4, 5, 6, 7, 8].map(|number| choice(&format!("Place {number}"), &[]));
    let library = library(&choices);
    let text = choices.each_ref().map(Choice::placeholder).join(" ");
    library.edit_elsewhere(1, None, None, Some(&text)).unwrap();
    let (_, cx) = open(library, cx);
    let place = |name: &'static str, cx: &mut VisualTestContext| {
        let head = cx.debug_bounds("Choices").unwrap();
        cx.debug_bounds(name).unwrap().center().y - head.bottom()
    };

    press("tab tab tab tab tab tab tab tab tab", cx);
    assert!(place("Place 8", cx) < px(210.), "it is below the section");
    press(
        "shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab",
        cx,
    );
    assert!(place("Place 1", cx) > px(0.), "it is above the section");
}

#[gpui::test]
fn never_take_a_name_that_is_in_the_text(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(&[(None, "Use JSON for {{Value 1}}.")]);
    let (launcher, cx) = open(library.clone(), cx);

    select(&launcher, 4..8, cx);
    press("primary-e", cx);
    click_on("New value", cx);
    cx.simulate_input("Format");
    press("primary-s", cx);

    assert_eq!(saved(&library).body, "Use {{Format}} for {{Value 1}}.");
}

#[gpui::test]
fn come_into_view_as_you_add_them(cx: &mut TestAppContext) {
    let places = ["Where", "History", "Finish with"].map(|name| choice(name, &["here", "there"]));
    let (_, cx) = open(library(&places), cx);
    cx.simulate_resize(gpui::size(px(640.), px(320.)));

    press("primary-e primary-f tab tab tab tab", cx);
    for number in 3..9 {
        press("enter", cx);
        cx.simulate_input("another place");
        cx.run_until_parked();
        let head = cx.debug_bounds("New value").unwrap();
        let field = format!("Choice {number} of Where");
        let field = cx.debug_bounds(field.leak()).unwrap();
        let below = field.bottom() - head.bottom();
        assert!(px(0.) < below && below <= px(70.), "{number}: {below}");
    }
}

#[gpui::test]
fn come_into_view_each_time_they_are_asked_for(cx: &mut TestAppContext) {
    let names: Vec<_> = (1..=9).map(|number| format!("Place {number}")).collect();
    let mut choices = vec![choice("Ticket", &[])];
    choices.extend(names.iter().map(|name| choice(name, &["here", "there"])));
    let library = library(&choices);
    let text: Vec<_> = choices.iter().map(Choice::placeholder).collect();
    library
        .edit_elsewhere(1, None, None, Some(&text.join(" ")))
        .unwrap();
    let (_, cx) = open(library, cx);
    let is_in_view = |cx: &mut VisualTestContext| {
        let head = cx.debug_bounds("Choices").unwrap();
        cx.debug_bounds("Ticket").unwrap().top() > head.top()
    };

    press("enter", cx);
    assert!(is_in_view(cx));
    let position = cx.debug_bounds("Ticket").unwrap().center();
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-90.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(!is_in_view(cx));
    click_on("Copy", cx);

    assert!(is_in_view(cx));
}

#[gpui::test]
fn can_be_changed_only_while_you_edit(cx: &mut TestAppContext) {
    let plain = FakeLibrary::with(PROMPTS);
    for (library, change, pick) in [
        (only_where(), "+ Add", Some("the open PR")),
        (plain, "New value", None),
    ] {
        let (launcher, cx) = open(library, cx);
        for _ in 0..2 {
            assert!(cx.debug_bounds(change).is_none());
            assert!(pick.is_none_or(|it| cx.debug_bounds(it).is_some()));

            click_on("Edit", cx);
            assert!(cx.debug_bounds(change).is_some());
            assert!(pick.is_none_or(|it| cx.debug_bounds(it).is_none()));

            click_on("Done", cx);
        }
        assert!(!has_drafts(&launcher, cx));
    }
}

#[gpui::test]
fn that_are_new_go_when_you_cancel(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(&[(None, "Find bugs in this repo.")]);
    let (launcher, cx) = open(library, cx);

    select(&launcher, 13..22, cx);
    press("primary-e", cx);
    click_on("New value", cx);
    assert_eq!(shown(&launcher, cx), "Find bugs in [this repo].");
    click_on("Cancel", cx);

    assert_eq!(shown(&launcher, cx), "Find bugs in this repo.");
    assert!(!has_drafts(&launcher, cx));
    assert!(cx.debug_bounds("Choices").is_none());
}
