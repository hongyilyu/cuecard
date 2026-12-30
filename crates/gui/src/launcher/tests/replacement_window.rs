use super::*;

#[gpui::test]
fn keeps_the_filter_when_it_leaves_nothing(cx: &mut TestAppContext) {
    let session = Session {
        query: "bugs".into(),
        filter: Some("git".into()),
        ..Default::default()
    };
    let library = FakeLibrary::tagged(["", "git", ""]);
    let (launcher, cx) = open_with(session, library.clone(), cx);

    press("enter", cx);

    assert_eq!(library.copied(), []);
    press("primary-a backspace", cx);
    assert_eq!(page(&launcher, cx).0, "Commit");
}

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
            editing: true,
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
            editing: true,
        }),
        ..Default::default()
    };
    let (launcher, cx) = open_with(session, FakeLibrary::with(PROMPTS), cx);

    cx.simulate_input("Say hello.");

    assert_eq!(page(&launcher, cx).1, "Say hello.");
}

#[gpui::test]
fn picks_up_in_the_middle_of_a_tag(cx: &mut TestAppContext) {
    let card = Card::Saved(1);
    let draft = Draft {
        tags: Some("git codreview".into()),
        ..Default::default()
    };
    let session = Session {
        place: Some(Place {
            card,
            caret: Some((Field::Tags, 7..7)),
            editing: true,
        }),
        drafts: HashMap::from([(card, draft)]),
        ..Default::default()
    };
    let (launcher, cx) = open_with(session, FakeLibrary::with(PROMPTS), cx);

    cx.simulate_input("e");

    assert_eq!(tags(&launcher, cx), "git codereview ");
}

#[gpui::test]
fn picks_up_a_selection_that_starts_inside_a_tag(cx: &mut TestAppContext) {
    let card = Card::Saved(1);
    let draft = Draft {
        tags: Some("preview".into()),
        ..Default::default()
    };
    let session = Session {
        place: Some(Place {
            card,
            caret: Some((Field::Tags, 1..8)),
            editing: true,
        }),
        drafts: HashMap::from([(card, draft)]),
        ..Default::default()
    };
    let (launcher, cx) = open_with(session, FakeLibrary::with(PROMPTS), cx);

    cx.simulate_input("ublish");

    assert_eq!(tags(&launcher, cx), "publish");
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
                editing: true,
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
