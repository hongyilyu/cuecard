use gpui::{Bounds, point, px};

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

/// Makes a choice in a prompt that has none.
const NEW: &str = "Turn the selected words into a choice";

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
fn click_on(button: &str, cx: &mut VisualTestContext) {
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

    let text = "Find bugs in the open PR for {{Ticket}}.";
    assert_eq!(library.copied(), [(1, text.into())]);
    assert_eq!(saved(&library).body, TEXT);
}

#[gpui::test]
fn are_asked_for_before_copying_when_nothing_is_picked(cx: &mut TestAppContext) {
    for copy in ["enter", "primary-1", "tab tab primary-enter"] {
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

        let text = "Find bugs in this repo for AB-12.";
        assert_eq!(library.copied(), [(1, text.into())]);
        assert!(!is_open(cx));
    }
}

#[gpui::test]
fn that_the_text_does_not_name_need_no_words(cx: &mut TestAppContext) {
    let library = library(&[choice("Branch", &[])]);
    let (_, cx) = open(library.clone(), cx);

    press("enter", cx);

    assert_eq!(library.copied(), [(1, TEXT.into())]);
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
    click_on(NEW, cx);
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
    let text = format!("{TEXT}\nSay why.");
    library.edit_elsewhere(1, None, None, Some(&text)).unwrap();
    let (launcher, cx) = open(library, cx);

    click_on("Edit choices", cx);
    for place in [5..15, 30..42] {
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

    click_on(NEW, cx);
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
    click_on("Edit choices", cx);
    press("primary-f tab tab", cx);
    // On the way there is a name that is taken, and one that can't be used.
    for (typed, name) in [("Ticket", "Ticke"), ("=", "Ticke")] {
        cx.simulate_input(typed);
        let used = launcher.read_with(cx, |it, _| it.section.choices[0].name.clone());
        assert_eq!(used, name);
    }
    press("primary-a", cx);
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

    click_on("Edit choices", cx);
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

    click_on("Edit choices", cx);
    press("tab tab", cx);
    click_on("Remove Where, but leave its words in the text", cx);
    assert_eq!(
        shown(&launcher, cx),
        "Find bugs in the open PR for [Ticket]."
    );
    click_on("Remove Ticket, but leave its words in the text", cx);
    // The keyboard is in the text now that its field is gone.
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
    press("backspace", cx);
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

    click_on("Edit choices", cx);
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
    cx.simulate_input("here");
    assert_eq!(shown(&launcher, cx), "Find bugs in here for {{Ticket}}.");
}

#[gpui::test]
fn survive_the_prompt_being_deleted_elsewhere(cx: &mut TestAppContext) {
    let library = only_where();
    let (_, cx) = open(library.clone(), cx);
    click_on("the open PR", cx);
    press("tab !", cx);

    library.delete(1).unwrap();
    cx.update(|window, _| window.activate_window());
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    press("primary-enter", cx);

    let text = "Find bugs in the open PR for {{Ticket}}.";
    assert_eq!(library.copied().last().unwrap().1, text);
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

    let text = "Find bugs in there for AB-12.";
    assert_eq!(library.copied(), [(1, text.into())]);
}
