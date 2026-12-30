//! fzf's extended search syntax, matched against a prompt's title, tags and text.

use nucleo_matcher::{
    Matcher, Utf32Str,
    pattern::{Atom, AtomKind, CaseMatching, Normalization},
};

/// Every group must match. A group matches when any of its terms does.
pub struct Query {
    groups: Vec<Vec<Term>>,
}

struct Term {
    title: Atom,
    /// Tags are saved in lowercase, so capitals don't matter.
    tag: Atom,
    /// Never fuzzy. A long text has the letters of almost any word in order.
    body: Atom,
}

/// How well a prompt matched. Greater is better.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Relevance {
    score: u32,
    /// Puts a match in the title or a tag above an equally good one in the text.
    name_score: u32,
}

impl Query {
    pub fn parse(query: &str) -> Self {
        let mut groups: Vec<Vec<Term>> = Vec::new();
        let mut joins_previous = false;
        let mut after_bar = false;
        for word in words(query) {
            // Like in fzf, a bar with nothing to join is searched for.
            after_bar = word == "|" && !after_bar && !groups.is_empty();
            if after_bar {
                joins_previous = true;
                continue;
            }
            // nucleo keeps the backslash when the word has non-ASCII letters.
            let word = word.replace(r"\ ", " ");
            let title = Atom::parse(&word, CaseMatching::Smart, Normalization::Smart);
            let mut body = title.clone();
            if body.kind == AtomKind::Fuzzy {
                body.kind = AtomKind::Substring;
            }
            let term = Term {
                title,
                body,
                tag: Atom::parse(
                    &word.to_lowercase(),
                    CaseMatching::Ignore,
                    Normalization::Smart,
                ),
            };
            // An operator with no word yet is a term still being typed.
            if !term.title.needle_text().is_empty() {
                match groups.last_mut() {
                    Some(group) if joins_previous => group.push(term),
                    _ => groups.push(vec![term]),
                }
                joins_previous = false;
            }
        }
        Self { groups }
    }

    /// Returns `None` when the prompt doesn't match.
    pub fn relevance(
        &self,
        matcher: &mut Matcher,
        title: Option<&str>,
        tags: &[String],
        body: &str,
    ) -> Option<Relevance> {
        let title = title.unwrap_or_default().chars().collect::<Vec<_>>();
        let tags = tags
            .iter()
            .map(|tag| tag.chars().collect())
            .collect::<Vec<Vec<_>>>();
        let body = body.chars().collect::<Vec<_>>();
        let mut relevance = Relevance::default();
        for group in &self.groups {
            let best = group
                .iter()
                .filter_map(|term| term_relevance(term, &title, &tags, &body, matcher))
                .max()?;
            relevance.score += best.score;
            relevance.name_score += best.name_score;
        }
        Some(relevance)
    }
}

fn term_relevance(
    term: &Term,
    title: &[char],
    tags: &[Vec<char>],
    body: &[char],
    matcher: &mut Matcher,
) -> Option<Relevance> {
    let title_score = score(&term.title, title, matcher);
    let body_score = score(&term.body, body, matcher);
    let tag_scores = tags
        .iter()
        .map(|tag| score(&term.tag, tag, matcher))
        .collect::<Vec<_>>();
    // An exclusion has to hold for all of them.
    if term.title.negative
        && (title_score.is_none() || body_score.is_none() || tag_scores.contains(&None))
    {
        return None;
    }
    let name_score = title_score.max(tag_scores.into_iter().flatten().max());
    Some(Relevance {
        score: name_score.max(body_score)?.into(),
        name_score: name_score.unwrap_or_default().into(),
    })
}

fn score(term: &Atom, field: &[char], matcher: &mut Matcher) -> Option<u16> {
    // nucleo 0.3.1 compares ASCII bytes with a case-sensitive `^` or `$` as a whole,
    // so `^Code` would miss "Code review". Characters don't have that problem.
    let field = Utf32Str::Unicode(field);
    let score = term.score(field, matcher);
    if !matches!(term.kind, AtomKind::Fuzzy | AtomKind::Substring) {
        return score;
    }
    // nucleo misses `'word` at the very end, and can settle for scattered letters in
    // a long title or for the "test" in "latest". So score the word at every place it
    // could end, with the case rules `term.score` left in the matcher.
    let word = (1..=field.len())
        .filter_map(|end| matcher.postfix_match(field.slice(..end), term.needle_text()))
        .max();
    if term.negative {
        word.is_none().then_some(0)
    } else {
        score.max(word)
    }
}

/// Splits on spaces, except those escaped with a backslash.
fn words(query: &str) -> impl Iterator<Item = &str> {
    let mut escaped = false;
    query
        .split(move |character| {
            let splits = character == ' ' && !escaped;
            escaped = character == '\\';
            splits
        })
        .filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: Option<&str> = Some("Code review");
    const BODY: &str = "List each bug in this diff.\nKeep it short.";

    fn relevance(query: &str, title: Option<&str>, body: &str) -> Option<Relevance> {
        tagged_relevance(query, title, &[], body)
    }

    fn tagged_relevance(
        query: &str,
        title: Option<&str>,
        tags: &[&str],
        body: &str,
    ) -> Option<Relevance> {
        let tags = tags.iter().map(|tag| tag.to_string()).collect::<Vec<_>>();
        Query::parse(query).relevance(&mut Matcher::default(), title, &tags, body)
    }

    fn finds(query: &str) -> bool {
        relevance(query, TITLE, BODY).is_some()
    }

    #[test]
    fn empty_query_matches_everything() {
        assert!(finds(""));
        assert!(finds("   "));
    }

    #[test]
    fn letters_match_in_order_with_gaps() {
        assert!(finds("cdrvw"));
        assert!(!finds("wvrdc"));
    }

    #[test]
    fn letters_scattered_over_the_text_do_not_match() {
        let text = "Cut every cache that no one asked for or read.";
        assert!(relevance("cuecard", None, text).is_none());
        assert!(relevance("cuecard", Some("Cut every card"), text).is_some());
        assert!(relevance("ever", None, text).is_some());
        assert!(relevance("docker | cuecard", None, text).is_none());
    }

    #[test]
    fn title_and_text_are_both_searched() {
        assert!(finds("review"));
        assert!(finds("diff"));
    }

    #[test]
    fn words_can_match_in_different_fields() {
        assert!(finds("review diff"));
        assert!(!finds("review zzz"));
    }

    #[test]
    fn one_word_does_not_span_title_and_text() {
        assert!(!finds("reviewbug"));
    }

    #[test]
    fn uppercase_makes_a_word_case_sensitive() {
        assert!(finds("code"));
        assert!(finds("Code"));
        assert!(!finds("CODE"));
    }

    #[test]
    fn plain_letters_match_accented_ones() {
        assert!(relevance("cafe", None, "Café").is_some());
    }

    #[test]
    fn quote_requires_an_exact_substring() {
        assert!(finds("'review"));
        assert!(!finds("'cdrvw"));
    }

    #[test]
    fn anchors_apply_to_either_field() {
        assert!(finds("^Code"));
        assert!(finds("^List"));
        assert!(finds("review$"));
        assert!(finds("short.$"));
        assert!(!finds("^diff"));
    }

    #[test]
    fn negation_excludes_a_match_in_either_field() {
        assert!(!finds("!review"));
        assert!(!finds("!diff"));
        assert!(finds("!docker"));
    }

    #[test]
    fn bar_matches_either_side() {
        assert!(finds("docker | diff"));
        assert!(finds("diff | docker"));
        assert!(!finds("docker | kafka"));
        assert!(!finds("diff | docker kafka"));
        assert!(finds("docker | ! diff"));
        assert!(finds("docker | ! | diff"));
    }

    #[test]
    fn a_bar_with_nothing_to_join_is_searched_for() {
        for query in ["|", "| jq", "cat | | jq"] {
            assert!(relevance(query, None, "cat a | jq").is_some(), "{query:?}");
            assert!(relevance(query, None, "jq").is_none(), "{query:?}");
        }
    }

    #[test]
    fn unfinished_operators_do_not_hide_results() {
        for query in ["!", "^", "'", "$", "diff |", "diff | !", "diff !"] {
            assert!(finds(query), "{query:?} hid the prompt");
        }
    }

    #[test]
    fn escaped_space_stays_in_the_word() {
        assert!(finds(r"'this\ diff"));
        assert!(!finds(r"'diff\ this"));
        assert!(relevance(r"'café\ menu", None, "The café menu").is_some());
    }

    #[test]
    fn whole_words_beat_scattered_letters() {
        let word = relevance("review this", Some("please review this"), "text");
        let scattered = relevance(
            "review this",
            Some("re-read every line within reason, wow, this"),
            "text",
        );
        assert!(scattered.is_some());
        assert!(word > scattered);
    }

    #[test]
    fn a_title_match_beats_an_equal_text_match() {
        let title = relevance("commit", Some("Commit message"), "text");
        let body = relevance("commit", Some("Notes"), "Commit message");
        assert!(title > body);
    }

    #[test]
    fn a_tag_match_beats_an_equal_text_match() {
        let tag = tagged_relevance("commit", None, &["commit"], "text");
        let body = tagged_relevance("commit", None, &["notes"], "commit");
        assert!(tag > body);
    }

    #[test]
    fn capitals_do_not_matter_for_tags() {
        let finds = |query| tagged_relevance(query, TITLE, &["aws"], BODY).is_some();
        assert!(finds("AWS"));
        assert!(finds("^Aws$"));
        assert!(!finds("!AWS"));
        assert!(!finds("CODE"), "it does for the title");
        assert!(finds("!CODE"));
        // Lowercase, this is an i and a separate dot.
        let tag = "İstanbul".to_lowercase();
        assert!(tagged_relevance("İstanbul", None, &[&tag], "text").is_some());
    }

    #[test]
    fn words_match_tags_one_at_a_time() {
        let finds = |query| tagged_relevance(query, TITLE, &["infra", "kafka"], BODY).is_some();
        assert!(finds("kfk"));
        assert!(finds("^kafka$"));
        assert!(!finds("infrakafka"));
        assert!(!finds("!kafka"));
    }

    #[test]
    fn a_better_text_match_beats_a_weak_title_match() {
        let title = relevance("commit", Some("Comma list"), "text");
        let body = relevance("commit", Some("Notes"), "write a commit message");
        assert!(title.is_some());
        assert!(title < body);
    }

    #[test]
    fn exact_words_match_at_the_end_of_accented_text() {
        assert!(relevance("'menu", None, "Café menu").is_some());
    }

    #[test]
    fn a_whole_word_beats_the_same_letters_inside_another_word() {
        let word = relevance("'test", None, "Read the latest change, then write a test");
        let inside = relevance("'test", None, "Read the latest change");
        assert!(word > inside);
    }

    #[test]
    fn a_whole_word_deep_in_a_long_title_beats_scattered_letters() {
        let long = format!("{} commit", "come mid it. ".repeat(3_000));
        let word = relevance("commit", Some(&long), "text");
        let scattered = relevance("commit", Some("come mid it."), "text");
        assert!(scattered.is_some());
        assert!(word > scattered);
    }

    #[test]
    fn every_part_of_a_character_counts() {
        assert!(relevance("नाम", None, "नाम").is_some());
        assert!(relevance("नाम", None, "नमक").is_none());
        assert!(relevance("🇬🇧", None, "🇬🇷").is_none());
    }

    #[test]
    fn a_match_beats_an_exclusion_that_also_holds() {
        let matched = relevance("!beta | dog", None, "dog");
        let excluded = relevance("!beta | dog", None, "cat");
        assert!(excluded.is_some());
        assert!(matched > excluded);
    }

    #[test]
    fn the_better_field_decides() {
        let both = relevance("commit", Some("Commit"), "recommit");
        let title = relevance("commit", Some("Commit"), "text");
        assert!(title.is_some());
        assert_eq!(both, title);

        let weak_title = relevance("commit", Some("Comma list"), "text");
        let good_text = relevance("commit", Some("Comma list"), "commit");
        assert!(good_text > weak_title);
    }

    #[test]
    fn a_line_break_in_the_query_has_to_match() {
        assert!(relevance("build\n", None, "build").is_none());
        assert!(relevance("build\n", None, "build\nrun").is_some());
        assert!(relevance("build\n$", None, "build\n").is_some());
    }
}
