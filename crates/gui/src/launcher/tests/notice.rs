use super::*;
use crate::notice::Card as NoticeCard;

/// What the cards on the screen say.
fn notices(cx: &mut VisualTestContext) -> Vec<String> {
    let windows = cx.cx.windows().into_iter();
    let cards = windows.filter_map(|window| window.downcast::<NoticeCard>());
    let texts = cards.map(|card| {
        let text = card.read_with(&cx.cx, |card, _| {
            format!("{} {}", card.notice.what, card.notice.name)
        });
        text.unwrap()
    });
    texts.collect()
}

#[gpui::test]
fn says_what_was_copied_for_a_moment(cx: &mut TestAppContext) {
    let (_, cx) = open(FakeLibrary::with(PROMPTS), cx);

    press("enter", cx);

    assert!(!is_open(cx));
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    assert_eq!(notices(cx), ["Copied Review"]);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(notices(cx).is_empty());
}

#[gpui::test]
fn says_a_title_of_two_lines_on_one(cx: &mut TestAppContext) {
    let (_, cx) = open(
        FakeLibrary::with(&[(Some("Code\nreview"), "Find bugs.")]),
        cx,
    );

    press("enter", cx);

    assert_eq!(notices(cx), ["Copied Code review"]);
}

#[gpui::test]
fn says_nothing_when_copying_fails(cx: &mut TestAppContext) {
    let library = FakeLibrary::with(PROMPTS);
    let (_, cx) = open(library.clone(), cx);

    *library.broken.lock().unwrap() = true;
    press("enter", cx);

    assert!(is_open(cx));
    assert!(notices(cx).is_empty());
}

#[gpui::test]
fn says_nothing_when_you_dismiss(cx: &mut TestAppContext) {
    let (_, cx) = open(FakeLibrary::with(PROMPTS), cx);

    press("escape", cx);

    assert!(!is_open(cx));
    assert!(notices(cx).is_empty());
}
