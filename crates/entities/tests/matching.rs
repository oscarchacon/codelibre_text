//! Tests for `entities::matching`: what Sublime 4215 marked on these texts (screenshots of a
//! portable copy, 2026-12-03).

use entities::matching::*;

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// The brackets marked with the caret at the `|` of `text`, as `(open, close, content)`; chars
/// in `"…"` or after `#` are a string or a comment.
fn brackets_with(text: &str, options: BracketOptions) -> Option<(usize, usize, bool)> {
    let caret = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let chars = chars(&text);
    // Strings and comments, as a syntax would scope them (one line).
    let mut code = vec![true; chars.len()];
    let (mut string, mut comment) = (false, false);
    for (i, &c) in chars.iter().enumerate() {
        if c == '\n' {
            comment = false;
        }
        if !string && c == '#' {
            comment = true;
        }
        if !comment && c == '"' {
            string = !string;
            code[i] = false;
            continue;
        }
        code[i] = !string && !comment;
    }
    matching_brackets(&chars, caret, options, |i| code[i]).map(|p| (p.open, p.close, p.content))
}

fn brackets(text: &str) -> Option<(usize, usize, bool)> {
    brackets_with(text, BracketOptions::default())
}

#[test]
fn next_to_a_bracket_both_are_marked() {
    assert_eq!(brackets("def f|(a, b):"), Some((5, 10, false)));
    assert_eq!(brackets("def f(|a, b):"), Some((5, 10, false)));
    assert_eq!(brackets("def f(a, b|):"), Some((5, 10, false)));
    assert_eq!(brackets("def f(a, b)|:"), Some((5, 10, false)));
    assert_eq!(brackets("a = (|)"), Some((4, 5, false)));
}

#[test]
fn between_two_brackets_an_opening_one_after_wins_then_a_closing_one_before() {
    // `return g(x)|[0]`: the square brackets.
    assert_eq!(brackets("g(x)|[0]"), Some((4, 6, false)));
    // `[(a)|]`: the parentheses.
    assert_eq!(brackets("[(a)|]"), Some((1, 3, false)));
    // `[|(a)]`: the parentheses.
    assert_eq!(brackets("[|(a)]"), Some((1, 3, false)));
}

#[test]
fn inside_brackets_the_innermost_are_marked_as_content() {
    assert_eq!(brackets("def f(a,| b):"), Some((5, 10, true)));
    assert_eq!(
        brackets("d = {\n    \"k\": [\n        1|,\n    ],\n}"),
        Some((15, 32, true))
    );
    // In a string inside braces: the braces.
    assert_eq!(brackets("d = {\n    \"|k\": 1\n}"), Some((4, 17, true)));
    // Not inside any: nothing.
    assert_eq!(brackets("x = 1|"), None);
    let off = BracketOptions {
        content: false,
        ..BracketOptions::default()
    };
    assert_eq!(brackets_with("def f(a,| b):", off), None);
    assert_eq!(brackets_with("def f(|a, b):", off), Some((5, 10, false)));
}

#[test]
fn brackets_in_strings_and_comments_are_not_brackets() {
    // Next to the string's `(`: the braces around it instead.
    assert_eq!(brackets("{\"k\": \"|(v\"}"), Some((0, 10, true)));
    // Even when the string holds both.
    assert_eq!(brackets("c = \"(|a)\""), None);
    assert_eq!(brackets("x = 1  # )| comment"), None);
    assert_eq!(brackets("# (|x) y"), None);
}

#[test]
fn brackets_with_no_match_are_not_marked() {
    assert_eq!(brackets("d = (|]"), None);
    assert_eq!(brackets("d = (]|"), None);
    assert_eq!(brackets("e = ]|"), None);
    assert_eq!(brackets("g = (|1"), None);
    // Across lines they match.
    assert_eq!(brackets("y = (|1 + 2\nz = 3)"), Some((4, 16, false)));
}

#[test]
fn square_braces_and_angle_brackets_follow_their_settings() {
    let no_square = BracketOptions {
        square: false,
        ..BracketOptions::default()
    };
    assert_eq!(brackets_with("x = [|1, 2]", no_square), None);
    assert_eq!(brackets("f<|int>(x);"), None);
    let angle = BracketOptions {
        angle: true,
        ..BracketOptions::default()
    };
    assert_eq!(brackets_with("f<|int>(x);", angle), Some((1, 5, false)));
    assert_eq!(brackets_with("f<in|t>(x);", angle), Some((1, 5, true)));
    // Operators too.
    assert_eq!(
        brackets_with("if (a <| b && c > d)", angle),
        Some((6, 15, false))
    );
}

/// The names of the tags marked with the caret at the `|` of `text`, as text.
fn tag_names(text: &str, html: bool) -> Option<(String, String, usize, usize)> {
    let caret = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let chars = chars(&text);
    let tags = tags(&chars, |_| true, html);
    let pair = matching_tags(&chars, &tags, caret)?;
    let name = |r: std::ops::Range<usize>| chars[r].iter().collect::<String>();
    Some((
        name(pair.open.clone()),
        name(pair.close.clone()),
        pair.open.start,
        pair.close.start,
    ))
}

const PAGE: &str =
    "<div class=\"a\">\n  <p>hello <b>bold</b></p>\n  <br/>\n  <span>x</span>\n</div>\n";

fn page_tags(at: &str) -> Option<(String, String)> {
    let caret = PAGE.find(&at.replace("|", "")).expect("in the page") + at.find("|").unwrap();
    let text = format!("{}|{}", &PAGE[..caret], &PAGE[caret..]);
    tag_names(&text, true).map(|(a, b, _, _)| (a, b))
}

fn pair(name: &str) -> Option<(String, String)> {
    Some((name.to_string(), name.to_string()))
}

#[test]
fn with_the_caret_in_a_tag_it_and_its_match_are_marked() {
    assert_eq!(page_tags("<d|iv"), pair("div"));
    // Attributes and their values are in the tag.
    assert_eq!(page_tags("cla|ss"), pair("div"));
    assert_eq!(page_tags("\"|a\""), pair("div"));
    // Before its `>`, and before the `<` of a closing tag.
    assert_eq!(page_tags("<b|>"), pair("b"));
    assert_eq!(page_tags("x|</span"), pair("span"));
    assert_eq!(page_tags("</|b>"), pair("b"));
    assert_eq!(page_tags("</d|iv"), pair("div"));
}

#[test]
fn between_two_tags_the_one_before_is_marked() {
    assert_eq!(page_tags("</b>|</p"), pair("b"));
    let text = "<a><i>x</i>|<b>y</b></a>";
    assert_eq!(tag_names(text, true).map(|t| t.0), Some("i".into()));
    let text = "<a>|<b></b></a>";
    assert_eq!(tag_names(text, true).map(|t| t.0), Some("a".into()));
}

#[test]
fn between_tags_nothing_is_marked() {
    assert_eq!(page_tags("he|llo"), None);
    assert_eq!(page_tags("<b>|bold"), None);
    assert_eq!(tag_names("<i>|x</i>", true), None);
    assert_eq!(page_tags("</p>|"), None);
    assert_eq!(page_tags(" | <span"), None);
    // Before an opening tag.
    assert_eq!(tag_names("|<a>x</a>", true), None);
    assert_eq!(tag_names("x|<b>y</b>", true), None);
    assert_eq!(tag_names("<b>y</b>|x", true), None);
}

#[test]
fn in_an_empty_tag_the_element_around_it_is_marked() {
    assert_eq!(page_tags("<b|r/>"), pair("div"));
    let void = "<div>\n  <img src=\"x\">\n  <b|r>\n  <x/>\n</div>";
    assert_eq!(tag_names(void, true).map(|t| t.0), Some("div".into()));
    let void = "<div>\n  <i|mg src=\"x\">\n</div>";
    assert_eq!(tag_names(void, true).map(|t| t.0), Some("div".into()));
    let xml = "<root>\n  <item a=\"1\">x</item>\n  <l|eaf/>\n</root>";
    assert_eq!(tag_names(xml, false).map(|t| t.0), Some("root".into()));
    // Outside HTML `<br>` is an element like any other, with no closing tag here.
    assert_eq!(tag_names("<div>\n  <b|r>\n</div>", false), None);
}

#[test]
fn tags_match_by_name_and_an_unclosed_one_matches_nothing() {
    let text = "<div>\n  <p>a<p|>b\n</div>";
    assert_eq!(tag_names(text, true), None);
    let text = "<d|iv>\n  <p>a<p>b\n</div>";
    assert_eq!(
        tag_names(text, true),
        Some(("div".into(), "div".into(), 1, 19))
    );
    let nested = "<div><d|iv></div></div>";
    assert_eq!(
        tag_names(nested, true),
        Some(("div".into(), "div".into(), 6, 12))
    );
    let nested = "<d|iv><div></div></div>";
    assert_eq!(
        tag_names(nested, true),
        Some(("div".into(), "div".into(), 1, 18))
    );
}

#[test]
fn declarations_and_comments_are_not_tags() {
    assert_eq!(
        tag_names("<?x|ml version=\"1.0\"?>\n<root></root>", false),
        None
    );
    assert_eq!(tag_names("<!DOC|TYPE html>\n<html></html>", true), None);
}

fn matches(text: &str, start: usize, end: usize) -> Vec<String> {
    let chars = chars(text);
    selection_matches(&chars, start..end, None)
        .into_iter()
        .map(|r| {
            format!(
                "{}:{}",
                r.start,
                chars[r.clone()].iter().collect::<String>()
            )
        })
        .collect()
}

const WORDS: &str = "foo bar foo foobar Foo foo_bar\nbar foo (foo) x.foo\nfoo bar\n";

#[test]
fn a_selected_word_outlines_its_other_whole_word_occurrences() {
    assert_eq!(
        matches(WORDS, 0, 3),
        vec!["8:foo", "35:foo", "40:foo", "47:foo", "51:foo"]
    );
    assert_eq!(matches(WORDS, 4, 7), vec!["31:bar", "55:bar"]);
    // A word that is there once: nothing.
    assert!(matches(WORDS, 19, 22).is_empty());
}

#[test]
fn only_a_whole_word_has_matches() {
    // Part of a word, or of `foobar`.
    assert!(matches(WORDS, 1, 3).is_empty());
    assert!(matches(WORDS, 12, 15).is_empty());
    // Two words, a space, punctuation around a word.
    assert!(matches(WORDS, 0, 7).is_empty());
    assert!(matches(WORDS, 3, 4).is_empty());
    assert!(matches(WORDS, 39, 44).is_empty());
    // A caret.
    assert!(matches(WORDS, 1, 1).is_empty());
}

#[test]
fn word_separators_say_what_a_word_is() {
    // With `-` not a separator, `a-b` is one word.
    let chars = chars("a-b a b a-b");
    let separators = Some("./\\()\"':,.;<>~!@#$%^&*|+=[]{}`~?");
    assert_eq!(
        selection_matches(&chars, 0..3, separators),
        vec![8..11_usize]
    );
    assert_eq!(
        selection_matches(&chars, 0..3, None),
        Vec::<std::ops::Range<usize>>::new()
    );
}
