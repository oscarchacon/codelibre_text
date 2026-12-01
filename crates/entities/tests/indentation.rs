//! Tests for guessing a file's indentation (`entities::indentation`). The expected answers are
//! what Sublime Text 4215 set for the same texts (run on probe files, 2026-12-01).

use entities::indentation::{detect, Indentation, SAMPLE_CHARS};

fn spaces(tab_size: usize) -> Option<Indentation> {
    Some(Indentation {
        spaces: true,
        tab_size: Some(tab_size),
    })
}

fn tabs(tab_size: Option<usize>) -> Option<Indentation> {
    Some(Indentation {
        spaces: false,
        tab_size,
    })
}

#[test]
fn lines_indented_with_tabs_say_tabs() {
    assert_eq!(
        detect("fn a() {\n\tb();\n\tif c {\n\t\td();\n\t}\n}\n"),
        tabs(None)
    );
}

#[test]
fn lines_indented_with_spaces_give_the_step_between_levels() {
    assert_eq!(detect("a:\n  b:\n    c\n  d\n"), spaces(2));
    assert_eq!(detect(&"a:\n   b\n".repeat(5)), spaces(3));
    assert_eq!(
        detect("def a():\n    if b:\n        c()\n    return\n"),
        spaces(4)
    );
}

#[test]
fn the_most_common_rise_is_the_step_and_the_smaller_on_a_tie() {
    let deep = "a:\n        b\n".repeat(3) + &"a:\n    b\n".repeat(2);
    assert_eq!(detect(&deep), spaces(8));
    let tie = "a:\n    b\n".repeat(3) + &"a:\n  b\n".repeat(3);
    assert_eq!(detect(&tie), spaces(2));
}

#[test]
fn alignment_now_and_then_does_not_change_the_step() {
    let text = "a(\n    b,\n    c,\n       d)\n    e\n        f\n";
    assert_eq!(detect(text), spaces(4));
}

#[test]
fn the_more_common_kind_wins_and_tabs_win_a_tie() {
    let spaces_with_one_tab = "a:\n  b:\n    c\n  d\n\te\n  f\n";
    assert_eq!(detect(spaces_with_one_tab), spaces(2));
    let tabs_two_spaces_one = "a:\n\tb\n\tc\nd:\n  e\n";
    assert_eq!(detect(tabs_two_spaces_one), tabs(Some(2)));
    let spaces_two_tabs_one = "a:\n\tb\nc:\n  d\ne:\n  f\n";
    assert_eq!(detect(spaces_two_tabs_one), spaces(2));
    let tie = "a:\n  b\n".repeat(3) + &"a:\n\tb\n".repeat(3);
    assert_eq!(detect(&tie), tabs(Some(2)));
}

#[test]
fn when_tabs_win_the_spaces_still_give_the_tab_size() {
    let text = "a:\n  b\n".repeat(3) + &"a:\n\tb\n".repeat(4);
    assert_eq!(detect(&text), tabs(Some(2)));
}

#[test]
fn a_line_after_a_tab_indented_one_gives_no_step() {
    assert_eq!(detect("a\n\tb\n      c\n"), tabs(None));
    assert_eq!(detect("a\n\tb\n  c\n"), tabs(None));
}

#[test]
fn the_middle_of_a_block_comment_and_blank_lines_are_skipped() {
    let text = "/**\n * doc\n *\n */\nfn a() {\n\tb();\n\n\tc();\n}\n";
    assert_eq!(detect(text).map(|i| i.spaces), Some(false));
}

#[test]
fn a_text_with_no_indented_line_says_nothing() {
    assert_eq!(detect("a\nb\n\nc\n"), None);
    assert_eq!(detect(""), None);
    // A whitespace-only line is not an indented line.
    assert_eq!(detect("a\nb\n   \n"), None);
}

#[test]
fn one_space_is_alignment_and_says_nothing() {
    assert_eq!(detect("a\n b\n"), None);
    assert_eq!(detect(&"a:\n b\n".repeat(10)), None);
}

#[test]
fn only_the_first_16_kb_are_looked_at() {
    let indented = "a:\n  b\n".repeat(5);
    // Sublime: a prefix of 16 370 bytes is detected, one of 16 380 is not.
    let seen = "a\n".repeat(16_370 / 2) + &indented;
    assert_eq!(detect(&seen), spaces(2));
    let unseen = "a\n".repeat(16_380 / 2) + &indented;
    assert_eq!(detect(&unseen), None);
    // Spaces first, then a long tail: the start decides.
    let first = indented.clone() + &"a\n".repeat(20_000);
    assert_eq!(detect(&first), spaces(2));
    assert_eq!(SAMPLE_CHARS, 16_384);
}
