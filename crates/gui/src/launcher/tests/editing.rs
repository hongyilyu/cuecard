use gpui::{ClipboardItem, point, px};

use super::{choices::click_on, *};

fn click_in_text(launcher: &Entity<Launcher>, at: usize, cx: &mut VisualTestContext) {
    let place = launcher.read_with(cx, |it, cx| {
        it.text.read(cx).range_to_bounds(&(at..at)).unwrap()
    });
    click(place.origin + point(px(0.), px(8.)), 1, cx);
}

#[gpui::test]
fn has_to_be_asked_for(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::tagged(["git", "", ""]), cx);
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("pasted".into())));

    let fields = launcher.read_with(cx, |it, cx| {
        [
            it.title.focus_handle(cx),
            it.text.focus_handle(cx),
            it.tags.focus_handle(cx),
        ]
    });
    for field in fields {
        cx.update(|window, cx| window.focus(&field, cx));
        cx.simulate_input("x");
        press("backspace delete primary-v primary-a primary-x", cx);
    }
    click_in_text(&launcher, 5, cx);
    cx.simulate_input("x");

    assert_eq!(page(&launcher, cx), ("Review".into(), "Find bugs.".into()));
    assert_eq!(tags(&launcher, cx), "git ");
    assert!(!has_drafts(&launcher, cx));
}

#[gpui::test]
fn starts_where_you_clicked_before(cx: &mut TestAppContext) {
    let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

    click_in_text(&launcher, 5, cx);
    click_on("Edit", cx);
    cx.simulate_input("two ");

    assert_eq!(page(&launcher, cx).1, "Find two bugs.");
}

#[gpui::test]
fn ends_with_escape_or_when_you_leave_the_prompt(cx: &mut TestAppContext) {
    for end in ["escape", "primary-f down up", "x escape"] {
        let (launcher, cx) = open(FakeLibrary::with(PROMPTS), cx);

        press("primary-e", cx);
        press(end, cx);
        assert!(is_open(cx), "{end}");
        press("tab tab x", cx);

        assert_eq!(page(&launcher, cx).1, "Find bugs.", "{end}");
    }
}

#[gpui::test]
fn goes_on_after_saving(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (launcher, cx) = open(library.clone(), cx);

    press("primary-e x primary-s y", cx);
    assert_eq!(library.bodies()[0], "xFind bugs.");
    assert_eq!(page(&launcher, cx).1, "xyFind bugs.");

    press("primary-s", cx);
    click_on("Done", cx);
    assert!(is_open(cx));
    assert_eq!(page(&launcher, cx).1, "xyFind bugs.");
}

#[gpui::test]
fn takes_back_the_question_about_deleting(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (_, cx) = open(library.clone(), cx);

    press("primary-shift-backspace primary-e enter", cx);

    assert_eq!(library.bodies().len(), 3);
}
